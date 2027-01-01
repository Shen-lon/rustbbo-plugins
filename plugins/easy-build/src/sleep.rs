//! No startup timer. Commands, input and window actions start work directly.
//! Keep the automation clock separate from local selection cleanup.
use super::*;

impl EasyBuild {
    // SDK redraws can switch tabs or close a preview. An already scheduled
    // step owns the transition to sleep, including any selection cleanup.
    pub(super) fn wake(&mut self) {
        self.sync_fade();
        if self.timer.is_stopped() {
            self.sync_timers();
        }
    }

    fn needs_steps(&self) -> bool {
        self.reading_links()
            || self.snapshot.is_some()
            || self
                .job
                .as_ref()
                .is_some_and(|job| !job.awaiting_choice && job.paused.is_none())
            || self.importing.as_ref().is_some_and(|job| job.needs_steps())
            || self.mover.needs_steps()
            || self.tool.busy()
    }

    // Overlay callbacks return drawing marks only. Rustbbo applies theme
    // requests from timer callbacks. Poll only while a room picker is active.
    fn sync_fade(&mut self) {
        if !self.targeting() {
            self.fade_timer.stop();
            self.fade(false);
        } else if self.fade_timer.is_stopped() {
            self.fade_timer
                .every(Duration::from_millis(80), Self::check_pointer);
        }
    }

    fn check_pointer(&mut self) {
        if !self.targeting() {
            self.sync_fade();
            return;
        }
        self.fade(matches!(
            Pointer.target(),
            Target::Tile(_) | Target::Furni(_) | Target::Wall
        ));
    }

    pub(super) fn sync_timers(&mut self) {
        self.sync_fade();
        if self.needs_steps() {
            self.expiry.stop();
            if self.timer.is_stopped() {
                self.last_advance.get_or_insert_with(|| Clock.open_for());
                self.timer
                    .automate(Duration::from_millis(100), Self::run_step);
            }
            return;
        }
        self.held_nudge = None;
        self.timer.stop();
        // A picker can outlive its window. Check its actual deadline, without
        // running the job loop or restarting a timer on every window redraw.
        let selection = if self.job.is_none() && self.importing.is_none() {
            self.mover.expires_at()
        } else {
            None
        };
        let next = [
            selection,
            self.tool.expires_at(),
            self.settings_picker.expires_at(),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(deadline) = next {
            if self.expiry.is_stopped() || self.expiry_at.is_some_and(|at| at > deadline) {
                let wait = deadline.saturating_sub(Clock.open_for()) + Duration::from_millis(1);
                self.expiry.after(wait, Self::expire_inputs);
                self.expiry_at = Some(deadline);
            }
        } else {
            self.expiry.stop();
            self.expiry_at = None;
        }
    }

    fn expire_inputs(&mut self) {
        let now = Clock.open_for();
        if self.tool.expires_at().is_some_and(|at| now > at) {
            self.tool.disarm();
        }
        if self.job.is_none()
            && self.importing.is_none()
            && self.mover.expires_at().is_some_and(|at| now > at)
        {
            if self.save_request.is_some() {
                // A closed prompt retains its draft. Hide the highlights but
                // keep the picks for the normal checks when Save is pressed.
                self.mover.suspend();
            } else {
                self.mover.leave_window();
            }
        }
        self.settings_picker.expire();
        self.sync_timers();
    }

    fn run_step(&mut self) {
        if self.needs_steps() && !self.mover.advance_selection(&self.class_filter) {
            self.repeat_nudge();
            self.advance();
        }
        self.sync_timers();
    }
}
