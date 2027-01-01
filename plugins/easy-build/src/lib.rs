mod area;
mod bindings;
mod building;
mod club;
mod colors;
mod copy;
mod decode;
mod details;
mod editor;
mod errors;
mod export;
mod filter;
mod floorplan;
mod import;
#[cfg(test)]
mod import_tests;
mod inspect;
mod labels;
mod library;
mod markers;
mod mover;
mod pace;
mod placement;
mod plan;
mod pose;
mod preset;
mod preview;
mod progress;
mod reader;
mod restore;
mod save;
#[cfg(test)]
mod selected_tile_test;
mod shortcuts;
mod sleep;
mod space;
mod stacker;
mod staging;
mod style;
mod subvariables;
mod supply;
mod terrain;
#[cfg(test)]
mod tests;
mod walls;
mod wired_tools;
use area::Area;
use copy::Snapshot;
use export::Export;
#[cfg(test)]
use export::Step;
use plugins::prelude::*;
#[cfg(test)]
use preset::{Details, Index};

fn turn_controls(ui: &mut Ui, mut turns: u8) -> u8 {
    ui.row(|ui| {
        if ui.button("Turn left").clicked() {
            turns = (turns + 3) % 4;
        }
        ui.text(format!("{}°", turns as u16 * 90));
        if ui.button("Turn right").clicked() {
            turns = (turns + 1) % 4;
        }
    });
    turns
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn contents(items: usize, wired: usize) -> String {
    let mut label = count(items, "item");
    if wired > 0 {
        label.push_str(&format!(", {wired} WIRED"));
    }
    label
}

enum LayoutSource {
    Library,
    Generated,
    Replace(Box<mover::Replacement>),
}

#[plugin]
struct EasyBuild {
    #[skip]
    timer: Timer,
    #[skip]
    expiry: Timer,
    #[skip]
    expiry_at: Option<Duration>,
    #[skip]
    positions: walls::Positions,
    #[default("Prefer Builders' Club")]
    source: String,
    #[default("Automatic")]
    stacking: String,
    #[default("4 × 4")]
    stack_size: String,
    #[default(200)]
    step_ms: u16,
    #[default(true)]
    selection_bar: bool,
    #[default(true)]
    fade_windows: bool,
    #[skip]
    dimmed: bool,
    #[skip]
    fade_timer: Timer,
    #[skip]
    advanced: bool,
    #[skip]
    last_advance: Option<Duration>,
    #[skip]
    library: library::Library,
    #[skip]
    copy_eta: progress::Eta,
    #[skip]
    tool: building::Tool,
    #[skip]
    held_nudge: Option<shortcuts::HeldNudge>,
    #[skip]
    next_tab: Option<&'static str>,
    #[skip]
    changing_settings: bool,
    #[skip]
    active_tab: Option<&'static str>,
    #[skip]
    last_pages: [Option<&'static str>; 3],
    #[skip]
    links: wired_tools::Tools,
    ghost_style: style::Style,
    class_filter: filter::ClassFilter,
    #[skip]
    settings_picker: filter::SettingsPicker,
    #[skip]
    mover: mover::Mover,
    #[skip]
    importing: Option<Box<import::Import>>,
    #[skip]
    prepared: Option<Box<import::Prepared>>,
    #[skip]
    club: club::Club,
    #[skip]
    save_request: Option<copy::SaveRequest>,
    #[skip]
    label: String,
    #[skip]
    room_style: floorplan::RoomStyle,
    #[skip]
    copy_door: Option<floorplan::Entrance>,
    #[skip]
    wired_read: Option<bool>,
    #[skip]
    snapshot: Option<(i32, Snapshot)>,
    #[skip]
    job: Option<Export>,
    #[skip]
    status: String,
    #[skip]
    last: String,
    #[skip]
    latest: Vec<u8>,
    #[skip]
    duplicating: bool,
}

impl EasyBuild {
    // Let Rustbbo place a carried stack tile even if a Replace picker is on.
    fn dropping_stack_tile(&self) -> bool {
        self.mover.wants_replace()
            && Inventory
                .carried()
                .as_ref()
                .and_then(|item| item.class())
                .is_some_and(|class| placement::stack_size(&class.code).is_some())
    }

    fn observe_loan(&mut self, loan: &placement::LoanEvent) {
        if let Some(job) = &mut self.importing {
            job.observe_loan(loan);
        } else {
            self.mover.observe_loan(loan);
        }
    }

    fn handle_click(&mut self, click: &mut Click) {
        self.held_nudge = None;
        if self.dropping_stack_tile() {
            return;
        }
        if self.tool_active() && self.tool.click(&click.target, &self.mover.details) {
            click.cancel();
            return;
        }
        if let Some(include) = self.settings_picker.pick {
            if !matches!(click.target, Target::Window | Target::Nothing) {
                click.cancel();
                if self.class_filter.add_from(&click.target, include) == Some(true)
                    && (if self.mover.copying() {
                        self.class_filter.for_copy
                    } else {
                        self.class_filter.for_move
                    })
                {
                    self.mover.filter_changed(&self.class_filter);
                }
            }
            return;
        }
        if self.changing_settings
            || self.save_request.is_some()
            || self.snapshot.is_some()
            || self.job.is_some()
        {
            return;
        }
        if self
            .mover
            .click(&click.target, click.tile, &mut self.class_filter)
        {
            click.cancel();
            self.preview_replacement();
            return;
        }
        if self
            .importing
            .as_mut()
            .is_some_and(|job| job.choose(&click.target, click.tile))
        {
            click.cancel();
        }
    }

    fn handle_escape(&mut self, press: &mut KeyPress) {
        if self.finish_naming().is_some() {
            press.cancel();
            return;
        }
        if self.active_tab == Some("Replace")
            && !self.changing_settings
            && self.replacement_preview()
        {
            self.clear_paste_preview();
            press.cancel();
            return;
        }
        if self.active_tab == Some("Replace") && self.mover.stop_replace_pick() {
            press.cancel();
            return;
        }
        if self.tool.escape() {
            press.cancel();
            return;
        }
        if self.settings_picker.pick.take().is_some() {
            press.cancel();
            return;
        }
        if self.changing_settings {
            self.close_settings();
            press.cancel();
            return;
        }
        if self.mover.escape() || self.importing.as_mut().is_some_and(|job| job.escape()) {
            press.cancel();
        }
    }

    fn halt(&mut self) {
        self.links.reset();
        self.held_nudge = None;
        self.cancel_save_request();
        self.library.invalidate();
        self.status.clear();
        self.next_tab = None;
        self.advanced = false;
        self.duplicating = false;
        self.tool.disarm();
        let placing =
            self.mover.running() || self.importing.as_ref().is_some_and(|job| job.placing());
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.job = None;
        self.snapshot = None;
        self.copy_door = None;
        self.club.cancel();
        self.clear_paste_preview();
        self.mover.halt();
        self.sync_timers();
        if placing {
            self.notice("Stopped. Check placed items, the stack tile and any temporary floor.");
        }
    }

    fn show_selection_bar(&self) -> bool {
        self.selection_bar
            && matches!(self.active_tab, Some("Move" | "Pick" | "Copy"))
            && !self.changing_settings
            && self.importing.is_none()
            && self.job.is_none()
            && self.snapshot.is_none()
            && self.mover.has_tray()
    }

    fn select_tab(&mut self, tab: &'static str) {
        if self.active_tab == Some(tab) {
            return;
        }
        self.links.hide();
        self.held_nudge = None;
        let leaving_replace = self.active_tab == Some("Replace");
        if leaving_replace {
            if self.replacement_preview() {
                self.clear_paste_preview();
            }
            self.mover.leave_replace();
        }
        self.tool.disarm();
        if matches!(tab, "Paste" | building::TAB | wired_tools::TAB) {
            self.mover.suspend();
        } else {
            let tool = match tab {
                "Copy" => mover::Tool::Save,
                "Pick" => mover::Tool::Pick,
                _ => mover::Tool::Move,
            };
            self.mover.switch_tool(tool, &self.class_filter);
            self.mover.resume_selection(&self.class_filter);
            if leaving_replace && tab == "Move" {
                self.mover.filter_changed(&self.class_filter);
            }
        }
        if tab != "Paste" {
            self.clear_paste_preview();
            self.library.invalidate();
        }
        self.active_tab = Some(tab);
    }

    fn close_settings(&mut self) {
        self.advanced = false;
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.next_tab = self.active_tab;
    }

    fn check_collection(&mut self) {
        if self
            .importing
            .as_mut()
            .is_some_and(|job| job.start_collection(&mut self.mover))
        {
            self.clear_paste_preview();
            self.next_tab = Some("Move");
        }
    }

    fn paste_view(&mut self, ui: &mut Ui) {
        if let Some(job) = self.importing.as_mut() {
            if job.wall_restore.visible() {
                job.wall_restore.view(ui, &self.positions);
                return;
            }
            if job.view(ui, &mut self.club, &mut self.stack_size, self.ghost_style) {
                self.clear_paste_preview();
            } else {
                self.check_collection();
            }
            return;
        }
        match self.library.view(ui, &self.latest, &self.last) {
            Some(library::Action::Preview(choice)) => {
                if let Err(why) = choice.and_then(|choice| self.start_paste(choice)) {
                    self.notice(why);
                }
            }
            Some(library::Action::Refreshed) => self.prepared = None,
            Some(library::Action::Renamed(old, new)) => {
                if self.last == old {
                    self.last.clone_from(&new);
                    self.status.clear();
                }
                self.prepared = None;
                Chat.notice(new);
            }
            Some(library::Action::Deleted(file)) => {
                if self.last == file {
                    self.last.clear();
                    self.status.clear();
                }
                self.prepared = None;
                Chat.notice(format!("Deleted {file}."));
            }
            None => {}
        }
    }

    fn style_changed(&mut self) {
        self.mover.set_style(self.ghost_style);
        if let Some(job) = &mut self.importing {
            job.repaint(self.ghost_style);
        }
    }

    fn notice(&mut self, message: impl Into<String>) {
        self.status = message.into();
        Chat.notice(&self.status);
    }

    fn stop(&mut self, message: &str) {
        if self.job.take().is_some() || self.snapshot.take().is_some() {
            self.notice(message)
        }
    }

    fn ready_room(&self) -> Result<RoomInfo, String> {
        if self.mover.running() {
            return Err("Finish moving furniture first.".into());
        }
        if self.importing.is_some() {
            return Err("Go back before starting another copy or paste.".into());
        }
        if self.job.is_some() || self.snapshot.is_some() {
            return Err("Still copying. Check progress in Ezbuilder.".into());
        }
        Room.info().ok_or_else(|| "Enter a room first.".into())
    }

    fn ready_to_paste(&self) -> Result<RoomInfo, String> {
        let info = self.ready_room()?;
        if !Wired.can_edit() {
            return Err("You need WIRED editing rights in this room.".into());
        }
        Ok(info)
    }

    fn leave_mover(&mut self) {
        self.mover.suspend();
    }

    fn layout_running(&self) -> bool {
        self.snapshot.is_some()
            || self.job.is_some()
            || self.importing.as_ref().is_some_and(|job| job.placing())
    }

    fn replacement_preview(&self) -> bool {
        self.importing
            .as_ref()
            .is_some_and(|job| job.replacement.is_some() && !job.placing())
    }

    fn clear_paste_preview(&mut self) {
        self.held_nudge = None;
        if let Some(mut job) = self.importing.take() {
            job.clear_ghosts();
            self.prepared = job.into_prepared();
            self.club.cancel();
            self.library.invalidate();
        }
        self.changing_settings = false;
        self.settings_picker = Default::default();
    }

    fn start_paste(&mut self, choice: (String, Vec<u8>)) -> Result<(), String> {
        self.start_layout(choice, LayoutSource::Library)
    }
    fn start_layout(
        &mut self,
        (name, bytes): (String, Vec<u8>),
        source: LayoutSource,
    ) -> Result<(), String> {
        let info = self.ready_to_paste()?;
        if !info.can_build() {
            return Err("You need room building rights to paste.".into());
        }
        let opts = supply::Options::from_settings(&self.source, &self.stacking, &self.stack_size);
        let replacement = match source {
            LayoutSource::Library | LayoutSource::Generated => None,
            LayoutSource::Replace(job) => Some(*job),
        };
        let prepared = if replacement.is_none() {
            self.prepared.take()
        } else {
            None
        };
        let mut job =
            import::Import::new(info, opts, name, bytes, self.library.keep_links, prepared)?;
        self.cancel_save_request();
        job.automatic = self.stacking == supply::AUTO;
        job.terrain = self.mover.terrain.clone();
        job.wired_states = replacement.is_none() && self.tool.wired_states;
        job.replacement = replacement;
        if let Some(tile) = job.replacement.as_ref().map(|r| r.origin) {
            job.request_origin(tile)?;
        }
        job.room_style = self.room_style;
        job.resume(&mut self.club)?;
        self.status.clear();
        if job.replacement.is_some() {
            self.mover.hold_replace_preview();
        } else {
            self.leave_mover();
        }
        self.importing = Some(Box::new(job));
        Ok(())
    }

    fn preferences(&mut self, ui: &mut Ui) {
        if self.advanced {
            self.rate_settings(ui);
            return;
        }
        if self
            .class_filter
            .settings(ui, &mut self.settings_picker, self.mover.copying())
        {
            self.mover.filter_changed(&self.class_filter);
        }
        ui.toggle("Selection bar", &mut self.selection_bar)
            .tip("Show your selected furniture above chat on Move, Pick up and Save.");
        ui.toggle("Fade windows while picking", &mut self.fade_windows)
            .tip("Dim all windows while the pointer is over the room.");
        ui.title("Move and paste previews");
        if self.ghost_style.controls(ui) {
            self.style_changed();
        }
        ui.title("Move, Paste and Replace");
        supply::Source::picker(ui, &mut self.source);
        if ui
            .toggle("WIRED Inspect", &mut self.tool.wired_states)
            .tip("Set states with WIRED Inspect when pasting")
            .changed()
        {
            if self.tool.wired_states {
                Wired.ask_variables();
            }
            if let Some(job) = self.importing.as_mut() {
                job.wired_states = job.replacement.is_none() && self.tool.wired_states;
            }
        }
        self.stacking = supply::stacking_label(&self.stacking).into();
        ui.pick_text(
            "Stacking",
            &mut self.stacking,
            &supply::HELPERS.map(String::from),
        );
        if self.stacking != supply::NATURAL {
            ui.pick_text(
                "Stack tile size",
                &mut self.stack_size,
                &supply::SIZES.map(|(label, _)| label.to_string()),
            );
        }
        if let Some(job) = self.importing.as_mut() {
            let options =
                supply::Options::from_settings(&self.source, &self.stacking, &self.stack_size);
            job.set_automatic(self.stacking == supply::AUTO, &mut self.club);
            job.sync_options(options, &mut self.club);
        }
    }
}

#[events]
impl Events for EasyBuild {
    fn place_furni(&mut self, place: &mut PlaceFurni) {
        if self.tool_active() {
            self.tool.placing(place);
            self.wake();
        }
    }
    fn click(&mut self, click: &mut Click) {
        self.handle_click(click);
        if !click.is_cancelled() {
            self.links.clicked(&click.target);
        }
        self.wake();
    }

    fn double_click(&mut self, click: &mut DoubleClick) {
        if self.dropping_stack_tile() {
            return;
        }
        if self.tool_active() && self.tool.captures(&click.target) {
            click.cancel();
            return;
        }
        if self.settings_picker.pick.is_some()
            && !matches!(click.target, Target::Window | Target::Nothing)
        {
            click.cancel();
            return;
        }
        if self.changing_settings
            || self.save_request.is_some()
            || self.snapshot.is_some()
            || self.job.is_some()
        {
            return;
        }
        if self.mover.capturing() && !matches!(click.target, Target::Window) {
            click.cancel();
            return;
        }
        if self
            .importing
            .as_mut()
            .is_some_and(|job| job.choose(&click.target, click.tile))
        {
            click.cancel();
            self.wake();
        }
    }

    fn key_pressed(&mut self, press: &mut KeyPress) {
        self.held_nudge = None;
        if press.key == Key::Escape {
            self.handle_escape(press);
            self.links.check_selection();
            self.wake();
        }
    }

    fn key_released(&mut self, _: &plugins::events::KeyRelease) {
        // The native shortcut callback supplies an action, not the physical
        // key the player bound. Stop on any release, including a modifier.
        self.held_nudge = None;
    }

    fn hover(&mut self, hover: &Hover) {
        self.links.hover(&hover.target);
        if self.reading_links() {
            self.wake();
        }
    }

    #[packets(
        Outgoing::Open,
        Outgoing::BuildersClubPlaceRoomItem,
        Outgoing::UpdateAction,
        Outgoing::UpdateAddon,
        Outgoing::UpdateCondition,
        Outgoing::UpdateSelector,
        Outgoing::UpdateTrigger,
        Outgoing::UpdateVariable
    )]
    fn packet_out(&mut self, packet: &mut PacketOut) {
        if let Some(loan) = placement::LoanEvent::outgoing(packet) {
            self.observe_loan(&loan);
            return;
        }
        if self.job.is_none() || packet.name != Outgoing::Open {
            self.links.outgoing(packet);
        }
    }

    fn wired_variables(&mut self, _: &WiredVariables) {
        // The SDK answers ask_variables only when the player may inspect.
        // Ignore other tools' replies and anything arriving after revocation.
        if self.wired_read.is_none()
            && (self.links.checking()
                || self
                    .job
                    .as_ref()
                    .is_some_and(|job| job.checking_read.is_some()))
        {
            self.inspection_changed(true);
        }
    }

    #[packets(
        Incoming::Items,
        Incoming::ItemAdd,
        Incoming::ItemUpdate,
        Incoming::ItemRemove,
        Incoming::ItemRemoveMultiple,
        Incoming::WiredMovements,
        Incoming::RoomEntryTile,
        Incoming::RoomVisualizationSettings,
        Incoming::FloorHeightMap,
        Incoming::HeightMap,
        Incoming::HeightMapUpdate,
        Incoming::BuildersClubSubscriptionStatus,
        Incoming::BuildersClubFurniCount,
        Incoming::BuildersClubPlacementWarning,
        Incoming::WiredSaveSuccess,
        Incoming::WiredValidationError,
        Incoming::FurniRecolorUpdate,
        Incoming::Objects,
        Incoming::ObjectAdd,
        Incoming::ObjectUpdate,
        Incoming::WiredPermissions,
        Incoming::WiredAllVariablesDiffs,
        Incoming::WiredFurniAction,
        Incoming::WiredFurniAddon,
        Incoming::WiredFurniCondition,
        Incoming::WiredFurniSelector,
        Incoming::WiredFurniTrigger,
        Incoming::WiredFurniVariable
    )]
    fn packet_in(&mut self, packet: &mut PacketIn) {
        if let Some(loan) = placement::LoanEvent::incoming(packet) {
            self.observe_loan(&loan);
            return;
        }
        if packet.name == Incoming::WiredPermissions {
            // Rustbbo 1.4 sends can_modify first, then can_read.
            if let [0 | 1, read @ (0 | 1), ..] = packet.body.as_slice() {
                self.inspection_changed(*read == 1 || Room.info().is_some_and(|r| r.is_mine()));
            }
            return;
        }
        if matches!(
            packet.name,
            Incoming::Items
                | Incoming::ItemAdd
                | Incoming::ItemUpdate
                | Incoming::ItemRemove
                | Incoming::ItemRemoveMultiple
                | Incoming::WiredMovements
        ) {
            self.positions.observe(packet);
            if packet.name == Incoming::WiredMovements
                && let Some(job) = &mut self.importing
            {
                job.ground_changed();
            }
            return;
        }
        if packet.name == Incoming::FurniRecolorUpdate {
            if let Ok(rows) = details::recolors(&packet.body) {
                for (id, rgb) in rows {
                    if let Some(detail) = self.mover.details.get_mut(&id) {
                        for (name, value) in ["r", "g", "b"].into_iter().zip(rgb) {
                            detail.values.insert(name.into(), value.to_string());
                        }
                    }
                    if let Some(job) = &mut self.importing {
                        job.recolored(id, rgb);
                    }
                }
            }
            return;
        }
        self.room_style.observe(packet);
        if packet.name == Incoming::RoomEntryTile && (self.snapshot.is_some() || self.job.is_some())
        {
            self.copy_door = floorplan::Entrance::read(&packet.body);
        }
        self.mover.heights(packet);
        self.club.receive(packet);
        if let Some(job) = self.importing.as_mut() {
            job.receive(packet)
        }
        if matches!(
            packet.name,
            Incoming::Objects | Incoming::ObjectAdd | Incoming::ObjectUpdate
        ) {
            if let Ok(rows) = details::details(packet.name, &packet.body) {
                for d in rows {
                    self.mover.details.insert(d.id, d);
                }
            }
        } else {
            // The exporter owns its matching reply. A manual editor and
            // unrelated replies always pass through to the game.
            let exported = self
                .job
                .as_mut()
                .is_some_and(|job| job.receive(packet.name, &packet.body, Clock.open_for()));
            if exported || self.links.receive(packet) {
                packet.cancel();
            }
            if self.reading_links() {
                self.wake();
            }
        }
    }

    fn room_entered(&mut self, entered: &RoomEntered) {
        if let Some(job) = self.importing.as_mut() {
            job.terrain = self.mover.terrain.clone();
            job.entered_after_floor(&entered.room);
        }
        self.sync_timers();
    }

    fn room_left(&mut self, left: &RoomLeft) {
        self.held_nudge = None;
        self.wired_read = None;
        self.links.reset();
        self.cancel_save_request();
        self.tool = Default::default();
        self.positions.clear();
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.mover.leave_room();
        self.prepared = None;
        self.club.cancel();
        self.club.forget_usage();
        if !self
            .importing
            .as_mut()
            .is_some_and(|job| job.await_return(left.id))
            && let Some(mut job) = self.importing.take()
        {
            job.clear_ghosts();
            self.notice("Paste closed. Check any placed items and the stack tile.");
        }
        self.mover.details.clear();
        self.copy_door = None;
        self.room_style = Default::default();
        self.stop("Copy cancelled because you left the room.");
        self.sync_timers();
    }

    fn furni_removed(&mut self, removed: &FurniRemoved) {
        self.links.removed(removed.furni.id);
        if removed.furni.id.on_wall {
            self.positions.forget(removed.furni.id.number);
        }
        self.mover
            .item_removed(removed.furni.id, &self.class_filter);
        if self.mover.needs_steps() {
            self.wake();
        }
        if let Some(job) = self.importing.as_mut() {
            job.removed(&removed.furni)
        }
        if !removed.furni.id.on_wall {
            self.mover.details.remove(&removed.furni.id.number);
            if self.affects_export(&removed.furni) {
                self.stop("Floor furniture was removed. Restart for a complete copy.");
            }
        }
    }

    fn furni_added(&mut self, added: &FurniAdded) {
        self.links.added(&added.furni);
        if self.reading_links() {
            self.wake();
        }
        self.mover.exclude_new_arrival(added.furni.id);
        self.mover.pickup_room_changed(added.furni.id, true);
        if self.mover.needs_steps() {
            self.wake();
        }
        if self.tool_active() {
            self.tool.added(&added.furni);
        }
        self.mover.added(&added.furni);
        self.mover.invalidate();
        if let Some(job) = self.importing.as_mut() {
            job.added(&added.furni)
        }
        if !added.furni.id.on_wall && self.affects_export(&added.furni) {
            self.stop("Floor furniture was added. Restart for a complete copy.")
        }
    }

    fn furni_moved(&mut self, moved: &FurniMoved) {
        self.mover.pickup_room_changed(moved.furni.id, false);
        if self.mover.needs_steps() {
            self.wake();
        }
        self.mover.invalidate();
        if let Some(job) = self.importing.as_mut() {
            job.moved(&moved.furni)
        }
    }

    fn furni_arrived(&mut self, arrived: &FurniArrived) {
        if let Some(job) = self.importing.as_mut() {
            job.arrived(&arrived.furni);
        }
    }

    fn inventory_loaded(&mut self, loaded: &InventoryLoaded) {
        if loaded.part == Belongings::Furni
            && let Some(job) = self.importing.as_mut()
        {
            job.inventory_reloaded();
        }
    }

    fn furni_gone(&mut self, gone: &FurniGone) {
        self.mover.gone(&gone.furni);
        if let Some(job) = self.importing.as_mut() {
            job.gone(&gone.furni)
        }
    }
}

#[actions]
impl EasyBuild {
    #[overlay]
    fn area_preview(&mut self, over: &mut Overlay) {
        if self.importing.is_none()
            && !self.layout_running()
            && !self.mover.running()
            && !self.mover.capturing()
            && !self.show_selection_bar()
        {
            self.links
                .draw(over, self.active_tab == Some(wired_tools::TAB));
        } else {
            self.links.hide();
        }
        if self.tool_active() {
            self.tool.draw(over, &self.mover.details);
        }
        self.mover.draw(over);
        if let Some(job) = self.importing.as_mut() {
            job.draw(over)
        }
    }

    // Rustbbo stores each binding by action name. Conditions let other
    // plugins and normal room controls use the same keys outside a preview.
    /// Move preview left (X -1)
    #[key(Key::Left, if self.can_nudge(false))]
    fn move_left(&mut self) {
        self.nudge(0, -1);
    }

    /// Move preview right (X +1)
    #[key(Key::Right, if self.can_nudge(false))]
    fn move_right(&mut self) {
        self.nudge(0, 1);
    }

    /// Move preview up (Y -1)
    #[key(Key::Up, if self.can_nudge(false))]
    fn move_up(&mut self) {
        self.nudge(1, -1);
    }

    /// Move preview down (Y +1)
    #[key(Key::Down, if self.can_nudge(false))]
    fn move_down(&mut self) {
        self.nudge(1, 1);
    }

    /// Raise preview by 0.01 with stacker
    #[key(Key::PageUp, if self.can_nudge(true))]
    fn raise_preview(&mut self) {
        self.nudge(2, 1);
    }

    /// Lower preview by 0.01 with stacker
    #[key(Key::PageDown, if self.can_nudge(true))]
    fn lower_preview(&mut self) {
        self.nudge(2, -1);
    }

    /// Stop all Ezbuilder activity immediately. Completed changes stay in the room.
    #[command("abort")]
    fn stop_build(&mut self) {
        self.halt();
    }

    #[panel(Panel::Bottom, "Selection", if self.show_selection_bar())]
    fn selected_items(&mut self, ui: &mut Ui) {
        self.mover.selection_tray(ui, &self.class_filter);
        self.wake();
    }

    /// Import G-Preset JSON via Presets > Library > From clipboard. Click a shortcut below to change it. Esc cancels a preview or picker.
    #[window("Ezbuilder", width = 430)]
    #[command("ez")]
    #[command("easybuilder")]
    #[command("ezbuilder")]
    fn panel(&mut self, ui: &mut Ui) {
        self.panel_view(ui);
        self.wake();
    }

    fn panel_view(&mut self, ui: &mut Ui) {
        // Only register one window. Rustbbo lists every window as an Open
        // action in developer mode, including those that require a job.
        if self.save_request.is_some() {
            ui.id("save-preset", |ui| self.name_view(ui));
            return;
        }
        if let Some(job) = self.importing.as_mut()
            && job.issue_view(ui, &mut self.club)
        {
            return;
        }
        // Keep a confirmed job's progress and Stop control accessible.
        if self.mover.running() {
            self.mover
                .progress(ui, &mut self.stack_size, &mut self.club);
            return;
        }
        if self.importing.as_ref().is_some_and(|job| job.placing()) {
            self.paste_view(ui);
            return;
        }
        if self.snapshot.is_some() || self.job.is_some() {
            self.copy_progress(ui);
            return;
        }
        if self.changing_settings {
            self.mover.keep_alive();
            self.preferences(ui);
            ui.row(|ui| {
                if ui.button("Done").clicked() {
                    self.close_settings();
                }
                self.advanced_link(ui);
            });
            return;
        }
        self.editor(ui);
    }

    fn targeting(&self) -> bool {
        if !self.fade_windows
            || self.save_request.is_some()
            || self.job.is_some()
            || self.snapshot.is_some()
        {
            return false;
        }
        if self.changing_settings {
            return self.settings_picker.pick.is_some();
        }
        if let Some(job) = &self.importing {
            return job.targeting();
        }
        self.mover.targeting() || (self.tool_active() && self.tool.expires_at().is_some())
    }

    // Window opacity belongs to a plugin theme layer. At 100 the client
    // releases this layer, exposing any other theme under it.
    fn fade(&mut self, dim: bool) {
        if self.dimmed != dim {
            Theme.window_opacity(if dim { 65 } else { 100 });
            self.dimmed = dim;
        }
    }

    fn tool_active(&self) -> bool {
        self.active_tab == Some(building::TAB)
            && !self.changing_settings
            && self.next_tab.is_none()
            && !self.layout_running()
            && self.importing.is_none()
            && !self.mover.running()
    }

    fn advance(&mut self) {
        if let Some(job) = self
            .importing
            .as_deref()
            .filter(|j| j.replacement.is_some())
        {
            if !job.awaiting_replacement() {
                self.mover.keep_alive();
            } else if self.mover.replacement_expired() {
                self.clear_paste_preview();
            }
        }
        if self.tool_active() || self.tool.busy() {
            self.tool
                .tick(Clock.open_for(), self.step_ms, &self.mover.details);
        }
        if !self.step_due(Clock.open_for()) {
            if self.mover.tracking_preview() && !self.changing_settings && !self.layout_running() {
                self.mover.tick(false, &mut self.club);
            }
            return;
        }
        self.settings_picker.expire();
        if self.snapshot.is_some() || self.job.is_some() {
            self.mover.keep_alive();
        }
        if !self.mover.tick_walls(&self.positions) {
            self.mover.tick(self.changing_settings, &mut self.club);
        }
        if let Some(job) = self.importing.as_mut() {
            if job.wall_restore.running() {
                job.wall_restore.tick(&self.positions);
            } else {
                job.tick(&mut self.club, self.ghost_style, &self.mover.details);
                self.check_collection();
            }
            return;
        }
        self.advance_copy();
        if self.reading_links() {
            self.links.tick();
        }
        if self.job.is_none() && self.snapshot.is_none() {
            self.duplicating = false;
        }
    }
}
