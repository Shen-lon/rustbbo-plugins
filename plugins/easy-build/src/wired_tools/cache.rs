//! Store only the parts of each WIRED definition used by the overlays.
//! Both selection lists share the same reverse index.
use super::*;
use crate::{decode::Definition, save};

pub(super) struct BoxInfo {
    pub kind: Kind,
    class: String,
}

#[derive(Default)]
pub(super) struct Links {
    pub selected: BTreeSet<FurniId>,
    pub variables: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Cache {
    pub indexed: bool,
    pub changed: bool,
    pub sizes: display::Sizes,
    consumers: BTreeSet<i32>,
    pub boxes: BTreeMap<i32, BoxInfo>,
    pub unread: BTreeSet<i32>,
    pub variables: BTreeSet<i32>,
    pub missed: BTreeSet<i32>,
    pub saved: BTreeMap<i32, Links>,
    pub reverse: BTreeMap<FurniId, BTreeSet<i32>>,
    pub catalog: Option<Catalog>,
    declarations: BTreeMap<i32, String>,
    owners: BTreeMap<String, BTreeSet<i32>>,
}

fn target(raw: i32) -> Option<FurniId> {
    (raw != 0).then_some(FurniId {
        number: raw.checked_abs()?,
        on_wall: raw < 0,
    })
}

impl Cache {
    pub fn uses_variables(&self) -> bool {
        !self.consumers.is_empty()
    }

    pub fn register(&mut self, f: &Furni) {
        let id = f.id.number;
        let code = &f.class.code;
        if !f.id.on_wall
            && let Some(previous) = self.boxes.get(&id)
        {
            if previous.class == *code {
                return;
            }
            self.remove(f.id);
        }
        self.sizes.remember(f);
        if f.id.on_wall {
            return;
        }
        if let Some(kind) = Kind::from_code(code) {
            self.boxes.insert(
                id,
                BoxInfo {
                    kind,
                    class: code.clone(),
                },
            );
            self.unread.insert(id);
            if kind == Kind::Variable {
                self.variables.insert(id);
                self.reset_catalog();
            }
        }
    }

    pub fn save(&mut self, def: Definition) {
        let id = def.id;
        let Some(info) = self.boxes.get(&id) else {
            return;
        };
        let declaration = info.kind == Kind::Variable;
        let reference = info.class == "wf_var_reference";
        let selected = def
            .items
            .into_iter()
            .chain(def.second_items)
            .filter_map(target)
            .collect::<BTreeSet<_>>();
        let mut variables = BTreeSet::new();
        // A reference carries a remote ID. Only the local alias may be
        // linked to its consumers, even if the remote number also exists here.
        if !reference {
            for raw in &def.variable_ids {
                let key = raw.split('\t').next().unwrap_or_default();
                if save::requires_mapping(key) {
                    variables.insert(save::variable_parent(key).to_owned());
                }
            }
        }
        self.forget_edges(id);
        if !variables.is_empty() {
            self.consumers.insert(id);
        }
        for &target in &selected {
            self.reverse.entry(target).or_default().insert(id);
        }
        self.saved.insert(
            id,
            Links {
                selected,
                variables,
            },
        );
        self.unread.remove(&id);
        self.missed.remove(&id);
        self.variables.remove(&id);
        if declaration {
            self.declarations.insert(id, def.config);
            self.index_owner(id);
        }
    }

    fn index_owner(&mut self, id: i32) {
        if let Some(key) = self
            .catalog
            .as_ref()
            .and_then(|c| c.local_id(&self.declarations[&id], &self.boxes[&id].class))
        {
            self.owners.entry(key.to_owned()).or_default().insert(id);
        }
    }

    fn reset_catalog(&mut self) {
        self.changed = true;
        self.catalog = None;
        self.owners.clear();
    }

    pub fn receive_catalog(&mut self, bytes: &[u8]) {
        let Some(catalog) = &mut self.catalog else {
            return;
        };
        if catalog.finished() {
            return;
        }
        catalog.receive(bytes);
        if catalog.finished() {
            self.changed = true;
            self.owners.clear();
            for id in self.declarations.keys().copied().collect::<Vec<_>>() {
                self.index_owner(id);
            }
        }
    }

    pub fn owners<'a>(&'a self, keys: &'a BTreeSet<String>) -> impl Iterator<Item = i32> + 'a {
        keys.iter().filter_map(|key| {
            let ids = self.owners.get(key)?;
            if ids.len() == 1 {
                ids.first().copied()
            } else {
                None
            }
        })
    }

    fn forget_edges(&mut self, id: i32) {
        self.changed = true;
        self.consumers.remove(&id);
        if let Some(links) = self.saved.remove(&id) {
            for target in links.selected {
                if let Some(boxes) = self.reverse.get_mut(&target) {
                    boxes.remove(&id);
                    if boxes.is_empty() {
                        self.reverse.remove(&target);
                    }
                }
            }
        }
        if self.declarations.remove(&id).is_some() {
            self.owners.retain(|_, boxes| {
                boxes.remove(&id);
                !boxes.is_empty()
            });
        }
    }

    pub fn invalidate(&mut self, id: i32) {
        let Some(info) = self.boxes.get(&id) else {
            return;
        };
        if info.kind == Kind::Variable {
            self.reset_catalog();
            self.variables.insert(id);
        }
        self.forget_edges(id);
        self.unread.insert(id);
        self.missed.remove(&id);
    }

    pub fn remove(&mut self, id: FurniId) {
        self.sizes.remove(id);
        self.changed = true;
        if let Some(sources) = self.reverse.remove(&id) {
            for source in sources {
                if let Some(links) = self.saved.get_mut(&source) {
                    links.selected.remove(&id);
                }
            }
        }
        if !id.on_wall && self.boxes.remove(&id.number).is_some() {
            self.forget_edges(id.number);
            self.unread.remove(&id.number);
            self.variables.remove(&id.number);
            self.missed.remove(&id.number);
        }
    }

    pub fn miss(&mut self, id: i32) {
        self.missed.insert(id);
        self.unread.remove(&id);
        self.variables.remove(&id);
    }

    pub fn retry(&mut self) {
        for id in std::mem::take(&mut self.missed) {
            self.invalidate(id);
        }
    }
}
