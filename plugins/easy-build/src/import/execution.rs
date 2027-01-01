//! Confirmed paste lifecycle, automatic spares and sequential cleanup.
use super::*;

impl Import {
    pub(super) fn validate_helper(&self, f: &Furni, info: &RoomInfo) -> Result<(), String> {
        let tile = f.tile.ok_or("Place the stack tile on the floor.")?;
        let code = &f.class.code;
        if self.preset.references_outside(f.id.number) {
            return Err(
                "That stack tile is linked by an outside WIRED selection. Choose a different one."
                    .into(),
            );
        }
        placement::Helper::select(f)?;
        let (mut width, mut height) =
            placement::stack_size(code).ok_or("Unknown stack tile size.")?;
        if matches!(f.direction, Direction::East | Direction::West) {
            std::mem::swap(&mut width, &mut height);
        }
        Area::between(tile, (tile.x + width - 1, tile.y + height - 1).into()).validate(info)?;
        self.anchor.ok_or("Select a location first.")?;
        for x in tile.x..tile.x + width {
            for y in tile.y..tile.y + height {
                let t = Tile { x, y };
                if self.reserved(t) || self.staging.as_ref().is_some_and(|s| s.contains(t)) {
                    return Err(
                        "Keep the stack tile outside the layout, snapshots and trigger area."
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn room_tile(&self, code: &str, info: &RoomInfo) -> Result<Furni, String> {
        let mut reason = None;
        for tile in crate::stacker::candidates(code, |f| f.tile.is_some_and(|t| self.on_pad(t))) {
            match self.validate_helper(&tile, info) {
                Ok(()) => return Ok(tile),
                Err(why) => reason = Some(why),
            }
        }
        Err(reason.map_or_else(
            || "No usable tile of that size found. Check the size and try Done again.".into(),
            |why| format!("No usable tile. {why}"),
        ))
    }

    pub(super) fn manual_tile(
        &mut self,
        code: &'static str,
        club: &mut Club,
    ) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| r.id == self.room && allowed(r))
            .ok_or("Room or editing rights changed.")?;
        let origin = self.anchor.ok_or("Select a location first.")?;
        let tile = self.room_tile(code, &info)?;
        self.check_edits(origin)?;
        self.preset.check_outside()?;
        let loans = self.cart.permanent_loans();
        if loans > 0 && club.remaining().is_some_and(|n| n < loans) {
            return Err("Not enough Builders' Club capacity. Abort and check again.".into());
        }
        if loans > 0 {
            self.estimated_usage = club.start_loans(loans);
        }
        self.kit = Default::default();
        self.options.stack = Some(code);
        if let Some(part) = &mut self.partial {
            part.options.stack = Some(code);
        }
        self.parking = tile.tile;
        self.temporary = tile.tile.is_some_and(|t| self.on_pad(t));
        self.helper = Some(tile);
        self.message.clear();
        self.start_run(origin);
        Ok(())
    }

    /// Immediate and delayed drops share the same manual recovery screen.
    fn queue_spare(&mut self, info: &RoomInfo, origin: Tile) -> bool {
        self.stage = Stage::Drop;
        match self.prepare_spare(info, origin) {
            Ok(drop) => self.dropping = Some(drop),
            Err(why) => self.message = why,
        }
        self.dropping.is_some()
    }

    fn prepare_spare(&mut self, info: &RoomInfo, origin: Tile) -> Result<Placement, String> {
        let mut kit = std::mem::take(&mut self.kit);
        let first = self
            .run
            .as_ref()
            .and_then(|run| run.landing(&self.preset, &self.recipe, &self.cart.sizes))
            .or_else(|| {
                self.recipe.landing(
                    self.recipe.floor_end,
                    origin,
                    &self.preset,
                    &self.cart.sizes,
                    self.staging.as_ref().and_then(Staging::anchor),
                    false,
                )
            });
        let (choice, drop) = kit.prepare_drop(
            info,
            origin,
            first,
            self.parking,
            self.cart.spare.as_ref(),
            |t| self.reserved(t) || self.staging.as_ref().is_some_and(|s| s.contains(t)),
        )?;
        self.cart.replace_spare(choice.supply);
        self.parking = Some(choice.at);
        self.kit = kit;
        Ok(drop)
    }

    fn check_edits(&self, origin: Tile) -> Result<(), String> {
        if let Some(job) = &self.replacement {
            if job.origin != origin || job.room != self.room || self.partial.is_some() {
                return Err("Use the original room, location and all replacements.".into());
            }
            if !job.unchanged() {
                return Err("Originals changed. Select again.".into());
            }
        }
        if self.wired_states
            && self
                .preset
                .furni
                .iter()
                .any(|f| matches!(f.saved_state(), Ok(Some(_))))
            && !crate::inspect::available("@state")
        {
            return Err("WIRED @state unavailable. Turn off WIRED Inspect in Settings.".into());
        }
        Ok(())
    }

    pub(super) fn begin_replacement(&mut self, club: &mut Club, collect: bool) {
        self.collect_confirmed = false;
        let Some(job) = &self.replacement else { return };
        if collect && let Err(why) = job.check_pickup() {
            self.message = format!("{why} Use Place only to keep the originals.");
            return;
        }
        match self.begin(club) {
            Ok(()) => self.collect_confirmed = collect && self.placing(),
            Err(why) => self.message = why,
        }
    }

    /// The timer owns this handoff. Closing the window after confirmation
    /// must not leave the old pieces in the room. A failed check disarms it.
    pub(crate) fn start_collection(&mut self, mover: &mut crate::mover::Mover) -> bool {
        if self.stage != Stage::End || !self.collect_confirmed {
            return false;
        }
        // A recolor receipt can follow the last placement. Keep the original
        // until all colors are confirmed. Never re-arm on a late packet.
        if let Some(deadline) = self.color_deadline {
            if Clock.open_for() >= deadline {
                self.color_deadline = None;
                self.collect_confirmed = false;
                self.message = if self.replacement.as_ref().is_some_and(|job| !job.picked_early.is_empty()) {
                    "Color confirmation timed out. Check the colors and remaining originals."
                } else {
                    "Color confirmation timed out. Originals kept. Review colors and confirm pickup."
                }.into();
                Chat.notice(&self.message);
                return false;
            }
            if self.run.as_ref().is_some_and(|r| !r.colors.ready()) {
                return false;
            }
            self.color_deadline = None;
        }
        self.collect_confirmed = false;
        if !self.complete() {
            return false;
        }
        let result = self.collect_originals(mover);
        if let Err(why) = result {
            self.message = if self
                .replacement
                .as_ref()
                .is_some_and(|job| !job.picked_early.is_empty())
            {
                format!("{why} Check the room. Unstackable originals were already picked up.")
            } else {
                format!("{why} Originals kept.")
            };
            Chat.notice(&self.message);
            return false;
        }
        true
    }

    fn collect_originals(&self, mover: &mut crate::mover::Mover) -> Result<(), String> {
        let job = self
            .replacement
            .as_ref()
            .ok_or("Replacement unavailable.")?;
        let run = self.run.as_ref().ok_or("Placement incomplete.")?;
        if self.room != job.room
            || !Room
                .info()
                .is_some_and(|r| r.id == job.room && r.can_build())
        {
            return Err("Room or rights changed.".into());
        }
        if !run.colors.ready() {
            return Err("Review the pending colors first.".into());
        }
        let groups = run
            .verified_replacements(&self.preset, job, &mover.details)
            .ok_or("Items changed or missing. Check the room before retrying pickup.")?;
        mover.pickup_originals(job, groups)
    }

    fn check_trigger_area(
        &mut self,
        info: &RoomInfo,
        origin: Tile,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        if !self.accepted_trigger {
            self.recipe
                .check_existing_triggers(origin, floor)
                .inspect_err(|_| {
                    self.trigger_review = Some(crate::restore::Recovery::ExistingTrigger);
                })?;
        }
        if !self.accepted_area {
            return self.validate_space(info, floor);
        }
        let stage = self
            .staging
            .as_mut()
            .ok_or("Choose a spot for the triggers.")?;
        stage.accept_obstruction();
        stage.check(true, floor)
    }

    pub(super) fn begin(&mut self, club: &mut Club) -> Result<(), String> {
        if self.rules.recheck || self.cart.forced_missing {
            self.refresh(club);
            return Ok(());
        }
        if let Some(why) = self.height_error() {
            return Err(why.into());
        }
        let info = Room
            .info()
            .filter(|r| r.id == self.room && allowed(r))
            .ok_or("Room or editing rights changed.")?;
        let origin = self.anchor.ok_or("Select a location first.")?;
        self.ground.invalidate();
        self.check_ground(&info, origin);
        if !self.ground.blocked.is_empty() {
            return Ok(());
        }
        self.check_edits(origin)?;
        self.preset.check_outside()?;
        self.trigger_review = None;
        let floor = self.floor.clone();
        if let Err(why) = self.check_trigger_area(&info, origin, &floor) {
            if self.stage == Stage::Ready {
                self.trigger_review
                    .get_or_insert(crate::restore::Recovery::Obstruction);
                crate::EasyBuild::PANEL.open();
            }
            return Err(why);
        }
        if self.recipe.needs_support && self.options.stack.is_none() {
            return Err(
                "Choose a stack tile in Settings to preserve the space for parked triggers.".into(),
            );
        }
        if self.options.stack.is_some() && !self.options.drop_spare && self.helper.is_none() {
            return Err("Select your stack tile first.".into());
        }
        // A room update between preview and confirmation may have changed
        // stacking without changing the displayed height.
        if self.direct && !self.direct_landing(origin, &info) {
            self.direct = false;
        }
        self.clear_ghosts();
        // Check the allowance before any floor-first items consume their loans.
        let permanent = self.cart.permanent_loans();
        if club.remaining().is_some_and(|n| n < permanent) {
            if self.using_saved_position() {
                return Err("Builders' Club capacity changed. Check again.".into());
            }
            self.cart.missing = vec!["Builders' Club capacity changed. Check again.".into()];
            self.stage = Stage::Missing;
            return Ok(());
        }
        self.kit.limit_loans(club.remaining(), permanent);
        self.message.clear();
        self.picker = Picking::None;
        if !self.direct && self.options.spare().is_some() && self.recipe.floor_end == 0 {
            // The confirmation already scanned the room for active WIRED.
            // Let inventory and spare placement each use their own tick.
            if self.staging.is_some() || self.recipe.saves > 0 {
                self.stage = Stage::PrepareSpare;
                return Ok(());
            }
            if !self.queue_spare(&info, origin) {
                return Ok(());
            }
        } else {
            if let Some(f) = &self.helper
                && Furniture.with_id(f.id).as_ref() != Some(f)
            {
                return Err("The stack tile moved. Select it again.".into());
            }
            self.start_run(origin);
        }
        if self.cart.club_count > 0 {
            self.estimated_usage = club.start_loans(self.cart.permanent_loans());
        }
        Ok(())
    }

    pub(super) fn prepare_first_spare(&mut self, club: &mut Club) -> Result<(), String> {
        if self.kit.read_initial_stock(self.cart.spare.as_ref()) {
            return Ok(());
        }
        let info = Room.info().ok_or("Room changed.")?;
        let origin = self.anchor.ok_or("Select a location first.")?;
        if self.queue_spare(&info, origin) && self.cart.club_count > 0 {
            self.estimated_usage = club.start_loans(self.cart.permanent_loans());
        }
        Ok(())
    }

    fn start_run(&mut self, origin: Tile) {
        if let Some(run) = &mut self.run {
            // Resume after the floor-only group. Its live ID mappings and
            // any skipped operations must survive the delayed spare drop.
            run.helper = self.helper.clone();
            run.staging = self.staging.take();
            if !self.accepted_trigger {
                run.check_triggers_next();
            }
            self.stage = Stage::Run;
            return;
        }
        self.eta = Default::default();
        self.recipe
            .prioritize(&self.preset, &mut self.cart.items, self.options.source);
        let mut run = Run::new(
            origin,
            self.landing_base(),
            self.helper.clone(),
            self.staging.take(),
        );
        // Recheck after a delayed drop in Run so the player can resolve
        // new obstructions without losing an already placed helper.
        if self.helper.is_some() && !self.accepted_trigger {
            run.check_triggers_next();
        }
        run.floor_base = self.base;
        run.condition_source = if self.cart.forced.contains(crate::staging::CONDITION) {
            Source::Owned
        } else {
            self.options.source
        };
        run.terrain = self.terrain.clone();
        run.floor = self.floor.clone();
        run.wired_states = self.wired_states;
        if let Some(part) = self.partial.as_ref() {
            // Report unavailable pieces and omitted settings alongside later skips.
            run.skipped = part.items + part.settings;
        }
        self.run = Some(run);
        self.stage = Stage::Run;
    }

    pub(super) fn finish(&mut self, stop: bool) {
        self.finished = !stop;
        if stop && let Some(run) = self.run.as_mut() {
            run.stopping = true;
        }
        let summary = self.run.as_ref().map_or_else(String::new, |r| r.summary());
        let action = if stop {
            "Paste stopped"
        } else if self.run.as_ref().is_some_and(|r| !r.colors.ready()) {
            "Furniture placed. Review colors below"
        } else if self.run.as_ref().is_some_and(|run| run.skipped > 0) {
            "Pasted with skips"
        } else {
            "Paste complete"
        };
        self.message = if summary.is_empty() {
            format!("{action}.")
        } else {
            format!("{action}. {summary}.")
        };
        if self.temporary
            && let Some(pickup) = self.kit.next_pickup(self.helper.as_ref())
        {
            self.picking_up = Some(pickup);
            self.stage = Stage::Return;
            return;
        }
        self.finish_conditions()
    }

    fn finish_conditions(&mut self) {
        if let Some(stage) = self.run.as_mut().and_then(|run| run.staging.as_mut())
            && stage.return_conditions(&mut self.message)
        {
            self.stage = Stage::Return;
            return;
        }
        self.end();
    }

    pub(super) fn end(&mut self) {
        self.kit.discard_initial_stock();
        self.floor.clear();
        self.kit.owned_tiles = None;
        self.clear_ghosts();
        if self.restore_floor() {
            return;
        }
        self.stage = Stage::End;
        if !self.collect_confirmed || !self.complete() {
            Chat.notice(&self.message);
        } else if self.run.as_ref().is_some_and(|r| !r.colors.ready()) {
            self.color_deadline = Some(Clock.open_for() + Duration::from_secs(2));
        }
    }

    pub(super) fn drop_spare(&mut self) -> Result<(), String> {
        // The room can change between the button click and the next tick.
        if !self.dropping.as_ref().unwrap().sent() {
            let info = Room.info().ok_or("Room changed.")?;
            self.kit.check_home(&info, |t| {
                self.reserved(t) || self.staging.as_ref().is_some_and(|s| s.contains(t))
            })?;
        }
        if let Some(id) = self.dropping.as_mut().unwrap().step(Clock.open_for())? {
            let f = Furniture
                .with_id(id.into())
                .ok_or("Cannot find the new stack tile.")?;
            self.temporary = true;
            self.helper = Some(f.clone());
            self.dropping = None;
            if self.stopping_drop {
                self.finish(true);
                return Ok(());
            }
            placement::Helper::new(&f)?;
            self.kit.track(&f);
            self.check_edits(self.anchor.unwrap())?;
            self.preset.check_outside()?;
            self.start_run(self.anchor.unwrap());
        }
        Ok(())
    }

    pub(super) fn advance_run(&mut self, details: &crate::preset::Details) -> Result<(), String> {
        let run = self.run.as_mut().unwrap();
        if run.paused.is_some() && run.review(&self.recipe, &self.preset).is_some() {
            return Ok(());
        }
        if self.options.spare().is_some() && run.needs_spare(&self.recipe) {
            // Only switch at a task boundary. Never retry a sent drop.
            if self.direct
                && run
                    .landing(&self.preset, &self.recipe, &self.cart.sizes)
                    .is_some_and(|target| self.terrain.blocked_area(target.at, target.size))
            {
                self.direct = false;
            }
            if !self.direct {
                self.staging = run.staging.take();
                let origin = run.origin;
                let info = Room.info().ok_or("Room changed.")?;
                self.queue_spare(&info, origin);
                return Ok(());
            }
        }
        if !run.stopping
            && run.paused.is_none()
            && let Some(f) = &self.helper
            && self.kit.recover(f, |t| {
                Self::reserved_at(self.anchor, &self.cart, &self.recipe, t) || run.using_spot(t)
            })?
        {
            return Ok(());
        }
        if self.kit.busy() {
            let returning_item = self.kit.releasing_idle();
            if let Some(f) = self.kit.poll(run.stopping)? {
                run.replace_spare(f.clone())?;
                self.helper = Some(f);
            }
            if run.stopping && !returning_item && !self.kit.busy() {
                self.finish(true);
            }
            return Ok(());
        }
        if let Some(f) = &self.helper
            && run.state_timeout(f.id)
            && self.kit.release_idle(f)
        {
            return Ok(());
        }
        if let Some(f) = &self.helper
            && let Some(target) = run.landing(&self.preset, &self.recipe, &self.cart.sizes)
            && self.kit.request(f, target)?
        {
            return Ok(());
        }
        if self.collect_confirmed
            && let Some(job) = &mut self.replacement
            && let Some(i) = run.next_drop(&self.recipe)
            && !placement::floor_first(&self.preset.furni[i].class_name)
            && !job.ready_for_drop(i, self.preset.furni.len())?
        {
            return Ok(());
        }
        if run.tick_with_details(&self.preset, &self.recipe, &self.cart.items, details)? {
            let stopped = run.stopping;
            self.finish(stopped)
        }
        Ok(())
    }

    pub(super) fn return_spares(&mut self) {
        if self.picking_up.is_none() || !self.kit.returning(&mut self.picking_up, &mut self.message)
        {
            self.finish_conditions();
        }
    }
}
