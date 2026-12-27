//! Discover single-item Builders Club loans from the current hotel.
//! The SDK's Shop.ask_pages/ask_offers always query NORMAL. The separate
//! warehouse uses the same CatalogIndex/CatalogPage events with BUILDERS_CLUB.
//! Public offer hints only locate pages. This module never purchases
//! anything and does not suppress any native catalog or membership dialogs.
use plugins::prelude::{Clock, Duration, Incoming, Outgoing, PacketIn};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
mod cache;
mod lookup;
mod pages;
use lookup::Lookup;
use pages::{Bytes, warehouse_pages};

const WAREHOUSE: &str = "BUILDERS_CLUB";
const WAIT: Duration = Duration::from_secs(6);
const REPEAT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Offer {
    pub page_id: i32,
    pub offer_id: i32,
    pub extra: String,
    pub class: String,
}

// Only non-rental, single, unlimited floor products enter the cache.
// Keep the type and label so a later paste can request a different item.
#[derive(serde::Serialize, serde::Deserialize)]
struct Product {
    type_id: i32,
    offer_id: i32,
    label: String,
    extra: String,
    free: bool,
}

impl Product {
    fn match_offer(
        &self,
        page_id: i32,
        wanted: &BTreeSet<String>,
        lookup: &Lookup,
    ) -> Option<Offer> {
        if self.type_id <= 0 || self.offer_id <= 0 || self.extra.len() + 23 > (16 << 10) {
            return None;
        }
        let class = match lookup.by_type.get(&self.type_id) {
            Some(&(code, hint)) if self.free || self.offer_id == hint => code,
            None if self.free && !lookup.mapped.contains(self.label.as_str()) => {
                self.label.as_str()
            }
            _ => return None,
        };
        wanted.contains(class).then(|| Offer {
            page_id,
            offer_id: self.offer_id,
            class: class.into(),
            extra: self.extra.clone(),
        })
    }
}

#[derive(Default)]
enum Scan {
    #[default]
    Idle,
    Start,
    Cached(Duration),
    Index(Duration),
    Next,
    Page(i32, Duration),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Club {
    scan: Scan,
    cache: cache::Cache,
    lookup: Lookup,
    wanted: BTreeSet<String>,
    offers: BTreeMap<String, Offer>,
    pages: VecDeque<i32>,
    total: usize,
    cached_pages: usize,
    skipped: usize,
    limit: Option<i32>,
    count: Option<i32>,
    reusable_until: Option<Duration>,
}

impl Club {
    pub fn begin(&mut self, mut wanted: BTreeSet<String>) {
        self.cancel();
        self.forget_usage();
        if !wanted.is_empty() {
            self.lookup = Lookup::for_classes(&wanted);
            self.cache
                .take_matches(&mut wanted, &mut self.offers, &self.lookup);
            self.wanted = wanted;
            self.scan = Scan::Start;
        }
    }

    pub fn cache_status(&mut self) -> String {
        self.cache.status()
    }

    pub fn invalidate(&mut self) {
        self.cancel();
        self.forget_usage();
        self.cache.clear();
    }

    pub fn forget_usage(&mut self) {
        self.count = None;
        self.reusable_until = None;
    }

    // Only the same prepared save can use this fast path. Explicit refresh,
    // edited saves, unknown offers and an expired allowance use begin().
    pub fn reuse(&mut self, wanted: &BTreeSet<String>) -> bool {
        if self
            .reusable_until
            .is_none_or(|end| Clock.open_for() >= end)
            || (self.limit.is_some() && self.count.is_none())
        {
            return false;
        }
        let mut missing = wanted.clone();
        let mut matches = BTreeMap::new();
        self.cache
            .take_matches(&mut missing, &mut matches, &Lookup::for_classes(wanted));
        if missing.is_empty() {
            self.offers = matches;
        }
        missing.is_empty()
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

    pub fn cancel(&mut self) {
        self.cache.save();
        self.lookup = Lookup::default();
        self.pages.clear();
        self.wanted.clear();
        self.offers.clear();
        self.total = 0;
        self.cached_pages = 0;
        self.skipped = 0;
        self.scan = Scan::Idle;
    }

    // A timeout on a later page shouldn't discard verified BC offers.
    // Don't cache misses or mark a partial scan reusable.
    pub fn keep_matches(&mut self) {
        let matches = std::mem::take(&mut self.offers);
        self.cancel();
        self.offers = matches;
        self.reusable_until = None;
    }

    pub fn offer(&self, code: &str) -> Option<&Offer> {
        self.offers.get(code)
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

    pub fn status(&self) -> String {
        match &self.scan {
            Scan::Start | Scan::Cached(_) if self.wanted.is_empty() => {
                "Using saved BC pages. Checking your allowance...".into()
            }
            Scan::Start | Scan::Index(_) => "Checking Builders' Club...".into(),
            Scan::Failed(error) => error.clone(),
            Scan::Idle | Scan::Next if self.total == self.cached_pages => {
                "Using saved BC offers.".into()
            }
            _ => format!(
                "BC page {} of {}. Found {} of {} items{}.",
                self.total - self.cached_pages - self.pages.len(),
                self.total - self.cached_pages,
                self.offers.len(),
                self.offers.len() + self.wanted.len(),
                if self.skipped > 0 {
                    format!(", {} pages skipped", self.skipped)
                } else {
                    String::new()
                }
            ),
        }
    }

    /// Called once per plugin tick. Only one page at a time is outstanding.
    pub fn step(&mut self, now: Duration) -> Result<bool, String> {
        match &self.scan {
            Scan::Idle => return Ok(true),
            Scan::Start => {
                Outgoing::BuildersClubQueryFurniCount.send(());
                if self.wanted.is_empty() {
                    self.scan = Scan::Cached(now + Duration::from_secs(2));
                } else {
                    self.scan = Scan::Index(now + WAIT);
                    Outgoing::GetCatalogIndex.send(WAREHOUSE);
                }
            }
            Scan::Cached(deadline) if self.count.is_some() || now >= *deadline => {
                self.reusable_until = Some(now + REPEAT);
                self.scan = Scan::Idle;
                return Ok(true);
            }
            Scan::Index(deadline) if now >= *deadline => {
                return Err(
                    "Builders Club catalog did not respond. Retry or use inventory.".into(),
                );
            }
            Scan::Next => {
                if self.wanted.is_empty() || self.pages.is_empty() {
                    if self.total == 0 {
                        return Err("Builders' Club returned no warehouse pages.".into());
                    }
                    self.cache
                        .finish(&self.wanted, self.pages.is_empty() && self.skipped == 0);
                    self.reusable_until = Some(now + REPEAT);
                    self.scan = Scan::Idle;
                    return Ok(true);
                }
                let id = self.pages[0];
                self.scan = Scan::Page(id, now + WAIT);
                Outgoing::GetCatalogPage.send((id, -1_i32, WAREHOUSE));
            }
            Scan::Page(id, deadline) if now >= *deadline => {
                if self.pages.len() <= 1 || self.skipped >= 2 {
                    return Err(format!(
                        "Builders' Club page {id} timed out. Refresh to try again."
                    ));
                }
                self.skip_page();
            }
            Scan::Failed(why) => return Err(why.clone()),
            _ => {}
        }
        Ok(false)
    }

    fn skip_page(&mut self) {
        self.skipped += 1;
        self.pages.pop_front();
        self.scan = Scan::Next;
    }

    pub fn receive(&mut self, packet: &PacketIn) {
        match packet.name {
            // The publication applies to both shops. It has no list of
            // changed warehouse offers. Never interrupt a running scan.
            Incoming::CatalogPublished => self.cache.published(),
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
            Incoming::CatalogIndex if matches!(self.scan, Scan::Index(_)) => {
                // Index type is the final field. Ignore the ordinary shop.
                if !packet.body.ends_with(WAREHOUSE.as_bytes()) {
                    return;
                }
                if let Some(pages) = warehouse_pages(&packet.body, &self.lookup.hints) {
                    self.total = pages.len();
                    self.pages = pages
                        .into_iter()
                        .filter(|id| !self.cache.checked(*id))
                        .collect();
                    self.cached_pages = self.total - self.pages.len();
                    self.scan = Scan::Next;
                } else {
                    self.scan = Scan::Failed("Cannot read the Builders Club catalog index.".into())
                }
            }
            Incoming::CatalogPage => {
                let Scan::Page(page, _) = self.scan else {
                    return;
                };
                let mut body = Bytes(&packet.body);
                if body.int() != Some(page) || body.text() != Some(WAREHOUSE) {
                    return;
                }
                let Some(products) = body.products() else {
                    if self.pages.len() > 1 {
                        self.skip_page();
                    } else {
                        self.scan = Scan::Failed(format!("Cannot read Builders Club page {page}."));
                    }
                    return;
                };
                for product in &products {
                    if let Some(offer) = product.match_offer(page, &self.wanted, &self.lookup) {
                        self.wanted.remove(&offer.class);
                        self.offers.insert(offer.class.clone(), offer);
                    }
                }
                self.cache.page(page, products);
                self.pages.pop_front();
                self.scan = Scan::Next;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
