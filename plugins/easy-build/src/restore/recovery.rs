//! Placement-only recovery. All decisions expire with this Run, including
//! when Repeat paste builds a fresh run for the same document.
use super::*;
use crate::supply::{self, Cart, Source};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Decision {
    Retry,
    Inventory,
    Club,
    Skip,
}

#[derive(Default)]
pub(super) struct Choices {
    pub remember: bool,
    saved: Option<(bool, Decision)>,
    attempted: Option<usize>,
    replacement: Option<(usize, Supply)>,
    pub switched: bool,
}

impl Choices {
    pub(super) fn item<'a>(&'a self, i: usize, supplies: &'a [Supply]) -> &'a Supply {
        match &self.replacement {
            Some((index, replacement)) if *index == i => replacement,
            _ => &supplies[i],
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Problem {
    pub index: usize,
    pub club: bool,
    pub alternative: Option<Decision>,
    pub at: Tile,
    pub z: f32,
    pub sent: bool,
    pub prompt: bool,
    pub ordinary: bool,
    pub can_skip: bool,
}

impl Problem {
    pub fn label(&self, p: &Preset) -> String {
        let code = &p.furni[self.index].class_name;
        let name = if code.starts_with("wf_") {
            labels::wired(code)
        } else {
            labels::named(code)
        };
        if name == *code {
            name
        } else {
            format!("{name} ({code})")
        }
    }

    pub fn location(&self) -> String {
        let source = if self.club {
            "Builders' Club"
        } else {
            "Inventory"
        };
        format!(
            "{} · ({}, {}) · Z {:.2}",
            labels::translated(source),
            self.at.x,
            self.at.y,
            self.z
        )
    }
}

impl Run {
    pub fn problem(
        &self,
        p: &Preset,
        recipe: &Recipe,
        cart: &Cart,
        policy: Source,
    ) -> Option<Problem> {
        if self.paused.is_none()
            || self.stopping
            || self.lost_item()
            || !matches!(
                self.recovery,
                Recovery::Normal
                    | Recovery::TriggerDrop
                    | Recovery::LeavePlacement
                    | Recovery::Ambiguous
            )
        {
            return None;
        }
        let Op::Place(i) = *recipe.steps.get(self.cursor)? else {
            return None;
        };
        let item = &p.furni[i];
        let (club, sent, prompt, can_change) = match &self.task {
            Task::Place(t) => (
                t.is_club(),
                t.sent(),
                t.prompt(),
                t.can_switch() && t.helper_ready(),
            ),
            Task::Idle if self.skippable => (
                self.choices.item(i, &cart.items).is_club(),
                false,
                false,
                true,
            ),
            _ => return None,
        };
        let forced = cart.forced.contains(&item.class_name);
        let (at, z) = match &self.task {
            Task::Place(t) => t.target(),
            _ => {
                let base = if placement::floor_first(&item.class_name) {
                    self.floor_base
                } else {
                    self.base
                };
                let loc = &item.location;
                (
                    (
                        self.origin.x.checked_add(loc.x)?,
                        self.origin.y.checked_add(loc.y)?,
                    )
                        .into(),
                    base + loc.z,
                )
            }
        };
        let blocked = !self.retired.is_empty()
            && self.retired.contains(&(at, item.class_name.clone(), !club));
        let alternative =
            if can_change && !forced && !blocked && self.recovery != Recovery::Ambiguous {
                match (policy, club) {
                    (Source::PreferClub, true) => Some(Decision::Inventory),
                    (Source::PreferOwned, false) => Some(Decision::Club),
                    _ => None,
                }
            } else {
                None
            };
        Some(Problem {
            index: i,
            club,
            alternative,
            sent,
            prompt,
            at,
            z,
            ordinary: self.recovery == Recovery::Normal
                && !item.is_trigger()
                && !matches!(&self.task, Task::Place(t) if t.needs_review()),
            can_skip: self.can_skip() || self.recovery != Recovery::Normal,
        })
    }

    pub fn switched(&self) -> bool {
        self.choices.switched
    }

    pub fn remember_choice(&mut self) -> &mut bool {
        &mut self.choices.remember
    }

    pub fn automatic(&self, issue: Problem) -> Option<Decision> {
        let (club, action) = self.choices.saved?;
        if !issue.ordinary || self.choices.attempted == Some(self.cursor) || club != issue.club {
            return None;
        }
        match action {
            Decision::Retry => Some(action),
            Decision::Skip if issue.can_skip => Some(action),
            _ if issue.alternative == Some(action) => Some(action),
            _ => None,
        }
    }

    pub fn decide(
        &mut self,
        issue: Problem,
        action: Decision,
        p: &Preset,
        recipe: &Recipe,
        cart: &Cart,
    ) {
        if self.paused.is_none()
            || !matches!(recipe.steps.get(self.cursor), Some(Op::Place(i)) if *i == issue.index)
        {
            return;
        }
        if issue.ordinary {
            self.choices.saved = self.choices.remember.then_some((issue.club, action));
            self.choices.attempted = Some(self.cursor);
        }
        match action {
            Decision::Retry => self.retry(),
            Decision::Skip if issue.can_skip => {
                if self.recovery == Recovery::Normal {
                    self.skip(p, recipe);
                } else {
                    self.accept_warning(p, recipe);
                }
            }
            Decision::Inventory | Decision::Club if issue.alternative == Some(action) => {
                let code = &p.furni[issue.index].class_name;
                let result = self
                    .alternate(action, code, recipe, cart)
                    .and_then(|supply| {
                        match &mut self.task {
                            Task::Place(t) => t.switch(&supply, Clock.open_for())?,
                            Task::Idle => self.choices.replacement = Some((issue.index, supply)),
                            _ => return Err("The placement changed. Recheck the room.".into()),
                        }
                        Ok(())
                    });
                match result {
                    Ok(()) => {
                        self.choices.switched = true;
                        self.paused = None;
                        self.recovery = Recovery::Normal;
                    }
                    Err(reason) => {
                        self.choices.saved = None;
                        self.choices.remember = false;
                        self.paused = Some(reason);
                    }
                }
            }
            _ => {}
        }
    }

    fn alternate(
        &self,
        action: Decision,
        code: &str,
        recipe: &Recipe,
        cart: &Cart,
    ) -> Result<Supply, String> {
        if cart.forced.contains(code) {
            return Err("This furniture must come from inventory.".into());
        }
        if action == Decision::Club {
            return crate::club::lendable(code)
                .map(Supply::Club)
                .ok_or_else(|| "Builders' Club cannot lend this type in this room.".into());
        }
        // Never take an ID reserved by a later item or the stack tile.
        if !Inventory.is_loaded(Belongings::Furni) {
            return Err("Inventory is loading. Try Use inventory again.".into());
        }
        let mut reserved = BTreeSet::new();
        let mut grouped = 0;
        for supply in recipe.steps[self.cursor + 1..]
            .iter()
            .filter_map(|op| match op {
                Op::Place(i) => Some(&cart.items[*i]),
                _ => None,
            })
            .chain(cart.spare.iter())
        {
            match supply {
                Supply::Owned(f) if f.class.code == code => {
                    reserved.insert(f.id);
                }
                Supply::ByKind(c) if c.code == code => grouped += 1,
                _ => {}
            }
        }
        let free =
            |f: &OwnedFurni| !reserved.contains(&f.id) && !f.class.on_wall && f.class.code == code;
        if grouped == 0 || Inventory.count(code) as usize > grouped + reserved.len() {
            if let Some(f) = supply::find_owned(code).filter(free) {
                return Ok(Supply::Owned(f));
            }
            if !supply::large_inventory(&Inventory.kinds())
                && let Some(f) = Inventory.furni().into_iter().find(free)
            {
                return Ok(Supply::Owned(f));
            }
        }
        Err("No spare copy in inventory. Add another copy or choose a different action.".into())
    }
}
