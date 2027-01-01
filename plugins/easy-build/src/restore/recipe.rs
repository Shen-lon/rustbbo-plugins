//! Reusable paste order, WIRED dependencies and indices into the saved layout.
//! Live room IDs belong to Run and must never be retained here.
use super::*;
use crate::subvariables::{self, Reference};

#[derive(Default)]
pub(crate) struct Recipe {
    pub(super) steps: Vec<Op>,
    pub floor_end: usize,
    pub(super) members: BTreeMap<i32, usize>,
    pub(super) extras: crate::plan::Extras,
    pub(super) bindings: BTreeMap<i32, Vec<Value>>,
    pub snapshot_tiles: Vec<Tile>,
    setup_tiles: BTreeSet<Tile>,
    pub(super) names: Variables,
    pub(super) sources: subvariables::Sources,
    pub saves: usize,
    pub trigger_count: usize,
    pub needs_support: bool,
}

impl Recipe {
    pub fn landing(
        &self,
        cursor: usize,
        origin: Tile,
        p: &Preset,
        sizes: &[(i32, i32)],
        parking: Option<Tile>,
        release: bool,
    ) -> Option<crate::stacker::Landing> {
        let op = *self.steps.get(cursor)?;
        let i = match op {
            Op::Place(i) => i,
            Op::Release(i) if release => i,
            _ => return None,
        };
        let f = &p.furni[i];
        // Saved tiles set their own height and never request a helper swap.
        if placement::saved_stack(f) {
            return None;
        }
        let park = f.is_trigger() && matches!(op, Op::Place(_));
        let at = if park {
            parking?
        } else {
            Tile {
                x: origin.x + f.location.x,
                y: origin.y + f.location.y,
            }
        };
        let size = placement::oriented(*sizes.get(i)?, f.rotation);
        Some(crate::stacker::Landing {
            at,
            size,
            exclude: if park { None } else { parking },
        })
    }

    pub fn floor_only(&self) -> bool {
        self.floor_end > 0 && self.floor_end == self.steps.len()
    }

    pub fn new(p: &mut Preset, plan: Plan) -> Result<Self, String> {
        let mut r = Recipe {
            members: plan.members,
            extras: plan.extras,
            saves: plan.saves.len(),
            trigger_count: plan.triggers.len(),
            needs_support: plan.needs_support,
            ..Default::default()
        };
        r.setup_positions(p);
        for binding in std::mem::take(&mut p.bindings) {
            let id = binding["wiredId"]
                .as_i64()
                .ok_or("Missing binding WIRED ID.")? as i32;
            r.bindings.entry(id).or_default().push(binding);
        }
        // variables_map maps a local name to the *old* ID. A reference's
        // variableId can be a different, remote ID and must never replace it.
        for (name, old) in &p.wired.variables_map {
            r.names.insert(old.clone(), name.clone());
        }
        for row in &p.wired.variables {
            if !p.wired.variables_map.contains_key(&row.config)
                && p.furni[r.members[&row.wired_id]].class_name != "wf_var_reference"
                && let Some(old) = row
                    .variable_id
                    .as_ref()
                    .filter(|v| !matches!(v.as_str(), "" | "0" | "n"))
            {
                r.names
                    .entry(old.clone())
                    .or_insert_with(|| row.config.clone());
            }
        }
        r.sources = subvariables::sources(p, &r.members, &r.names)?;
        let mut local = false;
        let mut imported = false;
        for field in subvariables::references(p).filter_map(Reference::parse) {
            if let Some(source) = field.local_source() {
                local |= r.sources.contains_key(&source);
            } else {
                imported = true;
            }
        }
        // A variable import exposes remote fields, but never owns their source IDs.
        let needs_import = imported
            && p.wired
                .addons
                .iter()
                .any(|row| p.furni[r.members[&row.wired_id]].class_name == "wf_xtra_var_import");
        let has_generated = local || needs_import;
        let need_map = !p.wired.variables.is_empty()
            || plan.saves.iter().any(|&(k, i)| {
                p.wired.rows(k)[i]
                    .variable_ids
                    .iter()
                    .any(|id| save::remap_variable(id, &Variables::new()).is_err())
            });
        // For a partial export that references variables in another stack,
        // resolve their names before placing anything.
        if need_map && p.wired.variables.is_empty() && !has_generated {
            r.steps.push(Op::Refresh)
        }
        r.place_steps(p, plan.placements);

        // Declare parents, configure the add-ons that generate their fields,
        // then read the live catalog before sending any consumer.
        let mut consumers = Vec::new();
        for (kind, i) in plan.saves {
            let (row, code) = r.row(p, kind, i);
            let producer = kind == Kind::Addon
                && ((local && subvariables::creator(code))
                    || (needs_import && code == "wf_xtra_var_import"))
                && row
                    .variable_ids
                    .iter()
                    .all(|raw| save::remap_variable(raw, &Variables::new()).is_ok());
            if kind == Kind::Variable || producer {
                r.steps.push(Op::Save(kind, i));
            } else {
                consumers.push(Op::Save(kind, i));
            }
        }
        if !p.wired.variables.is_empty() || has_generated {
            r.steps.push(Op::Refresh);
        }
        r.steps.extend(consumers);
        r.steps.extend(plan.triggers.into_iter().map(Op::Release));
        Ok(r)
    }

    fn setup_positions(&mut self, p: &Preset) {
        self.setup_tiles.clear();
        for f in &p.furni {
            if !f.is_trigger() && Kind::from_code(&f.class_name).is_some() {
                self.setup_tiles.insert((f.location.x, f.location.y).into());
            }
        }
    }

    /// Assign interchangeable copies in execution order. Never reorder the
    /// actual furniture, trigger parking, IDs or height-dependent steps.
    pub fn prioritize(&self, p: &Preset, items: &mut [Supply], preference: crate::supply::Source) {
        use crate::supply::Source;
        let prefer_club = match preference {
            Source::PreferClub => true,
            Source::PreferOwned => false,
            _ => return,
        };
        let mut deferred = BTreeMap::<&str, std::collections::VecDeque<usize>>::new();
        for &op in &self.steps {
            let Op::Place(i) = op else { continue };
            let code = p.furni[i].class_name.as_str();
            if items[i].is_club() == prefer_club {
                let Some(queue) = deferred.get_mut(code) else {
                    continue;
                };
                if let Some(first) = queue.pop_front() {
                    items.swap(first, i);
                    queue.push_back(i);
                }
            } else {
                deferred.entry(code).or_default().push_back(i);
            }
        }
    }

    fn place_steps(&mut self, p: &Preset, placements: Vec<usize>) {
        let floor = |i: &usize| placement::floor_first(&p.furni[*i].class_name);
        self.steps
            .extend(placements.iter().copied().filter(floor).map(Op::Place));
        if matches!(self.steps.last(), Some(Op::Place(_))) {
            self.floor_end = self.steps.len();
        }
        // A saved stack tile can override the working helper under a later item.
        let mut saved_tiles = Vec::new();
        for i in placements {
            if placement::saved_stack(&p.furni[i]) {
                saved_tiles.push(Op::Place(i));
            } else if !floor(&i) {
                self.steps.push(Op::Place(i));
            }
        }
        self.steps.extend(saved_tiles);
    }

    // Rotation can put a wide piece and a single tile on the same anchor.
    // Rebuild stack order without changing any source, ID or WIRED dependency.
    pub(super) fn reposition(&mut self, p: &Preset) {
        let mut plan = Plan::default();
        plan.order(&p.furni);
        self.needs_support = plan.needs_support;
        self.setup_positions(p);
        self.snapshot_tiles.clear();
        let mut steps = std::mem::take(&mut self.steps).into_iter().peekable();
        if matches!(steps.peek(), Some(Op::Refresh)) {
            self.steps.push(steps.next().unwrap());
        }
        self.place_steps(p, plan.placements);
        self.steps
            .extend(steps.filter(|op| matches!(op, Op::Save(..) | Op::Refresh)));
        self.steps
            .extend(plan.triggers.into_iter().map(Op::Release));
    }

    // The full rotated footprint can reach outside the layout, even when
    // the anchor stays inside. Keep both parking areas out of its way.
    pub fn reserve_snapshots(&mut self, p: &Preset, sizes: &[(i32, i32)]) {
        let mut tiles = BTreeSet::new();
        for b in self.bindings.values().flatten() {
            let i = self.members[&(b["furniId"].as_i64().unwrap() as i32)];
            let item = &p.furni[i];
            let rotation = b["rotation"].as_i64().map_or(item.rotation, |v| v as u8);
            let (w, h) = placement::oriented(sizes[i], rotation);
            let x = b["location"]["x"]
                .as_i64()
                .map_or(item.location.x, |v| v as i32);
            let y = b["location"]["y"]
                .as_i64()
                .map_or(item.location.y, |v| v as i32);
            if Kind::from_code(&item.class_name).is_some() {
                self.setup_tiles.insert((x, y).into());
            }
            for dx in 0..w {
                for dy in 0..h {
                    tiles.insert(Tile {
                        x: x.saturating_add(dx),
                        y: y.saturating_add(dy),
                    });
                }
            }
        }
        self.snapshot_tiles = tiles.into_iter().collect();
    }

    // Never move another stack's triggers. A WIRED placed on an existing
    // trigger could become active even if all imported triggers are parked.
    pub fn check_existing_triggers(
        &self,
        origin: Tile,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        if self.setup_tiles.is_empty() {
            return Ok(());
        }
        for f in floor.items().iter() {
            if let Some(t) = f.tile
                && !f.id.on_wall
                && Kind::from_code(&f.class.code) == Some(Kind::Trigger)
                && self.setup_tiles.contains(&Tile {
                    x: t.x - origin.x,
                    y: t.y - origin.y,
                })
            {
                return Err(format!(
                    "Existing trigger {} at ({}, {}) could activate WIRED during setup. Keep that stack separate.",
                    f.id.number, t.x, t.y
                ));
            }
        }
        Ok(())
    }

    pub(super) fn row<'a>(&self, p: &'a Preset, k: Kind, i: usize) -> (&'a Row, &'a str) {
        let row = &p.wired.rows(k)[i];
        (row, &p.furni[self.members[&row.wired_id]].class_name)
    }

    pub fn validate_writes(&self, p: &Preset) -> Result<(), String> {
        // Serialize against a temporary identity map only for validation.
        // Never send these buffers. Real sends require confirmed furniture IDs.
        let ids = self.members.keys().map(|&id| (id, id)).collect();
        let mut vars: Variables = self
            .names
            .keys()
            .map(|id| (id.clone(), id.clone()))
            .collect();
        for id in subvariables::references(p) {
            if let Some(reference) = Reference::parse(id)
                && self.names.contains_key(reference.parent)
            {
                vars.insert(id.to_owned(), id.to_owned());
            }
        }
        for step in &self.steps {
            if let Op::Save(k, i) = *step {
                let (row, class) = self.row(p, k, i);
                let bindings = self
                    .bindings
                    .get(&row.wired_id)
                    .map_or(&[][..], Vec::as_slice);
                save::build(k, class, row, bindings, &ids, &vars, (0, 0).into(), 0.0)
                    .map_err(|why| self.write_error(p, None, row, class, &vars, why))?;
            }
        }
        Ok(())
    }
}

// Inspect progress labels only. No ticks, placement or WIRED writes.
#[cfg(test)]
#[test]
fn paste_order_ui_shows_saved_tiles_after_blocks_before_any_setup() {
    let mut p: Preset = serde_json::from_value(serde_json::json!({
        "furni":[
            {"id":18,"className":"tile_stackmagic1","rotation":2,"location":{"x":0,"y":5,"z":1.20}},
            {"id":19,"className":"bc_block_1_recolorable","state":"1","location":{"x":0,"y":5,"z":3.20}},
            {"id":20,"className":"tile_stackmagic2","location":{"x":0,"y":6}},
            {"id":21,"className":"wf_var_user","location":{"x":1,"y":0}},
            {"id":22,"className":"wf_xtra_var_time_util","location":{"x":2,"y":0}},
            {"id":23,"className":"wf_act_change_var_val","location":{"x":3,"y":0}},
            {"id":24,"className":"wf_trg_says_something","location":{"x":4,"y":0}},
            {"id":25,"className":"sf_roller","location":{"x":5,"y":0}},
            {"id":26,"className":"wf_xtra_or_eval","location":{"x":6,"y":0}}
        ],
        "wired":{
            "variables":[{"wiredId":21,"config":"points"}],
            "variables_map":{"points":"200"},
            "addons":[{"wiredId":22,"secondItems":[18]},{"wiredId":26}],
            "effects":[{"wiredId":23,"items":[20]}],
            "triggers":[{"wiredId":24}]
        }
    })).unwrap();
    let plan = crate::plan::build(&p).unwrap();
    let recipe = Recipe::new(&mut p, plan).unwrap();
    let mut run = Run::new((1, 1).into(), 0., None, None);
    let labels: Vec<_> = (0..recipe.steps.len())
        .map(|i| {
            run.cursor = i;
            run.status(&recipe, &p)
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Placing sf_roller",
            "Placing bc_block_1_recolorable",
            "Placing wf_var_user",
            "Placing wf_xtra_var_time_util",
            "Placing wf_act_change_var_val",
            "Placing wf_trg_says_something",
            "Placing wf_xtra_or_eval",
            "Placing saved stack tile tile_stackmagic1",
            "Placing saved stack tile tile_stackmagic2",
            "Setting up wf_var_user",
            "Refreshing room variables…",
            "Setting up wf_xtra_var_time_util",
            "Setting up wf_xtra_or_eval",
            "Setting up wf_act_change_var_val",
            "Setting up wf_trg_says_something",
            "Moving wf_trg_says_something, room ID 0 to (5, 1), Z 0.00"
        ]
    );
}

#[test]
fn priority_follows_execution_order_without_reordering_the_layout() {
    use crate::supply::Source;
    let mut p = Preset::default();
    let mut items = Vec::new();
    for (i, code) in ["lamp", "chair", "lamp"].iter().enumerate() {
        let f = crate::import_tests::owned(-1 - i as i32, code);
        p.furni.push(
            serde_json::from_value(
                serde_json::json!({"id":i+1,"className":code,"location":{"x":i,"y":0}}),
            )
            .unwrap(),
        );
        items.push(if i == 0 {
            Supply::Club(f.class.into())
        } else {
            Supply::Owned(f)
        });
    }
    let recipe = Recipe {
        steps: vec![Op::Place(2), Op::Place(1), Op::Place(0)],
        ..Default::default()
    };
    recipe.prioritize(&p, &mut items, Source::PreferClub);
    assert!(matches!(&items[0],Supply::Owned(f) if f.id == -3));
    assert!(matches!(&items[1],Supply::Owned(f) if f.id == -2));
    assert!(items[2].is_club());
    recipe.prioritize(&p, &mut items, Source::PreferOwned);
    assert!(items[0].is_club());
    assert!(matches!(&items[2],Supply::Owned(f) if f.id == -3));
}
