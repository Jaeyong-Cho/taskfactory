//! Runs the real `task` on a temporary database; Windows has no native `task`.
#![cfg(unix)]

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use chrono::Local;
use serde_json::Value;
use taskfactory::change::{Change, Seen};
use taskfactory::refresh::{
    Config, ErrorKind, PAGE_SIZE, State, Summary, Task, changed, file, find, page, refresh,
};
use taskfactory::setup::Setup;
use tempfile::TempDir;

/// A Source backed by a temporary database. Its `task` is a script that pins `TASKRC` and
/// `TASKDATA`, so nothing here can reach the user's own Tasks.
struct Fixture {
    dir: TempDir,
    /// The script.
    program: PathBuf,
    config: Config,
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
        write_script(
            &script,
            &format!(
                "TASKRC='{0}/taskrc' TASKDATA='{0}/data' exec task \"$@\"",
                root.display()
            ),
        );
        let config = Config {
            file: root.join("config.toml"),
            machine: None,
            local_task: script.clone(),
            home: None,
            ssh: "ssh".into(),
            copies: root.join("copies"),
            timeout: Duration::from_secs(20),
        };
        Self {
            program: script,
            config,
            dir,
        }
    }

    /// Points the app at `host`, whose `task` is this fixture's, reached through a script that
    /// stands in for `ssh`: it records its arguments and, as `ssh` does, has a shell run the
    /// words after the host joined by spaces.
    fn over_ssh(&mut self, host: &str) {
        let program = self.program.display();
        fs::write(
            &self.config.file,
            format!("host = '{host}'\ntask = \"{program}\"\n"),
        )
        .unwrap();
        let args = self.dir.path().join("ssh-args");
        self.stand_in_for_ssh(&format!(
            "printf '%s\\n' \"$@\" >> '{}'\nwhile [ \"$1\" != -- ]; do shift; done\nshift 2\nexec sh -c \"$*\"",
            args.display()
        ));
    }

    fn stand_in_for_ssh(&mut self, script: &str) {
        let ssh = self.dir.path().join("ssh");
        write_script(&ssh, script);
        self.config.ssh = ssh;
    }

    /// Runs `task` as the user would in a terminal and returns what it printed.
    fn task(&self, args: &[&str]) -> String {
        let output = Command::new(&self.program)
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
        refresh(State::default(), &self.config)
    }

    /// Refreshes and loads every page, so every listed Task in full.
    fn load(&self) -> Vec<Task> {
        let state = self.refresh();
        assert_eq!(state.error, None);
        uuids(&state)
            .chunks(PAGE_SIZE)
            .flat_map(|uuids| page(&self.config, uuids, &state.blocking).unwrap())
            .collect()
    }

    /// The UUID of the Task with this description.
    fn uuid(&self, description: &str) -> String {
        let tasks = database(self);
        let task = tasks.iter().find(|task| task["description"] == description);
        task.unwrap()["uuid"].as_str().unwrap().to_owned()
    }
}

/// An executable shell script at `path`. Another process writes it: were it open for writing here,
/// a program that another test starts meanwhile would inherit it, and Linux refuses to run it.
fn write_script(path: &Path, body: &str) {
    let status = Command::new("/bin/sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\n%s\n' "$2" >"$1" && chmod 755 "$1""#,
            "sh",
        ])
        .arg(path)
        .arg(body)
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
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
    state
        .summaries
        .iter()
        .map(|task| task.uuid.clone())
        .collect()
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

    let mut state = fixture.refresh();
    state.summaries.retain(|task| !task.completed());
    let listed = uuids(&state);

    assert_eq!(listed.len(), 29);
    assert_eq!(listed, fixture.next());
}

fn descriptions(tasks: &[Task]) -> Vec<&str> {
    let tasks = tasks.iter();
    tasks.map(|task| task.description.as_str()).collect()
}

#[test]
fn lists_completed_tasks_after_the_open_ones_the_last_completed_first() {
    let fixture = Fixture::new();
    for description in ["open", "older", "newer", "deleted"] {
        fixture.add(&[description]);
    }
    fixture.task(&["2", "done", "end:2026-01-01T09:00"]);
    fixture.task(&["3", "done", "end:2026-01-02T09:00"]);
    fixture.task(&["4", "delete"]);

    let tasks = fixture.load();

    assert_eq!(descriptions(&tasks), ["open", "newer", "older"]);
    let completed: Vec<bool> = tasks.iter().map(|task| task.summary.completed()).collect();
    assert_eq!(completed, [false, true, true]);
    let end = task(&tasks, "older").summary.end.expect("a time");
    assert_eq!(end.format("%Y-%m-%d %H:%M").to_string(), "2026-01-01 09:00");
}

#[test]
fn the_context_narrows_completed_tasks_too() {
    let fixture = Fixture::new();
    fixture.add(&["+a", "inside"]);
    fixture.add(&["+b", "also inside"]);
    fixture.add(&["outside"]);
    fixture.task(&["1-3", "done"]);
    fixture.task(&["context", "define", "ab", "+a or +b"]);
    fixture.task(&["context", "ab"]);

    let tasks = fixture.load();
    let mut listed = descriptions(&tasks);

    listed.sort_unstable();
    assert_eq!(listed, ["also inside", "inside"]);
}

#[test]
fn lists_a_completed_task_once_when_next_lists_it_as_well() {
    let fixture = Fixture::new();
    write_taskrc(
        fixture.dir.path(),
        "report.next.filter=status.not:deleted\n",
    );
    fixture.add(&["open"]);
    fixture.add(&["finished"]);
    fixture.task(&["2", "done"]);

    let tasks = fixture.load();
    let mut listed = descriptions(&tasks);

    listed.sort_unstable();
    assert_eq!(listed, ["finished", "open"]);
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
        write_script(&hook, &format!("touch '{}'", marker.display()));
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

    let tasks = fixture.load();

    let full = &tasks[0];
    assert_eq!(full.description, "한글 설명");
    assert_eq!(full.summary.project, "home.garden");
    assert_eq!(full.summary.tags, ["outdoor", "spring"]);
    assert_eq!(full.priority, "H");
    // Typed as local time, so it reads back the same in any time zone.
    let due = full.due.unwrap().format("%Y-%m-%d %H:%M").to_string();
    assert_eq!(due, "2027-01-02 09:30");
    assert!(full.urgency > tasks[1].urgency);

    let bare = &tasks[1];
    assert_eq!(
        (bare.summary.project.as_str(), bare.priority.as_str()),
        ("", "")
    );
    assert!(bare.summary.tags.is_empty() && bare.due.is_none());
}

fn task<'a>(tasks: &'a [Task], description: &str) -> &'a Task {
    tasks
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
    fixture.add(&["depends:1", "finished early"]);
    fixture.task(&["finished early", "done"]);

    let tasks = fixture.load();

    let marks = |description| {
        let task = task(&tasks, description);
        (task.summary.active(), task.blocked)
    };
    assert_eq!(marks("started"), (true, false));
    assert_eq!(marks("blocked"), (false, true));
    assert_eq!(marks("blocked by waiting"), (false, true));
    assert_eq!(marks("freed"), (false, false));
    assert_eq!(marks("finished early"), (false, false));
}

#[test]
fn marks_the_tasks_that_block_an_open_one() {
    let fixture = Fixture::new();
    fixture.add(&["blocker"]);
    fixture.add(&["depends:1", "dependent"]);
    fixture.add(&["blocker of waiting"]);
    fixture.add(&["depends:3", "wait:2099-01-01", "waiting"]);
    fixture.add(&["no longer needed"]);
    fixture.add(&["depends:5", "finished early"]);
    fixture.add(&["finished blocker"]);
    fixture.add(&["depends:7", "freed"]);
    fixture.add(&["plain"]);
    fixture.task(&["finished early", "done"]);
    fixture.task(&["finished blocker", "done"]);

    let tasks = fixture.load();

    let blocking = |description| task(&tasks, description).blocking;
    assert!(blocking("blocker"));
    assert!(blocking("blocker of waiting"));
    assert!(!blocking("no longer needed"));
    assert!(!blocking("finished blocker"));
    assert!(!blocking("plain"));
}

#[test]
fn a_source_with_nothing_to_list_is_empty_without_an_error() {
    let state = Fixture::new().refresh();

    assert!(state.summaries.is_empty());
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

/// `task` reports every override it was started with before it says what is wrong.
#[test]
fn a_failed_read_leaves_out_the_overrides_that_task_reports() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.dir.path().join("taskrc")).unwrap();

    let message = fixture.refresh().error.expect("an error").to_string();

    let said: Vec<&str> = message.lines().skip(1).collect();
    let program = fixture.program.display();
    assert_eq!(
        said,
        [
            format!("{program}: exit status: 2").as_str(),
            "Cannot proceed without rc file.",
        ]
    );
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
    let failed = refresh(first.clone(), &fixture.config);

    assert!(failed.error.is_some());
    assert_eq!(uuids(&failed), uuids(&first));
    assert_eq!(failed.refreshed_at, Some(read_at));

    write_taskrc(fixture.dir.path(), "");
    let recovered = refresh(failed, &fixture.config);

    assert_eq!(recovered.error, None);
    assert!(recovered.refreshed_at > Some(read_at));
}

#[test]
fn notices_every_change_and_nothing_else() {
    let fixture = Fixture::new();
    fixture.add(&["first"]);
    fixture.add(&["second"]);
    let first = fixture.uuid("first");
    let second = fixture.uuid("second");
    let mut state = fixture.refresh();
    assert_eq!(changed(&state, &fixture.config), Ok(false));

    // Most fall within the same second, in which `modified` stays the same.
    for change in [
        &["add", "third"][..],
        &[&first, "annotate", "note"],
        &[&first, "modify", "+tag"],
        &[&first, "start"],
        &[&second, "modify", "depends:1"],
        &[&first, "done"],
        &[&second, "delete"],
    ] {
        fixture.task(change);
        assert_eq!(changed(&state, &fixture.config), Ok(true), "{change:?}");
        state = fixture.refresh();
        assert_eq!(changed(&state, &fixture.config), Ok(false), "{change:?}");
    }
}

#[test]
fn notices_the_first_task_of_an_ssh_host() {
    let mut fixture = Fixture::new();
    fixture.over_ssh("host");
    let state = fixture.refresh();
    assert_eq!(changed(&state, &fixture.config), Ok(false));

    fixture.add(&["first"]);

    assert_eq!(changed(&state, &fixture.config), Ok(true));
}

#[test]
fn says_that_task_was_not_found() {
    let mut fixture = Fixture::new();
    fixture.config.local_task = fixture.dir.path().join("missing");

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::TaskNotFound);
    let message = error.to_string();
    assert!(message.contains("missing"), "{message}");
}

#[test]
fn says_that_the_output_could_not_be_understood() {
    let fixture = Fixture::new();
    write_script(&fixture.program, "echo 'not json'");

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

    let tasks = fixture.load();

    let annotations = &task(&tasks, "annotated").annotations;
    let added = annotations[0].entry.expect("a time");
    assert!((Local::now() - added).num_seconds().abs() < 60);
    let annotations: Vec<&str> = annotations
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

    let tasks = fixture.load();

    let mut dependencies: Vec<(&str, &str)> = task(&tasks, "dependent")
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
    assert!(task(&tasks, "listed").dependencies.is_empty());
}

#[test]
fn counts_the_finished_dependencies_as_progress() {
    let fixture = Fixture::new();
    fixture.add(&["open"]);
    fixture.add(&["finished"]);
    fixture.add(&["depends:1,2", "dependent"]);
    fixture.task(&["2", "done"]);

    let tasks = fixture.load();

    assert_eq!(task(&tasks, "dependent").progress(), Some((1, 2)));
    assert_eq!(task(&tasks, "open").progress(), None);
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

    let tasks = fixture.load();

    let local = |date: Option<chrono::DateTime<chrono::Local>>| {
        date.map(|date| date.format("%Y-%m-%d %H:%M").to_string())
    };
    let dated = task(&tasks, "dated");
    assert_eq!(
        local(dated.summary.entry).as_deref(),
        Some("2027-01-01 08:00")
    );
    assert_eq!(
        local(dated.summary.start).as_deref(),
        Some("2027-01-02 09:00")
    );
    assert_eq!(local(dated.scheduled).as_deref(), Some("2027-01-03 10:00"));
    assert_eq!(local(dated.until).as_deref(), Some("2099-01-04 11:00"));
    assert!(dated.modified.is_some());
    assert_eq!(dated.wait, None);
    let waited = task(&tasks, "waited");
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
    assert_eq!((off.context.as_deref(), off.summaries.len()), (None, 2));

    for (name, description) in [("a", "first"), ("b", "second")] {
        fixture.task(&["context", name]);
        let state = refresh(off.clone(), &fixture.config);
        assert_eq!(state.context.as_deref(), Some(name));
        assert_eq!(uuids(&state), [fixture.uuid(description)]);
    }

    fixture.task(&["context", "none"]);
    let state = fixture.refresh();
    assert_eq!((state.context, state.summaries.len()), (None, 2));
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

#[test]
fn lists_the_tasks_of_an_ssh_host_without_waiting_for_input() {
    let mut fixture = Fixture::new();
    fixture.add(&["remote"]);
    fixture.over_ssh("my-alias");
    // Only the configuration file leads to the database.
    fixture.config.local_task = "no-task".into();

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert_eq!(uuids(&state), fixture.next());
    let args = fs::read_to_string(fixture.dir.path().join("ssh-args")).unwrap();
    for arg in ["BatchMode=yes", "ConnectTimeout=10", "my-alias"] {
        assert!(args.lines().any(|line| line == arg), "{arg}: {args}");
    }
}

#[test]
fn a_context_filter_and_a_task_path_survive_the_remote_shell() {
    let mut fixture = Fixture::new();
    fixture.add(&["project:home", "at home"]);
    fixture.add(&["+errand", "errand"]);
    fixture.add(&["elsewhere"]);
    fixture.task(&["context", "define", "chores", "project:home or +errand"]);
    fixture.task(&["context", "chores"]);
    let renamed = fixture.dir.path().join("it's $HOME task");
    fs::rename(&fixture.program, &renamed).unwrap();
    fixture.program = renamed;
    fixture.over_ssh("host");

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert_eq!(state.context.as_deref(), Some("chores"));
    assert_eq!(state.summaries.len(), 2);
    assert_eq!(uuids(&state), fixture.next());
}

/// The error of a refresh whose `ssh` runs `script` instead of connecting.
fn ssh_error(script: &str) -> (ErrorKind, String) {
    let mut fixture = Fixture::new();
    fixture.over_ssh("my-alias");
    fixture.stand_in_for_ssh(script);
    let error = fixture.refresh().error.expect("an error");
    (error.kind, error.to_string())
}

#[test]
fn tells_why_ssh_failed() {
    for (said, expected) in [
        (
            "ssh: connect to host my-alias port 22: Connection refused",
            ErrorKind::Connection,
        ),
        (
            "ssh: connect to host my-alias port 22: Permission denied",
            ErrorKind::Connection,
        ),
        (
            "me@my-alias: Permission denied (publickey).",
            ErrorKind::Authentication,
        ),
        ("Host key verification failed.", ErrorKind::HostKey),
    ] {
        let (kind, message) = ssh_error(&format!("echo '{said}' >&2; exit 255"));

        assert_eq!(kind, expected, "{said}");
        assert!(
            message.contains(said) && message.contains("my-alias"),
            "{message}"
        );
    }
}

#[test]
fn says_that_the_host_has_no_task() {
    let mut fixture = Fixture::new();
    fixture.program = fixture.dir.path().join("missing");
    fixture.over_ssh("my-alias");

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::RemoteTaskNotFound);
    let message = error.to_string();
    assert!(message.contains("missing"), "{message}");
}

/// Attaches to a host whose `task` the configuration does not name. Its shell has nothing on
/// the `PATH` but `env`, and a directory of the fixture stands in for Homebrew's, which this
/// computer may really have.
fn over_ssh_without_a_path(fixture: &mut Fixture) -> PathBuf {
    let root = fixture.dir.path().to_owned();
    let (bin, brew) = (root.join("bin"), root.join("brew"));
    fs::create_dir(&bin).unwrap();
    fs::create_dir(&brew).unwrap();
    std::os::unix::fs::symlink("/usr/bin/env", bin.join("env")).unwrap();
    fs::write(&fixture.config.file, "host = 'my-alias'\n").unwrap();
    fixture.stand_in_for_ssh(&format!(
        "while [ \"$1\" != -- ]; do shift; done\nshift 2\n\
         line=$(printf '%s' \"$*\" | sed 's|/opt/homebrew/bin:/usr/local/bin|{}|')\n\
         PATH='{}' exec /bin/sh -c \"$line\"",
        brew.display(),
        bin.display()
    ));
    brew
}

#[test]
fn finds_a_homebrew_task_on_a_host_whose_path_lacks_it() {
    let mut fixture = Fixture::new();
    fixture.add(&["remote"]);
    let brew = over_ssh_without_a_path(&mut fixture);
    write_script(
        &brew.join("task"),
        &format!(
            "PATH='{}' exec '{}' \"$@\"",
            std::env::var("PATH").unwrap(),
            fixture.program.display()
        ),
    );

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert_eq!(uuids(&state), fixture.next());
    assert_eq!(state.setup, None);
}

#[test]
fn offers_to_install_on_a_host_without_task_until_a_refresh_succeeds() {
    let mut fixture = Fixture::new();
    let brew = over_ssh_without_a_path(&mut fixture);

    let state = fixture.refresh();

    assert_eq!(
        state.error.as_ref().unwrap().kind,
        ErrorKind::RemoteTaskNotFound
    );
    assert_eq!(state.setup, Some(Setup::new(Some("my-alias".into()), true)));
    write_script(&brew.join("task"), "exit 0");
    assert_eq!(refresh(state, &fixture.config).setup, None);
}

#[test]
fn offers_to_make_a_missing_taskrc() {
    let mut fixture = Fixture::new();
    let script = fixture.dir.path().join("no-rc");
    write_script(
        &script,
        "echo 'Cannot proceed without rc file.' >&2; exit 2",
    );
    fixture.config.local_task = script;

    let state = fixture.refresh();

    assert_eq!(state.error.unwrap().kind, ErrorKind::NoTaskrc);
    assert_eq!(state.setup, Some(Setup::new(None, false)));
}

#[test]
fn says_that_ssh_was_not_found() {
    let mut fixture = Fixture::new();
    fixture.over_ssh("my-alias");
    fixture.config.ssh = fixture.dir.path().join("no-ssh");

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::SshNotFound);
}

#[test]
fn gives_up_on_a_source_that_does_not_answer() {
    let mut fixture = Fixture::new();
    fixture.over_ssh("my-alias");
    fixture.stand_in_for_ssh("exec sleep 30");
    fixture.config.timeout = Duration::from_millis(500);
    let started = Instant::now();

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_task_path_under_the_home_directory_is_found_on_the_host() {
    let mut fixture = Fixture::new();
    fixture.add(&["remote"]);
    let renamed = fixture.dir.path().join("it's $HOME task");
    fs::rename(&fixture.program, &renamed).unwrap();
    fixture.program = renamed;
    fixture.over_ssh("host");
    fs::write(
        &fixture.config.file,
        "host = 'host'\ntask = \"~/it's $HOME task\"\n",
    )
    .unwrap();
    // The host has a home directory of its own.
    let home = fixture.dir.path().display();
    fixture.stand_in_for_ssh(&format!(
        "while [ \"$1\" != -- ]; do shift; done\nshift 2\nHOME='{home}' exec sh -c \"$*\""
    ));

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert_eq!(uuids(&state), fixture.next());
}

#[test]
fn a_task_path_under_the_home_directory_is_found_on_this_computer() {
    let mut fixture = Fixture::new();
    fixture.add(&["local"]);
    fixture.config.home = Some(fixture.dir.path().to_path_buf());
    fs::write(&fixture.config.file, "task = '~/task'\n").unwrap();
    // Only the configuration file leads to the database.
    fixture.config.local_task = "no-task".into();

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert_eq!(uuids(&state), fixture.next());
}

#[test]
fn counts_a_completed_task_from_creation_to_completion_and_an_active_one_from_its_start_to_now() {
    let fixture = Fixture::new();
    fixture.add(&["running"]);
    fixture.add(&["entry:2027-01-02T09:00", "finished"]);
    fixture.add(&["never started"]);
    fixture.task(&["1", "modify", "start:2027-01-02T09:00"]);
    fixture.task(&["2", "done", "end:2027-01-02T11:30"]);

    let tasks = fixture.load();

    let now = |hm: &str| {
        use chrono::TimeZone as _;
        let at =
            chrono::NaiveDateTime::parse_from_str(&format!("2027-01-02T{hm}"), "%Y-%m-%dT%H:%M");
        chrono::Local.from_local_datetime(&at.unwrap()).unwrap()
    };
    let minutes = |name: &str, at: &str| {
        task(&tasks, name)
            .summary
            .elapsed(now(at))
            .map(|d| d.num_minutes())
    };
    assert_eq!(minutes("running", "10:15"), Some(75));
    assert_eq!(minutes("finished", "23:00"), Some(150));
    assert_eq!(minutes("never started", "10:15"), None);
}

fn summary<'a>(state: &'a State, uuid: &str) -> &'a Summary {
    state
        .summaries
        .iter()
        .find(|task| task.uuid == uuid)
        .unwrap()
}

#[test]
fn reads_a_summary_whatever_its_project_and_tags_look_like() {
    let fixture = Fixture::new();
    // Settings of the user's that would move the report's columns.
    write_taskrc(fixture.dir.path(), "row.padding=2\nindent.report=3\n");
    let long_project = format!("{} 끝", "아주긴프로젝트".repeat(30));
    let long_tags: Vec<String> = (0..12)
        .map(|i| format!("very_long_tag_name_{i:02}"))
        .collect();
    fixture.add(&["project:집 안  일", "+하나", "+two", "+three", "spaced"]);
    let project = format!("project:{long_project}");
    let tags: Vec<String> = long_tags.iter().map(|tag| format!("+{tag}")).collect();
    let mut long = vec![project.as_str()];
    long.extend(tags.iter().map(String::as_str));
    long.push("long");
    fixture.add(&long);
    fixture.add(&["bare"]);

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    let spaced = summary(&state, &fixture.uuid("spaced"));
    assert_eq!(spaced.project, "집 안  일");
    let mut tags = spaced.tags.clone();
    tags.sort_unstable();
    assert_eq!(tags, ["three", "two", "하나"]);
    let long = summary(&state, &fixture.uuid("long"));
    assert_eq!(long.project, long_project);
    assert_eq!(long.tags, long_tags);
    let bare = summary(&state, &fixture.uuid("bare"));
    assert_eq!(bare.project, "");
    assert!(bare.tags.is_empty());
    assert!(bare.entry.is_some() && bare.start.is_none() && bare.end.is_none());
    assert!(!bare.active() && !bare.completed());
}

#[test]
fn reads_past_the_blank_lines_of_a_sort_with_a_break() {
    let fixture = Fixture::new();
    write_taskrc(fixture.dir.path(), "report.next.sort=project+/\n");
    for project in ["project:a", "project:b", "project:c"] {
        fixture.add(&[project, "task"]);
    }

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    let projects: Vec<&str> = state.summaries.iter().map(|t| t.project.as_str()).collect();
    assert_eq!(projects, ["a", "b", "c"]);
}

#[test]
fn a_report_that_fails_with_a_reason_is_not_taken_for_an_empty_one() {
    let fixture = Fixture::new();
    write_taskrc(fixture.dir.path(), "report.next.filter=(\n");

    let error = fixture.refresh().error.expect("an error");

    assert_eq!(error.kind, ErrorKind::Other);
}

#[test]
fn a_page_holds_only_the_requested_tasks_in_the_requested_order() {
    let fixture = Fixture::new();
    for description in ["first", "second", "third"] {
        fixture.add(&[description]);
    }
    let gone = "00000000-0000-0000-0000-000000000000".to_owned();
    let asked = [fixture.uuid("third"), gone, fixture.uuid("first")];

    let tasks = page(&fixture.config, &asked, &HashSet::new()).unwrap();

    assert_eq!(descriptions(&tasks), ["third", "first"]);
}

#[test]
fn a_page_of_nothing_runs_nothing() {
    let mut fixture = Fixture::new();
    fixture.config.local_task = fixture.dir.path().join("missing");

    let tasks = page(&fixture.config, &[], &HashSet::new()).unwrap();

    assert!(tasks.is_empty());
}

#[test]
fn finds_a_title_or_an_annotation_literally_ignoring_case() {
    let fixture = Fixture::new();
    for description in [
        "Water the Garden",
        "it's here",
        "say \"hi\" now",
        "call (urgent",
        "this or that",
        "annotated",
        "plain",
    ] {
        fixture.add(&["--", description]);
    }
    // `add` reads a backslash as an escape, so this one is imported as it is.
    let file = fixture.dir.path().join("import.json");
    fs::write(
        &file,
        r#"[{"description":"back\\slash","status":"pending"}]"#,
    )
    .unwrap();
    fixture.task(&["import", file.to_str().unwrap()]);
    let annotated = fixture.uuid("annotated");
    fixture.task(&[&annotated, "annotate", "--", "Ask the GARDENER"]);

    for (text, expected) in [
        ("gARDEN", &["Water the Garden", "annotated"][..]),
        ("it's", &["it's here"]),
        // Quotes around the whole text would be stripped by `task`.
        ("say \"hi", &["say \"hi\" now"]),
        ("(urg", &["call (urgent"]),
        ("k\\s", &["back\\slash"]),
        (" or ", &["this or that"]),
        ("no such text", &[]),
    ] {
        let expected: HashSet<String> = expected.iter().map(|d| fixture.uuid(d)).collect();

        assert_eq!(find(&fixture.config, text).unwrap(), expected, "{text}");
    }
}

#[test]
fn a_searched_text_survives_the_remote_shell() {
    let mut fixture = Fixture::new();
    fixture.add(&["--", "it's \"two words\" $HOME"]);
    fixture.add(&["other"]);
    let expected = HashSet::from([fixture.uuid("it's \"two words\" $HOME")]);
    fixture.over_ssh("host");

    let found = find(&fixture.config, "it's \"two words\" $HOME").unwrap();

    assert_eq!(found, expected);
}

#[test]
fn no_run_exports_without_naming_tasks() {
    let mut fixture = Fixture::new();
    fixture.add(&["first"]);
    fixture.add(&["depends:1", "second"]);
    let log = fixture.dir.path().join("task-args");
    let recorder = fixture.dir.path().join("recorder");
    write_script(
        &recorder,
        &format!(
            "echo \"$*\" >> '{}'\nexec '{}' \"$@\"",
            log.display(),
            fixture.program.display()
        ),
    );
    fixture.config.local_task = recorder;
    let second = fixture.uuid("second");

    let state = fixture.refresh();
    let tasks = page(
        &fixture.config,
        std::slice::from_ref(&second),
        &state.blocking,
    )
    .unwrap();

    assert_eq!(descriptions(&tasks), ["second"]);
    assert!(tasks[0].blocked);
    let log = fs::read_to_string(log).unwrap();
    let (all, exports): (Vec<Vec<&str>>, Vec<Vec<&str>>) = log
        .lines()
        .map(|line| line.split(' ').collect::<Vec<_>>())
        .filter(|args| args.contains(&"export"))
        .partition(|args| args.contains(&"status.any:"));
    // The refresh reads all Tasks once, saying so, to tell what has changed.
    assert_eq!(all.len(), 1, "{log}");
    // The page, then its dependency.
    assert_eq!(exports.len(), 2, "{log}");
    for args in exports {
        let named = &args[args.len() - 2];
        assert_eq!(named.len(), 36, "{log}");
    }
}

#[test]
fn an_empty_source_is_no_error_when_ssh_prints_a_warning() {
    let mut fixture = Fixture::new();
    fixture.over_ssh("host");
    fixture.stand_in_for_ssh(
        "echo 'WARNING: a banner' >&2\nwhile [ \"$1\" != -- ]; do shift; done\nshift 2\nexec sh -c \"$*\"",
    );

    let state = fixture.refresh();

    assert_eq!(state.error, None);
    assert!(state.summaries.is_empty());
}

/// Adds the machine `second`, whose Tasks are those of `other`, after the SSH host of
/// `fixture`.
fn add_machine(fixture: &Fixture, other: &Fixture) {
    let mut text = fs::read_to_string(&fixture.config.file).unwrap();
    let program = other.program.display();
    text += &format!("[[machine]]\nname = 'second'\nhost = 'other'\ntask = '{program}'\n");
    fs::write(&fixture.config.file, text).unwrap();
}

#[test]
fn reads_the_tasks_of_the_attached_machine_the_first_by_default() {
    let (mut fixture, other) = (Fixture::new(), Fixture::new());
    fixture.add(&["on the first"]);
    other.add(&["on the second"]);
    fixture.over_ssh("first");
    add_machine(&fixture, &other);

    assert_eq!(fixture.refresh().machines, ["first", "second"]);
    assert_eq!(descriptions(&fixture.load()), ["on the first"]);

    fixture.config.machine = Some("second".into());
    assert_eq!(descriptions(&fixture.load()), ["on the second"]);
    let found = find(&fixture.config, "on the").unwrap();
    assert_eq!(found, HashSet::from([other.uuid("on the second")]));
}

#[test]
fn keeps_the_machines_listed_when_the_attached_one_cannot_be_read() {
    let (mut fixture, other) = (Fixture::new(), Fixture::new());
    fixture.over_ssh("first");
    add_machine(&fixture, &other);
    fixture.stand_in_for_ssh("exit 255");

    let state = fixture.refresh();

    assert_eq!(state.error.unwrap().kind, ErrorKind::Connection);
    assert_eq!(state.machines, ["first", "second"]);
}

#[test]
fn says_that_the_attached_machine_is_gone_from_the_file() {
    let (mut fixture, other) = (Fixture::new(), Fixture::new());
    other.add(&["on the second"]);
    fixture.over_ssh("first");
    add_machine(&fixture, &other);
    fixture.config.machine = Some("second".into());
    let state = fixture.refresh();
    fixture.over_ssh("first");

    let state = refresh(state, &fixture.config);

    assert_eq!(state.machines, ["first"]);
    assert_eq!(state.summaries.len(), 1);
    let error = state.error.unwrap();
    assert_eq!(error.kind, ErrorKind::BadConfig);
    assert!(error.to_string().contains("second"), "{error}");
}

#[test]
fn copies_a_file_from_the_ssh_host() {
    let mut fixture = Fixture::new();
    fixture.over_ssh("host");
    // The host has a home directory of its own.
    let home = fixture.dir.path().join("remote home");
    fs::create_dir(&home).unwrap();
    fixture.stand_in_for_ssh(&format!(
        "while [ \"$1\" != -- ]; do shift; done\nshift 2\nHOME='{}' exec sh -c \"$*\"",
        home.display()
    ));
    let name = "it's $HOME (1) 스크린샷.png";
    let bytes = [0x89, b'P', 0, 0xff, b'\n'];
    fs::write(home.join(name), bytes).unwrap();

    for path in [
        format!("~/{name}"),
        home.join(name).to_str().unwrap().to_owned(),
    ] {
        let copy = file(&fixture.config, &path).unwrap();

        assert!(copy.starts_with(&fixture.config.copies), "{copy:?}");
        assert_eq!(copy.file_name().unwrap(), name);
        assert_eq!(fs::read(&copy).unwrap(), bytes);
    }

    // A changed file is read anew.
    fs::write(home.join(name), "new").unwrap();
    let copy = file(&fixture.config, &format!("~/{name}")).unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"new");
}

#[test]
fn reads_a_file_of_this_computer_in_place() {
    let mut fixture = Fixture::new();
    fixture.config.home = Some(fixture.dir.path().into());
    let path = fixture.dir.path().join("a.png");
    fs::write(&path, "").unwrap();

    assert_eq!(file(&fixture.config, "~/a.png").unwrap(), path);
    assert_eq!(file(&fixture.config, path.to_str().unwrap()).unwrap(), path);
}

#[test]
fn says_which_file_could_not_be_read_and_why() {
    let mut fixture = Fixture::new();
    let error = file(&fixture.config, "/no/such.png").unwrap_err();
    assert_eq!(error.kind, ErrorKind::File);

    fixture.over_ssh("my-alias");
    let error = file(&fixture.config, "/no/such.png").unwrap_err();
    assert_eq!(error.kind, ErrorKind::File);
    let message = error.to_string();
    assert!(message.contains("my-alias: /no/such.png"), "{message}");
    assert!(message.contains("No such file"), "{message}");

    fixture.stand_in_for_ssh("echo 'Host key verification failed.' >&2; exit 255");
    let error = file(&fixture.config, "/no/such.png").unwrap_err();
    assert_eq!(error.kind, ErrorKind::HostKey);
}

/// Each Unseen Change as the title of its Task and what happened to it, the latest first.
fn unseen(seen: &Seen, state: &State) -> Vec<(String, Vec<Change>)> {
    let unseen = seen.unseen(&state.tasks).into_iter();
    unseen.map(|task| (task.title, task.changes)).collect()
}

fn entry(title: &str, changes: &[Change]) -> (String, Vec<Change>) {
    (title.to_owned(), changes.to_vec())
}

#[test]
fn every_kind_of_change_is_unseen() {
    let fixture = Fixture::new();
    for title in ["start", "stop", "done", "delete", "annotate", "due"] {
        fixture.add(&[title]);
    }
    fixture.task(&[&fixture.uuid("stop"), "start"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);
    assert_eq!(unseen(&seen, &first), []);

    let uuid = |title| fixture.uuid(title);
    let (start, stop, done) = (uuid("start"), uuid("stop"), uuid("done"));
    let (delete, annotate, due) = (uuid("delete"), uuid("annotate"), uuid("due"));
    fixture.add(&["create"]);
    fixture.task(&[&start, "start"]);
    fixture.task(&[&stop, "stop"]);
    fixture.task(&[&done, "done"]);
    fixture.task(&[&delete, "delete"]);
    fixture.task(&[&annotate, "annotate", "one"]);
    fixture.task(&[&annotate, "annotate", "two"]);
    fixture.task(&[&due, "modify", "due:2099-01-01"]);
    let mut listed = unseen(&seen, &refresh(first, &fixture.config));

    listed.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        listed,
        [
            entry("annotate", &[Change::Annotated(2)]),
            entry("create", &[Change::Created]),
            entry("delete", &[Change::Deleted]),
            entry("done", &[Change::Completed]),
            entry("due", &[Change::Due]),
            entry("start", &[Change::Started]),
            entry("stop", &[Change::Stopped]),
        ]
    );
}

#[test]
fn other_edits_and_a_context_switch_are_not_changes() {
    let fixture = Fixture::new();
    fixture.add(&["+a", "edited"]);
    fixture.add(&["blocker"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);

    let edited = fixture.uuid("edited");
    let blocker = format!("depends:{}", fixture.uuid("blocker"));
    fixture.task(&[
        &edited,
        "modify",
        "+tag",
        "priority:H",
        &blocker,
        "project:p",
    ]);
    fixture.task(&["context", "define", "work", "+nothing"]);
    fixture.task(&["context", "work"]);
    let state = refresh(first, &fixture.config);

    assert_eq!(state.context.as_deref(), Some("work"));
    assert_eq!(unseen(&seen, &state), []);
}

#[test]
fn a_task_back_as_it_was_last_seen_drops_out() {
    let fixture = Fixture::new();
    fixture.add(&["due:2099-01-01", "back"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);
    let uuid = fixture.uuid("back");

    fixture.task(&[&uuid, "start"]);
    fixture.task(&[&uuid, "modify", "due:2099-02-01"]);
    let changed = refresh(first, &fixture.config);
    assert_eq!(
        unseen(&seen, &changed),
        [entry("back", &[Change::Started, Change::Due])]
    );

    fixture.task(&[&uuid, "stop"]);
    fixture.task(&[&uuid, "modify", "due:2099-01-01"]);

    assert_eq!(unseen(&seen, &refresh(changed, &fixture.config)), []);
}

#[test]
fn compares_tasks_outside_the_context_and_leaves_the_source_unchanged() {
    let fixture = Fixture::new();
    fixture.task(&["context", "define", "a", "+a"]);
    fixture.task(&["context", "a"]);
    fixture.add(&["due:yesterday", "recur:daily", "recurring"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);
    // Added while the Context would give it the tag.
    fixture.task(&["rc.context=", "add", "outside"]);
    let before = database(&fixture);

    let state = refresh(first, &fixture.config);

    assert_eq!(database(&fixture), before);
    assert_eq!(
        unseen(&seen, &state),
        [entry("outside", &[Change::Created])]
    );
}

#[test]
fn the_latest_changed_task_comes_first_and_a_purged_one_keeps_its_title() {
    let fixture = Fixture::new();
    fixture.add(&["entry:2026-01-01", "purged"]);
    fixture.add(&["entry:2026-01-02", "older"]);
    fixture.add(&["entry:2026-01-03", "newer"]);
    let seen = Seen::new(&Default::default());
    let first = fixture.refresh();
    let titles = |seen: &Seen, state| {
        let listed = unseen(seen, state).into_iter();
        listed.map(|(title, _)| title).collect::<Vec<_>>()
    };
    assert_eq!(titles(&seen, &first), ["newer", "older", "purged"]);

    let seen = Seen::new(&first.tasks);
    let purged = fixture.uuid("purged");
    fixture.task(&[&purged, "delete"]);
    fixture.task(&[&purged, "purge"]);
    let state = refresh(first, &fixture.config);

    assert_eq!(unseen(&seen, &state), [entry("purged", &[Change::Deleted])]);
    let gone = &seen.unseen(&state.tasks)[0];
    assert!(gone.deleted);
    // When it went is not known.
    assert_eq!(gone.at, None);
}

#[test]
fn an_edit_that_is_not_a_change_moves_neither_the_line_nor_its_time() {
    let fixture = Fixture::new();
    fixture.add(&["entry:2026-01-01", "modified:2026-01-01", "old"]);
    fixture.add(&["entry:2026-01-01", "modified:2026-01-01", "stopped"]);
    fixture.task(&[&fixture.uuid("stopped"), "start"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);
    fixture.task(&[&fixture.uuid("old"), "annotate", "note"]);
    fixture.task(&[&fixture.uuid("stopped"), "stop"]);
    let changed = refresh(first, &fixture.config);
    let listed = |state: &State| {
        let unseen = seen.unseen(&state.tasks).into_iter();
        unseen.map(|task| (task.title, task.at)).collect::<Vec<_>>()
    };
    let before = listed(&changed);

    // `modified` is in whole seconds.
    std::thread::sleep(Duration::from_millis(1100));
    for title in ["old", "stopped"] {
        fixture.task(&[&fixture.uuid(title), "modify", "+tag", "priority:H"]);
    }

    assert_eq!(listed(&refresh(changed, &fixture.config)), before);
}

#[test]
fn a_seen_task_leaves_the_others_unseen_until_all_are_seen() {
    let fixture = Fixture::new();
    let first = fixture.refresh();
    let mut seen = Seen::new(&first.tasks);
    fixture.add(&["one"]);
    fixture.add(&["two"]);
    fixture.add(&["three"]);
    let state = refresh(first, &fixture.config);

    seen.see(&fixture.uuid("two"), &state.tasks);
    let mut listed = unseen(&seen, &state);
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        listed,
        [
            entry("one", &[Change::Created]),
            entry("three", &[Change::Created]),
        ]
    );

    seen.see_all(&state.tasks);
    assert_eq!(unseen(&seen, &state), []);
}

#[test]
fn an_unseen_task_marks_its_project_and_every_ancestor() {
    let fixture = Fixture::new();
    // A Context that leaves the changed Tasks out of the summaries.
    fixture.task(&["context", "define", "a", "+a"]);
    fixture.task(&["context", "a"]);
    let first = fixture.refresh();
    let seen = Seen::new(&first.tasks);
    fixture.task(&["rc.context=", "add", "project:home.garden", "deleted"]);
    let uuid = fixture.uuid("deleted");
    fixture.task(&["rc.context=", &uuid, "delete"]);

    let unseen = seen.unseen(&refresh(first, &fixture.config).tasks);

    for (project, marked) in [
        ("home", true),
        ("home.garden", true),
        ("home.garden.shed", false),
        ("hom", false),
        ("work", false),
    ] {
        assert_eq!(unseen[0].under(project), marked, "{project}");
    }
}

#[test]
fn a_state_names_the_machine_that_its_tasks_were_read_from() {
    let mut fixture = Fixture::new();
    let first = fixture.refresh();
    assert_eq!(first.machine, "This computer");

    // The file now lists another machine first, which cannot be reached.
    fixture.over_ssh("server");
    fixture.stand_in_for_ssh("exit 255");
    let failed = refresh(first, &fixture.config);

    assert_eq!(failed.machine, "This computer");
}

#[test]
fn every_task_is_read_with_when_it_is_scheduled_and_what_it_depends_on() {
    let fixture = Fixture::new();
    fixture.add(&["blocker"]);
    fixture.add(&["depends:1", "scheduled:2027-01-03T10:00", "planned"]);

    let state = fixture.refresh();

    let planned = &state.tasks[&fixture.uuid("planned")];
    let scheduled = planned.scheduled.map(|at| at.naive_local().to_string());
    assert_eq!(scheduled.as_deref(), Some("2027-01-03 10:00:00"));
    assert_eq!(planned.depends, [fixture.uuid("blocker")]);
}
