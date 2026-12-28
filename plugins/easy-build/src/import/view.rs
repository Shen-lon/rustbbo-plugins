//! Paste controls. Drawing the room overlay is handled separately.
use super::*;

impl Import {
    fn spare_alternatives(&mut self, ui: &mut Ui, club: &mut Club) {
        ui.row(|ui| {
            if ui.button("Use room tile").clicked() {
                self.options.drop_spare = false;
                self.refresh(club);
            }
            if !self.recipe.needs_support && ui.button("No tile this time").clicked() {
                self.options.drop_spare = false;
                self.options.stack = None;
                self.refresh(club);
            }
        });
    }

    fn destination_ui(&mut self, ui: &mut Ui, style: Style) {
        if let Some(job) = &self.replacement {
            ui.text(format!(
                "Replacing {} at their original positions.",
                crate::count(job.originals.len(), "item")
            ))
            .bold();
            if self.stage == Stage::Ready
                && let Some(&i) = self.ground.blocked.first()
            {
                let f = &self.preset.furni[i];
                let at = (job.origin.x + f.location.x, job.origin.y + f.location.y).into();
                ui.text(crate::mover::Replacement::floor_error(&f.class_name, at))
                    .bold()
                    .color(Color::rgb(157, 35, 37));
                return;
            }
            if job
                .originals
                .iter()
                .any(|f| placement::floor_first(&f.class.code))
            {
                ui.text("With pickup enabled, each unstackable original is picked up before its replacement. Other originals wait for verification.").small();
            } else {
                ui.text("Originals are picked up after all new items are verified.")
                    .small();
            }
            ui.text("Pickup is permanent and may break WIRED links.")
                .small()
                .color(Color::rgb(157, 35, 37));
            return;
        }
        if self.picker == Picking::Origin {
            ui.text("Click a tile or enter X and Y.")
                .bold()
                .color(Color::rgb(20, 88, 111));
        } else if let Some(at) = self.anchor {
            ui.text(format!("Starting tile ({}, {})", at.x, at.y))
                .bold();
        } else {
            ui.text("Starting tile").bold();
        }
        let mut edited = false;
        ui.row(|ui| {
            edited |= ui
                .input("X", &mut self.coords[0])
                .longest(6)
                .placeholder("0")
                .changed();
            edited |= ui
                .input("Y", &mut self.coords[1])
                .longest(6)
                .placeholder("0")
                .changed();
            self.height_field(ui);
        });
        if self.stage == Stage::Ready && !self.ground.blocked.is_empty() {
            ui.text("Red items need empty floor. Clear the space or move the preview.")
                .small()
                .color(Color::rgb(157, 35, 37));
        } else if let Some(why) = self.height_error() {
            ui.text(why).small().color(Color::rgb(157, 35, 37));
        } else if self.stage == Stage::Ready && self.picker == Picking::None {
            if self.adjust.active().is_some() {
                ui.text("Click a destination to pin the preview.").small();
            } else {
                ui.text("Use Move shortcuts or click an axis, then a tile.")
                    .small();
            }
        }
        if edited {
            self.escape();
            self.message.clear();
        }
        let ghosts = preview::use_ghosts(&self.preset.furni, style);
        ui.row(|ui| {
            if self.anchor.is_none() && ui.button("Preview here").clicked() {
                let result = preview::tile(&self.coords[0], &self.coords[1])
                    .and_then(|tile| self.request_origin(tile));
                if let Err(why) = result {
                    self.message = why;
                }
            }
            if self.picker != Picking::Origin {
                let action = if self.anchor.is_some() {
                    "Change location"
                } else {
                    "Pick location"
                };
                if ui.link(action).clicked() {
                    self.pick(Picking::Origin);
                }
            }
            if ghosts
                && ui
                    .link(if self.show_options {
                        "Hide options"
                    } else {
                        "Preview options"
                    })
                    .clicked()
            {
                self.show_options = !self.show_options;
            }
        });
        if ghosts {
            if self.show_options {
                ui.row(|ui| {
                    ui.enabled(self.adjust.lift() == 0., |ui| {
                        ui.toggle("Flat preview", &mut self.flat_ghosts)
                            .tip("Use the current stack height");
                    });
                    ui.enabled(!self.flat_ghosts && style.paint().is_some(), |ui| {
                        ui.toggle("Show heights", &mut self.show_heights);
                    });
                });
            }
        } else {
            ui.text("Large layout. Showing the footprint only.").small();
        }
        if self.stage == Stage::Check {
            ui.text("Checking floor…").small();
        }
    }

    // True means back to the save list. Closing the window alone never aborts
    // a job which the player has already confirmed.
    pub fn view(&mut self, ui: &mut Ui, club: &mut Club, size: &mut String, style: Style) -> bool {
        if self.rules.draft.is_some() && self.can_change_source() {
            self.inventory_rules_ui(ui, club);
            return false;
        }
        if self.floor_wait.is_some() {
            ui.title("Pasting");
            ui.text(if self.reload_pending() {
                "Waiting for the same room to reload..."
            } else {
                "Waiting for the hotel to confirm the floorplan..."
            });
            return false;
        }
        if self.stage == Stage::Drop && self.dropping.is_none() {
            if let Some(at) = self.work_origin() {
                ui.text(format!("Temporary floor starts at ({}, {}). A stack tile used there will be picked up after pasting.",at.x,at.y)).small();
            }
            match crate::stacker::recovery(ui, size, &mut self.message, self.options.drop_spare) {
                crate::stacker::Action::Wait => {}
                crate::stacker::Action::Abort => {
                    if self.using_saved_position() || self.run.is_some() {
                        self.finish(true);
                    } else {
                        return true;
                    }
                }
                crate::stacker::Action::Done(code) => {
                    if let Err(why) = self.manual_tile(code, club) {
                        self.message = why;
                    }
                }
            }
            return false;
        }
        if self.replacement.is_some() {
            ui.title(match self.stage {
                Stage::End => "Replacement summary",
                Stage::PrepareSpare | Stage::Drop | Stage::Run | Stage::Return => {
                    "Placing replacements"
                }
                _ => "Replacement preview",
            });
            if self.replacement_footprint_only(style) && !self.placing() && self.stage != Stage::End
            {
                ui.text("Footprint only. Check the ghost limit or select up to 2,000 originals.")
                    .small();
            }
        } else {
            ui.title(match self.stage {
                Stage::Whole => "Paste room",
                Stage::Check if self.using_saved_position() => "Pasting",
                Stage::Preview | Stage::Check | Stage::Ready => "Paste preview",
                Stage::PrepareSpare | Stage::Drop | Stage::Run | Stage::Return => "Pasting",
                Stage::End => "Paste summary",
                Stage::Missing => "Paste",
                Stage::Inventory | Stage::Stock | Stage::Allocate if self.reusing => {
                    "Paste preview"
                }
                _ => "Checking furniture",
            });
        }
        if self.can_change_source() && !self.preset.furni.is_empty() {
            // A preview override is local to this job. Settings supply the next default.
            let mut selected = self.selected_options().source.label().to_string();
            ui.id("layout-source", |ui| Source::picker(ui, &mut selected));
            self.sync_options(
                Options {
                    source: Source::parse(&selected),
                    ..self.selected_options()
                },
                club,
            );
        }
        if self.can_choose_types() {
            let mut opening = false;
            ui.row(|ui| {
                opening = ui.link("Force inventory by type").clicked();
                if !self.rules.selected.is_empty() {
                    ui.text(format!("({})", self.rules.selected.len())).small();
                }
            });
            if opening {
                self.open_inventory_rules();
                return false;
            }
        }
        if self.replacement.is_none() && !self.in_preview() && !self.placing() {
            ui.text(&self.file).small();
        }
        match self.stage {
            // Check the allocation before a changed inventory could let a
            // whole-room paste edit the floorplan without the forced items.
            Stage::Whole if self.rules.recheck => self.refresh(club),
            Stage::Whole => self.whole_ui(ui),
            Stage::Check if self.using_saved_position() => {
                ui.text("Checking the room...");
            }
            Stage::Reading => {
                ui.progress("Reading JSON", self.reader.as_ref().unwrap().fraction());
            }
            Stage::Partial | Stage::Plan | Stage::Prepare | Stage::Validate => {
                ui.text("Checking placements and WIRED links…");
            }
            Stage::Inventory | Stage::Stock | Stage::Allocate if self.reusing => {
                ui.text(if self.inventory_wait.is_some() {
                    "Waiting for inventory to load…"
                } else {
                    "Preparing the preview…"
                });
            }
            Stage::Inventory | Stage::Stock | Stage::Allocate => {
                ui.text(match self.options.source {
                    Source::Owned => "Checking inventory only…",
                    Source::Club => "Checking Builders' Club only…",
                    Source::PreferClub => "Checking Builders' Club first, then inventory…",
                    Source::PreferOwned => "Checking inventory first, then Builders' Club…",
                });
            }
            Stage::Club => {
                ui.text(&self.club_status);
            }
            Stage::Missing => self.missing_ui(ui, club),
            Stage::Preview | Stage::Check | Stage::Ready => self.preview_ui(ui, club, style),
            Stage::PrepareSpare | Stage::Drop => self.drop_ui(ui),
            Stage::Run => self.progress_ui(ui),
            Stage::Return => {
                ui.text("Finishing…");
            }
            Stage::End => {
                if self.color_deadline.is_some() {
                    ui.text("Waiting for color confirmation before pickup…");
                    return ui.link("Keep originals").clicked();
                }
                if !self.preset.wall_items.is_empty() && !self.whole.custom_position {
                    self.wall_list(ui);
                }
                if self.whole.failed
                    && let Some(plan) = &self.preset.floorplan
                    && ui.button("Copy floorplan").clicked()
                {
                    Clipboard.write(&plan.map);
                    Chat.notice("Original floorplan copied.");
                }
                if let Some(run) = &mut self.run {
                    run.colors.show(ui);
                }
                if self.complete()
                    && let Some(job) = &self.replacement
                    && job.remaining() > 0
                {
                    ui.title("Review originals");
                    ui.text("Pickup is permanent and may break WIRED links.")
                        .color(Color::rgb(157, 35, 37));
                    if !self.run.as_ref().is_some_and(|r| r.colors.ready()) {
                        ui.text("Review colors before collecting any originals.")
                            .small();
                    } else if ui
                        .button(format!(
                            "Pick up {}",
                            crate::count(job.remaining(), "original")
                        ))
                        .clicked()
                    {
                        self.collect_confirmed = true;
                        return false;
                    }
                    if ui.link("Keep originals").clicked() {
                        return true;
                    }
                }
                if self.replacement.is_none()
                    && self.complete()
                    && ui
                        .button("Paste again")
                        .tip("Paste this save again")
                        .clicked()
                {
                    self.again(club);
                    return false;
                }
            }
        }
        if self.stage != Stage::Return && !self.message.is_empty() {
            ui.text(&self.message);
        }
        let back = !self.placing()
            && ui
                .link(if self.replacement.is_some() {
                    "Edit replacement"
                } else {
                    "Back"
                })
                .clicked();
        if back {
            self.clear_ghosts();
            club.cancel();
        }
        back
    }

    pub(super) fn wall_list(&mut self, ui: &mut Ui) {
        ui.title("Wall items");
        if !self.preset.wall_positions.is_empty()
            && ui.button("Review saved wall positions").clicked()
        {
            self.wall_restore
                .open(self.room, &self.preset.wall_positions);
        }
        ui.text("For manual placement, choose a source and click the wall.")
            .small();
        let n = crate::walls::page(ui, &mut self.wall_page, self.preset.wall_items.len());
        ui.list(115, |ui| {
            for (code, count) in self.preset.wall_items.iter().skip(self.wall_page).take(n) {
                ui.id(code.clone(), |ui| {
                    ui.row(|ui| {
                        ui.text(format!("{count} x {code}")).small();
                        if ui.button("Inventory").clicked() {
                            self.message = crate::walls::place(code, true);
                        }
                        if ui.button("BC").clicked() {
                            self.message = crate::walls::place(code, false);
                        }
                    });
                });
            }
        });
    }

    fn missing_ui(&mut self, ui: &mut Ui, club: &mut Club) {
        if self.options.source == Source::Owned {
            ui.text("Using inventory only.").small();
        } else if !self.club_status.is_empty() {
            ui.text(&self.club_status).small();
        }
        if self.cart.forced_missing {
            ui.text("Not enough inventory for the selected types.")
                .bold();
        } else if self.cart.capacity_shortage > 0 {
            ui.text(format!(
                "Builders' Club needs {} more free slots.",
                self.cart.capacity_shortage
            ))
            .bold();
        } else if self.message.is_empty() {
            ui.text("Missing furniture").bold();
        } else {
            ui.text("Availability check incomplete").bold();
        }
        if !self.cart.missing.is_empty() {
            ui.list((25 * self.cart.missing.len() as u32).clamp(26, 118), |ui| {
                for missing in self.cart.missing.iter().take(100) {
                    ui.text(missing);
                }
                if self.cart.missing.len() > 100 {
                    ui.text(format!(
                        "And {} other classes.",
                        self.cart.missing.len() - 100
                    ));
                }
            });
        }
        if self.cart.spare_missing {
            ui.text("No spare? Choose another option just for this paste.")
                .small();
            self.spare_alternatives(ui, club);
        } else {
            ui.text("Change the furniture source above or check Settings.")
                .small();
        }
        let shortage = !self.cart.unavailable.is_empty() || self.cart.spare_missing;
        let available = self.preset.furni.len() - self.cart.unavailable.len();
        if shortage {
            if available == 0 {
                ui.text("No items are available to paste.").bold();
            } else if self.cart.unavailable.is_empty() {
                ui.text("All items are available except the spare.").small();
            } else {
                ui.text(format!(
                    "{available} of {} items available to paste.",
                    self.preset.furni.len()
                ))
                .small();
            }
        }
        ui.row(|ui| {
            if shortage && self.replacement.is_none() && !self.cart.forced_missing {
                ui.enabled(available > 0, |ui| {
                    if ui.button("Paste the preset anyway").clicked() && available > 0 {
                        self.stage = Stage::Partial;
                    }
                });
            }
            if ui.button("Check again").clicked() {
                if self.selected_options().source != Source::Owned {
                    club.invalidate();
                }
                self.refresh(club);
            }
        });
    }

    fn preview_ui(&mut self, ui: &mut Ui, club: &mut Club, style: Style) {
        if self.replacement.is_none() {
            let turns = crate::turn_controls(ui, self.rotation.turns);
            if let Err(why) = self.turn(turns) {
                self.message = why;
            }
        }
        let area = match (self.cart.width, self.cart.height) {
            (1, 1) => "1 tile".to_owned(),
            (w, h) => format!("{w} × {h} tiles"),
        };
        let contents = crate::contents(self.cart.items.len(), self.recipe.saves);
        ui.text(format!("{area}, {contents}")).bold();
        let note = self.partial_note();
        if !note.is_empty() {
            ui.text(&note).bold();
        }
        let loans = self.cart.permanent_loans();
        let owned = self.cart.items.len() - loans;
        let mut summary = match self.options.source {
            Source::PreferClub | Source::Club => format!("{loans} from BC, {owned} from inventory"),
            _ if loans > 0 => format!("{owned} from inventory, {loans} from BC"),
            _ => format!("{owned} from inventory"),
        };
        if let Some(spare) = &self.cart.spare
            && !self.direct
        {
            summary.push_str(match spare {
                crate::supply::Supply::Club(_) => " · includes stack tile from BC",
                crate::supply::Supply::Owned(_) | crate::supply::Supply::ByKind(_) => {
                    " · includes stack tile from inventory"
                }
            });
        }
        ui.text(summary).small();
        if self.options.source == Source::PreferClub && owned > 0 && self.rules.selected.is_empty()
        {
            ui.text("Inventory fallback for items without a verified BC offer or free slot.")
                .small();
        }
        if self.cart.club_count > 0 && club.remaining().is_none() {
            ui.text("BC allowance unconfirmed.").small();
        }
        if self.skipped_foreign_links {
            ui.text("Skipped links to furniture in other rooms.")
                .small();
        }
        let outside = self.preset.outside_count();
        if outside > 0 {
            ui.text(format!(
                "Keeping {} in this room.",
                crate::count(outside, "outside link")
            ))
            .small();
        }
        ui.separator();
        if self.direct {
            ui.text("Ready on the existing surface. No stack tile needed.")
                .small();
        } else if self.options.drop_spare
            && self.cart.spare.is_none()
            && (!self.automatic || self.stage == Stage::Ready)
        {
            ui.text(format!(
                "No spare {} stack tile. You can place one when you paste.",
                self.options.stack_label()
            ))
            .small();
            self.spare_alternatives(ui, club);
        }
        self.destination_ui(ui, style);
        if self.stage == Stage::Ready {
            if self.options.stack.is_some() && !self.options.drop_spare {
                if self.picker == Picking::Helper {
                    ui.text("Select stack tile").bold();
                    ui.text(format!(
                        "Choose {} outside the layout.",
                        self.options.stack_label()
                    ))
                    .small();
                } else if self.picker != Picking::Area {
                    ui.row(|ui| {
                        if ui.link("Change stack tile").clicked() {
                            self.pick(Picking::Helper)
                        }
                        if let Some(t) = self.parking {
                            ui.text(format!("Returns to ({}, {})", t.x, t.y)).small();
                        } else {
                            ui.text(self.options.stack_label()).small();
                        }
                    });
                }
            } else if self.recipe.needs_support && self.options.stack.is_none() {
                ui.text("Choose a stack tile in Settings to fit triggers under furniture.")
                    .bold();
            }
            if self.recipe.trigger_count > 0 || (self.options.drop_spare && !self.direct) {
                ui.separator();
                let count = self.recipe.trigger_count;
                if let Some(stage) = &self.staging
                    && let Some(t) = stage.anchor()
                {
                    ui.text(format!(
                        "Triggers at ({}, {}), height {:.2}",
                        t.x, t.y, stage.height
                    ))
                    .small();
                }
                if self.options.drop_spare
                    && let Some(t) = self.parking
                {
                    ui.text(format!("Stack tile at ({}, {})", t.x, t.y)).small();
                }
                if self.picker == Picking::Area {
                    ui.text("Click an empty spot for the triggers.")
                        .bold()
                        .color(Color::rgb(20, 88, 111));
                    if count > 1 && self.options.stack.is_none() {
                        ui.text(format!(
                            "Choose {count} connected squares at the same height."
                        ))
                        .small();
                    }
                } else if self.picker == Picking::None
                    && count > 0
                    && ui.link("Move trigger area").clicked()
                {
                    self.pick(Picking::Area)
                }
            }
            if self.picker == Picking::None
                && self.adjust.active().is_none()
                && self.ground.blocked.is_empty()
                && self.height_error().is_none()
                && (self.options.drop_spare
                    || self.options.stack.is_none()
                    || self.parking.is_some())
                && (!self.recipe.needs_support || self.options.stack.is_some())
                && (self.recipe.trigger_count == 0 || self.staging.is_some())
            {
                if self.recipe.saves > 0 {
                    ui.text("Close open WIRED editors before pasting.").small();
                }
                if self.replacement.is_some() {
                    ui.row(|ui| {
                        if ui.button("Replace & pick up originals").clicked() {
                            self.begin_replacement(club, true);
                        } else if ui
                            .button("Place only")
                            .tip("Keep the originals in the room")
                            .clicked()
                        {
                            self.begin_replacement(club, false);
                        }
                    });
                } else {
                    ui.row(|ui| {
                        if ui.button("Paste here").clicked() && let Err(why) = self.begin(club) {
                            self.message = why;
                        }
                        ui.toggle("Repeat paste", &mut self.repeat)
                            .tip("Open a new preview after each successful paste. You still choose each destination.");
                    });
                }
            }
        }
    }

    fn drop_ui(&mut self, ui: &mut Ui) {
        if self.stopping_drop {
            ui.text("Waiting for the stack tile before stopping...");
        } else {
            if let Some(drop) = self.dropping.as_ref().filter(|d| d.sent()) {
                ui.text(drop.stack_progress());
            } else {
                ui.text("Preparing the stack tile...");
            }
            if ui.button("Stop pasting").clicked() {
                if self.dropping.as_ref().is_some_and(Placement::sent) {
                    self.stopping_drop = true;
                } else {
                    self.dropping = None;
                    self.finish(true);
                }
            }
        }
    }

    fn paused_review(&self) -> Option<&'static str> {
        let run = self.run.as_ref()?;
        if self.stage != Stage::Run || run.paused.is_none() {
            return None;
        }
        run.review(&self.recipe, &self.preset)
    }

    // A paused operation owns the main panel until reviewed. Return true
    // whenever we drew a prompt, even if a click just resolved it.
    pub(crate) fn issue_view(&mut self, ui: &mut Ui, club: &mut Club) -> bool {
        if self.stage == Stage::Ready && self.trigger_review && self.picker == Picking::None {
            ui.title("Paste paused");
            ui.text("Trigger area blocked").bold();
            ui.text(&self.message);
            ui.text("Clear the area before retrying or choose a new spot in the preview.")
                .small();
            ui.row(|ui| {
                if ui.button("Retry").clicked() {
                    if let Err(why) = self.begin(club) {
                        self.message = why;
                    }
                } else if ui.button("Review placement").clicked() {
                    self.trigger_review = false;
                }
            });
            return true;
        }
        let Some(title) = self.paused_review() else {
            return false;
        };
        ui.title("Paste paused");
        ui.text(title).bold();
        if !self.run.as_ref().is_some_and(|run| run.lost_item()) {
            ui.text("Fix the problem in the room, then choose Retry. Closing this window keeps the paste paused.").small();
        }
        self.progress_ui(ui);
        true
    }

    fn progress_ui(&mut self, ui: &mut Ui) {
        let review = self.paused_review().is_some();
        let run = self.run.as_mut().unwrap();
        let label = if run.stopping {
            "Stopping safely"
        } else if run.paused.is_some() {
            "Paused"
        } else {
            "Progress in steps"
        };
        let progress = run.progress(&self.recipe);
        if run.stopping {
            progress.status(ui, label);
        } else {
            progress.show(ui, label);
        }
        let removed = run.lost_item();
        if !removed && let Some(reason) = &run.paused {
            let context = run.status(&self.recipe, &self.preset);
            if !reason.starts_with(&context) {
                ui.text(context).small();
            }
        }
        let can_skip = run.can_skip();
        if removed {
            if let Some(reason) = &run.paused {
                ui.text(reason);
            }
            ui.text(
                "Continue skips missing furniture and any remaining WIRED settings that need it.",
            );
        }
        if !run.stopping
            && self.recipe.trigger_count > 0
            && (removed || can_skip || run.always_skip || run.skipped > 0)
        {
            ui.text("After a skip, triggers still move and may activate incomplete WIREDs.")
                .small();
        }
        if !removed && (!run.stopping || run.paused.is_some()) {
            match errors::controls(
                ui,
                run.paused.as_deref(),
                (!review).then_some(&mut run.always_skip),
                true,
                can_skip,
            ) {
                errors::Action::Retry => run.retry(),
                errors::Action::Skip => {
                    run.skip(&self.preset, &self.recipe);
                }
                errors::Action::Wait => {}
            }
        }
        let mut stop = false;
        ui.row(|ui| {
            if removed && ui.button("Continue").clicked() {
                run.continue_without_removed(&self.preset, &self.recipe);
            }
            stop = ui
                .button(if run.stopping {
                    "Stop immediately"
                } else {
                    "Stop pasting"
                })
                .clicked();
        });
        if stop {
            if self.kit.busy() && !self.kit.releasing_idle() {
                run.stopping = true;
                run.paused = None;
            } else if run.cancel() {
                self.finish(true);
            }
        }
    }
}
