//! Personal, local move previews. Originals are only hidden while the preview
//! is active. The real furniture is touched exclusively by a confirmed Run.
mod acquire;
mod array;
mod editing;
mod replace;
pub(crate) use editing::Replacement;
mod axes;
use crate::{club::Club, supply::Options};
use acquire::Pending;
mod classes;
mod execution;
pub(crate) mod inputs;
mod levels;
mod picker;
mod plan;
mod preview;
mod recovery;
mod run;
mod selection;
#[cfg(test)]
mod tests;
mod tray;
mod view;
mod wall_move;

use crate::terrain::Terrain;
use crate::{area::Area, filter::ClassFilter, placement};
use plan::{Offset, Plan};
use plugins::prelude::*;
use run::Run;
use std::collections::BTreeMap;

type Selection = BTreeMap<FurniId, Furni>;
// Separate selection cap for room reads and the 500-mark overlay budget.
const LIMIT: usize = 300;
const CYAN: Color = Color::rgb(73, 226, 243);
const RED: Color = Color::rgb(243, 67, 62);

// Client-only selection paint. Never call Furni::recolor for a pick.
const fn selection_paint(color: Color) -> Paint {
    Paint::new().show().tint(color).outline(color).opacity(90)
}
const SELECTED: Paint = selection_paint(CYAN);
const PATTERN: Paint = selection_paint(Color::rgb(121, 255, 158));

// At 0.01 steps the old and new stack heights must be distinguishable.
fn same_level(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.0051
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Idle,
    // The selection is visible, but normal room clicks pass through.
    Ready,
    Items,
    Type,
    Stack,
    Area(Option<Tile>),
    AreaReady,
    Adjust,
    Aim,
    Helper,
    Axis(usize, Tile, Offset),
}
impl Mode {
    fn preview(self) -> bool {
        matches!(
            self,
            Self::Adjust | Self::Aim | Self::Helper | Self::Axis(..)
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Quick {
    Item,
    Stack,
    Area,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Move,
    Pick,
    Save,
}

pub(crate) enum SaveChoice {
    Selection,
    Room,
}

#[derive(Default)]
pub(crate) struct Mover {
    style: crate::style::Style,
    pub(crate) automatic: bool,
    duplicate: bool,
    sliders: bool,
    quick: bool,
    tools_expanded: bool,
    tray: tray::Tray,
    room: Option<i32>,
    seen: Option<Duration>,
    mode: Mode,
    selected: Selection,
    edit: editing::Editor,
    batch: Option<editing::Batch>,
    candidates: Selection,
    rectangle: Option<Area>,
    tool: Tool,
    classes: classes::Classes,
    offset: Offset,
    edits: [Option<(i32, String)>; 3],
    helper: Option<Furni>,
    plan: Plan,
    revision: u64,
    pub(crate) terrain: Terrain,
    ghosts: BTreeMap<FurniId, (GhostId, Ghost)>,
    paints: BTreeMap<FurniId, Paint>,
    dirty: bool,
    marks: std::cell::OnceCell<Vec<(Tile, Color, u8)>>,
    drag_floor: Option<Vec<Furni>>,
    message: String,
    run: Option<Run>,
    walls: wall_move::Control,
    move_started: Option<Duration>,
    options: Options,
    stack_default: bool,
    pending: Option<Pending>,
    temporary: Option<Furni>,
    kit: crate::stacker::Kit,
    resume_at: usize,
    pickup: Option<(FurniId, Duration)>,
    stopping: bool,
    retain_selection: bool,
}

impl Mover {
    pub fn keep_alive(&mut self) {
        if self.seen.is_some() {
            self.seen = Some(Clock.open_for());
        }
    }

    pub fn set_style(&mut self, style: crate::style::Style) {
        if style != self.style {
            self.style = style;
            if self.mode.preview() && !self.running() {
                self.render();
            }
        }
    }

    fn ghost_limit(&self) -> usize {
        if self.style.paint().is_some() {
            self.style.limit()
        } else {
            0
        }
    }

    pub fn open(&mut self, quick: bool) {
        // Reopening the window must not lose a selection or an active preview.
        if self.running() || self.mode.preview() || !self.candidates.is_empty() {
            return;
        }
        if quick {
            self.quick(Quick::Item);
        } else if self.quick || self.mode == Mode::Idle {
            self.quick = false;
            self.mode = Mode::Ready;
            self.message.clear();
            self.seen = Some(Clock.open_for());
        }
    }

    fn quick(&mut self, kind: Quick) {
        if self.running() {
            return;
        }
        self.reset();
        self.message.clear();
        self.quick = true;
        self.mode = match kind {
            Quick::Item => Mode::Items,
            Quick::Stack => Mode::Stack,
            Quick::Area => Mode::Area(None),
        };
        self.room = Room.info().filter(RoomInfo::can_build).map(|r| r.id);
        self.seen = Some(Clock.open_for());
    }

    fn begin_preview(&mut self) {
        self.drag_floor = None;
        self.classes.pick = None;
        self.offset.stack = self.stack_default;
        self.auto_helper();
        self.mode = Mode::Aim;
    }

    fn aim(&mut self) {
        self.begin_preview();
        self.rebuild();
    }

    pub fn running(&self) -> bool {
        self.batch.is_some()
            || self.walls.running()
            || self.run.is_some()
            || self.pending.is_some()
            || self.pickup.is_some()
    }
    pub fn capturing(&self) -> bool {
        !self.running()
            && self.mode != Mode::Idle
            && (self.mode != Mode::Ready
                || self.edit.menu_active()
                || self.picking_class()
                || self.edit.height.picking())
    }
    pub fn tracking_preview(&self) -> bool {
        self.mode.preview() && !self.running()
    }
    pub fn needs_steps(&self) -> bool {
        if self.running() {
            return !matches!(self.pending, Some(Pending::Manual) if !self.stopping)
                && !self
                    .run
                    .as_ref()
                    .is_some_and(|run| run.pause.is_some() && !run.stop);
        }
        self.tracking_preview()
    }
    pub fn expires_at(&self) -> Option<Duration> {
        if self.running() || self.mode == Mode::Idle {
            return None;
        }
        let picking = if self.wants_replace() {
            self.edit.draft.picking()
        } else {
            self.capturing()
        };
        if self.paints.is_empty() && !picking && !self.edit.height.expanded {
            return None;
        }
        self.seen.map(|seen| seen + Duration::from_secs(2))
    }
    pub fn invalidate(&mut self) {
        if self.mode.preview() || self.drag_floor.is_some() {
            self.drag_floor = None;
            self.dirty = true;
        }
    }
    pub fn heights(&mut self, p: &PacketIn) {
        if !p.is_cancelled() && self.terrain.receive(p) {
            self.invalidate();
        }
    }

    pub fn leave_room(&mut self) {
        self.clear_visuals();
        // The window can stay on Pick up or Save across a room change.
        *self = Self {
            tool: self.tool,
            ..Self::default()
        };
    }
    pub fn halt(&mut self) {
        self.run = None;
        self.reset();
        self.seen = None;
        self.message.clear();
    }
    pub fn leave_window(&mut self) {
        if !self.running() && self.seen.is_some() {
            self.reset();
            self.seen = None;
            self.message.clear();
        }
    }
    fn reset(&mut self) {
        self.duplicate = false;
        self.sliders = false;
        self.tray = Default::default();
        self.quick = false;
        self.revision = self.revision.wrapping_add(1);
        self.clear_visuals();
        self.mode = Mode::Idle;
        self.selected.clear();
        self.batch = None;
        self.walls = Default::default();
        self.move_started = None;
        self.drag_floor = None;
        self.edit = Default::default();
        self.candidates.clear();
        self.rectangle = None;
        self.classes = Default::default();
        self.offset = Offset::default();
        self.edits = Default::default();
        self.helper = None;
        self.pending = None;
        self.temporary = None;
        self.kit = Default::default();
        self.resume_at = 0;
        self.pickup = None;
        self.stopping = false;
        self.retain_selection = false;
        self.plan = Plan::default();
        self.dirty = false;
        self.room = None;
    }
    pub fn cancel(&mut self) {
        if self.batch.is_some() || self.walls.running() {
            self.reset();
            self.message = "Stopped. Completed changes stay in the room.".into();
            return;
        }
        if let Some(run) = &mut self.run {
            run.stop = true;
        } else if self.running() {
            self.stopping = true;
        } else {
            self.reset();
            self.message = if self.tool != Tool::Move {
                "Selection cleared."
            } else {
                "Move cancelled. Nothing changed."
            }
            .into();
        }
    }
    pub fn escape(&mut self) -> bool {
        if self.dismiss_pickup() {
            return true;
        }
        if self.edit.height.stop() {
            self.message.clear();
            return true;
        }
        if !self.capturing() && !self.running() {
            return false;
        }
        self.cancel();
        true
    }

    fn pivot(&self) -> Option<Tile> {
        self.selected
            .values()
            .filter_map(|f| f.tile)
            .min_by_key(|t| (t.x + t.y, t.x))
    }

    fn choose_helper(&mut self, f: &Furni) -> Result<(), String> {
        if self.selected.contains_key(&f.id) {
            return Err("Choose a stack tile outside the selection.".into());
        }
        placement::Helper::new(f)?;
        self.helper = Some(f.clone());
        self.revision = self.revision.wrapping_add(1);
        self.mode = Mode::Adjust;
        self.message.clear();
        self.dirty = true;
        Ok(())
    }

    fn auto_helper(&mut self) {
        if self.helper.is_none() && !self.options.drop_spare && self.offset.stack {
            self.helper = self
                .room_tile(self.options.stack.unwrap_or(crate::supply::DEFAULT_STACK))
                .ok();
        }
    }

    pub fn click(
        &mut self,
        target: &Target,
        under: Option<Tile>,
        filter: &mut ClassFilter,
    ) -> bool {
        if !self.capturing() || matches!(target, Target::Window | Target::Nothing | Target::Wall) {
            return false;
        }
        if self.wants_replace() {
            return self.replace_click(target, under);
        }
        if self.edit.menu_active() {
            return true;
        }
        if !self.mode.preview() && self.edit.height.picking() {
            self.sample_height(target, filter);
            return true;
        }
        if !self.mode.preview() && self.picking_class() {
            self.pick_class(target, filter);
            return true;
        }
        // Wall items have no floor tile, so handle them before resolving a tile.
        if let Target::Furni(f) = target
            && f.id.on_wall
        {
            if self.copying()
                || filter.exclude_walls
                || !matches!(self.mode, Mode::Items | Mode::Type)
            {
                return false;
            }
            self.pick_walls(f, filter);
            return true;
        }
        if self.mode == Mode::Type {
            if let Target::Furni(f) = target
                && !f.id.on_wall
            {
                self.group(
                    Furniture
                        .all()
                        .into_iter()
                        .filter(|other| other.class.code == f.class.code)
                        .collect(),
                    filter,
                );
            } else {
                self.message = "Click a floor item to select its type.".into();
            }
            return true;
        }
        let tile = match target {
            Target::Tile(t) => Some(*t),
            Target::Furni(f) => f.tile,
            _ => under,
        };
        let Some(t) = tile else { return false };
        let selecting = !self.mode.preview();
        match self.mode {
            Mode::Idle | Mode::Ready => return false,
            Mode::Type => return true,
            Mode::Items | Mode::AreaReady => {
                if let Target::Furni(f) = target {
                    if self.mode == Mode::AreaReady {
                        self.mode = Mode::Area(Some(t));
                        self.message.clear();
                        return true;
                    }
                    self.group(vec![f.clone()], filter);
                } else if self.tool != Tool::Move {
                    return false;
                } else if self.selected.len() > LIMIT {
                    self.message = "Filter down to 300 items to move.".into();
                } else if !self.selected.is_empty() && matches!(target, Target::Tile(_)) {
                    self.begin_preview();
                    self.follow(t);
                    self.mode = Mode::Adjust;
                    self.rebuild();
                } else {
                    self.message = "Click an item, or choose Stack to select a tile.".into();
                }
            }
            Mode::Stack => self.group(
                Furniture
                    .all()
                    .into_iter()
                    .filter(|f| f.tile == Some(t))
                    .collect(),
                filter,
            ),
            Mode::Area(None) => {
                self.mode = Mode::Area(Some(t));
                self.message.clear();
            }
            Mode::Area(Some(first)) => {
                self.pick_area(Area::between(first, t), filter);
            }
            Mode::Helper => {
                if let Some(f) = target.furni() {
                    if let Err(why) = self.choose_helper(f) {
                        self.message = why;
                    }
                } else {
                    self.message = "Click a stack tile already in the room.".into();
                }
            }
            Mode::Aim | Mode::Axis(..) => {
                self.follow(under.unwrap_or(t));
                self.mode = Mode::Adjust;
                self.rebuild();
            }
            Mode::Adjust => {
                self.edits = Default::default();
                let point = axes::floor_point(under.unwrap_or(t));
                if let Some(i) = self.axis_at(point) {
                    self.mode = Mode::Axis(i, point, self.offset);
                    self.message.clear();
                } else {
                    self.mode = Mode::Aim;
                    self.follow(t);
                    self.mode = Mode::Adjust;
                    self.rebuild();
                }
            }
        }
        if selecting && self.quick && !self.selected.is_empty() && !self.mode.preview() {
            self.aim();
        }
        true
    }

    fn follow(&mut self, t: Tile) {
        let old = self.offset;
        match self.mode {
            Mode::Aim => {
                if let Some(p) = self.pivot() {
                    self.offset.x = t.x - p.x;
                    self.offset.y = t.y - p.y;
                }
            }
            Mode::Axis(i, start, initial) => {
                let t = axes::floor_point(t);
                let (dx, dy) = (t.x - start.x, t.y - start.y);
                match i {
                    0 => self.offset.x = initial.x + dx,
                    1 => self.offset.y = initial.y + dy,
                    _ => self.offset.cm = (initial.cm - 50 * (dx + dy)).clamp(-8000, 8000),
                }
            }
            _ => {}
        }
        if old != self.offset {
            self.dirty = true;
        }
    }

    pub fn tick(&mut self, settings_open: bool, club: &mut Club) {
        if self.batch.is_some() {
            self.batch_tick();
            return;
        }
        if self.running() {
            self.advance_move(club);
            return;
        }
        if self
            .seen
            .is_some_and(|t| Clock.open_for().saturating_sub(t) > Duration::from_secs(2))
        {
            self.leave_window();
            return;
        }
        if self.mode.preview() && !settings_open {
            if matches!(self.mode, Mode::Aim | Mode::Axis(..))
                && let Some(t) = Pointer.tile()
            {
                self.follow(t);
            }
            if self.dirty {
                self.rebuild();
            }
        }
    }
}
