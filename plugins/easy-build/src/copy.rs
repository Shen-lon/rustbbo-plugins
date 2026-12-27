//! Capture a selection, index it in batches and save the completed document.
use crate::{
    Area, EasyBuild, contents, count,
    export::{self, Export, Step},
    filter,
    preset::{self, Index},
};
use plugins::prelude::*;
use std::collections::BTreeSet;
mod view;

pub(crate) struct SaveRequest {
    room: i32,
    area: Option<Area>,
    selection: Option<BTreeSet<i32>>,
    name: String,
}

pub(crate) enum Snapshot {
    Collected(
        Vec<Furni>,
        Option<Area>,
        filter::ClassFilter,
        Option<BTreeSet<i32>>,
    ),
    Indexing(Box<Index>),
}

impl EasyBuild {
    pub(crate) fn select_area(&mut self) {
        match self.ready_room() {
            Ok(info) => {
                self.changing_settings = false;
                self.settings_picker = Default::default();
                self.status.clear();
                self.next_tab = Some("Copy");
                self.mover.start_area(info.id, &self.class_filter);
            }
            Err(error) => self.notice(error),
        }
    }

    pub(crate) fn request_save(
        &mut self,
        area: Option<Area>,
        selected: bool,
    ) -> Result<(), String> {
        let room = self.ready_room()?;
        let (area, selection) = if selected {
            let (area, ids) = self.mover.copy_scope(room.id, &Furniture.all())?;
            (Some(area), Some(ids))
        } else {
            (area, None)
        };
        if let Some(area) = area {
            area.validate(&room)?;
        }
        self.save_request = Some(SaveRequest {
            room: room.id,
            area,
            selection,
            name: String::new(),
        });
        Self::PRESET_NAME.open();
        Ok(())
    }

    pub(crate) fn cancel_save_request(&mut self) {
        if self.save_request.take().is_some() {
            Self::PRESET_NAME.close();
        }
    }

    fn confirm_save(&mut self, request: SaveRequest) -> Result<(), String> {
        let info = self.ready_room()?;
        if info.id != request.room {
            return Err("The room changed. Start the save again.".into());
        }
        self.start_copy(
            request.area,
            request.selection.is_some(),
            request.selection.as_ref(),
        )?;
        self.label = request.name;
        Ok(())
    }

    /// Use the same WIRED capture and stock checks as a save, without replacing
    /// the user's last copy, draft name, or any on-disk document.
    pub(crate) fn duplicate(&mut self) -> Result<(), String> {
        self.ready_to_paste()?;
        self.cancel_save_request();
        self.start_copy(None, true, None)?;
        self.duplicating = true;
        self.next_tab = Some("Move");
        Ok(())
    }

    fn start_copy(
        &mut self,
        area: Option<Area>,
        use_selection: bool,
        expected: Option<&BTreeSet<i32>>,
    ) -> Result<(), String> {
        let info = self.ready_room()?;
        self.duplicating = false;
        let items = Furniture.all();
        let (area, picked) = if use_selection {
            let (bounds, ids) = self.mover.copy_scope(info.id, &items)?;
            if expected.is_some_and(|wanted| wanted != &ids || area != Some(bounds)) {
                return Err("The selection changed. Review it and start the save again.".into());
            }
            (Some(bounds), Some(ids))
        } else {
            self.leave_mover();
            (area, None)
        };
        if let Some(area) = area {
            area.validate(&info)?
        }
        self.next_tab = Some("Copy");
        self.changing_settings = false;
        self.settings_picker = Default::default();
        self.copy_door = None;
        if area.is_none() {
            Outgoing::GetRoomEntryTile.send(());
        }
        // Keep sorting and indexing on their own Wasm execution budget.
        // Explicit identities already went through the active editor's filters.
        // Never apply a different tab's class list to a duplication.
        let mut filter = self.class_filter.clone();
        if picked.is_some() {
            filter.for_copy = false;
        }
        self.snapshot = Some((info.id, Snapshot::Collected(items, area, filter, picked)));
        Ok(())
    }

    pub(crate) fn affects_export(&self, furni: &Furni) -> bool {
        let area = match self.snapshot.as_ref() {
            Some((_, Snapshot::Collected(_, area, _, _))) => *area,
            Some((_, Snapshot::Indexing(index))) => index.layout.area,
            None => self.job.as_ref().and_then(|job| job.layout.area),
        };
        area.is_none_or(|a| furni.tile.is_none_or(|tile| a.contains(tile)))
    }

    fn prepare(&mut self, room: i32, snapshot: Snapshot) -> Result<(), String> {
        let mut index = match snapshot {
            Snapshot::Collected(items, None, _, None) if items.is_empty() => {
                return self.begin_capture(room, preset::Layout::default());
            }
            Snapshot::Collected(items, area, filter, picked) => Box::new(Index::filtered(
                items,
                area,
                area.is_some().then_some(room),
                &filter,
                picked.as_ref(),
                &self.positions,
            )?),
            Snapshot::Indexing(index) => index,
        };
        if !index.process_with_colors(&self.data, |id| {
            Furniture
                .color(FurniId::from(id))
                .map(crate::colors::channels)
        })? {
            self.snapshot = Some((room, Snapshot::Indexing(index)));
            return Ok(());
        }
        self.begin_capture(room, index.layout)
    }

    fn begin_capture(&mut self, room: i32, layout: preset::Layout) -> Result<(), String> {
        let mut job = Export::new(room, layout);
        if job.layout.area.is_none() {
            let info = Room
                .info()
                .filter(|r| r.id == room)
                .ok_or("Room changed.")?;
            job.capture_room(&info)?;
        }
        self.job = Some(job);
        Ok(())
    }

    fn save(&mut self, job: Export, bytes: Vec<u8>) -> Result<(), String> {
        if self.duplicating {
            if job.skipped > 0
                || job.excluded > 0
                || job.layout.omitted_links > 0
                || job.layout.omitted_bindings > 0
            {
                return Err("Duplicate stopped because settings or links would be lost. Review the selection in Save.".into());
            }
            self.library.requested = None;
            self.start_layout(("Duplicate".into(), bytes), crate::LayoutSource::Generated)?;
            self.next_tab = Some("Paste");
            return Ok(());
        }
        let layout = &job.layout;
        let temporary = self.label.trim().is_empty();
        // The SDK's single-message limit also includes the filename and call
        // envelope. Keep a copy so a full storage folder doesn't lose the work.
        if !temporary && bytes.len() > plugins::files::LARGEST - 128 {
            return Err("This save exceeds the 8 MB limit.".into());
        }
        self.latest = bytes;
        self.last.clear();
        let mut summary = contents(layout.floor_count(), layout.completed - job.skipped);
        if layout.preset.floorplan.is_some() {
            if layout.floor_count() == 0 {
                summary = "floorplan only".into();
            }
        } else if layout.area.is_none() {
            summary.push_str(", floorplan unavailable");
        }
        let (notice, mut msg) = if temporary {
            (
                "Saved temporarily to Last copy.".to_owned(),
                format!("Copied {summary} to Last copy. No file saved."),
            )
        } else {
            let file = export::file_name(&self.label, job.room, &Storage.names())?;
            if !Storage.write_bytes(&file, &self.latest) {
                return Err("File could not be saved. Check the 8 MB storage limit. Use Copy JSON now to keep this copy.".into());
            }
            self.last = file;
            self.library.invalidate();
            (
                format!("Saved {}.", self.last),
                format!("Saved {} ({summary}).", self.last),
            )
        };
        self.label.clear();
        if layout.preset.floorplan.is_some() && layout.floor_count() > 0 {
            msg.push_str(" Floorplan included.");
        }
        if job.excluded > 0 {
            msg.push_str(&format!(" Left out {}.", count(job.excluded, "WIRED item")));
        }
        if job.skipped > 0 {
            msg.push(' ');
            msg.push_str(&job.skip_summary());
        }
        if layout.walls > 0 {
            let captured: usize = layout.preset.wall_positions.values().map(Vec::len).sum();
            msg.push_str(&format!(
                " {captured}/{} wall positions saved.",
                layout.walls
            ));
            if captured < layout.walls {
                msg.push_str(" Re-enter and copy again to refresh wall positions.");
            }
        }
        if layout.saved_links > 0 {
            msg.push_str(&format!(
                " Kept {} by ID.",
                count(layout.saved_links, "outside link")
            ));
        }
        if layout.omitted_links > 0 {
            msg.push_str(&format!(
                " Skipped {} outside the floor selection.",
                count(layout.omitted_links, "link")
            ))
        }
        if layout.omitted_bindings > 0 {
            msg.push_str(&format!(
                " Skipped {} outside the selection.",
                count(layout.omitted_bindings, "snapshot binding")
            ));
        }
        if layout.missing_details > 0 {
            msg.push_str(&format!(
                " Missing state or color data for {}. Re-enter with the plugin on for details.",
                count(layout.missing_details, "item")
            ))
        }
        self.status = msg;
        Chat.notice(notice);
        Ok(())
    }

    pub(crate) fn advance_copy(&mut self) {
        if let Some((room, furniture)) = self.snapshot.take() {
            if let Err(why) = self.prepare(room, furniture) {
                self.notice(why)
            }
            return;
        }
        let Some(job) = self.job.as_mut() else { return };
        if Room.info().is_none_or(|r| r.id != job.room) {
            self.stop("Room changed. Copy cancelled.");
            return;
        }
        if job.awaiting_choice {
            return;
        }
        // Only boxes inside the filtered selection require an editor read.
        if job.layout.next().is_some() && !Wired.can_edit() {
            job.ask_about_wired();
            Self::PANEL.open();
            return;
        }
        if job.paused.is_some() {
            return;
        }
        match job.step(Clock.open_for(), |tile| Room.floor_height(tile)) {
            Ok(Step::Wait) => {}
            Ok(Step::Variables) => Outgoing::WiredGetAllVariablesDiffs.send(0i32),
            Ok(Step::Open(id)) => Outgoing::Open.send(id),
            Ok(Step::Save) => {
                // Bytes crossing the host boundary also consume a Wasm budget.
                if let Some(bytes) = job.encoded.take() {
                    let job = self.job.take().unwrap();
                    if let Err(why) = self.save(job, bytes) {
                        self.notice(why)
                    }
                } else {
                    if let (Some(plan), Some(door)) =
                        (&mut job.layout.preset.floorplan, self.copy_door)
                    {
                        plan.record(door);
                    }
                    match job.layout.encode() {
                        Ok(bytes) => job.encoded = Some(bytes),
                        Err(why) => self.stop(&why),
                    }
                }
            }
            Err(error) => {
                job.paused = Some(error);
                if job.always_skip
                    && let Some(reason) = job.skip()
                {
                    Chat.notice(format!("Skipped while copying. {reason}"));
                } else if let Some(reason) = &job.paused {
                    let message = format!("Copy paused. {reason} Open :copy for options.");
                    self.notice(message);
                }
            }
        }
    }
}
