//! Paste controls. Drawing the room overlay is handled separately.
use super::*;
use crate::restore::{Decision, Match, Problem, Recovery, VariableAction};

const ACTIVATION: &str =
    "Continuing may activate unfinished WIREDs, even with a temporary condition.";

fn placement_controls(
    ui: &mut Ui,
    issue: Problem,
    run: &mut Run,
    preset: &Preset,
) -> Option<Decision> {
    ui.text(issue.label(preset)).bold();
    ui.text(issue.location()).small();
    let reason = run.paused.as_deref()?;
    if run.recovery != Recovery::Normal {
        match recovery_controls(ui, run.recovery, reason) {
            errors::Action::Retry => return Some(Decision::Retry),
            errors::Action::Skip => return Some(Decision::Skip),
            errors::Action::Wait => {}
        }
    } else {
        errors::reason(ui, reason);
    }
    if issue.prompt {
        ui.text("Close the BC prompt before switching sources.")
            .small();
    } else if issue.sent && issue.alternative.is_some() {
        ui.text("Switching waits for late arrivals before trying the other source.")
            .small();
    }
    if issue.ordinary {
        ui.toggle("Remember my choice for this paste", run.remember_choice());
    }
    let mut choice = None;
    ui.row(|ui| {
        if run.recovery == Recovery::Normal && ui.button("Retry").clicked() {
            choice = Some(Decision::Retry);
        }
        if let Some(switch) = issue.alternative {
            let label = if switch == Decision::Inventory {
                "Use inventory"
            } else {
                "Use Builders' Club"
            };
            if ui.button(label).clicked() {
                choice = Some(switch);
            }
        }
        if run.recovery == Recovery::Normal && issue.can_skip && ui.button("Skip").clicked() {
            choice = Some(Decision::Skip);
        }
    });
    choice
}

// These choices never inherit the automatic skip setting.
fn recovery_controls(ui: &mut Ui, mode: Recovery, reason: &str) -> errors::Action {
    let (retry, accept, warning) = match mode {
        Recovery::Normal => return errors::Action::Wait,
        Recovery::Obstruction | Recovery::ExistingTrigger => {
            ("Retry", "Continue anyway", ACTIVATION)
        }
        Recovery::Ambiguous => (
            "Recheck",
            "Skip",
            "Skip leaves uncertain items unlinked. Check the tile and any stack tile yourself.",
        ),
        Recovery::TriggerDrop => (
            "Retry",
            "Skip",
            "A late trigger may stay parked. Check the trigger area after pasting.",
        ),
        Recovery::TriggerMove => (
            "Retry",
            "Skip",
            "This trigger may stay parked. Check its position after pasting.",
        ),
        Recovery::Condition => (
            "Retry",
            "Skip",
            "A late condition may stay in the room. Skipping can leave triggers active.",
        ),
        Recovery::LeavePlacement => (
            "Retry",
            "Skip",
            "Skipping can leave furniture or a stack tile out of place.",
        ),
        Recovery::ReturnHelper | Recovery::ReturnSnapshot => (
            "Retry",
            "Leave in place",
            "You may need to return the furniture or stack tile yourself.",
        ),
    };
    errors::reason(ui, reason);
    ui.text(warning).small();
    let mut action = errors::Action::Wait;
    ui.row(|ui| {
        if ui.button(retry).clicked() {
            action = errors::Action::Retry;
        } else if ui.button(accept).clicked() {
            action = errors::Action::Skip;
        }
    });
    action
}

fn variable_choice(ui: &mut Ui, name: &str, class: &str, state: Match) -> Option<VariableAction> {
    ui.text(format!("{name} · {}", crate::labels::wired(class)))
        .bold()
        .tip(class);
    ui.text("The new box stays unconfigured. Choose how to handle WIREDs that use this variable.")
        .small();
    match state {
        Match::Checking => {
            ui.text("Checking room variables…").small();
        }
        Match::Unavailable => {
            ui.text("Could not verify the room variables.");
        }
        Match::Mismatch => {
            ui.text("Reuse requires one variable with the exact same name and type.");
        }
        Match::Exact => {}
    }
    let mut choice = None;
    ui.row(|ui| {
        if ui.button("Skip linked WIREDs").clicked() {
            choice = Some(VariableAction::Skip);
        }
        if matches!(state, Match::Exact) {
            if ui.button("Use existing variable").clicked() {
                choice = Some(VariableAction::Reuse);
            }
        } else if !matches!(state, Match::Checking) && ui.button("Check again").clicked() {
            choice = Some(VariableAction::Check);
        }
    });
    choice
}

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
                ui.text(crate::mover::Replacement::floor_error(
                    &crate::labels::named(&f.class_name),
                    at,
                ))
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
                self.reader.as_ref().unwrap().progress().status(
                    ui,
                    "Reading JSON",
                    &mut self.eta,
                    false,
                );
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
                ui.text("Checking Builders' Club…");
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
                        ui.text(format!("{count} x {}", crate::labels::named(code)))
                            .small()
                            .tip(code);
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
            let n = crate::walls::page(ui, &mut self.missing_page, self.cart.missing.len());
            ui.list((25 * self.cart.missing.len() as u32).clamp(26, 118), |ui| {
                for missing in self.cart.missing.iter().skip(self.missing_page).take(n) {
                    ui.text(crate::labels::shortage(missing)).tip(missing);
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
                self.refresh(club);
            }
        });
    }

    fn preset_information(&self, ui: &mut Ui) {
        let area = match (self.cart.width, self.cart.height) {
            (1, 1) => "1 tile".to_owned(),
            (w, h) => format!("{w} × {h} tiles"),
        };
        let contents = crate::contents(self.cart.items.len(), self.recipe.saves);
        ui.text(format!("{area}, {contents}")).bold();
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
            ui.text("Uses inventory when BC cannot lend an item or runs out of slots.")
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
        if self.direct {
            ui.text("Ready on the existing surface. No stack tile needed.")
                .small();
        }
        if self.stage == Stage::Ready && !self.direct {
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
        }
    }

    fn preview_ui(&mut self, ui: &mut Ui, club: &mut Club, style: Style) {
        if self.replacement.is_none() {
            let turns = crate::turn_controls(ui, self.rotation.turns);
            if let Err(why) = self.turn(turns) {
                self.message = why;
            }
        }
        let note = self.partial_note();
        if !note.is_empty() {
            ui.text(&note).bold();
        }
        if self.cart.club_count > 0 && club.remaining().is_none() {
            ui.text("BC allowance unconfirmed.").small();
        }
        if self.skipped_foreign_links {
            ui.text("Skipped links to furniture in other rooms.")
                .small();
        }
        if ui
            .link(if self.show_info {
                "Hide information"
            } else {
                "Advanced information"
            })
            .clicked()
        {
            self.show_info = !self.show_info;
        }
        if self.show_info {
            self.preset_information(ui);
        }
        ui.separator();
        if !self.direct
            && self.options.drop_spare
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
        if self.stage == Stage::Ready
            && let Some(review) = self.trigger_review
            && self.picker == Picking::None
        {
            ui.title("Paste paused");
            ui.text("Trigger area blocked").bold();
            match recovery_controls(ui, review, &self.message) {
                errors::Action::Wait => {
                    if ui.button("Review placement").clicked() {
                        self.trigger_review = None;
                    }
                }
                choice => {
                    if matches!(choice, errors::Action::Skip) {
                        if review == Recovery::ExistingTrigger {
                            self.accepted_trigger = true;
                        } else {
                            self.accepted_area = true;
                        }
                    }
                    if let Err(why) = self.begin(club) {
                        self.message = why;
                    }
                }
            }
            return true;
        }
        let Some(title) = self.paused_review() else {
            return false;
        };
        ui.title("Paste paused");
        ui.text(title).bold();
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
            progress.status(ui, label, &mut self.eta, true);
        } else {
            progress.show(ui, label, &mut self.eta, run.paused.is_some());
        }
        let removed = run.lost_item();
        let duplicate = run.choosing_variable();
        let issue = run.problem(&self.preset, &self.recipe, &self.cart, self.options.source);
        if issue.is_none()
            && !removed
            && !duplicate
            && run.error_code.is_none()
            && run.variable_skip_hint().is_none()
            && let Some(reason) = &run.paused
        {
            let context = crate::labels::describe(
                &run.status(&self.recipe, &self.preset),
                run.active_code(&self.recipe, &self.preset),
            );
            if !reason.starts_with(&context) {
                ui.text(context).small();
            }
        }
        if !run.stopping
            && run.paused.is_none()
            && let Some(code) = run.active_code(&self.recipe, &self.preset)
        {
            ui.text(crate::labels::named(code)).small().tip(code);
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
            && (removed || duplicate || can_skip || run.always_skip || run.skipped > 0)
        {
            ui.text("After a skip, triggers still move and may activate incomplete WIREDs.")
                .small();
        }
        if let Some(issue) = issue {
            if let Some(action) = placement_controls(ui, issue, run, &self.preset) {
                run.decide(issue, action, &self.preset, &self.recipe, &self.cart);
            }
        } else if let Some((name, class, state)) = run.variable_prompt(&self.preset, &self.recipe) {
            if let Some(choice) = variable_choice(ui, name, class, state) {
                run.choose_variable(&self.preset, &self.recipe, choice);
            }
        } else if !removed
            && run.recovery != Recovery::Normal
            && let Some(reason) = run.paused.as_deref()
        {
            match recovery_controls(ui, run.recovery, reason) {
                errors::Action::Wait => {}
                errors::Action::Retry => run.retry(),
                errors::Action::Skip => run.accept_warning(&self.preset, &self.recipe),
            }
        } else if !removed && (!run.stopping || run.paused.is_some()) {
            if can_skip && let Some(hint) = run.variable_skip_hint() {
                ui.text(hint).small();
            }
            match errors::controls(
                ui,
                run.paused.as_deref(),
                run.error_code.as_mut(),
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
