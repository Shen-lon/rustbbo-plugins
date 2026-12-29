//! Selection-only controls. Always keep the originals until a replacement is confirmed.
use super::*;

mod batch;
pub(super) use batch::Batch;

use super::levels::Height;

#[derive(Default, PartialEq, Clone, Copy)]
pub(super) enum Menu {
    #[default]
    Closed,
    Array,
    Pickup,
    State,
    Altitude,
    Replace,
}

#[derive(Default)]
pub(super) struct Editor {
    pub(super) height: Height,
    pub(super) menu: Menu,
    pub(super) draft: super::replace::Draft,
    pub(super) array: super::array::Draft,
    checked: Option<(Duration, bool)>,
    value: String,
    pub(super) walls: Selection,
}
impl Editor {
    pub(super) fn menu_active(&self) -> bool {
        self.menu != Menu::Closed
    }
    pub(super) fn leave_menu(&mut self) {
        self.menu = Menu::Closed;
        self.draft.stop();
        self.walls.clear();
    }
}

pub(crate) struct Replacement {
    pub origin: Tile,
    pub bytes: Vec<u8>,
    pub room: i32,
    pub originals: Vec<Furni>,
    // Keep the original order for multi-piece patterns even after an early pickup.
    pub picked_early: std::collections::BTreeSet<FurniId>,
    pub(super) pending_pickup: Option<(FurniId, Duration)>,
}

impl Replacement {
    pub fn remaining(&self) -> usize {
        self.originals.len() - self.picked_early.len()
    }

    pub fn floor_error(code: &str, at: Tile) -> String {
        format!(
            "Cannot replace with {code} at ({}, {}). This item needs empty, level floor. Clear the space and place it separately.",
            at.x, at.y
        )
    }

    pub(crate) fn matches_original(&self, f: &Furni, now: Option<&Furni>) -> bool {
        if self.picked_early.contains(&f.id) {
            now.is_none()
        } else {
            now.is_some_and(|item| same_except_state(f, item))
        }
    }

    pub fn unchanged(&self) -> bool {
        if self.originals.len() <= 200 {
            return self
                .originals
                .iter()
                .all(|f| self.matches_original(f, f.now().as_ref()));
        }
        let live: Selection = Furniture.all().into_iter().map(|f| (f.id, f)).collect();
        self.originals
            .iter()
            .all(|f| self.matches_original(f, live.get(&f.id)))
    }
}

impl Mover {
    pub(super) fn previewing_pickup(&self) -> bool {
        self.edit.menu == Menu::Pickup
    }

    pub(super) fn preview_pickup(&mut self) {
        let count = self.selected.len() + self.edit.walls.len();
        if count == 0 || self.running() {
            return;
        }
        // For a large whole-room selection it is cheaper to show the few
        // exceptions. Never silently preview only part of a pickup.
        let exceptions = if count > PAINT_LIMIT {
            let ids: Vec<_> = Furniture
                .all()
                .into_iter()
                .map(|f| f.id)
                .filter(|id| !self.selected.contains_key(id) && !self.edit.walls.contains_key(id))
                .collect();
            if ids.len() >= PAINT_LIMIT {
                self.message =
                    "Too many items for a full preview. Narrow the selection or pick up in groups."
                        .into();
                return;
            }
            Some(ids)
        } else {
            None
        };
        self.edit.height.stop();
        self.classes.pick = None;
        self.mode = Mode::Ready;
        self.edit.menu = Menu::Pickup;
        self.message.clear();
        self.marks.take();
        // This tool owns Ezbuilder's scenery until the preview closes.
        // Per-item clean calls can leave bare layers in the paint budget.
        self.clear_highlights();
        if let Some(exceptions) = exceptions {
            Things::Furni.hide();
            for id in exceptions {
                Things::OneFurni(id).show();
            }
        } else {
            for &id in self.selected.keys().chain(self.edit.walls.keys()) {
                Things::OneFurni(id).hide();
            }
        }
    }

    pub(crate) fn dismiss_pickup(&mut self) -> bool {
        if !self.previewing_pickup() {
            return false;
        }
        self.clear_visuals();
        self.highlight(
            self.selected
                .keys()
                .chain(self.edit.walls.keys())
                .take(HIGHLIGHT_LIMIT)
                .map(|&id| (id, SELECTED))
                .collect(),
        );
        true
    }

    pub(crate) fn pickup_room_changed(&mut self, id: FurniId, added: bool) {
        if self.previewing_pickup()
            && (self.selected.contains_key(&id)
                || self.edit.walls.contains_key(&id)
                || (added && self.selected.len() + self.edit.walls.len() > PAINT_LIMIT))
        {
            self.dismiss_pickup();
            self.message = "Room changed. Check the selection and preview again.".into();
        }
    }

    pub(super) fn whole_selection(&mut self, filter: &ClassFilter) {
        self.candidates = Furniture
            .all()
            .into_iter()
            .filter(|f| f.tile.is_some() || f.id.on_wall)
            .map(|f| (f.id, f))
            .collect();
        self.rectangle = None;
        self.mode = self.mode.picker();
        self.after_room_read(filter);
    }
    pub(super) fn pick_walls(&mut self, f: &Furni, filter: &ClassFilter) {
        let by_type = self.mode == Mode::Type;
        self.quick = false;
        let allows = filter.matcher(filter.for_move);
        if !allows(&f.class.code) {
            self.message = "This wall item is filtered out.".into();
            return;
        }
        let items = if by_type {
            Furniture
                .all()
                .into_iter()
                .filter(|other| other.id.on_wall && other.class.code == f.class.code)
                .collect()
        } else {
            vec![f.clone()]
        };
        let remove = items.iter().all(|i| self.edit.walls.contains_key(&i.id));
        for item in items {
            if remove {
                self.candidates.remove(&item.id);
            } else {
                self.candidates.insert(item.id, item);
            }
        }
        self.after_room_read(filter);
    }
    pub(super) fn selection_actions(&mut self, ui: &mut Ui) {
        ui.row(|ui| {
            for (label, choice) in [("Set state", Menu::State), ("Set altitude", Menu::Altitude)] {
                if ui.link(label).clicked() {
                    self.edit.height.stop();
                    self.edit.menu = choice;
                    self.edit.draft.stop();
                    self.edit.checked = None;
                    self.edit.value.clear();
                    self.message.clear();
                    Wired.ask_variables();
                }
            }
        });
    }

    fn height_preview(&mut self, cm: i32, flat: bool) {
        if plan::needs_bare_floor(&self.selected) {
            self.message = "Exclude items that require bare floor.".into();
            return;
        }
        self.edit.menu = Menu::Closed;
        self.begin_preview();
        self.offset = Offset {
            stack: true,
            cm,
            flat,
            ..Default::default()
        };
        self.mode = Mode::Adjust;
        self.rebuild();
    }
    pub(super) fn action_view(&mut self, ui: &mut Ui) {
        let n = self.selected.len()
            + if self.edit.menu == Menu::Pickup {
                self.edit.walls.len()
            } else {
                0
            };

        ui.title(format!("{} selected", crate::count(n, "item")));
        if n == 0 {
            self.edit.leave_menu();
            return;
        }
        let menu = self.edit.menu;
        match menu {
            Menu::Array => self.array_controls(ui),
            Menu::Pickup => {
                ui.text("Pickup preview · Hidden only for you").bold();
                if !self.edit.walls.is_empty() {
                    ui.text(format!(
                        "Includes {}.",
                        crate::count(self.edit.walls.len(), "wall item")
                    ))
                    .small();
                }
                ui.text("Confirm to show the items again and start picking them up. Pickup can break WIRED links.");
                if ui.button("Confirm pickup").clicked() {
                    self.start_batch(batch::Action::Pickup);
                }
            }
            Menu::State | Menu::Altitude => {
                let z = menu == Menu::Altitude;
                if z {
                    ui.text("Enter a height, or start with + or - to shift the group.")
                        .small();
                }
                let label = if z { "Altitude (Z)" } else { "State number" };
                ui.input(label, &mut self.edit.value).longest(9);
                let value = if z {
                    super::inputs::parse(&self.edit.value, true, 8000)
                } else {
                    self.edit.value.trim().parse::<i32>().ok()
                };
                let relative = z && self.edit.value.trim().starts_with(['+', '-']);
                if relative {
                    if let Some(cm) = value.filter(|v| *v != 0) {
                        ui.text(format!(
                            "Shift {} by {:+.2} without flattening.",
                            crate::count(n, "item"),
                            cm as f32 / 100.
                        ))
                        .small();
                        if ui.button("Preview height").clicked() {
                            self.height_preview(cm, false);
                        }
                    } else {
                        ui.text("Use a nonzero offset with up to two decimals.")
                            .small();
                    }
                    if ui.link("Back to selection").clicked() {
                        self.edit.menu = Menu::Closed;
                    }
                    return;
                }
                let key = if z { "@altitude" } else { "@state" };
                let now = Clock.open_for();
                if self
                    .edit
                    .checked
                    .is_none_or(|(at, _)| now.saturating_sub(at) >= Duration::from_secs(1))
                {
                    self.edit.checked = Some((now, crate::inspect::available(key)));
                }
                let available = self.edit.checked.is_some_and(|(_, ok)| ok);
                if !available {
                    ui.text(format!("WIRED {key} unavailable. Check editing rights."))
                        .small();
                    if ui.link("Reload variables").clicked() {
                        self.edit.checked = None;
                        Wired.ask_variables();
                    }
                }
                if let Some(v) = value.filter(|v| *v >= 0)
                    && available
                {
                    ui.text(format!(
                        "Set {key} on {n} selected items. Changes are permanent."
                    ))
                    .small();
                    if ui.button("Apply to selection").clicked() {
                        self.start_batch(batch::Action::Set(key, v));
                    }
                } else if z && let Some(v) = value.filter(|v| *v >= 0) {
                    if ui.button("Preview height").clicked() {
                        let base = self
                            .selected
                            .values()
                            .map(|f| (f.height * 100.).round() as i32)
                            .min()
                            .unwrap_or_default();
                        self.height_preview(v - base, true);
                    }
                } else if available {
                    ui.text(if z {
                        "Enter 0 to 80, up to two decimals."
                    } else {
                        "Enter a nonnegative whole number."
                    })
                    .small();
                }
            }
            Menu::Replace => return,
            Menu::Closed => {}
        }
        if ui.link("Back to selection").clicked() {
            self.dismiss_pickup();
            self.edit.menu = Menu::Closed;
            self.edit.draft.stop();
            self.message.clear();
        }
    }
}
