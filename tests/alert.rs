//! The system alert for the Changes that one refresh finds.

use std::sync::Arc;

use chrono::Local;
use taskfactory::change::{Alert, SEVERAL, Snapshot, alert};
use taskfactory::language::Language;
use taskfactory::refresh::{State, Status};

fn task(title: &str) -> Snapshot {
    Snapshot {
        title: title.to_owned(),
        project: String::new(),
        status: Status::Pending,
        entry: None,
        start: None,
        end: None,
        due: None,
        annotations: Vec::new(),
        changed_at: None,
    }
}

/// What a refresh of the machine `desk` read: these Tasks by UUID.
fn read(tasks: &[(&str, Snapshot)]) -> State {
    let tasks = tasks.iter().cloned();
    State {
        tasks: Arc::new(tasks.map(|(uuid, task)| (uuid.to_owned(), task)).collect()),
        machine: "desk".to_owned(),
        refreshed_at: Some(Local::now()),
        ..State::default()
    }
}

fn started(title: &str) -> Snapshot {
    Snapshot {
        start: Some(Local::now()),
        ..task(title)
    }
}

fn said(tag: &str, title: &str, body: &str) -> Option<Alert> {
    Some(Alert {
        tag: tag.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
    })
}

/// The only test that reads the words, as the language is the whole process's.
#[test]
fn one_alert_tells_one_task_by_name_and_several_by_their_number() {
    let before = read(&[("a", task("Write")), ("b", task("Read"))]);
    let one = read(&[("a", started("Write")), ("b", task("Read"))]);
    let both = read(&[("a", started("Write")), ("b", started("Read"))]);

    assert_eq!(alert(&before, &one, None), said("a", "Write", "started"));
    assert_eq!(
        alert(&before, &both, None),
        said(SEVERAL, "2 tasks changed", "")
    );
    Language::Korean.select();
    assert_eq!(alert(&before, &one, None), said("a", "Write", "시작"));
    assert_eq!(
        alert(&before, &both, None),
        said(SEVERAL, "Task 2개가 변경됨", "")
    );
    Language::English.select();
}

#[test]
fn a_read_without_changes_sends_no_alert() {
    let before = read(&[("a", task("Write"))]);

    assert_eq!(alert(&before, &before.clone(), None), None);
}

#[test]
fn what_is_found_on_launch_or_on_another_machine_sends_no_alert() {
    let after = read(&[("a", started("Write"))]);

    // Nothing has been read yet.
    assert_eq!(alert(&State::default(), &after, None), None);
    let other = State {
        machine: "server".to_owned(),
        ..read(&[("a", task("Write"))])
    };
    assert_eq!(alert(&other, &after, None), None);
}

#[test]
fn the_task_the_user_is_looking_at_is_left_out() {
    let before = read(&[("a", task("Write")), ("b", task("Read"))]);
    let one = read(&[("a", started("Write")), ("b", task("Read"))]);
    let both = read(&[("a", started("Write")), ("b", started("Read"))]);

    assert_eq!(alert(&before, &one, Some("a")), None);
    assert_eq!(alert(&before, &both, Some("a")).unwrap().tag, "b");
}
