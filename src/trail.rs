//! The way back through the dependencies that were opened.

/// The steps `(from, to)` taken by opening dependencies, by UUID.
#[derive(Default)]
pub struct Trail(Vec<(String, String)>);

impl Trail {
    /// Records that the dependency `to` was opened from `from`. An old trail that did not lead to
    /// `from` is dropped.
    pub fn follow(&mut self, from: &str, to: &str) {
        if self.previous(from).is_none() {
            self.0.clear();
        }
        self.0.push((from.to_owned(), to.to_owned()));
    }

    /// The Task that `at` was opened from, if the last step led to `at`.
    pub fn previous(&self, at: &str) -> Option<&str> {
        self.0
            .last()
            .filter(|(_, to)| to == at)
            .map(|(from, _)| from.as_str())
    }

    /// Takes the last step back, returning the Task it was taken from.
    pub fn back(&mut self) -> Option<String> {
        self.0.pop().map(|(from, _)| from)
    }
}
