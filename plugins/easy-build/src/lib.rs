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
use area::Area;
use copy::Snapshot;
use export::Export;
#[cfg(test)]
use export::Step;
use plugins::prelude::*;
use preset::Details;
#[cfg(test)]
use preset::Index;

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
    #[default("Inventory only")]
    source: String,
    #[default("Automatic")]
    stacking: String,
    #[default("4 × 4")]
    stack_size: String,
    #[default(200)]
    step_ms: u16,
    #[default(true)]
    selection_bar: bool,
    #[skip]
    advanced: bool,
    #[skip]
    last_advance: Option<Duration>,
    #[skip]
    library: library::Library,
    #[skip]
    tool: building::Tool,
    #[skip]
    #[skip]
    next_tab: Option<&'static str>,
    #[skip]
    changing_settings: bool,
    #[skip]
    active_tab: Option<&'static str>,
    #[skip]
    last_pages: [Option<&'static str>; 2],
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
    data: Details,
    #[skip]
    room_style: floorplan::RoomStyle,
    #[skip]
    copy_door: Option<floorplan::Entrance>,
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
    fn handle_click(&mut self, click: &mut Click) {
        if self.tool_active() && self.tool.click(&click.target) {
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
        if self.changing_settings || self.snapshot.is_some() || self.job.is_some() {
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

    fn handle_key(&mut self, press: &mut KeyPress) {
        if press.key == Key::Escape
            && self.active_tab == Some("Replace")
            && !self.changing_settings
            && self.replacement_preview()
        {
            self.clear_paste_preview();
            press.cancel();
            return;
        }
        if press.key == Key::Escape
            && self.active_tab == Some("Replace")
            && self.mover.stop_replace_pick()
        {
            press.cancel();
            return;
        }
        if press.key == Key::Escape && self.tool.escape() {
            press.cancel();
            return;
        }
        if press.key == Key::Escape && self.settings_picker.pick.take().is_some() {
            press.cancel();
            return;
        }
        if self.changing_settings {
            if press.key == Key::Escape {
                self.close_settings();
                press.cancel();
            }
            return;
        }
        if press.held.is_none() && self.mover.nudge(press.key) {
            press.cancel();
            return;
        }
        if press.key == Key::Escape
            && (self.mover.escape() || self.importing.as_mut().is_some_and(|job| job.escape()))
        {
            press.cancel();
        }
    }

    fn halt(&mut self) {
        self.cancel_dialogs();
        self.duplicating = false;
        self.tool.disarm();
        let placing =
            self.mover.running() || self.importing.as_ref().is_some_and(|job| job.placing());
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.library.requested = None;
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

    fn open_mover(&mut self, quick: bool) {
        if self.layout_running() {
            Chat.notice("Finish the current copy or paste first.");
            Self::PANEL.open();
            return;
        }
        self.clear_paste_preview();
        self.library.requested = None;
        self.next_tab = Some("Move");
        self.select_tab("Move");
        self.mover.set_style(self.ghost_style);
        self.mover
            .switch_tool(mover::Tool::Move, &self.class_filter);
        self.mover.open(quick);
        Self::PANEL.open();
    }

    fn select_tab(&mut self, tab: &'static str) {
        if self.active_tab == Some(tab) {
            return;
        }
        let leaving_replace = self.active_tab == Some("Replace");
        if leaving_replace {
            if self.replacement_preview() {
                self.clear_paste_preview();
            }
            self.mover.leave_replace();
        }
        self.tool.disarm();
        if matches!(tab, "Paste" | building::TAB) {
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
            self.library.requested = None;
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
        self.tool.paste_note(ui);
        match self.library.view(ui, &self.latest, &self.last) {
            Some(library::Action::Preview(choice)) => {
                if let Err(why) = choice.and_then(|choice| self.start_paste(choice)) {
                    self.notice(why);
                }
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
            return Err("Still copying. Open :copy to check progress.".into());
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

    fn enter_layouts(&mut self) -> bool {
        if self.mover.running() {
            Chat.notice("Finish the current move first.");
            Self::PANEL.open();
            return false;
        }
        self.leave_mover();
        true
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
        if let Some(mut job) = self.importing.take() {
            job.clear_ghosts();
            self.prepared = job.into_prepared();
            self.club.cancel();
            self.library.invalidate();
        }
        self.changing_settings = false;
        self.settings_picker = Default::default();
    }

    fn open_import(&mut self, words: &str) -> Result<(), String> {
        let (filename, destination) = preview::command(words)?;
        if filename.is_empty()
            && let Some(tile) = destination
            && let Some(job) = &mut self.importing
        {
            return job.request_origin(tile);
        }
        // Browsing saves works outside an editable room, just like the Library tab.
        if words.trim().is_empty() && self.importing.is_some() {
            self.changing_settings = false;
            self.settings_picker = Default::default();
            return Ok(());
        }
        if !words.trim().is_empty() {
            self.ready_to_paste()?;
        }
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.library.invalidate();
        self.library.requested = destination;
        self.next_tab = Some("Paste");
        if !filename.is_empty() {
            self.start_paste(library::read(filename)?)?;
        }
        Ok(())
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
        let (replacement, state_override) = match source {
            LayoutSource::Library => (None, self.tool.state_override()?),
            LayoutSource::Generated => (None, None),
            LayoutSource::Replace(job) => (Some(*job), None),
        };
        let prepared = if state_override.is_none() && replacement.is_none() {
            self.prepared.take()
        } else {
            None
        };
        let mut job =
            import::Import::new(info, opts, name, bytes, self.library.keep_links, prepared)?;
        self.cancel_save_request();
        job.automatic = self.stacking == supply::AUTO;
        job.terrain = self.mover.terrain.clone();
        job.state_override = state_override;
        job.wired_states = replacement.is_none() && self.tool.wired_states;
        job.replacement = replacement;
        if let Some(tile) = job
            .replacement
            .as_ref()
            .map(|r| r.origin)
            .or(self.library.requested)
        {
            job.request_origin(tile)?;
        }
        job.room_style = self.room_style;
        job.resume(&mut self.club)?;
        self.library.requested = None;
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
        ui.title("Move and paste previews");
        if self.ghost_style.controls(ui) {
            self.style_changed();
        }
        ui.title("Move, Paste and Replace");
        supply::Source::picker(ui, &mut self.source);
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
        if self.source != "Inventory only" {
            ui.title("Builders' Club");
            ui.text(self.club.cache_status()).small();
            if ui.button("Refresh BC catalog").clicked() {
                self.club.invalidate();
                if let Some(job) = &mut self.importing {
                    job.refresh_catalog(&mut self.club);
                }
                self.notice("BC offers cleared. The next check will reload them.");
            }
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
        self.wake();
    }

    fn double_click(&mut self, click: &mut DoubleClick) {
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
        if self.changing_settings || self.snapshot.is_some() || self.job.is_some() {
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
        self.handle_key(press);
        self.wake();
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
        Incoming::CatalogPublished,
        Incoming::CatalogIndex,
        Incoming::CatalogPage,
        Incoming::BuildersClubSubscriptionStatus,
        Incoming::BuildersClubFurniCount,
        Incoming::WiredSaveSuccess,
        Incoming::WiredValidationError,
        Incoming::FurniRecolorUpdate,
        Incoming::Objects,
        Incoming::ObjectAdd,
        Incoming::ObjectUpdate,
        Incoming::WiredAllVariablesDiffs,
        Incoming::WiredFurniAction,
        Incoming::WiredFurniAddon,
        Incoming::WiredFurniCondition,
        Incoming::WiredFurniSelector,
        Incoming::WiredFurniTrigger,
        Incoming::WiredFurniVariable
    )]
    fn packet_in(&mut self, packet: &mut PacketIn) {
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
            return;
        }
        if packet.name == Incoming::FurniRecolorUpdate {
            if let Ok(rows) = details::recolors(&packet.body) {
                for (id, rgb) in rows {
                    if let Some(detail) = self.data.get_mut(&id) {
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
                    self.data.insert(d.id, d);
                }
            }
        } else if let Some(job) = self.job.as_mut()
            && job.receive(packet.name, &packet.body, Clock.open_for())
        {
            packet.cancel();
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
        self.cancel_dialogs();
        self.tool = Default::default();
        self.positions.clear();
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.mover.leave_room();
        self.prepared = None;
        self.club.cancel();
        self.club.forget_usage();
        self.library.requested = None;
        if !self
            .importing
            .as_mut()
            .is_some_and(|job| job.await_return(left.id))
            && let Some(mut job) = self.importing.take()
        {
            job.clear_ghosts();
            self.notice("Paste closed. Check any placed items and the stack tile.");
        }
        self.data.clear();
        self.copy_door = None;
        self.room_style = Default::default();
        self.stop("Copy cancelled because you left the room.");
        self.sync_timers();
    }

    fn furni_removed(&mut self, removed: &FurniRemoved) {
        if removed.furni.id.on_wall {
            self.positions.forget(removed.furni.id.number);
        }
        self.mover
            .item_removed(removed.furni.id, &self.class_filter);
        if let Some(job) = self.importing.as_mut() {
            job.removed(&removed.furni)
        }
        if !removed.furni.id.on_wall {
            self.data.remove(&removed.furni.id.number);
            if self.affects_export(&removed.furni) {
                self.stop("Floor furniture was removed. Restart for a complete copy.");
            }
        }
    }

    fn furni_added(&mut self, added: &FurniAdded) {
        self.mover.pickup_room_changed(added.furni.id, true);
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
        self.mover.invalidate();
        if let Some(job) = self.importing.as_mut() {
            job.moved(&moved.furni)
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
    /// Adjust move and paste previews, e.g. :ghoststyle 60 cyan or :ghoststyle off.
    #[command("ghoststyle")]
    fn ghost_style_command(&mut self, words: String) {
        let style = match self.ghost_style.changed(&words) {
            Ok(style) => style,
            Err(message) => {
                self.notice(message);
                return;
            }
        };
        if self.ghost_style != style {
            self.ghost_style = style;
            self.style_changed();
        }
        self.notice(style.description());
    }

    /// Open a save, optionally at a specific tile.
    #[command("importpreset")]
    fn import_preset(&mut self, words: String) {
        if !self.enter_layouts() {
            return;
        }
        if let Err(why) = self.open_import(&words) {
            self.notice(why)
        }
        self.sync_timers();
        Self::PANEL.open();
    }

    #[overlay]
    fn area_preview(&mut self, over: &mut Overlay) {
        if self.tool_active() {
            self.tool.draw(over);
        }
        self.mover.draw(over);
        if let Some(job) = self.importing.as_mut() {
            job.draw(over)
        }
    }

    /// Open the last copy directly in the paste preview.
    #[command("lastcopy")]
    fn last_copy(&mut self) {
        if !self.enter_layouts() {
            return;
        }
        if !self.layout_running() && !self.latest.is_empty() {
            self.clear_paste_preview();
            if let Err(why) = self.preview_last() {
                self.notice(why);
            }
        } else if self.latest.is_empty() {
            self.notice("Copy a tile or area first.");
        }
        self.sync_timers();
        Self::PANEL.open();
    }

    /// Open Save to copy furniture and WIRED.
    #[command("copy")]
    fn copy_command(&mut self) {
        if self.mover.running() {
            Self::PANEL.open();
            return;
        }
        if !self.layout_running() {
            self.clear_paste_preview();
            self.next_tab = Some("Copy");
            self.select_tab("Copy");
            self.wake();
        }
        Self::PANEL.open();
    }

    /// Select and move furniture with a local preview.
    #[command("move")]
    fn move_command(&mut self) {
        self.open_mover(false);
        self.wake();
    }

    /// Preview after picking a single item, stack or area.
    #[command("quickmove")]
    fn quick_move(&mut self) {
        self.open_mover(true);
        self.sync_timers();
    }

    /// Open Ez-Builer, or return to an active operation.
    #[command("easy")]
    fn easy(&mut self) {
        self.build_command();
    }

    /// Open Ez-Builer and keep any active preview.
    #[command("build")]
    fn build_command(&mut self) {
        if self.changing_settings {
            self.close_settings();
        }
        if !self.mover.capturing()
            && !self.mover.running()
            && !self.layout_running()
            && self.importing.is_none()
        {
            self.next_tab = Some("Move");
            self.select_tab("Move");
            self.wake();
        }
        Self::PANEL.open();
    }

    /// Cancel a preview or stop moving after the current item.
    #[command("abortmove")]
    fn abort_move(&mut self) {
        self.mover.cancel();
        self.sync_timers();
    }

    /// Halt Ez-Builer immediately, without moving or picking up anything else.
    #[command("stopbuild")]
    fn stop_build(&mut self) {
        self.halt();
    }

    #[panel(Panel::Bottom, "Selection", if self.show_selection_bar())]
    fn selected_items(&mut self, ui: &mut Ui) {
        self.mover.selection_tray(ui, &self.class_filter);
        self.wake();
    }

    fn cancel_dialogs(&mut self) {
        self.cancel_save_request();
        Self::PASTE_ISSUE.close();
    }

    /// Open presets and building tools.
    #[window("Ez-Builer", width = 430)]
    #[command("easybuild")]
    fn panel(&mut self, ui: &mut Ui) {
        self.panel_view(ui);
        self.wake();
    }

    fn panel_view(&mut self, ui: &mut Ui) {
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

    /// Name the current selection, area or whole room.
    #[window("Save preset", width = 344)]
    fn preset_name(&mut self, ui: &mut Ui) {
        self.name_view(ui);
        self.wake();
    }

    /// Review a paused operation without covering the room.
    #[window("Paste paused", width = 368)]
    fn paste_issue(&mut self, ui: &mut Ui) {
        if !self
            .importing
            .as_mut()
            .is_some_and(|job| job.issue_view(ui, &mut self.club))
        {
            Self::PASTE_ISSUE.close();
        }
        self.wake();
    }

    /// Show saved layouts or preview one at a tile. Example :paste desk 4 3.
    #[command("paste")]
    fn paste_command(&mut self, words: String) {
        self.import_preset(words);
    }

    /// Open Presets to save furniture or browse your library.
    #[command("presets")]
    fn open_panel(&mut self) {
        if self.importing.is_some() {
            Self::PANEL.open();
        } else {
            self.copy_command();
        }
    }

    /// Save a room.
    #[command("copyall")]
    fn copy_all(&mut self) {
        self.export_room();
    }

    /// Choose an area or give both corners, e.g. :copyarea 1 2 3 4.
    #[command("copyarea")]
    fn copy_area(&mut self, words: String) {
        self.export_area(words);
    }

    /// Save all floor furniture and WIRED in the current room.
    #[command("exportall")]
    fn export_all(&mut self) {
        self.export_room()
    }

    /// Copy the current room with its WIRED settings.
    #[command("exportroom")]
    fn export_room(&mut self) {
        if let Err(why) = self.request_save(None, false) {
            self.notice(why)
        }
    }

    /// Copy the area between two corners.
    #[command("exportarea")]
    fn export_area(&mut self, words: String) {
        if words.trim().is_empty() {
            self.select_area();
            self.sync_timers();
            Self::PANEL.open();
        } else if let Err(why) =
            Area::parse(&words).and_then(|area| self.request_save(Some(area), false))
        {
            self.notice(why)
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
            self.tool.tick(Clock.open_for(), self.step_ms);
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
                job.tick(&mut self.club, self.ghost_style);
                self.check_collection();
            }
            return;
        }
        self.advance_copy();
        if self.job.is_none() && self.snapshot.is_none() {
            self.duplicating = false;
        }
    }
}
