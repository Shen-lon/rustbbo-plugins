//! The same class filter applies to individual clicks, stacks and areas.
//! Keep previously picked pieces so editing a name is reversible.
use super::{HIGHLIGHT_LIMIT, LIMIT, Mode, Mover, SELECTED, Selection};
use crate::filter::ClassFilter;
use plugins::prelude::*;

#[derive(Default)]
pub(super) struct Classes {
    editing: bool,
    pub(super) expanded: bool,
    pub(super) pick: Option<bool>,
}

impl Mover {
    pub fn filter_changed(&mut self, filter: &ClassFilter) {
        if self.running() {
            return;
        }
        self.classes.pick = None;
        if self.candidates.is_empty() {
            return;
        }
        if self.mode.preview() {
            self.edit_selection(false);
        }
        self.refilter(filter);
    }

    pub(super) fn refilter(&mut self, filter: &ClassFilter) {
        self.pending_filter = false;
        self.marks.take();
        let allows = filter.matcher(if self.copying() {
            filter.for_copy
        } else {
            filter.for_move
        });
        let capped = !self.copying() && !self.edit.whole;
        let mut next: Selection = self
            .candidates
            .values()
            .filter(|f| {
                allows(&f.class.code)
                    && if f.id.on_wall {
                        !self.copying() && !filter.exclude_walls
                    } else {
                        self.edit.height.allows(f.height)
                    }
            })
            .take(if capped { LIMIT + 1 } else { usize::MAX })
            .map(|f| (f.id, f.clone()))
            .collect();
        self.message.clear();
        // Do not silently operate on a truncated selection.
        if capped && next.len() > LIMIT {
            next.clear();
            self.message =
                format!("Select up to {LIMIT} items. Narrow the filter or return to Save.");
        }
        self.highlight(
            next.keys()
                .take(HIGHLIGHT_LIMIT)
                .map(|&id| (id, SELECTED))
                .collect(),
        );
        // Share selection and highlighting, but never send a wall item to
        // the tile planner or Copy's floor-only bounds calculation.
        let (walls, floor): (Selection, Selection) = if next.keys().any(|id| id.on_wall) {
            next.into_iter().partition(|(id, _)| id.on_wall)
        } else {
            (Selection::new(), next)
        };
        if walls != self.edit.walls && !self.walls.running() {
            self.walls = Default::default();
        }
        self.edit.walls = walls;
        self.selected = floor;
    }

    pub(super) fn group(&mut self, items: Vec<Furni>, filter: &ClassFilter) {
        self.marks.take();
        let allows = filter.matcher(if self.copying() {
            filter.for_copy
        } else {
            filter.for_move
        });
        let floor: Vec<_> = items
            .into_iter()
            .filter(|f| f.tile.is_some() && !f.id.on_wall)
            .collect();
        if floor.is_empty() {
            self.message = "No floor furniture here.".into();
            return;
        }
        let mut matching = floor
            .iter()
            .filter(|f| allows(&f.class.code) && self.edit.height.allows(f.height))
            .peekable();
        if matching.peek().is_none() {
            self.message = "No furniture here matches the filters.".into();
            return;
        }
        let added = matching
            .filter(|f| !self.selected.contains_key(&f.id))
            .count();
        if !self.copying()
            && !self.edit.whole
            && self.selected.len() + self.edit.walls.len() + added > LIMIT
        {
            self.message = format!("Select up to {LIMIT} pieces. Try filtering by class.");
            return;
        }
        self.rectangle = None;
        // A single visible click cannot affect another item's membership.
        // Fall back to the full pass at the paint cap or after an oversized copy.
        if floor.len() == 1 && self.selected.len() < LIMIT && self.candidates.len() <= LIMIT {
            let f = floor.into_iter().next().unwrap();
            let id = f.id;
            self.message.clear();
            if added == 0 {
                self.candidates.remove(&id);
                self.selected.remove(&id);
                if self.paints.remove(&id).is_some() {
                    Things::OneFurni(id).clean();
                }
            } else {
                self.candidates.insert(id, f.clone());
                self.selected.insert(id, f);
                self.paint(id, SELECTED);
            }
            return;
        }
        for f in floor {
            if added == 0 {
                self.candidates.remove(&f.id);
            } else {
                self.candidates.insert(f.id, f);
            }
        }
        self.after_room_read(filter);
    }

    // Reading thousands of furniture records, filtering them and calculating
    // room-wide paint rules each need their own WebAssembly execution budget.
    pub(super) fn after_room_read(&mut self, filter: &ClassFilter) {
        if self.candidates.len() > super::PAINT_LIMIT {
            self.clear_visuals();
            self.selected.clear();
            self.edit.walls.clear();
            self.pending_filter = true;
        } else {
            self.refilter(filter);
        }
    }

    pub(super) fn picking_class(&self) -> bool {
        self.classes.pick.is_some()
    }

    pub(super) fn pick_class(&mut self, target: &Target, filter: &mut ClassFilter) {
        if filter
            .add_from(target, self.classes.pick == Some(true))
            .is_none()
        {
            self.message = "Choose furniture to read its class name.".into();
            return;
        }
        self.classes.pick = None;
        self.refilter(filter);
    }

    pub(super) fn filter_view(&mut self, ui: &mut Ui, filter: &mut ClassFilter) {
        if self.mode == Mode::Idle {
            return;
        }
        if !self.classes.expanded {
            let label = if filter.active() {
                "Edit class filter"
            } else {
                "Filter by class"
            };
            if ui.link(label).clicked() {
                self.classes.expanded = true;
            }
            return;
        }
        ui.title(if filter.for_move && filter.for_copy {
            "Class filter for Move, Pick up and Save"
        } else {
            "Class filter"
        });
        if self.copying() && !filter.for_copy {
            ui.text("Save filtering is off in Settings.").small();
        } else if !self.copying() && !filter.for_move {
            ui.text("Move and Pick up filtering is off in Settings.")
                .small();
        }
        let mut changed = false;
        if self.classes.editing {
            changed |= filter.inputs(ui);
        } else {
            changed |= filter.picker(ui, &mut self.classes.pick);
            if self.classes.pick.is_some() {
                self.edit.height.stop();
            }
        }
        if changed {
            self.classes.pick = None;
            self.refilter(filter);
        }
        ui.row(|ui| {
            if ui
                .link(if self.classes.editing {
                    "Show icons"
                } else {
                    "Edit names"
                })
                .tip("Comma-separated class names or prefixes like wf_*")
                .clicked()
            {
                self.classes.editing = !self.classes.editing;
                self.classes.pick = None;
            }
            if filter.active() && ui.link("Clear filters").clicked() {
                filter.clear();
                self.classes = Classes {
                    expanded: true,
                    ..Default::default()
                };
                self.refilter(filter);
            }
            if self.selected.is_empty()
                && self.edit.walls.is_empty()
                && !self.candidates.is_empty()
                && ui.link("Clear selection").clicked()
            {
                self.candidates.clear();
                self.rectangle = None;
                self.message.clear();
            }
            if ui.link("Hide filter").clicked() {
                self.classes.expanded = false;
                self.classes.editing = false;
                self.classes.pick = None;
            }
        });
    }
}
