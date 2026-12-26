//! Counts the Tasks created and completed per week, and how long the completed ones took.
//! Independent of GPUI.

use chrono::{DateTime, Datelike as _, Duration, Local, NaiveDate};

use crate::refresh::Task;

/// One week, Monday to Sunday.
#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    /// Its Monday.
    pub start: NaiveDate,
    /// Tasks whose `entry` falls in the week.
    pub created: usize,
    /// Tasks whose `end` falls in the week.
    pub completed: usize,
    /// Of those completed in the week, from creation to completion. `None` if there are none.
    pub average: Option<Duration>,
}

fn monday(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// The last `weeks` weeks up to the one holding `now`, the oldest first.
pub fn weekly(tasks: &[Task], now: DateTime<Local>, weeks: usize) -> Vec<Week> {
    let last = monday(now.date_naive());
    let day = |at: Option<DateTime<Local>>| at.map(|at| monday(at.date_naive()));
    (0..weeks)
        .rev()
        .map(|back| {
            let start = last - Duration::weeks(back as i64);
            let created = tasks.iter().filter(|t| day(t.entry) == Some(start)).count();
            let done: Vec<&Task> = tasks
                .iter()
                .filter(|t| t.completed() && day(t.end) == Some(start))
                .collect();
            let took: Vec<Duration> = done.iter().filter_map(|t| t.elapsed(now)).collect();
            let average = (!took.is_empty())
                .then(|| took.iter().fold(Duration::zero(), |a, d| a + *d) / took.len() as i32);
            let completed = done.len();
            Week {
                start,
                created,
                completed,
                average,
            }
        })
        .collect()
}
