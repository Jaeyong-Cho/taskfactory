//! Reads the Tasks of a Source. Independent of GPUI.

use std::collections::{HashMap, HashSet};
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
    /// Why the last refresh failed. `tasks` then still holds what was read before.
    pub error: Option<String>,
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
        Ok(tasks) => State { tasks, error: None },
        Err(error) => State {
            error: Some(error),
            ..previous
        },
    }
}

fn read(source: &Source) -> Result<Vec<Task>, String> {
    let mut tasks = export(source, &["limit:0", "export", "next"])?;
    resolve_dependencies(source, &mut tasks)?;
    Ok(tasks)
}

fn resolve_dependencies(source: &Source, tasks: &mut [Task]) -> Result<(), String> {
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

fn export(source: &Source, args: &[&str]) -> Result<Vec<Task>, String> {
    let program = source.task.display();
    let mut command = Command::new(&source.task);
    command.args(READ_ONLY).args(args).stdin(Stdio::null());
    // The GUI has no console, so Windows would open one for the child.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    let output = command
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{program}: {}\n{}", output.status, stderr.trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("{program}: {error}"))
}
