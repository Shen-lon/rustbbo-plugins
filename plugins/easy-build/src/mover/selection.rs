//! Save, Move and Pick up share selections in the current room.
use super::*;
use std::collections::BTreeSet;

impl Mover {
    /// Library or Placing tools has the pointer. Keep the selection without highlights.
    pub(crate) fn suspend(&mut self) {
        if self.running() {
            return;
        }
        if self.mode.preview() {
            self.edit_selection(false);
        }
        self.clear_visuals();
        self.tray = Default::default();
        self.edit.leave_menu();
        self.classes.pick = None;
        self.edit.height.stop();
        self.mode = Mode::Idle;
        self.seen = None;
        self.quick = false;
    }

    pub(crate) fn resume_selection(&mut self, filter: &ClassFilter) {
        if self.candidates.is_empty() || self.running() {
            return;
        }
        self.seen = Some(Clock.open_for());
        if self.mode == Mode::Idle {
            self.mode = Mode::Ready;
            self.refilter(filter);
        }
    }

    pub(crate) fn take_duplicate(&mut self) -> bool {
        std::mem::take(&mut self.duplicate)
    }

    pub fn switch_tool(&mut self, tool: Tool, filter: &ClassFilter) {
        if self.tool == tool || self.running() {
            return;
        }
        if self.mode.preview() {
            self.edit_selection(false);
        }
        if self.previewing_pickup() {
            self.clear_visuals();
        }
        self.edit.leave_menu();
        self.edit.height.stop();
        self.tool = tool;
        self.tray = Default::default();
        self.quick = false;
        self.classes = Default::default();
        self.mode = Mode::Ready;
        self.refilter(filter);
    }

    pub fn copying(&self) -> bool {
        self.tool == Tool::Save
    }

    pub fn start_area(&mut self, room: i32, filter: &ClassFilter) {
        self.switch_tool(Tool::Save, filter);
        self.room = Some(room);
        self.seen = Some(Clock.open_for());
        self.mode = Mode::Area(None);
        self.classes.pick = None;
        self.message.clear();
    }

    pub(super) fn pick_area(&mut self, area: Area, filter: &ClassFilter) {
        let was_empty = self.candidates.is_empty();
        self.group(
            Furniture
                .all()
                .into_iter()
                .filter(|f| f.tile.is_some_and(|p| area.contains(p)))
                .collect(),
            filter,
        );
        // Preserve empty margins for a rectangular copy. Once edited,
        // a sparse group uses the bounds of its chosen anchors instead.
        if was_empty && !self.candidates.is_empty() {
            self.rectangle = Some(area);
        }
        self.mode = if self.tool != Tool::Move {
            Mode::Ready
        } else if self.selected.is_empty() {
            Mode::Area(None)
        } else {
            Mode::AreaReady
        };
    }

    pub fn copy_scope(&self, room: i32, items: &[Furni]) -> Result<(Area, BTreeSet<i32>), String> {
        if self.room != Some(room) || self.selected.is_empty() {
            return Err("Select furniture in this room first.".into());
        }
        let mut ids = BTreeSet::new();
        let mut bounds = self.rectangle;
        for f in items {
            let Some(picked) = self.selected.get(&f.id) else {
                continue;
            };
            let Some(t) = f.tile else { continue };
            if picked.tile != f.tile || picked.class.code != f.class.code {
                return Err("Furniture changed. Select those items again.".into());
            }
            ids.insert(f.id.number);
            let area = bounds.get_or_insert(Area::between(t, t));
            area.min.x = area.min.x.min(t.x);
            area.min.y = area.min.y.min(t.y);
            area.max.x = area.max.x.max(t.x);
            area.max.y = area.max.y.max(t.y);
        }
        if ids.len() != self.selected.len() {
            return Err("An item is missing. Update your selection.".into());
        }
        Ok((bounds.ok_or("Select furniture first.")?, ids))
    }

    pub fn copy_controls(&mut self, ui: &mut Ui, filter: &mut ClassFilter) -> Option<SaveChoice> {
        self.switch_tool(Tool::Save, filter);
        self.seen = Some(Clock.open_for());
        let Some(info) = Room.info() else {
            self.reset();
            return None;
        };
        if self.room.is_some_and(|id| id != info.id) {
            self.reset();
        }
        self.room = Some(info.id);
        if self.mode == Mode::Idle && self.message.is_empty() {
            self.mode = Mode::Ready;
        }
        let copy = self.multi_select(ui, filter);
        if !self.message.is_empty() {
            ui.text(&self.message).small();
        }
        copy
    }

    pub fn item_removed(&mut self, id: FurniId, filter: &ClassFilter) {
        self.invalidate();
        if self.previewing_pickup()
            && (self.selected.contains_key(&id) || self.edit.walls.contains_key(&id))
        {
            self.clear_visuals();
            self.candidates.remove(&id);
            self.refilter(filter);
            self.message = "An item was removed. Check the selection and preview again.".into();
            return;
        }
        if self.wants_replace() && self.mode != Mode::Idle {
            self.candidates.remove(&id);
            self.selected.remove(&id);
            self.edit.draft.remove_item(id);
            self.mark_targets();
            return;
        }
        if id.on_wall {
            self.candidates.remove(&id);
            self.edit.walls.remove(&id);
            self.paints.remove(&id);
            if !self.walls.running() {
                self.walls = Default::default();
            }
            return;
        }
        if self.running() || self.mode.preview() || self.candidates.remove(&id).is_none() {
            return;
        }
        self.rectangle = None;
        if self.mode == Mode::Idle {
            self.selected.remove(&id);
        } else {
            self.refilter(filter);
        }
    }
}
