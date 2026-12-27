//! Per-hotel warehouse pages. Save only eligible single floor products.
//! Match against the current type table on read, just like live pages.
use super::{Lookup, Offer, Product};
use plugins::prelude::{Clock, Hotel, Storage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BYTES: usize = 768 * 1024;

#[derive(Deserialize)]
struct Legacy {
    checked: i64,
    offer: Option<Offer>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    pages: BTreeMap<i32, Vec<Product>>,
    missing: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Cache {
    hotel: Option<String>,
    published: BTreeSet<String>,
    saved: Saved,
    legacy: BTreeMap<String, Legacy>,
    dirty: bool,
    failed: bool,
}

fn fresh(now: i64, checked: i64, ttl: i64) -> bool {
    (0..ttl).contains(&now.saturating_sub(checked))
}

impl Cache {
    // Do not open files or request pages just because a catalog was published.
    pub(super) fn published(&mut self) {
        if let Some(name) = Hotel.name() {
            self.published.insert(format!("{name:?}"));
        }
    }

    fn open(&mut self) {
        let hotel = Hotel.name().map(|name| format!("{name:?}"));
        if self.hotel != hotel {
            self.save();
            *self = Self {
                hotel,
                published: std::mem::take(&mut self.published),
                ..Default::default()
            };
            if let Some(name) = &self.hotel {
                self.saved = crate::reader::read_file(&format!("bc-v2-{name}.cache"))
                    .filter(|data| data.len() <= MAX_BYTES)
                    .and_then(|data| postcard::from_bytes(&data).ok())
                    .unwrap_or_default();
                // Read v1 matches during the upgrade, but don't treat a
                // handful of old offers as a complete warehouse page.
                self.legacy = crate::reader::read_file(&format!("bc-v1-{name}.cache"))
                    .filter(|data| data.len() <= 128 * 1024)
                    .and_then(|data| serde_json::from_slice(&data).ok())
                    .unwrap_or_default();
            }
        }
        if self.saved.pages.is_empty()
            && self.saved.missing.is_empty()
            && self.legacy.is_empty()
            && let Some(name) = &self.hotel
        {
            self.published.remove(name);
        }
        let now = Clock.seconds();
        self.legacy.retain(|code, e| {
            fresh(now, e.checked, 6 * 3600)
                && e.offer.as_ref().is_some_and(|o| {
                    &o.class == code
                        && o.page_id > 0
                        && o.offer_id > 0
                        && o.extra.len() + 23 <= (16 << 10)
                        && !self.saved.pages.contains_key(&o.page_id)
                })
        });
    }

    pub(super) fn take_matches(
        &mut self,
        wanted: &mut BTreeSet<String>,
        offers: &mut BTreeMap<String, Offer>,
        lookup: &Lookup,
    ) {
        self.open();
        for (&page, products) in &self.saved.pages {
            if page <= 0 {
                continue;
            }
            if wanted.is_empty() {
                break;
            }
            for product in products {
                if let Some(offer) = product.match_offer(page, wanted, lookup) {
                    wanted.remove(&offer.class);
                    offers.insert(offer.class.clone(), offer);
                }
            }
        }
        wanted.retain(|code| {
            if self.saved.missing.contains(code) {
                return false;
            }
            if let Some(offer) = self.legacy.get(code).and_then(|e| e.offer.as_ref()) {
                offers.insert(code.clone(), offer.clone());
                return false;
            }
            true
        });
    }

    pub(super) fn checked(&self, id: i32) -> bool {
        self.saved.pages.contains_key(&id)
    }

    pub(super) fn page(&mut self, id: i32, products: Vec<Product>) {
        self.saved.pages.insert(id, products);
        self.dirty = true;
    }

    pub(super) fn finish(&mut self, missing: &BTreeSet<String>, complete: bool) {
        if complete && !missing.is_empty() {
            for code in missing {
                if self.saved.missing.len() >= 2048 {
                    break;
                }
                self.saved.missing.insert(code.clone());
            }
            self.dirty = true;
        }
        self.save();
    }

    pub(super) fn save(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(name) = &self.hotel else {
            return;
        };
        self.failed = !postcard::to_allocvec(&self.saved).is_ok_and(|bytes| {
            bytes.len() <= MAX_BYTES && Storage.write_bytes(format!("bc-v2-{name}.cache"), &bytes)
        });
    }

    pub(super) fn status(&mut self) -> String {
        self.open();
        let pages = self.saved.pages.len();
        let mut message = if self.failed || self.hotel.is_none() {
            format!("{pages} BC pages in memory only. Check plugin storage.")
        } else if pages == 0 {
            "BC pages are saved as you use them.".into()
        } else {
            format!("{pages} BC pages saved for this hotel.")
        };
        if self
            .hotel
            .as_ref()
            .is_some_and(|name| self.published.contains(name))
        {
            message
                .push_str(" A catalog update was announced. Refresh if BC items look out of date.");
        }
        message
    }

    pub(super) fn clear(&mut self) {
        self.open();
        self.saved = Saved::default();
        self.legacy.clear();
        self.dirty = false;
        self.failed = false;
        if let Some(name) = &self.hotel {
            self.published.remove(name);
            Storage.delete(format!("bc-v2-{name}.cache"));
            Storage.delete(format!("bc-v1-{name}.cache"));
        }
    }
}
