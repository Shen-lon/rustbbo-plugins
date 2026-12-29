//! Only operate a confirmed item on clear, level floor. Keep the helper at
//! the destination until the same room ID is back at its original pose.
use super::*;
use crate::{
    space::{Floor, Space},
    staging::Staging,
};

#[derive(Debug)]
enum Phase {
    Out(Duration),
    Use(Option<(i32, Duration)>),
    Prepare(Duration),
    Back(Duration),
}

#[derive(Debug)]
pub(crate) struct StateChange {
    id: FurniId,
    owner: i32,
    class: String,
    home: Tile,
    height: f32,
    direction: Direction,
    spot: Tile,
    floor: f32,
    wanted: i32,
    tried: BTreeSet<i32>,
    requested_cleanup: bool,
    phase: Phase,
    failure: Option<String>,
    stopping: bool,
}

impl StateChange {
    pub fn start(
        f: &Furni,
        wanted: i32,
        now: Duration,
        helper: Option<&Helper>,
        staging: Option<&Staging>,
        room: &Floor,
    ) -> Result<Self, String> {
        let home = f.tile.ok_or("The item is no longer on the floor.")?;
        let info = Room.info().ok_or("Room changed.")?;
        let size = dimensions(&f.class, f.direction);
        let spot = Space::empty_on(
            room,
            &info,
            home,
            &[size],
            helper.filter(|h| h.away).map(|h| h.home),
            |t| {
                occupies(f, t)
                    || staging.is_some_and(|s| s.contains(t))
                    || helper.is_some_and(|h| h.excluded == Some(t))
            },
        )
        .map(|(tile, _)| tile)
        .ok_or_else(|| {
            format!(
                "Clear a level {} × {} spot to change the state of {} and retry.",
                size.0, size.1, f.class.code
            )
        })?;
        let floor = Room
            .floor_height(spot)
            .ok_or("The temporary floor changed.")?;
        Furniture.move_to(f.id, spot, f.direction);
        let mut change = Self::on_floor(f, wanted, home, f.height, f.direction, spot, floor);
        change.phase = Phase::Out(now + WAIT);
        Ok(change)
    }

    pub fn on_floor(
        f: &Furni,
        wanted: i32,
        home: Tile,
        height: f32,
        direction: Direction,
        spot: Tile,
        floor: f32,
    ) -> Self {
        Self {
            id: f.id,
            owner: f.owner_id,
            class: f.class.code.clone(),
            home,
            height,
            direction,
            spot,
            floor,
            wanted,
            phase: Phase::Use(None),
            tried: BTreeSet::new(),
            requested_cleanup: false,
            failure: None,
            stopping: false,
        }
    }

    pub fn targets(&self, id: FurniId) -> bool {
        self.id == id
    }

    pub fn check_usage(&mut self, details: &crate::preset::Details) {
        if details
            .get(&self.id.number)
            .is_some_and(|d| !d.allows_use())
        {
            self.stop();
        }
    }

    pub fn stop(&mut self) {
        self.stopping = true;
    }

    pub fn spot(&self) -> Tile {
        self.spot
    }

    // Detect only the unchanged-state timeout, before the normal return
    // moves the helper back to the shared pad. Never repeat the toggle.
    pub fn take_timeout(&mut self, now: Duration) -> bool {
        if !self.stopping
            && !self.requested_cleanup
            && let Phase::Use(Some((before, limit))) = self.phase
            && now >= limit
            && self
                .current()
                .is_ok_and(|f| f.tile == Some(self.spot) && f.state == before)
        {
            self.requested_cleanup = true;
            return true;
        }
        false
    }

    fn current(&self) -> Result<Furni, String> {
        Furniture
            .with_id(self.id)
            .filter(|f| f.id == self.id && f.owner_id == self.owner && f.class.code == self.class)
            .ok_or_else(|| {
                format!(
                    "Check {} (room ID {}). The item changed or disappeared.",
                    self.class, self.id
                )
            })
    }

    pub fn cancel(&self) {
        if self.spot != self.home
            && let Ok(f) = self.current()
            && f.tile == Some(self.spot)
        {
            Furniture.move_to(self.id, self.home, self.direction);
        }
    }

    fn at_home(&self, f: &Furni) -> bool {
        f.tile == Some(self.home)
            && f.direction == self.direction
            && (f.height - self.height).abs() <= 0.0051
    }

    // A failed toggle is reported only after the furniture has made it back.
    // A failed return stays live for Retry or an explicit leave-in-place decision.
    pub fn poll(
        active: &mut Option<Self>,
        now: Duration,
        helper: Option<&mut Helper>,
    ) -> Result<bool, String> {
        Self::poll_on(active, now, helper, &Floor::default())
    }

    pub fn poll_on(
        active: &mut Option<Self>,
        now: Duration,
        helper: Option<&mut Helper>,
        room: &Floor,
    ) -> Result<bool, String> {
        let Some(change) = active else {
            return Ok(true);
        };
        if !change.advance(now, helper, room)? {
            return Ok(false);
        }
        let done = active.take().unwrap();
        if !done.stopping
            && let Some(reason) = done.failure
        {
            return Err(reason);
        }
        Ok(true)
    }

    fn advance(
        &mut self,
        now: Duration,
        helper: Option<&mut Helper>,
        room: &Floor,
    ) -> Result<bool, String> {
        let f = self.current()?;
        if f.state < 0 || self.wanted < 0 {
            self.stop();
        }
        if let Phase::Out(limit) = self.phase {
            if f.tile != Some(self.spot) {
                if now < limit {
                    return Ok(false);
                }
                if self.at_home(&f) {
                    self.failure = Some(format!(
                        "{} didn't move to the empty spot. Clear some floor and retry.",
                        self.class
                    ));
                    return Ok(true);
                }
                return Err(self.return_message());
            }
            self.phase = Phase::Use(None);
        }
        if let Phase::Use(wait) = self.phase {
            if f.tile != Some(self.spot) {
                if self.at_home(&f) {
                    if f.state != self.wanted {
                        self.failure =
                            Some("The item moved before its state changed. Retry.".into());
                    }
                    return Ok(true);
                }
                return Err(self.return_message());
            }
            if !self.stopping
                && let Some((before, limit)) = wait
                && f.state == before
            {
                if now < limit {
                    return Ok(false);
                }
                self.failure = Some(format!(
                    "{} didn't change on empty floor. Check state {} and retry.",
                    self.class, self.wanted
                ));
            }
            if !self.stopping && self.failure.is_none() && f.state != self.wanted {
                let size = dimensions(&f.class, self.direction);
                if f.direction != self.direction
                    || !at_height(f.height, self.floor)
                    // Events maintain overhanging footprints. Also check the
                    // live anchor in case the next arrival event is pending.
                    || Furniture.near(self.spot, 0).iter().any(|other| other.id != self.id)
                    || room.items().iter()
                        .any(|other| other.id != self.id && overlaps(other, self.spot, size))
                {
                    self.failure = Some(
                        "The temporary spot is no longer clear. Free some floor and retry.".into(),
                    );
                } else if self.tried.len() >= 64 || !self.tried.insert(f.state) {
                    self.failure = Some(format!(
                        "{} couldn't reach state {}. Check the saved state.",
                        self.class, self.wanted
                    ));
                } else {
                    Furniture.use_it(self.id);
                    self.phase = Phase::Use(Some((f.state, now + WAIT)));
                    return Ok(false);
                }
            }
            self.phase = Phase::Prepare(now + WAIT);
        }
        if self.at_home(&f) {
            if self.failure.is_none() && f.state != self.wanted {
                self.failure = Some(
                    "The state changed again on return. Check the furniture and retry.".into(),
                );
            }
            return Ok(true);
        }
        if let Phase::Back(limit) = self.phase {
            if now < limit {
                return Ok(false);
            }
            self.phase = Phase::Prepare(now + WAIT);
            return Err(self.return_message());
        }
        if f.tile != Some(self.spot) {
            return Err(self.return_message());
        }
        let size = dimensions(&f.class, self.direction);
        let top = Room.height(self.home);
        if let Some(h) = helper
            && (h.pending.is_some()
                || top.is_none_or(|z| needs_helper_on(self.home, self.height, z, size, room)))
        {
            if !h.prepare_on(now, self.home, self.height, size, room)? {
                return Ok(false);
            }
        } else if !top.is_some_and(|z| at_height(z, self.height)) {
            if matches!(self.phase, Phase::Prepare(limit) if now < limit) {
                return Ok(false);
            }
            return Err(self.return_message());
        }
        Furniture.move_to(self.id, self.home, self.direction);
        self.phase = Phase::Back(now + WAIT);
        Ok(false)
    }

    fn return_message(&self) -> String {
        format!(
            "Return {} (room ID {}) to ({}, {}), Z {:.2}, rotation {} and retry. Temporary spot ({}, {}).",
            self.class,
            self.id,
            self.home.x,
            self.home.y,
            self.height,
            self.direction as u8,
            self.spot.x,
            self.spot.y
        )
    }
}
