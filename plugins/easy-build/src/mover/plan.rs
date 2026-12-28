//! A move plan is also the preview. It never writes to the room.
use super::{Selection, Terrain};
use crate::placement;
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Offset {
    pub x: i32,
    pub y: i32,
    pub cm: i32,
    pub stack: bool,
    pub flat: bool,
    pub turns: u8,
}

impl Offset {
    pub fn to(self, t: Tile) -> Tile {
        (t.x + self.x, t.y + self.y).into()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Step {
    pub id: FurniId,
    pub tile: Tile,
    pub height: f32,
    pub direction: Direction,
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Plan {
    pub moves: Vec<Step>,
    pub blocked: BTreeMap<FurniId, &'static str>,
}

pub(super) fn needs_bare_floor(selected: &Selection) -> bool {
    selected
        .values()
        .any(|f| placement::floor_first(&f.class.code))
}

pub(super) fn footprint(f: &Furni, tile: Tile) -> impl Iterator<Item = Tile> {
    cells(f, tile, f.direction)
}

pub(super) fn cells(f: &Furni, tile: Tile, direction: Direction) -> impl Iterator<Item = Tile> {
    let (w, h) = placement::dimensions(&f.class, direction);
    (tile.x..tile.x + w).flat_map(move |x| (tile.y..tile.y + h).map(move |y| Tile { x, y }))
}

// Rotate the full rectangle, not just its anchor. Translate the result so
// the pivot's new top-left corner stays under the destination cursor.
fn turned(f: &Furni, turns: u8) -> Tile {
    let Tile { x, y } = f.tile.unwrap();
    let (w, h) = placement::dimensions(&f.class, f.direction);
    match turns {
        1 => (1 - y - h, x).into(),
        2 => (1 - x - w, 1 - y - h).into(),
        3 => (y, 1 - x - w).into(),
        _ => (x, y).into(),
    }
}

#[derive(Clone, Copy)]
struct Surface {
    top: f32,
    blocked: bool,
}

struct Board {
    terrain: Terrain,
    // At a vacated square use only the furniture staying behind.
    from: BTreeMap<Tile, usize>,
    under: BTreeMap<Tile, Surface>,
    occupied: BTreeSet<Tile>,
    placed: BTreeMap<Tile, Surface>,
    floor: BTreeMap<Tile, Option<f32>>,
    sizes: BTreeMap<String, Option<f32>>,
    door: Option<Tile>,
    reads: usize,
}

impl Board {
    fn floor(&mut self, t: Tile) -> Option<f32> {
        if let Some(value) = self.floor.get(&t) {
            return *value;
        }
        // Bound plugin calls even for a selection of oversized floor panels.
        if self.reads >= 3_800 {
            self.reads += 1;
            return None;
        }
        self.reads += 1;
        let z = Room.floor_height(t).filter(|z| z.is_finite() && *z >= 0.0);
        self.floor.insert(t, z);
        z
    }

    fn height(&mut self, f: &Furni) -> Option<f32> {
        if let Some(value) = self.sizes.get(&f.class.code) {
            return *value;
        }
        if self.sizes.len() >= 700 {
            return None;
        }
        let h = f
            .class
            .shape()
            .map(|s| s.height)
            .filter(|z| z.is_finite() && *z >= 0.0);
        self.sizes.insert(f.class.code.clone(), h);
        h
    }

    fn new(
        selected: &Selection,
        all: &[Furni],
        terrain: &Terrain,
        door: Option<Tile>,
        stack: bool,
    ) -> Result<Self, String> {
        let mut b = Self {
            terrain: terrain.clone(),
            from: BTreeMap::new(),
            under: BTreeMap::new(),
            occupied: BTreeSet::new(),
            placed: BTreeMap::new(),
            floor: BTreeMap::new(),
            sizes: BTreeMap::new(),
            door,
            reads: 0,
        };
        // A stack tile supplies the surface. Without floor-only pieces no
        // source occupancy index is needed, even for a whole room.
        let needs_bare = needs_bare_floor(selected);
        if stack && !needs_bare {
            return Ok(b);
        }
        for f in selected.values() {
            for at in footprint(f, f.tile.unwrap()) {
                *b.from.entry(at).or_default() += 1;
            }
        }
        for f in all {
            let Some(t) = f
                .tile
                .filter(|_| !f.id.on_wall && !selected.contains_key(&f.id))
            else {
                continue;
            };
            for at in footprint(f, t) {
                if needs_bare {
                    b.occupied.insert(at);
                }
                if stack {
                    continue;
                }
                if !b.from.contains_key(&at)
                    && (terrain.known() || !(f.class.can_sit || f.class.can_lie))
                {
                    continue;
                }
                let h = b.height(f);
                let top = f.height + h.unwrap_or_default();
                if b.under.get(&at).is_none_or(|s| top >= s.top) {
                    b.under.insert(
                        at,
                        Surface {
                            top,
                            blocked: h.is_none() || f.class.can_sit || f.class.can_lie,
                        },
                    );
                }
            }
        }
        Ok(b)
    }

    // Each selected item is considered once and still occupies its source
    // until its move succeeds in the plan. Count other items in constant
    // time per cell after lookup, even for hundreds of stacked pieces.
    fn other_at(&self, t: Tile, f: &Furni) -> bool {
        self.from
            .get(&t)
            .is_some_and(|&n| n > usize::from(placement::occupies(f, t)))
    }

    fn vacate(&mut self, f: &Furni, from: Tile) {
        for t in footprint(f, from) {
            // Keep zero counts so surface() uses the underlying furniture.
            *self.from.get_mut(&t).expect("indexed source tile") -= 1;
        }
    }

    fn surface(&self, t: Tile, floor: f32, f: &Furni) -> Result<f32, &'static str> {
        let surface = if let Some(s) = self.placed.get(&t) {
            *s
        } else if self.from.contains_key(&t) {
            if self.other_at(t, f) {
                return Err("Another selected item still occupies the destination.");
            }
            self.under.get(&t).copied().unwrap_or(Surface {
                top: floor,
                blocked: false,
            })
        } else {
            let top = Room
                .height(t)
                .filter(|z| z.is_finite() && *z >= 0.0)
                .ok_or("No usable surface here.")?;
            let blocked = self.terrain.blocked(t).unwrap_or_else(|| {
                self.under
                    .get(&t)
                    .is_some_and(|s| s.blocked && placement::at_height(s.top, top))
            });
            Surface { top, blocked }
        };
        if surface.blocked {
            return Err("This surface does not allow stacking.");
        }
        Ok(surface.top.max(floor))
    }

    fn landing(
        &mut self,
        f: &Furni,
        to: Tile,
        direction: Direction,
        options: Offset,
        base: f32,
        helper: Option<&Furni>,
    ) -> Result<f32, &'static str> {
        let bare = placement::floor_first(&f.class.code);
        let mut natural = None;
        for t in cells(f, to, direction) {
            let floor = self
                .floor(t)
                .ok_or("Part of the item would be off the floor.")?;
            if self.door == Some(t) {
                return Err("The doorway needs to stay clear.");
            }
            if bare {
                if self.occupied.contains(&t) || self.other_at(t, f) {
                    return Err("This item needs empty floor.");
                }
                if natural.is_some_and(|z: f32| !super::same_level(z, floor)) {
                    return Err("This item needs level floor.");
                }
                natural = Some(floor);
            } else if options.stack {
                if helper.is_some_and(|h| placement::occupies(h, t)) {
                    return Err("Keep the stack tile's home clear.");
                }
            } else {
                let top = self.surface(t, floor, f)?;
                if natural.is_some_and(|z: f32| (z - top).abs() > 0.01) {
                    return Err("The surface is uneven.");
                }
                natural = Some(top);
            }
        }
        if bare || !options.stack {
            return natural.ok_or("No floor at this location.");
        }
        let z = if options.flat { base } else { f.height };
        let z = ((z * 100.0).round() + options.cm as f32) / 100.0;
        if !(0.0..=80.0).contains(&z) {
            return Err("Height must be between 0 and 80.");
        }
        if let Some(h) = helper
            && !placement::can_cover(to, h, placement::dimensions(&f.class, direction), |p| {
                self.floor(p)
            })
        {
            return Err("The stack tile cannot cover this footprint.");
        }
        Ok(z)
    }
}

pub(super) fn build(
    selected: &Selection,
    all: &[Furni],
    options: Offset,
    helper: Option<&Furni>,
    terrain: &Terrain,
    door: Option<Tile>,
) -> Result<Plan, String> {
    build_inner(selected, all, options, helper, terrain, door, None)
}

pub(super) fn at_positions(
    selected: &Selection,
    all: &[Furni],
    options: Offset,
    helper: Option<&Furni>,
    terrain: &Terrain,
    door: Option<Tile>,
    targets: &[Step],
) -> Result<Plan, String> {
    let plan = build_inner(selected, all, options, helper, terrain, door, Some(targets))?;
    if let Some(reason) = plan.blocked.values().next() {
        return Err((*reason).into());
    }
    if plan.moves != targets {
        return Err("The landing height changed. Check the floor.".into());
    }
    Ok(plan)
}

fn build_inner(
    selected: &Selection,
    all: &[Furni],
    options: Offset,
    helper: Option<&Furni>,
    terrain: &Terrain,
    door: Option<Tile>,
    targets: Option<&[Step]>,
) -> Result<Plan, String> {
    let mut work = Builder::new(selected, all, options, terrain, door, targets)?;
    work.advance(selected, helper, targets, usize::MAX)?;
    Ok(work.result)
}

// A large preview keeps one ordered plan, including the surfaces left by
// earlier items. Only the amount of work done per timer tick is bounded.
pub(super) struct Builder {
    board: Board,
    base: f32,
    options: Offset,
    origin: Tile,
    destination: Tile,
    order: Vec<FurniId>,
    next: usize,
    orientations: BTreeMap<String, Vec<Direction>>,
    common: Option<f32>,
    pub(super) result: Plan,
}

impl Builder {
    pub(super) fn new(
        selected: &Selection,
        all: &[Furni],
        options: Offset,
        terrain: &Terrain,
        door: Option<Tile>,
        targets: Option<&[Step]>,
    ) -> Result<Self, String> {
        let board = Board::new(selected, all, terrain, door, options.stack)?;
        let base = selected
            .values()
            .map(|f| f.height)
            .fold(f32::INFINITY, f32::min);
        let pivot = selected.values().min_by_key(|f| {
            let t = f.tile.unwrap();
            (t.x + t.y, t.x)
        });
        let origin = pivot.map_or((0, 0).into(), |f| turned(f, options.turns));
        let destination = pivot.map_or((0, 0).into(), |f| options.to(f.tile.unwrap()));
        let order = if let Some(steps) = targets {
            steps.iter().map(|s| s.id).collect()
        } else {
            // Translate the leading edge first. Compute the floor-only flag
            // once per piece, even if sorting a very large selection.
            let mut pieces: Vec<_> = selected
                .values()
                .map(|f| {
                    let t = f.tile.unwrap();
                    let lead = t.x * options.x + t.y * options.y;
                    (
                        !placement::floor_first(&f.class.code),
                        std::cmp::Reverse(lead),
                        t,
                        f,
                    )
                })
                .collect();
            pieces.sort_unstable_by(|a, b| {
                a.0.cmp(&b.0)
                    .then(a.1.cmp(&b.1))
                    .then(a.2.cmp(&b.2))
                    .then_with(|| a.3.height.total_cmp(&b.3.height))
                    .then(a.3.id.cmp(&b.3.id))
            });
            pieces.into_iter().map(|(_, _, _, f)| f.id).collect()
        };
        Ok(Self {
            board,
            base,
            options,
            origin,
            destination,
            order,
            next: 0,
            orientations: BTreeMap::new(),
            common: None,
            result: Plan::default(),
        })
    }

    pub(super) fn advance(
        &mut self,
        selected: &Selection,
        helper: Option<&Furni>,
        targets: Option<&[Step]>,
        budget: usize,
    ) -> Result<bool, String> {
        let (options, base, origin, destination) =
            (self.options, self.base, self.origin, self.destination);
        let (board, result, common, orientations) = (
            &mut self.board,
            &mut self.result,
            &mut self.common,
            &mut self.orientations,
        );
        board.reads = 0;
        let end = self.order.len().min(self.next.saturating_add(budget));
        for i in self.next..end {
            let f = &selected[&self.order[i]];
            let from = f.tile.unwrap();
            let anchor = turned(f, options.turns);
            let tile = Tile {
                x: destination.x + anchor.x - origin.x,
                y: destination.y + anchor.y - origin.y,
            };
            let mut direction = f.direction;
            if options.turns != 0 {
                let supported = orientations.entry(f.class.code.clone()).or_insert_with(|| {
                    f.class
                        .shape()
                        .map(|shape| shape.directions)
                        .unwrap_or_default()
                });
                let (w, h) = placement::dimensions(&f.class, f.direction);
                let Some(to) =
                    placement::facing_after_turn(direction, options.turns, w == h, supported)
                else {
                    result
                        .blocked
                        .insert(f.id, "This item cannot face that way.");
                    continue;
                };
                direction = to;
            }
            let (tile, direction, options) = if let Some(steps) = targets {
                let s = &steps[i];
                (
                    s.tile,
                    s.direction,
                    Offset {
                        cm: (s.height * 100.).round() as i32 - (f.height * 100.).round() as i32,
                        ..options
                    },
                )
            } else {
                (tile, direction, options)
            };
            if targets.is_none() && tile == from && direction == f.direction && !options.stack {
                continue;
            }
            let height = match board.landing(f, tile, direction, options, base, helper) {
                Ok(z) => z,
                Err(why) => {
                    result.blocked.insert(f.id, why);
                    continue;
                }
            };
            if tile == from && direction == f.direction && super::same_level(f.height, height) {
                continue;
            }
            if placement::floor_first(&f.class.code) {
                board.occupied.extend(cells(f, tile, direction));
            }
            if !options.stack {
                // The height map is authoritative for the room as it is now.
                // Predict the new surface from the class and this piece's old top.
                let model = board.height(f);
                let top = height + model.unwrap_or_default();
                if top > 80.01 {
                    result.blocked.insert(f.id, "The stack would be too high.");
                    continue;
                }
                if options.flat && !super::same_level(*common.get_or_insert(height), height) {
                    result
                        .blocked
                        .insert(f.id, "A stack tile is needed to flatten this item.");
                    continue;
                }
                let on_top = model.is_some_and(|h| {
                    Room.height(from)
                        .is_some_and(|v| placement::at_height(v, f.height + h))
                });
                let blocked = model.is_none()
                    || (if on_top {
                        board.terrain.blocked(from)
                    } else {
                        None
                    })
                    .unwrap_or(f.class.can_sit || f.class.can_lie);
                for t in cells(f, tile, direction) {
                    board.placed.insert(t, Surface { top, blocked });
                }
            }
            if !board.from.is_empty() {
                board.vacate(f, from);
            }
            result.moves.push(Step {
                id: f.id,
                tile,
                height,
                direction,
            });
        }
        if board.reads > 3_800 {
            return Err("Select a smaller group or a smaller stack tile.".into());
        }
        self.next = end;
        Ok(end == self.order.len())
    }
}
