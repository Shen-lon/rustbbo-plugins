//! Source preference and reservations for automatic stack tiles.
//! A loan or inventory ID belongs to one item until removal is confirmed.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum StockRequest<'a> {
    Initial(Option<&'a Supply>),
    Switch(FurniId),
    Replace(&'a Furni),
}

// Reading the inventory from Rustbbo can take almost an entire callback.
// During paste, hold it only until the next tick, then keep one tile per size.
#[derive(Default)]
pub(super) struct Scan {
    pub(super) stock: BTreeMap<String, Supply>,
    owned: Vec<OwnedFurni>,
    primary: Option<OwnedFurni>,
    returned: Option<i32>,
}

impl Scan {
    pub(super) fn gone(&mut self, id: i32) {
        self.owned.retain(|f| f.id != id);
        if self.primary.as_ref().is_some_and(|f| f.id == id) {
            self.primary = None;
        }
        self.stock
            .retain(|_, item| !matches!(item, Supply::Owned(tile) if tile.id == id));
    }

    fn filter_owned(&mut self, kit: &Kit) {
        // Consider the cart's spare last so it never overrides a preferred BC offer.
        for f in std::mem::take(&mut self.owned)
            .into_iter()
            .chain(self.primary.take())
        {
            if f.class.on_wall
                || placement::stack_size(&f.class.code).is_none()
                || (kit.reserved.contains(&f.id) && self.returned != Some(f.id))
            {
                continue;
            }
            if kit.options.source != Source::PreferClub || !self.stock.contains_key(&f.class.code) {
                self.stock.insert(f.class.code.clone(), Supply::Owned(f));
            }
        }
    }
}

impl Kit {
    pub fn new(options: Options, club: &Club, layout: &[Supply]) -> Self {
        let mut kit = Self {
            options,
            ..Self::default()
        };
        let Some(max) = options.spare() else {
            return kit;
        };
        let mut loans = 0;
        for item in layout {
            match item {
                Supply::Owned(f) => {
                    kit.reserved.insert(f.id);
                }
                Supply::ByKind(_) => {}
                Supply::Club(_) => loans += 1,
            }
        }
        kit.loans = club.remaining().unwrap_or(usize::MAX).saturating_sub(loans);
        if options.source != Source::Owned && kit.loans > 0 {
            for code in sizes(max) {
                if let Some(offer) = club.offer(code) {
                    kit.offers.insert(code.into(), offer.clone());
                }
            }
        }
        kit
    }

    pub fn limit_loans(&mut self, remaining: Option<usize>, permanent: usize) {
        if let Some(n) = remaining {
            self.loans = self.loans.min(n.saturating_sub(permanent));
        }
    }

    // Both an acknowledged pickup and a disappearance return the same
    // reservation. Only credit it once, even across a manual Retry.
    pub(super) fn forget(&mut self, old: &Furni) {
        let code = &old.class.code;
        if self.tiles.get(code).is_none_or(|f| f.id != old.id) {
            return;
        }
        self.tiles.remove(code);
        if let Some(id) = self.borrowed.remove(code) {
            self.reserved.remove(&id);
        } else if placement::club_id(old.id.number) {
            self.loans = self.loans.saturating_add(1);
        }
    }

    // Choose a source for each size before comparing the fitting sizes.
    // The cart's initial allocation is only a candidate, never an override.
    pub(super) fn stock(&self, request: StockRequest<'_>) -> BTreeMap<String, Supply> {
        let mut scan = self.read_sources(request);
        scan.filter_owned(self);
        scan.stock
    }

    pub fn discard_initial_stock(&mut self) {
        self.initial_stock = None;
    }

    /// Return true while preparation still needs a tick before checking the room.
    pub fn read_initial_stock(&mut self, primary: Option<&Supply>) -> bool {
        if let Some(mut scan) = self.initial_stock.take() {
            let pending = !scan.owned.is_empty() || scan.primary.is_some();
            if pending {
                scan.filter_owned(self);
            }
            self.initial_stock = Some(scan);
            return pending;
        }
        self.initial_stock = Some(self.read_sources(StockRequest::Initial(primary)));
        true
    }

    fn read_sources(&self, request: StockRequest<'_>) -> Scan {
        let (primary, active, replacing) = match request {
            StockRequest::Initial(item) => (item, None, None),
            StockRequest::Switch(id) => (None, Some(id), None),
            StockRequest::Replace(f) => (None, Some(f.id), Some(f)),
        };
        let source = self.options.source;
        let returned = replacing.and_then(|f| self.borrowed.get(&f.class.code));
        let mut stock = BTreeMap::new();
        // A parked BC spare will be returned before the next drop. The
        // actual credit is applied only once its room ID disappears.
        if source != Source::Owned
            && (self.loans > 0
                || replacing.is_some_and(|f| placement::club_id(f.id.number))
                || self.tiles.values().any(|old| {
                    Some(old.id) != active
                        && placement::club_id(old.id.number)
                        && Some(old.class.code.as_str()) != self.options.spare()
                        && Furniture
                            .with_id(old.id)
                            .is_some_and(|f| f.tile == self.home.map(|p| p.0))
                }))
        {
            for (name, offer) in &self.offers {
                // A cached warehouse offer alone says nothing about whether
                // this room can borrow one now. Apply the source preference
                // only after checking the live client's lending rules.
                if Inventory.is_lent(name) {
                    stock.insert(name.clone(), Supply::Club(offer.clone()));
                }
            }
        }
        // Reading Inventory.furni() copies the full inventory across the
        // plugin boundary. Avoid that copy if BC covers every candidate.
        if source == Source::Club
            || (source == Source::PreferClub
                && match request {
                    StockRequest::Replace(f) => stock.contains_key(&f.class.code),
                    _ => self.options.spare().is_some_and(|max| {
                        sizes(max)
                            .all(|code| self.tiles.contains_key(code) || stock.contains_key(code))
                    }),
                })
        {
            return Scan {
                stock,
                ..Scan::default()
            };
        }
        Scan {
            stock,
            owned: if let Some(tiles) = &self.owned_tiles {
                tiles.values().cloned().collect()
            } else if !Inventory.is_loaded(Belongings::Furni) {
                Vec::new()
            } else if self.floor.is_some() || supply::large_inventory(&Inventory.kinds()) {
                // A reload during paste invalidated the tool cache. Do not
                // copy the entire inventory in the middle of a placement.
                supply::SIZES
                    .into_iter()
                    .filter_map(|(_, code)| supply::find_owned(code))
                    .collect()
            } else {
                Inventory.furni()
            },
            primary: match primary {
                Some(Supply::Owned(f))
                    if self
                        .owned_tiles
                        .as_ref()
                        .is_none_or(|tiles| tiles.contains_key(&f.id)) =>
                {
                    Some(f.clone())
                }
                _ => None,
            },
            returned: returned.copied(),
        }
    }

    pub(super) fn account(&mut self, choice: &Choice) {
        match &choice.supply {
            Supply::Club(_) => self.loans = self.loans.saturating_sub(1),
            Supply::ByKind(_) => unreachable!("tool reservations always have IDs"),
            Supply::Owned(f) => {
                if self.options.source == Source::PreferClub {
                    let reason = if self.loans == 0 {
                        "No free BC loan"
                    } else if self.offers.contains_key(choice.code) {
                        "BC stack tile unavailable here"
                    } else {
                        "No verified BC offer"
                    };
                    let (w, h) = choice.size;
                    Chat.notice(format!(
                        "{reason} for the {w} x {h} stack tile. Using inventory."
                    ));
                }
                self.reserved.insert(f.id);
                self.borrowed.insert(choice.code.into(), f.id);
            }
        }
    }
}
