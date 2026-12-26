//! Runs the real `task` on a temporary database; Windows has no native `task`.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use chrono::Local;
use serde_json::Value;
use taskfactory::refresh::{ErrorKind, Source, State, Task, refresh};
use tempfile::TempDir;

/// A Source backed by a temporary database. Its `task` is a script that pins `TASKRC` and
/// `TASKDATA`, so nothing here can reach the user's own Tasks.
struct Fixture {
    dir: TempDir,
    source: Source,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let data = root.join("data");
        fs::create_dir_all(root.join("hooks")).unwrap();
        fs::create_dir(&data).unwrap();
        write_taskrc(root, "");
        let script = root.join("task");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nTASKRC='{0}/taskrc' TASKDATA='{0}/data' exec task \"$@\"\n",
                root.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            source: Source { task: script },
            dir,
        }
    }

    /// Runs `task` as the user would in a terminal and returns what it printed.
    fn task(&self, args: &[&str]) -> String {
        let output = Command::new(&self.source.task)
            .args(["rc.confirmation=off", "rc.verbose=nothing"])
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    }

    fn add(&self, args: &[&str]) {
        self.task(&[&["add"], args].concat());
    }

    /// The UUIDs `task next limit:0` lists, in its order.
    fn next(&self) -> Vec<String> {
        self.task(&[
            "rc.recurrence=0",
            "rc.report.next.columns=uuid",
            "rc.report.next.labels=UUID",
            "next",
            "limit:0",
        ])
        .split_whitespace()
        .map(String::from)
        .collect()
    }

    fn refresh(&self) -> State {
        refresh(State::default(), &self.source)
    }
}

fn write_taskrc(root: &Path, extra: &str) {
    let root_path = root.display();
    fs::write(
        root.join("taskrc"),
        format!("data.location={root_path}/data\nhooks.location={root_path}/hooks\n{extra}"),
    )
    .unwrap();
}

fn uuids(state: &State) -> Vec<String> {
    state.tasks.iter().map(|task| task.uuid.clone()).collect()
}

#[test]
fn lists_every_task_that_next_lists_in_its_order() {
    let fixture = Fixture::new();
    for i in 0..30 {
        let priority = ["priority:", "priority:L", "priority:M", "priority:H"][i % 4];
        fixture.add(&[priority, &format!("할 일 {i}")]);
    }
    fixture.add(&["wait:2099-01-01", "waiting"]);
    fixture.task(&["1", "done"]);

    let listed = uuids(&fixture.refresh());

    assert_eq!(listed.len(), 29);
    assert_eq!(listed, fixture.next());
}

#[test]
fn follows_the_filter_and_sort_of_the_next_report_in_the_taskrc() {
    let fixture = Fixture::new();
    write_taskrc(
        fixture.dir.path(),
        "report.next.filter=status:pending +keep limit:page\nreport.next.sort=description+\n",
    );
    for description in ["b", "c", "a"] {
        fixture.add(&["+keep", description]);
    }
    fixture.add(&["dropped"]);

    let listed = uuids(&fixture.refresh());

    assert_eq!(listed.len(), 3);
    assert_eq!(listed, fixture.next());
}

/// Every Task in the database, read without letting `task` change it. Urgency is left out
/// because it is computed from the current time.
fn database(fixture: &Fixture) -> Vec<Value> {
    let export = fixture.task(&["rc.gc=0", "rc.recurrence=0", "rc.hooks=0", "export"]);
    let mut tasks: Vec<Value> = serde_json::from_str(&export).unwrap();
    for task in &mut tasks {
        task.as_object_mut().unwrap().remove("urgency");
    }
    tasks
}

#[test]
fn leaves_a_database_with_recurring_tasks_unchanged_and_runs_no_hook() {
    let fixture = Fixture::new();
    fixture.add(&["due:yesterday", "recur:daily", "recurring"]);
    fixture.add(&["plain"]);
    let marker = fixture.dir.path().join("hook-ran");
    for event in ["on-launch", "on-exit"] {
        let hook = fixture.dir.path().join("hooks").join(event);
        fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let before = database(&fixture);

    fixture.refresh();

    assert_eq!(database(&fixture), before);
    assert!(!marker.exists(), "a hook ran");
}

#[test]
fn reads_what_each_row_shows() {
    let fixture = Fixture::new();
    fixture.add(&[
        "project:home.garden",
        "+outdoor",
        "+spring",
        "priority:H",
        "due:2027-01-02T09:30",
        "한글 설명",
    ]);
    fixture.add(&["bare"]);

    let tasks = fixture.refresh().tasks;

    let full = &tasks[0];
    assert_eq!(full.description, "한글 설명");
    assert_eq!(full.project, "home.garden");
    assert_eq!(full.tags, ["outdoor", "spring"]);
    assert_eq!(full.priority, "H");
    // Typed as local time, so it reads back the same in any time zone.
    let due = full.due.unwrap().format("%Y-%m-%d %H:%M").to_string();
    assert_eq!(due, "2027-01-02 09:30");
    assert!(full.urgency > tasks[1].urgency);

    let bare = &tasks[1];
    assert_eq!((bare.project.as_str(), bare.priority.as_str()), ("", ""));
    assert!(bare.tags.is_empty() && bare.due.is_none());
}

fn task<'a>(state: &'a State, description: &str) -> &'a Task {
    state
        .tasks
        .iter()
        .find(|task| task.description == description)
        .unwrap()
}

#[test]
fn marks_active_and_blocked_tasks() {
    let fixture = Fixture::new();
    fixture.add(&["started"]);
    fixture.task(&["1", "start"]);
    fixture.add(&["depends:1", "blocked"]);
    fixture.add(&["wait:2099-01-01", "waiting"]);
    fixture.add(&["depends:3", "blocked by waiting"]);
    fixture.add(&["finished"]);
    fixture.add(&["depends:5", "freed"]);
    fixture.task(&["5", "done"]);

    let state = fixture.refresh();

    let marks = |description| {
        let task = task(&state, description);
        (task.active(), task.blocked)
    };
    assert_eq!(marks("started"), (true, false));
    assert_eq!(marks("blocked"), (false, true));
    assert_eq!(marks("blocked by waiting"), (false, true));
    assert_eq!(marks("freed"), (false, false));
}

#[test]
fn a_source_with_nothing_to_list_is_empty_without_an_error() {
    let state = Fixture::new().refresh();

    assert!(state.tasks.is_empty());
    assert_eq!(state.error, None);
}

#[test]
fn a_failed_read_says_why_instead_of_looking_empty() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.dir.path().join("taskrc")).unwrap();

    let state = fixture.refresh();

    let error = state.error.expect("an error");
    assert_eq!(error.kind, ErrorKind::NoTaskrc);
    let message = error.to_string();
    assert!(message.contains(".taskrc"), "{message}");
}

#[test]
fn a_failure_keeps_the_last_list_and_time_until_a_refresh_succeeds() {
    let fixture = Fixture::new();
    fixture.add(&["kept"]);
    let before = Local::now();
    let first = fixture.refresh();
    let read_at = first.refreshed_at.expect("a time");
    assert!(before <= read_at && read_at <= Local::now());

    let taskrc = fixture.dir.path().join("taskrc");
    fs::remove_file(taskrc).unwrap();
    let failed = refresh(first.clone(), &fixture.source);

    assert!(failed.error.is_some());
    assert_eq!(uuids(&failed), uuids(&first));
    assert_eq!(failed.refreshed_at, Some(read_at));

    write_taskrc(fixture.dir.path(), "");
    let recovered = refresh(failed, &fixture.source);

    assert_eq!(recovered.error, None);
    assert!(recovered.refreshed_at > Some(read_at));
}

#[test]
fn says_that_task_was_not_found() {
    let mut fixture = Fixture::new();
    fixture.source.task = fixture.dir.path().join("missing");

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::TaskNotFound);
    let message = error.to_string();
    assert!(message.contains("missing"), "{message}");
}

#[test]
fn says_that_the_output_could_not_be_understood() {
    let fixture = Fixture::new();
    fs::write(&fixture.source.task, "#!/bin/sh\necho 'not json'\n").unwrap();

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::BadOutput);
}

#[test]
fn reads_every_annotation_with_its_line_breaks() {
    let fixture = Fixture::new();
    fixture.add(&["annotated"]);
    let body = "## 제목\n\n- 첫째 줄\n  들여쓴 줄";
    fixture.task(&["1", "annotate", "--", body]);
    fixture.task(&["1", "annotate", "--", "comment"]);

    let state = fixture.refresh();

    let annotations: Vec<&str> = task(&state, "annotated")
        .annotations
        .iter()
        .map(|annotation| annotation.description.as_str())
        .collect();
    assert_eq!(annotations, [body, "comment"]);
}

#[test]
fn says_what_each_dependency_is_even_when_it_is_not_listed() {
    let fixture = Fixture::new();
    fixture.add(&["listed"]);
    fixture.add(&["wait:2099-01-01", "waiting"]);
    fixture.add(&["finished"]);
    fixture.add(&["depends:1,2,3", "dependent"]);
    fixture.task(&["3", "done"]);

    let state = fixture.refresh();

    let mut dependencies: Vec<(&str, &str)> = task(&state, "dependent")
        .dependencies
        .iter()
        .map(|dependency| (dependency.description.as_str(), dependency.status.as_str()))
        .collect();
    dependencies.sort_unstable();
    assert_eq!(
        dependencies,
        [
            ("finished", "completed"),
            ("listed", "pending"),
            ("waiting", "pending"),
        ]
    );
    assert!(task(&state, "listed").dependencies.is_empty());
}

#[test]
fn reads_the_dates_in_local_time() {
    let fixture = Fixture::new();
    fixture.add(&[
        "entry:2027-01-01T08:00",
        "scheduled:2027-01-03T10:00",
        "until:2099-01-04T11:00",
        "dated",
    ]);
    fixture.task(&["1", "modify", "start:2027-01-02T09:00"]);
    fixture.add(&["wait:2020-01-05T12:00", "waited"]);

    let state = fixture.refresh();

    let local = |date: Option<chrono::DateTime<chrono::Local>>| {
        date.map(|date| date.format("%Y-%m-%d %H:%M").to_string())
    };
    let dated = task(&state, "dated");
    assert_eq!(local(dated.entry).as_deref(), Some("2027-01-01 08:00"));
    assert_eq!(local(dated.start).as_deref(), Some("2027-01-02 09:00"));
    assert_eq!(local(dated.scheduled).as_deref(), Some("2027-01-03 10:00"));
    assert_eq!(local(dated.until).as_deref(), Some("2099-01-04 11:00"));
    assert!(dated.modified.is_some());
    assert_eq!(dated.wait, None);
    let waited = task(&state, "waited");
    assert_eq!(local(waited.wait).as_deref(), Some("2020-01-05 12:00"));
}

#[test]
fn applies_the_active_context_as_next_does() {
    let fixture = Fixture::new();
    fixture.add(&["project:home", "at home"]);
    fixture.add(&["+errand", "errand"]);
    fixture.add(&["elsewhere"]);
    fixture.add(&["project:home", "wait:2099-01-01", "waiting at home"]);
    fixture.task(&["context", "define", "chores", "project:home or +errand"]);
    fixture.task(&["context", "chores"]);

    let listed = uuids(&fixture.refresh());

    assert_eq!(listed.len(), 2);
    assert_eq!(listed, fixture.next());
}

#[test]
fn a_context_change_shows_at_the_next_refresh() {
    let fixture = Fixture::new();
    fixture.add(&["+a", "first"]);
    fixture.add(&["+b", "second"]);
    fixture.task(&["context", "define", "a", "+a"]);
    fixture.task(&["context", "define", "b", "+b"]);
    let off = fixture.refresh();
    assert_eq!((off.context.as_deref(), off.tasks.len()), (None, 2));

    for (name, description) in [("a", "first"), ("b", "second")] {
        fixture.task(&["context", name]);
        let state = refresh(off.clone(), &fixture.source);
        assert_eq!(state.context.as_deref(), Some(name));
        assert_eq!(uuids(&state), [task(&off, description).uuid.clone()]);
    }

    fixture.task(&["context", "none"]);
    let state = fixture.refresh();
    assert_eq!((state.context, state.tasks.len()), (None, 2));
}

/// `task` before 2.6 stored a Context as `context.<name>`, without `.read`.
#[test]
fn applies_a_context_defined_without_a_read_filter_of_its_own() {
    let fixture = Fixture::new();
    write_taskrc(fixture.dir.path(), "context.old=+a or +b\ncontext=old\n");
    for tag in ["+a", "+b", "+c"] {
        // Without `rc.context=`, `add` would try to apply the Context to the new Task.
        fixture.add(&["rc.context=", tag, "task"]);
    }

    let listed = uuids(&fixture.refresh());

    assert_eq!(listed.len(), 2);
    assert_eq!(listed, fixture.next());
}

#[test]
fn leaves_the_context_out_when_the_next_report_does() {
    let fixture = Fixture::new();
    write_taskrc(fixture.dir.path(), "report.next.context=0\n");
    fixture.add(&["+a", "inside"]);
    fixture.add(&["outside"]);
    fixture.task(&["context", "define", "a", "+a"]);
    fixture.task(&["context", "a"]);

    let listed = uuids(&fixture.refresh());

    assert_eq!(listed.len(), 2);
    assert_eq!(listed, fixture.next());
}
