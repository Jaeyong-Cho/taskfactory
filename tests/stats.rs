use chrono::{Duration, Local, NaiveDate, NaiveDateTime, TimeZone as _, Utc};
use serde_json::json;
use taskfactory::refresh::Summary;
use taskfactory::stats::{Bucket, Period, bucketed, format_duration, tick_step};

/// Times are UTC strings as Taskwarrior exports them; the test zone makes no difference at noon.
fn task(status: &str, entry: &str, end: Option<&str>) -> Summary {
    task_started(status, entry, end, None)
}

fn task_started(status: &str, entry: &str, end: Option<&str>, start: Option<&str>) -> Summary {
    let mut task = json!({
        "uuid": entry, "status": status, "entry": entry,
    });
    if let Some(end) = end {
        task["end"] = json!(end);
    }
    if let Some(start) = start {
        task["start"] = json!(start);
    }
    serde_json::from_value(task).unwrap()
}

fn midnight(y: i32, m: u32, d: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
}

#[test]
fn averages_the_time_taken_by_the_tasks_completed_per_week() {
    // Wednesday 2026-12-23; its week starts Monday the 21st.
    let now = Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap();
    let tasks = [
        // Created and completed the same week, in 2 days.
        task("completed", "20261221T120000Z", Some("20261223T120000Z")),
        // Created the week before, completed this week, in 4 days.
        task("completed", "20261219T120000Z", Some("20261223T120000Z")),
        task("pending", "20261222T120000Z", None),
    ];
    let weeks = bucketed(&tasks, now, Period::Week);
    assert_eq!(weeks.len(), 12);
    let weeks = &weeks[10..];
    assert_eq!(weeks[0].start, midnight(2026, 12, 14));
    assert_eq!(weeks[0].average, None);
    assert_eq!(weeks[1].start, midnight(2026, 12, 21));
    assert_eq!(weeks[1].average, Some(Duration::days(3)));
}

#[test]
fn starts_each_span_at_its_first_day() {
    let now = Local.with_ymd_and_hms(2026, 3, 31, 12, 0, 0).unwrap();
    let starts = |period| -> Vec<NaiveDateTime> {
        bucketed(&[], now, period).iter().map(|b| b.start).collect()
    };
    let days = starts(Period::Day);
    assert_eq!(
        (days.len(), days[0], days[13]),
        (14, midnight(2026, 3, 18), midnight(2026, 3, 31))
    );
    let months = starts(Period::Month);
    assert_eq!(
        (months[0], months[11]),
        (midnight(2025, 4, 1), midnight(2026, 3, 1))
    );
    let years = starts(Period::Year);
    assert_eq!(
        (years[0], years[4]),
        (midnight(2022, 1, 1), midnight(2026, 1, 1))
    );
}

#[test]
fn counts_a_month_and_a_year_across_their_boundaries() {
    let now = Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap();
    let tasks = [
        task("completed", "20251215T120000Z", Some("20251216T120000Z")),
        task("pending", "20261201T120000Z", None),
    ];
    let months = bucketed(&tasks, now, Period::Month);
    assert_eq!(months[0].start, midnight(2026, 1, 1));
    let standing = |b: &Bucket| (b.total_completed, b.in_progress, b.waiting);
    assert_eq!(standing(&months[10]), (1, 0, 0));
    assert_eq!(standing(&months[11]), (1, 0, 1));
    let years = bucketed(&tasks, now, Period::Year);
    assert_eq!(standing(&years[2]), (0, 0, 0));
    assert_eq!(standing(&years[3]), (1, 0, 0));
    assert_eq!(standing(&years[4]), (1, 0, 1));
}

#[test]
fn splits_the_tasks_created_by_the_end_of_each_span_into_completed_started_and_waiting() {
    let now = Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap();
    let tasks = [
        task("completed", "20261215T120000Z", Some("20261222T120000Z")),
        task_started(
            "pending",
            "20261216T120000Z",
            None,
            Some("20261222T120000Z"),
        ),
        task("pending", "20261217T120000Z", None),
        // Created after the span of the 14th ended.
        task("pending", "20261222T120000Z", None),
    ];
    let weeks = bucketed(&tasks, now, Period::Week);
    let standing = |week: usize| {
        let b = &weeks[week];
        (b.total_completed, b.in_progress, b.waiting)
    };
    // The week of the 14th: nothing yet had been completed or started.
    assert_eq!(standing(10), (0, 0, 3));
    // The week of the 21st, up to now.
    assert_eq!(standing(11), (1, 1, 2));
}

#[test]
fn counts_the_last_24_clock_hours_across_midnight() {
    let local = |d, h, m, s| Local.with_ymd_and_hms(2026, 12, d, h, m, s).unwrap();
    let utc = |d, h, m, s| {
        local(d, h, m, s)
            .with_timezone(&Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string()
    };
    let tasks = [
        // Created at the first second of 23시, completed at the last second of 01시.
        task("completed", &utc(22, 23, 0, 0), Some(&utc(23, 1, 59, 59))),
        // Created at the last second of 23시, completed at the first second of 01시.
        task("completed", &utc(22, 23, 59, 59), Some(&utc(23, 1, 0, 0))),
        task_started(
            "pending",
            &utc(22, 23, 30, 0),
            None,
            Some(&utc(23, 0, 30, 0)),
        ),
        task("pending", &utc(23, 0, 0, 0), None),
    ];
    let hours = bucketed(&tasks, local(23, 2, 30, 0), Period::Hour);
    assert_eq!(hours.len(), 24);
    assert_eq!(hours[0].start, midnight(2026, 12, 22) + Duration::hours(3));
    assert_eq!(hours[23].start, midnight(2026, 12, 23) + Duration::hours(2));
    assert_eq!(hours[22].average, Some(Duration::hours(2)));
    let standing = |hour: usize| {
        let b = &hours[hour];
        (b.total_completed, b.in_progress, b.waiting)
    };
    assert_eq!(standing(19), (0, 0, 0));
    assert_eq!(standing(20), (0, 0, 3));
    assert_eq!(standing(21), (0, 1, 3));
    assert_eq!(standing(22), (2, 1, 1));
}

#[test]
fn formats_a_duration_as_whole_days_hours_and_minutes() {
    let formatted = |minutes| format_duration(Duration::minutes(minutes));
    assert_eq!(formatted(26 * 60 + 5), "1일 2시간 5분");
    assert_eq!(formatted(90), "1시간 30분");
    assert_eq!(formatted(3 * 24 * 60), "3일");
    assert_eq!(formatted(24 * 60 + 5), "1일 5분");
    assert_eq!(formatted(0), "0분");
}

#[test]
fn value_axis_ticks_are_round_whole_numbers_that_reach_the_maximum() {
    let steps = [0, 3, 4, 5, 9, 20, 21, 95, 1000].map(|max| tick_step(max, 4));
    assert_eq!(steps, [1, 1, 1, 2, 5, 5, 10, 25, 250]);
}

#[test]
fn counts_the_tasks_created_and_completed_in_each_span() {
    let now = Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap();
    let tasks = [
        task("completed", "20261221T120000Z", Some("20261223T120000Z")),
        // Created the week before, so only its completion counts in this one.
        task("completed", "20261219T120000Z", Some("20261223T120000Z")),
        task("pending", "20261222T120000Z", None),
        // Older than the chart reaches back.
        task("pending", "20250101T120000Z", None),
    ];
    let weeks = bucketed(&tasks, now, Period::Week);
    let counts: Vec<_> = weeks[9..]
        .iter()
        .map(|w| (w.created, w.completed))
        .collect();
    assert_eq!(counts, [(0, 0), (1, 0), (2, 2)]);
}
