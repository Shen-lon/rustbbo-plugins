//! A duplicate name is a decision about one variable in one paste.
//! Never send another declaration or alter the existing box on reuse.
use super::*;

#[derive(Default)]
pub(super) struct Conflicts {
    // Index into wired.variables, also used to look up the declaration class.
    pub pending: Option<usize>,
    pub reused: BTreeMap<usize, String>,
    // Saved furniture IDs let the partial-paste dependency walk exclude the
    // rejected declaration without treating its physical box as missing.
    pub skipped: BTreeSet<i32>,
}

pub(crate) enum Match {
    Checking,
    Unavailable,
    Mismatch,
    Exact,
}

pub(crate) enum VariableAction {
    Check,
    Skip,
    Reuse,
}

impl Conflicts {
    pub(super) fn pause(&mut self, p: &Preset, recipe: &Recipe, i: usize) -> String {
        self.pending = Some(i);
        let (row, class) = recipe.row(p, Kind::Variable, i);
        format!(
            "Variable name already exists. {} ({})",
            row.config,
            labels::wired(class)
        )
    }

    // A name can be transferred to a different variable while the player
    // decides or other definitions are being saved. Ask again for a new ID.
    pub(super) fn verify(
        &mut self,
        c: &Catalog,
        p: &Preset,
        recipe: &Recipe,
    ) -> Result<(), String> {
        for (&i, approved) in &self.reused {
            if candidate(c, p, recipe, i) != Some(approved.as_str()) {
                self.reused.remove(&i);
                return Err(self.pause(p, recipe, i));
            }
        }
        Ok(())
    }
}

fn candidate<'a>(c: &'a Catalog, p: &Preset, recipe: &Recipe, i: usize) -> Option<&'a str> {
    let (row, class) = recipe.row(p, Kind::Variable, i);
    if !c.done || c.error.is_some() || row.config.is_empty() || class.is_empty() {
        return None;
    }
    c.parent(&row.config, Some(class), None)
        .ok()
        .map(|(id, _)| id)
}

impl Run {
    pub fn choosing_variable(&self) -> bool {
        self.conflicts.pending.is_some() && !self.lost_item() && !self.stopping
    }

    pub fn variable_prompt<'a>(
        &self,
        p: &'a Preset,
        recipe: &Recipe,
    ) -> Option<(&'a str, &'a str, Match)> {
        let i = self.conflicts.pending?;
        let Task::Read(c) = &self.task else {
            return None;
        };
        if self.lost_item() || self.stopping || self.paused.is_none() {
            return None;
        }
        let state = if c.error.is_some() || c.room.is_none() {
            Match::Unavailable
        } else if !c.done {
            if Clock.open_for() < c.deadline {
                Match::Checking
            } else {
                Match::Unavailable
            }
        } else if candidate(c, p, recipe, i).is_some() {
            Match::Exact
        } else {
            Match::Mismatch
        };
        let (row, class) = recipe.row(p, Kind::Variable, i);
        Some((&row.config, class, state))
    }

    pub fn choose_variable(&mut self, p: &Preset, recipe: &Recipe, action: VariableAction) {
        let Some(i) = self.conflicts.pending else {
            return;
        };
        let Some((_, _, state)) = self.variable_prompt(p, recipe) else {
            return;
        };
        let Task::Read(c) = &mut self.task else {
            return;
        };
        match action {
            VariableAction::Check => {
                *c = Catalog::request(Clock.open_for());
                return;
            }
            VariableAction::Skip => {
                self.conflicts.skipped.insert(p.wired.variables[i].wired_id);
                self.skipped += 1;
                self.recheck_dependencies(p, recipe);
            }
            VariableAction::Reuse => {
                if !matches!(state, Match::Exact) || c.room != Room.info().map(|r| r.id) {
                    return;
                }
                let Some(id) = candidate(c, p, recipe, i) else {
                    return;
                };
                self.conflicts.reused.insert(i, id.to_owned());
            }
        }
        self.conflicts.pending = None;
        self.paused = None;
        self.skippable = false;
        // A conflict detected on the final refresh still needs that refresh
        // to resolve other variables. Only advance a rejected declaration.
        if matches!(
            recipe.steps.get(self.cursor),
            Some(Op::Save(Kind::Variable, _))
        ) {
            self.task = Task::Idle;
            self.cursor += 1;
        }
    }
}
