//! The configuration file. Needs neither `task` nor a shell, so it also runs on Windows.

use std::fs;
use std::time::Duration;

use taskfactory::refresh::{Config, Error, ErrorKind, State, refresh};
use tempfile::TempDir;

/// A configuration on a computer with no `task` of its own, as on Windows. Neither program
/// it could run exists, so the error says which one the file led to.
fn config(dir: &TempDir, text: Option<&str>) -> Config {
    let file = dir.path().join("config.toml");
    if let Some(text) = text {
        fs::write(&file, text).unwrap();
    }
    Config {
        file,
        machine: None,
        local_task: None,
        home: None,
        ssh: dir.path().join("no-ssh"),
        copies: dir.path().join("copies"),
        timeout: Duration::from_secs(5),
    }
}

fn error(config: &Config) -> Error {
    refresh(State::default(), config).error.expect("an error")
}

#[test]
fn without_a_file_or_a_local_task_says_where_to_write_one_and_how() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(&dir, None);

    let guide = error(&config);

    assert_eq!(guide.kind, ErrorKind::NotConfigured);
    let message = guide.to_string();
    let path = config.file.display().to_string();
    assert!(message.contains(&path), "{message}");
    // The example it gives is a file the app accepts.
    let (_, example) = message.split_once("예:\n").expect("an example");
    fs::write(&config.file, example).unwrap();
    let state = refresh(State::default(), &config);
    assert_eq!(state.error.unwrap().kind, ErrorKind::SshNotFound);
    assert_eq!(state.machines, ["my-server", "빌드 서버"]);
    // Without a host there is still nothing to read.
    fs::write(&config.file, "task = '/usr/bin/task'\n").unwrap();
    config.local_task = None;
    assert_eq!(error(&config).kind, ErrorKind::NotConfigured);
}

#[test]
fn a_task_path_without_a_host_is_the_local_task() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(&dir, Some("task = '/nowhere/my-task'\n"));
    config.local_task = Some("task".into());

    let error = error(&config);

    assert_eq!(error.kind, ErrorKind::TaskNotFound);
    assert!(error.to_string().contains("/nowhere/my-task"), "{error}");
}

#[test]
fn says_what_is_wrong_in_the_file_and_where() {
    for (text, places) in [
        ("host = 'a'\ntask = \n", &["line 2"][..]),
        ("host = 'a'\nhots = 'b'\n", &["line 2", "hots"]),
        ("host = 22\n", &["line 1", "string"]),
        ("host = ''\n", &["`host`"]),
        ("host = 'a'\ntask = ' '\n", &["`task`"]),
        ("[[machine]]\nname = ' '\nhost = 'a'\n", &["`name`"]),
        ("[[machine]]\nhost = ''\n", &["`host`"]),
        ("[[machine]]\nhost = 'a'\ntask = ''\n", &["`task`"]),
        ("[[machine]]\nname = 'a'\n", &["host"]),
        ("[[machine]]\nhost = 'a'\nuser = 'b'\n", &["user"]),
        ("host = 'a'\n[[machine]]\nhost = 'a'\n", &["`a`"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let config = config(&dir, Some(text));

        let error = error(&config);

        assert_eq!(error.kind, ErrorKind::BadConfig, "{text}");
        let message = error.to_string();
        let path = config.file.display().to_string();
        for place in places.iter().chain([&path.as_str()]) {
            assert!(message.contains(place), "{place}: {message}");
        }
    }
}

#[test]
fn a_file_that_cannot_be_read_is_not_taken_for_a_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(&dir, None);
    config.local_task = Some("task".into());
    // As Windows PowerShell 5 writes it with `>`.
    fs::write(&config.file, b"\xff\xfeh\0o\0s\0t\0").unwrap();

    let error = error(&config);

    assert_eq!(error.kind, ErrorKind::BadConfig);
    assert!(error.to_string().contains("UTF-8"), "{error}");
}

#[test]
fn reads_a_file_that_starts_with_a_byte_order_mark() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(&dir, Some("\u{feff}host = 'a'\r\n"));

    assert_eq!(error(&config).kind, ErrorKind::SshNotFound);
}

#[test]
fn lists_the_machines_in_order_named_by_their_host_unless_named() {
    let dir = tempfile::tempdir().unwrap();
    let text = "[[machine]]\nhost = 'b'\n[[machine]]\nname = '빌드 서버'\nhost = 'a'\n";
    let mut config = config(&dir, Some(text));

    // Without a local `task`, the file's machines are all there is.
    let state = refresh(State::default(), &config);
    assert_eq!(state.error.unwrap().kind, ErrorKind::SshNotFound);
    assert_eq!(state.machines, ["b", "빌드 서버"]);

    config.local_task = Some("task".into());
    let state = refresh(State::default(), &config);
    assert_eq!(state.machines, ["이 컴퓨터", "b", "빌드 서버"]);
}

#[test]
fn keeps_the_machines_listed_until_the_file_can_be_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(&dir, Some("host = 'a'\n[[machine]]\nhost = 'b'\n"));
    let state = refresh(State::default(), &config);
    fs::write(&config.file, "host = \n").unwrap();

    let state = refresh(state, &config);

    assert_eq!(state.error.unwrap().kind, ErrorKind::BadConfig);
    assert_eq!(state.machines, ["a", "b"]);
}
