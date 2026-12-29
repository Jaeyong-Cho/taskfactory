//! Keeping up what the user has seen, and the Unseen Changes that follow from it.

use std::path::PathBuf;
use std::rc::Rc;

use crate::{Taskfactory, layout_file};
use gpui_kit::*;
use taskfactory::change::{Record, Seen};

/// Where the app keeps what the user has seen of each machine, beside the `layout_file`.
fn seen_file() -> Option<PathBuf> {
    Some(layout_file()?.with_file_name("seen.json"))
}

impl Taskfactory {
    /// Takes up what an earlier run or attach kept of the `State`'s machine. All Tasks of one
    /// that nothing is kept of are seen.
    pub fn recall_seen(&mut self) {
        let machine = &self.state.machine;
        if self.record.as_ref().is_some_and(|r| r.machine == *machine) {
            return;
        }
        let kept = seen_file().and_then(|file| Seen::load(&file, machine));
        let first = kept.is_none();
        let seen = kept.unwrap_or_else(|| Seen::new(&self.state.tasks));
        self.record = Some(Record::new(machine.clone(), seen));
        if first {
            self.save_seen();
        }
    }

    fn save_seen(&self) {
        let (Some(record), Some(file)) = (&self.record, seen_file()) else {
            return;
        };
        if let Err(error) = record.seen.save(&file, &record.machine) {
            eprintln!("{}: {error}", file.display());
        }
    }

    /// Lists anew how the Tasks differ from how they were seen.
    pub fn recount(&mut self, cx: &mut Context<Self>) {
        let unseen = self.record.as_ref();
        let unseen = unseen.map(|r| r.seen.unseen(&self.state.tasks));
        self.unseen = Rc::new(unseen.unwrap_or_default());
        self.table.update(cx, |table, cx| {
            table.delegate_mut().unseen = self.unseen.clone();
            cx.notify();
        });
        cx.notify();
    }

    /// Saves and lists anew after something was acknowledged.
    fn seen_changed(&mut self, cx: &mut Context<Self>) {
        self.save_seen();
        self.recount(cx);
    }

    /// Acknowledges the Changes of the Task.
    pub fn see(&mut self, uuid: &str, cx: &mut Context<Self>) {
        let record = self.record.as_mut();
        if record.is_some_and(|r| r.see(uuid, &self.state.tasks)) {
            self.seen_changed(cx);
        }
    }

    pub fn see_all(&mut self, cx: &mut Context<Self>) {
        if let Some(record) = &mut self.record {
            record.seen.see_all(&self.state.tasks);
        }
        self.seen_changed(cx);
    }

    /// The UUID of the Task whose detail the user sees, if any: in the dialog over the
    /// Timeline's, or else in the detail panel, which the Timeline's dialog covers.
    pub fn shown(&self, cx: &App) -> Option<String> {
        let task = match &self.expanded.detail {
            Some(dialog) => dialog.task.as_ref(),
            None if self.expanded.open => None,
            None => self.detailed(cx),
        };
        Some(task?.summary.uuid.clone())
    }

    /// Acknowledges what the user sees the detail of in a window that is `active`, and
    /// remembers what it shows in one that is not.
    pub fn see_shown(&mut self, active: bool, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        let record = self.record.as_mut();
        if record.is_some_and(|r| r.look(shown.as_deref(), active, &self.state.tasks)) {
            self.seen_changed(cx);
        }
    }
}
