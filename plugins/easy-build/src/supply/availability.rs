//! Move and Paste share source policy. Callers own the screens and timers.
use super::*;

impl Stock {
    pub fn inventory(
        &mut self,
        source: Source,
        since: Duration,
        now: Duration,
    ) -> Result<Option<Vec<OwnedFurni>>, &'static str> {
        if source == Source::Club {
            return Ok(Some(Vec::new()));
        }
        if Inventory.is_loaded(Belongings::Furni) {
            // Decoding every copy of every class can exhaust one Wasm
            // invocation before Rust gets a chance to filter the list.
            // Keep individual reservations for small inventories. For large
            // ones, count by class and resolve IDs one drop at a time.
            let kinds = Inventory.kinds();
            if large_inventory(&kinds) {
                let mut counts = BTreeMap::<String, OwnedKind>::new();
                for k in kinds {
                    if !k.class.on_wall
                        && (self.needed.contains_key(&k.class.code)
                            || placement::stack_size(&k.class.code).is_some())
                    {
                        counts
                            .entry(k.class.code.clone())
                            .and_modify(|v| v.count = v.count.saturating_add(k.count))
                            .or_insert(k);
                    }
                }
                self.grouped = Some(counts);
                return Ok(Some(Vec::new()));
            }
            return Ok(Some(Inventory.furni()));
        }
        if now.saturating_sub(since) >= Duration::from_secs(30) {
            return Err("Inventory did not load.");
        }
        Ok(None)
    }

    // A changed type can arrive between the count and allocation. Recheck
    // that type only, so a repeated notification cannot inflate the count.
    pub fn recount(&mut self, f: &OwnedFurni) -> bool {
        let Some(kinds) = &mut self.grouped else {
            return false;
        };
        let code = &f.class.code;
        if !f.class.on_wall
            && (self.needed.contains_key(code) || placement::stack_size(code).is_some())
        {
            kinds.insert(
                code.clone(),
                OwnedKind {
                    class: f.class.clone(),
                    count: Inventory.count(code),
                },
            );
        }
        true
    }

    pub(super) fn quantity(&self, code: &str) -> usize {
        match &self.grouped {
            Some(kinds) => kinds.get(code).map_or(0, |k| k.count as usize),
            None => self.owned.get(code).map_or(0, Vec::len),
        }
    }

    /// Return true when the eligibility and allowance checks need more ticks.
    pub fn begin_club(&self, options: Options, club: &mut Club, reuse: bool) -> bool {
        options.source != Source::Owned && club.begin(self.wanted_with_tools(options), reuse)
    }
}
