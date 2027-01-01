//! Temporary Has Variable conditions live outside the preset and its ID map.
use super::*;
use crate::{space::Floor, supply::Source};

pub(crate) const CONDITION: &str = "wf_cnd_has_var";
const WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Default)]
pub(super) struct Conditions {
    next: usize,
    pending: Option<Drop>,
    // Room ID -> (original staging tile, owner). Never collect by class alone.
    placed: BTreeMap<FurniId, (Tile, i32)>,
    returning: Option<(FurniId, Duration)>,
}

#[derive(Clone)]
struct Drop {
    loan: crate::placement::Loan,
    at: Tile,
    until: Duration,
    owned: Option<(i32, i32)>, // inventory ID, player ID
    gone: bool,
}

impl Drop {
    fn send(at: Tile, source: Source, now: Duration) -> Option<Self> {
        // All saved items have been placed. Only a remaining copy is eligible.
        // Query this class alone, without reloading the room or inventory.
        let loan = || Inventory.is_lent(CONDITION);
        let owned = || {
            let item = Inventory.find(CONDITION)?;
            let player = Me.about()?.id;
            (!item.class.on_wall && item.class.code == CONDITION && player > 0)
                .then_some((item.id, player))
        };
        let owned = match source {
            Source::Club | Source::PreferClub if loan() => None,
            Source::Club => return None,
            Source::PreferOwned => match owned() {
                Some(item) => Some(item),
                None if loan() => None,
                None => return None,
            },
            _ => Some(owned()?),
        };
        if let Some((id, _)) = owned {
            Inventory.place_at(id, at);
        } else {
            Inventory.place_lent_at(CONDITION, at, FurniLook::default());
        }
        Some(Self {
            at,
            until: now
                + if owned.is_some() {
                    WAIT
                } else {
                    crate::placement::BC_WAIT
                },
            loan: Default::default(),
            owned,
            gone: false,
        })
    }

    fn accepts(&self, f: &Furni) -> bool {
        !f.id.on_wall
            && f.class.code == CONDITION
            && f.tile == Some(self.at)
            && match self.owned {
                None => f.is_lent(),
                Some((_, player)) => !f.is_lent() && f.owner_id == player,
            }
    }
}

impl Conditions {
    pub(super) fn count(&self) -> usize {
        self.placed.len()
    }
    pub(super) fn tracked(&self, id: FurniId) -> bool {
        self.placed.contains_key(&id)
    }
    pub(super) fn matches(&self, f: &Furni) -> bool {
        f.class.code == CONDITION
            && self
                .placed
                .get(&f.id)
                .is_some_and(|&(at, owner)| f.tile == Some(at) && f.owner_id == owner)
    }
}

impl Staging {
    pub fn observe_loan(&mut self, loan: &crate::placement::LoanEvent) {
        if let Some(drop) = &mut self.conditions.pending
            && drop.owned.is_none()
        {
            drop.loan.observe(loan, drop.at, Direction::default());
        }
    }

    pub fn removed(&mut self, f: &Furni) {
        self.changed(f);
        // A temporary condition may already have been returned. Never claim
        // the same room ID again if it is reused by a later placement.
        self.conditions.placed.remove(&f.id);
    }

    pub fn expecting_condition(&self, f: &Furni) -> bool {
        self.conditions
            .pending
            .as_ref()
            .is_some_and(|drop| drop.accepts(f))
    }

    pub fn condition_gone(&mut self, f: &OwnedFurni) {
        if let Some(drop) = &mut self.conditions.pending
            && drop.owned.is_some_and(|(id, _)| id == f.id)
            && f.class.code == CONDITION
            && !f.class.on_wall
        {
            drop.gone = true;
        }
    }

    pub fn skip_condition(&mut self) {
        if self.conditions.pending.take().is_some() {
            self.conditions.next += 1;
        }
    }

    pub fn condition_tile(&self) -> Option<Tile> {
        self.conditions.pending.as_ref().map(|drop| drop.at)
    }

    // One per occupied square, even if dozens of triggers share that square.
    // Retry observes an outstanding request and never sends it twice.
    pub fn prepare_conditions(
        &mut self,
        source: Source,
        now: Duration,
        prior: &BTreeSet<i32>,
        floor: &Floor,
    ) -> Result<bool, String> {
        let total = self.next.min(self.tiles.len());
        if self.conditions.next >= total {
            return Ok(true);
        }
        if let Some(drop) = &self.conditions.pending {
            let at = drop.at;
            let nearby = Furniture.near(at, 0);
            let mut candidates = nearby
                .iter()
                .filter(|f| drop.accepts(f) && !prior.contains(&f.id.number));
            let candidate = candidates.next();
            if candidates.next().is_some() {
                return Err(format!(
                    "Multiple {CONDITION} items at ({}, {}). Check the trigger tile.",
                    at.x, at.y
                ));
            }
            if let Some(f) = candidate
                && (drop.owned.is_none() || drop.gone)
            {
                floor.changed(f);
                self.conditions.placed.insert(f.id, (at, f.owner_id));
                self.conditions.pending = None;
                self.conditions.next += 1;
                self.dirty = true;
            } else if now < drop.loan.deadline(drop.until) {
                return Ok(false);
            } else {
                return Err(format!(
                    "No confirmation for {CONDITION} at ({}, {}). Check the trigger tile and any BC prompt. Retry checks the same drop.",
                    at.x, at.y
                ));
            }
        }
        // A removed trigger can leave a hole in the occupied parking slots.
        while self.conditions.next < total
            && self.parked.len() < self.next
            && !self
                .parked
                .values()
                .any(|(tile, _)| *tile == self.tiles[self.conditions.next])
        {
            self.conditions.next += 1;
        }
        if self.conditions.next < total {
            self.check(true, floor)?;
            let at = self.tiles[self.conditions.next];
            self.conditions.pending = Drop::send(at, source, now);
            if self.conditions.pending.is_some() {
                return Ok(false);
            }
            // No spare is available. Continue the paste without one.
            self.conditions.next = total;
        }
        Ok(true)
    }

    pub fn return_conditions(&mut self, message: &mut String) -> bool {
        let now = Clock.open_for();
        if let Some((id, until)) = self.conditions.returning {
            if Furniture.with_id(id).is_some() {
                if now < until {
                    return true;
                }
                message.push_str(&format!(
                    " Check {CONDITION} #{id}. Pickup was not confirmed."
                ));
            }
            self.conditions.returning = None;
        }
        while let Some((&id, _)) = self.conditions.placed.first_key_value() {
            let live = Furniture.with_id(id);
            let matches = live
                .as_ref()
                .is_some_and(|f| f.id == id && self.conditions.matches(f));
            self.conditions.placed.remove(&id);
            if matches {
                Furniture.pick_up(id);
                self.conditions.returning = Some((id, now + WAIT));
                return true;
            }
            if live.is_some() {
                message.push_str(&format!(" {CONDITION} #{id} changed. Left it in the room."));
            }
        }
        false
    }
}
