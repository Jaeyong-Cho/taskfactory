//! Which Tasks the table shows, and the projects and tags there are to pick from.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Local};

use crate::language::tr;
use crate::refresh::Summary;
use crate::stats::Period;

/// What was done to a Task in the hour, day, week, month or year holding now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    WorkedOn(Period),
    Completed(Period),
}

impl Activity {
    /// Those there are to pick from.
    pub const ALL: [Activity; 6] = [
        Activity::WorkedOn(Period::Day),
        Activity::WorkedOn(Period::Week),
        Activity::WorkedOn(Period::Month),
        Activity::Completed(Period::Day),
        Activity::Completed(Period::Week),
        Activity::Completed(Period::Month),
    ];

    /// The activity's name, as the user picks it.
    pub fn name(self) -> &'static str {
        match self {
            Activity::WorkedOn(Period::Hour) => tr("Worked this hour", "이번 시간 진행"),
            Activity::WorkedOn(Period::Day) => tr("Worked today", "오늘 진행"),
            Activity::WorkedOn(Period::Week) => tr("Worked this week", "이번 주 진행"),
            Activity::WorkedOn(Period::Month) => tr("Worked this month", "이번 달 진행"),
            Activity::WorkedOn(Period::Year) => tr("Worked this year", "올해 진행"),
            Activity::Completed(Period::Hour) => tr("Done this hour", "이번 시간 완료"),
            Activity::Completed(Period::Day) => tr("Done today", "오늘 완료"),
            Activity::Completed(Period::Week) => tr("Done this week", "이번 주 완료"),
            Activity::Completed(Period::Month) => tr("Done this month", "이번 달 완료"),
            Activity::Completed(Period::Year) => tr("Done this year", "올해 완료"),
        }
    }

    /// Whether the Task was completed in the span holding `now`, or, for `WorkedOn`, is open and
    /// active. Taskwarrior erases `start` on `done` and `stop`, so a Task started and stopped
    /// again is not known to have been worked on.
    pub fn holds(self, task: &Summary, now: DateTime<Local>) -> bool {
        let (Activity::WorkedOn(period) | Activity::Completed(period)) = self;
        let span = |at: DateTime<Local>| period.start(at.naive_local());
        if task.completed() {
            task.end.is_some_and(|end| span(end) == span(now))
        } else {
            matches!(self, Activity::WorkedOn(_)) && task.active()
        }
    }
}

/// Whether `project` is `ancestor` or one of its subprojects.
pub(crate) fn within(project: &str, ancestor: &str) -> bool {
    project
        .strip_prefix(ancestor)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

#[derive(Default)]
pub struct Filter {
    pub hide_completed: bool,
    /// The UUIDs of the Tasks that count even if completed while `hide_completed` is set.
    pub kept: HashSet<String>,
    pub project: Option<String>,
    pub tag: Option<String>,
    /// While set, it alone decides whether completed Tasks count, not `hide_completed`.
    pub activity: Option<Activity>,
    /// Text that a Task's title, project, one of its tags or one of its annotations must
    /// contain, ignoring case.
    pub search: String,
    /// The UUIDs of the Tasks whose title or annotations the Source matched to `search`.
    pub found: HashSet<String>,
}

impl Filter {
    pub fn shows(&self, task: &Summary, now: DateTime<Local>) -> bool {
        self.lists(task, now)
            && self
                .project
                .as_ref()
                .is_none_or(|project| within(&task.project, project))
            && self.tag.as_ref().is_none_or(|tag| task.tags.contains(tag))
            && self.searched(task)
    }

    /// Every project and ancestor of one, each followed by its subprojects, with the number of
    /// Tasks in it or under it. The selected project and tag do not narrow them. Under an
    /// activity the selected project stays listed with 0, so that `prune` keeps it.
    pub fn projects(&self, tasks: &[Summary], now: DateTime<Local>) -> Vec<(String, usize)> {
        // Keyed by segments, so that `a-b` does not come between `a` and `a.b`.
        let mut counts = BTreeMap::<Vec<&str>, usize>::new();
        for task in tasks.iter().filter(|task| self.lists(task, now)) {
            if task.project.is_empty() {
                continue;
            }
            let segments: Vec<&str> = task.project.split('.').collect();
            for depth in 1..=segments.len() {
                *counts.entry(segments[..depth].to_vec()).or_default() += 1;
            }
        }
        if let (Some(_), Some(selected)) = (self.activity, &self.project) {
            let segments: Vec<&str> = selected.split('.').collect();
            for depth in 1..=segments.len() {
                counts.entry(segments[..depth].to_vec()).or_default();
            }
        }
        counts
            .into_iter()
            .map(|(segments, count)| (segments.join("."), count))
            .collect()
    }

    /// The tags with the number of Tasks that carry each. The selected project and tag do not
    /// narrow them. Under an activity the selected tag stays listed with 0.
    pub fn tags(&self, tasks: &[Summary], now: DateTime<Local>) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::<&str, usize>::new();
        for tag in tasks
            .iter()
            .filter(|task| self.lists(task, now))
            .flat_map(|task| &task.tags)
        {
            *counts.entry(tag).or_default() += 1;
        }
        if let (Some(_), Some(selected)) = (self.activity, &self.tag) {
            counts.entry(selected).or_default();
        }
        counts
            .into_iter()
            .map(|(tag, count)| (tag.to_owned(), count))
            .collect()
    }

    /// Clears a selected project or tag that is not among those listed.
    pub fn prune(&mut self, projects: &[(String, usize)], tags: &[(String, usize)]) {
        let listed = |list: &[(String, usize)], selected: &String| {
            list.iter().any(|(name, _)| name == selected)
        };
        self.project = self.project.take().filter(|p| listed(projects, p));
        self.tag = self.tag.take().filter(|t| listed(tags, t));
    }

    fn searched(&self, task: &Summary) -> bool {
        let search = self.search.to_lowercase();
        search.is_empty()
            || self.found.contains(&task.uuid)
            || std::iter::once(&task.project)
                .chain(&task.tags)
                .any(|text| text.to_lowercase().contains(&search))
    }

    /// Whether the Task is left out as a completed one, when no activity is picked.
    pub fn hides(&self, task: &Summary) -> bool {
        self.hide_completed && task.completed() && !self.kept.contains(&task.uuid)
    }

    /// Whether the Task counts toward the lists.
    fn lists(&self, task: &Summary, now: DateTime<Local>) -> bool {
        match self.activity {
            Some(activity) => activity.holds(task, now),
            None => !self.hides(task),
        }
    }
}
