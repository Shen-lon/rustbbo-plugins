//! The Library tab is a view of the plugin's data folder. Nothing is placed
//! until the player clicks Paste here in the preview.
use plugins::prelude::*;

pub struct Library {
    pub keep_links: bool,
    pub requested: Option<Tile>,
    files: Option<Vec<String>>,
    pending_delete: Option<String>,
    query: String,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            keep_links: true,
            requested: None,
            files: None,
            pending_delete: None,
            query: String::new(),
        }
    }
}

fn names() -> Vec<String> {
    let mut files = Storage.names();
    files.retain(|name| name.to_ascii_lowercase().ends_with(".json"));
    files.sort_by_cached_key(|name| name.to_ascii_lowercase());
    files
}

pub fn read(label: &str) -> Result<(String, Vec<u8>), String> {
    let mut name = label.trim().to_owned();
    if !name.to_ascii_lowercase().ends_with(".json") {
        name.push_str(".json");
    }
    let file = names()
        .into_iter()
        .find(|f| f.eq_ignore_ascii_case(&name))
        .ok_or("Save not found. Open Library to see your saves or use From clipboard.")?;
    let bytes = crate::reader::read_file(&file)
        .ok_or("Can't open this save. Refresh the list and try again.")?;
    Ok((file, bytes))
}

type Choice = Result<(String, Vec<u8>), String>;

pub enum Action {
    Preview(Choice),
    Deleted(String),
}

pub fn clipboard() -> Choice {
    Clipboard
        .read()
        .filter(|v| !v.trim().is_empty())
        .map(|v| ("Clipboard".into(), v.into_bytes()))
        .ok_or_else(|| "Copy the JSON text first.".into())
}

impl Library {
    pub fn invalidate(&mut self) {
        self.files = None;
        self.pending_delete = None;
        self.query.clear();
    }

    fn confirm_delete(&mut self, ui: &mut Ui, file: String) -> Option<Action> {
        ui.title("Delete save?");
        ui.text(&file).bold();
        ui.text("This cannot be undone.").small();
        let mut confirmed = false;
        ui.row(|ui| {
            if ui.button("Cancel").clicked() {
                self.pending_delete = None;
            }
            confirmed = ui.button("Delete").clicked();
        });
        if !confirmed {
            return None;
        }
        self.pending_delete = None;
        // Use the row's exact storage key, never the search string.
        let mut files = names();
        let mut result = None;
        if files.contains(&file) {
            Storage.delete(&file);
            files = names();
            if files.contains(&file) {
                Chat.notice("Could not delete the save.");
            } else {
                result = Some(Action::Deleted(file));
            }
        } else {
            Chat.notice("This save is no longer available.");
        }
        if files.len() <= 5 {
            self.query.clear();
        }
        self.files = Some(files);
        result
    }

    pub fn view(&mut self, ui: &mut Ui, latest: &[u8], last: &str) -> Option<Action> {
        if let Some(file) = self.pending_delete.clone() {
            return self.confirm_delete(ui, file);
        }
        let mut selected = None;
        if let Some(tile) = self.requested {
            ui.text(format!("Paste at ({}, {})", tile.x, tile.y)).bold();
        }
        ui.row(|ui| {
            if !latest.is_empty() {
                let name = if last.is_empty() { "Last copy" } else { last };
                if ui.button("Last copy").tip(name).clicked() {
                    selected = Some(Ok((name.to_owned(), latest.to_vec())));
                }
            }
            if ui
                .button("From clipboard")
                .tip("Preview copied JSON")
                .clicked()
            {
                selected = Some(clipboard());
            }
        });
        let files = self.files.get_or_insert_with(names);
        ui.row(|ui| {
            ui.title(format!("Your saves · {}", files.len()));
            if ui.link("Refresh list").clicked() {
                *files = names();
            }
        });
        if files.len() > 5 || !self.query.is_empty() {
            ui.input("Find a save", &mut self.query)
                .placeholder("Search by name")
                .longest(60);
        }
        if files.is_empty() {
            ui.text("No saved files yet.").small();
        } else {
            let query = self.query.to_ascii_lowercase();
            ui.row(|ui| {
                ui.text("Click a name to preview").small();
                ui.separator();
                ui.text("Delete").small();
                ui.space(8);
            });
            ui.list(32 * (files.len() as u32).min(6), |ui| {
                let mut found = false;
                for name in files
                    .iter()
                    .filter(|n| n.to_ascii_lowercase().contains(query.trim()))
                {
                    found = true;
                    ui.id(name, |ui| {
                        ui.row(|ui| {
                            if ui
                                .column(|ui| {
                                    ui.text(name);
                                })
                                .tip(format!("Preview {name}"))
                                .clicked()
                            {
                                selected = Some(read(name));
                            }
                            if ui
                                .image(image!("remove.png"))
                                .tip(format!("Delete {name}"))
                                .clicked()
                            {
                                self.pending_delete = Some(name.clone());
                            }
                        });
                    });
                }
                if !found {
                    ui.text("No matching saves.").small();
                }
            });
        }
        ui.separator();
        ui.toggle("Keep outside links", &mut self.keep_links)
            .tip("Keep WIRED links to furniture outside the copy in the same room.");
        selected.map(Action::Preview)
    }
}
