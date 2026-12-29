use std::collections::HashSet;

use chrono::{DateTime, Local, TimeZone as _, Utc};
use serde_json::{Value, json};
use taskfactory::filter::{Activity, Filter};
use taskfactory::refresh::Summary;
use taskfactory::stats::Period;

fn task(fields: Value) -> Summary {
    let mut json = json!({
        "uuid": "u", "status": "pending",
    });
    json.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::from_value(json).unwrap()
}

/// A local time of 2026.
fn local(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .unwrap()
}

/// Thursday, 15 October. Its week starts on Monday the 12th.
fn now() -> DateTime<Local> {
    local(10, 15, 12, 0)
}

/// As an export writes it.
fn utc(at: DateTime<Local>) -> String {
    at.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ").to_string()
}

fn done(at: DateTime<Local>) -> Summary {
    task(json!({"status": "completed", "end": utc(at)}))
}

fn counts(list: &[(&str, usize)]) -> Vec<(String, usize)> {
    list.iter()
        .map(|&(name, count)| (name.to_owned(), count))
        .collect()
}

#[test]
fn a_project_shows_itself_and_its_subprojects() {
    let filter = Filter {
        project: Some("home".into()),
        ..Filter::default()
    };
    for (project, shown) in [
        ("home", true),
        ("home.garden", true),
        ("home.garden.shed", true),
        ("homework", false),
        ("work.home", false),
        ("", false),
    ] {
        assert_eq!(
            filter.shows(&task(json!({"project": project})), now()),
            shown,
            "{project}"
        );
    }
}

#[test]
fn a_project_and_a_tag_must_both_hold() {
    let filter = Filter {
        project: Some("home".into()),
        tag: Some("next".into()),
        ..Filter::default()
    };
    assert!(filter.shows(
        &task(json!({"project": "home", "tags": ["a", "next"]})),
        now()
    ));
    assert!(!filter.shows(&task(json!({"project": "home", "tags": ["a"]})), now()));
    assert!(!filter.shows(&task(json!({"project": "work", "tags": ["next"]})), now()));
}

#[test]
fn ancestors_are_listed_and_count_their_subprojects() {
    let tasks = [
        task(json!({"project": "home.garden.shed"})),
        task(json!({"project": "home.garden"})),
        task(json!({"project": "home.kitchen"})),
        task(json!({})),
    ];
    assert_eq!(
        Filter::default().projects(&tasks, now()),
        counts(&[
            ("home", 3),
            ("home.garden", 2),
            ("home.garden.shed", 1),
            ("home.kitchen", 1),
        ])
    );
}

#[test]
fn subprojects_follow_their_project() {
    let tasks = ["a-b", "a.b", "a", "b"].map(|project| task(json!({"project": project})));
    let names: Vec<_> = Filter::default()
        .projects(&tasks, now())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["a", "a.b", "a-b", "b"]);
}

#[test]
fn the_selection_does_not_narrow_the_lists() {
    let tasks = [
        task(json!({"project": "home", "tags": ["b", "a"]})),
        task(json!({"project": "work", "tags": ["b"]})),
    ];
    let filter = Filter {
        project: Some("home".into()),
        tag: Some("a".into()),
        ..Filter::default()
    };
    assert_eq!(
        filter.projects(&tasks, now()),
        counts(&[("home", 1), ("work", 1)])
    );
    assert_eq!(filter.tags(&tasks, now()), counts(&[("a", 1), ("b", 2)]));
}

#[test]
fn hidden_completed_tasks_are_neither_shown_nor_counted() {
    let tasks = [
        task(json!({"project": "home", "tags": ["a"]})),
        task(json!({"project": "old", "tags": ["b"], "status": "completed"})),
    ];
    let mut filter = Filter::default();
    assert!(filter.shows(&tasks[1], now()));
    assert_eq!(
        filter.projects(&tasks, now()),
        counts(&[("home", 1), ("old", 1)])
    );

    filter.hide_completed = true;
    assert!(!filter.shows(&tasks[1], now()));
    assert_eq!(filter.projects(&tasks, now()), counts(&[("home", 1)]));
    assert_eq!(filter.tags(&tasks, now()), counts(&[("a", 1)]));
}

#[test]
fn a_selection_that_is_no_longer_listed_is_cleared() {
    let mut filter = Filter {
        project: Some("home".into()),
        tag: Some("gone".into()),
        ..Filter::default()
    };
    // `home` stays listed as an ancestor.
    let tasks = [task(json!({"project": "home.garden", "tags": ["a"]}))];
    filter.prune(&filter.projects(&tasks, now()), &filter.tags(&tasks, now()));
    assert_eq!(filter.project.as_deref(), Some("home"));
    assert_eq!(filter.tag, None);

    filter.prune(&[], &[]);
    assert_eq!(filter.project, None);
}

#[test]
fn a_search_matches_a_task_the_source_found_or_its_project_or_a_tag_ignoring_case() {
    let filter = Filter {
        search: "GARD".into(),
        // By its title or an annotation.
        found: HashSet::from(["matched".into()]),
        ..Filter::default()
    };
    for (fields, shown) in [
        (json!({"project": "home.garden"}), true),
        (
            json!({"project": "home", "tags": ["backyard", "Garden"]}),
            true,
        ),
        (json!({"uuid": "matched"}), true),
        (json!({"project": "home", "tags": ["next"]}), false),
        (json!({}), false),
    ] {
        assert_eq!(
            filter.shows(&task(fields.clone()), now()),
            shown,
            "{fields}"
        );
    }
    assert!(Filter::default().shows(&task(json!({})), now()));
}

#[test]
fn a_task_is_completed_in_the_span_its_end_falls_in() {
    for (end, today, week, month) in [
        (local(10, 15, 0, 0), true, true, true),
        (local(10, 14, 23, 59), false, true, true),
        (local(10, 12, 0, 0), false, true, true),
        (local(10, 11, 23, 59), false, false, true),
        (local(10, 1, 0, 0), false, false, true),
        (local(9, 30, 23, 59), false, false, false),
    ] {
        let task = done(end);
        for (period, holds) in [
            (Period::Day, today),
            (Period::Week, week),
            (Period::Month, month),
        ] {
            for activity in [Activity::Completed(period), Activity::WorkedOn(period)] {
                assert_eq!(activity.holds(&task, now()), holds, "{activity:?} {end}");
            }
        }
    }
}

#[test]
fn an_open_task_is_worked_on_only_while_it_is_active() {
    let active = task(json!({"start": utc(local(9, 1, 9, 0))}));
    let idle = task(json!({"entry": utc(now())}));
    for activity in Activity::ALL {
        let worked_on = matches!(activity, Activity::WorkedOn(_));
        assert_eq!(activity.holds(&active, now()), worked_on, "{activity:?}");
        assert!(!activity.holds(&idle, now()), "{activity:?}");
    }
}

#[test]
fn an_activity_shows_completed_tasks_although_they_are_hidden() {
    let filter = Filter {
        hide_completed: true,
        activity: Some(Activity::Completed(Period::Day)),
        ..Filter::default()
    };
    assert!(filter.shows(&done(local(10, 15, 9, 0)), now()));
    assert!(!filter.shows(&done(local(10, 14, 9, 0)), now()));
    assert!(!filter.shows(&task(json!({})), now()));
}

#[test]
fn an_activity_and_a_project_must_both_hold_and_the_activity_narrows_the_lists() {
    let end = utc(now());
    let tasks = [
        task(json!({"project": "home", "tags": ["a"], "status": "completed", "end": end})),
        task(json!({"project": "work", "tags": ["b"], "status": "completed", "end": end})),
        task(json!({"project": "idle", "tags": ["c"]})),
    ];
    let filter = Filter {
        project: Some("home".into()),
        activity: Some(Activity::Completed(Period::Day)),
        ..Filter::default()
    };
    let shown = tasks.each_ref().map(|task| filter.shows(task, now()));
    assert_eq!(shown, [true, false, false]);
    assert_eq!(
        filter.projects(&tasks, now()),
        counts(&[("home", 1), ("work", 1)])
    );
    assert_eq!(filter.tags(&tasks, now()), counts(&[("a", 1), ("b", 1)]));
}

#[test]
fn under_an_activity_a_selection_with_no_match_stays_listed() {
    let tasks = [task(json!({"project": "home.garden", "tags": ["a"]}))];
    let mut filter = Filter {
        project: Some("home.garden".into()),
        tag: Some("a".into()),
        activity: Some(Activity::Completed(Period::Day)),
        ..Filter::default()
    };
    let projects = filter.projects(&tasks, now());
    let tags = filter.tags(&tasks, now());
    assert_eq!(projects, counts(&[("home", 0), ("home.garden", 0)]));
    assert_eq!(tags, counts(&[("a", 0)]));
    filter.prune(&projects, &tags);
    assert_eq!(filter.project.as_deref(), Some("home.garden"));
    assert_eq!(filter.tag.as_deref(), Some("a"));
}

#[test]
fn a_kept_completed_task_is_shown_and_counted_although_they_are_hidden() {
    let tasks = [
        task(
            json!({"uuid": "kept", "project": "home.garden", "tags": ["a"], "status": "completed"}),
        ),
        task(json!({"uuid": "other", "project": "old", "tags": ["b"], "status": "completed"})),
    ];
    let mut filter = Filter {
        hide_completed: true,
        kept: HashSet::from(["kept".into()]),
        ..Filter::default()
    };
    assert!(filter.shows(&tasks[0], now()));
    assert!(!filter.shows(&tasks[1], now()));
    assert_eq!(
        filter.projects(&tasks, now()),
        counts(&[("home", 1), ("home.garden", 1)])
    );
    assert_eq!(filter.tags(&tasks, now()), counts(&[("a", 1)]));

    // The selection still narrows the rows.
    filter.tag = Some("b".into());
    assert!(!filter.shows(&tasks[0], now()));
}
