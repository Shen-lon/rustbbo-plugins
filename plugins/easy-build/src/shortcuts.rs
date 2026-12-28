use super::*;

// Rustbbo suppresses OS repeats. Use the existing active preview clock and
// never enqueue missed steps if a frame was slow or the window lost focus.
#[derive(Clone, Copy)]
pub(super) struct HeldNudge {
    axis: usize,
    delta: i32,
    next: Duration,
    expires: Duration,
}

impl EasyBuild {
    pub(super) fn can_nudge(&self, height: bool) -> bool {
        if self.changing_settings
            || self.save_request.is_some()
            || self.snapshot.is_some()
            || self.job.is_some()
        {
            return false;
        }
        match (self.active_tab, &self.importing) {
            (Some("Move"), None) => self.mover.can_nudge(height),
            (Some("Paste"), Some(job)) => job.can_nudge(height),
            _ => false,
        }
    }

    pub(super) fn nudge(&mut self, axis: usize, delta: i32) {
        if self.can_nudge(axis == 2) {
            self.move_preview(axis, delta);
            let now = Clock.open_for();
            self.held_nudge = Some(HeldNudge {
                axis,
                delta,
                next: now + Duration::from_millis(350),
                expires: now + Duration::from_secs(12),
            });
            self.wake();
        }
    }

    fn move_preview(&mut self, axis: usize, delta: i32) {
        if let Some(job) = &mut self.importing {
            job.nudge(axis, delta);
        } else {
            self.mover.nudge(axis, delta);
        }
    }

    pub(super) fn repeat_nudge(&mut self) {
        let Some(mut held) = self.held_nudge.take() else {
            return;
        };
        let now = Clock.open_for();
        if now >= held.expires || !self.can_nudge(held.axis == 2) {
            return;
        }
        if now >= held.next {
            self.move_preview(held.axis, held.delta);
            held.next = now + Duration::from_millis(100);
        }
        self.held_nudge = Some(held);
    }

    pub(super) fn preview_last(&mut self) -> Result<(), String> {
        if self.latest.is_empty() {
            return Err("Copy a tile or area first.".into());
        }
        self.next_tab = Some("Paste");
        let name = if self.last.is_empty() {
            "Last copy"
        } else {
            &self.last
        };
        self.start_paste((name.to_owned(), self.latest.clone()))
    }
}
