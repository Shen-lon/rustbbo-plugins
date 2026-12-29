//! Inventory overrides belong to a single paste. The saved JSON and global
//! source remain unchanged, including when a draft is cancelled.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Rules {
    pub selected: BTreeSet<String>,
    pub draft: Option<Draft>,
    pub recheck: bool,
}

pub(super) struct Draft {
    counts: BTreeMap<String, (usize, String)>,
    chosen: BTreeSet<String>,
    query: String,
    page: usize,
}

impl Import {
    pub(super) fn can_choose_types(&self) -> bool {
        self.replacement.is_none()
            && self.can_change_source()
            && matches!(
                self.selected_options().source,
                Source::Club | Source::PreferClub
            )
            && matches!(
                self.stage,
                Stage::Whole | Stage::Preview | Stage::Ready | Stage::Missing
            )
            && !self.preset.furni.is_empty()
    }

    pub(super) fn open_inventory_rules(&mut self) {
        let preset = self
            .partial
            .as_ref()
            .map_or(&self.preset, |part| &part.original);
        let mut counts = BTreeMap::new();
        for f in &preset.furni {
            counts
                .entry(f.class_name.clone())
                .or_insert_with(|| (0usize, crate::labels::named(&f.class_name)))
                .0 += 1;
        }
        self.rules.draft = Some(Draft {
            counts,
            chosen: self.rules.selected.clone(),
            query: String::new(),
            page: 0,
        });
    }

    pub(super) fn inventory_rules_ui(&mut self, ui: &mut Ui, club: &mut Club) {
        const ROWS: usize = 8;
        let draft = self.rules.draft.as_mut().unwrap();
        ui.title("Force inventory by type");
        ui.text("For this paste only. You must own every copy of each selected type.")
            .small();
        if ui
            .input("Find a type", &mut draft.query)
            .longest(80)
            .changed()
        {
            draft.page = 0;
        }
        let query = draft.query.trim().to_lowercase();
        let matching: Vec<_> = draft
            .counts
            .iter()
            .filter(|(code, (_, name))| {
                query.is_empty()
                    || code.to_lowercase().contains(&query)
                    || name.to_lowercase().contains(&query)
            })
            .collect();
        if matching.is_empty() {
            ui.text("No matching types.").small();
        }
        for (code, (count, name)) in matching.iter().skip(ROWS * draft.page).take(ROWS).copied() {
            let mut selected = draft.chosen.contains(code);
            ui.id(code, |ui| {
                ui.toggle(format!("{name} × {count}"), &mut selected)
                    .tip(code);
            });
            if selected {
                draft.chosen.insert(code.clone());
            } else {
                draft.chosen.remove(code);
            }
        }
        let pages = matching.len().div_ceil(ROWS);
        if pages > 1 {
            ui.row(|ui| {
                if ui.button("<").clicked() {
                    draft.page = draft.page.saturating_sub(1);
                }
                ui.text(format!("{} / {pages}", draft.page + 1));
                if ui.button(">").clicked() {
                    draft.page = (draft.page + 1).min(pages - 1);
                }
            });
        }
        ui.separator();
        let mut apply = false;
        let mut cancel = false;
        ui.row(|ui| {
            apply = ui.button("Done").clicked();
            cancel = ui.button("Cancel").clicked();
            if ui.link("Clear selection").clicked() {
                draft.chosen.clear();
            }
            ui.text(format!("({})", draft.chosen.len())).small();
        });
        if apply || cancel {
            let draft = self.rules.draft.take().unwrap();
            if apply && draft.chosen != self.rules.selected {
                self.rules.selected = draft.chosen;
                self.refresh(club);
            }
        }
    }
}
