//! Automatic spares share a single parking space. Swap only between
//! acknowledged operations, never while a furniture drop is in flight.
use crate::{
    club::Club,
    placement::{self, Placement},
    space::Space,
    supply::{self, Options, Source, Supply},
};
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

mod stock;
use stock::StockRequest;

pub(crate) fn sizes(max: &str) -> impl Iterator<Item = &'static str> {
    let count = supply::SIZES
        .iter()
        .position(|v| v.1 == max)
        .map_or(0, |i| i + 1);
    supply::SIZES.into_iter().take(count).rev().map(|v| v.1)
}

#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub at: Tile,
    pub size: (i32, i32),
    pub exclude: Option<Tile>,
}

impl Target {
    pub fn fits(self, code: &str) -> bool {
        placement::fits_stack(self.at, code, self.size, |t| {
            if Some(t) == self.exclude {
                return None;
            }
            Room.floor_height(t).filter(|z| z.is_finite() && *z >= 0.)
        })
    }
}

fn orientations(code: &str) -> impl Iterator<Item = ((i32, i32), Direction)> {
    let (w, h) = placement::stack_size(code).unwrap();
    [((w, h), Direction::North), ((h, w), Direction::East)]
        .into_iter()
        .take(if w == h { 1 } else { 2 })
}

pub(crate) struct Choice {
    pub code: &'static str,
    pub at: Tile,
    pub size: (i32, i32),
    pub supply: Supply,
    direction: Direction,
}

impl Choice {
    pub fn start(&self) -> Result<Placement, String> {
        let z = Room.floor_height(self.at).ok_or("The floor changed.")?;
        let mut item = supply::helper_item(self.code)?;
        item.rotation = self.direction as _;
        self.supply.start(&item, self.at, z, None)
    }
}

enum Swap {
    Clear(Box<placement::Helper>, Target, Choice),
    Start(Choice, FurniId),
    Free(Furni, Duration, Option<Box<Swap>>),
    Use(Furni),
    LeavePad(Box<placement::Helper>, Furni, Furni, Target),
    Park(Box<placement::Helper>, Furni),
    Drop(Box<Placement>),
}

#[derive(Default)]
pub(crate) struct Kit {
    options: Options,
    home: Option<(Tile, (i32, i32))>,
    initial_stock: Option<stock::Scan>,
    pub floor: Option<crate::space::Floor>,
    pub owned_tiles: Option<BTreeMap<i32, OwnedFurni>>,
    reserved: BTreeSet<i32>,
    borrowed: BTreeMap<String, i32>,
    lendable: BTreeMap<String, std::rc::Rc<FurniClass>>,
    loans: usize,
    tiles: BTreeMap<String, Furni>,
    last: Option<Target>,
    park_after_drop: Option<Furni>,
    swap: Option<Swap>,
    failed: Option<String>,
    missing_since: Option<Duration>,
}

impl Kit {
    pub fn busy(&self) -> bool {
        self.swap.is_some()
    }

    pub fn releasing_idle(&self) -> bool {
        matches!(self.swap, Some(Swap::Free(_, _, None)))
    }

    pub fn track(&mut self, f: &Furni) {
        self.tiles.insert(f.class.code.clone(), f.clone());
    }

    // Paste only. Preserve in-flight receipts and never replace a borrowed
    // room tile, an unconfirmed drop, or a tile still reported in the room.
    pub fn recover(
        &mut self,
        active: &Furni,
        reserved: impl Fn(Tile) -> bool,
    ) -> Result<bool, String> {
        let Some((at, _)) = self.home else {
            return Ok(false);
        };
        if matches!(self.swap, Some(Swap::Drop(_) | Swap::Free(..))) || self.failed.is_some() {
            return Ok(false);
        }
        // A helper move can be acknowledged before its event is delivered.
        // Reconcile just the active tools, without another room snapshot.
        let absent = |f: &Furni| {
            let live = Furniture.with_id(f.id);
            if let Some(floor) = &self.floor {
                if let Some(item) = &live {
                    floor.changed(item);
                } else {
                    floor.removed(f.id);
                }
            }
            live.is_none()
        };
        let missing = absent(active);
        let gone: Vec<_> = self
            .tiles
            .values()
            .filter(|f| f.id != active.id && absent(f))
            .cloned()
            .collect();
        if !missing && gone.is_empty() {
            self.missing_since = None;
            return Ok(false);
        }
        let now = Clock.open_for();
        let elapsed = now.saturating_sub(*self.missing_since.get_or_insert(now));
        if elapsed < Duration::from_millis(500) {
            return Ok(true);
        }
        // A switch that hasn't sent a drop yet can be planned again with
        // fresh IDs. Discard its stale helper moves, never the paste task.
        self.swap = None;
        self.park_after_drop = None;
        for old in gone {
            self.forget(&old);
        }
        if !missing {
            self.missing_since = None;
            return Ok(false);
        }
        let code = sizes(
            self.options
                .spare()
                .ok_or("Missing stack tile preference.")?,
        )
        .find(|c| *c == active.class.code)
        .ok_or("Unknown missing stack tile size.")?;
        // A pickup can return under a different inventory ID before its
        // arrival event. Only look up this size when the cache lacks it.
        if self.options.source != Source::Club
            && let Some(tiles) = &self.owned_tiles
            && !tiles.values().any(|f| f.class.code == code)
            && let Some(owned) = Inventory.find(code)
        {
            self.arrived(&owned);
        }
        let mut stock = self.stock(StockRequest::Replace(active));
        // Inventory updates may trail the room removal. Give a returned
        // inventory tile time to appear before falling back to BC.
        if self.options.source == Source::PreferOwned
            && !matches!(stock.get(code), Some(Supply::Owned(_)))
            && elapsed < Duration::from_secs(2)
        {
            return Ok(true);
        }
        let Some(supply) = stock.remove(code) else {
            if elapsed < Duration::from_secs(5) {
                return Ok(true);
            }
            return Err(format!(
                "Stack tile {} disappeared. No replacement is available from the selected source. Check availability and retry.",
                active.id.number
            ));
        };
        // Don't keep picking up a parked spare if its removal timed out.
        if elapsed < Duration::from_secs(8)
            && let Some((old, until)) = self.free_pad(active.id)?
        {
            self.swap = Some(Swap::Free(old, until, None));
            return Ok(true);
        }
        let info = Room.info().ok_or("Room changed.")?;
        // A state change can be using the original pad. Keep that item
        // undisturbed and, only then, use another verified clear spot.
        let footprints: Vec<_> = orientations(code).map(|(size, _)| size).collect();
        let (spot, size) = Space::empty_on(
            &self.floor.clone().unwrap_or_default(),
            &info,
            at,
            &footprints,
            Some(at),
            reserved,
        )
        .ok_or("Clear a level spot for the replacement stack tile and retry.")?;
        let direction = if size == footprints[0] {
            Direction::North
        } else {
            Direction::East
        };
        if matches!(supply, Supply::Club(_))
            && self.loans == 0
            && !placement::club_id(active.id.number)
        {
            return Err("No free BC loan for the replacement stack tile.".into());
        }
        let choice = Choice {
            code,
            at: spot,
            size,
            direction,
            supply,
        };
        let mut drop = choice.start()?;
        drop.step(now)?;
        // Keep the reservation until the replacement request is sent. The
        // old ID might reappear while waiting for inventory or clear floor.
        self.forget(active);
        self.account(&choice);
        self.swap = Some(Swap::Drop(Box::new(drop)));
        self.missing_since = None;
        Ok(true)
    }

    pub fn observe_loan(&mut self, loan: &crate::placement::LoanEvent) {
        if let Some(Swap::Drop(drop)) = &mut self.swap {
            drop.observe_loan(loan);
        }
    }

    pub fn added(&mut self, f: &Furni) {
        if let Some(Swap::Drop(drop)) = &mut self.swap {
            drop.added(f);
        }
    }

    pub fn arrived(&mut self, f: &OwnedFurni) {
        if let Some(tiles) = &mut self.owned_tiles
            && !f.class.on_wall
            && placement::stack_size(&f.class.code).is_some()
        {
            tiles.insert(f.id, f.clone());
        }
    }

    pub fn gone(&mut self, f: &OwnedFurni) {
        if let Some(tiles) = &mut self.owned_tiles {
            tiles.remove(&f.id);
        }
        if let Some(stock) = &mut self.initial_stock {
            stock.gone(f.id);
        }
        if let Some(Swap::Drop(drop)) = &mut self.swap {
            drop.gone(f);
        }
    }

    pub fn prepare_drop(
        &mut self,
        info: &RoomInfo,
        near: Tile,
        target: Option<Target>,
        preferred: Option<Tile>,
        primary: Option<&Supply>,
        reserved: impl Fn(Tile) -> bool,
    ) -> Result<(Choice, Placement), String> {
        let choice = self
            .choose(info, near, target, preferred, primary, reserved)
            .ok_or_else(|| {
                if !self.lendable.is_empty() && !self.lendable.keys().any(|name| Inventory.is_lent(name)) {
                    "BC cannot lend a stack tile in this room. Check room rights and BC availability."
                } else {
                    "No usable spare or clear parking spot. Check the stack tile size."
                }
            })?;
        let drop = choice.start()?;
        Ok((choice, drop))
    }

    pub fn choose(
        &mut self,
        info: &RoomInfo,
        near: Tile,
        target: Option<Target>,
        preferred: Option<Tile>,
        primary: Option<&Supply>,
        reserved: impl Fn(Tile) -> bool,
    ) -> Option<Choice> {
        let max = self.options.spare()?;
        let deferred = self.initial_stock.is_some();
        let mut stock = self
            .initial_stock
            .take()
            .map(|scan| scan.stock)
            .unwrap_or_else(|| self.stock(StockRequest::Initial(primary)));
        // Keep a full-size parking space available even if a narrow part
        // of the room is built first.
        let footprints: Vec<_> = sizes(max)
            .filter(|code| stock.contains_key(*code))
            .flat_map(orientations)
            .map(|(size, _)| size)
            .collect();
        self.home = Space::empty_on(
            &self.floor.clone().unwrap_or_default(),
            info,
            near,
            &footprints,
            preferred,
            reserved,
        );
        let (at, (w, h)) = self.home?;
        // The player confirmed a specific parking spot. If something covered
        // it during preparation, don't silently drop elsewhere in the room.
        if deferred && preferred.is_some_and(|chosen| at != chosen) {
            return None;
        }
        let mut partial = None;
        for code in sizes(max) {
            if !stock.contains_key(code) {
                continue;
            }
            let Some((size, direction)) = orientations(code).find(|((x, y), _)| *x <= w && *y <= h)
            else {
                continue;
            };
            let choice = Choice {
                code,
                at,
                size,
                direction,
                supply: stock.remove(code)?,
            };
            if target.is_none_or(|t| t.fits(code)) {
                self.account(&choice);
                return Some(choice);
            }
            partial.get_or_insert(choice);
        }
        let choice = partial?;
        self.account(&choice);
        Some(choice)
    }

    pub fn check_home(
        &self,
        info: &RoomInfo,
        reserved: impl Fn(Tile) -> bool,
    ) -> Result<(), String> {
        let (at, size) = self.home.ok_or("Choose a spot for the stack tile.")?;
        if Space::empty_on(
            &self.floor.clone().unwrap_or_default(),
            info,
            at,
            &[size],
            Some(at),
            reserved,
        )
        .map(|p| p.0)
            != Some(at)
        {
            return Err("The spare's parking spot is no longer clear.".into());
        }
        Ok(())
    }

    /// Keep a single pickup in flight. Either a removal event or a fresh
    /// room lookup can confirm it. A timeout only reports the missing reply.
    pub fn returning(
        &mut self,
        pending: &mut Option<(FurniId, Duration)>,
        message: &mut String,
    ) -> bool {
        if let Some((id, until)) = *pending
            && Furniture.with_id(id).is_some()
        {
            if Clock.open_for() < until {
                return true;
            }
            message.push_str(&format!(" Check the spare stack tile (room ID {id})."));
        }
        *pending = self.next_pickup(None);
        pending.is_some()
    }

    // Only confirmed, automatically placed spares enter this collection.
    // Send at most one pickup at a time, after the operation has ended.
    pub fn next_pickup(&mut self, active: Option<&Furni>) -> Option<(FurniId, Duration)> {
        if let Some(f) = active {
            self.tiles.retain(|_, t| t.id != f.id);
            if let Some(pickup) = super::pick_up(f) {
                return Some(pickup);
            }
        }
        while let Some((_, f)) = self.tiles.pop_first() {
            if let Some(pickup) = super::pick_up(&f) {
                return Some(pickup);
            }
        }
        None
    }

    pub fn request(&mut self, current: &Furni, target: Target) -> Result<bool, String> {
        if let Some(why) = &self.failed {
            return Err(why.clone());
        }
        let Some((at, (w, h))) = self.home else {
            return Ok(false);
        };
        let Some(max) = self.options.spare() else {
            return Ok(false);
        };
        if max == "tile_stackmagic" {
            return Ok(false);
        }
        self.tiles
            .entry(current.class.code.clone())
            .or_insert_with(|| current.clone());

        let previous = self.last;
        let mut stock = None;
        // Check a size once, whether it is already in the room or still in
        // stock. A parked small tile must never hide a usable larger one.
        for code in sizes(max) {
            if !target.fits(code) {
                continue;
            }
            if let Some(f) = self.tiles.get(code) {
                self.last = Some(target);
                if f.id == current.id {
                    return Ok(false);
                }
                self.swap = Some(if area(code) > area(&current.class.code) {
                    Self::promote(current, f, target)?
                } else {
                    placement::Helper::resume(f)?;
                    Swap::Use(f.clone())
                });
                return Ok(true);
            }
            let stock = stock.get_or_insert_with(|| self.stock(StockRequest::Switch(current.id)));
            if !stock.contains_key(code) {
                continue;
            }
            let Some((size, direction)) = orientations(code).find(|((x, y), _)| *x <= w && *y <= h)
            else {
                continue;
            };
            let choice = Choice {
                code,
                at,
                size,
                direction,
                supply: stock.remove(code).unwrap(),
            };
            let live = Furniture
                .with_id(current.id)
                .ok_or("The active stack tile disappeared.")?;
            let h = placement::Helper::resume(current)?;
            self.park_after_drop =
                (area(code) > area(&current.class.code)).then(|| current.clone());
            // An unused primary may still be parked. Free the original pad
            // using the last verified landing, never by picking up the tile.
            if live.tile == Some(at) {
                let prior = previous
                    .filter(|t| {
                        t.at != at && t.fits(&current.class.code) && Some(t.at) != target.exclude
                    })
                    .ok_or("The spare parking spot is occupied. Clear a spot and retry.")?;
                self.swap = Some(Swap::Clear(Box::new(h), prior, choice));
            } else {
                self.swap = Some(Swap::Start(choice, current.id));
            }
            self.last = Some(target);
            return Ok(true);
        }
        Ok(false)
    }

    // When the narrow section came first, the newly dropped larger spare
    // still occupies the shared pad. Move it off before returning the small
    // one. Otherwise the smaller tile goes straight home first.
    fn promote(small: &Furni, large: &Furni, target: Target) -> Result<Swap, String> {
        let mut h = placement::Helper::resume(large)?;
        let live = Furniture
            .with_id(large.id)
            .ok_or("The large stack tile disappeared.")?;
        if live.tile == large.tile {
            h.exclude(target.exclude);
            return Ok(Swap::LeavePad(
                Box::new(h),
                large.clone(),
                small.clone(),
                target,
            ));
        }
        Ok(Swap::Park(
            Box::new(placement::Helper::resume(small)?),
            large.clone(),
        ))
    }

    // Only an idle spare placed by this operation may be removed to
    // free the shared drop point. Wait for removal before reusing a loan.
    fn free_pad(&self, except: FurniId) -> Result<Option<(Furni, Duration)>, String> {
        let (at, _) = self.home.ok_or("Missing stack tile parking spot.")?;
        for old in self.tiles.values().filter(|f| f.id != except) {
            if Furniture
                .with_id(old.id)
                .is_some_and(|live| live.tile == Some(at))
            {
                if Some(old.class.code.as_str()) == self.options.spare() {
                    return Err("The original stack tile is still on the parking spot.".into());
                }
                placement::Helper::resume(old)?;
                let (_, until) =
                    super::pick_up(old).ok_or("Cannot pick up the parked stack tile.")?;
                return Ok(Some((old.clone(), until)));
            }
        }
        Ok(None)
    }

    // On a failed state toggle, release one idle automatic spare. Prefer
    // the one blocking the pad, even if it is the user's preferred size.
    pub fn release_idle(&mut self, active: &Furni) -> bool {
        let Some((at, _)) = self.home else {
            return false;
        };
        if self.busy() || placement::Helper::resume(active).is_err() {
            return false;
        }
        let old = self
            .tiles
            .values()
            .filter(|f| f.id != active.id && placement::Helper::resume(f).is_ok())
            .min_by_key(|f| {
                Furniture
                    .with_id(f.id)
                    .is_none_or(|live| live.tile != Some(at))
            });
        if let Some(old) = old
            && let Some((_, until)) = super::pick_up(old)
        {
            self.swap = Some(Swap::Free(old.clone(), until, None));
            return true;
        }
        false
    }

    pub fn poll(&mut self, stopping: bool) -> Result<Option<Furni>, String> {
        let result = self.advance(stopping);
        if let Err(why) = &result {
            self.failed = Some(why.clone());
        }
        result
    }

    fn advance(&mut self, stopping: bool) -> Result<Option<Furni>, String> {
        let now = Clock.open_for();
        let action = self.swap.take().ok_or("Missing stack tile switch.")?;
        if stopping && !matches!(action, Swap::Drop(_)) {
            return Ok(None);
        }
        match action {
            Swap::Use(f) => Ok(Some(f)),
            Swap::LeavePad(mut h, large, small, t) => {
                let z = Room.floor_height(t.at).ok_or("The floor changed.")?;
                self.swap = Some(
                    if h.prepare_on(
                        now,
                        t.at,
                        z,
                        t.size,
                        &self.floor.clone().unwrap_or_default(),
                    )? {
                        Swap::Park(Box::new(placement::Helper::resume(&small)?), large)
                    } else {
                        Swap::LeavePad(h, large, small, t)
                    },
                );
                Ok(None)
            }
            Swap::Park(mut h, f) => {
                if !h.pending()
                    && let Some((old, until)) = self.free_pad(h.id)?
                {
                    self.swap = Some(Swap::Free(old, until, Some(Box::new(Swap::Park(h, f)))));
                    return Ok(None);
                }
                if !h.restore(now)? {
                    self.swap = Some(Swap::Park(h, f));
                    return Ok(None);
                }
                Ok(Some(f))
            }
            Swap::Clear(mut h, t, choice) => {
                h.exclude(t.exclude);
                let floor = Room
                    .floor_height(t.at)
                    .ok_or("The previous floor changed.")?;
                if !h.prepare_on(
                    now,
                    t.at,
                    floor,
                    t.size,
                    &self.floor.clone().unwrap_or_default(),
                )? {
                    self.swap = Some(Swap::Clear(h, t, choice));
                } else {
                    self.swap = Some(Swap::Start(choice, h.id));
                }
                Ok(None)
            }
            Swap::Free(old, until, resume) => {
                if Furniture.with_id(old.id).is_some() {
                    if now >= until {
                        if resume.is_none() {
                            // Keep tracking the original ID and let the item
                            // return normally. No loan was confirmed free.
                            return Ok(None);
                        }
                        return Err("The parked stack tile was not picked up.".into());
                    }
                    self.swap = Some(Swap::Free(old, until, resume));
                    return Ok(None);
                }
                self.forget(&old);
                self.swap = resume.map(|next| *next);
                Ok(None)
            }
            Swap::Start(choice, active) => {
                if let Some((old, until)) = self.free_pad(active)? {
                    self.swap = Some(Swap::Free(
                        old,
                        until,
                        Some(Box::new(Swap::Start(choice, active))),
                    ));
                    return Ok(None);
                }
                let info = Room.info().ok_or("Room changed.")?;
                let at = choice.at;
                if matches!(choice.supply, Supply::Club(_)) && self.loans == 0 {
                    return Err("No free BC loan for this stack tile.".into());
                }
                if Space::empty_on(
                    &self.floor.clone().unwrap_or_default(),
                    &info,
                    at,
                    &[choice.size],
                    Some(at),
                    |_| false,
                )
                .map(|p| p.0)
                    != Some(at)
                {
                    return Err("The stack tile parking spot is blocked.".into());
                }
                let mut drop = choice.start()?;
                drop.step(now)?;
                self.account(&choice);
                self.swap = Some(Swap::Drop(Box::new(drop)));
                Ok(None)
            }
            Swap::Drop(mut drop) => {
                let Some(id) = drop.step(now)? else {
                    self.swap = Some(Swap::Drop(drop));
                    return Ok(None);
                };
                let f = Furniture
                    .with_id(id.into())
                    .ok_or("The spare stack tile disappeared.")?;
                placement::Helper::new(&f)?;
                self.track(&f);
                if !stopping
                    && let Some(small) = self.park_after_drop.take()
                    && Furniture.with_id(small.id).is_some()
                {
                    self.swap = Some(Self::promote(
                        &small,
                        &f,
                        self.last.ok_or("Missing destination.")?,
                    )?);
                    return Ok(None);
                }
                Ok(Some(f))
            }
        }
    }
}

fn area(code: &str) -> i32 {
    placement::stack_size(code).map_or(0, |(x, y)| x * y)
}

#[cfg(test)]
mod tests;
