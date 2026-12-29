//! Projection from Rustbbo's live IDs to G-Presets 1.2.13's relative coordinates
//! and 1-based furniture IDs. No transport, filesystem or room mutations here.
use crate::{area::Area, bindings, decode::Definition, details::Detail};
use plugins::prelude::{Furni, Incoming, Tile};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod outside;
pub(crate) use outside::{Outside, OutsideItem};

pub(crate) use crate::details::Details;

// The SDK's Furni snapshot omits usagePolicy. When joining mid-room a
// zero alone doesn't tell us whether an item has an editable state.
pub(crate) fn has_state(state: i32, detail: Option<&Detail>) -> bool {
    crate::details::usable_state(state, detail).is_some() && (detail.is_some() || state != 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Effect,
    Condition,
    Trigger,
    Selector,
    Addon,
    Variable,
}

impl Kind {
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.strip_prefix("wf_")?;
        Some(match code.split_once('_')?.0 {
            "act" => Self::Effect,
            "cnd" => Self::Condition,
            "trg" => Self::Trigger,
            "slc" => Self::Selector,
            "xtra" => Self::Addon,
            "var" => Self::Variable,
            _ => return None,
        })
    }

    pub fn reply(self) -> Incoming {
        match self {
            Self::Effect => Incoming::WiredFurniAction,
            Self::Condition => Incoming::WiredFurniCondition,
            Self::Trigger => Incoming::WiredFurniTrigger,
            Self::Selector => Incoming::WiredFurniSelector,
            Self::Addon => Incoming::WiredFurniAddon,
            Self::Variable => Incoming::WiredFurniVariable,
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Preset {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floorplan: Option<crate::floorplan::Floorplan>,
    pub furni: Vec<Place>,
    pub wired: WiredRows,
    pub bindings: Vec<Value>,
    #[serde(rename = "adsBackgrounds", skip_serializing_if = "Vec::is_empty")]
    pub ads: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recolorables: Vec<Value>,
    #[serde(rename = "wallItems", skip_serializing_if = "BTreeMap::is_empty")]
    pub wall_items: BTreeMap<String, usize>,
    #[serde(rename = "wallPositions", skip_serializing_if = "BTreeMap::is_empty")]
    pub wall_positions: BTreeMap<String, Vec<crate::walls::Spot>>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Place {
    pub id: i32,
    pub class_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rotation: u8,
    pub location: Location,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

impl Place {
    pub fn saved_state(&self) -> Result<Option<i32>, std::num::ParseIntError> {
        Ok(self
            .state
            .as_deref()
            .map(str::parse)
            .transpose()?
            .filter(|&n| n >= 0))
    }

    pub fn preview_state(&self) -> i32 {
        self.saved_state().ok().flatten().unwrap_or_default()
    }

    pub fn is_trigger(&self) -> bool {
        Kind::from_code(&self.class_name) == Some(Kind::Trigger)
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub(crate) struct Location {
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub z: f32,
}

#[derive(Default, Debug, Clone, Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct WiredRows {
    pub effects: Vec<Row>,
    pub conditions: Vec<Row>,
    pub triggers: Vec<Row>,
    pub selectors: Vec<Row>,
    pub addons: Vec<Row>,
    pub variables: Vec<Row>,
    pub variables_map: BTreeMap<String, String>,
    #[serde(rename = "variableLinks", skip_serializing_if = "Option::is_none")]
    pub variable_links: Option<VariableLinks>,
}

/// Extra identity for dependencies outside the selection. Keys are original
/// variable IDs and local add-on IDs, never destination IDs.
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct VariableLinks {
    pub room_id: i32,
    pub classes: BTreeMap<String, String>,
    pub creators: BTreeMap<i32, String>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Row {
    pub wired_id: i32,
    // Source identity for add-ons that own generated subvariables. Like
    // wired_id, this is a lookup key only. Never send it to the new room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_furni_id: Option<i32>,
    #[serde(default)]
    pub config: String,
    #[serde(default)]
    pub items: Vec<i32>,
    #[serde(default)]
    pub second_items: Vec<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<Outside>,
    #[serde(default)]
    pub options: Vec<i32>,
    #[serde(default)]
    pub variable_ids: Vec<String>,
    #[serde(default)]
    pub furni_sources: Vec<i32>,
    #[serde(default)]
    pub user_sources: Vec<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantifier: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variable_id: Option<String>,
}
impl WiredRows {
    pub fn rows(&self, kind: Kind) -> &[Row] {
        match kind {
            Kind::Effect => &self.effects,
            Kind::Condition => &self.conditions,
            Kind::Trigger => &self.triggers,
            Kind::Selector => &self.selectors,
            Kind::Addon => &self.addons,
            Kind::Variable => &self.variables,
        }
    }
}

#[derive(Debug)]
pub(crate) struct BoxRef {
    pub live: i32,
    pub kind: Kind,
    pub class: String,
}

impl std::fmt::Display for BoxRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (room ID {})", self.class, self.live)
    }
}

#[derive(Default)]
pub(crate) struct Layout {
    pub area: Option<Area>,
    pub boxes: Vec<BoxRef>,
    pub wired_items: usize,
    pub walls: usize,
    pub missing_details: usize,
    pub omitted_links: usize,
    pub saved_links: usize,
    pub omitted_bindings: usize,
    pub completed: usize,
    pub origin: (i32, i32),
    pub end: (i32, i32),
    ids: BTreeMap<i32, i32>,
    // WIRED snapshot replies arrive after the furniture has been indexed.
    ignored_states: BTreeSet<i32>,
    outside_room: Option<i32>,
    outside_classes: BTreeMap<i32, String>,
    base: f64,
    pub(crate) preset: Preset,
}

pub(crate) struct Index {
    pub layout: Layout,
    furniture: std::vec::IntoIter<Furni>,
    names: BTreeMap<String, usize>,
}

impl Index {
    #[cfg(test)]
    pub fn new(furniture: Vec<Furni>, area: Option<Area>) -> Result<Self, String> {
        Self::with_outside(furniture, area, None)
    }

    #[cfg(test)]
    pub fn with_outside(
        furniture: Vec<Furni>,
        area: Option<Area>,
        room: Option<i32>,
    ) -> Result<Self, String> {
        Self::filtered(
            furniture,
            area,
            room,
            &crate::filter::ClassFilter::default(),
            None,
            &Default::default(),
        )
    }

    pub fn filtered(
        mut furniture: Vec<Furni>,
        area: Option<Area>,
        room: Option<i32>,
        filter: &crate::filter::ClassFilter,
        picked: Option<&std::collections::BTreeSet<i32>>,
        positions: &crate::walls::Positions,
    ) -> Result<Self, String> {
        let mut walls = 0;
        let mut wall_items = BTreeMap::new();
        let mut wall_positions: BTreeMap<String, Vec<crate::walls::Spot>> = BTreeMap::new();
        let mut filtered = false;
        let allows = filter.matcher(filter.for_copy);
        let outside_room = area.and(room);
        let mut outside_classes = BTreeMap::new();
        furniture.retain_mut(|f| {
            if f.id.on_wall {
                if area.is_none() && !f.class.code.is_empty() && allows(&f.class.code) {
                    walls += 1;
                    if let Some(spot) = positions.by_id.get(&f.id.number) {
                        wall_positions
                            .entry(f.class.code.clone())
                            .or_default()
                            .push(*spot);
                    }
                    *wall_items.entry(f.class.code.clone()).or_default() += 1;
                }
                return false;
            }
            // The rectangle defines the origin. A sparse pick can skip pieces
            // inside that rectangle or even on the same tile as a WIRED box.
            if picked.is_none_or(|ids| ids.contains(&f.id.number))
                && area.is_none_or(|a| f.tile.is_some_and(|t| a.contains(t)))
            {
                let keep = allows(&f.class.code);
                filtered |= !keep;
                return keep;
            }
            if outside_room.is_some()
                && f.tile.is_some()
                && f.id.number != 0
                && !f.class.code.is_empty()
            {
                outside_classes.insert(f.id.number, std::mem::take(&mut f.class.code));
            }
            false
        });
        if furniture.is_empty() && wall_items.is_empty() {
            if filtered {
                return Err("No furniture matches your class filter. Check Settings.".into());
            }
            if area.is_some() {
                return Err(
                    "No floor furniture is anchored in that area. Select another area.".into(),
                );
            }
            return Err("No floor furniture found. Wait for the room to load.".into());
        }
        let mut layout = Layout {
            area,
            outside_room,
            outside_classes,
            walls: if area.is_some() { 0 } else { walls },
            origin: (i32::MAX, i32::MAX),
            ..Layout::default()
        };
        layout.preset.wall_items = wall_items;
        for spots in wall_positions.values_mut() {
            spots.sort_unstable();
        }
        layout.preset.wall_positions = wall_positions;
        if furniture.is_empty() {
            layout.origin = (0, 0);
        }
        for f in &furniture {
            let Some(Tile { x, y }) = f.tile else {
                return Err(format!("Missing tile for room ID {}", f.id.number));
            };
            if x < 0
                || y < 0
                || x >= 1024
                || y >= 1024
                || !f.height.is_finite()
                || f.class.code.is_empty()
            {
                return Err(format!(
                    "Room ID {} is missing a class or valid location. Wait for loading to finish.",
                    f.id.number
                ));
            }
            layout.origin.0 = layout.origin.0.min(x);
            layout.origin.1 = layout.origin.1.min(y);
            layout.end.0 = layout.end.0.max(x);
            layout.end.1 = layout.end.1.max(y);
        }
        // Empty border tiles are meaningful when a builder picked the extent.
        // The same bounds drive floor-height scanning and WIRED snapshots.
        if let Some(area) = area {
            layout.origin = (area.min.x, area.min.y);
            layout.end = (area.max.x, area.max.y);
        }
        // Keep stacked pieces in a deterministic order, including equal heights.
        furniture.sort_unstable_by(|a, b| {
            let key = |f: &Furni| f.tile.map(|t| (t.x, t.y));
            key(a)
                .cmp(&key(b))
                .then_with(|| a.height.total_cmp(&b.height))
                .then_with(|| a.id.number.cmp(&b.id.number))
        });
        Ok(Self {
            layout,
            furniture: furniture.into_iter(),
            names: BTreeMap::new(),
        })
    }

    pub fn remaining(&self) -> usize {
        self.furniture.len()
    }

    #[cfg(test)]
    pub fn process(&mut self, details: &Details) -> Result<bool, String> {
        self.process_with_colors(details, |_| None)
    }

    pub fn process_with_colors(
        &mut self,
        details: &Details,
        mut read_color: impl FnMut(i32) -> Option<crate::colors::Rgb>,
    ) -> Result<bool, String> {
        let layout = &mut self.layout;
        // Per-class naming and variable length strings can cost significantly
        // more than a room of identical furniture. Bound the work per event.
        for f in self.furniture.by_ref().take(384) {
            let live = f.id.number;
            let id = (layout.ids.len() + 1) as i32;
            if layout.ids.insert(live, id).is_some() {
                return Err(format!(
                    "Duplicate room ID {live}. Re-enter the room and retry."
                ));
            }
            let detail = details.get(&live);
            if crate::details::usable_state(f.state, detail).is_none() {
                layout.ignored_states.insert(live);
            }
            let tile = f.tile.expect("validated");
            let code = f.class.code;
            let index = self.names.entry(code.clone()).or_default();
            let name = format!("{code}[{index}]");
            *index += 1;
            let mut state = None;
            // The inventory's WIRED family also includes labels, storage and
            // contracts. Only the six editor kinds below require requests.
            if code.starts_with("wf_") {
                layout.wired_items += 1;
            }
            if let Some(kind) = Kind::from_code(&code) {
                layout.boxes.push(BoxRef {
                    live,
                    kind,
                    class: code.clone(),
                });
            } else {
                if has_state(f.state, detail) {
                    state = Some(f.state.to_string());
                }
                if detail.is_none() {
                    layout.missing_details += 1;
                }
                if code.contains("recolorable") {
                    let channels = read_color(live)
                        .map(|rgb| rgb.map(|c| c.to_string()))
                        .or_else(|| {
                            let v = &detail?.values;
                            Some([
                                v.get("r")?.clone(),
                                v.get("g")?.clone(),
                                v.get("b")?.clone(),
                            ])
                        });
                    if let Some([r, g, b]) = channels {
                        layout
                            .preset
                            .recolorables
                            .push(json!({"furniId":id,"red":r,"green":g,"blue":b}));
                    }
                } else if code == "ads_background"
                    && let Some(d) = detail
                    && let Some(url) = d.values.get("imageUrl")
                {
                    let v = &d.values;
                    let offset = |key: &str| v.get(key).map(String::as_str).unwrap_or("0");
                    layout.preset.ads.push(json!({"furniId":id, "imageUrl":url,
                                "offsetX":offset("offsetX"),"offsetY":offset("offsetY"),"offsetZ":offset("offsetZ")}));
                }
            }
            layout.preset.furni.push(Place {
                id,
                class_name: code,
                name,
                rotation: f.direction as u8,
                state,
                location: Location {
                    x: tile.x - layout.origin.0,
                    y: tile.y - layout.origin.1,
                    z: f.height,
                },
            });
        }
        Ok(self.furniture.len() == 0)
    }
}

impl Layout {
    #[cfg(test)]
    pub fn new(furniture: Vec<Furni>, details: &Details) -> Result<Self, String> {
        let mut index = Index::new(furniture, None)?;
        while !index.process(details)? {}
        Ok(index.layout)
    }

    pub fn floor_count(&self) -> usize {
        self.preset.furni.len()
    }

    pub fn set_base(&mut self, z: f32) {
        let delta = z - self.base as f32;
        self.base = f64::from(z);
        for f in &mut self.preset.furni {
            f.location.z -= delta;
        }
    }

    pub fn clear_settings(&mut self) {
        // Rights can change after some editors have already replied.
        self.preset.wired = WiredRows::default();
        self.preset.bindings.clear();
        self.omitted_links = 0;
        self.saved_links = 0;
        self.omitted_bindings = 0;
    }

    pub fn remove_wired(&mut self) {
        self.boxes.clear();
        self.wired_items = 0;
        self.completed = 0;
        let p = &mut self.preset;
        // Keep G-Presets' one-based IDs contiguous, including the references
        // from the two kinds of furniture with separate appearance records.
        let mut ids = vec![0; p.furni.len() + 1];
        let mut next = 0;
        p.furni.retain_mut(|f| {
            if f.class_name.starts_with("wf_") {
                return false;
            }
            next += 1;
            ids[f.id as usize] = next;
            f.id = next;
            true
        });
        for extra in p.ads.iter_mut().chain(&mut p.recolorables) {
            let old = extra["furniId"].as_u64().expect("indexed furniture") as usize;
            extra["furniId"] = ids[old].into();
        }
        self.ids.clear();
        // A selected rectangle keeps its original empty margins.
        if self.area.is_none() {
            let mut min = (i32::MAX, i32::MAX);
            let mut max = (0, 0);
            for f in &p.furni {
                min.0 = min.0.min(f.location.x);
                min.1 = min.1.min(f.location.y);
                max.0 = max.0.max(f.location.x);
                max.1 = max.1.max(f.location.y);
            }
            self.end = (self.origin.0 + max.0, self.origin.1 + max.1);
            self.origin.0 += min.0;
            self.origin.1 += min.1;
            for f in &mut p.furni {
                f.location.x -= min.0;
                f.location.y -= min.1;
            }
        }
    }

    pub fn variables(&mut self) -> &mut BTreeMap<String, String> {
        &mut self.preset.wired.variables_map
    }

    pub fn capture_links(&mut self, room_id: i32, classes: &BTreeMap<String, &'static str>) {
        let mut links = VariableLinks {
            room_id,
            ..Default::default()
        };
        let mut needed = false;
        for id in crate::subvariables::references(&self.preset) {
            let parent = crate::save::variable_parent(id);
            if let Some(&class) = classes.get(parent).filter(|c| !c.is_empty()) {
                links.classes.insert(parent.into(), class.into());
                needed = true;
            }
            if let Some(source) =
                crate::subvariables::Reference::parse(id).and_then(|r| r.local_source())
            {
                needed = true;
                if let Some(class) = self.outside_classes.get(&source) {
                    links.creators.insert(source, class.clone());
                }
            }
        }
        self.preset.wired.variable_links = needed.then_some(links);
    }

    pub fn next(&self) -> Option<&BoxRef> {
        self.boxes.get(self.completed)
    }

    pub fn add(&mut self, def: Definition) -> Result<(), String> {
        let b = self.next().ok_or("Unexpected WIRED definition")?;
        if b.live != def.id {
            return Err(format!("Expected {b}, got room ID {}", def.id));
        }
        let kind = b.kind;
        let wired_id = self.ids[&def.id];
        let (config, bindings, omitted_bindings) = bindings::extract(
            &b.class,
            wired_id,
            &def.config,
            &self.ids,
            &self.ignored_states,
            self.origin,
            self.base,
        )
        .map_err(|why| format!("{b}. {why}"))?;
        let mut missing = 0;
        let mut mapped = |ids: Vec<i32>| {
            let mut inside = Vec::new();
            let mut outside = Vec::new();
            for id in ids {
                if let Some(&local) = self.ids.get(&id) {
                    inside.push(local);
                } else if let Some(class) = self.outside_classes.get(&id) {
                    outside.push(OutsideItem {
                        index: inside.len() + outside.len(),
                        furni_id: id,
                        class_name: class.clone(),
                    });
                } else {
                    missing += 1;
                }
            }
            (inside, outside)
        };
        let local = !matches!(b.class.as_str(), "wf_var_reference" | "wf_var_context");
        let (items, external) = mapped(def.items);
        let (second_items, second_external) = mapped(def.second_items);
        let saved = external.len() + second_external.len();
        let outside = self
            .outside_room
            .filter(|_| saved > 0)
            .map(|room_id| Outside {
                room_id,
                items: external,
                second_items: second_external,
            });
        let source_furni_id = crate::subvariables::creator(&b.class).then_some(b.live);
        let w = &mut self.preset.wired;
        for (name, id) in def.variables {
            w.variables_map.entry(name).or_insert(id);
        }
        let variable_id = (kind == Kind::Variable).then(|| {
            if (def.variable_id.is_empty() || def.variable_id == "0") && local {
                w.variables_map.get(&config).cloned().unwrap_or_default()
            } else {
                def.variable_id
            }
        });
        // Keep source slot lengths verbatim. In particular an OR add-on can
        // select conditions with items while having zero furniture sources.
        let row = Row {
            wired_id,
            source_furni_id,
            config,
            items,
            second_items,
            outside,
            options: def.options,
            variable_ids: def.variable_ids,
            furni_sources: def.furni_sources,
            user_sources: def.user_sources,
            variable_id,
            delay: (kind == Kind::Effect).then_some(def.delay),
            quantifier: (kind == Kind::Condition).then_some(def.quantifier),
            filter: (kind == Kind::Selector).then_some(def.filter),
            inverse: (kind == Kind::Selector).then_some(def.inverse),
        };
        match kind {
            Kind::Effect => &mut w.effects,
            Kind::Trigger => &mut w.triggers,
            Kind::Variable => &mut w.variables,
            Kind::Selector => &mut w.selectors,
            Kind::Addon => &mut w.addons,
            Kind::Condition => &mut w.conditions,
        }
        .push(row);
        self.omitted_links += missing;
        self.saved_links += saved;
        self.omitted_bindings += omitted_bindings;
        self.preset.bindings.extend(bindings);
        self.completed += 1;
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.completed != self.boxes.len() {
            return Err("Some WIRED settings still need to be copied.".into());
        }
        serde_json::to_vec(&self.preset).map_err(|e| e.to_string())
    }
}
