//! Resolve only the requested floor classes using the connected hotel's furnidata.
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const REPEAT: Duration = Duration::from_secs(60);
const BATCH: usize = 32;

#[derive(Default)]
pub(crate) struct Club {
    pending: BTreeSet<String>,
    available: BTreeMap<String, Rc<FurniClass>>,
    deadline: Option<Duration>,
    limit: Option<i32>,
    count: Option<i32>,
    reusable_until: Option<Duration>,
}

/// Resolve an exact, currently eligible floor class without a catalog scan.
pub(crate) fn lendable(code: &str) -> Option<Rc<FurniClass>> {
    Inventory
        .is_lent(code)
        .then(|| Furniture.class_named(code))
        .flatten()
        .filter(|class| !class.on_wall && class.code == code)
        .map(Rc::new)
}

impl Club {
    // Repeat pastes may reuse recent allowance data. Always recheck the
    // requested classes because the room or lending rights may have changed.
    pub fn begin(&mut self, wanted: BTreeSet<String>, reuse: bool) -> bool {
        self.cancel();
        self.pending = wanted;
        if reuse
            && self
                .reusable_until
                .is_some_and(|end| Clock.open_for() < end)
            && self.count.is_some()
        {
            self.check_batch();
            return !self.pending.is_empty();
        }
        self.forget_usage();
        !self.pending.is_empty()
    }

    fn check_batch(&mut self) {
        for _ in 0..BATCH {
            let Some(code) = self.pending.pop_first() else {
                break;
            };
            // Rustbbo accepts localized names too. Require the exact code
            // from the preset so a name collision cannot reserve another item.
            if let Some(class) = lendable(&code) {
                self.available.insert(code, class);
            }
        }
    }

    pub fn step(&mut self, now: Duration) -> bool {
        self.check_batch();
        // Lending eligibility does not include free slots. Request usage
        // once per check and allow an unknown allowance if the hotel is silent.
        if !self.available.is_empty() && self.count.is_none() && self.deadline.is_none() {
            Outgoing::BuildersClubQueryFurniCount.send(());
            self.deadline = Some(now + Duration::from_secs(2));
        }
        self.pending.is_empty()
            && (self.count.is_some() || self.deadline.is_none_or(|end| now >= end))
    }

    pub fn class(&self, code: &str) -> Option<&Rc<FurniClass>> {
        self.available.get(code)
    }

    pub fn cancel(&mut self) {
        self.pending.clear();
        self.available.clear();
        self.deadline = None;
    }

    pub fn forget_usage(&mut self) {
        self.count = None;
        self.reusable_until = None;
    }

    pub fn start_loans(&mut self, permanent: usize) -> Option<i32> {
        // A stopped or interrupted job must refresh usage on the next paste.
        self.reusable_until = None;
        self.count.map(|n| n.saturating_add(permanent as i32))
    }

    pub fn finished_loans(&mut self, estimate: Option<i32>) {
        // Count broadcasts can arrive before placement acknowledgements.
        // Never charge the same loan twice or count a returned spare.
        self.count = self.count.max(estimate);
        self.reusable_until = Some(Clock.open_for() + REPEAT);
    }

    /// Limit is announced at login. QueryFurniCount only returns usage, so an
    /// installation started mid-session may not know the remaining allowance.
    pub fn remaining(&self) -> Option<usize> {
        let count = self.count?;
        if count < 0 {
            return Some(0);
        }
        Some((self.limit? - count).max(0) as usize)
    }

    pub fn receive(&mut self, packet: &PacketIn) {
        match packet.name {
            Incoming::BuildersClubSubscriptionStatus => {
                if let Some((_, limit, _)) = packet.read::<(i32, i32, i32)>() {
                    self.limit = Some(limit.max(0));
                }
            }
            Incoming::BuildersClubFurniCount => {
                if let Some(count) = packet.read::<i32>() {
                    self.count = Some(count)
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
