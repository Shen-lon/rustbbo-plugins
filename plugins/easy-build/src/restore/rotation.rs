//! Rotate a preview from its saved geometry. Source assignments, saved IDs,
//! heights, colors and WIRED selections stay in their original array order.
use super::Recipe;
use crate::{placement, preset::Preset, supply::Cart};
use plugins::prelude::{Direction, Furniture, Tile};
use serde_json::Value;
use std::collections::BTreeMap;

type Bindings = BTreeMap<i32, Vec<Value>>;

struct Layout {
    size: (i32, i32),
    pieces: Vec<(Tile, u8)>,
    bindings: Bindings,
}

#[derive(Default)]
pub(crate) struct Rotation {
    pub turns: u8,
    original: Option<Layout>,
}

// Keep the starting tile at the low-X, low-Y corner. A rectangular piece
// turns around its outer edge. Snapshot offsets may be negative.
fn turn_tile(
    at: Tile,
    (w, h): (i32, i32),
    (width, height): (i32, i32),
    turns: u8,
) -> Result<Tile, String> {
    let right = || {
        (width - w)
            .checked_sub(at.x)
            .ok_or("Rotated X offset is too large.")
    };
    let bottom = || {
        (height - h)
            .checked_sub(at.y)
            .ok_or("Rotated Y offset is too large.")
    };
    Ok(match turns {
        1 => (bottom()?, at.x).into(),
        2 => (right()?, bottom()?).into(),
        3 => (at.y, right()?).into(),
        _ => at,
    })
}

impl Rotation {
    // Drop the per-cart geometry before reallocation or caching. A refresh
    // reapplies the chosen angle once the new item sizes are known.
    pub fn restore(&mut self, p: &mut Preset, recipe: &mut Recipe) {
        if let Some(original) = self.original.take() {
            Self::install(p, recipe, original.pieces, original.bindings);
        }
    }

    fn install(p: &mut Preset, recipe: &mut Recipe, pieces: Vec<(Tile, u8)>, bindings: Bindings) {
        for (f, (at, direction)) in p.furni.iter_mut().zip(pieces) {
            f.location.x = at.x;
            f.location.y = at.y;
            f.rotation = direction;
        }
        recipe.bindings = bindings;
        recipe.reposition(p);
    }

    pub fn apply(
        &mut self,
        turns: u8,
        p: &mut Preset,
        recipe: &mut Recipe,
        cart: &mut Cart,
    ) -> Result<(), String> {
        if turns == 0 {
            self.restore(p, recipe);
        } else {
            let source = self.original.get_or_insert_with(|| Layout {
                size: (cart.width, cart.height),
                pieces: p
                    .furni
                    .iter()
                    .map(|f| ((f.location.x, f.location.y).into(), f.rotation))
                    .collect(),
                bindings: recipe.bindings.clone(),
            });
            let mut directions = BTreeMap::new();
            let mut facing = |i: usize, rotation: u8| {
                let code = p.furni[i].class_name.as_str();
                let supported = directions.entry(code).or_insert_with(|| {
                    Furniture
                        .shape(code)
                        .map(|s| s.directions)
                        .unwrap_or_default()
                });
                let (w, h) = cart.sizes[i];
                placement::facing_after_turn(
                    Direction::ALL[rotation as usize],
                    turns,
                    w == h,
                    supported,
                )
                .map(|d| d as u8)
                .ok_or_else(|| {
                    format!(
                        "{} cannot face that way. The preview hasn't changed.",
                        crate::labels::named(code)
                    )
                })
            };
            // Validate every turn before touching the current preview.
            let mut pieces = Vec::with_capacity(source.pieces.len());
            for (i, &(at, rotation)) in source.pieces.iter().enumerate() {
                let size = placement::oriented(cart.sizes[i], rotation);
                let tile = turn_tile(at, size, source.size, turns)?;
                pieces.push((tile, facing(i, rotation)?));
            }
            let mut bindings = source.bindings.clone();
            for b in bindings.values_mut().flatten() {
                let i = recipe.members[&(b["furniId"].as_i64().unwrap() as i32)];
                let rotation = b["rotation"].as_i64().map(|r| r as u8);
                if let Some(loc) = b.get_mut("location") {
                    let at = Tile {
                        x: loc["x"].as_i64().unwrap() as i32,
                        y: loc["y"].as_i64().unwrap() as i32,
                    };
                    let size =
                        placement::oriented(cart.sizes[i], rotation.unwrap_or(source.pieces[i].1));
                    let tile = turn_tile(at, size, source.size, turns)?;
                    loc["x"] = tile.x.into();
                    loc["y"] = tile.y.into();
                }
                if let Some(r) = rotation {
                    b["rotation"] = facing(i, r)?.into();
                }
            }
            Self::install(p, recipe, pieces, bindings);
        }
        self.turns = turns;
        cart.footprint(p);
        recipe.reserve_snapshots(p, &cart.sizes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EasyBuild, plan, restore::Op};
    use plugins::{prelude::FurniShape, testing::Client};
    use serde_json::json;

    fn layout(data: Value, sizes: Vec<(i32, i32)>) -> (Preset, Recipe, Cart) {
        let mut p: Preset = serde_json::from_value(data).unwrap();
        let plan = plan::build(&p).unwrap();
        let recipe = Recipe::new(&mut p, plan).unwrap();
        let mut cart = Cart {
            sizes,
            ..Default::default()
        };
        cart.footprint(&p);
        (p, recipe, cart)
    }

    #[test]
    fn four_turns_preserve_rectangles_colors_states_and_signed_snapshots() {
        let mut c = Client::with(EasyBuild::default());
        c.when(
            || Furniture.shape("recolorable_bench"),
            Some(FurniShape {
                directions: vec![
                    Direction::North,
                    Direction::East,
                    Direction::South,
                    Direction::West,
                ],
                height: 1.,
            }),
        );
        c.when(
            || Furniture.shape("wf_act_match_to_sshot"),
            Some(FurniShape {
                directions: vec![Direction::North],
                height: 1.,
            }),
        );
        let (mut p, mut r, mut cart) = layout(
            json!({
                "furni":[
                    {"id":5,"className":"recolorable_bench","location":{"x":2,"y":0,"z":1.25},"rotation":2,"state":"3"},
                    {"id":2,"className":"wf_act_match_to_sshot","location":{"x":0,"y":3}},
                    {"id":3,"className":"lamp","location":{"x":1,"y":0}}
                ],
                "wired":{"effects":[{"wiredId":2,"items":[5,3]}]},
                "bindings":[{"wiredId":2,"furniId":5,"rotation":0,"location":{"x":-2,"y":4},"state":"1","altitude":55},
                            {"wiredId":2,"furniId":3,"state":"2"}],
                "recolorables":[{"furniId":5,"color":"ff0000"}]
            }),
            vec![(2, 1), (1, 1), (1, 1)],
        );
        let before = serde_json::to_value(&p).unwrap();
        let snapshots = r.bindings.clone();
        let mut rot = Rotation::default();
        rot.apply(1, &mut p, &mut r, &mut cart).unwrap();
        assert_eq!((cart.width, cart.height), (4, 3));
        let bench = &p.furni[0];
        assert_eq!(
            (bench.location.x, bench.location.y, bench.rotation),
            (2, 2, 4)
        );
        assert_eq!((bench.location.z, bench.preview_state()), (1.25, 3));
        assert_eq!(r.extras.colors[&0], 0);
        assert_eq!(p.furni[1].rotation, 0);
        assert!(cart.extra_floor.contains(&(3, 2).into()));
        assert_eq!(
            r.bindings[&2][0],
            json!({"wiredId":2,"furniId":5,"rotation":2,"location":{"x":-1,"y":-2},"state":"1","altitude":55})
        );
        assert_eq!(r.bindings[&2][1], snapshots[&2][1]);
        assert!(r.snapshot_tiles.contains(&(-1, -1).into()));
        rot.apply(2, &mut p, &mut r, &mut cart).unwrap();
        // The SDK's two-sided lamp faces North for a South-facing request.
        assert_eq!(p.furni[2].rotation, 0);
        for n in [3, 0] {
            rot.apply(n, &mut p, &mut r, &mut cart).unwrap();
        }
        assert_eq!(serde_json::to_value(&p).unwrap(), before);
        assert_eq!(r.bindings, snapshots);
        assert_eq!((cart.width, cart.height), (3, 4));
    }

    #[test]
    fn turning_rechecks_stack_order_and_support_for_a_trigger_under_a_rug() {
        let _c = Client::with(EasyBuild::default());
        let (mut p, mut r, mut cart) = layout(
            json!({"furni":[
                {"id":1,"className":"rug","location":{"x":0,"y":0,"z":1.2}},
                {"id":2,"className":"wf_trg_says_something","location":{"x":0,"y":1}}
            ]}),
            vec![(1, 2), (1, 1)],
        );
        let mut rot = Rotation::default();
        assert!(!r.needs_support);
        rot.apply(1, &mut p, &mut r, &mut cart).unwrap();
        assert!(r.needs_support);
        assert!(matches!(
            r.steps.as_slice(),
            [Op::Place(1), Op::Place(0), Op::Release(1)]
        ));
        rot.apply(0, &mut p, &mut r, &mut cart).unwrap();
        assert!(!r.needs_support);
        assert!(matches!(
            r.steps.as_slice(),
            [Op::Place(0), Op::Place(1), Op::Release(1)]
        ));
    }

    #[test]
    fn impossible_turn_is_atomic_and_does_not_change_the_current_angle() {
        let mut c = Client::with(EasyBuild::default());
        c.when(
            || Furniture.class_named("fixed"),
            Some(plugins::prelude::FurniClass {
                code: "fixed".into(),
                name: "Banc".into(),
                ..Default::default()
            }),
        );
        c.when(
            || Furniture.shape("fixed"),
            Some(FurniShape {
                directions: vec![Direction::North],
                height: 1.,
            }),
        );
        let (mut p, mut r, mut cart) = layout(
            json!({"furni":[
                {"id":1,"className":"lamp","location":{"x":0,"y":2}},
                {"id":2,"className":"fixed","location":{"x":1,"y":0}}
            ]}),
            vec![(1, 1), (3, 1)],
        );
        let before = serde_json::to_value(&p).unwrap();
        let mut rot = Rotation::default();
        assert!(
            rot.apply(1, &mut p, &mut r, &mut cart)
                .unwrap_err()
                .contains("Banc")
        );
        assert_eq!(rot.turns, 0);
        assert_eq!(serde_json::to_value(p).unwrap(), before);
        assert_eq!((cart.width, cart.height), (4, 3));
    }
}
