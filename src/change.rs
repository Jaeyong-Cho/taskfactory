//! What happened to the Tasks since the user last acknowledged them. Independent of GPUI.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::filter::within;
use crate::language::tr;
use crate::refresh::{State, Status};

/// All Tasks of a Source by UUID, whatever the Context.
pub type Tasks = HashMap<String, Snapshot>;

/// What of a Task tells whether it has changed, and its title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub title: String,
    /// Empty when the Task has none. Moving a Task to another is not a Change.
    pub project: String,
    pub status: Status,
    pub entry: Option<DateTime<Local>>,
    /// When it was started, while it is.
    pub start: Option<DateTime<Local>>,
    /// When it was completed or deleted.
    pub end: Option<DateTime<Local>>,
    pub due: Option<DateTime<Local>>,
    /// Not in the records of an earlier version, as `depends`. Neither is a Change.
    #[serde(default)]
    pub scheduled: Option<DateTime<Local>>,
    /// The UUIDs of the Tasks it depends on.
    #[serde(default)]
    pub depends: Vec<String>,
    /// When each annotation was added.
    pub annotations: Vec<Option<DateTime<Local>>>,
    /// The `modified` of the last read that found a Change to the Task, or else of the first one.
    pub changed_at: Option<DateTime<Local>>,
}

impl Snapshot {
    fn is_open(&self) -> bool {
        !matches!(self.status, Status::Completed | Status::Deleted)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Started,
    Stopped,
    /// With how many annotations were added.
    Annotated(usize),
    Due,
    Completed,
    Deleted,
}

impl Change {
    /// What happened, in words.
    pub fn label(self) -> String {
        let fixed = match self {
            Self::Created => tr("created", "생성"),
            Self::Started => tr("started", "시작"),
            Self::Stopped => tr("stopped", "중지"),
            Self::Due => tr("due changed", "마감 변경"),
            Self::Completed => tr("completed", "완료"),
            Self::Deleted => tr("deleted", "삭제"),
            Self::Annotated(1) => tr("1 annotation added", "annotation 1개 추가"),
            Self::Annotated(count) => {
                return tr(
                    format!("{count} annotations added"),
                    format!("annotation {count}개 추가"),
                );
            }
        };
        fixed.to_owned()
    }

    /// When this happened to the Task that is `now`, seen before as `seen`. Taskwarrior keeps no
    /// time of a stop or of a moved deadline.
    fn time(self, seen: Option<&Snapshot>, now: &Snapshot) -> Option<DateTime<Local>> {
        match self {
            Self::Created => now.entry,
            Self::Started => now.start,
            Self::Annotated(_) => added(seen, now).flatten().max(),
            Self::Completed | Self::Deleted => now.end,
            Self::Stopped | Self::Due => now.changed_at,
        }
    }
}

/// A Task with its Unseen Changes.
#[derive(Clone, Debug)]
pub struct UnseenTask {
    pub uuid: String,
    pub title: String,
    pub project: String,
    pub changes: Vec<Change>,
    /// When the latest of them happened. `None` for a Task that is gone.
    pub at: Option<DateTime<Local>>,
    /// Whether the Task is deleted or gone, so that it cannot be opened.
    pub deleted: bool,
}

impl UnseenTask {
    /// Whether the Task is in the project or under it.
    pub fn under(&self, project: &str) -> bool {
        within(&self.project, project)
    }
}

/// The one of `uuid` among `unseen`.
pub fn find<'a>(unseen: &'a [UnseenTask], uuid: &str) -> Option<&'a UnseenTask> {
    unseen.iter().find(|task| task.uuid == uuid)
}

/// Whether any of `unseen` is in the project or under it.
pub fn any_under(unseen: &[UnseenTask], project: &str) -> bool {
    unseen.iter().any(|task| task.under(project))
}

/// The record of each machine by name, as the file keeps them.
type Records = HashMap<String, Tasks>;

/// Empty when `file` is missing, unreadable or malformed.
fn records(file: &Path) -> Records {
    fs::read(file)
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// The Tasks as the user last acknowledged them.
#[derive(Clone)]
pub struct Seen(Tasks);

impl Seen {
    /// Takes all of `tasks` as seen.
    pub fn new(tasks: &Tasks) -> Self {
        Self(tasks.clone())
    }

    /// What `file` keeps of `machine`. `None` when it keeps nothing of it, also when the file is
    /// missing or malformed.
    pub fn load(file: &Path, machine: &str) -> Option<Self> {
        records(file).remove(machine).map(Self)
    }

    /// Keeps this in `file` as the record of `machine`, beside those of the other machines.
    /// Creates the directory of `file` when it is not there.
    pub fn save(&self, file: &Path, machine: &str) -> io::Result<()> {
        if let Some(directory) = file.parent() {
            fs::create_dir_all(directory)?;
        }
        let mut records = records(file);
        records.insert(machine.to_owned(), self.0.clone());
        // Renamed into place, so that a quit midway leaves the old records whole.
        let new = file.with_extension("new");
        fs::write(&new, serde_json::to_vec(&records)?)?;
        fs::rename(new, file)
    }

    /// The Tasks among `now` that differ from how they were seen, the latest changed first.
    pub fn unseen(&self, now: &Tasks) -> Vec<UnseenTask> {
        let gone = self.0.keys().filter(|uuid| !now.contains_key(*uuid));
        let mut unseen: Vec<UnseenTask> = now
            .keys()
            .chain(gone)
            .filter_map(|uuid| {
                let (seen, now) = (self.0.get(uuid), now.get(uuid));
                let changes = changes(seen, now);
                let task = now.or(seen)?;
                let at = now.and_then(|now| changes.iter().filter_map(|c| c.time(seen, now)).max());
                (!changes.is_empty()).then(|| UnseenTask {
                    uuid: uuid.clone(),
                    title: task.title.clone(),
                    project: task.project.clone(),
                    changes,
                    at,
                    deleted: now.is_none_or(|now| now.status == Status::Deleted),
                })
            })
            .collect();
        unseen.sort_by(|a, b| (Reverse(a.at), &a.uuid).cmp(&(Reverse(b.at), &b.uuid)));
        unseen
    }

    /// Acknowledges the Task as it is among `now`.
    pub fn see(&mut self, uuid: &str, now: &Tasks) {
        match now.get(uuid) {
            Some(task) => self.0.insert(uuid.to_owned(), task.clone()),
            None => self.0.remove(uuid),
        };
    }

    pub fn see_all(&mut self, now: &Tasks) {
        *self = Self::new(now);
    }
}

/// What the user has seen of one machine, while attached to it.
pub struct Record {
    pub machine: String,
    pub seen: Seen,
    /// The Task that the detail panel showed as it changed in an inactive window.
    away: Option<String>,
}

impl Record {
    pub fn new(machine: String, seen: Seen) -> Self {
        Self {
            machine,
            seen,
            away: None,
        }
    }

    /// Acknowledges the Changes of the Task, and tells whether it had any.
    pub fn see(&mut self, uuid: &str, now: &Tasks) -> bool {
        let unseen = !changes(self.seen.0.get(uuid), now.get(uuid)).is_empty();
        if unseen {
            self.seen.see(uuid, now);
        }
        unseen
    }

    /// Takes in that the detail panel shows the Task `shown` in a window that is `active` or not,
    /// and tells whether that acknowledged any Change. One that changes in an inactive window is
    /// acknowledged on return, even if the panel no longer shows it then.
    pub fn look(&mut self, shown: Option<&str>, active: bool, now: &Tasks) -> bool {
        if !active {
            if let Some(uuid) = shown
                && !changes(self.seen.0.get(uuid), now.get(uuid)).is_empty()
            {
                self.away = Some(uuid.to_owned());
            }
            return false;
        }
        let away = self.away.take().is_some_and(|uuid| self.see(&uuid, now));
        let shown = shown.is_some_and(|uuid| self.see(uuid, now));
        away || shown
    }
}

/// What a system alert is about.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// The Task of this UUID.
    Task(String),
    Several,
}

/// Not a UUID.
const SEVERAL: &str = "several";

impl Target {
    /// The tag to post the alert with.
    pub fn tag(self) -> String {
        match self {
            Self::Task(uuid) => uuid,
            Self::Several => SEVERAL.to_owned(),
        }
    }

    /// What the alert posted with `tag` is about.
    pub fn from_tag(tag: &str) -> Self {
        match tag {
            SEVERAL => Self::Several,
            uuid => Self::Task(uuid.to_owned()),
        }
    }
}

/// What a system alert says.
#[derive(Debug, PartialEq, Eq)]
pub struct Alert {
    pub target: Target,
    pub title: String,
    pub body: String,
}

/// The alert for what changed from the read `previous` to the read `now`, leaving out the Task
/// `shown` to the user.
pub fn alert(previous: &State, now: &State, shown: Option<&str>) -> Option<Alert> {
    // What the first read of a machine finds happened while the user was not watching it.
    if previous.refreshed_at.is_none() || previous.machine != now.machine {
        return None;
    }
    let mut changed = Seen::new(&previous.tasks).unseen(&now.tasks);
    changed.retain(|task| Some(task.uuid.as_str()) != shown);
    if changed.len() > 1 {
        let count = changed.len();
        return Some(Alert {
            target: Target::Several,
            title: tr(
                format!("{count} tasks changed"),
                format!("Task {count}개가 변경됨"),
            ),
            body: String::new(),
        });
    }
    let task = changed.pop()?;
    let changes: Vec<String> = task.changes.into_iter().map(Change::label).collect();
    Some(Alert {
        target: Target::Task(task.uuid),
        title: task.title,
        body: changes.join(", "),
    })
}

/// When each annotation of `now` that `seen` lacks was added.
fn added<'a>(
    seen: Option<&'a Snapshot>,
    now: &'a Snapshot,
) -> impl Iterator<Item = Option<DateTime<Local>>> + 'a {
    let entries = now.annotations.iter().copied();
    entries.filter(move |entry| seen.is_none_or(|seen| !seen.annotations.contains(entry)))
}

/// Keeps the `changed_at` of each Task of the read `previous` that has had no Change since.
pub(crate) fn carry_times(previous: &Tasks, now: &mut Tasks) {
    for (uuid, task) in now {
        if let Some(before) = previous.get(uuid)
            && changes(Some(before), Some(task)).is_empty()
        {
            task.changed_at = before.changed_at;
        }
    }
}

/// What happened to a Task between these two reads of it. `None` is a read without it.
fn changes(seen: Option<&Snapshot>, now: Option<&Snapshot>) -> Vec<Change> {
    let Some(now) = now else {
        // Purging a deleted Task is not a Change.
        return match seen {
            Some(seen) if seen.status != Status::Deleted => vec![Change::Deleted],
            _ => Vec::new(),
        };
    };
    let mut changes = Vec::new();
    if seen.is_none() {
        changes.push(Change::Created);
    }
    let started = seen.is_some_and(|seen| seen.start.is_some());
    if now.is_open() && now.start.is_some() && !started {
        changes.push(Change::Started);
    }
    if now.is_open() && now.start.is_none() && started && seen.is_some_and(Snapshot::is_open) {
        changes.push(Change::Stopped);
    }
    let added = added(seen, now).count();
    if added > 0 {
        changes.push(Change::Annotated(added));
    }
    // A new Task's deadline has not moved.
    if seen.is_some_and(|seen| seen.due != now.due) {
        changes.push(Change::Due);
    }
    let became = |status| now.status == status && seen.is_none_or(|seen| seen.status != status);
    if became(Status::Completed) {
        changes.push(Change::Completed);
    }
    if became(Status::Deleted) {
        changes.push(Change::Deleted);
    }
    changes
}
