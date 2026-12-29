//! Keep the reviewed move and confirmed prefix intact across pauses.
//! A pending furniture move can be observed again, never submitted twice.
use super::*;

impl Mover {
    fn check_resume(&self, run: &Run) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| Some(r.id) == self.room && r.can_build())
            .ok_or("Return to the same editable room.")?;
        let all = Furniture.all();
        let live: BTreeMap<_, _> = all.iter().map(|f| (f.id, f)).collect();
        let mut pending = Selection::new();
        let mut next = run.done;
        for (index, step) in self.plan.moves.iter().enumerate() {
            if self.skipped_moves.contains(&index) {
                continue;
            }
            let before = &self.selected[&step.id];
            let f = *live
                .get(&step.id)
                .ok_or_else(|| format!("Item {} is missing.", step.id))?;
            if f.class.code != before.class.code || f.owner_id != before.owner_id {
                return Err(format!("Item {} changed owner or type.", step.id));
            }
            if index < run.done || (index == run.done && run.sent()) {
                if f.tile != Some(step.tile)
                    || f.direction != step.direction
                    || !same_level(f.height, step.height)
                {
                    return Err(format!(
                        "Check item {} at ({}, {}), Z {:.2}. Its move won't be repeated.",
                        step.id, step.tile.x, step.tile.y, step.height
                    ));
                }
                next = index + 1;
            } else {
                if !same_except_state(before, f) {
                    return Err(format!(
                        "Item {} changed. Restore it or stop and review.",
                        step.id
                    ));
                }
                pending.insert(step.id, f.clone());
            }
        }
        if next < self.plan.moves.len() {
            // Flattening is already reflected in each reviewed endpoint.
            plan::at_positions(
                &pending,
                &all,
                Offset {
                    stack: self.offset.stack,
                    ..Default::default()
                },
                None,
                &self.terrain,
                info.door,
                &self.plan.moves[next..],
            )?;
        }
        Ok(())
    }

    pub(super) fn recovery_controls(&mut self, ui: &mut Ui) -> bool {
        let Some(run) = &self.run else { return false };
        let Some(reason) = &run.pause else {
            return false;
        };
        if run.stop {
            return false;
        }
        ui.title("Move paused");
        crate::progress::Progress::new(run.done, run.total).show(ui, "Moved", &mut self.eta, true);
        ui.text(reason).color(Color::rgb(148, 57, 20));
        if let Some(step) = self.plan.moves.get(run.done) {
            ui.text(format!(
                "{}  ·  ({}, {})  ·  Z {:.2}",
                crate::labels::name(&self.selected[&step.id]),
                step.tile.x,
                step.tile.y,
                step.height
            ))
            .small();
        }
        if run.restoring {
            ui.text("You may need to return the furniture or stack tile yourself.")
                .small();
            let run = self.run.as_mut().unwrap();
            ui.row(|ui| {
                if ui.button("Retry").clicked() {
                    run.resume();
                } else if ui.button("Leave in place").clicked() {
                    run.leave_helper();
                }
            });
            return true;
        }
        if run.sent() {
            ui.text("Waiting for the room. Recheck only reads the item.")
                .small();
        }
        let (mut resume, mut stop, mut skip) = (false, false, false);
        ui.row(|ui| {
            resume = ui
                .button(if run.sent() { "Recheck" } else { "Resume" })
                .clicked();
            skip = run.done < run.total && ui.button("Skip").clicked();
            stop = ui.button("Stop moving").clicked();
        });
        if stop {
            self.cancel();
        } else if resume || skip {
            if skip {
                self.skipped_moves.insert(run.done);
                self.run.as_mut().unwrap().skip();
            }
            let result = self.check_resume(self.run.as_ref().unwrap());
            let run = self.run.as_mut().unwrap();
            match result {
                Ok(()) => run.resume(),
                Err(why) => run.pause = Some(why),
            }
        }
        true
    }

    pub(super) fn reset_after_move(&mut self) {
        if !self.retain_selection {
            self.reset();
            return;
        }
        let room = self.room;
        let mut items = Selection::new();
        for f in self.selected.values() {
            if let Some(now) = f.now().filter(|x| {
                x.class.code == f.class.code && x.owner_id == f.owner_id && x.tile.is_some()
            }) {
                items.insert(now.id, now);
            }
        }
        self.reset();
        self.room = room;
        self.mode = Mode::Ready;
        self.selected = items.clone();
        self.candidates = items;
        self.render();
    }
}
