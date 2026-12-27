//! Single-furniture tools. No editing switch survives the panel or a room change.
use crate::{inspect, placement, preset};
use plugins::prelude::*;
use std::collections::VecDeque;
mod edits;
use edits::{Engine, Value};
const SIDES: [&str; 8] = [
    "0 North",
    "1 North east",
    "2 East",
    "3 South east",
    "4 South",
    "5 South west",
    "6 West",
    "7 North west",
];

pub(crate) const TAB: &str = "Tools";
const FRESH: Duration = Duration::from_millis(650);
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PENDING: usize = 24;
const Z: &str = "@altitude";
const STATE: &str = "@state";

#[derive(Clone, Copy, PartialEq, Default)]
enum Sample {
    #[default]
    None,
    State,
    Height,
    Paint,
    Facing,
}

struct DropMatch {
    class: String,
    tile: Tile,
    values: Vec<Value>,
    at: Duration,
}
struct Request {
    item: Furni,
    values: Vec<Value>,
}

#[derive(Default)]
pub(crate) struct Tool {
    state: Option<i32>,
    height_cm: Option<i32>,
    class: String,
    pub(crate) wired_states: bool,
    paste: bool,
    on_drop: bool,
    on_click: bool,
    sample: Sample,
    room: Option<i32>,
    seen: Option<Duration>,
    drops: VecDeque<DropMatch>,
    force_state: bool,
    force_height: bool,
    force_rotation: bool,
    force_color: bool,
    color: Option<Color>,
    rotation: u8,
    queue: VecDeque<Request>,
    engine: Engine,
    status: String,
}

fn ordinary(code: &str) -> bool {
    !code.is_empty()
        && preset::Kind::from_code(code).is_none()
        && placement::stack_size(code).is_none()
}
fn name(f: &Furni) -> &str {
    if f.class.name.is_empty() {
        &f.class.code
    } else {
        &f.class.name
    }
}
impl Tool {
    pub(crate) fn state_override(&self) -> Result<Option<(String, i32)>, String> {
        if !self.paste {
            return Ok(None);
        }
        let code = self.class.trim();
        if !ordinary(code) {
            return Err("Choose an ordinary floor type in Placing tools.".into());
        }
        let state = self
            .state
            .ok_or("Enter or copy a state in Placing tools.")?;
        Ok(Some((code.into(), state)))
    }
    pub(crate) fn paste_note(&self, ui: &mut Ui) {
        if self.paste {
            match self.state_override() {
                Ok(Some((code, state))) => {
                    ui.text(format!("{code} will use state {state}.")).small();
                }
                Err(e) => {
                    ui.text(e).small();
                }
                _ => {}
            }
        }
        if self.wired_states {
            ui.text("WIRED Inspect is on for Paste.").small();
        }
    }
    pub(crate) fn disarm(&mut self) {
        self.sample = Sample::None;
        self.on_click = false;
        self.on_drop = false;
        self.drops.clear();
        self.queue.clear();
        self.stop_edit();
        self.seen = None;
        self.status.clear();
    }
    fn live(&self, now: Duration) -> bool {
        self.room.is_some() && self.seen.is_some_and(|at| now.saturating_sub(at) <= FRESH)
    }
    pub(crate) fn expires_at(&self) -> Option<Duration> {
        if self.sample == Sample::None && !self.on_click && !self.on_drop {
            return None;
        }
        self.seen.map(|seen| seen + FRESH)
    }
    pub(crate) fn escape(&mut self) -> bool {
        if self.sample == Sample::None && !self.on_click && !self.on_drop {
            return false;
        }
        self.disarm();
        true
    }
    fn sample_button(&mut self, ui: &mut Ui, mode: Sample, label: &str) {
        let active = self.sample == mode;
        let mut clicked = false;
        ui.column(|ui| {
            ui.space(if mode == Sample::Paint { 9 } else { 5 });
            clicked = ui
                .link(if active { "Cancel pick" } else { label })
                .tip(if active {
                    "Stop picking"
                } else {
                    "Click a floor item to sample this value"
                })
                .clicked();
        });
        if clicked {
            self.disarm();
            if !active {
                self.seen = Some(Clock.open_for());
                self.sample = mode;
            }
        }
    }
    fn values(&self) -> Option<Vec<Value>> {
        let mut v = vec![];
        if self.force_rotation {
            v.push(Value::Facing(*Direction::ALL.get(self.rotation as usize)?));
        }
        if self.force_height {
            v.push(Value::Height(self.height_cm?));
        }
        if self.force_state {
            v.push(Value::State(self.state?));
        }
        if self.force_color {
            v.push(Value::Paint(self.color.unwrap_or(Color::WHITE)));
        }
        (!v.is_empty()).then_some(v)
    }
    fn configure(&mut self, ui: &mut Ui, editable: bool) {
        ui.title("Furniture");
        // Keep the four traits in fixed rows. Toggling one must not move
        // another row under the pointer or enable edits in the room.
        let mut edited = false;
        ui.row(|ui| {
            edited |= ui
                .toggle("Force state", &mut self.force_state)
                .tip("Apply this state to clicked or newly placed furniture")
                .changed();
            let enabled = self.force_state || self.paste;
            ui.enabled(enabled, |ui| {
                ui.grid(2, |ui| {
                    let mut state = self.state.unwrap_or_default();
                    edited |= ui
                        .number("", &mut state, 0..=i32::MAX)
                        .step(1.)
                        .tip("State")
                        .changed();
                    if enabled {
                        self.state = Some(state);
                    }
                    self.sample_button(ui, Sample::State, "Copy state");
                });
            });
        });
        ui.row(|ui| {
            edited |= ui
                .toggle("Force altitude", &mut self.force_height)
                .tip("Adjust Z in steps of 0.01")
                .changed();
            ui.enabled(self.force_height, |ui| {
                ui.grid(2, |ui| {
                    let mut z = f64::from(self.height_cm.unwrap_or_default()) / 100.;
                    edited |= ui
                        .number("", &mut z, 0.0..=80.0)
                        .decimals(2)
                        .step(0.01)
                        .tip("Z")
                        .changed();
                    if self.force_height {
                        self.height_cm = Some((z * 100.).round() as i32);
                    }
                    self.sample_button(ui, Sample::Height, "Copy height");
                });
            });
        });
        ui.row(|ui| {
            edited |= ui
                .toggle("Force rotation", &mut self.force_rotation)
                .tip(format!(
                    "Facing {}. 0 North, 2 East, 4 South, 6 West",
                    SIDES[self.rotation as usize]
                ))
                .changed();
            ui.enabled(self.force_rotation, |ui| {
                ui.grid(2, |ui| {
                    edited |= ui
                        .number("", &mut self.rotation, 0..=7)
                        .step(1.)
                        .tip("Rotation")
                        .changed();
                    self.sample_button(ui, Sample::Facing, "Copy rotation");
                });
            });
        });
        ui.row(|ui| {
            edited |= ui
                .toggle("Force recolor", &mut self.force_color)
                .tip("Choose a color available in the target item's palette")
                .changed();
            ui.enabled(self.force_color, |ui| {
                ui.grid(2, |ui| {
                    let mut color = self.color.unwrap_or(Color::WHITE);
                    edited |= ui.color("", &mut color).tip("Color").changed();
                    if self.force_color {
                        self.color = Some(color);
                    }
                    self.sample_button(ui, Sample::Paint, "Copy color");
                });
            });
        });
        if edited {
            self.sample = Sample::None;
            self.queue.clear();
            self.drops.clear();
            self.stop_edit();
            self.status.clear();
            if editable && (self.on_click || self.on_drop) {
                Wired.ask_variables();
            }
        }
        if self.sample != Sample::None {
            ui.text("Click a floor item to copy its value.").bold();
        }
        let can_edit =
            editable || (!self.force_state && !self.force_height && !self.force_rotation);
        if !can_edit && (self.on_click || self.on_drop) {
            self.disarm();
            self.seen = Some(Clock.open_for());
        }
        ui.title("Apply");
        ui.enabled(can_edit && self.room.is_some(), |ui| {
            ui.row(|ui| {
                let click = ui
                    .toggle("On click", &mut self.on_click)
                    .tip("Change each floor item you click. Escape stops editing.")
                    .changed();
                let drop = ui
                    .toggle("On drop", &mut self.on_drop)
                    .tip("Change new floor items you place while Placing tools is open")
                    .changed();
                if click || drop {
                    self.drops.clear();
                    self.queue.clear();
                    self.status.clear();
                    self.sample = Sample::None;
                    if editable && (self.on_click || self.on_drop) {
                        Wired.ask_variables();
                    }
                }
            });
        });
        if !can_edit {
            ui.text("State, altitude and rotation need WIRED editing rights.")
                .small();
        }
        if !self.status.is_empty() {
            ui.text(&self.status).small();
        }
    }
    pub(crate) fn view(&mut self, ui: &mut Ui) {
        let now = Clock.open_for();
        let room = Room.info().map(|r| r.id);
        if self.room != room
            || self
                .seen
                .is_some_and(|at| now.saturating_sub(at) > Duration::from_secs(1))
        {
            self.disarm();
            self.room = room;
        }
        self.seen = Some(now);
        self.configure(ui, room.is_some() && Wired.can_edit());
        ui.title("Paste");
        ui.grid(2, |ui| {
            if ui
                .toggle("Override saved state", &mut self.paste)
                .tip("Use the state above for one furniture class when pasting")
                .changed()
            {
                self.sample = Sample::None;
            }
            if ui
                .toggle("WIRED Inspect", &mut self.wired_states)
                .tip("Set states with WIRED Inspect when pasting")
                .changed()
                && self.wired_states
            {
                Wired.ask_variables();
            }
        });
        if self.paste {
            ui.row(|ui| {
                if !self.class.is_empty() {
                    ui.furni_icon(&self.class).tip(&self.class);
                }
                ui.input("Furniture class", &mut self.class)
                    .placeholder("Use Copy state to fill")
                    .longest(100);
            });
            if let Err(e) = self.state_override() {
                ui.text(e).small();
            }
        }
    }

    pub(crate) fn draw(&mut self, over: &mut Overlay) {
        if self.seen.is_none() {
            return;
        }
        if !self.live(Clock.open_for()) {
            // A hover-only session needs no timer. Stop checking the clock
            // after its last frame until the Placing tools tab is drawn again.
            if self.expires_at().is_none() {
                self.seen = None;
            }
            return;
        }
        let Target::Furni(f) = Pointer.target() else {
            return;
        };
        if f.id.on_wall {
            return;
        }
        let states = f.class.states();
        let state = match states.iter().max().filter(|&&max| max >= f.state) {
            Some(max) => format!("State {} / {max}", f.state),
            None => format!("State {}", f.state),
        };
        let mut text = format!(
            "{state}  ·  Z {:.2}  ·  Rot {}",
            f.height, f.direction as u8
        );
        if self.sample == Sample::Paint {
            if let Some(color) = f.color() {
                text.push_str(&format!("  ·  #{:06X}", color.number()));
            }
        } else if self.sample == Sample::None
            && self.on_click
            && let Some(values) = self.values()
        {
            let targets = values
                .into_iter()
                .map(|v| match v {
                    Value::State(n) => format!("State {n}"),
                    Value::Height(z) => format!("Z {:.2}", z as f32 / 100.),
                    Value::Facing(d) => format!("Rot {}", d as u8),
                    Value::Paint(c) => format!("#{:06X}", c.number()),
                })
                .collect::<Vec<_>>()
                .join("  ");
            text.push_str(&format!("  →  {targets}"));
        }
        over.furni(f.id)
            .text(text)
            .background(Color::rgb(15, 42, 55));
    }

    pub(crate) fn captures(&self, target: &Target) -> bool {
        (self.sample != Sample::None || (self.on_click && self.values().is_some()))
            && matches!(target, Target::Furni(_))
            && self.live(Clock.open_for())
    }
    pub(crate) fn click(&mut self, target: &Target) -> bool {
        if !self.captures(target) {
            return false;
        }
        let Target::Furni(f) = target else {
            return false;
        };
        if f.id.on_wall || f.tile.is_none() {
            self.status = "Choose a floor item.".into();
            return true;
        }
        match std::mem::take(&mut self.sample) {
            Sample::State => {
                if f.state < 0 {
                    self.status = "Choose a piece with a nonnegative state.".into();
                    return true;
                }
                self.state = Some(f.state);
                self.class = f.class.code.clone();
                self.status = format!("Copied state {} from {}.", f.state, name(f));
            }
            Sample::Height => {
                if !(0.0..=80.0).contains(&f.height) {
                    self.status = "Choose a height from 0 to 80.".into();
                    return true;
                }
                self.height_cm = Some((f.height * 100.).round() as i32);
                self.status = format!("Copied height {:.2} from {}.", f.height, name(f));
            }
            Sample::Paint => {
                if let Some(color) = f.color() {
                    self.color = Some(color);
                    self.status = format!("Copied #{:06X} from {}.", color.number(), name(f));
                } else {
                    self.status = "Choose a recolorable item.".into();
                }
            }
            Sample::Facing => {
                self.rotation = f.direction as u8;
                self.status = format!("Copied rotation {}.", f.direction as u8);
            }
            Sample::None => {
                if let Some(values) = self.values() {
                    self.enqueue(f, values);
                }
            }
        }
        true
    }
    pub(crate) fn placing(&mut self, place: &PlaceFurni) {
        if !self.on_drop || place.is_cancelled() {
            return;
        }
        let now = Clock.open_for();
        if !self.live(now) {
            return;
        }
        if let (Some(class), Some(tile), Some(values)) = (&place.class, place.tile, self.values())
            && ordinary(&class.code)
            && self.drops.len() < MAX_PENDING
        {
            self.drops.push_back(DropMatch {
                class: class.code.clone(),
                tile,
                values,
                at: now,
            });
        }
    }
    pub(crate) fn added(&mut self, f: &Furni) {
        if self.drops.is_empty() || f.id.on_wall {
            return;
        }
        let now = Clock.open_for();
        if !self.live(now) {
            return;
        }
        if let Some(at) = self.drops.iter().position(|d| {
            d.class == f.class.code && Some(d.tile) == f.tile && now.saturating_sub(d.at) < TIMEOUT
        }) {
            let d = self.drops.remove(at).unwrap();
            self.enqueue(f, d.values);
        }
    }
    fn enqueue(&mut self, f: &Furni, values: Vec<Value>) {
        if !ordinary(&f.class.code) || f.tile.is_none() {
            self.status = "Choose ordinary floor furniture.".into();
        } else if self.queue.len() >= MAX_PENDING {
            self.status = "Wait for pending edits.".into();
        } else if !self.queue.iter().any(|e| e.item.id == f.id) {
            self.queue.push_back(Request {
                item: f.clone(),
                values,
            });
        }
    }
}
