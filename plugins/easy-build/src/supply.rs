use crate::{
    club::Club,
    placement::{self, Placement},
    preset::{Location, Place, Preset},
};
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

mod availability;

pub const SOURCES: [&str; 4] = [
    "Inventory only",
    "Prefer inventory",
    "Prefer Builders' Club",
    "Builders' Club only",
];
pub const AUTO: &str = "Automatic";
pub const SPARE: &str = "Drop a spare";
pub const EXISTING: &str = "Use a stack tile in the room";
pub const NATURAL: &str = "Don't use a stack tile";
pub const HELPERS: [&str; 4] = [AUTO, SPARE, EXISTING, NATURAL];

pub fn stacking_label(helper: &str) -> &'static str {
    match helper {
        AUTO => AUTO,
        "Natural stacking" | NATURAL => NATURAL,
        "Choose in room" | EXISTING => EXISTING,
        _ => SPARE,
    }
}
pub const DEFAULT_STACK: &str = "tile_stackmagic4x4";
pub const SIZES: [(&str, &str); 6] = [
    ("1 × 1", "tile_stackmagic"),
    ("1 × 2", "tile_stackmagic1"),
    ("2 × 2", "tile_stackmagic2"),
    ("4 × 4", "tile_stackmagic4x4"),
    ("6 × 6", "tile_stackmagic6x6"),
    ("8 × 8", "tile_stackmagic8x8"),
];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Owned,
    PreferOwned,
    #[default]
    PreferClub,
    Club,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub source: Source,
    pub stack: Option<&'static str>,
    pub drop_spare: bool,
}

impl Source {
    pub fn parse(source: &str) -> Self {
        match SOURCES.iter().position(|v| *v == source) {
            Some(0) => Source::Owned,
            Some(1) => Source::PreferOwned,
            Some(2) => Source::PreferClub,
            Some(3) => Source::Club,
            _ => Self::default(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Owned => SOURCES[0],
            Self::PreferOwned => SOURCES[1],
            Self::PreferClub => SOURCES[2],
            Self::Club => SOURCES[3],
        }
    }

    pub fn picker(ui: &mut Ui, setting: &mut String) {
        ui.pick_text("Furniture source", setting, &SOURCES.map(String::from));
    }
}

pub fn stack_code(size: &str) -> &'static str {
    SIZES
        .iter()
        .find(|(s, _)| *s == size)
        .map_or(DEFAULT_STACK, |v| v.1)
}

impl Options {
    pub fn from_settings(source: &str, helper: &str, size: &str) -> Self {
        let source = Source::parse(source);
        let code = stack_code(size);
        let helper = stacking_label(helper);
        let drop_spare = matches!(helper, SPARE | AUTO);
        Self {
            source,
            stack: (helper != NATURAL).then_some(code),
            drop_spare,
        }
    }
    pub fn spare(self) -> Option<&'static str> {
        self.stack.filter(|_| self.drop_spare)
    }
    pub fn stack_label(self) -> &'static str {
        SIZES
            .iter()
            .find(|v| Some(v.1) == self.stack)
            .map_or("", |v| v.0)
    }
}

#[derive(Clone)]
pub enum Supply {
    Owned(OwnedFurni),
    // Only for layout items. Automatic tools always need a concrete ID.
    ByKind(FurniClass),
    Club(std::rc::Rc<FurniClass>),
}

// This selects how the inventory is read. It never limits the paste.
pub(crate) fn large_inventory(kinds: &[OwnedKind]) -> bool {
    kinds.iter().map(|k| u64::from(k.count)).sum::<u64>() > 4096
}

pub(crate) fn still_owned(code: &str, id: i32) -> bool {
    Inventory.is_loaded(Belongings::Furni)
        && (find_owned(code).is_some_and(|f| f.id == id)
            || (!large_inventory(&Inventory.kinds())
                && Inventory
                    .furni()
                    .iter()
                    .any(|f| f.id == id && !f.class.on_wall && f.class.code == code)))
}

pub(crate) fn find_owned(code: &str) -> Option<OwnedFurni> {
    Inventory
        .find(code)
        .filter(|f| !f.class.on_wall && f.class.code == code)
}

impl Supply {
    pub fn is_club(&self) -> bool {
        matches!(self, Self::Club(_))
    }

    fn owned_class(&self) -> Option<&FurniClass> {
        match self {
            Self::Owned(f) => Some(&f.class),
            Self::ByKind(class) => Some(class),
            Self::Club(_) => None,
        }
    }

    pub fn start(
        &self,
        item: &Place,
        origin: Tile,
        base: f32,
        helper: Option<&Furni>,
    ) -> Result<Placement, String> {
        match self {
            Self::ByKind(class) => {
                let owned = find_owned(&class.code)
                    .ok_or_else(|| format!("Missing {}. Refresh inventory.", class.code))?;
                Placement::new(item, &owned, origin, base, helper)
            }
            Self::Owned(owned) => Placement::new(item, owned, origin, base, helper),
            Self::Club(class) => Placement::builder(item, class, origin, base, helper),
        }
    }
}

#[derive(Default)]
pub struct Stock {
    grouped: Option<BTreeMap<String, OwnedKind>>,
    owned: BTreeMap<String, Vec<OwnedFurni>>,
    pub forced: BTreeSet<String>,
    pub needed: BTreeMap<String, usize>,
}

impl Stock {
    pub fn count(p: &Preset, options: Options) -> Self {
        let mut s = Self::default();
        for f in &p.furni {
            *s.needed.entry(f.class_name.clone()).or_default() += 1;
        }
        if let Some(code) = options.spare() {
            *s.needed.entry(code.into()).or_default() += 1
        }
        s
    }
    pub fn add(&mut self, items: Vec<OwnedFurni>) {
        let mut seen = BTreeSet::new();
        for f in items {
            if !f.class.on_wall
                && (self.needed.contains_key(&f.class.code)
                    || placement::stack_size(&f.class.code).is_some())
                && seen.insert(f.id)
            {
                self.owned.entry(f.class.code.clone()).or_default().push(f)
            }
        }
    }
    pub fn arrived(&mut self, f: &OwnedFurni) {
        if self.needed.is_empty()
            || f.class.on_wall
            || (!self.needed.contains_key(&f.class.code)
                && placement::stack_size(&f.class.code).is_none())
        {
            return;
        }
        let items = self.owned.entry(f.class.code.clone()).or_default();
        if !items.iter().any(|v| v.id == f.id) {
            items.push(f.clone());
        }
    }

    pub fn gone(&mut self, f: &OwnedFurni) {
        if let Some(items) = self.owned.get_mut(&f.class.code) {
            items.retain(|v| v.id != f.id);
        }
    }

    // Only the unallocated stack tiles are useful after planning the layout.
    pub fn tools(&self, cart: &Cart) -> BTreeMap<i32, OwnedFurni> {
        let mut tiles: BTreeMap<_, _> = SIZES
            .iter()
            .filter_map(|(_, code)| self.owned.get(*code))
            .flatten()
            .map(|f| (f.id, f.clone()))
            .collect();
        // Layout quantities have already been deducted. Keep a concrete
        // spare only when there is an extra copy after those reservations.
        if self.grouped.is_some() {
            for (_, code) in SIZES {
                if self.quantity(code) > 0
                    && let Some(f) = find_owned(code)
                {
                    tiles.insert(f.id, f);
                }
            }
        }
        if let Some(Supply::Owned(f)) = &cart.spare {
            tiles.insert(f.id, f.clone());
        }
        tiles
    }

    pub fn wanted(&self, source: Source) -> BTreeSet<String> {
        self.needed
            .iter()
            .filter(|(code, _)| !self.forced.contains(*code))
            .filter(|(code, n)| match source {
                Source::Owned => false,
                Source::PreferOwned => self.quantity(code) < **n,
                Source::PreferClub | Source::Club => true,
            })
            .map(|(code, _)| code.clone())
            .collect()
    }
    pub fn wanted_with_tools(&self, options: Options) -> BTreeSet<String> {
        let mut wanted = self.wanted(options.source);
        if let Some(code) = options.spare()
            && self.forced.contains(code)
            && matches!(options.source, Source::Club | Source::PreferClub)
        {
            wanted.insert(code.to_owned());
        }
        // Check optional tool sizes only when we already need BC. They do
        // not reserve any slots or count as missing furniture.
        if !wanted.is_empty()
            && let Some(max) = options.spare()
        {
            wanted.extend(crate::stacker::sizes(max).map(String::from));
        }
        wanted
    }

    pub fn forced_shortages(&self, options: Options) -> Vec<String> {
        // Enforce the full layout quantity before considering loans or a partial paste.
        // A temporary spare is separate, even when its class is also in the preset.
        let mut missing = Vec::new();
        for code in &self.forced {
            let count = self
                .needed
                .get(code)
                .copied()
                .unwrap_or(0)
                .saturating_sub(usize::from(options.spare() == Some(code.as_str())));
            let have = self.quantity(code);
            if have < count {
                missing.push(format!("{code} · {have} / {count}"));
            }
        }
        missing
    }

    // A shortage leaves the stock intact so the user can preview a subset
    // without another inventory lookup or BC check.
    pub fn allocate(&mut self, p: &Preset, options: Options, club: &Club) -> Result<Cart, String> {
        // Reserve scarce Club capacity for items with no inventory fallback.
        let mut cart = Cart::default();
        if matches!(options.source, Source::Club | Source::PreferClub) {
            cart.forced.clone_from(&self.forced);
            cart.missing = self.forced_shortages(options);
        }
        if !cart.missing.is_empty() {
            cart.forced_missing = true;
            return Ok(cart);
        }
        let mut loans_by_class = BTreeMap::new();
        let mut optional = Vec::new();
        let mut capacity = if options.source == Source::Owned {
            0
        } else {
            club.remaining().unwrap_or(usize::MAX)
        };
        let mut shortages = BTreeMap::new();
        // A temporary helper must not consume the last loan at the expense
        // of a piece of the layout. Inventory fallbacks still come last.
        let spare = options.spare();
        let regular = self
            .needed
            .iter()
            .filter(|(code, _)| Some(code.as_str()) != spare);
        let helper = spare.and_then(|code| self.needed.get_key_value(code));
        for (code, &number) in regular.chain(helper) {
            let pinned = if cart.forced.contains(code) {
                number - usize::from(spare == Some(code.as_str()))
            } else {
                0
            };
            let held = if options.source == Source::Club {
                pinned
            } else {
                self.quantity(code)
            };
            let short = number.saturating_sub(held);
            let available = options.source != Source::Owned && club.class(code).is_some();
            let bc = if available { short.min(capacity) } else { 0 };
            capacity -= bc;
            if short > bc {
                if available {
                    cart.capacity_shortage += short - bc;
                }
                let count = short - bc;
                let missing = count - usize::from(spare == Some(code.as_str()));
                if missing > 0 {
                    shortages.insert(code.as_str(), missing);
                }
                if options.spare() == Some(code.as_str()) {
                    cart.spare_missing = true;
                    let size = options.stack_label();
                    cart.missing.push(if count == 1 {
                        format!("{size} stack tile")
                    } else {
                        format!("{count} stack tiles ({size})")
                    });
                } else {
                    cart.missing.push(format!("{count} × {code}"));
                }
            }
            if available {
                loans_by_class.insert(code.clone(), bc);
                if options.source == Source::PreferClub {
                    optional.push((code, number - short - pinned))
                }
            }
        }
        if !cart.missing.is_empty() {
            // Keep the first available copies in file order. IDs distinguish
            // identical pieces selected by different WIRED boxes.
            for f in p.furni.iter().rev() {
                if let Some(n) = shortages.get_mut(f.class_name.as_str())
                    && *n > 0
                {
                    cart.unavailable.insert(f.id);
                    *n -= 1;
                }
            }
            return Ok(cart);
        }
        for (code, want) in optional {
            let extra = want.min(capacity);
            capacity -= extra;
            *loans_by_class.get_mut(code).unwrap() += extra;
        }
        let mut pick = |code: &str, tool: bool| -> Result<Supply, String> {
            if (tool || !cart.forced.contains(code))
                && (options.source != Source::PreferOwned || self.quantity(code) == 0)
                && let Some(n) = loans_by_class.get_mut(code)
                && *n > 0
            {
                *n -= 1;
                cart.club_count += 1;
                return Ok(Supply::Club(
                    club.class(code)
                        .ok_or("Club item is no longer available.")?
                        .clone(),
                ));
            }
            cart.own_count += 1;
            if let Some(kinds) = &mut self.grouped {
                let kind = kinds
                    .get_mut(code)
                    .filter(|k| k.count > 0)
                    .ok_or_else(|| format!("Missing {code}. Refresh inventory."))?;
                kind.count -= 1;
                return if tool {
                    find_owned(code)
                        .map(Supply::Owned)
                        .ok_or_else(|| format!("Missing {code}. Refresh inventory."))
                } else {
                    Ok(Supply::ByKind(kind.class.clone()))
                };
            }
            self.owned
                .get_mut(code)
                .and_then(|v| v.pop())
                .map(Supply::Owned)
                .ok_or_else(|| format!("Missing {code}. Refresh inventory."))
        };
        for item in &p.furni {
            let src = pick(&item.class_name, false)?;
            let class = match &src {
                Supply::Owned(f) => &f.class,
                Supply::ByKind(c) => c,
                Supply::Club(c) => c.as_ref(),
            };
            cart.sizes.push((
                i32::from(class.width.max(1)),
                i32::from(class.length.max(1)),
            ));
            cart.items.push(src);
        }
        if let Some(code) = options.spare() {
            cart.spare = Some(pick(code, true)?);
        }
        cart.footprint(p);
        Ok(cart)
    }
}

#[derive(Default)]
pub struct Cart {
    pub forced: BTreeSet<String>,
    pub forced_missing: bool,
    pub items: Vec<Supply>,
    /// Unrotated dimensions in preset order for temporary snapshot positions.
    pub sizes: Vec<(i32, i32)>,
    pub own_count: usize,
    pub club_count: usize,
    pub capacity_shortage: usize,
    pub width: i32,
    pub height: i32,
    pub anchors: BTreeSet<Tile>,
    pub extra_floor: BTreeSet<Tile>,
    pub spare: Option<Supply>,
    pub missing: Vec<String>,
    pub unavailable: BTreeSet<i32>,
    pub spare_missing: bool,
}

impl Cart {
    pub fn footprint(&mut self, p: &Preset) {
        self.width = 0;
        self.height = 0;
        self.anchors.clear();
        self.extra_floor.clear();
        for (item, &size) in p.furni.iter().zip(&self.sizes) {
            let (w, h) = placement::oriented(size, item.rotation);
            let Location { x, y, .. } = item.location;
            self.width = self.width.max(x + w);
            self.height = self.height.max(y + h);
            self.anchors.insert((x, y).into());
            for dx in 0..w {
                for dy in 0..h {
                    if dx + dy > 0 {
                        self.extra_floor.insert((x + dx, y + dy).into());
                    }
                }
            }
        }
    }

    /// A spare reserved by the checker won't be used on a direct landing.
    /// Give that BC slot back to the requested piece before showing the cart.
    pub fn release_unused_loan(&mut self, club: &Club) {
        if !matches!(self.spare, Some(Supply::Club(_))) {
            return;
        }
        self.spare = None;
        self.club_count -= 1;
        if club.remaining().is_some_and(|n| n <= self.club_count) {
            return;
        }
        for item in &mut self.items {
            if let Some(class) = item.owned_class()
                && !self.forced.contains(&class.code)
                && let Some(lent) = club.class(&class.code)
            {
                *item = Supply::Club(lent.clone());
                self.club_count += 1;
                self.own_count -= 1;
                break;
            }
        }
    }

    /// Temporary stack tiles are returned after the operation.
    pub fn permanent_loans(&self) -> usize {
        self.club_count - usize::from(matches!(self.spare, Some(Supply::Club(_))))
    }

    pub fn replace_spare(&mut self, spare: Supply) {
        let had_inventory = matches!(self.spare, Some(Supply::Owned(_)));
        self.club_count = self.permanent_loans() + usize::from(matches!(spare, Supply::Club(_)));
        self.own_count = self.own_count - usize::from(had_inventory)
            + usize::from(matches!(spare, Supply::Owned(_)));
        self.spare = Some(spare);
    }
}

pub fn helper_item(code: &str) -> Result<Place, String> {
    placement::stack_size(code).ok_or("Unknown stack tile size.")?;
    Ok(Place {
        id: 0,
        class_name: code.into(),
        name: code.into(),
        rotation: 0,
        state: None,
        location: Location { x: 0, y: 0, z: 0.0 },
    })
}
