//! Select targets and sample a pattern independently. No room edits here.
use super::{editing::Menu, *};
use crate::preset::{Details, Location, Place, Preset};
use plugins::ui::SlotTouch;

struct Piece {
    id: FurniId,
    code: String,
    name: String,
    tile: Tile,
    height: f32,
    color: Option<Color>,
    direction: Direction,
    state: i32,
}
impl Piece {
    fn sample(f: &Furni) -> Result<Self, &'static str> {
        let tile = f
            .tile
            .filter(|_| !f.id.on_wall)
            .ok_or("Choose floor furniture.")?;
        if !allowed(&f.class.code) {
            return Err("Only ordinary floor furniture can be in a pattern.");
        }
        Ok(Self {
            id: f.id,
            code: f.class.code.clone(),
            name: crate::labels::name(f).to_owned(),
            tile,
            height: f.height,
            color: f.color(),
            direction: f.direction,
            state: f.state,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Pick {
    #[default]
    Off,
    Type,
    Targets,
    Pattern,
    Area {
        pattern: bool,
        start: Option<Tile>,
    },
}
impl plugins::ui::Choice for Pick {
    const OPTIONS: &'static [Self] = &[
        Self::Targets,
        Self::Area {
            pattern: false,
            start: None,
        },
    ];

    fn label(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            Self::Targets => "Items",
            Self::Area { pattern: false, .. } => "Area",
            _ => "Off",
        })
    }
}
#[derive(Default)]
pub(super) struct Draft {
    initialized: bool,
    whole: bool,
    targets: Selection,
    bounds: Option<Area>,
    source: String,
    pieces: Vec<Piece>,
    force_original_state: bool,
    picking: Pick,
    preview_requested: bool,
    single: bool,
    note: String,
}

impl Draft {
    pub(super) fn picking(&self) -> bool {
        self.picking != Pick::Off
    }
    pub(super) fn remove_item(&mut self, id: FurniId) {
        self.targets.remove(&id);
        self.pieces.retain(|p| p.id != id);
    }
    pub(super) fn stop(&mut self) -> bool {
        self.single = false;
        std::mem::take(&mut self.picking) != Pick::Off
    }
    fn matches(&self, f: &Furni) -> bool {
        (self.source.is_empty() || f.class.code.eq_ignore_ascii_case(&self.source))
            && !self.pieces.iter().any(|p| p.id == f.id)
    }
    // Both pick modes describe the same layout. Empty border tiles, pick
    // order and the direction of the original must not shift the pattern.
    fn sort_pattern(&mut self) {
        self.pieces.sort_by(|a, b| {
            (a.tile.y, a.tile.x)
                .cmp(&(b.tile.y, b.tile.x))
                .then(a.height.total_cmp(&b.height))
                .then(a.id.cmp(&b.id))
        });
    }
    fn origin(&self) -> Option<(Tile, f32)> {
        let first = self.pieces.first()?;
        let mut origin = first.tile;
        let mut base = first.height;
        for piece in &self.pieces[1..] {
            origin.x = origin.x.min(piece.tile.x);
            origin.y = origin.y.min(piece.tile.y);
            base = base.min(piece.height);
        }
        Some((origin, base))
    }
    fn pick_area(&mut self, area: Area, pattern: bool) -> Result<(), &'static str> {
        let items: Vec<_> = Furniture
            .all()
            .into_iter()
            .filter(|f| !f.id.on_wall && f.tile.is_some_and(|t| area.contains(t)))
            .collect();
        if items.is_empty() {
            return Err("No floor items here. Pick another area.");
        }
        if pattern {
            if items.len() > 100 {
                return Err("Select up to 100 pieces for the pattern.");
            }
            self.pieces = items.iter().map(Piece::sample).collect::<Result<_, _>>()?;
            self.sort_pattern();
        } else {
            self.whole = false;
            self.bounds = Some(area);
            self.targets = items.into_iter().map(|f| (f.id, f)).collect();
        }
        Ok(())
    }
    fn click(&mut self, target: &Target, under: Option<Tile>) -> Result<(), &'static str> {
        self.note.clear();
        if let Pick::Area { pattern, start } = self.picking {
            let t = Area::corner(target, under).ok_or("Click a floor tile.")?;
            if let Some(start) = start {
                self.picking = Pick::Area {
                    pattern,
                    start: None,
                };
                self.pick_area(Area::between(start, t), pattern)?;
                self.stop();
            } else {
                self.picking = Pick::Area {
                    pattern,
                    start: Some(t),
                };
            }
            return Ok(());
        }
        let Target::Furni(f) = target else {
            return Err("Click a floor item.");
        };
        if f.id.on_wall || f.tile.is_none() {
            return Err("Click a floor item.");
        }
        match self.picking {
            Pick::Type => {
                self.source = f.class.code.clone();
                self.stop();
            }
            Pick::Targets => {
                self.whole = false;
                self.bounds = None;
                if self.targets.remove(&f.id).is_none() {
                    self.targets.insert(f.id, f.clone());
                }
            }
            Pick::Pattern => {
                if let Some(i) = self.pieces.iter().position(|p| p.id == f.id) {
                    self.pieces.remove(i);
                } else {
                    if self.pieces.len() >= 100 {
                        return Err("Select up to 100 pieces for the pattern.");
                    }
                    self.pieces.push(Piece::sample(f)?);
                    self.sort_pattern();
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn start(&mut self, mode: Pick) {
        self.note.clear();
        self.single = false;
        self.picking = mode;
        if matches!(mode, Pick::Targets | Pick::Area { pattern: false, .. }) {
            self.whole = false;
            if matches!(mode, Pick::Area { .. }) {
                self.targets.clear();
                self.bounds = None;
            }
        }
        if matches!(mode, Pick::Area { pattern: true, .. }) {
            self.pieces.clear();
        }
    }
    fn hint(&self) -> Option<&'static str> {
        if self.single {
            return Some("Click one example to preview the replacement.");
        }
        Some(match self.picking {
            Pick::Targets => "Click originals to add or remove them.",
            Pick::Pattern => "Click pieces to add or remove them.",
            Pick::Type => "Click the type to replace.",
            Pick::Area {
                start: None,
                pattern: false,
            } => "Click the first corner of the target area.",
            Pick::Area {
                start: None,
                pattern: true,
            } => "Click the first corner of the pattern.",
            Pick::Area { start: Some(_), .. } => "Click the opposite corner.",
            Pick::Off => return None,
        })
    }
    fn slots(&mut self, ui: &mut Ui, details: &Details) {
        let Some((origin, z)) = self.origin() else {
            return;
        };
        let mut remove = None;
        let width = self
            .pieces
            .iter()
            .map(|p| p.tile.x - origin.x + 1)
            .max()
            .unwrap_or(1);
        let height = self
            .pieces
            .iter()
            .map(|p| p.tile.y - origin.y + 1)
            .max()
            .unwrap_or(1);
        let grid = (1..=6).contains(&width)
            && width * height <= 100
            && self.pieces.windows(2).all(|p| p[0].tile != p[1].tile);
        let cols = if grid { width as usize } else { 6 };
        let cells = if grid {
            (width * height) as usize
        } else {
            self.pieces.len()
        };
        let mut index = 0;
        ui.list((cells.div_ceil(cols) as u32 * 52).min(156), |ui| {
            ui.grid(cols as u32, |ui| {
                for i in 0..cells {
                    let Some(p) = self.pieces.get(index) else {
                        break;
                    };
                    let dx = p.tile.x - origin.x;
                    let dy = p.tile.y - origin.y;
                    if grid && (dx + dy * width) as usize != i {
                        ui.slot(200 + i as u32).tip("Empty tile");
                        continue;
                    }
                    let tip = format!(
                        "{}   X {:+}  Y {:+}  Z {:+.2}   Rot {}{}{}   Right-click to remove",
                        p.name,
                        dx,
                        dy,
                        p.height - z,
                        p.direction as u8,
                        crate::details::usable_state(p.state, details.get(&p.id.number))
                            .map(|s| format!("   State {s}"))
                            .unwrap_or_default(),
                        p.color
                            .map(|c| format!("   #{:06X}", c.number()))
                            .unwrap_or_default()
                    );
                    let touch = ui
                        .slot(index as u32 + 1)
                        .furni(&p.code)
                        .label(index + 1)
                        .active(dx == 0 && dy == 0)
                        .tip(tip)
                        .touched();
                    if matches!(touch, Some(SlotTouch::ClickedRight)) {
                        remove = Some(index);
                    }
                    index += 1;
                }
            });
        });
        if let Some(i) = remove {
            self.pieces.remove(i);
        } else {
            ui.text(format!(
                "{width} × {height}   ·   Anchor ({}, {})   ·   {} per original",
                origin.x,
                origin.y,
                self.pieces.len()
            ))
            .small();
        }
    }
}

fn allowed(code: &str) -> bool {
    !code.is_empty()
        && crate::preset::Kind::from_code(code).is_none()
        && placement::stack_size(code).is_none()
}

impl Mover {
    pub(crate) fn wants_replace(&self) -> bool {
        self.edit.menu == Menu::Replace
    }
    pub(crate) fn stop_replace_pick(&mut self) -> bool {
        self.edit.draft.stop()
    }
    pub(crate) fn leave_replace(&mut self) {
        self.clear_visuals();
        self.edit.menu = Menu::Closed;
        self.edit.draft.stop();
        self.edit.draft.initialized = false;
        self.edit.draft.whole = false;
        self.edit.draft.bounds = None;
        self.edit.draft.targets.clear();
        self.mode = Mode::Ready;
    }
    pub(crate) fn hold_replace_preview(&mut self) {
        self.clear_visuals();
        self.edit.draft.stop();
        self.mode = Mode::Idle;
        self.seen = Some(Clock.open_for());
    }
    pub(crate) fn replacement_expired(&self) -> bool {
        self.seen
            .is_none_or(|last| Clock.open_for().saturating_sub(last) > Duration::from_secs(2))
    }
    pub(super) fn mark_targets(&mut self) {
        let d = &self.edit.draft;
        // Pattern pieces are samples, independent from the originals. Only
        // read the room on a pick or a scope change, never on every redraw.
        let mut next = BTreeMap::new();
        if d.whole {
            if !d.source.is_empty() {
                for f in Furniture
                    .all()
                    .into_iter()
                    .filter(|f| !f.id.on_wall && f.tile.is_some() && d.matches(f))
                    .take(HIGHLIGHT_LIMIT.saturating_sub(d.pieces.len()))
                {
                    next.insert(f.id, SELECTED);
                }
            }
        } else {
            for (&id, _) in d
                .targets
                .iter()
                .filter(|(_, f)| d.matches(f))
                .take(HIGHLIGHT_LIMIT.saturating_sub(d.pieces.len()))
            {
                next.insert(id, SELECTED);
            }
        }
        for piece in d.pieces.iter().take(HIGHLIGHT_LIMIT) {
            next.entry(piece.id).or_insert(PATTERN);
        }
        self.highlight(next);
    }
    pub(super) fn replace_click(&mut self, target: &Target, under: Option<Tile>) -> bool {
        let d = &mut self.edit.draft;
        if d.picking == Pick::Off {
            return false;
        }
        if let Err(why) = d.click(target, under) {
            d.note = why.into();
        } else if d.single {
            d.single = false;
            d.stop();
            d.preview_requested = true;
        }
        self.mark_targets();
        true
    }
    pub(super) fn replace_draw(&self, over: &mut Overlay) {
        let d = &self.edit.draft;
        if let Some(hint) = d.hint() {
            over.corner(Corner::TopLeft)
                .text(hint)
                .background(Color::rgb(20, 83, 103));
        }
        if let Pick::Area {
            start: Some(start), ..
        } = d.picking
        {
            let end = Pointer.tile().unwrap_or(start);
            Area::between(start, end).draw(over);
        } else if let Some(area) = d.bounds
            && !d.whole
        {
            area.draw_with_limit(over, 0);
        }
    }
    pub(crate) fn replace_view(&mut self, ui: &mut Ui) {
        let Some(info) = Room.info().filter(RoomInfo::can_build) else {
            self.reset();
            ui.text("Enter a room where you can build.");
            return;
        };
        if self.room.is_some_and(|id| id != info.id) {
            self.reset();
        }
        if self.mode.preview() {
            self.edit_selection(false);
        }
        let opening = self.mode == Mode::Idle || !self.edit.draft.initialized;
        self.room = Some(info.id);
        self.seen = Some(Clock.open_for());
        self.mode = Mode::Items;
        self.quick = false;
        self.edit.menu = Menu::Replace;
        self.edit.height.stop();
        self.classes.pick = None;
        let d = &mut self.edit.draft;
        if !d.initialized {
            d.targets = self.selected.clone();
            d.force_original_state = true;
            if !d.targets.is_empty() {
                d.pieces.clear();
                d.source.clear();
                d.start(Pick::Pattern);
                d.single = true;
            }
            d.whole = false;
            d.initialized = true;
            d.note.clear();
        }
        let mut refresh = opening;
        let pieces_before = d.pieces.len();
        ui.grid(2, |ui| {
            let current = match d.picking {
                Pick::Area { pattern: false, .. } => Pick::Area {
                    pattern: false,
                    start: None,
                },
                Pick::Targets => Pick::Targets,
                _ => Pick::Off,
            };
            let mut mode = current;
            if ui
                .radio("Replace in", &mut mode)
                .tip("Click the selected mode again to stop picking.")
                .changed()
            {
                if mode == current {
                    d.stop();
                    d.note.clear();
                } else {
                    d.start(mode);
                }
                refresh = true;
            }
            if ui.toggle("Whole room", &mut d.whole).changed() {
                d.stop();
                d.note.clear();
                refresh = true;
            }
        });
        if !d.whole {
            let count = d.targets.values().filter(|f| d.matches(f)).count();
            ui.row(|ui| {
                if let Some(b) = d.bounds {
                    ui.text(format!(
                        "{} × {} area   ·   {} matched",
                        b.max.x - b.min.x + 1,
                        b.max.y - b.min.y + 1,
                        count
                    ))
                    .small();
                } else {
                    ui.text(format!("{} selected", crate::count(count, "item")))
                        .small();
                }
                if !d.targets.is_empty() && ui.link("Clear selection").clicked() {
                    d.targets.clear();
                    d.bounds = None;
                    d.stop();
                    d.note.clear();
                    refresh = true;
                }
            });
        }
        ui.row(|ui| {
            let slot = ui.slot(0).active(d.picking == Pick::Type);
            let slot = if d.source.is_empty() {
                slot
            } else {
                slot.furni(&d.source)
            };
            let tapped = matches!(
                slot.tip("Sample the original type").touched(),
                Some(SlotTouch::Clicked)
            );
            if ui.button("Pick original type").clicked() || tapped {
                d.start(Pick::Type);
            }
            if !d.source.is_empty() && ui.link("Clear type").clicked() {
                d.source.clear();
                d.note.clear();
                refresh = true;
            }
        });
        if !d.source.is_empty() {
            ui.text(crate::labels::named(&d.source))
                .small()
                .tip(&d.source);
        } else if d.whole {
            ui.text("Pick a type for whole-room replacement.").small();
        }
        ui.title("Replace with");
        if d.single {
            ui.text("Click one example in the room to preview. For a pattern, choose below.")
                .bold();
        }
        ui.row(|ui| {
            if ui
                .button("Pick items")
                .tip("Click pieces in any order. Keep their offsets, rotation and color.")
                .clicked()
            {
                d.start(Pick::Pattern);
            }
            if ui
                .button("Pick area")
                .tip("Copy the pieces between two corners. Empty borders are ignored.")
                .clicked()
            {
                d.start(Pick::Area {
                    pattern: true,
                    start: None,
                });
            }
            if !d.pieces.is_empty() && ui.link("Clear pattern").clicked() {
                d.pieces.clear();
                d.stop();
                d.note.clear();
            }
        });
        ui.toggle("Force original state", &mut d.force_original_state)
            .tip("On uses the original state. Off uses the sample's state. Protected items keep their default state.");
        if !d.single
            && let Some(hint) = d.hint()
        {
            ui.row(|ui| {
                ui.text(hint).small().bold();
                if ui
                    .link(if matches!(d.picking, Pick::Area { .. } | Pick::Type) {
                        "Cancel"
                    } else {
                        "Done"
                    })
                    .clicked()
                {
                    d.stop();
                }
            });
        }
        if !d.pieces.is_empty() {
            d.slots(ui, &self.details);
        }
        if !d.note.is_empty() {
            ui.text(&d.note).small();
        }
        let preview = !d.single && ui.button("Preview replacements").clicked();
        if refresh || pieces_before != d.pieces.len() {
            self.mark_targets();
        }
        if preview {
            if matches!(self.edit.draft.picking, Pick::Area { .. } | Pick::Type) {
                self.edit.draft.note = "Finish the current pick first.".into();
                return;
            }
            self.edit.draft.stop();
            self.edit.draft.preview_requested = true;
        }
    }
    pub(crate) fn take_replacement(&mut self) -> Option<Replacement> {
        if !std::mem::take(&mut self.edit.draft.preview_requested) {
            return None;
        }
        self.edit.draft.note.clear();
        match self.replacement() {
            Ok(job) => Some(job),
            Err(why) => {
                self.edit.draft.note = why;
                None
            }
        }
    }
    pub(super) fn replacement(&self) -> Result<Replacement, String> {
        let details = &self.details;
        let d = &self.edit.draft;
        let code = d.source.trim();
        let whole = d.whole;
        if whole && code.is_empty() {
            return Err("Pick the original type for the whole room.".into());
        }
        let live: Selection = Furniture
            .all()
            .into_iter()
            .filter(|f| !f.id.on_wall && f.tile.is_some())
            .map(|f| (f.id, f))
            .collect();
        let scope = if whole { &live } else { &d.targets };
        let originals: Vec<_> = scope.values().filter(|f| d.matches(f)).cloned().collect();
        if originals.is_empty() {
            return Err("No matching originals. Check the type and selection.".into());
        }
        let pieces = &d.pieces;
        if originals.len().saturating_mul(pieces.len()) > 5000 {
            return Err("Choose at most 5000 replacement pieces.".into());
        }
        let (anchor, base) = d.origin().ok_or("Pick replacement items or an area.")?;
        // The sample must accept state changes in either mode. A forced
        // state also needs a readable original.
        let editable: Vec<_> = pieces
            .iter()
            .map(|piece| {
                if live.get(&piece.id).is_some_and(|f| f.state < 0) {
                    return false;
                }
                let detail = details.get(&piece.id.number);
                crate::preset::has_state(piece.state, detail)
                    || (detail.is_none()
                        && d.force_original_state
                        && piece.state == 0
                        && Furniture.states(&piece.code).iter().any(|&s| s > 0))
            })
            .collect();
        let mut p = Preset::default();
        let mut origin = Tile {
            x: i32::MAX,
            y: i32::MAX,
        };
        for f in &originals {
            let now = live
                .get(&f.id)
                .filter(|now| same_except_state(f, now))
                .ok_or("The originals changed. Select them again.")?;
            let original_state = crate::details::live_state(now, details);
            let tile = f.tile.ok_or("Choose floor furniture.")?;
            for (piece, &can_set_state) in pieces.iter().zip(&editable) {
                // The original always occupies the anchor. An offset piece
                // can still fit on bare floor beside it, checked in the preview.
                if piece.tile == anchor && placement::floor_first(&piece.code) {
                    return Err(Replacement::floor_error(&piece.name, tile));
                }
                let x = tile.x + piece.tile.x - anchor.x;
                let y = tile.y + piece.tile.y - anchor.y;
                let z = ((f.height + (piece.height - base)) * 100.).round() / 100.;
                if x < 0 || y < 0 || !(0.0..=80.).contains(&z) {
                    return Err("Part of this pattern is outside the room or Z range.".into());
                }
                origin.x = origin.x.min(x);
                origin.y = origin.y.min(y);
                let id = p.furni.len() as i32 + 1;
                if let Some(c) = piece.color {
                    p.recolorables.push(crate::colors::preset_color(id, c));
                }
                p.furni.push(Place {
                    id,
                    name: format!("{}[{id}]", piece.code),
                    class_name: piece.code.clone(),
                    rotation: piece.direction as u8,
                    state: if !can_set_state {
                        None
                    } else if d.force_original_state {
                        original_state.map(|value| value.to_string())
                    } else {
                        Some(piece.state.to_string())
                    },
                    location: Location { x, y, z },
                });
            }
        }
        for f in &mut p.furni {
            f.location.x -= origin.x;
            f.location.y -= origin.y;
        }
        Ok(Replacement {
            origin,
            room: self.room.ok_or("Room changed.")?,
            bytes: serde_json::to_vec(&p).map_err(|e| e.to_string())?,
            originals,
            picked_early: Default::default(),
            pending_pickup: None,
        })
    }
}
