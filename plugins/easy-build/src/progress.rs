//! A read-only view over the active cursor. No second counter to synchronize
//! after a retry, a skip, or a switch from floor-only items to a spare.
use plugins::prelude::Ui;

pub(crate) struct Progress {
    done: usize,
    total: usize,
}

impl Progress {
    pub fn new(done: usize, total: usize) -> Self {
        Self {
            done: done.min(total),
            total,
        }
    }

    pub fn show(&self, ui: &mut Ui, label: &str) {
        if self.total == 0 {
            return;
        }
        let left = self.total - self.done;
        self.status(
            ui,
            &format!("{label}  {} / {}  ({left} left)", self.done, self.total),
        );
    }

    pub fn status(&self, ui: &mut Ui, message: &str) {
        ui.progress(message, self.done as f32 / self.total.max(1) as f32);
    }
}
