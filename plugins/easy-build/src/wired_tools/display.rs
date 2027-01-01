//! Furniture anchors track the live pose. Cache height estimates and only
//! repaint changed endpoints when the visible set of connections changes.
use super::*;
use crate::{markers, mover::selection_paint};

// Rustbbo keeps the first 500 marks per plugin. Make later links reachable.
const PAGE: usize = 500;

#[derive(Default)]
pub(super) struct Sizes {
    classes: BTreeMap<FurniId, (String, f32)>,
    heights: BTreeMap<String, f32>,
}

impl Sizes {
    pub fn remember(&mut self, f: &Furni) {
        if self
            .classes
            .get(&f.id)
            .is_some_and(|(code, _)| *code == f.class.code)
        {
            return;
        }
        let w = f32::from(f.class.width.max(1));
        let l = f32::from(f.class.length.max(1));
        self.classes
            .insert(f.id, (f.class.code.clone(), (w + l) * 0.25));
    }

    pub fn remove(&mut self, id: FurniId) {
        self.classes.remove(&id);
    }

    fn middle(&mut self, id: FurniId) -> f32 {
        if !self.classes.contains_key(&id)
            && let Some(f) = Furniture.with_id(id)
        {
            self.remember(&f);
        }
        let Some((code, footprint)) = self.classes.get(&id) else {
            return 0.5;
        };
        // The native anchor already includes the live Z coordinate. From the
        // sprite top, add half the projected footprint and half the model height.
        let height = match self.heights.get(code) {
            Some(&height) => height,
            None => {
                let height = Furniture
                    .shape(code)
                    .map(|s| s.height)
                    .filter(|h| h.is_finite() && *h >= 0.0)
                    .unwrap_or_default();
                self.heights.insert(code.clone(), height);
                height
            }
        };
        footprint + height * 0.5
    }

    fn offset(&mut self, from: FurniId, to: FurniId) -> f32 {
        let a = self.middle(from);
        let b = self.middle(to);
        // moved() shifts BOTH ends. Fit the midpoint to the pair, with a
        // margin that keeps the line inside the shorter piece.
        ((a + b) * 0.5).min(a.min(b) * 1.5)
    }
}

#[derive(Clone, Copy)]
struct Edge {
    from: FurniId,
    to: FurniId,
    color: Color,
}

impl Cache {
    fn connections(
        &self,
        switches: Switches,
        focus: Option<FurniId>,
    ) -> impl Iterator<Item = Edge> + '_ {
        // A hover should look up one box even after a full room scan.
        let one = focus
            .filter(|f| !f.on_wall && (switches.selection || switches.variable))
            .and_then(|f| self.saved.get_key_value(&f.number));
        let sources = self
            .saved
            .iter()
            .take(if switches.all { self.saved.len() } else { 0 });
        let forward = one
            .into_iter()
            .chain(sources)
            .flat_map(move |(&id, links)| {
                let from = id.into();
                let variables = self
                    .owners(&links.variables)
                    .filter(move |_| switches.all || switches.variable)
                    .map(move |id| Edge {
                        from,
                        to: id.into(),
                        color: VARIABLE,
                    });
                let selection = links
                    .selected
                    .iter()
                    .filter(move |_| switches.all || switches.selection)
                    .map(move |&to| Edge {
                        from,
                        to,
                        color: SELECTION,
                    });
                variables.chain(selection)
            });
        let reverse = focus
            .filter(|_| switches.reverse)
            .into_iter()
            .flat_map(move |from| {
                self.reverse
                    .get(&from)
                    .into_iter()
                    .flatten()
                    .map(move |&id| Edge {
                        from,
                        to: id.into(),
                        color: REVERSE,
                    })
            });
        let mut seen = BTreeSet::new();
        forward.chain(reverse).filter(move |edge| {
            let (a, b) = (edge.from, edge.to);
            a != b && seen.insert((a.min(b), a.max(b)))
        })
    }
}

#[derive(Default)]
pub(super) struct Display {
    page: usize,
    more: bool,
    visible: Vec<(Edge, f32)>,
    painted: BTreeMap<FurniId, Color>,
    // Rustbbo keeps bare layers after individual clean calls.
    bare: usize,
    last: Option<(Switches, Option<FurniId>, bool)>,
}

impl Display {
    pub fn clear(&mut self) {
        if !self.painted.is_empty() {
            // Only the WIRED tab owns this paint. Release it before another
            // tool creates ghosts or restores its own selection.
            Scenery.clean_all();
        }
        *self = Self::default();
    }

    pub fn first_page(&mut self) {
        self.page = 0;
        self.last = None;
    }

    pub fn controls(&mut self, ui: &mut Ui) {
        if self.page != 0 || self.more {
            ui.row(|ui| {
                if self.page != 0 && ui.link("Previous links").clicked() {
                    self.page -= 1;
                    self.last = None;
                }
                ui.text(format!("Connections · page {}", self.page + 1))
                    .small();
                if self.more && ui.link("Next links").clicked() {
                    self.page += 1;
                    self.last = None;
                }
            });
        }
    }

    fn refresh(
        &mut self,
        cache: &mut Cache,
        switches: Switches,
        focus: Option<FurniId>,
        highlight: bool,
    ) {
        if self.last.is_some_and(|(_, old, _)| old != focus) {
            self.page = 0;
        }
        self.last = Some((switches, focus, highlight));
        cache.changed = false;
        self.visible = if !switches.all && focus.is_none() {
            Vec::new()
        } else {
            cache
                .connections(switches, focus)
                .skip(self.page * PAGE)
                .take(PAGE + 1)
                .map(|edge| (edge, 0.))
                .collect()
        };
        if self.visible.is_empty() && self.page > 0 {
            self.page = 0;
            return self.refresh(cache, switches, focus, highlight);
        }
        self.more = self.visible.len() > PAGE;
        self.visible.truncate(PAGE);
        let mut next = BTreeMap::new();
        for (edge, offset) in &mut self.visible {
            *offset = cache.sizes.offset(edge.from, edge.to);
            if highlight {
                next.entry(edge.from).or_insert(edge.color);
                next.entry(edge.to).or_insert(edge.color);
            }
        }
        self.highlight(next);
    }

    fn highlight(&mut self, next: BTreeMap<FurniId, Color>) {
        let removed = self.painted.keys().filter(|id| !next.contains_key(id));
        self.bare += removed.clone().count();
        if !self.painted.is_empty()
            && (next.is_empty() || self.bare + next.len() > crate::mover::PAINT_LIMIT)
        {
            Scenery.clean_all();
            self.painted.clear();
            self.bare = 0;
        } else {
            for id in removed {
                Things::OneFurni(*id).clean();
            }
        }
        for (&id, &color) in &next {
            if self.painted.get(&id) != Some(&color) {
                Things::OneFurni(id).paint(&selection_paint(color));
            }
        }
        self.painted = next;
    }

    pub fn draw(
        &mut self,
        over: &mut Overlay,
        cache: &mut Cache,
        switches: Switches,
        focus: Option<FurniId>,
        highlight: bool,
    ) {
        if cache.changed || self.last != Some((switches, focus, highlight)) {
            self.refresh(cache, switches, focus, highlight);
        }
        if self.visible.is_empty() {
            return;
        }
        let pixels = markers::pixel_unit().unsigned_abs() as f32;
        for (edge, offset) in &self.visible {
            over.furni(edge.from)
                .line_to(edge.to)
                .color(edge.color)
                .width(2)
                .moved(0, (pixels * offset).round() as i32);
        }
    }
}
