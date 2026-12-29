//! Build a separate layout from confirmed shortages. Keep original IDs and
//! coordinates so selected furniture and empty spaces never shift.
use super::{Op, Recipe, Run, save};
use crate::preset::{Preset, Row};
use std::collections::{BTreeMap, BTreeSet};

impl Recipe {
    pub(crate) fn available(&self, source: &Preset, missing: &BTreeSet<i32>) -> (Preset, usize) {
        let mut p = source.clone();
        p.furni.retain(|f| !missing.contains(&f.id));
        let present = |v: &serde_json::Value| {
            v["furniId"]
                .as_i64()
                .is_some_and(|id| !missing.contains(&(id as i32)))
        };
        p.ads.retain(present);
        p.recolorables.retain(present);

        let (blocked, absent) = self.unavailable_settings(source, missing, &Default::default());
        let w = &mut p.wired;
        w.variables_map
            .retain(|name, _| !absent.contains(name.as_str()));
        let mut skipped = 0;
        for rows in [
            &mut w.variables,
            &mut w.addons,
            &mut w.conditions,
            &mut w.selectors,
            &mut w.effects,
            &mut w.triggers,
        ] {
            rows.retain(|row| {
                if missing.contains(&row.wired_id) {
                    return false; // Already counted as a missing item.
                }
                if blocked.contains(&row.wired_id) {
                    skipped += 1;
                    return false;
                }
                // Recipe::new moved the validated bindings out of the source.
                if let Some(bindings) = self.bindings.get(&row.wired_id) {
                    p.bindings.extend_from_slice(bindings);
                }
                true
            });
        }
        (p, skipped)
    }

    // Shared by shortage previews and a running paste. The latter must keep
    // the original operation indices, including the current in-flight task.
    pub(super) fn unavailable_settings<'a>(
        &self,
        source: &'a Preset,
        missing: &BTreeSet<i32>,
        choices: &super::conflicts::Conflicts,
    ) -> (BTreeSet<i32>, BTreeSet<&'a str>) {
        // A shortened selection could change what an effect or condition
        // does. Leave that box unconfigured instead of rewriting its targets.
        let broken = |row: &Row| {
            missing.contains(&row.wired_id)
                || choices.skipped.contains(&row.wired_id)
                || row.variable_ids.iter().any(|id| {
                    crate::subvariables::Reference::parse(id)
                        .and_then(|r| r.local_source())
                        .and_then(|source| self.sources.get(&source))
                        .is_some_and(|id| missing.contains(id))
                })
                || row
                    .items
                    .iter()
                    .chain(&row.second_items)
                    .any(|id| missing.contains(id))
        };
        let depends_on = |row: &Row, absent: &BTreeSet<&str>| {
            let item = &source.furni[self.members[&row.wired_id]];
            item.class_name != "wf_var_reference"
                && row.variable_ids.iter().any(|id| {
                    self.names
                        .get(save::variable_parent(id))
                        .is_some_and(|name| absent.contains(name.as_str()))
                })
        };
        // Propagate missing local variable definitions, including aliases and
        // sub-variables. Never fall back to a same-named room variable.
        let mut absent = BTreeSet::new();
        let mut users = BTreeMap::<&str, Vec<&str>>::new();
        let mut pending = Vec::new();
        for (i, row) in source.wired.variables.iter().enumerate() {
            // A reused variable is provided by the room, even if the player
            // subsequently picks up the unconfigured copy.
            if choices.reused.contains_key(&i) {
                continue;
            }
            if broken(row) {
                pending.push(row.config.as_str());
            } else if source.furni[self.members[&row.wired_id]].class_name != "wf_var_reference" {
                for id in &row.variable_ids {
                    if let Some(name) = self.names.get(save::variable_parent(id)) {
                        users.entry(name).or_default().push(&row.config);
                    }
                }
            }
        }
        while let Some(name) = pending.pop() {
            if absent.insert(name)
                && let Some(dependents) = users.remove(name)
            {
                pending.extend(dependents);
            }
        }
        let blocked = self
            .steps
            .iter()
            .filter_map(|step| {
                let Op::Save(kind, i) = *step else {
                    return None;
                };
                let row = self.row(source, kind, i).0;
                (broken(row) || depends_on(row, &absent)).then_some(row.wired_id)
            })
            .collect();
        (blocked, absent)
    }
}

#[derive(Default)]
pub(super) struct Removals {
    pub missing: BTreeSet<i32>,
    pub blocked: BTreeSet<i32>,
    pub pending: usize,
    pub previous: Option<String>,
    pub(super) skip_refresh: bool,
}

impl Removals {
    pub(super) fn excludes(&self, op: Op, recipe: &Recipe, p: &Preset) -> bool {
        if self.missing.is_empty() && self.blocked.is_empty() {
            return false;
        }
        match op {
            Op::Save(kind, i) => self.blocked.contains(&recipe.row(p, kind, i).0.wired_id),
            Op::Release(i) => self.missing.contains(&p.furni[i].id),
            Op::Refresh => self.skip_refresh,
            Op::Place(_) => false,
        }
    }
}

impl Run {
    pub fn lost_item(&self) -> bool {
        !self.stopping && self.removals.pending > 0
    }

    pub fn continue_without_removed(&mut self, p: &Preset, recipe: &Recipe) {
        if !self.lost_item() {
            return;
        }
        self.skipped += std::mem::take(&mut self.removals.pending);
        self.recheck_dependencies(p, recipe);
        let removed = &mut self.removals;
        // Preserve an unrelated error, even if it arrived before the removal.
        self.paused = removed.previous.take();
        if let Some(&op) = recipe.steps.get(self.cursor)
            && removed.excludes(op, recipe, p)
        {
            self.conflicts.pending = None;
            self.error_code = None;
            self.paused = None;
        }
    }

    pub(super) fn recheck_dependencies(&mut self, p: &Preset, recipe: &Recipe) {
        let removed = &mut self.removals;
        removed.blocked = recipe
            .unavailable_settings(p, &removed.missing, &self.conflicts)
            .0;
        // A catalog with only missing consumers cannot help this paste.
        removed.skip_refresh = !recipe.steps[self.cursor..].iter().any(|&op| {
            let Op::Save(kind, i) = op else { return false };
            let (row, class) = recipe.row(p, kind, i);
            !removed.blocked.contains(&row.wired_id)
                && class != "wf_var_reference"
                && row.variable_ids.iter().any(|id| save::requires_mapping(id))
        });
    }
}
