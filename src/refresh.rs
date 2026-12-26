//! Reads the Tasks of a Source. Independent of GPUI.

use std::collections::HashSet;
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
    pub urgency: f64,
    /// Whether it depends on a Task that is neither completed nor deleted.
    #[serde(skip)]
    pub blocked: bool,
    start: Option<String>,
    status: String,
    #[serde(default)]
    depends: Vec<String>,
}

impl Task {
    /// Whether someone has started it.
    pub fn active(&self) -> bool {
        self.start.is_some()
    }

    fn finished(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "deleted")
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
    mark_blocked(source, &mut tasks)?;
    Ok(tasks)
}

fn mark_blocked(source: &Source, tasks: &mut [Task]) -> Result<(), String> {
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

    let unfinished: HashSet<String> = tasks
        .iter()
        .chain(&others)
        .filter(|task| !task.finished())
        .map(|task| task.uuid.clone())
        .collect();
    for task in tasks {
        task.blocked = task.depends.iter().any(|uuid| unfinished.contains(uuid));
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
