//! Selection controls and progress for the active Copy job.
use super::*;
use crate::{errors, progress::Progress};

impl EasyBuild {
    pub(crate) fn name_view(&mut self, ui: &mut Ui) {
        let Some(request) = &mut self.save_request else {
            return;
        };
        // The name prompt replaces the controls that normally keep picks alive.
        self.mover.keep_alive();
        let scope = match (&request.selection, request.area) {
            (Some(items), _) => format!("Selection · {}", count(items.len(), "item")),
            (_, Some(area)) => area.label(),
            _ => "Whole room".to_owned(),
        };
        ui.title("Save preset");
        ui.text(scope).bold();
        ui.input("Preset name", &mut request.name)
            .placeholder("Optional")
            .longest(44);
        if request.name.trim().is_empty() {
            ui.text("Leave blank to keep this in Last copy until your next copy or restart.")
                .small();
        } else {
            ui.text("Save to your Library. Existing files are kept.")
                .small();
        }
        ui.row(|ui| {
            if ui.button("Save").clicked() {
                let request = self.finish_naming().unwrap();
                if let Err(why) = self.confirm_save(request) {
                    self.notice(why);
                }
            } else if ui.button("Cancel").clicked() {
                self.finish_naming();
            }
        });
    }

    pub(crate) fn copy_view(&mut self, ui: &mut Ui) {
        if self.class_filter.for_copy && self.class_filter.active() {
            ui.text("Class filter on. Only matching items will be copied.")
                .small();
        }
        if let Some(choice) = self.mover.copy_controls(ui, &mut self.class_filter)
            && let Err(why) =
                self.request_save(None, matches!(choice, crate::mover::SaveChoice::Selection))
        {
            self.notice(why);
        }
        if !self.status.is_empty() {
            ui.separator();
            ui.text(&self.status);
        }
        if !self.latest.is_empty() {
            ui.row(|ui| {
                if ui.button("Paste last copy").clicked()
                    && let Err(why) = self.preview_last()
                {
                    self.notice(why);
                }
                if ui.link("Copy JSON").clicked() {
                    self.copy();
                }
            });
        }
    }

    pub(crate) fn copy(&mut self) {
        if let Ok(text) = std::str::from_utf8(&self.latest) {
            Clipboard.write(text);
            Chat.notice("Copied JSON to the clipboard.");
        } else {
            self.notice("Could not read the previous copy.");
        }
    }
    pub(crate) fn copy_progress(&mut self, ui: &mut Ui) {
        if let Some((_, snapshot)) = &self.snapshot {
            match snapshot {
                Snapshot::Collected(..) => {
                    ui.text("Checking the room...");
                }
                Snapshot::Indexing(index) => {
                    let done = index.layout.floor_count();
                    Progress::new(done, done + index.remaining()).show(
                        ui,
                        "Furniture",
                        &mut self.copy_eta,
                        false,
                    );
                }
            }
            if ui.button("Cancel copy").clicked() {
                self.stop("Copy cancelled.")
            }
            return;
        }
        if let Some(job) = self.job.as_mut() {
            if job.awaiting_choice {
                ui.title("WIRED inspection required");
                ui.text("Ask for read access to copy WIRED settings.");
                let other = job.layout.floor_count() - job.layout.wired_items;
                ui.text("Save anyway keeps each WIRED box's position, height and rotation.")
                    .small();
                if other == 0 {
                    ui.text("Only WIREDs are selected. Removing them would leave an empty copy.")
                        .small();
                }
                let mut cancel = false;
                ui.row(|ui| {
                    if ui.button("Save anyway").clicked() {
                        job.without_settings(true);
                    }
                    ui.enabled(other > 0, |ui| {
                        if ui.button("Don't save WIREDs").clicked() && other > 0 {
                            job.without_settings(false);
                        }
                    });
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    self.stop("Copy cancelled.");
                }
                return;
            }
            let layout = &job.layout;
            ui.title(count(layout.floor_count(), "floor item"));
            if let Some((label, done, total)) = job.progress() {
                Progress::new(done, total).show(
                    ui,
                    label,
                    &mut self.copy_eta,
                    job.paused.is_some(),
                );
            }
            if job.paused.is_none() {
                ui.text(crate::labels::describe(
                    &job.status(),
                    job.layout.next().map(|b| b.class.as_str()),
                ));
            }
            if job.skipped > 0 {
                ui.text(job.skip_summary()).small();
            }
            if job.missing_catalog() && ui.button("Save without WIRED settings").clicked() {
                job.omit_settings();
            }
            let can_skip = job.can_skip();
            if can_skip {
                ui.text("Skip keeps the box in the JSON without its settings.")
                    .small();
            }
            let why = job.paused.as_deref().map(|text| {
                crate::labels::describe(text, job.layout.next().map(|b| b.class.as_str()))
            });
            match errors::controls(
                ui,
                why.as_deref(),
                None,
                Some(&mut job.always_skip),
                true,
                can_skip,
            ) {
                errors::Action::Retry => job.retry(),
                errors::Action::Skip => {
                    if let Some(reason) = job.skip() {
                        Chat.notice(format!("Skipped while copying. {reason}"));
                    }
                }
                errors::Action::Wait => {}
            }
            if ui.button("Cancel copy").clicked() {
                self.stop("Copy cancelled.")
            }
        }
    }
}
