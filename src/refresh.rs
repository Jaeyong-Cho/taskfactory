//! Reads the Tasks of a Source. Independent of GPUI.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Deserializer};

/// Keeps a read from writing to the database (garbage collection, new recurrences) or
/// running hooks.
const READ_ONLY: [&str; 3] = ["rc.gc=0", "rc.recurrence=0", "rc.hooks=0"];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The Taskwarrior installation whose Tasks are shown.
#[derive(Clone)]
pub struct Source {
    /// The `task` program to run.
    pub task: PathBuf,
}

#[derive(Clone, Default)]
pub struct State {
    pub tasks: Vec<Task>,
    /// The name of the active Context, which narrows `tasks`.
    pub context: Option<String>,
    /// Why the last refresh failed. `tasks` then still holds what was read before.
    pub error: Option<Error>,
    /// When `tasks` was read. `None` until a refresh succeeds.
    pub refreshed_at: Option<DateTime<Local>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    /// The program that was run and what it or the system said.
    detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    TaskNotFound,
    NoTaskrc,
    BadOutput,
    Other,
}

impl Error {
    fn new(kind: ErrorKind, source: &Source, said: &dyn fmt::Display) -> Self {
        let detail = format!("{}: {said}", source.task.display());
        Self { kind, detail }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let summary = match self.kind {
            ErrorKind::TaskNotFound => "`task` 프로그램을 찾을 수 없습니다.",
            ErrorKind::NoTaskrc => {
                "`.taskrc` 파일이 없습니다. 터미널에서 `task`를 한 번 실행해 만드세요."
            }
            ErrorKind::BadOutput => "`task`의 출력을 읽을 수 없습니다.",
            ErrorKind::Other => "`task` 실행에 실패했습니다.",
        };
        write!(f, "{summary}\n{}", self.detail)
    }
}

#[derive(Clone, Deserialize)]
pub struct Task {
    pub uuid: String,
    pub description: String,
    /// Empty when the Task has none, as are `tags` and `priority`.
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub priority: String,
    #[serde(default, deserialize_with = "local_time")]
    pub due: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub entry: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub modified: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub start: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub wait: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub scheduled: Option<DateTime<Local>>,
    #[serde(default, deserialize_with = "local_time")]
    pub until: Option<DateTime<Local>>,
    pub urgency: f64,
    /// In the order they were added.
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    /// Whether it depends on a Task that is neither completed nor deleted.
    #[serde(skip)]
    pub blocked: bool,
    /// The Tasks it depends on, listed or not.
    #[serde(skip)]
    pub dependencies: Vec<Dependency>,
    status: String,
    #[serde(default)]
    depends: Vec<String>,
}

#[derive(Clone, Deserialize)]
pub struct Annotation {
    /// May span several lines.
    pub description: String,
}

#[derive(Clone)]
pub struct Dependency {
    pub description: String,
    /// As the Source reports it, such as `pending` (also while waiting) or `completed`.
    pub status: String,
}

impl Dependency {
    fn finished(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "deleted")
    }
}

impl Task {
    /// Whether someone has started it.
    pub fn active(&self) -> bool {
        self.start.is_some()
    }
}

/// Converts the UTC timestamps of a JSON export, such as `20270101T090000Z`.
fn local_time<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<DateTime<Local>>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let utc =
        NaiveDateTime::parse_from_str(&text, "%Y%m%dT%H%M%SZ").map_err(serde::de::Error::custom)?;
    Ok(Some(utc.and_utc().with_timezone(&Local)))
}

pub fn refresh(previous: State, source: &Source) -> State {
    match read(source) {
        Ok((tasks, context)) => State {
            tasks,
            context,
            error: None,
            refreshed_at: Some(Local::now()),
        },
        Err(error) => State {
            error: Some(error),
            ..previous
        },
    }
}

fn read(source: &Source) -> Result<(Vec<Task>, Option<String>), Error> {
    let (context, filter) = active_context(source)?;
    let mut args = vec!["limit:0", "export", "next"];
    if let Some(filter) = &filter {
        args.insert(0, filter);
    }
    let mut tasks = export(source, &args)?;
    resolve_dependencies(source, &mut tasks)?;
    Ok((tasks, context))
}

/// The name of the active Context and the filter it puts on the `next` report. `export`
/// ignores the Context, so the filter has to be passed to it.
fn active_context(source: &Source) -> Result<(Option<String>, Option<String>), Error> {
    let output = run(source, &["_show"])?;
    let text = String::from_utf8_lossy(&output);
    let config: HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once('=')).collect();
    let Some(&name) = config.get("context").filter(|name| !name.is_empty()) else {
        return Ok((None, None));
    };
    // A Context defined by an older `task` has no `.read` and filters reads as it is.
    let filter = config
        .get(format!("context.{name}.read").as_str())
        .or_else(|| config.get(format!("context.{name}").as_str()))
        .filter(|filter| !filter.is_empty() && config.get("report.next.context") != Some(&"0"))
        // Parentheses keep an `or` from escaping the report's own filter.
        .map(|filter| format!("({filter})"));
    Ok((Some(name.to_string()), filter))
}

fn resolve_dependencies(source: &Source, tasks: &mut [Task]) -> Result<(), Error> {
    // A dependency can be left out of the list, for example because it is waiting.
    let listed: HashSet<&str> = tasks.iter().map(|task| task.uuid.as_str()).collect();
    let mut unlisted: Vec<&str> = tasks
        .iter()
        .flat_map(|task| &task.depends)
        .map(String::as_str)
        .filter(|uuid| !listed.contains(uuid))
        .collect();
    unlisted.sort_unstable();
    unlisted.dedup();
    // Without any UUID, `export` would return every Task.
    let others = if unlisted.is_empty() {
        Vec::new()
    } else {
        unlisted.push("export");
        export(source, &unlisted)?
    };

    let known: HashMap<String, Dependency> = tasks
        .iter()
        .chain(&others)
        .map(|task| {
            let dependency = Dependency {
                description: task.description.clone(),
                status: task.status.clone(),
            };
            (task.uuid.clone(), dependency)
        })
        .collect();
    for task in tasks {
        task.dependencies = task
            .depends
            .iter()
            .filter_map(|uuid| known.get(uuid).cloned())
            .collect();
        task.blocked = task
            .dependencies
            .iter()
            .any(|dependency| !dependency.finished());
    }
    Ok(())
}

fn export(source: &Source, args: &[&str]) -> Result<Vec<Task>, Error> {
    let output = run(source, args)?;
    serde_json::from_slice(&output)
        .map_err(|error| Error::new(ErrorKind::BadOutput, source, &error))
}

/// Runs `task` without letting it change anything and returns what it printed.
fn run(source: &Source, args: &[&str]) -> Result<Vec<u8>, Error> {
    let mut command = Command::new(&source.task);
    command.args(READ_ONLY).args(args).stdin(Stdio::null());
    // The GUI has no console, so Windows would open one for the child.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    let output = command.output().map_err(|error| {
        let kind = match error.kind() {
            io::ErrorKind::NotFound => ErrorKind::TaskNotFound,
            _ => ErrorKind::Other,
        };
        Error::new(kind, source, &error)
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // What Taskwarrior 3 says before it gives up for lack of a `.taskrc`.
        let kind = if stderr.contains("Cannot proceed without rc file") {
            ErrorKind::NoTaskrc
        } else {
            ErrorKind::Other
        };
        let said = format!("{}\n{}", output.status, stderr.trim());
        return Err(Error::new(kind, source, &said));
    }
    Ok(output.stdout)
}
