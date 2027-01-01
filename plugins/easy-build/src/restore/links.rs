//! Resolve existing room dependencies only after the final catalog chunk.
//! Never reuse a previous paste's matches or redirect an imported field.
use super::*;
use crate::labels;
use crate::subvariables::Reference;

/// What the player can choose to leave unconfigured. A broken generated
/// field need not disable its parent or any of its sibling fields.
#[derive(Debug, Default)]
pub(super) enum Dependency {
    #[default]
    Catalog,
    Parent(String),
    Field(String),
}

impl Dependency {
    pub(super) fn name<'a>(&self, recipe: &'a Recipe) -> Option<&'a str> {
        let id = match self {
            Self::Catalog => return None,
            Self::Parent(id) | Self::Field(id) => id,
        };
        recipe
            .names
            .get(save::variable_parent(id))
            .map(String::as_str)
    }

    pub(super) fn affects(&self, id: &str) -> bool {
        match self {
            Self::Catalog => save::requires_mapping(id),
            Self::Parent(parent) => save::variable_parent(id) == parent,
            Self::Field(field) => field_key(id) == field,
        }
    }
}

fn field_key(id: &str) -> &str {
    id.split_once('\t').map_or(id, |(key, _)| key)
}

#[derive(Debug)]
pub(super) struct LinkFailure {
    pub message: String,
    pub wired_id: Option<i32>,
    pub dependency: Dependency,
}

impl Catalog {
    fn candidates<'a>(
        &'a self,
        name: &str,
        expected: Option<&str>,
        original: Option<&str>,
    ) -> impl Iterator<Item = (&'a str, &'static str)> {
        self.map
            .get(name)
            .into_iter()
            .flatten()
            .map(|(id, class)| (id.as_str(), *class))
            .filter(move |&(id, class)| {
                original.is_none_or(|old| old == id)
                    && expected.is_none_or(|wanted| wanted == class)
            })
    }

    /// Hover links require one unambiguous local declaration in a complete list.
    pub(crate) fn local_id(&self, name: &str, class: &str) -> Option<&str> {
        if !self.done {
            return None;
        }
        let mut matches = self.candidates(name, Some(class), None);
        let (id, _) = matches.next()?;
        matches.next().is_none().then_some(id)
    }

    pub(super) fn parent(
        &self,
        name: &str,
        expected: Option<&str>,
        original: Option<&str>,
    ) -> Result<(&str, &str), String> {
        let missing = || {
            let kind = labels::translated(labels::variable_kind(expected.unwrap_or_default()));
            if original.is_some() {
                format!(
                    "{kind} ‘{name}’ may have been picked up. Restore the original box and retry."
                )
            } else if self.map.contains_key(name) {
                format!(
                    "‘{name}’ exists with a different type. Expected {kind}. Check the variable and retry."
                )
            } else {
                format!("Can’t find ‘{name}’ ({kind}). Check its name and type, then retry.")
            }
        };
        let mut matches = self.candidates(name, expected, original);
        let (id, class) = matches.next().ok_or_else(missing)?;
        if matches.next().is_some() {
            return Err(format!(
                "More than one variable matches '{name}'. Make the name unique and retry."
            ));
        }
        Ok((id, class))
    }

    /// Only local fields outside the copied selection reach this lookup.
    /// Check the full parent and index, not a suffix or an array position.
    fn existing_field(
        &self,
        name: &str,
        parent: &str,
        field: &Reference<'_>,
        source: i32,
        creator: Option<&str>,
        same_room: bool,
    ) -> Result<i32, String> {
        let prefix = format!("s{parent}-");
        let mut matches = self
            .subvariables
            .range(prefix.clone()..)
            .take_while(|key| key.starts_with(&prefix))
            .filter_map(|key| Reference::parse(key))
            .filter(|candidate| candidate.index() == field.index())
            .filter_map(|candidate| candidate.local_source())
            .filter(|&id| !same_room || id == source)
            .filter(|&id| {
                creator.is_none_or(|code| {
                    Furniture
                        .with_id(id.into())
                        .is_some_and(|f| f.class.code == code)
                })
            });

        let Some(id) = matches.next() else {
            let label = creator
                .map(labels::wired)
                .unwrap_or_else(|| labels::translated("WIRED add-on"));
            return Err(if same_room {
                format!(
                    "The {label} for ‘{name}’ may have been picked up. Restore it and enable field {}, then retry.",
                    field.index()
                )
            } else {
                format!(
                    "Missing field {} of ‘{name}’. Check {label} and retry.",
                    field.index()
                )
            });
        };
        if matches.next().is_some() {
            return Err(format!(
                "Multiple add-ons provide field {} of '{name}'. Copy the creator with the preset or leave one match and retry.",
                field.index()
            ));
        }
        Ok(id)
    }
}

impl Recipe {
    pub(super) fn link_message(
        &self,
        p: &Preset,
        origin: Tile,
        wired_id: Option<i32>,
        reason: &str,
    ) -> String {
        let why = labels::translated(reason);
        let Some(index) = wired_id.and_then(|id| self.members.get(&id)) else {
            return why;
        };
        let box_item = &p.furni[*index];
        let name = labels::wired(&box_item.class_name);
        let x = origin.x + box_item.location.x;
        let y = origin.y + box_item.location.y;
        let target = labels::translated(&format!("Needed by {name} at ({x}, {y})."));
        format!("{why} {target}")
    }

    pub(super) fn write_error(
        &self,
        p: &Preset,
        origin: Option<Tile>,
        row: &Row,
        class: &str,
        variables: &Variables,
        why: String,
    ) -> String {
        let missing = row
            .variable_ids
            .iter()
            .find(|id| class != "wf_var_reference" && save::remap_variable(id, variables).is_err());
        let Some(id) = missing else {
            // Keep the original validation detail available to the error panel.
            return format!("{}. {why}", labels::wired(class));
        };
        let message = match self.names.get(save::variable_parent(id)) {
            Some(name) => format!("Could not link ‘{name}’. Check its name and type in the room."),
            None => {
                "The preset has an unnamed variable. Copy it again with its variable box.".into()
            }
        };
        if let Some(at) = origin {
            self.link_message(p, at, Some(row.wired_id), &message)
        } else {
            format!("{} {}", labels::wired(class), labels::translated(&message))
        }
    }

    pub(super) fn resolve(
        &self,
        p: &Preset,
        current: &Catalog,
        output: &mut Variables,
        skipped: &BTreeSet<String>,
        configured: &Ids,
        blocked: &BTreeSet<i32>,
    ) -> Result<BTreeSet<String>, LinkFailure> {
        // A failed refresh may be skipped. Never let a consumer use a
        // partial mapping or one left over from an earlier attempt.
        output.clear();
        let mut map = Variables::new();
        let mut notices = BTreeSet::new();
        let mut creators = BTreeMap::new();
        let links = p.wired.variable_links.as_ref();
        let origin = links.map(|l| l.room_id).filter(|id| *id > 0);
        let same_room = origin.zip(current.room).map(|(old, now)| old == now);
        if origin.is_some() && same_room.is_none() {
            return Err(LinkFailure {
                message: "Wait for the room to load, then retry.".into(),
                wired_id: None,
                dependency: Dependency::Catalog,
            });
        }
        let declared: BTreeMap<_, _> = p
            .wired
            .variables
            .iter()
            .map(|row| {
                (
                    row.config.as_str(),
                    p.furni[self.members[&row.wired_id]].class_name.as_str(),
                )
            })
            .collect();

        for step in &self.steps {
            let Op::Save(k, i) = *step else { continue };
            let (row, class) = self.row(p, k, i);
            if blocked.contains(&row.wired_id) || class == "wf_var_reference" {
                continue; // Its variableIds refer to the original shared variable.
            }
            for id in &row.variable_ids {
                if save::remap_variable(id, &map).is_ok() {
                    continue;
                }
                let old = save::variable_parent(id);
                let parent_error = |why| LinkFailure {
                    message: why,
                    wired_id: Some(row.wired_id),
                    dependency: Dependency::Parent(old.to_owned()),
                };
                let field_error = |why| LinkFailure {
                    message: why,
                    wired_id: Some(row.wired_id),
                    dependency: Dependency::Field(field_key(id).to_owned()),
                };
                let name = self.names.get(old).ok_or_else(|| {
                    parent_error(
                        "The preset has an unnamed variable. Copy it again with its variable box."
                            .into(),
                    )
                })?;
                if skipped.contains(name) {
                    return Err(parent_error(format!(
                        "The variable ‘{name}’ was skipped. Skip its linked WIREDs to continue."
                    )));
                }
                let own = declared.get(name.as_str()).copied();
                let expected =
                    own.or_else(|| links.and_then(|l| l.classes.get(old)).map(String::as_str));
                let original = (own.is_none() && same_room == Some(true)).then_some(old);
                let (parent, kind) = current
                    .parent(name, expected, original)
                    .map_err(parent_error)?;
                map.insert(old.to_owned(), parent.to_owned());
                // Before 1.5.1 a partial preset had no room ID. A changed
                // parent is the only evidence of a move to a different room.
                let local = same_room.unwrap_or(parent == old);
                let mut reused = own.is_none() && !local;
                if let Some(field) = Reference::parse(id) {
                    let linked = if let Some(source) = field
                        .local_source()
                        .filter(|s| !self.sources.contains_key(s))
                    {
                        let creator = links
                            .and_then(|l| l.creators.get(&source))
                            .map(String::as_str);
                        let live = current
                            .existing_field(name, parent, &field, source, creator, local)
                            .map_err(field_error)?;
                        if creators
                            .insert((old, source), live)
                            .is_some_and(|other| other != live)
                        {
                            return Err(field_error(format!(
                                "Fields of '{name}' point to different add-ons. Check the creator and retry."
                            )));
                        }
                        reused |= !local;
                        format!("s{parent}-{live}-{}", field.field)
                    } else {
                        field
                            .resolve(parent, &self.sources, configured, &current.subvariables)
                            .ok_or_else(|| {
                                let addon = if field.local_source().is_some() {
                                    "WIRED add-on"
                                } else {
                                    "Import variable"
                                };
                                field_error(format!(
                                    "Missing field {} of ‘{name}’. Check {} and retry.",
                                    field.index(),
                                    labels::translated(addon)
                                ))
                            })?
                    };
                    map.insert(id.clone(), linked);
                }
                if reused {
                    let note = if expected.is_some() {
                        format!(
                            "Found ‘{name}’ with the same name and type ({}). Linking to it instead.",
                            labels::translated(labels::variable_kind(kind))
                        )
                    } else {
                        format!(
                            "Linked '{name}' to the only matching variable in this room. The old preset has no saved type."
                        )
                    };
                    notices.insert(note);
                }
            }
        }
        *output = map;
        Ok(notices)
    }
}
