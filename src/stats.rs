//! Counts the Tasks created and completed per day, week, month or year, and how long the
//! completed ones took. Independent of GPUI.

use chrono::{DateTime, Datelike as _, Duration, Local, Months, NaiveDate};

use crate::refresh::Task;

/// The length of the spans the Tasks are counted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day,
    /// Monday to Sunday.
    Week,
    Month,
    Year,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Day, Period::Week, Period::Month, Period::Year];

    /// The first day of the span holding `date`.
    fn start(self, date: NaiveDate) -> NaiveDate {
        match self {
            Period::Day => date,
            Period::Week => date - Duration::days(i64::from(date.weekday().num_days_from_monday())),
            Period::Month => date.with_day(1).expect("every month has a first day"),
            Period::Year => date.with_ordinal(1).expect("every year has a first day"),
        }
    }

    /// The start of the span `back` spans before the one starting at `start`.
    fn back(self, start: NaiveDate, back: u32) -> NaiveDate {
        match self {
            Period::Day => start - Duration::days(i64::from(back)),
            Period::Week => start - Duration::weeks(i64::from(back)),
            Period::Month => start - Months::new(back),
            Period::Year => start - Months::new(back * 12),
        }
    }

    /// How many spans the charts reach back.
    pub fn count(self) -> usize {
        match self {
            Period::Day => 14,
            Period::Week => 12,
            Period::Month => 12,
            Period::Year => 5,
        }
    }

    /// The span's name, as the user picks it.
    pub fn name(self) -> &'static str {
        match self {
            Period::Day => "일별",
            Period::Week => "주별",
            Period::Month => "월별",
            Period::Year => "년별",
        }
    }

    /// The unit that follows a count of spans.
    pub fn unit(self) -> &'static str {
        match self {
            Period::Day => "일",
            Period::Week => "주",
            Period::Month => "개월",
            Period::Year => "년",
        }
    }

    /// The chart label of the span starting at `start`.
    pub fn label(self, start: NaiveDate) -> String {
        match self {
            Period::Day | Period::Week => start.format("%m/%d"),
            Period::Month => start.format("%y/%m"),
            Period::Year => start.format("%Y"),
        }
        .to_string()
    }
}

/// One span of a `Period`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    /// Its first day.
    pub start: NaiveDate,
    /// Tasks whose `entry` falls in the span.
    pub created: usize,
    /// Tasks whose `end` falls in the span.
    pub completed: usize,
    /// Of those completed in the span, from creation to completion. `None` if there are none.
    pub average: Option<Duration>,
    /// Of the Tasks created by the end of the span, those completed by then.
    pub total_completed: usize,
    /// Of those created by then, the open ones started by then. Only a Task's current `start` is known.
    pub in_progress: usize,
    /// The rest of those created by then.
    pub waiting: usize,
}

/// Whole days, hours and minutes, zero units left out: `1일 2시간 3분`, `0분` when under a minute.
pub fn format_duration(d: Duration) -> String {
    let (days, hours, minutes) = (d.num_days(), d.num_hours() % 24, d.num_minutes() % 60);
    let parts: Vec<String> = [(days, "일"), (hours, "시간"), (minutes, "분")]
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if parts.is_empty() {
        "0분".into()
    } else {
        parts.join(" ")
    }
}

/// The last `period.count()` spans up to the one holding `now`, the oldest first.
pub fn bucketed(tasks: &[Task], now: DateTime<Local>, period: Period) -> Vec<Bucket> {
    let last = period.start(now.date_naive());
    let day = |at: Option<DateTime<Local>>| at.map(|at| period.start(at.date_naive()));
    (0..period.count() as u32)
        .rev()
        .map(|back| {
            let start = period.back(last, back);
            let created = tasks.iter().filter(|t| day(t.entry) == Some(start)).count();
            let done: Vec<&Task> = tasks
                .iter()
                .filter(|t| t.completed() && day(t.end) == Some(start))
                .collect();
            let took: Vec<Duration> = done.iter().filter_map(|t| t.elapsed(now)).collect();
            let average = (!took.is_empty())
                .then(|| took.iter().fold(Duration::zero(), |a, d| a + *d) / took.len() as i32);
            let completed = done.len();
            // The span ends where the next begins, or now.
            let until = match back {
                0 => now.date_naive() + Duration::days(1),
                _ => period.back(last, back - 1),
            };
            let before = |at: Option<DateTime<Local>>| at.is_some_and(|at| at.date_naive() < until);
            let existing = || tasks.iter().filter(|t| before(t.entry));
            let total_completed = existing()
                .filter(|t| t.completed() && before(t.end))
                .count();
            let in_progress = existing()
                .filter(|t| !(t.completed() && before(t.end)) && before(t.start))
                .count();
            Bucket {
                start,
                created,
                completed,
                average,
                total_completed,
                in_progress,
                waiting: existing().count() - total_completed - in_progress,
            }
        })
        .collect()
}
