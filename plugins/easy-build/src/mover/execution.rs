//! Confirm the preview before touching the room. Floor-only moves run first.
use super::*;

impl Mover {
    fn await_helper(&mut self) {
        self.pending = Some(if self.options.drop_spare {
            Pending::Inventory(Clock.open_for())
        } else {
            Pending::Manual
        });
    }

    pub(super) fn apply(&mut self) {
        if self.plan.moves.is_empty() || self.mode != Mode::Adjust {
            return;
        }
        if self.queue_large(large::Purpose::Confirm) {
            return;
        }
        let current = match self.snapshot() {
            Ok(plan) => plan,
            Err(why) => {
                self.update_preview(Err(why));
                return;
            }
        };
        if current != self.plan || self.dirty {
            self.update_preview(Ok(current));
            self.message = "The room changed. Review the new preview first.".into();
            return;
        }
        // An identical natural plan needs no helper. Retain the reviewed Z,
        // facing, footprint and order. Never silently flatten a raised group.
        if self.automatic
            && self.offset.stack
            && self.helper.is_none()
            && self.plan.blocked.is_empty()
            && let Some(info) = Room.info()
            && let Ok(natural) = plan::build(
                &self.selected,
                &Furniture.all(),
                Offset {
                    stack: false,
                    ..self.offset
                },
                None,
                &self.terrain,
                info.door,
            )
            && natural == self.plan
        {
            self.offset.stack = false;
        }
        self.start_confirmed();
    }

    pub(super) fn start_confirmed(&mut self) {
        self.move_started = Some(Clock.open_for());
        let floor_first = placement::floor_first(&self.selected[&self.plan.moves[0].id].class.code);
        let helper = if self.offset.stack && !floor_first {
            let Some(h) = &self.helper else {
                self.clear_visuals();
                self.message.clear();
                self.await_helper();
                return;
            };
            Some(h)
        } else {
            None
        };
        match Run::new(self.plan.moves.len(), helper) {
            Ok(run) => {
                self.clear_visuals();
                self.run = Some(run);
                self.message.clear();
            }
            Err(why) => self.message = why,
        }
    }

    pub(super) fn advance_move(&mut self, club: &mut Club) {
        if Room
            .info()
            .is_none_or(|r| Some(r.id) != self.room || !r.can_build())
        {
            club.cancel();
            self.leave_room();
            Chat.notice("Move stopped. Room or building rights changed. Check the stack tile.");
            return;
        }
        if self.pending.is_some() || self.pickup.is_some() {
            self.prepare_tick(club);
            return;
        }
        if self
            .run
            .as_ref()
            .is_some_and(|run| run.pause.is_some() && !run.stop)
        {
            return;
        }
        // A confirmed ordinary move only read the room this tick. Reuse
        // that slot for the next step, through the normal helper checks.
        let prior = self.run.as_ref().unwrap().done;
        self.advance_step();
        if self
            .run
            .as_ref()
            .is_some_and(|r| r.done == prior + 1 && r.between_moves())
            && !placement::floor_first(&self.selected[&self.plan.moves[prior].id].class.code)
        {
            self.advance_step();
        }
    }

    fn advance_step(&mut self) {
        // Finish all direct-to-floor moves before acquiring the first spare.
        let run = self.run.as_ref().unwrap();
        if self.offset.stack
            && run.between_moves()
            && run.done > self.resume_at
            && let Some(step) = self.plan.moves.get(run.done)
            && !placement::floor_first(&self.selected[&step.id].class.code)
            && placement::floor_first(&self.selected[&self.plan.moves[run.done - 1].id].class.code)
        {
            self.resume_at = run.done;
            self.run = None;
            if let Some(helper) = &self.helper {
                self.with_tile(helper.clone());
            } else {
                self.await_helper();
            }
            return;
        }
        if self.temporary.is_some() {
            match self.prepare_landing() {
                Ok(true) => {}
                Ok(false) => return,
                Err(why) => {
                    let run = self.run.take().unwrap();
                    self.retain_selection = true;
                    self.finish_move(format!(
                        "Moved {} of {}. {why}",
                        run.done - run.skipped,
                        run.total
                    ));
                    return;
                }
            }
        }
        if let Some(msg) = self.run.as_mut().unwrap().tick(
            &self.selected,
            &self.plan.moves,
            &self.terrain,
            &self.details,
        ) {
            let run = self.run.as_ref().unwrap();
            let done = run.done - run.skipped;
            self.retain_selection = done < self.plan.moves.len();
            let mut msg = msg;
            if let Some(start) = self.move_started
                && done > 0
            {
                msg.push(' ');
                msg.push_str(&super::acquire::move_rate(
                    done,
                    Clock.open_for().saturating_sub(start).as_secs_f32(),
                ));
            }
            self.run = None;
            self.finish_move(msg);
        }
    }
}
