//! What the Timeline draws of the Tasks: which bars and marks, on which lines, over which days.
//! Independent of GPUI.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{
    DateTime, Datelike as _, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta,
};
use serde::{Deserialize, Serialize};

use crate::change::{Snapshot, Tasks};
use crate::refresh::Status;

/// The days shown before the earliest time, and after the latest one, so that there is room to
/// scroll ahead.
const DAYS_BEFORE: u64 = 3;
const DAYS_AFTER: u64 = 30;

/// The unit of the columns of the time axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Hour,
    #[default]
    Day,
    Week,
    Month,
}

impl Scale {
    /// How wide a day is drawn.
    pub fn day_width(self) -> f32 {
        match self {
            Self::Hour => 24. * 96.,
            Self::Day => 48.,
            Self::Week => 12.,
            Self::Month => 3.,
        }
    }
}

/// How far from now the axis reaches either way, five years. A time beyond, such as
/// `due:someday` in the year 9999, is drawn at that end: the axis would otherwise span millions of
/// days, too many to scroll through or to place in `f32`.
const REACH: TimeDelta = TimeDelta::days(1826);

/// What the horizontal offset of a view counts from and in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// The day it starts on.
    pub first: NaiveDate,
    pub scale: Scale,
}

/// A column of the time axis.
#[derive(Debug, PartialEq)]
pub struct Tick {
    /// How many days after the start of the axis it begins, negative when before it.
    pub from: f32,
    /// How many days it spans.
    pub days: f32,
    pub label: String,
}

/// What a row draws on the time axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// From the creation of a completed Task to its completion.
    Done(DateTime<Local>, DateTime<Local>),
    /// From the start of an active Task to now.
    Progress(DateTime<Local>, DateTime<Local>),
    /// What is still planned.
    Plan(DateTime<Local>, DateTime<Local>),
    /// Where a Task with no deadline is scheduled.
    Scheduled(DateTime<Local>),
    /// The deadline.
    Due(DateTime<Local>),
}

impl Shape {
    /// Where it begins and ends on the axis.
    pub fn span(self) -> (DateTime<Local>, DateTime<Local>) {
        match self {
            Self::Done(from, to) | Self::Progress(from, to) | Self::Plan(from, to) => (from, to),
            Self::Scheduled(at) | Self::Due(at) => (at, at),
        }
    }
}

/// The line of a Task.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub uuid: String,
    /// Empty when the Task has no date to draw. The first one is where the Task begins.
    pub shapes: Vec<Shape>,
    /// Whether it is open and its deadline has passed.
    pub overdue: bool,
}

/// One line of the Timeline, all of the same height.
#[derive(Debug, PartialEq)]
pub enum Line {
    /// Heads the Tasks of a project. Empty for those without one.
    Project(String),
    /// Heads the Tasks of the project that have no date.
    Undated,
    Task(Row),
}

pub struct Timeline {
    /// The first day of the axis.
    pub first: NaiveDate,
    /// How many days the axis spans.
    pub days: u32,
    pub lines: Vec<Line>,
}

impl Timeline {
    /// Of the Tasks `rows` among `tasks`, grouped by project. In a group, the dated ones come in
    /// the order they begin, then the others, each after those it depends on.
    pub fn new(rows: &[String], tasks: &Tasks, now: DateTime<Local>) -> Self {
        // Keyed by segments, as in the side panel, and with no project last.
        let mut projects = BTreeMap::<(bool, Vec<&str>), Vec<Row>>::new();
        let (mut earliest, mut latest) = (now, now);
        for uuid in rows {
            let Some(task) = tasks.get(uuid) else {
                continue;
            };
            let row = row(uuid, task, now);
            for (from, to) in row.shapes.iter().map(|shape| shape.span()) {
                earliest = earliest.min(from);
                latest = latest.max(to);
            }
            let project = task.project.as_str();
            let key = (project.is_empty(), project.split('.').collect());
            projects.entry(key).or_default().push(row);
        }

        let mut lines = Vec::new();
        for ((_, segments), rows) in projects {
            let (mut dated, undated): (Vec<Row>, Vec<Row>) =
                rows.into_iter().partition(|row| !row.shapes.is_empty());
            dated.sort_by_key(|row| row.shapes[0].span().0);
            lines.push(Line::Project(segments.join(".")));
            lines.extend(dated.into_iter().map(Line::Task));
            if !undated.is_empty() {
                lines.push(Line::Undated);
                lines.extend(by_dependency(undated, tasks).into_iter().map(Line::Task));
            }
        }

        let first = earliest.date_naive() - Days::new(DAYS_BEFORE);
        let last = latest.date_naive() + Days::new(DAYS_AFTER);
        Self {
            first,
            days: (last - first).num_days() as u32 + 1,
            lines,
        }
    }

    /// Extends the axis so that it has at least `before` days ahead of the earliest time and
    /// `after` days past the latest one, so that any of them can be scrolled to a given place.
    pub fn make_room(&mut self, before: u32, after: u32) {
        let before = before.saturating_sub(DAYS_BEFORE as u32);
        self.first = self.first - Days::new(before.into());
        self.days += before + after.saturating_sub(DAYS_AFTER as u32);
    }

    /// The arrows of the Task `selected`, each from the line of a Task to that of one that depends
    /// on it: what it waits for and what waits for it. A Task without a line gets none.
    pub fn arrows(&self, selected: &str, tasks: &Tasks) -> Vec<(usize, usize)> {
        let drawn = self.lines.iter().enumerate();
        let drawn = drawn.filter_map(|(line, drawn)| match drawn {
            Line::Task(row) => Some((&*row.uuid, line)),
            _ => None,
        });
        let drawn: HashMap<&str, usize> = drawn.collect();
        let Some(&at) = drawn.get(selected) else {
            return Vec::new();
        };
        let depends = |uuid: &str| tasks.get(uuid).map_or(&[][..], |task| &task.depends);
        let waited = depends(selected).iter();
        let waited = waited.filter_map(|uuid| Some((*drawn.get(&**uuid)?, at)));
        let waiting = drawn.iter();
        let waiting = waiting.filter(|(uuid, _)| depends(uuid).iter().any(|on| on == selected));
        let mut arrows: Vec<_> = waited.chain(waiting.map(|(_, &line)| (at, line))).collect();
        arrows.sort();
        arrows
    }

    /// How many days of local time lie between the start of the axis and `at`.
    pub fn days_to(&self, at: DateTime<Local>) -> f32 {
        self.days_to_wall(at.naive_local())
    }

    fn days_to_wall(&self, at: NaiveDateTime) -> f32 {
        let from_first = at - self.first.and_time(NaiveTime::MIN);
        from_first.num_seconds() as f32 / 86_400.
    }

    /// The columns of `scale` that show between `from` and `to` days after the start of the axis.
    pub fn ticks(&self, scale: Scale, from: f32, to: f32) -> Vec<Tick> {
        let (from, to) = (from.max(0.), to.min(self.days as f32));
        let date = self.first + Days::new(from as u64);
        let midnight = date.and_time(NaiveTime::MIN);
        // Where the column that holds `from` begins.
        let mut start = match scale {
            Scale::Hour => midnight + TimeDelta::hours((from.fract() * 24.) as i64),
            Scale::Day => midnight,
            Scale::Week => midnight - Days::new(date.weekday().num_days_from_monday().into()),
            Scale::Month => midnight - Days::new(date.day0().into()),
        };
        let mut ticks = Vec::new();
        while self.days_to_wall(start) < to {
            let (next, format) = match scale {
                Scale::Hour => (start + TimeDelta::hours(1), "%m/%d %H:00"),
                Scale::Day => (start + Days::new(1), "%m/%d"),
                Scale::Week => (start + Days::new(7), "%m/%d"),
                Scale::Month => (start + Months::new(1), "%Y/%m"),
            };
            let from = self.days_to_wall(start);
            ticks.push(Tick {
                from,
                days: self.days_to_wall(next) - from,
                label: start.format(format).to_string(),
            });
            start = next;
        }
        ticks
    }
}

/// How far to scroll an axis so that the time `anchor` wide units from the left edge stays there,
/// after it was scrolled `scrolled` wide units. `was` and `is` are the axis then and now.
pub fn keep_in_view(scrolled: f32, was: Axis, is: Axis, anchor: f32) -> f32 {
    let days =
        (scrolled + anchor) / was.scale.day_width() + (was.first - is.first).num_days() as f32;
    (days * is.scale.day_width() - anchor).max(0.)
}

fn row(uuid: &str, task: &Snapshot, now: DateTime<Local>) -> Row {
    let completed = task.status == Status::Completed;
    let within = |at: Option<DateTime<Local>>| at.map(|at| at.clamp(now - REACH, now + REACH));
    let (scheduled, due) = (within(task.scheduled), within(task.due));
    let mut shapes = Vec::new();
    if completed {
        let done = within(task.entry).zip(within(task.end));
        shapes.extend(done.map(|(from, to)| Shape::Done(from, to)));
    } else if let Some(start) = within(task.start) {
        shapes.push(Shape::Progress(start, now));
        shapes.extend((due.filter(|due| *due > now)).map(|due| Shape::Plan(now, due)));
    } else {
        match (scheduled, due) {
            (Some(scheduled), Some(due)) => {
                shapes.push(Shape::Plan(scheduled.min(due), scheduled.max(due)));
            }
            (Some(scheduled), None) => shapes.push(Shape::Scheduled(scheduled)),
            _ => {}
        }
    }
    shapes.extend(due.map(Shape::Due));
    Row {
        uuid: uuid.to_owned(),
        shapes,
        overdue: !completed && due.is_some_and(|due| due < now),
    }
}

/// `rows`, each after those among them that it depends on, also by way of other Tasks, and
/// otherwise in the order given.
fn by_dependency(rows: Vec<Row>, tasks: &Tasks) -> Vec<Row> {
    let order: Vec<String> = rows.iter().map(|row| row.uuid.clone()).collect();
    let mut waiting: BTreeMap<String, Row> = rows
        .into_iter()
        .map(|row| (row.uuid.clone(), row))
        .collect();
    let mut sorted = Vec::new();
    let mut visited = HashSet::new();
    // Depth first, without recursion: a chain of dependencies can be long. A Task comes back,
    // marked, once all it depends on are placed.
    let mut stack: Vec<(&str, bool)> = order.iter().rev().map(|uuid| (&**uuid, false)).collect();
    while let Some((uuid, placed_dependencies)) = stack.pop() {
        if placed_dependencies {
            sorted.extend(waiting.remove(uuid));
        } else if visited.insert(uuid) {
            stack.push((uuid, true));
            let depends = tasks.get(uuid).map(|task| task.depends.as_slice());
            let depends = depends.unwrap_or_default().iter().rev();
            stack.extend(depends.map(|uuid| (&**uuid, false)));
        }
    }
    sorted
}
