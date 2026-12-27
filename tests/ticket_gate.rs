//! Runs `scripts/ticket-gate.sh` with the real `task` on a temporary database and repository.
#![cfg(unix)]

use std::fs;
use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Repo(TempDir);

impl Repo {
    /// A repository without commits, and one ticket. Returns the ticket's uuid too.
    fn new() -> (Self, String) {
        let repo = Self(tempfile::tempdir().unwrap());
        fs::create_dir(repo.0.path().join("data")).unwrap();
        fs::write(repo.0.path().join("taskrc"), "").unwrap();
        repo.run("git", &["init", "-q"], "");
        let id = repo.add("taskfactory.a");
        (repo, id)
    }

    fn run(&self, program: &str, args: &[&str], input: &str) -> Output {
        let root = self.0.path();
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .env("TASKRC", root.join("taskrc"))
            .env("TASKDATA", root.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // The program may exit without reading its input.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn gate(&self, args: &[&str]) -> Output {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/ticket-gate.sh");
        self.run(script, args, "")
    }

    /// Whether the hook lets an agent run `command`.
    fn allows(&self, command: &str) -> bool {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/ticket-gate.sh");
        let input = json!({"tool_input": {"command": command}}).to_string();
        let output = self.run(script, &["bash"], &input);
        match output.status.code() {
            Some(0) => true,
            Some(2) => false,
            _ => panic!("{output:?}"),
        }
    }

    fn add(&self, project: &str) -> String {
        let project = format!("project:{project}");
        self.run("task", &["add", &project, "a ticket"], "");
        let tasks = self.export(&[&project]);
        tasks[0]["uuid"].as_str().unwrap().to_owned()
    }

    fn export(&self, filter: &[&str]) -> Value {
        let args = [&["rc.verbose=nothing"], filter, &["export"]].concat();
        serde_json::from_slice(&self.run("task", &args, "").stdout).unwrap()
    }

    fn commit(&self, file: &str, id: &str) {
        let path = self.0.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
        self.run("git", &["add", file], "");
        let message = format!("Change\n\nTicket: {id}");
        let identity = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
        let args = [&identity[..], &["commit", "-qm", &message]].concat();
        assert!(self.run("git", &args, "").status.success());
    }
}

#[test]
fn finish_keeps_a_copy_of_the_files_and_completes_the_ticket() {
    let (repo, id) = Repo::new();
    repo.commit("src/a.rs", &id);
    for name in ["the screen.PNG", "tests.log"] {
        fs::write(repo.0.path().join(name), name).unwrap();
    }

    let output = repo.gate(&[
        "finish",
        &id[..8],
        "Done: it works",
        "the screen.PNG",
        "tests.log",
    ]);

    assert!(output.status.success(), "{output:?}");
    let ticket = &repo.export(&[&id])[0];
    assert_eq!(ticket["status"], "completed");
    let text = ticket["annotations"][0]["description"].as_str().unwrap();
    let [note, image, log] = text.lines().collect::<Vec<_>>()[..] else {
        panic!("{text}");
    };
    assert_eq!(note, "Done: it works");
    assert_eq!(fs::read_to_string(image).unwrap(), "the screen.PNG");
    let log = log.strip_prefix("[tests.log](<").unwrap();
    let log = log.strip_suffix(">)").unwrap();
    assert_eq!(fs::read_to_string(log).unwrap(), "tests.log");
}

#[test]
fn finish_refuses_a_change_of_the_app_without_a_file() {
    let (repo, id) = Repo::new();
    repo.commit("src/a.rs", &id);

    let output = repo.gate(&["finish", &id, "Merged into develop"]);

    assert!(!output.status.success());
    let ticket = &repo.export(&[&id])[0];
    assert_eq!(ticket["status"], "pending");
    assert!(ticket["annotations"].is_null());

    // A file attached earlier counts.
    fs::write(repo.0.path().join("a.log"), "ok").unwrap();
    assert!(
        repo.gate(&["attach", &id, "Tests", "a.log"])
            .status
            .success()
    );
    assert!(repo.gate(&["finish", &id, "Done"]).status.success());
    assert_eq!(repo.export(&[&id])[0]["status"], "completed");
}

#[test]
fn finish_takes_other_work_without_a_file_but_not_without_an_outcome() {
    let (repo, id) = Repo::new();
    repo.commit("docs/a.md", &id);

    assert!(!repo.gate(&["finish", &id]).status.success());
    assert!(
        !repo
            .gate(&["finish", &id, "Done", "missing.png"])
            .status
            .success()
    );
    assert_eq!(repo.export(&[&id])[0]["status"], "pending");
    assert!(repo.gate(&["finish", &id, "Done"]).status.success());
    assert_eq!(repo.export(&[&id])[0]["status"], "completed");
}

#[test]
fn the_hook_refuses_the_target_directory_of_another_checkout() {
    let (repo, _) = Repo::new();
    let root = repo.0.path().canonicalize().unwrap();
    let root = root.display();

    for command in [
        format!("CARGO_TARGET_DIR={root}/target cargo test --release"),
        format!("export CARGO_TARGET_DIR=\"{root}/target\"; cargo build"),
        format!("cargo build --target-dir {root}/.claude/worktrees/a/target"),
        "CARGO_TARGET_DIR=../../../target cargo test".to_owned(),
    ] {
        assert!(!repo.allows(&command), "{command}");
    }
    for command in [
        "CARGO_TARGET_DIR=/tmp/a/target cargo test".to_owned(),
        format!("ls {root}/target"),
    ] {
        assert!(repo.allows(&command), "{command}");
    }
}

/// The hook clones files, which only APFS can.
#[cfg(target_os = "macos")]
#[test]
fn a_new_worktree_has_the_compiled_dependencies_but_not_the_app() {
    let (repo, id) = Repo::new();
    repo.commit("a", &id);
    for name in ["gpui", "taskfactory"] {
        let built = repo.0.path().join("target/release/build").join(name);
        fs::create_dir_all(&built).unwrap();
        fs::write(built.join("lib"), name).unwrap();
    }
    let hooks = concat!("core.hooksPath=", env!("CARGO_MANIFEST_DIR"), "/.githooks");

    let output = repo.run("git", &["-c", hooks, "worktree", "add", "w"], "");

    assert!(output.status.success(), "{output:?}");
    let built = repo.0.path().join("w/target/release/build");
    assert_eq!(fs::read_to_string(built.join("gpui/lib")).unwrap(), "gpui");
    assert!(!built.join("taskfactory").exists());
}

#[test]
fn the_hook_refuses_only_task_done_on_a_ticket_of_this_repo() {
    let (repo, id) = Repo::new();
    let other = repo.add("advisor.b");

    for command in [
        format!("task rc.confirmation=off {id} done"),
        format!("git merge x && task {} done", &id[..8]),
        "for i in a b; do task $i done; done".to_owned(),
        "cd x\ntask 1 done".to_owned(),
    ] {
        assert!(!repo.allows(&command), "{command}");
    }
    for command in [
        format!("task rc.confirmation=off {other} done"),
        format!("task {id} annotate -- \"it is done now\""),
        format!("scripts/ticket-gate.sh finish {id} \"task is done\""),
        "for i in a b; do task $i start; done".to_owned(),
        "for i in a b; do task $i start\ndone".to_owned(),
        format!("git commit -m 'Refuse task {id} done'"),
        "cargo test".to_owned(),
    ] {
        assert!(repo.allows(&command), "{command}");
    }
}
