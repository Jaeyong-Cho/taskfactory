use chrono::{Local, NaiveDate, TimeZone as _};
use serde_json::json;
use taskfactory::refresh::Task;
use taskfactory::stats::weekly;

/// Times are UTC strings as Taskwarrior exports them; the test zone makes no difference at noon.
fn task(status: &str, entry: &str, end: Option<&str>) -> Task {
    let mut task = json!({
        "uuid": entry, "description": "t", "status": status,
        "entry": entry, "urgency": 0.0,
    });
    if let Some(end) = end {
        task["end"] = json!(end);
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
    let weeks = weekly(&tasks, now, 2);
    assert_eq!(weeks.len(), 2);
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
