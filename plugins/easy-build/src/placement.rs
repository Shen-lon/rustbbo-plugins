//! One inventory placement at a time. Inventory IDs are not necessarily the
//! IDs assigned in the room. Never infer one from the sign of the other.
use crate::preset::{Kind, Place};
use plugins::prelude::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod change;
mod drop;
mod loan;
pub(crate) use loan::{BC_WAIT, Loan, LoanEvent};
mod extras;
pub(crate) use drop::{BatchContext, Placement};
#[cfg(test)]
use extras::advertisement;
pub(crate) use extras::{apply_extras, saved_rgb};
mod floor_first;
pub(crate) use change::StateChange;
pub(crate) use floor_first::floor_first;

const WAIT: Duration = Duration::from_secs(8);
const MAX_STACK: f32 = 80.0;
const HEIGHT_TOLERANCE: f32 = 0.0101;

fn player() -> Result<i32, String> {
    Me.about()
        .map(|m| m.id)
        .filter(|id| *id > 0)
        .ok_or_else(|| "Your account ID is unavailable.".to_string())
}

pub(crate) fn at_height(actual: f32, wanted: f32) -> bool {
    (actual - wanted).abs() <= HEIGHT_TOLERANCE
}

// A one-centimetre nudge must not be rounded away when choosing a landing.
pub(crate) fn same_level(actual: f32, wanted: f32) -> bool {
    (actual - wanted).abs() <= 0.0051
}

// Rustbbo session/ownership.rs separates club pieces from both inventory
// objects and temporary WIRED-generated items by the live ID range.
pub(crate) fn club_id(id: i32) -> bool {
    id >= i32::MAX - 65_535
}

/// North-facing dimensions in room coordinates. The rectangular tile's
/// long side runs along X when facing North, as in G-Presets StackTileUtils.
pub(crate) fn stack_size(code: &str) -> Option<(i32, i32)> {
    match code {
        "tile_stackmagic" => Some((1, 1)),
        "tile_stackmagic1" => Some((2, 1)),
        "tile_stackmagic2" => Some((2, 2)),
        "tile_stackmagic4x4" => Some((4, 4)),
        "tile_stackmagic6x6" => Some((6, 6)),
        "tile_stackmagic8x8" => Some((8, 8)),
        _ => None,
    }
}

pub(crate) fn is_helper(f: &Furni) -> bool {
    !f.id.on_wall && f.tile.is_some() && stack_size(&f.class.code).is_some()
}

/// Spare helpers use ID zero. A tile with a preset ID belongs in the layout.
pub(crate) fn saved_stack(item: &Place) -> bool {
    item.id > 0 && stack_size(&item.class_name).is_some()
}

// Furniture.near(tile, 0) reports only anchors. A rug whose anchor is
// several tiles away can still block this tile. Use the same orientation
// convention as Rustbbo's game_furni::moving::oriented.
pub(crate) fn dimensions(class: &FurniClass, direction: Direction) -> (i32, i32) {
    oriented(
        (
            i32::from(class.width.max(1)),
            i32::from(class.length.max(1)),
        ),
        direction as u8,
    )
}

pub(crate) fn oriented((w, h): (i32, i32), rotation: u8) -> (i32, i32) {
    if matches!(rotation % 4, 1 | 2) {
        (h, w)
    } else {
        (w, h)
    }
}

// Two-sided furniture can present the same axis from opposite directions.
// A fixed piece can stay put only if it still covers the rotated rectangle.
pub(crate) fn facing_after_turn(
    from: Direction,
    turns: u8,
    square: bool,
    supported: &[Direction],
) -> Option<Direction> {
    let to = Direction::ALL[(from as usize + 2 * turns as usize) % 8];
    let opposite = Direction::ALL[(to as usize + 4) % 8];
    if supported.is_empty() || supported.contains(&to) {
        Some(to)
    } else if supported.contains(&opposite) {
        Some(opposite)
    } else if supported.len() == 1 && (square || turns.is_multiple_of(2)) {
        Some(from)
    } else {
        None
    }
}

fn overlaps(f: &Furni, tile: Tile, size: (i32, i32)) -> bool {
    let Some(at) = f.tile.filter(|_| !f.id.on_wall) else {
        return false;
    };
    let (w, l) = dimensions(&f.class, f.direction);
    at.x < tile.x.saturating_add(size.0)
        && tile.x < at.x.saturating_add(w)
        && at.y < tile.y.saturating_add(size.1)
        && tile.y < at.y.saturating_add(l)
}

pub(crate) fn occupies(f: &Furni, tile: Tile) -> bool {
    overlaps(f, tile, (1, 1))
}

/// Room.height masks the stack's blocked bit. Even a matching height,
/// including zero, can be on top of furniture that needs a stack tile.
pub(crate) fn needs_helper_on(
    tile: Tile,
    z: f32,
    top: f32,
    size: (i32, i32),
    floor: &crate::space::Floor,
) -> bool {
    !same_level(top, z)
        || Room
            .floor_height(tile)
            .is_some_and(|floor| top > floor + 0.0051)
        || !Furniture.near(tile, 0).is_empty()
        || floor.items().iter().any(|f| overlaps(f, tile, size))
}

#[derive(Clone, Copy, Debug)]
struct Cover {
    target: Tile,
    anchor: Tile,
    direction: Direction,
}

impl Cover {
    fn fits(self, size: (i32, i32), item: (i32, i32)) -> bool {
        let (w, h) = if matches!(self.direction, Direction::East | Direction::West) {
            (size.1, size.0)
        } else {
            size
        };
        self.target.x >= self.anchor.x
            && self.target.y >= self.anchor.y
            && self.anchor.x + w >= self.target.x + item.0
            && self.anchor.y + h >= self.target.y + item.1
    }
}

// Find an in-bounds, level footprint containing the desired tile. Never
// move floor furniture to clear space. At most (2 * side - 1)^2 tile reads.
fn covering(
    target: Tile,
    size: (i32, i32),
    direction: Direction,
    floor: impl FnMut(Tile) -> Option<f32>,
) -> Option<Cover> {
    preferred_cover(target, size, direction, (1, 1), floor, |_| true)
}

pub(crate) fn can_cover(
    target: Tile,
    helper: &Furni,
    item: (i32, i32),
    floor: impl FnMut(Tile) -> Option<f32>,
) -> bool {
    fits_stack(target, &helper.class.code, item, floor)
}

pub(crate) fn fits_stack(
    target: Tile,
    code: &str,
    item: (i32, i32),
    floor: impl FnMut(Tile) -> Option<f32>,
) -> bool {
    let Some(size) = stack_size(code) else {
        return false;
    };
    let Some(c) = preferred_cover(target, size, Direction::North, item, floor, |_| true) else {
        return false;
    };
    c.fits(size, item)
}

fn preferred_cover(
    target: Tile,
    size: (i32, i32),
    direction: Direction,
    item: (i32, i32),
    mut floor: impl FnMut(Tile) -> Option<f32>,
    clear: impl Fn(Tile) -> bool,
) -> Option<Cover> {
    let z = floor(target)?;
    let mut heights = BTreeMap::new();
    heights.insert((target.x, target.y), Some(z));
    let try_sizes = if size.0 == size.1 {
        vec![(size.0, size.1, direction)]
    } else {
        vec![
            (size.0, size.1, Direction::North),
            (size.1, size.0, Direction::East),
        ]
    };
    let mut candidates = Vec::new();
    for (w, l, orientation) in try_sizes {
        for dx in 0..w {
            for dy in 0..l {
                let anchor = Tile {
                    x: target.x - dx,
                    y: target.y - dy,
                };
                if anchor.x >= 0 && anchor.y >= 0 {
                    let partial = w - dx < item.0 || l - dy < item.1;
                    candidates.push(((partial, dx * dx + dy * dy), anchor, w, l, orientation));
                }
            }
        }
    }
    // Try nearby anchors first, considering both rotations before falling
    // back to an occupied anchor. Only the anchor needs to be clear.
    candidates.sort_by_key(|c| c.0);
    let mut fallback = None;
    for ((partial, _), anchor, w, l, direction) in candidates {
        // A partial tile cannot level the far end of a sofa. Prefer a
        // complete fit even when that means using an occupied anchor.
        if partial && fallback.is_some_and(|c: Cover| c.fits(size, item)) {
            return fallback;
        }
        if (anchor.x..anchor.x + w).all(|x| {
            (anchor.y..anchor.y + l).all(|y| {
                *heights
                    .entry((x, y))
                    .or_insert_with(|| floor(Tile { x, y }))
                    == Some(z)
            })
        }) {
            let c = Cover {
                target,
                anchor,
                direction,
            };
            if clear(anchor) {
                return Some(c);
            }
            fallback.get_or_insert(c);
        }
    }
    fallback
}

#[derive(Debug, Clone, Copy)]
enum Adjustment {
    Move {
        from: Tile,
        to: Tile,
        direction: Direction,
        retried: bool,
    },
    Lift(f32),
}

/// A helper is either a selected room tile or a confirmed temporary drop.
/// A pending move and height request each require a matching room update.
#[derive(Debug)]
pub(crate) struct Helper {
    room: i32,
    owner: i32,
    pub(crate) id: FurniId,
    home: Tile,
    height: f32,
    direction: Direction,
    size: (i32, i32),
    cover: Option<Cover>,
    excluded: Option<Tile>,
    away: bool,
    pending: Option<(Adjustment, Duration)>,
}

impl Helper {
    /// Reattach an automatically placed spare which may still be at the
    /// previous operation's destination. Keep the original home and height.
    pub fn resume(spare: &Furni) -> Result<Self, String> {
        let mut h = Self::new(spare)?;
        let live = h.current()?;
        if live.owner_id != spare.owner_id || live.class.code != spare.class.code {
            return Err("The spare stack tile changed. Check the room.".into());
        }
        h.away = live.tile != Some(h.home)
            || live.direction != h.direction
            || (live.height - h.height).abs() > 0.0051;
        Ok(h)
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn replace(slot: &mut Option<Self>, mut next: Self) {
        next.exclude(slot.as_ref().and_then(|h| h.excluded));
        *slot = Some(next);
    }

    /// An existing tile may be somebody else's loan. Keep the stricter
    /// ownership check for manual picks and automatic room searches.
    pub fn select(f: &Furni) -> Result<Self, String> {
        Self::from_tile(f, RoomInfo::is_mine)
    }

    /// The job has already validated the selection or matched a fresh
    /// placement receipt. A BC loan can be recorded under the room owner
    /// even when the hotel let a group admin place it.
    pub fn new(f: &Furni) -> Result<Self, String> {
        Self::from_tile(f, RoomInfo::can_build)
    }

    fn from_tile(f: &Furni, allow_club: fn(&RoomInfo) -> bool) -> Result<Self, String> {
        let owner = player()?;
        let room = Room.info().ok_or("Leave the tile in the room.")?;
        if !is_helper(f) || !(f.owner_id == owner || (club_id(f.id.number) && allow_club(&room))) {
            return Err("Select one of your stack tiles or a club tile in your own room.".into());
        }
        if !(0.0..=MAX_STACK).contains(&f.height) {
            return Err("The selected tile's height cannot be restored.".into());
        }
        Ok(Self {
            room: room.id,
            owner,
            id: f.id,
            home: f.tile.ok_or("Place the stack tile on the floor.")?,
            size: stack_size(&f.class.code).ok_or("Unknown stack tile size.")?,
            cover: None,
            excluded: None,
            height: f.height,
            direction: f.direction,
            away: false,
            pending: None,
        })
    }

    /// Keep every square of the helper clear of the trigger parking tile.
    pub fn exclude(&mut self, tile: Option<Tile>) {
        if self.excluded != tile {
            self.excluded = tile;
            self.cover = None;
        }
    }

    fn current(&self) -> Result<Furni, String> {
        if Room
            .info()
            .is_none_or(|r| r.id != self.room || !r.can_build())
            || player()? != self.owner
        {
            return Err("The stack tile's room or building rights changed.".into());
        }
        Furniture
            .with_id(self.id)
            .filter(|f| {
                f.id == self.id
                    && is_helper(f)
                    && stack_size(&f.class.code) == Some(self.size)
                    && (f.owner_id == self.owner || club_id(f.id.number))
            })
            .ok_or_else(|| format!("Cannot find your stack tile (room ID {}).", self.id.number))
    }

    fn position(
        &mut self,
        now: Duration,
        tile: Tile,
        direction: Direction,
        height: f32,
    ) -> Result<bool, String> {
        let f = self.current()?;
        if !self.away
            && (f.tile != Some(self.home)
                || !at_height(f.height, self.height)
                || self.direction != f.direction)
        {
            return Err("The stack tile moved after selection. Select it again.".into());
        }
        // A cancelled snapshot can ask for restoration while the previous
        // movement is still in flight. Its starting location is not an ACK.
        if let Some((request, sent)) = self.pending {
            let arrived = match request {
                Adjustment::Move { to, direction, .. } => {
                    f.tile == Some(to) && f.direction == direction
                }
                Adjustment::Lift(z) => (f.height - z).abs() <= 0.0051,
            };
            let elapsed = now.saturating_sub(sent);
            if !arrived && elapsed < WAIT {
                // The SDK silently ignores move_to before the helper model
                // loads. Retry that same move once if it has not started.
                // Never repeat a placement or a move superseded by restore.
                if elapsed >= Duration::from_secs(2)
                    && let Adjustment::Move {
                        from,
                        to,
                        direction: d,
                        retried: false,
                    } = request
                    && (to, d) == (tile, direction)
                    && f.tile == Some(from)
                {
                    Furniture.move_to(self.id, to, d);
                    self.pending = Some((
                        Adjustment::Move {
                            from,
                            to,
                            direction: d,
                            retried: true,
                        },
                        sent,
                    ));
                }
                return Ok(false);
            }
            self.pending = None;
            if !arrived {
                return Err(match request {
                    Adjustment::Move {
                        to,
                        direction,
                        retried,
                        ..
                    } => format!(
                        "stack tile {} did not move to ({}, {}). Expected facing {}. Last seen {} facing {} at Z {:.2}. {}",
                        self.id.number,
                        to.x,
                        to.y,
                        direction as u8,
                        f.tile.map_or_else(
                            || "off the floor".to_owned(),
                            |t| format!("({}, {})", t.x, t.y)
                        ),
                        f.direction as u8,
                        f.height,
                        if retried {
                            "Retried once."
                        } else {
                            "No retry."
                        }
                    ),
                    Adjustment::Lift(z) => {
                        format!("stack tile {} did not reach height {z:.2}.", self.id.number)
                    }
                });
            }
        }
        if f.tile != Some(tile) || f.direction != direction {
            let from = f.tile.ok_or("The stack tile has left the floor.")?;
            Furniture.move_to(self.id, tile, direction);
            self.away = true;
            self.pending = Some((
                Adjustment::Move {
                    from,
                    to: tile,
                    direction,
                    retried: false,
                },
                now,
            ));
            return Ok(false);
        }
        if (f.height - height).abs() > 0.0051 {
            Outgoing::SetCustomStackingHeight
                .send((self.id.number, (height * 100.0).round() as i32));
            self.away = true;
            self.pending = Some((Adjustment::Lift(height), now));
            return Ok(false);
        }
        Ok(true)
    }

    pub fn prepare_for(
        &mut self,
        now: Duration,
        tile: Tile,
        height: f32,
        item: (i32, i32),
    ) -> Result<bool, String> {
        self.prepare_on(now, tile, height, item, &crate::space::Floor::default())
    }

    pub fn prepare_on(
        &mut self,
        now: Duration,
        tile: Tile,
        height: f32,
        item: (i32, i32),
        room: &crate::space::Floor,
    ) -> Result<bool, String> {
        let (w, l) = if matches!(self.direction, Direction::East | Direction::West) {
            (self.size.1, self.size.0)
        } else {
            self.size
        };
        if (self.home.x..self.home.x + w).contains(&tile.x)
            && (self.home.y..self.home.y + l).contains(&tile.y)
        {
            return Err("The stack tile overlaps the layout. Choose a spot outside it.".into());
        }
        if !(0.0..=MAX_STACK).contains(&height) {
            return Err(format!(
                "Height {height:.2} is outside the stack tile range."
            ));
        }
        let spot = if let Some(c) = self
            .cover
            // An adjacent item can share the verified platform. Recheck all
            // four bounds in its actual orientation. position() still checks
            // the room, live anchor, rotation, height and pending replies.
            .map(|c| Cover { target: tile, ..c })
            .filter(|c| c.fits(self.size, item))
        {
            c
        } else {
            let floor = |t| {
                if Some(t) == self.excluded {
                    None
                } else {
                    Room.floor_height(t)
                }
            };
            let c = if self.size == (1, 1) {
                covering(tile, self.size, self.direction, floor)
            } else {
                let items = room.items();
                // All possible anchors are in this small rectangle, including
                // the other orientation. Check the room once for overhangs,
                // instead of scanning it again for every candidate anchor.
                let side = self.size.0.max(self.size.1);
                let first = Tile {
                    x: tile.x - side + 1,
                    y: tile.y - side + 1,
                };
                let nearby: Vec<_> = items
                    .iter()
                    .filter(|f| f.id != self.id && overlaps(f, first, (side, side)))
                    .collect();
                preferred_cover(tile, self.size, self.direction, item, floor, |at| {
                    !nearby.iter().any(|f| occupies(f, at))
                })
            }
            .ok_or_else(|| {
                let reason = if self.excluded.is_some() {
                    " while keeping trigger parking clear"
                } else {
                    ""
                };
                format!(
                    "No level {} × {} stack tile footprint covers ({}, {}){reason}.",
                    self.size.0, self.size.1, tile.x, tile.y
                )
            })?;
            self.cover = Some(c);
            c
        };
        self.position(now, spot.anchor, spot.direction, height)
    }

    pub fn restore(&mut self, now: Duration) -> Result<bool, String> {
        if self.away {
            if !self.position(now, self.home, self.direction, self.height)? {
                return Ok(false);
            }
            self.away = false;
        }
        self.cover = None;
        Ok(true)
    }

    /// Cancellation can end the timer or the room immediately. Issue a
    /// best-effort return, including when a move may still be in flight.
    pub fn cancel(&mut self) {
        if self.away && self.current().is_ok() {
            Furniture.move_to(self.id, self.home, self.direction);
            Outgoing::SetCustomStackingHeight
                .send((self.id.number, (self.height * 100.0).round() as i32));
            self.pending = None;
            self.away = false;
            self.cover = None;
        }
    }
}

#[cfg(test)]
mod tests;
