//! The file that keeps, per machine, the Tasks as the user last acknowledged them.

use std::fs;

use chrono::{Local, TimeZone};
use taskfactory::change::{Change, Seen, Snapshot, Tasks};
use taskfactory::refresh::Status;

fn tasks(title: &str) -> Tasks {
    let at = Local.with_ymd_and_hms(2026, 3, 4, 5, 6, 7).single();
    let task = Snapshot {
        title: title.to_owned(),
        project: "home".to_owned(),
        status: Status::Pending,
        entry: at,
        start: at,
        end: None,
        due: at,
        annotations: vec![at, None],
        changed_at: at,
    };
    Tasks::from([(title.to_owned(), task)])
}

fn changes(seen: &Seen, now: &Tasks) -> Vec<(String, Vec<Change>)> {
    let unseen = seen.unseen(now).into_iter();
    unseen.map(|task| (task.title, task.changes)).collect()
}

#[test]
fn a_saved_record_loads_again_from_a_directory_that_was_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("taskfactory").join("seen.json");

    Seen::new(&tasks("one")).save(&file, "desk").unwrap();
    let seen = Seen::load(&file, "desk").unwrap();

    assert_eq!(changes(&seen, &tasks("one")), []);
    let mut now = tasks("one");
    now.get_mut("one").unwrap().start = None;
    assert_eq!(
        changes(&seen, &now),
        [("one".to_owned(), vec![Change::Stopped])]
    );
}

#[test]
fn each_machine_keeps_its_own_record() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("seen.json");

    Seen::new(&tasks("here")).save(&file, "desk").unwrap();
    assert!(Seen::load(&file, "server").is_none());
    Seen::new(&tasks("there")).save(&file, "server").unwrap();

    let desk = Seen::load(&file, "desk").unwrap();
    let server = Seen::load(&file, "server").unwrap();
    assert_eq!(changes(&desk, &tasks("here")), []);
    assert_eq!(changes(&server, &tasks("there")), []);
}

#[test]
fn a_missing_or_malformed_file_keeps_nothing_and_can_be_saved_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("seen.json");

    assert!(Seen::load(&file, "desk").is_none());
    fs::write(&file, "{\"desk\": {\"one\"").unwrap();
    assert!(Seen::load(&file, "desk").is_none());

    Seen::new(&tasks("one")).save(&file, "desk").unwrap();
    assert!(Seen::load(&file, "desk").is_some());
}
