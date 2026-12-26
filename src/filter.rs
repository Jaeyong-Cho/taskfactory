//! Which Tasks the table shows, and the projects and tags there are to pick from.

use std::collections::BTreeMap;

use crate::refresh::Task;

#[derive(Default)]
pub struct Filter {
    pub hide_completed: bool,
    pub project: Option<String>,
    pub tag: Option<String>,
    /// Text that a Task's title, project, one of its tags or one of its annotations must
    /// contain, ignoring case.
    pub search: String,
}

impl Filter {
    pub fn shows(&self, task: &Task) -> bool {
        self.lists(task)
            && self.project.as_ref().is_none_or(|project| {
                task.project
                    .strip_prefix(project.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
            && self.tag.as_ref().is_none_or(|tag| task.tags.contains(tag))
            && self.searched(task)
    }

    /// Every project and ancestor of one, each followed by its subprojects, with the number of
    /// Tasks in it or under it. The selection does not narrow them.
    pub fn projects(&self, tasks: &[Task]) -> Vec<(String, usize)> {
        // Keyed by segments, so that `a-b` does not come between `a` and `a.b`.
        let mut counts = BTreeMap::<Vec<&str>, usize>::new();
        for task in tasks.iter().filter(|task| self.lists(task)) {
            if task.project.is_empty() {
                continue;
            }
            let segments: Vec<&str> = task.project.split('.').collect();
            for depth in 1..=segments.len() {
                *counts.entry(segments[..depth].to_vec()).or_default() += 1;
            }
        }
        counts
            .into_iter()
            .map(|(segments, count)| (segments.join("."), count))
            .collect()
    }

    /// The tags with the number of Tasks that carry each. The selection does not narrow them.
    pub fn tags(&self, tasks: &[Task]) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::<&str, usize>::new();
        for tag in tasks
            .iter()
            .filter(|task| self.lists(task))
            .flat_map(|task| &task.tags)
        {
            *counts.entry(tag).or_default() += 1;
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

    fn searched(&self, task: &Task) -> bool {
        let search = self.search.to_lowercase();
        search.is_empty()
            || [&task.description, &task.project]
                .into_iter()
                .chain(&task.tags)
                .chain(task.annotations.iter().map(|item| &item.description))
                .any(|text| text.to_lowercase().contains(&search))
    }

    /// Whether the Task counts toward the lists.
    fn lists(&self, task: &Task) -> bool {
        !(self.hide_completed && task.completed())
    }
}
