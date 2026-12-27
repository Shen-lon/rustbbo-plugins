//! A generated field belongs to a local variable alias. The creator may be
//! in this build or in an external room named explicitly in the reference.
use crate::preset::{Preset, Row};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn creator(code: &str) -> bool {
    matches!(
        code,
        "wf_xtra_var_lvlup_system" | "wf_xtra_var_time_util" | "wf_xtra_projectile"
    ) || code.starts_with("wf_xtra_varfx_")
}

pub(crate) struct Reference<'a> {
    pub parent: &'a str,
    room: Option<&'a str>,
    source: i32,
    pub field: &'a str,
}

impl<'a> Reference<'a> {
    pub fn parse(raw: &'a str) -> Option<Self> {
        let (parent, rest) = raw.strip_prefix('s')?.split_once('-')?;
        let (room, rest) = match rest.strip_prefix('r') {
            Some(remote) => {
                let (room, rest) = remote.split_once('-')?;
                room.parse::<u32>().ok()?;
                (Some(room), rest)
            }
            None => (None, rest),
        };
        let (source, field) = rest.split_once('-')?;
        parent.parse::<u32>().ok()?;
        field.split('\t').next()?.parse::<u32>().ok()?;
        Some(Self {
            parent,
            room,
            source: source.parse().ok()?,
            field,
        })
    }

    pub fn local_source(&self) -> Option<i32> {
        self.room.is_none().then_some(self.source)
    }

    pub fn index(&self) -> &str {
        self.field
            .split_once('\t')
            .map_or(self.field, |(index, _)| index)
    }

    pub fn resolve(
        &self,
        parent: &str,
        sources: &Sources,
        configured: &BTreeMap<i32, i32>,
        catalog: &BTreeSet<String>,
    ) -> Option<String> {
        let field = self.field;
        let source = self.source;
        let candidate = if let Some(room) = self.room {
            // External IDs can collide with local creators. Only the alias changes.
            format!("s{parent}-r{room}-{source}-{field}")
        } else {
            let saved = sources.get(&source)?;
            let live = configured.get(saved)?;
            return Some(format!("s{parent}-{live}-{field}"));
        };
        // Text Output appends presentation data that isn't part of the catalog key.
        let key = candidate.split('\t').next()?;
        catalog.contains(key).then_some(candidate)
    }
}

pub(crate) type Sources = BTreeMap<i32, i32>;

pub(crate) fn sources(
    p: &Preset,
    members: &BTreeMap<i32, usize>,
    names: &BTreeMap<String, String>,
) -> Result<Sources, String> {
    let mut sources = Sources::new();
    let mut masks = BTreeMap::new();
    let mut positions = BTreeMap::new();
    for row in &p.wired.variables {
        let at = &p.furni[members[&row.wired_id]].location;
        positions.insert(row.config.as_str(), (at.x, at.y));
    }
    for row in &p.wired.addons {
        let item = &p.furni[members[&row.wired_id]];
        if !creator(&item.class_name) {
            continue;
        }
        if let Some(old) = row.source_furni_id {
            if sources.insert(old, row.wired_id).is_some() {
                return Err(format!("Duplicate subvariable source {old}."));
            }
        } else if matches!(
            item.class_name.as_str(),
            "wf_xtra_var_lvlup_system" | "wf_xtra_var_time_util"
        ) {
            // Older saves have no original room IDs. Only these two producers
            // share this mask layout. Restrict matches to the parent's stack.
            let at = &item.location;
            masks
                .entry((at.x, at.y))
                .or_insert_with(Vec::new)
                .push((row.wired_id, row.options.first().copied().unwrap_or(0)));
        }
    }
    if masks.is_empty() {
        return Ok(sources);
    }
    let mut matches: BTreeMap<i32, BTreeSet<i32>> = BTreeMap::new();
    for raw in references(p) {
        let Some(reference) = Reference::parse(raw) else {
            continue;
        };
        let Some(source) = reference.local_source() else {
            continue;
        };
        if sources.contains_key(&source) {
            continue;
        }
        let Some(at) = names
            .get(reference.parent)
            .and_then(|n| positions.get(n.as_str()))
        else {
            continue;
        };
        let Some(creators) = masks.get(at) else {
            continue;
        };
        let Some(bit) = reference
            .field
            .split('\t')
            .next()
            .and_then(|f| f.parse().ok())
            .and_then(|n| 1i32.checked_shl(n))
        else {
            continue;
        };
        let ids = matches.entry(source).or_default();
        for &(saved, mask) in creators {
            if mask & bit != 0 {
                ids.insert(saved);
            }
        }
    }
    // A reference to a disabled field can still share a known source with
    // another field. Never resolve ambiguous creators by their array order.
    let mut claimed = BTreeMap::new();
    for (old, ids) in matches {
        if ids.len() == 1 {
            let saved = *ids.first().unwrap();
            if claimed.insert(saved, old).is_some() {
                return Err("Ambiguous subvariable sources. Save the original stack again.".into());
            }
            sources.insert(old, saved);
        }
    }
    Ok(sources)
}

pub(crate) fn references(p: &Preset) -> impl Iterator<Item = &str> {
    let w = &p.wired;
    [
        &w.effects,
        &w.addons,
        &w.selectors,
        &w.conditions,
        &w.triggers,
        &w.variables,
    ]
    .into_iter()
    .flatten()
    .flat_map(|row: &Row| &row.variable_ids)
    .map(String::as_str)
}
