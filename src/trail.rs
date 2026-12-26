//! The way back through the dependencies that were opened.

/// The steps `(from, title of from, to)` taken by opening dependencies, `from` and `to` by UUID.
#[derive(Default)]
pub struct Trail(Vec<(String, String, String)>);

impl Trail {
    /// Records that the dependency `to` was opened from `from`, titled `title`. An old trail that
    /// did not lead to `from` is dropped.
    pub fn follow(&mut self, from: &str, title: &str, to: &str) {
        if self.previous(from).is_none() {
            self.0.clear();
        }
        self.0
            .push((from.to_owned(), title.to_owned(), to.to_owned()));
    }

    /// The UUID and title of the Task that `at` was opened from, if the last step led to `at`.
    pub fn previous(&self, at: &str) -> Option<(&str, &str)> {
        self.0
            .last()
            .filter(|(_, _, to)| to == at)
            .map(|(from, title, _)| (from.as_str(), title.as_str()))
    }

    /// Takes the last step back, returning the Task it was taken from.
    pub fn back(&mut self) -> Option<String> {
        self.0.pop().map(|(from, ..)| from)
    }
}
