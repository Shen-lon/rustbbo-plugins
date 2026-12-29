//! Same-height staging. A Magic Tile lets all triggers share one square.
//! With natural stacking, each trigger needs its own level square.
use crate::{
    placement::{at_height, dimensions, is_helper, occupies},
    preset::Kind,
};
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

mod conditions;
pub(crate) use conditions::CONDITION;

#[derive(Clone)]
pub(crate) struct Staging {
    pub tiles: Vec<Tile>,
    pub height: f32,
    cells: BTreeSet<Tile>,
    parked: BTreeMap<i32, (Tile, Direction)>,
    conditions: conditions::Conditions,
    next: usize,
    dirty: bool,
    accepted: bool,
    check_footprints: bool,
}

impl Staging {
    pub fn new(tiles: Vec<Tile>, height: f32) -> Self {
        Self {
            cells: tiles.iter().copied().collect(),
            tiles,
            height,
            parked: BTreeMap::new(),
            conditions: Default::default(),
            next: 0,
            dirty: true,
            accepted: false,
            check_footprints: true,
        }
    }

    pub fn accept_obstruction(&mut self) {
        self.accepted = true;
    }

    pub fn contains(&self, t: Tile) -> bool {
        self.cells.contains(&t)
    }

    fn overlaps(&self, f: &Furni) -> bool {
        let Some(at) = f.tile.filter(|_| !f.id.on_wall) else {
            return false;
        };
        let (w, h) = dimensions(&f.class, f.direction);
        let end = Tile {
            x: at.x.saturating_add(w - 1),
            y: at.y.saturating_add(h - 1),
        };
        self.cells.range(at..=end).any(|&t| occupies(f, t))
    }

    pub fn anchor(&self) -> Option<Tile> {
        self.tiles.first().copied()
    }

    pub fn count(&self) -> usize {
        self.parked.len()
    }

    pub fn next_slot(&self) -> Result<Tile, String> {
        let index = if self.tiles.len() == 1 { 0 } else { self.next };
        self.tiles
            .get(index)
            .copied()
            .ok_or_else(|| "There's no space left for another trigger here.".into())
    }

    pub fn confirm(&mut self, id: i32, direction: Direction) -> Result<(), String> {
        let tile = self.next_slot()?;
        self.parked.insert(id, (tile, direction));
        self.next += 1;
        self.dirty = true;
        Ok(())
    }

    pub fn slot(&self, id: i32) -> Result<Tile, String> {
        self.parked
            .get(&id)
            .map(|p| p.0)
            .ok_or_else(|| format!("Trigger {id} has no confirmed place in the staging area."))
    }

    pub fn release(&mut self, id: i32) {
        self.parked.remove(&id);
        self.dirty = true;
    }

    pub fn changed(&mut self, f: &Furni) {
        if self.parked.contains_key(&f.id.number)
            || self.conditions.tracked(f.id)
            || self.overlaps(f)
        {
            self.dirty = true;
            if f.tile.is_none_or(|t| !self.contains(t)) {
                self.check_footprints = true;
            }
        }
    }

    pub fn check(&mut self, force: bool, floor: &crate::space::Floor) -> Result<(), String> {
        self.verify(force, None, floor)
    }

    // The helper may be covering the shared square while we await its
    // movement and altitude, but it must leave before any WIRED is saved.
    pub fn preparing(
        &mut self,
        helper: Option<FurniId>,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        self.verify(true, helper, floor)
    }

    fn verify(
        &mut self,
        force: bool,
        helper: Option<FurniId>,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        if !self.dirty && !force {
            return Ok(());
        }
        let first = self.anchor().ok_or("Choose a spot for the triggers.")?;
        if self.cells.len() != self.tiles.len() || !self.height.is_finite() || self.height < 0.0 {
            return Err("Choose distinct empty squares at one floor height.".into());
        }
        // A player can accept activation risk for this parking area.
        // Never accept invalid geometry or use a bystander's ID.
        if self.accepted {
            if self
                .tiles
                .iter()
                .any(|&t| Room.floor_height(t) != Some(self.height))
            {
                return Err("The trigger area changed. Choose it again.".into());
            }
            return Ok(());
        }
        let problem = || {
            format!(
                "Check the area at ({}, {}). Keep the parked triggers at Z {:.2} in their original positions and rotations. Leave any temporary wf_cnd_has_var in place and clear unrelated items.",
                first.x, first.y, self.height
            )
        };
        let allowed = |f: &Furni| Some(f.id) == helper && is_helper(f);
        let mut seen = BTreeSet::new();
        let mut inspect = |f: &Furni| -> Result<(), String> {
            if allowed(f) {
                return Ok(());
            }
            if self.conditions.matches(f) && seen.insert(f.id.number) {
                return Ok(());
            }
            if f.id.on_wall
                || self.parked.get(&f.id.number).copied() != f.tile.map(|t| (t, f.direction))
                || Kind::from_code(&f.class.code) != Some(Kind::Trigger)
                || !at_height(f.height, self.height)
                || !seen.insert(f.id.number)
            {
                return Err(problem());
            }
            Ok(())
        };

        // For very large selections scan the room once instead of issuing
        // thousands of near() calls in each timer callback.
        let large = self.tiles.len() > 256;
        if large || self.check_footprints {
            for f in floor.items().iter() {
                if f.id.on_wall || allowed(f) {
                    continue;
                }
                if self.parked.contains_key(&f.id.number) || self.conditions.tracked(f.id) {
                    if large {
                        inspect(f)?;
                    }
                } else if self.overlaps(f) {
                    return Err(problem());
                }
            }
        }
        for (i, &t) in self.tiles.iter().enumerate() {
            if large && i != self.next {
                continue;
            }
            if i >= self.next
                && (Room.floor_height(t) != Some(self.height)
                    || Room.height(t) != Some(self.height))
            {
                return Err(
                    "Choose a level spot for the triggers with no furniture underneath.".into(),
                );
            }
            if !large {
                for f in Furniture.near(t, 0) {
                    if f.tile != Some(t) {
                        return Err(problem());
                    }
                    inspect(&f)?;
                }
            }
        }
        if seen.len() != self.parked.len() + self.conditions.count() {
            return Err(problem());
        }
        self.dirty = false;
        self.check_footprints = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EasyBuild;
    use plugins::testing::Client;

    fn trigger(id: i32, tile: Tile) -> Furni {
        Furni {
            id: id.into(),
            tile: Some(tile),
            class: FurniClass {
                code: "wf_trg_periodically".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn optional_condition_follows_the_source_and_does_not_repeat_a_drop() {
        use crate::supply::Source;
        let at = Tile::from((4, 3));
        for (source, loan, spare, expect_bc, expect_owned) in [
            (Source::Club, false, true, false, false),
            (Source::Owned, true, false, false, false),
            (Source::PreferClub, true, true, true, false),
            (Source::PreferClub, false, true, false, true),
            (Source::PreferOwned, true, true, false, true),
            (Source::PreferOwned, true, false, true, false),
            (Source::PreferClub, false, false, false, false),
        ] {
            let mut c = Client::with(EasyBuild::default());
            let mut stage = Staging::new(vec![at], 0.);
            let prior = BTreeSet::from([7]);
            let floor = Default::default();
            stage.confirm(7, Direction::North).unwrap();
            c.when(|| Furniture.near(at, 0), vec![trigger(7, at)]);
            c.when(
                || Me.about(),
                Some(Myself {
                    id: 42,
                    ..Default::default()
                }),
            );
            c.when(|| Inventory.is_lent(CONDITION), loan);
            let item = crate::import_tests::owned(-7, CONDITION);
            c.when(|| Inventory.find(CONDITION), spare.then_some(item));
            let ready = stage
                .prepare_conditions(source, Duration::ZERO, &prior, &floor)
                .unwrap();
            assert_eq!(ready, !(expect_bc || expect_owned));
            if !ready {
                for sec in [9, 12] {
                    let error = stage
                        .prepare_conditions(source, Duration::from_secs(sec), &prior, &floor)
                        .unwrap_err();
                    assert!(error.contains(CONDITION));
                }
            }
            assert_eq!(
                c.did(|| Inventory.place_lent_at(CONDITION, at, FurniLook::default())),
                expect_bc
            );
            assert_eq!(c.did(|| Inventory.place_at(-7, at)), expect_owned);
            assert_eq!(
                c.done()
                    .iter()
                    .filter(|s| s.contains("Inventory.place"))
                    .count(),
                usize::from(!ready)
            );
        }
    }

    #[test]
    fn club_condition_ignores_prior_ids_and_never_collects_a_moved_box() {
        use crate::supply::Source;
        let at = Tile::from((4, 3));
        let mut c = Client::with(EasyBuild::default());
        let mut stage = Staging::new(vec![at], 0.);
        let floor = Default::default();
        let mut condition = trigger(i32::MAX - 3, at);
        condition.class.code = CONDITION.into();
        let mut old = condition.clone();
        old.id = (i32::MAX - 2).into();
        let prior = BTreeSet::from([7, old.id.number]);
        stage.confirm(7, Direction::North).unwrap();
        c.when(|| Furniture.near(at, 0), vec![trigger(7, at)]);
        c.when(|| Inventory.is_lent(CONDITION), true);
        let prepare = |stage: &mut Staging| {
            stage.prepare_conditions(Source::Club, Duration::ZERO, &prior, &floor)
        };
        assert!(!prepare(&mut stage).unwrap());
        c.when(|| Furniture.near(at, 0), vec![trigger(7, at), old.clone()]);
        assert!(!prepare(&mut stage).unwrap());
        c.when(
            || Furniture.near(at, 0),
            vec![trigger(7, at), condition.clone()],
        );
        assert!(prepare(&mut stage).unwrap());
        stage.check(true, &floor).unwrap();
        c.when(
            || Furniture.near(at, 0),
            vec![trigger(7, at), condition.clone(), old.clone()],
        );
        assert!(stage.check(true, &floor).is_err());
        condition.tile = Some((5, 3).into());
        c.when(|| Furniture.with_id(condition.id), Some(condition.clone()));
        let mut note = String::new();
        assert!(!stage.return_conditions(&mut note));
        assert!(note.contains("Left it in the room"));
        assert!(!c.did(|| old.pick_up()) && !c.did(|| condition.pick_up()));
    }

    #[test]
    fn a_returned_condition_cannot_be_collected_again_if_its_id_is_reused() {
        use crate::supply::Source;
        let at = Tile::from((4, 3));
        let mut c = Client::with(EasyBuild::default());
        let mut stage = Staging::new(vec![at], 0.);
        let floor = Default::default();
        let mut condition = trigger(i32::MAX - 3, at);
        condition.class.code = CONDITION.into();
        stage.confirm(7, Direction::North).unwrap();
        c.when(|| Furniture.near(at, 0), vec![trigger(7, at)]);
        c.when(|| Inventory.is_lent(CONDITION), true);
        let prepare = |stage: &mut Staging| {
            stage.prepare_conditions(Source::Club, Duration::ZERO, &BTreeSet::new(), &floor)
        };
        assert!(!prepare(&mut stage).unwrap());
        c.when(
            || Furniture.near(at, 0),
            vec![trigger(7, at), condition.clone()],
        );
        assert!(prepare(&mut stage).unwrap());
        stage.removed(&condition);
        c.when(|| Furniture.near(at, 0), vec![trigger(7, at)]);
        stage.check(true, &floor).unwrap();
        c.when(|| Furniture.with_id(condition.id), Some(condition.clone()));
        assert!(!stage.return_conditions(&mut String::new()));
        assert!(!c.did(|| condition.pick_up()));
    }

    #[test]
    fn the_only_helper_allowed_on_the_stack_must_leave_before_saving() {
        let mut c = Client::with(EasyBuild::default());
        let t = (4, 3).into();
        let mut stage = Staging::new(vec![t], 0.0);
        stage.check(true, &Default::default()).unwrap();
        let mut first = trigger(7, t);
        stage.confirm(7, Direction::North).unwrap();
        let mut helper = trigger(10, t);
        helper.class.code = "tile_stackmagic".into();
        c.when(|| Furniture.near(t, 0), vec![first.clone(), helper.clone()]);
        assert!(
            stage
                .preparing(Some(11.into()), &Default::default())
                .is_err()
        );
        stage
            .preparing(Some(helper.id), &Default::default())
            .unwrap();
        assert!(stage.check(true, &Default::default()).is_err());
        first.height = 0.65;
        c.when(|| Furniture.near(t, 0), vec![first.clone()]);
        assert!(stage.check(true, &Default::default()).is_err());
        first.height = 0.0;
        first.direction = Direction::East;
        c.when(|| Furniture.near(t, 0), vec![first.clone()]);
        assert!(stage.check(true, &Default::default()).is_err());
        first.direction = Direction::North;
        c.when(|| Furniture.near(t, 0), vec![first, trigger(8, t)]);
        stage.confirm(8, Direction::North).unwrap();
        stage.check(true, &Default::default()).unwrap();
    }

    #[test]
    fn large_staging_area_checks_overhangs_and_confirms_ids_in_their_actual_slots() {
        let mut c = Client::with(EasyBuild::default());
        let slots = (0..257).map(|i| (i / 17 + 1, i % 17 + 1).into()).collect();
        let mut stage = Staging::new(slots, 0.0);
        let mut rug = trigger(10, (0, 3).into());
        rug.class.code = "rug".into();
        rug.class.width = 2;
        c.when(|| Furniture.all(), vec![rug]);
        assert!(stage.check(true, &Default::default()).is_err());
        c.when(|| Furniture.all(), vec![]);
        stage.check(true, &Default::default()).unwrap();
        let first = trigger(11, stage.next_slot().unwrap());
        stage.confirm(11, Direction::North).unwrap();
        assert!(stage.check(true, &Default::default()).is_err());
        c.when(
            || Furniture.all(),
            vec![trigger(11, stage.next_slot().unwrap())],
        );
        assert!(stage.check(true, &Default::default()).is_err());
        c.when(|| Furniture.all(), vec![first]);
        stage.check(true, &Default::default()).unwrap();
    }
}
