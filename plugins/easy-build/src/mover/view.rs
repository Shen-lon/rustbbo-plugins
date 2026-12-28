use super::*;
const AXES: [&str; 3] = ["X", "Y", "Z"];
const INK: Color = Color::rgb(15, 42, 55);
const WARNING: Color = Color::rgb(157, 35, 37);
const SOURCE: Color = Color::rgb(183, 132, 255);
const DESTINATION: Color = Color::rgb(255, 224, 85);

fn label(f: &Furni) -> &str {
    if f.class.name.is_empty() {
        &f.class.code
    } else {
        &f.class.name
    }
}

impl Mover {
    pub fn edit_selection(&mut self, filters: bool) {
        self.quick = false;
        self.edits = Default::default();
        self.mode = Mode::Ready;
        self.clear_visuals();
        self.plan = Plan::default();
        self.helper = None;
        self.offset = Offset::default();
        self.classes.pick = None;
        self.classes.expanded |= filters;
        self.render();
        self.message.clear();
    }

    // The overlay is drawn on every frame. Build the tile set only when
    // selection, plan or ghost style changes.
    fn position_marks(&self) -> Vec<(Tile, Color, u8)> {
        // Reserve every source anchor and every destination without a
        // ghost first, then fill the rest of the rotated footprints.
        let mut tiles = BTreeMap::new();
        for f in self.selected.values().take(LIMIT) {
            tiles.insert(f.tile.unwrap(), (SOURCE, 46));
        }
        for step in self.plan.moves.iter().skip(self.ghost_limit()) {
            tiles.insert(step.tile, (DESTINATION, 68));
        }
        for &id in self.plan.blocked.keys() {
            tiles.insert(self.selected[&id].tile.unwrap(), (RED, 42));
        }
        for step in self.plan.moves.iter().skip(self.ghost_limit()) {
            for tile in plan::cells(&self.selected[&step.id], step.tile, step.direction) {
                if tiles.len() >= 400 {
                    break;
                }
                tiles.entry(tile).or_insert((DESTINATION, 68));
            }
        }
        for f in self.selected.values().take(LIMIT) {
            for tile in plan::footprint(f, f.tile.unwrap()) {
                if tiles.len() >= 400 {
                    break;
                }
                tiles.entry(tile).or_insert((SOURCE, 46));
            }
        }
        tiles
            .into_iter()
            .take(400)
            .map(|(t, (c, a))| (t, c, a))
            .collect()
    }

    pub fn draw(&self, over: &mut Overlay) {
        if self.mode == Mode::Idle || self.running() || self.previewing_pickup() {
            return;
        }
        if self.wants_replace() {
            self.replace_draw(over);
            return;
        }
        if self.edit.height.expanded
            && !self.mode.preview()
            && !self.edit.menu_active()
            && let Target::Furni(f) = Pointer.target()
            && !f.id.on_wall
        {
            over.furni(f.id)
                .text(format!("Z {:.2}", f.height))
                .background(INK);
        }
        if let Mode::Area(Some(start)) = self.mode {
            let t = Pointer.tile().unwrap_or(start);
            // Reserve enough of the SDK's 500 marks for existing picks.
            let reserved = if self.copying() {
                0
            } else {
                self.marks.get_or_init(|| self.position_marks()).len() as i32
            };
            Area::between(start, t).draw_with_limit(over, (490 - reserved).min(400));
            over.tile(start).text("1").background(INK);
        }
        if self.copying() {
            return;
        }
        for &(tile, colour, opacity) in self.marks.get_or_init(|| self.position_marks()) {
            over.tile(tile).paint(colour).opacity(opacity);
        }
        // While following the pointer the buttons would move away from
        // every click. Show them once the user pins the preview.
        if matches!(self.mode, Mode::Adjust | Mode::Axis(..)) {
            self.draw_axes(over);
        }
    }

    pub fn view(
        &mut self,
        ui: &mut Ui,
        filter: &mut ClassFilter,
        positions: &crate::walls::Positions,
    ) {
        self.seen = Some(Clock.open_for());
        let Some(info) = Room.info().filter(RoomInfo::can_build) else {
            self.reset();
            ui.text("Enter a room where you can move furniture.");
            return;
        };
        if self.room.is_some_and(|id| id != info.id) {
            self.reset();
        }
        if self.mode == Mode::Idle && self.message.is_empty() {
            self.mode = Mode::Ready;
        }
        self.room = Some(info.id);
        if self.mode.preview() {
            self.adjust(ui, &info);
        } else {
            self.select(ui, filter, positions);
        }
        if !self.message.is_empty() {
            ui.text(&self.message).small();
        }
    }

    fn select(
        &mut self,
        ui: &mut Ui,
        filter: &mut ClassFilter,
        positions: &crate::walls::Positions,
    ) {
        if self.quick {
            if filter.for_move && filter.active() {
                ui.text("Class filter on").small();
            }
            ui.text(match self.mode {
                Mode::Area(None) => "Click the first corner.",
                Mode::Area(Some(_)) => "Click the opposite corner.",
                Mode::Stack => "Click the stack to move.",
                _ => "Click the item to move.",
            })
            .bold()
            .color(INK);
            ui.row(|ui| {
                for (name, kind) in [
                    ("Item", Quick::Item),
                    ("Stack", Quick::Stack),
                    ("Area", Quick::Area),
                ] {
                    if ui.button(name).clicked() {
                        self.quick(kind);
                    }
                }
                if ui.button("Multi-select").clicked() {
                    self.edit_selection(false);
                }
            });
            if ui.link("Cancel move").clicked() {
                self.cancel();
            }
            return;
        }
        self.multi_select(ui, filter);
        if self.tool == Tool::Pick {
            return;
        }
        if !self.edit.menu_active() && !self.edit.walls.is_empty() && !self.mode.preview() {
            let n = self.edit.walls.len();
            ui.title(format!("{} selected", crate::count(n, "wall item")));
            if n <= LIMIT {
                self.wall_adjust(ui, positions);
            } else {
                ui.text("Narrow the wall selection to 300 items to move them.")
                    .small();
            }
            if self.running() {
                return;
            }
            if self.selected.is_empty() {
                self.clear_link(ui);
            }
        }
        if self.quick && self.mode != Mode::Idle && ui.link("Cancel move").clicked() {
            self.cancel();
        }
    }

    fn clear_link(&mut self, ui: &mut Ui) {
        if ui.link("Clear selection").clicked() {
            let filters = std::mem::take(&mut self.classes);
            let mode = self.mode.picker();
            self.reset();
            self.mode = mode;
            self.classes = filters;
            self.classes.pick = None;
            self.message.clear();
        }
    }

    pub(super) fn multi_select(
        &mut self,
        ui: &mut Ui,
        filter: &mut ClassFilter,
    ) -> Option<SaveChoice> {
        if !self.copying() && self.edit.menu_active() {
            self.action_view(ui);
            return None;
        }
        let mut copy = self.picker(ui);
        if self.copying()
            && let Mode::Area(Some(tile)) = self.mode
            && ui.link("Use just this tile").clicked()
        {
            self.pick_area(Area::between(tile, tile), filter);
        }
        let n = self.selected.len();
        if self.tools_expanded {
            ui.separator();
            if !self.copying() {
                ui.row(|ui| {
                    if n == 0 && self.edit.walls.is_empty() && ui.button("Whole room").clicked() {
                        self.edit.height.stop();
                        self.whole_selection(filter);
                    }
                    if ui
                        .toggle("Filter out wall items", &mut filter.exclude_walls)
                        .changed()
                    {
                        self.refilter(filter);
                    }
                });
            }
            if self.edit.height.expanded || self.classes.expanded {
                self.height_view(ui, filter);
                self.filter_view(ui, filter);
            } else {
                ui.row(|ui| {
                    self.height_view(ui, filter);
                    self.filter_view(ui, filter);
                });
            }
        }
        let n = self.selected.len();
        let hidden = self
            .candidates
            .len()
            .saturating_sub(n + self.edit.walls.len());
        if hidden > 0 {
            ui.text(format!("{hidden} hidden by filters or tool scope"))
                .small()
                .color(INK);
        }
        if self.tool == Tool::Pick {
            let total = n + self.edit.walls.len();
            if total > 0 {
                ui.title(format!("{} selected", crate::count(total, "item")));
                if total > LIMIT {
                    ui.text(format!("Only the first {LIMIT} items are highlighted."))
                        .small();
                }
                ui.row(|ui| {
                    if ui.button("Preview pickup").clicked() {
                        self.preview_pickup();
                    }
                    self.clear_link(ui);
                });
            }
            return None;
        }
        if n > 0 {
            let kind = if self.edit.walls.is_empty() {
                "item"
            } else {
                "floor item"
            };
            ui.title(format!("{} selected", crate::count(n, kind)));
            if n > LIMIT {
                ui.text(format!("Only the first {LIMIT} items are highlighted."))
                    .small();
            }
            if self.copying()
                && let Some(area) = self.rectangle
            {
                ui.text(area.label()).small();
            }
            if !self.copying() && n > LIMIT {
                ui.text("Narrow the selection to 300 items to move them.")
                    .small();
            }
            let f = self.selected.values().next().unwrap();
            if n == 1 && (!self.copying() || self.rectangle.is_none()) {
                let t = f.tile.unwrap();
                let name = label(f);
                ui.text(format!(
                    "{name} at ({}, {}), height {:.2}",
                    t.x, t.y, f.height
                ))
                .small();
            }
            ui.row(|ui| {
                let action = if self.copying() {
                    "Save selection"
                } else if self.edit.walls.is_empty() {
                    "Adjust position"
                } else {
                    "Adjust floor position"
                };
                if (self.copying() || n <= LIMIT) && ui.button(action).clicked() {
                    self.edit.height.stop();
                    if self.copying() {
                        copy = Some(SaveChoice::Selection);
                    } else {
                        self.aim();
                    }
                }
                if !self.copying()
                    && self.edit.walls.is_empty()
                    && ui
                        .button("Duplicate")
                        .tip("Make a copy and pick its destination")
                        .clicked()
                {
                    self.duplicate = true;
                }
                self.clear_link(ui);
            });
            if self.tools_expanded && !self.copying() && !self.selected.is_empty() {
                self.selection_actions(ui);
                if n == 1
                    && self.edit.walls.is_empty()
                    && self.selected.values().next().is_some_and(array::eligible)
                    && ui.link("Build a row, grid or staircase").clicked()
                {
                    self.edit.height.stop();
                    self.classes.pick = None;
                    self.edit.menu = editing::Menu::Array;
                    self.edit.array = Default::default();
                }
            }
        }
        copy
    }

    fn position_sliders(&mut self, ui: &mut Ui, info: &RoomInfo) {
        for (i, axis) in AXES.iter().enumerate() {
            if i == 2 && !self.offset.stack {
                continue;
            }
            ui.id(axis, |ui| {
                ui.enabled(i != 2 || self.offset.stack, |ui| {
                    ui.row(|ui| {
                        let (value, limit) = match i {
                            0 => (&mut self.offset.x, info.width.max(1)),
                            1 => (&mut self.offset.y, info.length.max(1)),
                            _ => (&mut self.offset.cm, 8000),
                        };
                        if ui
                            .button(if i == 2 { "-" } else { "<" })
                            .tip(format!("Decrease {axis}"))
                            .clicked()
                        {
                            *value = (*value - 1).max(-limit);
                        }
                        if i == 2 {
                            let mut z = *value as f32 / 100.0;
                            if ui.slider(axis, &mut z, -80.0..=80.0).step(0.01).changed() {
                                *value = (z * 100.0).round() as i32;
                            }
                        } else {
                            ui.slider(axis, value, -limit..=limit);
                        }
                        if ui
                            .button(if i == 2 { "+" } else { ">" })
                            .tip(format!("Increase {axis}"))
                            .clicked()
                        {
                            *value = (*value + 1).min(limit);
                        }
                    });
                });
            });
        }
    }

    fn adjust(&mut self, ui: &mut Ui, info: &RoomInfo) {
        ui.title(format!(
            "Move {}",
            crate::count(self.selected.len(), "item")
        ));
        let before = self.offset;
        self.offset.turns = crate::turn_controls(ui, self.offset.turns);
        ui.row(|ui| {
            ui.toggle("Use stacker", &mut self.offset.stack)
                .tip("Set Z in steps of 0.01");
            ui.toggle("Flatten", &mut self.offset.flat)
                .tip("Align pieces at one height");
        });
        if self.offset.stack {
            if !before.stack {
                self.auto_helper();
            }
            ui.row(|ui| {
                if ui.link("Pick stack tile").clicked() {
                    self.mode = Mode::Helper;
                }
                if let Some(h) = &self.helper {
                    let t = h.tile.unwrap();
                    let (x, y) = placement::stack_size(&h.class.code).unwrap();
                    ui.text(format!("{x} × {y} at ({}, {})", t.x, t.y)).small();
                } else {
                    ui.text(if self.options.drop_spare {
                        if self.automatic {
                            "Auto · spare only if needed".into()
                        } else {
                            format!("Auto drop {}", self.options.stack_label())
                        }
                    } else {
                        format!("Room tile {}", self.options.stack_label())
                    })
                    .small();
                }
            });
        } else {
            self.offset.cm = 0;
        }
        ui.text(match self.mode {
            Mode::Helper => "Click your stack tile. It returns after the move.",
            Mode::Aim => "Click a destination to pin the preview.",
            Mode::Axis(0, ..) => "Moving along X. Click a tile to set the preview.",
            Mode::Axis(1, ..) => "Moving along Y. Click a tile to set the preview.",
            Mode::Axis(..) => "Move up or down the room. Click to set Z.",
            _ => "Click a tile or use your Move shortcuts.",
        })
        .small();
        if ui
            .link(if self.sliders {
                "Hide sliders"
            } else {
                "Show sliders"
            })
            .clicked()
        {
            self.sliders = !self.sliders;
        }
        if self.sliders {
            self.position_sliders(ui, info);
        }
        // Keep text drafts independent of the sliders for precise input.
        let valid = self.offset_fields(ui, info);
        if before != self.offset {
            self.dirty = true;
            self.mode = Mode::Adjust;
        }
        if self.dirty {
            self.rebuild();
        }
        let count = self.plan.moves.len();
        let blocked = self.plan.blocked.len();
        let unchanged = self.selected.len().saturating_sub(count + blocked);
        let summary = if unchanged > 0 {
            format!("{count} ready, {unchanged} unchanged")
        } else {
            format!("{count} ready")
        };
        if blocked > 0 {
            ui.text(format!("{summary}, {blocked} blocked in red."))
                .bold()
                .color(WARNING);
            let (&id, why) = self.plan.blocked.first_key_value().unwrap();
            ui.text(format!("{}  {why}", label(&self.selected[&id])))
                .small();
        } else if let Some(step) = self.plan.moves.first() {
            ui.text(format!(
                "{summary}. First tile ({}, {}), height {:.2}",
                step.tile.x, step.tile.y, step.height
            ))
            .bold();
        } else {
            ui.text("Choose a new position to preview the move.")
                .small();
        }
        if count > 0 && self.automatic && self.offset.stack && self.helper.is_none() {
            ui.text("Move here applies the preview. Stop keeps confirmed moves.")
                .small();
        }
        if count > self.ghost_limit() {
            ui.text(format!(
                "Purple marks starting tiles. Yellow marks {} destinations without ghosts.",
                count - self.ghost_limit()
            ))
            .small();
        }
        if !self.offset.stack && !self.terrain.known() {
            ui.text("Estimated stacking. Re-enter to check blocked tiles.")
                .small();
        }
        ui.row(|ui| {
            let can = valid && count > 0 && self.mode == Mode::Adjust;
            ui.enabled(can, |ui| {
                let mut question = format!(
                    "Move {} to the previewed positions?",
                    crate::count(count, "item")
                );
                if blocked > 0 {
                    question.push_str(&format!(
                        " {} will stay in place.",
                        crate::count(blocked, "red item")
                    ));
                }
                if self.offset.stack {
                    if self.helper.is_some() {
                        question.push_str(" The stack tile will be moved and returned.");
                    } else if self.options.drop_spare {
                        question.push_str(&format!(
                            " Drop a {} stack tile and pick it up afterwards.",
                            self.options.stack_label()
                        ));
                    } else {
                        question.push_str(" Use a stack tile from the room.");
                    }
                }
                question.push_str(" Stopping leaves completed moves in place.");
                // The pinned preview is the review. Partials and manually borrowed helpers still require a dialog.
                let direct = blocked == 0
                    && ((self.quick && self.selected.len() == 1 && !self.offset.stack)
                        || (self.automatic && self.offset.stack && self.helper.is_none()));
                let agreed = ui.id(("move", self.revision), |ui| {
                    let button = ui.button("Move here");
                    if direct {
                        button.tip("Move all previewed items now").clicked()
                    } else {
                        button.confirm(question).clicked()
                    }
                });
                if agreed && can {
                    self.apply();
                }
            });
            if self.mode == Mode::Aim {
                if ui.link("Pin preview").clicked() {
                    self.mode = Mode::Adjust;
                }
            } else if ui.link("Pick destination").clicked() {
                self.edits = Default::default();
                self.mode = Mode::Aim;
            }
            if ui.link("Reset").clicked() {
                self.edits = Default::default();
                self.mode = Mode::Adjust;
                self.offset = Offset {
                    stack: self.offset.stack,
                    ..Default::default()
                };
                self.rebuild();
            }
        });
        ui.row(|ui| {
            if ui.link("Edit selection").clicked() {
                self.edit_selection(false);
            }
            if ui.link("Cancel move").clicked() {
                self.cancel();
            }
        });
    }
}
