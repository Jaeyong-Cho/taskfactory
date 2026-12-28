//! Counts how the Tasks stand per hour, day, week, month or year, and how long the completed ones
//! took. Independent of GPUI.

use chrono::{
    DateTime, Datelike as _, Duration, Local, Months, NaiveDateTime, NaiveTime, Timelike as _,
};

use crate::language::tr;
use crate::refresh::Summary;

/// The length of the spans the Tasks are counted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Hour,
    Day,
    /// Monday to Sunday.
    Week,
    Month,
    Year,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Period::Hour,
        Period::Day,
        Period::Week,
        Period::Month,
        Period::Year,
    ];

    /// The start of the span holding `at`.
    pub fn start(self, at: NaiveDateTime) -> NaiveDateTime {
        let date = at.date();
        let first = match self {
            Period::Hour => {
                return date
                    .and_hms_opt(at.hour(), 0, 0)
                    .expect("every hour has a start");
            }
            Period::Day => date,
            Period::Week => date - Duration::days(i64::from(date.weekday().num_days_from_monday())),
            Period::Month => date.with_day(1).expect("every month has a first day"),
            Period::Year => date.with_ordinal(1).expect("every year has a first day"),
        };
        first.and_time(NaiveTime::MIN)
    }

    /// The start of the span `back` spans before the one starting at `start`.
    fn back(self, start: NaiveDateTime, back: u32) -> NaiveDateTime {
        match self {
            Period::Hour => start - Duration::hours(i64::from(back)),
            Period::Day => start - Duration::days(i64::from(back)),
            Period::Week => start - Duration::weeks(i64::from(back)),
            Period::Month => start - Months::new(back),
            Period::Year => start - Months::new(back * 12),
        }
    }

    /// How many spans the charts reach back.
    pub fn count(self) -> usize {
        match self {
            Period::Hour => 24,
            Period::Day => 14,
            Period::Week => 12,
            Period::Month => 12,
            Period::Year => 5,
        }
    }

    /// The span's name, as the user picks it.
    pub fn name(self) -> &'static str {
        match self {
            Period::Hour => tr("Hourly", "시간별"),
            Period::Day => tr("Daily", "일별"),
            Period::Week => tr("Weekly", "주별"),
            Period::Month => tr("Monthly", "월별"),
            Period::Year => tr("Yearly", "년별"),
        }
    }

    /// The chart label of the span starting at `start`.
    pub fn label(self, start: NaiveDateTime) -> String {
        match self {
            Period::Hour => start.format(tr("%H:00", "%H시")),
            Period::Day | Period::Week => start.format("%m/%d"),
            Period::Month => start.format("%y/%m"),
            Period::Year => start.format("%Y"),
        }
        .to_string()
    }
}

/// Whole days, hours and minutes without the zero units, such as `1d 2h 5m`.
pub fn format_duration(span: Duration) -> String {
    let units = [
        (span.num_days(), tr("d", "일")),
        (span.num_hours() % 24, tr("h", "시간")),
        (span.num_minutes() % 60, tr("m", "분")),
    ];
    let parts: Vec<String> = units
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if parts.is_empty() {
        tr("0m", "0분").into()
    } else {
        parts.join(" ")
    }
}

/// The least of 1, 2, 2.5 or 5 times a power of ten that is whole and reaches `max` in `steps` steps.
pub fn tick_step(max: usize, steps: usize) -> usize {
    let mut unit = 1;
    loop {
        // At unit 1, 25 / 10 rounds down to 2, which is there already.
        if let Some(step) = [10, 20, 25, 50]
            .map(|tenths| tenths * unit / 10)
            .into_iter()
            .find(|step| step * steps >= max)
        {
            return step;
        }
        unit *= 10;
    }
}

/// One span of a `Period`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    /// When it begins, in local time.
    pub start: NaiveDateTime,
    /// The Tasks created in the span.
    pub created: usize,
    /// Those completed in it.
    pub completed: usize,
    /// Of the Tasks completed in the span, from creation to completion. `None` if there are none.
    pub average: Option<Duration>,
    /// Of the Tasks created by the end of the span, those completed by then.
    pub total_completed: usize,
    /// Of those created by then, the open ones started by then. Only a Task's current `start` is known.
    pub in_progress: usize,
    /// The rest of those created by then.
    pub waiting: usize,
}

/// The last `period.count()` spans up to the one holding `now`, the oldest first.
pub fn bucketed(tasks: &[Summary], now: DateTime<Local>, period: Period) -> Vec<Bucket> {
    let last = period.start(now.naive_local());
    let span = |at: Option<DateTime<Local>>| at.map(|at| period.start(at.naive_local()));
    (0..period.count() as u32)
        .rev()
        .map(|back| {
            let start = period.back(last, back);
            let done: Vec<&Summary> = tasks
                .iter()
                .filter(|t| t.completed() && span(t.end) == Some(start))
                .collect();
            let took: Vec<Duration> = done.iter().filter_map(|t| t.elapsed(now)).collect();
            let average = (!took.is_empty())
                .then(|| took.iter().fold(Duration::zero(), |a, d| a + *d) / took.len() as i32);
            // The span ends where the next begins, or now.
            let until = match back {
                0 => Period::Day.start(now.naive_local()) + Duration::days(1),
                _ => period.back(last, back - 1),
            };
            let before =
                |at: Option<DateTime<Local>>| at.is_some_and(|at| at.naive_local() < until);
            let existing = || tasks.iter().filter(|t| before(t.entry));
            let total_completed = existing()
                .filter(|t| t.completed() && before(t.end))
                .count();
            let in_progress = existing()
                .filter(|t| !(t.completed() && before(t.end)) && before(t.start))
                .count();
            Bucket {
                start,
                created: tasks
                    .iter()
                    .filter(|t| span(t.entry) == Some(start))
                    .count(),
                completed: done.len(),
                average,
                total_completed,
                in_progress,
                waiting: existing().count() - total_completed - in_progress,
            }
        })
        .collect()
}
