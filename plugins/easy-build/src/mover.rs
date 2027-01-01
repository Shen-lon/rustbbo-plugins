//! Personal, local move previews. Originals are only hidden while the preview
//! is active. The real furniture is touched exclusively by a confirmed Run.
mod acquire;
mod array;
mod editing;
mod replace;
pub(crate) use editing::Replacement;
pub(crate) mod axes;
use crate::{club::Club, supply::Options};
use acquire::Pending;
mod classes;
mod execution;
mod highlights;
pub(crate) mod inputs;
mod large;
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

// A nearby move, a timer or WIRED can change state without moving a piece.
// Move, pickup and replacement still require the same item, owner and pose.
pub(crate) fn same_except_state(before: &Furni, now: &Furni) -> bool {
    before.id == now.id
        && before.class == now.class
        && before.owner_id == now.owner_id
        && before.owner == now.owner
        && before.tile == now.tile
        && before.height == now.height
        && before.direction == now.direction
}

// Only the visual effects have budgets. Keep all selected IDs for operations.
const HIGHLIGHT_LIMIT: usize = 5_000;
pub(crate) const PAINT_LIMIT: usize = 2_000;
const CYAN: Color = Color::rgb(73, 226, 243);
const RED: Color = Color::rgb(243, 67, 62);

// Client-only selection paint. Never call Furni::recolor for a pick.
pub(crate) const fn selection_paint(color: Color) -> Paint {
    Paint::new().show().tint(color).outline(color).opacity(90)
}
const SELECTED: Paint = selection_paint(CYAN);
const PATTERN: Paint = selection_paint(Color::rgb(121, 255, 158));

use crate::placement::same_level;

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
    sliders_hidden: bool,
    move_advanced: bool,
    quick: bool,
    tools_expanded: bool,
    tray: tray::Tray,
    room: Option<i32>,
    seen: Option<Duration>,
    mode: Mode,
    mouse_tip_until: Option<Duration>,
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
    // The room packet cache is shared with Copy, Paste and Placing tools.
    pub(crate) details: crate::preset::Details,
    pub(crate) terrain: Terrain,
    ghosts: BTreeMap<FurniId, (GhostId, Ghost)>,
    paints: BTreeMap<FurniId, Paint>,
    grouped_rules: Option<usize>,
    pending_filter: bool,
    pending_paint: bool,
    next_ghost: Option<usize>,
    large: Option<Box<large::Work>>,
    dirty: bool,
    marks: std::cell::OnceCell<Vec<(Tile, Color, u8)>>,
    drag_floor: Option<Vec<Furni>>,
    message: String,
    run: Option<Run>,
    walls: wall_move::Control,
    move_started: Option<Duration>,
    eta: crate::progress::Eta,
    options: Options,
    stack_default: bool,
    pending: Option<Pending>,
    temporary: Option<Furni>,
    kit: crate::stacker::Kit,
    resume_at: usize,
    skipped_moves: std::collections::BTreeSet<usize>,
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

    fn adjust_position(&mut self) {
        self.begin_preview();
        // Keep the handles on the selection as the mouse leaves the panel.
        self.mode = Mode::Adjust;
        self.mouse_tip_until = Some(Clock.open_for() + Duration::from_secs(3));
    }

    fn aim(&mut self) {
        let area = self.mode == Mode::AreaReady;
        self.begin_preview();
        if area {
            // Keep the original handles still until a handle or tile is clicked.
            self.mode = Mode::Adjust;
        } else {
            self.rebuild();
        }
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
            && (!self.wants_replace() || self.edit.draft.picking())
            && (self.mode != Mode::Ready
                || self.edit.menu_active()
                || self.picking_class()
                || self.edit.height.picking())
    }
    pub fn targeting(&self) -> bool {
        matches!(self.pending, Some(Pending::Manual))
            || (self.capturing()
                && !self.previewing_pickup()
                && (!matches!(self.mode, Mode::AreaReady | Mode::Ready)
                    || self.edit.height.picking()
                    || self.picking_class()
                    || self.wants_replace()))
    }
    pub fn tracking_preview(&self) -> bool {
        self.mode.preview() && !self.running()
    }
    pub fn needs_steps(&self) -> bool {
        if self.pending_filter
            || self.pending_paint
            || self.next_ghost.is_some()
            || self.large.is_some()
            || self.quick_aim_ready()
        {
            return true;
        }
        if self.running() {
            return !self.walls.paused()
                && !self.batch.as_ref().is_some_and(|b| b.pause.is_some())
                && !matches!(self.pending, Some(Pending::Manual) if !self.stopping)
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
            // Losing build rights resets the tools too. Only RoomLeft
            // invalidates the room metadata used for read-only copies.
            details: std::mem::take(&mut self.details),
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
        self.sliders_hidden = false;
        self.move_advanced = false;
        self.tray = Default::default();
        self.quick = false;
        self.revision = self.revision.wrapping_add(1);
        self.clear_visuals();
        self.mode = Mode::Idle;
        self.selected.clear();
        self.batch = None;
        self.walls = Default::default();
        self.move_started = None;
        self.eta = Default::default();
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
        self.skipped_moves.clear();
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
        placement::Helper::select(f)?;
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
            Target::Furni(_) if matches!(self.mode, Mode::Area(_) | Mode::AreaReady) => {
                Area::corner(target, under)
            }
            Target::Tile(t) => Some(*t),
            Target::Furni(f) => f.tile,
            _ => under,
        };
        let Some(t) = tile else { return false };
        // Handles may overlap furniture, but never intercept selection clicks.
        if self.mode == Mode::Adjust && self.grab_axis(under.unwrap_or(t)) {
            return true;
        }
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
                self.mode = Mode::Aim;
                self.follow(t);
                self.mode = Mode::Adjust;
                self.rebuild();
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
                let delta = axes::distance(i, start, t);
                match i {
                    0 => self.offset.x = initial.x + delta,
                    1 => self.offset.y = initial.y + delta,
                    _ => self.offset.cm = (initial.cm + delta).clamp(-8000, 8000),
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
        let now = Clock.open_for();
        if self
            .seen
            .is_some_and(|t| now.saturating_sub(t) > Duration::from_secs(2))
        {
            self.leave_window();
            return;
        }
        if self.mouse_tip_until.is_some_and(|until| now >= until) {
            self.mouse_tip_until = None;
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
