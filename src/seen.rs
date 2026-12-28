//! Keeping up what the user has seen, and the Unseen Changes that follow from it.

use std::path::PathBuf;
use std::rc::Rc;

use crate::{Taskfactory, detail, layout_file};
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

    /// The UUID of the Task that the detail panel shows, if it shows one.
    pub fn shown(&self, cx: &App) -> Option<String> {
        let table = self.table.read(cx);
        let selected = table
            .selected_row()
            .filter(|_| self.detail != detail::View::Closed)
            .and_then(|row| table.delegate().tasks.get(row));
        let task = self.peeked.as_ref().or(selected)?;
        Some(task.summary.uuid.clone())
    }

    /// Acknowledges what the user sees in the detail panel of a window that is `active`, and
    /// remembers what it shows in one that is not.
    pub fn see_shown(&mut self, active: bool, cx: &mut Context<Self>) {
        let shown = self.shown(cx);
        let record = self.record.as_mut();
        if record.is_some_and(|r| r.look(shown.as_deref(), active, &self.state.tasks)) {
            self.seen_changed(cx);
        }
    }
}
