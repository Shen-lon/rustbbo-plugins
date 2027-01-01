//! A single item from its placement request to its confirmed final state.
use super::*;

#[derive(Clone, Copy, Debug)]
enum Source {
    Inventory(i32),
    Club,
}

impl Source {
    fn matches(self, f: &Furni, owner: i32) -> bool {
        match self {
            Self::Club => club_id(f.id.number),
            Self::Inventory(_) => !club_id(f.id.number) && f.owner_id == owner,
        }
    }
}

// A fixed-color BC class and a recolorable class can share geometry but
// have distinct offers. A visually similar arrival is never an exact receipt.
fn legacy_pair(a: &str, b: &str) -> bool {
    let (fixed, modern) = if a.contains('*') { (a, b) } else { (b, a) };
    fixed.split_once('*').is_some_and(|(base, suffix)| {
        base.starts_with("bc_")
            && suffix.parse::<u16>().is_ok()
            && modern.strip_suffix("_recolorable") == Some(base)
    })
}

#[derive(Debug)]
enum Correction {
    None,
    Select,
    Prepare,
    Sent(Duration),
}

/// Borrow the room data shared by every drop in the current paste.
pub(crate) struct BatchContext<'a> {
    pub staging: Option<&'a crate::staging::Staging>,
    pub terrain: Option<&'a crate::terrain::Terrain>,
    pub prior: Option<&'a BTreeSet<i32>>,
    pub floor: &'a crate::space::Floor,
    pub details: &'a crate::preset::Details,
}

#[derive(Debug)]
pub(crate) struct Placement {
    source: Source,
    loan: Loan,
    alternate: Option<(Source, Duration)>,
    retired: Option<Source>,
    similar: bool,
    owner: i32,
    class: String,
    tile: Tile,
    direction: Direction,
    size: (i32, i32),
    z: f32,
    state: Option<i32>,
    pub(crate) wired_state: bool,
    wired_sent: Option<Duration>,
    // The pending drop may be on clear floor. tile/z remain the final pose.
    work: Option<(Tile, f32)>,
    avoid: Vec<Tile>,
    helper: Option<Helper>,
    using_helper: bool,
    saved_stack: bool,
    correction: Correction,
    sent: bool,
    waiting: Option<Duration>,
    // Keep the drop position separate from the final pose. Some items are
    // first placed on clear floor for their state change.
    already_here: BTreeSet<i32>,
    next_check: Duration,
    candidate: Option<i32>,
    ambiguous: bool,
    removed: bool,
    change: Option<StateChange>,
}

impl Placement {
    pub fn new(
        item: &Place,
        owned: &OwnedFurni,
        origin: Tile,
        base: f32,
        helper: Option<&Furni>,
    ) -> Result<Self, String> {
        if owned.class.on_wall || owned.class.code != item.class_name {
            return Err(format!(
                "Inventory item {} does not match {}.",
                owned.id, item.class_name
            ));
        }
        Self::for_source(
            item,
            Source::Inventory(owned.id),
            origin,
            base,
            helper,
            Some(&owned.class),
        )
    }

    pub fn builder(
        item: &Place,
        class: &FurniClass,
        origin: Tile,
        base: f32,
        helper: Option<&Furni>,
    ) -> Result<Self, String> {
        if class.on_wall || class.code != item.class_name {
            return Err(format!(
                "Invalid BC furniture type for {}.",
                item.class_name
            ));
        }
        Self::for_source(item, Source::Club, origin, base, helper, Some(class))
    }

    fn for_source(
        item: &Place,
        source: Source,
        origin: Tile,
        base: f32,
        helper: Option<&Furni>,
        class: Option<&FurniClass>,
    ) -> Result<Self, String> {
        let z = base + item.location.z;
        let saved_stack = saved_stack(item);
        if !z.is_finite() || z < 0.0 || (saved_stack && z > MAX_STACK) {
            return Err(format!("Invalid target height for {}.", item.class_name));
        }
        let x = origin
            .x
            .checked_add(item.location.x)
            .ok_or("Invalid target X.")?;
        let y = origin
            .y
            .checked_add(item.location.y)
            .ok_or("Invalid target Y.")?;
        if x < 0 || y < 0 {
            return Err("Negative tile position.".into());
        }
        let direction = Direction::ALL
            .get(item.rotation as usize)
            .copied()
            .ok_or("Unknown rotation.")?;
        let state = if saved_stack || Kind::from_code(&item.class_name).is_some() {
            None
        } else {
            item.saved_state()
                .map_err(|_| format!("Invalid numeric state for {}.", item.class_name))?
        };
        let removed = matches!(source, Source::Club);
        Ok(Self {
            source,
            loan: Loan::default(),
            alternate: None,
            retired: None,
            similar: false,
            owner: player()?,
            class: item.class_name.clone(),
            tile: Tile { x, y },
            direction,
            size: class.map_or((1, 1), |c| dimensions(c, direction)),
            z,
            state,
            wired_state: false,
            wired_sent: None,
            work: None,
            avoid: Vec::new(),
            helper: helper
                .filter(|_| !floor_first(&item.class_name))
                .map(Helper::new)
                .transpose()?,
            using_helper: false,
            saved_stack,
            correction: Correction::None,
            sent: false,
            waiting: None,
            already_here: BTreeSet::new(),
            next_check: Duration::ZERO,
            candidate: None,
            ambiguous: false,
            removed,
            change: None,
        })
    }

    pub fn exclude(&mut self, tile: Option<Tile>) {
        if let Some(helper) = &mut self.helper {
            helper.exclude(tile);
        }
    }

    pub fn sent(&self) -> bool {
        self.sent
    }

    fn spare(&self) -> bool {
        !self.saved_stack && stack_size(&self.class).is_some()
    }

    pub fn stack_progress(&self) -> String {
        let tile = self.drop_tile();
        match self.source {
            Source::Club => format!(
                "Waiting for a BC stack tile at ({}, {}). Check for a BC prompt.",
                tile.x, tile.y
            ),
            Source::Inventory(_) => format!(
                "Waiting for an inventory stack tile at ({}, {}).",
                tile.x, tile.y
            ),
        }
    }

    pub fn state_timeout(&mut self, active: FurniId, now: Duration) -> bool {
        self.helper.as_ref().is_some_and(|h| h.id == active)
            && self.change.as_mut().is_some_and(|c| c.take_timeout(now))
    }

    // A best-effort return may still be in flight after an error.
    // Never start the next item while its helper is away from home.
    pub fn helper_ready(&self) -> bool {
        self.change.is_none()
            && self.helper.as_ref().is_none_or(|h| {
                h.current().is_ok_and(|f| {
                    f.tile == Some(h.home)
                        && f.direction == h.direction
                        && at_height(f.height, h.height)
                })
            })
    }

    pub fn destination(&self) -> (Tile, String) {
        (self.drop_tile(), self.class.clone())
    }

    pub fn target(&self) -> (Tile, f32) {
        self.work.unwrap_or((self.tile, self.z))
    }

    fn drop_tile(&self) -> Tile {
        self.target().0
    }

    pub fn avoid_late(&mut self, uncertain: &BTreeSet<(Tile, String)>) {
        self.avoid.extend(
            uncertain
                .iter()
                .filter(|(_, c)| c == &self.class)
                .map(|(t, _)| *t),
        );
    }

    pub fn using_spot(&self, tile: Tile) -> bool {
        self.work
            .map(|(at, _)| at)
            .or_else(|| self.change.as_ref().map(StateChange::spot))
            .is_some_and(|at| {
                (at.x..at.x + self.size.0).contains(&tile.x)
                    && (at.y..at.y + self.size.1).contains(&tile.y)
            })
    }

    fn work_spot(
        &self,
        staging: Option<&crate::staging::Staging>,
        floor: &crate::space::Floor,
    ) -> Result<(Tile, f32), String> {
        let room = Room.info().ok_or("Room changed.")?;
        let (w, h) = self.size;
        let spot = crate::space::Space::empty_on(
            floor,
            &room,
            self.tile,
            &[self.size],
            self.helper.as_ref().map(|h| h.home),
            |t| {
                (t.x >= self.tile.x
                    && t.x < self.tile.x + w
                    && t.y >= self.tile.y
                    && t.y < self.tile.y + h)
                    || staging.is_some_and(|s| s.contains(t))
                    || self.helper.as_ref().is_some_and(|h| h.excluded == Some(t))
                    || self.avoid.contains(&t)
            },
        )
        .map(|pair| pair.0)
        .ok_or_else(|| {
            format!(
                "Clear a level {w} × {h} spot to change the state of {} and retry.",
                self.class
            )
        })?;
        Ok((
            spot,
            Room.floor_height(spot)
                .ok_or("The temporary floor changed.")?,
        ))
    }

    fn matches(&self, f: &Furni) -> bool {
        let attributed = self.source.matches(f, self.owner);
        !f.id.on_wall
            && attributed
            && f.class.code == self.class
            && f.tile == Some(self.drop_tile())
    }

    pub fn added(&mut self, f: &Furni) {
        if self.sent
            && !f.id.on_wall
            && f.tile == Some(self.drop_tile())
            && !self.already_here.contains(&f.id.number)
        {
            if club_id(f.id.number) && legacy_pair(&self.class, &f.class.code) {
                if matches!(self.retired, Some(Source::Club)) {
                    self.ambiguous = true;
                } else if self.is_club() {
                    self.similar = true;
                }
            }
            if self.retired.is_some_and(|old| old.matches(f, self.owner))
                && f.class.code == self.class
            {
                // Both sends could have succeeded. Neither ID is safe to
                // link to WIRED or to use for picking up a replacement.
                self.ambiguous = true;
            }
        }
        if !self.sent
            || !self.matches(f)
            || self.already_here.contains(&f.id.number)
            || self.helper.as_ref().is_some_and(|h| h.id == f.id)
        {
            return;
        }
        if self.candidate.is_some_and(|id| id != f.id.number) {
            self.ambiguous = true;
        } else if self.candidate.is_none() {
            self.candidate = Some(f.id.number);
            // After a switch, check for a delayed original even if the new
            // receipt arrived before the next scheduled room check.
            if self.retired.is_some() {
                self.next_check = Duration::ZERO;
            }
        }
    }

    pub fn prompt(&self) -> bool {
        self.loan.prompt
    }

    pub fn needs_review(&self) -> bool {
        self.candidate.is_some() || self.ambiguous || self.similar || self.loan.prompt
    }

    pub fn can_switch(&self) -> bool {
        self.candidate.is_none()
            && !self.ambiguous
            && !self.similar
            && self.retired.is_none()
            && (self.is_club() || !self.removed)
    }

    pub fn changed_source(&self) -> bool {
        self.retired.is_some()
    }

    pub fn switch(&mut self, supply: &crate::supply::Supply, now: Duration) -> Result<(), String> {
        use crate::supply::Supply;
        if !self.can_switch() || supply.is_club() == self.is_club() {
            return Err("A placement may already have arrived. Retry to recheck the room.".into());
        }
        let source = match supply {
            Supply::Owned(f) if !f.class.on_wall && f.class.code == self.class => {
                Source::Inventory(f.id)
            }
            Supply::Club(f) if !f.on_wall && f.code == self.class => Source::Club,
            _ => return Err("The alternate item does not match this furniture.".into()),
        };
        self.retry();
        self.using_helper = false;
        // Keep listening to the original source through the grace period
        // and any helper preparation, right up to the final room check.
        let delay = if self.sent {
            Duration::from_secs(2)
        } else {
            Duration::ZERO
        };
        self.alternate = Some((source, now + delay));
        Ok(())
    }

    pub fn observe_loan(&mut self, signal: &LoanEvent) {
        if self.sent && self.is_club() && self.candidate.is_none() {
            let before = self.loan.prompt;
            self.loan.observe(signal, self.drop_tile(), self.direction);
            if self.loan.prompt != before {
                self.alternate = None;
            }
        }
    }

    pub fn is_club(&self) -> bool {
        matches!(self.source, Source::Club)
    }

    fn deadline(&self, sent: Duration) -> Duration {
        if self.is_club() {
            self.loan.deadline(sent + BC_WAIT)
        } else {
            sent + WAIT
        }
    }

    // A room refresh or an early event with an unsettled position can leave
    // the item visible without a matching FurniAdded. Reuse the same source,
    // class, anchor and ambiguity checks. Never infer a room ID from an offer.
    fn recheck_room(&mut self, now: Duration, prior: Option<&BTreeSet<i32>>) {
        if !self.sent || (self.candidate.is_some() && self.retired.is_none()) {
            return;
        }
        if now < self.next_check && self.waiting.is_some_and(|sent| now < self.deadline(sent)) {
            return;
        }
        self.next_check = now + Duration::from_secs(1);
        for f in Furniture.near(self.drop_tile(), 0) {
            if !prior.is_some_and(|ids| ids.contains(&f.id.number)) {
                self.added(&f);
            }
        }
    }

    pub fn gone(&mut self, f: &OwnedFurni) {
        if !self.sent || f.class.on_wall || f.class.code != self.class {
            return;
        }
        if matches!(self.source, Source::Inventory(id) if id == f.id) {
            self.removed = true;
        } else if matches!(self.retired, Some(Source::Inventory(id)) if id == f.id) {
            // Even before ObjectAdd, the original strip ID disappearing
            // contradicts the assumption that only the BC drop succeeded.
            self.ambiguous = true;
        }
    }

    pub fn live(&self) -> Option<i32> {
        self.candidate.filter(|_| self.removed && !self.ambiguous)
    }

    pub fn status(&self) -> String {
        let action = if !self.sent {
            "Placing"
        } else if self.live().is_none() {
            "Confirming"
        } else {
            "Checking"
        };
        let id = self.live().map_or_else(
            || match &self.source {
                Source::Inventory(id) => format!("inventory ID {id}"),
                Source::Club => "Builders' Club".into(),
            },
            |i| format!("room ID {i}"),
        );
        let label = if self.saved_stack {
            "saved stack tile "
        } else {
            ""
        };
        format!(
            "{action} {label}{} ({id}) at ({}, {}), Z {:.2}",
            self.class, self.tile.x, self.tile.y, self.z
        )
    }

    pub fn keep_placed_state(&mut self) {
        self.state = None;
        if let Some(change) = &mut self.change {
            change.stop();
        }
    }

    pub fn stop_change(&mut self) -> bool {
        if (self.work.is_some() && self.sent && self.waiting.is_some()) || self.change.is_some() {
            self.keep_placed_state();
            return true;
        }
        false
    }

    pub fn cancel(&mut self) {
        if let Some(change) = &self.change {
            change.cancel();
        }
        if let Some(h) = &mut self.helper {
            h.cancel()
        }
    }

    pub fn ambiguous(&self) -> bool {
        self.ambiguous
    }

    pub fn reject_id(&mut self, id: i32) {
        self.already_here.insert(id);
        self.ambiguous = true;
    }

    pub fn retry(&mut self) {
        if self.ambiguous {
            self.ambiguous = false;
            self.candidate = None;
        }
        // Never unset 'sent'. A late reply must not cause another drop.
        self.waiting = None;
        self.next_check = Duration::ZERO;
        if self.saved_stack {
            self.correction = Correction::None;
        }
        if !self.sent {
            self.using_helper = false
        }
    }

    pub fn step(&mut self, now: Duration) -> Result<Option<i32>, String> {
        self.batch_step(
            now,
            false,
            BatchContext {
                staging: None,
                terrain: None,
                prior: None,
                floor: &Default::default(),
                details: &Default::default(),
            },
        )
    }

    // Transfer the original home, height and verified position together. A
    // later item may have a different trigger exclusion or footprint.
    pub fn resume_helper(&mut self, helper: Helper) {
        Helper::replace(&mut self.helper, helper);
    }

    pub fn correction_target(&self) -> Option<crate::stacker::Landing> {
        if !matches!(self.correction, Correction::Select) {
            return None;
        }
        // Even an oversized item can use a large level tile under its
        // anchor. prepare_for will still seek full coverage first.
        Some(crate::stacker::Landing {
            at: self.tile,
            size: (1, 1),
            exclude: self.helper.as_ref()?.excluded,
        })
    }

    pub fn take_helper(&mut self) -> Option<Helper> {
        self.helper.take().filter(|h| h.away)
    }

    pub fn batch_step(
        &mut self,
        now: Duration,
        keep_tile: bool,
        context: BatchContext<'_>,
    ) -> Result<Option<i32>, String> {
        if self.alternate.is_some() {
            self.next_check = Duration::ZERO;
        }
        self.recheck_room(now, context.prior);
        if let Some((_, ready)) = self.alternate {
            if !self.can_switch() {
                self.alternate = None;
            } else if now < ready {
                return Ok(None);
            }
        }
        // An ObjectAdd can be the first authoritative policy for an imported
        // item. Ignore only this drop's state and leave the preset reusable.
        if self.state.is_some()
            && let Some(id) = self.live()
            && context.details.get(&id).is_some_and(|d| !d.allows_use())
        {
            self.keep_placed_state();
        }
        let progress = self.advance(
            now,
            keep_tile,
            context.staging,
            context.terrain,
            context.floor,
        );
        if progress.is_err() && self.change.is_none() {
            self.alternate = None;
            self.cancel()
        }
        progress
    }

    fn advance(
        &mut self,
        now: Duration,
        keep_tile: bool,
        staging: Option<&crate::staging::Staging>,
        terrain: Option<&crate::terrain::Terrain>,
        floor: &crate::space::Floor,
    ) -> Result<Option<i32>, String> {
        if !self.sent || self.alternate.is_some() {
            if floor_first(&self.class) {
                floor_first::check_bare_floor(&self.class, self.tile, self.size, self.z, floor)?;
            }
            if !self.using_helper {
                let top = Room
                    .height(self.tile)
                    .ok_or_else(|| format!("No floor at ({}, {}).", self.tile.x, self.tile.y))?;
                self.using_helper = !self.saved_stack
                    && self.helper.is_some()
                    && ((!self.wired_state && self.state.is_some_and(|v| v > 0))
                        || terrain.is_some_and(|map| map.blocked_area(self.tile, self.size))
                        || needs_helper_on(self.tile, self.z, top, self.size, floor));
                if !self.saved_stack && self.helper.is_none() && !at_height(top, self.z) {
                    return Err(format!(
                        "{} needs height {:.2}, but the stack is {top:.2}. Adjust it before retrying or select a stack tile.",
                        self.class, self.z
                    ));
                }
            }
            if self.using_helper {
                let h = self.helper.as_mut().ok_or("A stack tile is required.")?;
                if !h.prepare_on(now, self.tile, self.z, self.size, floor)? {
                    return Ok(None);
                }
            }
            if self.work.is_none()
                && !self.wired_state
                && self.state.is_some_and(|v| v > 0)
                && !floor_first(&self.class)
            {
                self.work = Some(self.work_spot(staging, floor)?);
            }
            let drop_tile = self.drop_tile();
            // Read only the anchor and only once per request. A matching
            // original, previous drop or stack tile can already be here.
            let source = self.alternate.map_or(self.source, |(s, _)| s);
            if self.alternate.is_some() {
                // A missing inventory ID is evidence of consumption even
                // if the inventory-removal event was lost.
                for check in self.sent.then_some(self.source).into_iter().chain([source]) {
                    if let Source::Inventory(id) = check
                        && !crate::supply::still_owned(&self.class, id)
                    {
                        return Err("The inventory item is no longer available. Check the room and inventory before retrying.".into());
                    }
                }
            }
            let nearby = Furniture.near(drop_tile, 0);
            if self.sent {
                for f in &nearby {
                    self.added(f);
                }
                if !self.can_switch() {
                    self.alternate = None;
                    return Ok(None);
                }
            }
            let baseline = nearby.into_iter().map(|f| f.id.number).collect();
            self.next_check = now + Duration::from_millis(500);
            // The SDK's Inventory.place_at always sends North. The native
            // PlaceObject format is needed for rotated multi-tile furniture.
            match &source {
                Source::Inventory(id) if self.direction == Direction::North => {
                    Inventory.place_at(*id, drop_tile)
                }
                Source::Inventory(id) => Outgoing::PlaceObject.send(format!(
                    "{id} {} {} {}",
                    drop_tile.x, drop_tile.y, self.direction as i32
                )),
                Source::Club => {
                    // Rustbbo resolves the hotel-specific offer at placement.
                    // A native BC confirmation, if any, stays with the player.
                    if !Inventory.is_lent(&self.class) {
                        if self.spare() {
                            return Err("BC cannot lend a stack tile in this room. Check room rights and BC availability.".into());
                        }
                        return Err(format!(
                            "BC cannot lend {} in this room. Check room rights and BC availability.",
                            self.class
                        ));
                    }
                    Inventory.place_lent_at(
                        &self.class,
                        drop_tile,
                        FurniLook {
                            direction: Some(self.direction),
                            ..Default::default()
                        },
                    );
                }
            }
            if self.alternate.take().is_some() {
                self.retired = self.sent.then_some(self.source);
                self.source = source;
                self.removed = self.is_club();
                self.loan = Loan::default();
            }
            self.already_here = baseline;
            self.sent = true;
            self.waiting = Some(now);
            return Ok(None);
        }
        if !StateChange::poll_on(&mut self.change, now, self.helper.as_mut(), floor)? {
            return Ok(None);
        }
        if self.similar && self.candidate.is_none() {
            return Err("A different color variant appeared on this tile. Check its class and color. No second item was requested.".into());
        }
        if self.ambiguous {
            return Err(format!(
                "More than one matching {} arrived. Cannot safely identify the new furniture.",
                self.class
            ));
        }
        let started = *self.waiting.get_or_insert(now);
        // Rustbbo normally emits FurniGone for both single and batch removals.
        // A full inventory refresh can replace the list without that event.
        if let Source::Inventory(id) = self.source
            && self.candidate.is_some()
            && !self.removed
            && now.saturating_sub(started) >= WAIT
            && Inventory.is_loaded(Belongings::Furni)
        {
            self.removed = !Inventory.furni().iter().any(|i| i.id == id);
        }
        let Some(id) = self.live() else {
            if now >= self.deadline(started) {
                if self.spare() {
                    let at = self.drop_tile();
                    return Err(match self.source {
                        Source::Club => format!("BC did not confirm a stack tile at ({}, {}). Check the room and any BC prompt before placing one manually.", at.x, at.y),
                        Source::Inventory(_) if self.candidate.is_some() =>
                            "A stack tile appeared, but inventory did not confirm removal. Check the room before placing another.".into(),
                        Source::Inventory(_) => format!("No inventory stack tile was confirmed at ({}, {}). Check the room and your inventory.", at.x, at.y),
                    });
                }
                return Err(match self.source {
                    Source::Inventory(_) if self.candidate.is_some() =>
                        "The item appeared, but inventory has not confirmed its removal. Retry to recheck.".into(),
                    Source::Inventory(_) if self.removed =>
                        "The item left inventory, but has not appeared on the tile. Retry to recheck.".into(),
                    Source::Inventory(_) =>
                        "Inventory placement was not confirmed. Retry checks for a late arrival.".into(),
                    Source::Club if self.loan.prompt =>
                        "The BC confirmation is still pending. Answer or dismiss the prompt before continuing.".into(),
                    Source::Club =>
                        "No new BC item appeared on this tile. Retry checks for a late arrival.".into(),
                });
            }
            return Ok(None);
        };
        let Some(f) = Furniture
            .with_id(FurniId::from(id))
            .filter(|f| f.id.number == id && self.matches(f))
        else {
            if now.saturating_sub(started) >= WAIT {
                return Err(format!(
                    "{} (room ID {id}) is missing or moved from the chosen tile.",
                    self.class
                ));
            }
            return Ok(None);
        };
        if f.state < 0 {
            self.keep_placed_state();
        }
        if let Some((spot, floor)) = self.work.take() {
            let mut change = StateChange::on_floor(
                &f,
                self.state.unwrap_or(f.state),
                self.tile,
                self.z,
                self.direction,
                spot,
                floor,
            );
            if self.state.is_none() {
                change.stop();
            }
            self.change = Some(change);
            return Ok(None);
        }
        if self.saved_stack && f.direction == self.direction && (f.height - self.z).abs() > 0.0051 {
            // Only adjust the newly confirmed room ID, never the active helper.
            if let Correction::Sent(sent) = self.correction {
                if now.saturating_sub(sent) < WAIT {
                    return Ok(None);
                }
                return Err(format!(
                    "Saved stack tile {id} is at Z {:.2}. Retry to set Z {:.2}.",
                    f.height, self.z
                ));
            }
            Helper::new(&f)?;
            Outgoing::SetCustomStackingHeight.send((id, (self.z * 100.0).round() as i32));
            self.correction = Correction::Sent(now);
            return Ok(None);
        }
        let wrong_height = if self.using_helper {
            !same_level(f.height, self.z)
        } else {
            !at_height(f.height, self.z)
        };
        if wrong_height
            && f.direction == self.direction
            && let Some(h) = &mut self.helper
            && Kind::from_code(&self.class) != Some(Kind::Trigger)
            && !floor_first(&self.class)
            && !is_helper(&f)
        {
            match self.correction {
                Correction::None => {
                    let (w, l) = dimensions(&f.class, f.direction);
                    self.size = (self.size.0.max(w), self.size.1.max(l));
                    self.correction = Correction::Select;
                    return Ok(None);
                }
                Correction::Select | Correction::Prepare => {
                    self.correction = Correction::Prepare;
                    if h.prepare_on(now, self.tile, self.z, self.size, floor)? {
                        // The live ID has passed the class, source and tile
                        // checks above. Reseat this item, never drop another.
                        Furniture.move_to(f.id, self.tile, self.direction);
                        self.correction = Correction::Sent(now);
                    }
                    return Ok(None);
                }
                Correction::Sent(sent) if now.saturating_sub(sent) < WAIT => return Ok(None),
                Correction::Sent(_) => {}
            }
        }
        if wrong_height || f.direction != self.direction {
            return Err(format!(
                "{} (room ID {id}) landed at Z {:.2}, rotation {}. Correct it to Z {:.2}, rotation {} and retry.",
                self.class, f.height, f.direction as u8, self.z, self.direction as u8
            ));
        }
        if let Some(wanted) = self.state
            && f.state != wanted
        {
            if self.wired_state {
                if let Some(sent) = self.wired_sent {
                    if now.saturating_sub(sent) >= WAIT {
                        self.wired_state = false;
                        return Err(format!(
                            "WIRED did not confirm state {wanted}. Retry to use normal state changes."
                        ));
                    }
                } else if Wired.can_edit() {
                    f.set_wired_value("@state", wanted);
                    self.wired_sent = Some(now);
                } else {
                    return Err("WIRED editing rights changed.".into());
                }
                return Ok(None);
            }
            self.change = Some(if floor_first(&self.class) {
                StateChange::on_floor(
                    &f,
                    wanted,
                    self.tile,
                    f.height,
                    self.direction,
                    self.tile,
                    f.height,
                )
            } else {
                StateChange::start(&f, wanted, now, self.helper.as_ref(), staging, floor)?
            });
            return Ok(None);
        }
        if !keep_tile
            && let Some(h) = &mut self.helper
            && !h.restore(now)?
        {
            return Ok(None);
        }
        Ok(Some(id))
    }
}
