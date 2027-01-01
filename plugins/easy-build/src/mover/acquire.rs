//! Acquire a temporary stack tile only after the user confirms the preview.
use super::*;
use crate::{
    placement::Placement,
    preset::Preset,
    stacker,
    supply::{self, Stock},
};
use std::collections::BTreeSet;

pub(super) fn move_rate(done: usize, seconds: f32) -> String {
    format!(
        "{seconds:.1}s elapsed, {:.1} items/s",
        done as f32 / seconds.max(0.1)
    )
}

pub(super) enum Pending {
    Inventory(Duration),
    Club(Stock),
    Drop(Box<Placement>),
    Manual,
}

impl Mover {
    pub fn configure(&mut self, mut options: Options, preferred: &str) {
        let enabled = options.stack.is_some();
        if !enabled {
            // Explicitly turning the checkbox back on uses the saved tile size.
            options.stack = Some(supply::stack_code(preferred));
            options.drop_spare = true;
        }
        if self.stack_default != enabled
            || self.options.stack != options.stack
            || self.options.drop_spare != options.drop_spare
        {
            self.stack_default = enabled;
            self.helper = None;
            if self.mode.preview() {
                self.offset.stack = enabled;
                self.dirty = true;
            }
        }
        self.options = options;
        if self.mode.preview() && self.dirty && self.mode != Mode::Helper {
            self.auto_helper();
        }
    }

    pub(super) fn targets(&self) -> BTreeSet<Tile> {
        self.plan
            .moves
            .iter()
            .flat_map(|step| plan::cells(&self.selected[&step.id], step.tile, step.direction))
            .collect()
    }

    pub(super) fn room_tile(&self, code: &str) -> Result<Furni, String> {
        let targets = self.targets();
        stacker::candidates(code, |_| false)
            .find(|f| {
                !self.selected.contains_key(&f.id)
                    && !targets.iter().any(|&t| placement::occupies(f, t))
                    && placement::Helper::select(f).is_ok()
            })
            .ok_or_else(|| {
                "No usable tile of that size found. Check the size, location and owner.".into()
            })
    }

    pub fn observe_loan(&mut self, loan: &crate::placement::LoanEvent) {
        self.kit.observe_loan(loan);
        if let Some(Pending::Drop(drop)) = &mut self.pending {
            drop.observe_loan(loan);
        }
    }

    pub fn added(&mut self, f: &Furni) {
        self.kit.added(f);
        if let Some(Pending::Drop(drop)) = &mut self.pending {
            drop.added(f);
        }
    }

    pub fn gone(&mut self, f: &OwnedFurni) {
        self.kit.gone(f);
        if let Some(Pending::Drop(drop)) = &mut self.pending {
            drop.gone(f);
        }
    }

    pub fn progress(&mut self, ui: &mut Ui, size: &mut String, club: &mut Club) {
        self.seen = Some(Clock.open_for());
        if self.wall_progress(ui) || self.batch_progress(ui) {
            return;
        }
        if self.recovery_controls(ui) {
            return;
        }
        if let Some(run) = &mut self.run {
            ui.title("Moving furniture");
            let progress = crate::progress::Progress::new(run.done, run.total);
            if let Some(message) = run.status() {
                progress.status(ui, message, &mut self.eta, true);
            } else {
                progress.show(ui, "Moved", &mut self.eta, false);
                if let Some(step) = self.plan.moves.get(run.done)
                    && let Some(f) = self.selected.get(&step.id)
                {
                    ui.text(crate::labels::name(f)).small().tip(&f.class.code);
                }
            }
            if let Some(start) = self.move_started
                && run.done >= 2
            {
                let elapsed = Clock.open_for().saturating_sub(start).as_secs_f32();
                ui.text(move_rate(run.done, elapsed)).small();
            } else {
                ui.text("Completed moves stay in the room.").small();
            }
            if run.status().is_none() {
                ui.row(|ui| {
                    if ui.button("Pause").clicked() {
                        run.pause = Some("Paused by you.".into());
                    }
                    if ui.button("Stop moving").clicked() {
                        run.stop = true;
                    }
                });
            }
        } else if self.pickup.is_some() {
            ui.text("Picking up the stack tile...");
        } else if self.stopping {
            ui.text("Waiting for the stack tile before stopping...");
        } else if matches!(self.pending, Some(Pending::Manual)) {
            match stacker::recovery(ui, size, &mut self.message, self.options.drop_spare) {
                stacker::Action::Wait => {}
                stacker::Action::Abort => {
                    club.cancel();
                    self.finish_move("Move cancelled.".into());
                }
                stacker::Action::Done(code) => match self.room_tile(code) {
                    Ok(f) => self.with_tile(f),
                    Err(why) => self.message = why,
                },
            }
        } else {
            if let Some(Pending::Drop(drop)) = &self.pending {
                ui.text(drop.stack_progress());
            } else {
                ui.text("Preparing the stack tile...");
            }
            if ui.button("Stop moving").clicked() {
                self.cancel();
            }
        }
    }

    pub(super) fn with_tile(&mut self, f: Furni) {
        self.helper = Some(f);
        if self.queue_large(large::Purpose::Helper) {
            return;
        }
        // Furniture may have moved during the availability check or a manual drop.
        if self.snapshot().as_ref() != Ok(&self.plan) {
            self.finish_move("Move cancelled. The room or stack tile changed the preview. Check the selection and tile size.".into());
            return;
        }
        self.begin_with_helper();
    }

    pub(super) fn begin_with_helper(&mut self) {
        match Run::new(self.plan.moves.len(), self.helper.as_ref()) {
            Ok(mut run) => {
                run.done = self.resume_at;
                run.skipped = self.skipped_moves.len();
                self.pending = None;
                self.run = Some(run);
                self.message.clear();
            }
            Err(why) => self.finish_move(why),
        }
    }

    pub(super) fn finish_move(&mut self, message: String) {
        if self.pending.is_some() {
            self.retain_selection = true;
        }
        self.pending = None;
        self.pickup = self.kit.next_pickup(self.temporary.take().as_ref());
        self.message = message;
        if self.pickup.is_none() {
            self.complete_move();
        }
    }

    fn complete_move(&mut self) {
        let message = std::mem::take(&mut self.message);
        self.reset_after_move();
        self.message = message;
        Chat.notice(&self.message);
    }

    pub(super) fn prepare_tick(&mut self, club: &mut Club) {
        if self.pickup.is_some() {
            if !self.kit.returning(&mut self.pickup, &mut self.message) {
                self.complete_move();
            }
            return;
        }
        if self.stopping && !matches!(&self.pending, Some(Pending::Drop(drop)) if drop.sent()) {
            club.cancel();
            self.finish_move("Move cancelled.".into());
            return;
        }
        if let Err(why) = self.acquire(club) {
            club.cancel();
            if self.stopping {
                self.finish_move("Move cancelled. Check the stack tile in the room.".into());
            } else {
                self.pending = Some(Pending::Manual);
                self.message = why;
            }
        }
    }

    fn landing(&self, index: usize) -> Option<stacker::Landing> {
        let step = self.plan.moves.get(index)?;
        let f = self.selected.get(&step.id)?;
        Some(stacker::Landing {
            at: step.tile,
            size: placement::dimensions(&f.class, step.direction),
            exclude: None,
        })
    }

    pub(super) fn prepare_landing(&mut self) -> Result<bool, String> {
        let run = self.run.as_ref().unwrap();
        if self.kit.busy() {
            let stop = run.stop;
            if let Some(f) = self.kit.poll(stop)? {
                self.run.as_mut().unwrap().replace_spare(&f)?;
                self.helper = Some(f.clone());
                self.temporary = Some(f);
            } else if stop && !self.kit.busy() {
                let run = self.run.take().unwrap();
                self.finish_move(format!("Moved {} of {}. Stopped.", run.done, run.total));
            }
            return Ok(false);
        }
        if run.between_moves()
            && let Some(target) = self.landing(run.done)
        {
            return self
                .kit
                .request(self.temporary.as_ref().unwrap(), target)
                .map(|sent| !sent);
        }
        Ok(true)
    }

    fn acquire(&mut self, club: &mut Club) -> Result<(), String> {
        let now = Clock.open_for();
        let layout = Preset::default();
        let mut stock = match self.pending.take().unwrap() {
            Pending::Manual => {
                self.pending = Some(Pending::Manual);
                return Ok(());
            }
            Pending::Inventory(start) => {
                let mut stock = Stock::count(&layout, self.options);
                let Some(items) = stock.inventory(self.options.source, start, now)? else {
                    self.pending = Some(Pending::Inventory(start));
                    return Ok(());
                };
                stock.add(items);
                if stock.begin_club(self.options, club, true) {
                    self.pending = Some(Pending::Club(stock));
                    return Ok(());
                }
                stock
            }
            Pending::Club(stock) => {
                if !club.step(now) {
                    self.pending = Some(Pending::Club(stock));
                    return Ok(());
                }
                stock
            }
            Pending::Drop(mut drop) => {
                let id = drop.step(now)?;
                if let Some(id) = id {
                    let f = Furniture
                        .with_id(id.into())
                        .ok_or("The new tile disappeared.")?;
                    self.temporary = Some(f.clone());
                    if self.stopping {
                        self.finish_move("Move cancelled.".into());
                    } else {
                        self.with_tile(f);
                    }
                } else {
                    self.pending = Some(Pending::Drop(drop));
                }
                return Ok(());
            }
        };
        let cart = stock.allocate(&layout, self.options, club)?;
        let info = Room.info().ok_or("Room changed.")?;
        let targets = self.targets();
        let mut kit = stacker::Kit::new(self.options, club, &[]);
        kit.owned_tiles = Some(stock.tools(&cart));
        let (choice, mut drop) = kit.prepare_drop(
            &info,
            self.plan.moves[self.resume_at].tile,
            self.landing(self.resume_at),
            None,
            cart.spare.as_ref(),
            |t| targets.contains(&t),
        )?;
        // Move has no inventory-arrival subscription. After this first
        // reservation, look up returned tools live when switching sizes.
        kit.owned_tiles = None;
        self.kit = kit;
        if matches!(choice.supply, supply::Supply::Club(_)) {
            club.start_loans(0);
        }
        drop.step(now)?;
        self.pending = Some(Pending::Drop(Box::new(drop)));
        Ok(())
    }
}
