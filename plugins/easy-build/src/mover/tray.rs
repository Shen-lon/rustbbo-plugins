//! The bottom bar only edits the selection, never the room.
use super::*;
use plugins::ui::SlotTouch;

const PAGE: usize = 8;

#[derive(Default)]
pub(super) struct Tray {
    page: usize,
    open: Option<FurniId>,
}

#[derive(Clone, Copy)]
enum Change {
    Remove,
    Only,
}

impl Mover {
    pub(crate) fn has_tray(&self) -> bool {
        !self.running()
            && !self.quick
            && !self.mode.preview()
            && self.mode != Mode::Idle
            && !self.edit.menu_active()
            && (!self.selected.is_empty() || !self.edit.walls.is_empty())
    }

    pub(crate) fn selection_tray(&mut self, ui: &mut Ui, filter: &ClassFilter) {
        if !self.has_tray() {
            return;
        }
        let total = self.selected.len() + self.edit.walls.len();
        let pages = total.div_ceil(PAGE);
        let tray = &mut self.tray;
        tray.page = tray.page.min(pages - 1);
        let start = tray.page * PAGE;
        let mut action = None;
        let mut still_visible = false;
        ui.title(format!("{total} selected"));
        for (i, f) in self
            .selected
            .values()
            .chain(self.edit.walls.values())
            .skip(start)
            .take(PAGE)
            .enumerate()
        {
            let code = &f.class.code;
            let name = if f.class.name.is_empty() {
                code
            } else {
                &f.class.name
            };
            let state = crate::details::live_state(f, &self.details);
            let look = FurniLook {
                direction: Some(f.direction),
                state,
                color: if code.contains("recolorable") {
                    f.color()
                } else {
                    None
                },
            };
            let mut opened = tray.open == Some(f.id);
            let tap = ui
                .slot((i + 1) as u32)
                .label(start + i + 1)
                .furni(code)
                .color(look.color)
                .active(opened)
                .tip(format!("{name} · Click for details"))
                .touched();
            if matches!(tap, Some(SlotTouch::Clicked | SlotTouch::ClickedRight)) {
                opened = !opened;
                tray.open = opened.then_some(f.id);
            }
            ui.popup(&mut opened, |ui| {
                ui.text(name).bold().centred();
                ui.furni_view(code, look).centred();
                if let Some(t) = f.tile {
                    ui.text(format!("X {}    Y {}    Z {:.2}", t.x, t.y, f.height))
                        .centred();
                }
                let label = match state {
                    Some(value) => format!("Rotation {}    State {value}", f.direction as u8),
                    None => format!("Rotation {}", f.direction as u8),
                };
                ui.text(label).small().centred();
                ui.text(format!("ID {}", f.id.number)).small().centred();
                ui.grid(2, |ui| {
                    if ui
                        .button("Keep only")
                        .tip("Keep only this item selected")
                        .clicked()
                    {
                        action = Some((f.id, Change::Only));
                    }
                    if ui
                        .button("Deselect")
                        .tip("Remove this item from the selection")
                        .clicked()
                    {
                        action = Some((f.id, Change::Remove));
                    }
                });
            });
            if opened {
                still_visible = true;
            }
        }
        if !still_visible {
            tray.open = None;
        }
        if pages > 1 {
            // Keep the arrows in place on a short final page.
            for i in (total - start)..PAGE {
                ui.slot((i + 1) as u32);
            }
            ui.separator();
            if ui.button("<").tip("Previous selection page").clicked() {
                tray.page = (tray.page + pages - 1) % pages;
                tray.open = None;
            }
            ui.text(format!("{}/{}", tray.page + 1, pages)).small();
            if ui.button(">").tip("Next selection page").clicked() {
                tray.page = (tray.page + 1) % pages;
                tray.open = None;
            }
        }
        if let Some((id, change)) = action {
            tray.open = None;
            self.rectangle = None;
            match change {
                Change::Only => {
                    self.candidates.retain(|key, _| *key == id);
                    tray.page = 0;
                }
                Change::Remove => {
                    self.candidates.remove(&id);
                }
            }
            if self.mode == Mode::AreaReady {
                self.mode = Mode::Ready;
            }
            self.refilter(filter);
        }
    }
}
