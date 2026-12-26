use chrono::{Local, NaiveDate, TimeZone as _};
use serde_json::json;
use taskfactory::refresh::Task;
use taskfactory::stats::{Period, bucketed, format_duration};

/// Times are UTC strings as Taskwarrior exports them; the test zone makes no difference at noon.
fn task(status: &str, entry: &str, end: Option<&str>) -> Task {
    task_started(status, entry, end, None)
}

fn task_started(status: &str, entry: &str, end: Option<&str>, start: Option<&str>) -> Task {
    let mut task = json!({
        "uuid": entry, "description": "t", "status": status,
        "entry": entry, "urgency": 0.0,
    });
    if let Some(end) = end {
        task["end"] = json!(end);
    }
    if let Some(start) = start {
        task["start"] = json!(start);
    }
    serde_json::from_value(task).unwrap()
}

#[test]
fn counts_created_and_completed_per_week_and_averages_the_time_taken() {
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
    assert_eq!(
        weeks[0].start,
        NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()
    );
    assert_eq!((weeks[0].created, weeks[0].completed), (1, 0));
    assert_eq!(weeks[0].average, None);
    assert_eq!(
        weeks[1].start,
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    );
    assert_eq!((weeks[1].created, weeks[1].completed), (2, 2));
    assert_eq!(weeks[1].average, Some(chrono::Duration::days(3)));
}

#[test]
fn starts_each_span_at_its_first_day() {
    let now = Local.with_ymd_and_hms(2026, 3, 31, 12, 0, 0).unwrap();
    let starts =
        |period| -> Vec<NaiveDate> { bucketed(&[], now, period).iter().map(|b| b.start).collect() };
    let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let days = starts(Period::Day);
    assert_eq!(
        (days.len(), days[0], days[13]),
        (14, date(2026, 3, 18), date(2026, 3, 31))
    );
    let months = starts(Period::Month);
    assert_eq!(
        (months[0], months[11]),
        (date(2025, 4, 1), date(2026, 3, 1))
    );
    let years = starts(Period::Year);
    assert_eq!((years[0], years[4]), (date(2022, 1, 1), date(2026, 1, 1)));
}

#[test]
fn counts_a_month_and_a_year_across_their_boundaries() {
    let now = Local.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap();
    let tasks = [
        task("completed", "20251215T120000Z", Some("20251216T120000Z")),
        task("pending", "20261201T120000Z", None),
    ];
    let months = bucketed(&tasks, now, Period::Month);
    assert_eq!(
        months[0].start,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
    );
    assert_eq!((months[11].created, months[11].completed), (1, 0));
    let years = bucketed(&tasks, now, Period::Year);
    assert_eq!((years[3].created, years[3].completed), (1, 1));
    assert_eq!((years[4].created, years[4].completed), (1, 0));
}

#[test]
fn formats_a_duration_as_whole_days_hours_and_minutes() {
    use chrono::Duration;
    assert_eq!(format_duration(Duration::minutes(90)), "1시간 30분");
    assert_eq!(
        format_duration(Duration::minutes(26 * 60 + 5)),
        "1일 2시간 5분"
    );
    assert_eq!(format_duration(Duration::days(3)), "3일");
    assert_eq!(format_duration(Duration::seconds(20)), "0분");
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
