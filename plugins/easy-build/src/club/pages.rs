//! Read the warehouse index and single-item offers without allocating a shop model.
use super::{BTreeSet, Product, VecDeque, WAREHOUSE};

// Catalog pages can be large. Borrow strings and skip unused document data
// instead of materializing a shop model inside the plugin's Wasm budget.
pub(super) struct Bytes<'a>(pub(super) &'a [u8]);

impl<'a> Bytes<'a> {
    fn cut(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    pub(super) fn int(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.cut(4)?.try_into().ok()?))
    }
    fn flag(&mut self) -> Option<bool> {
        Some(self.cut(1)?[0] != 0)
    }
    pub(super) fn text(&mut self) -> Option<&'a str> {
        let n = u16::from_be_bytes(self.cut(2)?.try_into().ok()?) as usize;
        std::str::from_utf8(self.cut(n)?).ok()
    }
    fn count(&mut self, minimum: usize) -> Option<usize> {
        let n = usize::try_from(self.int()?).ok()?;
        (n <= self.0.len() / minimum).then_some(n)
    }
    fn node(&mut self, depth: u32, hints: &BTreeSet<i32>, pages: &mut [Vec<i32>; 4]) -> Option<()> {
        if depth > 64 {
            return None;
        }
        let visible = self.flag()?;
        self.int()?; // icon
        let id = self.int()?;
        self.text()?; // page code
        self.text()?; // displayed title
        let offers = self.count(4)?;
        let mut relevant = false;
        for _ in 0..offers {
            relevant |= hints.contains(&self.int()?);
        }
        let children = self.count(21)?;
        // The native warehouse searches visible pages first, including
        // hidden listings for a requested product. A leaf without offer IDs
        // can still supply products in its page response.
        if id > 0 {
            match (relevant, visible) {
                (true, true) => pages[0].push(id),
                (true, false) => pages[1].push(id),
                (_, true) if offers > 0 => pages[2].push(id),
                (_, true) if children == 0 => pages[3].push(id),
                _ => {}
            }
        }
        for _ in 0..children {
            self.node(depth + 1, hints, pages)?
        }
        Some(())
    }
    fn strings(&mut self) -> Option<()> {
        for _ in 0..self.count(2)? {
            self.text()?;
        }
        Some(())
    }
    pub(super) fn products(&mut self) -> Option<Vec<Product>> {
        self.text()?; // page layout
        self.strings()?; // images
        self.strings()?; // captions
        let mut found = Vec::new();
        for _ in 0..self.count(36)? {
            let offer_id = self.int()?;
            let label = self.text()?;
            let rent = self.flag()?;
            let credits = self.int()?;
            let points = self.int()?;
            self.int()?; // points currency
            let silver = self.int()?;
            self.flag()?; // giftable
            let count = self.count(5)?;
            let mut floor = None;
            let mut products = 0;
            for _ in 0..count {
                let kind = self.text()?;
                if kind == "b" {
                    self.text()?;
                    continue;
                }
                let type_id = self.int()?;
                let extra = self.text()?;
                let amount = self.int()?;
                let limited = self.flag()?;
                if limited {
                    self.cut(8)?;
                }
                products += 1;
                if kind == "s" && type_id > 0 && amount == 1 && !limited {
                    floor = Some((type_id, extra));
                }
            }
            self.int()?; // club level
            self.cut(2)?; // bundle allowed, reserved
            self.text()?; // preview
            let Some((type_id, extra)) = floor else {
                continue;
            };
            if products != 1 || offer_id <= 0 || rent || extra.len() + 23 > (16 << 10) {
                continue;
            }
            // Some BC listings also carry normal shop prices. Accept those
            // only when BOTH the BC offer and the floor type agree. The
            // only outgoing operation is BuildersClubPlaceRoomItem.
            let free = credits == 0 && points == 0 && silver == 0;
            found.push(Product {
                type_id,
                offer_id,
                label: label.into(),
                extra: extra.into(),
                free,
            });
        }
        self.int()?; // eagerly selected offer
        self.flag()?; // season currency
        // Optional front-page promotional links are irrelevant to borrowing.
        Some(found)
    }
}

pub(super) fn warehouse_pages(body: &[u8], hints: &BTreeSet<i32>) -> Option<VecDeque<i32>> {
    let mut r = Bytes(body);
    let mut pages = Default::default();
    r.node(0, hints, &mut pages)?;
    r.flag()?;
    if r.text() != Some(WAREHOUSE) || !r.0.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    Some(
        pages
            .into_iter()
            .flatten()
            .filter(|id| seen.insert(*id))
            .collect(),
    )
}
