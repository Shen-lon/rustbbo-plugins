//! The Library tab is a view of the plugin's data folder. Nothing is placed
//! until the player clicks Paste here in the preview.
use plugins::prelude::*;

pub struct Library {
    pub keep_links: bool,
    files: Option<Vec<String>>,
    pending_delete: Option<String>,
    rename: Option<Rename>,
    refreshed: bool,
    query: String,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            keep_links: true,
            files: None,
            pending_delete: None,
            rename: None,
            refreshed: false,
            query: String::new(),
        }
    }
}

struct Rename {
    original: String,
    label: String,
    error: Option<String>,
}

fn copy_json(file: &str) -> Result<(), &'static str> {
    let bytes = crate::reader::read_file(file).ok_or("Save unavailable. Refresh the list.")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "This file is not UTF-8 text.")?;
    if text.trim().is_empty() {
        return Err("This save is empty.");
    }
    Clipboard.write(text);
    Ok(())
}

// On wasm the default slice comparison can exhaust a panel callback
// on a multi-megabyte file. Compare complete words, then the short tail.
fn same_bytes(original: &[u8], copy: &[u8]) -> bool {
    if original.len() != copy.len() {
        return false;
    }
    let (a, end_a) = original.as_chunks::<8>();
    let (b, end_b) = copy.as_chunks::<8>();
    end_a == end_b
        && a.iter()
            .zip(b)
            .all(|(&x, &y)| u64::from_ne_bytes(x) == u64::from_ne_bytes(y))
}

impl Rename {
    fn new(file: &str) -> Self {
        Self {
            original: file.to_owned(),
            label: file[..file.len() - ".json".len()].to_owned(),
            error: None,
        }
    }

    fn destination(&self) -> Result<String, &'static str> {
        let label = self.label.trim();
        let base = if label.to_ascii_lowercase().ends_with(".json") {
            label[..label.len() - 5].trim_end()
        } else {
            label
        };
        let name = format!("{}.json", base.replace(' ', "-"));
        if !plugins::files::is_name(&name) {
            return Err(
                "Start with a letter or number. Use A-Z, 0-9, spaces, dots, dashes or underscores.",
            );
        }
        Ok(name)
    }

    fn apply(&self) -> Result<String, &'static str> {
        let name = self.destination()?;
        let current = names();
        if !current.contains(&self.original) {
            return Err("Save unavailable. Refresh the list.");
        }
        // Some hotels run on case-insensitive file systems. Writing a name
        // differing only in case and deleting the original could lose both.
        if name.eq_ignore_ascii_case(&self.original) {
            return Err("Choose a different name.");
        }
        if current.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            return Err("That name is taken. Choose another.");
        }
        let bytes = crate::reader::read_file(&self.original)
            .ok_or("Save unavailable. Refresh the list.")?;
        // Rustbbo has no rename primitive. Verify the replacement byte for
        // byte before deleting the original, including at the storage limit.
        if !crate::reader::write_file(&name, &bytes)
            || crate::reader::read_file(&name).is_none_or(|copy| !same_bytes(&bytes, &copy))
        {
            return Err("Could not save the new file. Check storage space. The original is safe.");
        }
        Storage.delete(&self.original);
        if names().contains(&self.original) {
            return Err("Both copies were kept. Check the Library before trying again.");
        }
        Ok(name)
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
    Renamed(String, String),
    Refreshed,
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
        self.rename = None;
        self.refreshed = false;
        self.query.clear();
    }

    fn rename_view(&mut self, ui: &mut Ui) -> Option<Action> {
        let edit = self.rename.as_mut()?;
        ui.title("Rename preset");
        ui.text(&edit.original).small();
        if ui
            .input("Preset name", &mut edit.label)
            .longest(60)
            .changed()
        {
            edit.error = None;
        }
        if let Ok(name) = edit.destination() {
            ui.text(name).small();
        }
        if let Some(message) = &edit.error {
            ui.text(message).color(Color::rgb(148, 57, 20));
        }
        let (mut apply, mut cancel) = (false, false);
        ui.row(|ui| {
            apply = ui.button("Rename").clicked();
            cancel = ui.button("Cancel").clicked();
        });
        if apply {
            match edit.apply() {
                Ok(new) => {
                    let old = edit.original.clone();
                    self.invalidate();
                    return Some(Action::Renamed(old, new));
                }
                Err(reason) => edit.error = Some(reason.into()),
            }
        } else if cancel {
            self.rename = None;
        }
        None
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
        if self.rename.is_some() {
            return self.rename_view(ui);
        }
        if let Some(file) = self.pending_delete.clone() {
            return self.confirm_delete(ui, file);
        }
        let mut selected = None;
        ui.row(|ui| {
            if !latest.is_empty() {
                let name = if last.is_empty() { "Last copy" } else { last };
                if ui.button("Last copy").tip(name).clicked() {
                    selected = Some(Ok((name.to_owned(), latest.to_vec())));
                }
            }
            if ui
                .button("From clipboard")
                .tip("Copy the contents of a G-Preset JSON file, then click here to preview.")
                .clicked()
            {
                selected = Some(clipboard());
            }
        });
        let files = self.files.get_or_insert_with(names);
        let mut refresh = false;
        ui.row(|ui| {
            ui.title(format!("Your saves · {}", files.len()));
            refresh = ui.link("Refresh list").clicked();
        });
        if refresh {
            let previous = std::mem::replace(files, names());
            self.query.clear();
            self.refreshed = previous == *files;
        }
        if self.refreshed {
            ui.text("List up to date. Restart Rustbbo to load files added outside the plugin.")
                .small();
        }
        if (files.len() > 5 || !self.query.is_empty())
            && ui
                .input("Find a save", &mut self.query)
                .placeholder("Search by name")
                .longest(60)
                .changed()
        {
            self.refreshed = false;
        }
        if files.is_empty() {
            ui.text("No saved files yet.").small();
        } else {
            let query = self.query.to_ascii_lowercase();
            ui.row(|ui| {
                ui.text("Click a name to preview").small();
                ui.separator();
                ui.text("Rename · Copy · Delete").small();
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
                                .image(image!("rename.png"))
                                .tip("Rename preset")
                                .clicked()
                            {
                                self.rename = Some(Rename::new(name));
                            }
                            if ui.image(image!("copy.png")).tip("Copy JSON").clicked() {
                                Chat.notice(match copy_json(name) {
                                    Ok(()) => "Preset JSON copied.",
                                    Err(message) => message,
                                });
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
        ui.toggle("Keep outside links", &mut self.keep_links);
        ui.text("Keeps WIRED linked to furni outside the preset.")
            .small();
        ui.text("*Applicable if you export and import in the same room.")
            .small();
        selected
            .map(Action::Preview)
            .or_else(|| refresh.then_some(Action::Refreshed))
    }
}

#[test]
fn rename_verification_checks_every_byte_including_the_tail() {
    for len in 0..=65 {
        let bytes = vec![0xCC; len];
        let mut copy = bytes.clone();
        assert!(same_bytes(&bytes, &copy));
        for i in 0..len {
            copy[i] ^= 1;
            assert!(!same_bytes(&bytes, &copy));
            copy[i] ^= 1;
        }
        copy.push(0);
        assert!(!same_bytes(&bytes, &copy));
    }
}
