//! Which bars, marks, groups and order the Timeline makes of the Tasks at a given time.

use chrono::{DateTime, Days, Local, NaiveDate, TimeDelta, TimeZone as _};
use serde_json::json;
use taskfactory::change::{Snapshot, Tasks};
use taskfactory::filter::Filter;
use taskfactory::refresh::{Status, Summary};
use taskfactory::timeline::{Axis, Line, Row, Scale, Shape, Timeline, keep_in_view};

/// Noon on a day of January 2027.
fn at(day: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2027, 1, day, 12, 0, 0).unwrap()
}

fn now() -> DateTime<Local> {
    at(15)
}

fn pending() -> Snapshot {
    Snapshot {
        title: String::new(),
        project: String::new(),
        status: Status::Pending,
        entry: Some(at(1)),
        start: None,
        end: None,
        due: None,
        scheduled: None,
        depends: Vec::new(),
        annotations: Vec::new(),
        changed_at: None,
    }
}

fn completed(end: u32) -> Snapshot {
    Snapshot {
        status: Status::Completed,
        end: Some(at(end)),
        ..pending()
    }
}

/// The Timeline of these Tasks by UUID, listed in this order.
fn timeline(tasks: &[(&str, Snapshot)]) -> Timeline {
    let rows: Vec<String> = tasks.iter().map(|(uuid, _)| uuid.to_string()).collect();
    let tasks = tasks.iter().cloned();
    let tasks: Tasks = tasks.map(|(uuid, task)| (uuid.to_owned(), task)).collect();
    Timeline::new(&rows, &tasks, now())
}

fn row(task: Snapshot) -> Row {
    let lines = timeline(&[("a", task)]).lines;
    let row = lines.into_iter().find_map(|line| match line {
        Line::Task(row) => Some(row),
        _ => None,
    });
    row.unwrap()
}

#[test]
fn each_kind_of_task_takes_the_shapes_of_the_spec() {
    use Shape::*;
    let due = |due: u32, task: Snapshot| Snapshot {
        due: Some(at(due)),
        ..task
    };
    let started = Snapshot {
        start: Some(at(10)),
        ..pending()
    };
    let scheduled = Snapshot {
        scheduled: Some(at(18)),
        ..pending()
    };
    let cases = [
        ("completed", completed(5), vec![Done(at(1), at(5))]),
        (
            "completed with a deadline",
            due(3, completed(5)),
            vec![Done(at(1), at(5)), Due(at(3))],
        ),
        ("active", started.clone(), vec![Progress(at(10), now())]),
        (
            "active with a deadline ahead",
            due(20, started.clone()),
            vec![Progress(at(10), now()), Plan(now(), at(20)), Due(at(20))],
        ),
        (
            "active and overdue",
            due(12, started),
            vec![Progress(at(10), now()), Due(at(12))],
        ),
        (
            "scheduled and due",
            due(20, scheduled.clone()),
            vec![Plan(at(18), at(20)), Due(at(20))],
        ),
        ("only scheduled", scheduled, vec![Scheduled(at(18))]),
        ("only due", due(20, pending()), vec![Due(at(20))]),
        ("neither", pending(), vec![]),
    ];
    for (case, task, shapes) in cases {
        assert_eq!(row(task).shapes, shapes, "{case}");
    }
}

#[test]
fn an_open_task_past_its_deadline_is_overdue() {
    let due = |day, task: Snapshot| Snapshot {
        due: Some(at(day)),
        ..task
    };
    assert!(row(due(14, pending())).overdue);
    assert!(!row(due(16, pending())).overdue);
    assert!(!row(due(14, completed(15))).overdue);
}

/// The lines in short: a project's name, `undated`, or a Task's UUID.
fn lines(tasks: &[(&str, Snapshot)]) -> Vec<String> {
    let lines = timeline(tasks).lines.into_iter();
    lines
        .map(|line| match line {
            Line::Project(name) => format!("[{name}]"),
            Line::Undated => "undated".to_owned(),
            Line::Task(row) => row.uuid,
        })
        .collect()
}

fn within(project: &str, task: Snapshot) -> Snapshot {
    Snapshot {
        project: project.to_owned(),
        ..task
    }
}

fn after(dependencies: &[&str], task: Snapshot) -> Snapshot {
    Snapshot {
        depends: dependencies.iter().map(|uuid| uuid.to_string()).collect(),
        ..task
    }
}

fn scheduled(day: u32) -> Snapshot {
    Snapshot {
        scheduled: Some(at(day)),
        ..pending()
    }
}

#[test]
fn rows_group_by_project_in_the_order_they_begin() {
    let tasks = [
        ("none", scheduled(2)),
        ("b", within("beta", scheduled(9))),
        ("sub", within("alpha.sub", scheduled(3))),
        ("late", within("alpha", scheduled(20))),
        ("early", within("alpha", completed(30))),
        ("dash", within("alpha-x", scheduled(3))),
    ];
    assert_eq!(
        lines(&tasks),
        [
            "[alpha]",
            "early",
            "late",
            "[alpha.sub]",
            "sub",
            "[alpha-x]",
            "dash",
            "[beta]",
            "b",
            "[]",
            "none"
        ]
    );
}

#[test]
fn undated_tasks_follow_their_group_in_dependency_order() {
    let tasks = [
        ("last", within("a", after(&["middle"], pending()))),
        ("free", within("a", pending())),
        // Waits for `first` by way of a dated Task of another project.
        ("middle", within("a", after(&["elsewhere"], pending()))),
        ("elsewhere", within("b", after(&["first"], scheduled(4)))),
        ("first", within("a", pending())),
        ("dated", within("a", scheduled(8))),
    ];
    assert_eq!(
        lines(&tasks),
        [
            "[a]",
            "dated",
            "undated",
            "first",
            "middle",
            "last",
            "free",
            "[b]",
            "elsewhere"
        ]
    );
}

#[test]
fn a_cycle_of_dependencies_still_lists_each_task_once() {
    let tasks = [
        ("a", after(&["b"], pending())),
        ("b", after(&["a"], pending())),
    ];
    assert_eq!(lines(&tasks), ["[]", "undated", "b", "a"]);
}

/// The rows the app hands over are those the `Filter` shows, over all pages.
#[test]
fn every_row_the_filter_shows_is_drawn() {
    let tasks: Tasks = (0..120)
        .map(|i| {
            let task = if i % 2 == 0 { pending() } else { completed(5) };
            (i.to_string(), task)
        })
        .collect();
    let summaries: Vec<Summary> = tasks
        .iter()
        .map(|(uuid, task)| {
            serde_json::from_value(json!({"uuid": uuid, "status": task.status})).unwrap()
        })
        .collect();
    let count = |hide_completed| {
        let filter = Filter {
            hide_completed,
            ..Filter::default()
        };
        let rows: Vec<String> = (summaries.iter())
            .filter(|task| filter.shows(task, now()))
            .map(|task| task.uuid.clone())
            .collect();
        let lines = Timeline::new(&rows, &tasks, now()).lines.into_iter();
        lines.filter(|line| matches!(line, Line::Task(_))).count()
    };
    assert_eq!((count(false), count(true)), (120, 60));
}

#[test]
fn the_days_reach_around_now_and_every_shape() {
    let midnight = |day| NaiveDate::from_ymd_opt(2027, 1, day).unwrap();
    let empty = timeline(&[]);
    assert_eq!((empty.first, empty.days), (midnight(12), 3 + 30 + 1));
    let wide = timeline(&[("a", completed(5)), ("b", scheduled(31))]);
    // From three days before the creation on the 1st to 30 days after the 31st.
    assert_eq!(wide.first, NaiveDate::from_ymd_opt(2026, 12, 29).unwrap());
    assert_eq!(wide.days, 3 + 30 + 30 + 1);
    assert_eq!(wide.days_to(at(1)), 3.5);
}

/// An axis of these days of 2027 and later, with no line.
fn axis(month: u32, day: u32, days: u32) -> Timeline {
    Timeline {
        first: NaiveDate::from_ymd_opt(2027, month, day).unwrap(),
        days,
        lines: Vec::new(),
    }
}

/// The labels of the columns in view, with the day each begins on.
fn labels(timeline: &Timeline, scale: Scale, from: f32, to: f32) -> Vec<(String, f32)> {
    let ticks = timeline.ticks(scale, from, to).into_iter();
    ticks.map(|tick| (tick.label, tick.from)).collect()
}

fn named(columns: &[(&str, f32)]) -> Vec<(String, f32)> {
    let columns = columns.iter();
    columns
        .map(|(label, at)| (label.to_string(), *at))
        .collect()
}

#[test]
fn each_scale_heads_the_columns_in_view_with_its_own_unit() {
    // 2027-01-01 is a Friday.
    let timeline = axis(1, 1, 90);

    assert_eq!(
        labels(&timeline, Scale::Hour, 0.99, 1.05),
        named(&[
            ("01/01 23:00", 23. / 24.),
            ("01/02 00:00", 1.),
            ("01/02 01:00", 25. / 24.)
        ]),
    );
    assert_eq!(
        labels(&timeline, Scale::Day, 1.5, 3.),
        named(&[("01/02", 1.), ("01/03", 2.)]),
    );
    // Weeks begin on Monday, also one that began before the axis.
    assert_eq!(
        labels(&timeline, Scale::Week, 0., 5.),
        named(&[("12/28", -4.), ("01/04", 3.)]),
    );
    assert_eq!(
        labels(&timeline, Scale::Month, 40., 70.),
        named(&[("2027/02", 31.), ("2027/03", 59.)]),
    );
    // None past the end of the axis.
    assert_eq!(
        labels(&timeline, Scale::Day, 89., 200.),
        named(&[("03/31", 89.)])
    );
}

#[test]
fn an_axis_gets_room_to_scroll_around_every_time_on_it() {
    // A Task scheduled on January 1, seen on January 15: 3 days before it, 30 days after now.
    let task = Snapshot {
        scheduled: Some(at(1)),
        ..pending()
    };
    let mut timeline = timeline(&[("a", task)]);

    timeline.make_room(80, 500);

    assert_eq!(
        timeline.first,
        NaiveDate::from_ymd_opt(2026, 10, 13).unwrap()
    );
    assert_eq!(timeline.days, 80 + 15 + 500);
    // What it has already is enough.
    let (first, days) = (timeline.first, timeline.days);
    timeline.make_room(2, 20);
    assert_eq!((timeline.first, timeline.days), (first, days));
}

#[test]
fn the_time_at_a_place_in_view_stays_there_when_the_axis_changes() {
    let date = |day| NaiveDate::from_ymd_opt(2027, 1, day).unwrap();
    let axis = |first, scale| Axis { first, scale };
    let day = axis(date(1), Scale::Day);

    // 10 days from the start are 240 wide units from the left edge.
    let scrolled = 10. * 48. - 240.;
    // Wider days: still 10 days after January 1.
    assert_eq!(
        keep_in_view(scrolled, day, axis(date(1), Scale::Hour), 240.),
        10. * 2304. - 240.
    );
    // An axis that starts 2 days earlier.
    assert_eq!(
        keep_in_view(
            scrolled,
            day,
            axis(date(1) - Days::new(2), Scale::Day),
            240.
        ),
        scrolled + 2. * 48.
    );
    // Nowhere to scroll before the start of the axis.
    assert_eq!(
        keep_in_view(scrolled, day, axis(date(1), Scale::Month), 240.),
        0.
    );
}

#[test]
fn arrows_join_the_selected_task_to_what_it_waits_for_and_what_waits_for_it() {
    let tasks = [
        ("first", scheduled(2)),
        ("needed", after(&["first"], scheduled(3))),
        // `hidden` is not among the rows below.
        ("selected", after(&["needed", "hidden"], scheduled(4))),
        ("waiting", after(&["selected"], scheduled(5))),
        ("later", after(&["waiting"], scheduled(6))),
        ("hidden", after(&["selected"], scheduled(7))),
    ];
    let all: Tasks = tasks
        .into_iter()
        .map(|(uuid, task)| (uuid.to_owned(), task))
        .collect();
    let rows: Vec<String> = ["first", "needed", "selected", "waiting", "later"]
        .map(str::to_owned)
        .into();
    let timeline = Timeline::new(&rows, &all, now());
    // Line 0 heads the group of the Tasks without a project.
    assert_eq!(timeline.arrows("selected", &all), [(2, 3), (3, 4)]);
    assert_eq!(timeline.arrows("first", &all), [(1, 2)]);
    assert_eq!(timeline.arrows("hidden", &all), []);
}

#[test]
fn a_date_far_from_now_stops_at_the_end_of_reach() {
    let someday = Local.with_ymd_and_hms(9999, 12, 30, 0, 0, 0).unwrap();
    let long_ago = Local.with_ymd_and_hms(1970, 1, 2, 0, 0, 0).unwrap();
    let task = Snapshot {
        scheduled: Some(long_ago),
        due: Some(someday),
        ..pending()
    };
    let timeline = timeline(&[("a", task)]);

    // Five years each way, with the usual room around.
    assert_eq!(timeline.days, 3 + 2 * 1826 + 30 + 1);
    let reach = TimeDelta::days(1826);
    let row = timeline.lines.iter().find_map(|line| match line {
        Line::Task(row) => Some(row),
        _ => None,
    });
    let row = row.unwrap();
    assert_eq!(
        row.shapes,
        [
            Shape::Plan(now() - reach, now() + reach),
            Shape::Due(now() + reach)
        ]
    );
    assert!(!row.overdue);
}
