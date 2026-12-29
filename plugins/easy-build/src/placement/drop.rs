//! A single item from its placement request to its confirmed final state.
use super::*;

#[derive(Debug)]
enum Source {
    Inventory(i32),
    Club(Offer),
}

#[derive(Debug)]
enum Correction {
    None,
    Select,
    Prepare,
    Sent(Duration),
}

#[derive(Debug)]
pub(crate) struct Placement {
    source: Source,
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
        offer: &Offer,
        origin: Tile,
        base: f32,
        helper: Option<&Furni>,
    ) -> Result<Self, String> {
        if offer.class != item.class_name
            || offer.offer_id < 0
            || offer.page_id < -1
            || offer.extra.len() > 4096
        {
            return Err(format!("Invalid club offer for {}.", item.class_name));
        }
        let class = (helper.is_some()
            || floor_first(&item.class_name)
            || item.state.as_deref().is_some_and(|s| s != "0"))
        .then(|| Furniture.class_named(&item.class_name))
        .flatten();
        Self::for_source(
            item,
            Source::Club(offer.clone()),
            origin,
            base,
            helper,
            class.as_ref(),
        )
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
            item.state
                .as_deref()
                .map(|s| {
                    s.parse::<i32>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or_else(|| format!("Invalid numeric state for {}.", item.class_name))
                })
                .transpose()?
        };
        let removed = matches!(source, Source::Club(_));
        Ok(Self {
            source,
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
            Source::Club(_) => format!(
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

    fn drop_tile(&self) -> Tile {
        self.work.map_or(self.tile, |w| w.0)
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
        let attributed = match &self.source {
            Source::Club(_) => club_id(f.id.number),
            Source::Inventory(_) => !club_id(f.id.number) && f.owner_id == self.owner,
        };
        !f.id.on_wall
            && attributed
            && f.class.code == self.class
            && f.tile == Some(self.drop_tile())
    }

    pub fn added(&mut self, f: &Furni) {
        if !self.sent
            || !self.matches(f)
            || self.already_here.contains(&f.id.number)
            || self.helper.as_ref().is_some_and(|h| h.id == f.id)
        {
            return;
        }
        if self.candidate.is_some_and(|id| id != f.id.number) {
            self.ambiguous = true
        } else {
            self.candidate = Some(f.id.number)
        }
    }

    fn confirmation_wait(&self) -> Duration {
        // Allow the native BC prompt on permanent furniture. Temporary tools
        // can be supplied manually after the ordinary wait.
        if matches!(self.source, Source::Club(_)) && !self.spare() {
            Duration::from_secs(45)
        } else {
            WAIT
        }
    }

    // A room refresh or an early event with an unsettled position can leave
    // the item visible without a matching FurniAdded. Reuse the same source,
    // class, anchor and ambiguity checks. Never infer a room ID from an offer.
    fn recheck_room(&mut self, now: Duration, prior: Option<&BTreeSet<i32>>) {
        if !self.sent || self.candidate.is_some() {
            return;
        }
        if now < self.next_check
            && self
                .waiting
                .is_some_and(|sent| now.saturating_sub(sent) < self.confirmation_wait())
        {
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
        if self.sent
            && matches!(self.source,Source::Inventory(id) if id==f.id)
            && !f.class.on_wall
            && f.class.code == self.class
        {
            self.removed = true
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
                Source::Club(offer) => format!("BC offer {}", offer.offer_id),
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
            None,
            None,
            None,
            &crate::space::Floor::default(),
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
        staging: Option<&crate::staging::Staging>,
        terrain: Option<&crate::terrain::Terrain>,
        prior: Option<&BTreeSet<i32>>,
        floor: &crate::space::Floor,
    ) -> Result<Option<i32>, String> {
        self.recheck_room(now, prior);
        let progress = self.advance(now, keep_tile, staging, terrain, floor);
        if progress.is_err() && self.change.is_none() {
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
        if !self.sent {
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
            if !self.wired_state && self.state.is_some_and(|v| v > 0) && !floor_first(&self.class) {
                self.work = Some(self.work_spot(staging, floor)?);
            }
            let drop_tile = self.drop_tile();
            // Read only the anchor and only once per request. A matching
            // original, previous drop or stack tile can already be here.
            self.already_here = Furniture
                .near(drop_tile, 0)
                .into_iter()
                .map(|f| f.id.number)
                .collect();
            self.next_check = now + Duration::from_millis(500);
            // The SDK's Inventory.place_at always sends North. The native
            // PlaceObject format is needed for rotated multi-tile furniture.
            match &self.source {
                Source::Inventory(id) if self.direction == Direction::North => {
                    Inventory.place_at(*id, drop_tile)
                }
                Source::Inventory(id) => Outgoing::PlaceObject.send(format!(
                    "{id} {} {} {}",
                    drop_tile.x, drop_tile.y, self.direction as i32
                )),
                // Use the client's current offer for a borrowed tool. The
                // warehouse page saved during a catalog scan can be stale.
                // Rustbbo keeps any hotel confirmation in the player's hands.
                Source::Club(_) if self.spare() => {
                    if !Inventory.is_lent(&self.class) {
                        return Err("BC cannot lend a stack tile in this room. Check room rights and BC availability.".into());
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
                // This flag must be false. Only the player can accept a native
                // Builders Club placement warning prompted by the hotel.
                Source::Club(offer) => Outgoing::BuildersClubPlaceRoomItem.send((
                    offer.page_id,
                    offer.offer_id,
                    &offer.extra,
                    drop_tile.x,
                    drop_tile.y,
                    self.direction as i32,
                    false,
                )),
            }
            self.sent = true;
            self.waiting = Some(now);
            return Ok(None);
        }
        if !StateChange::poll_on(&mut self.change, now, self.helper.as_mut(), floor)? {
            return Ok(None);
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
            if now.saturating_sub(started) >= self.confirmation_wait() {
                if self.spare() {
                    let at = self.drop_tile();
                    return Err(match self.source {
                        Source::Club(_) => format!("BC did not confirm a stack tile at ({}, {}). Check the room and any BC prompt before placing one manually.", at.x, at.y),
                        Source::Inventory(_) if self.candidate.is_some() =>
                            "A stack tile appeared, but inventory did not confirm removal. Check the room before placing another.".into(),
                        Source::Inventory(_) => format!("No inventory stack tile was confirmed at ({}, {}). Check the room and your inventory.", at.x, at.y),
                    });
                }
                return Err(match self.source {
                    Source::Inventory(id) => format!(
                        "No confirmed placement of {} (inventory ID {id}). Retry checks for a late reply without dropping a second item.",
                        self.class
                    ),
                    Source::Club(_) => format!(
                        "No new BC {} found at ({}, {}). Check any BC prompt. Retry checks the room without placing another.",
                        self.class,
                        self.drop_tile().x,
                        self.drop_tile().y
                    ),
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
