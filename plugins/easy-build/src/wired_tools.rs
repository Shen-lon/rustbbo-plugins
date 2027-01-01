//! Room-local, read-only WIRED hover links. Open at most one editor at a time.
//! The regular job timer drives reads. Drawing only follows cached furniture IDs.
use crate::{EasyBuild, decode, preset::Kind, restore::Catalog};
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

mod cache;
mod display;
use cache::Cache;

pub(super) const TAB: &str = "WIRED tools";
const SELECTION: Color = Color::rgb(38, 207, 255);
const VARIABLE: Color = Color::rgb(255, 197, 50);
const REVERSE: Color = Color::rgb(255, 99, 176);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Switches {
    selection: bool,
    variable: bool,
    reverse: bool,
    all: bool,
}

impl Switches {
    fn active(&self) -> bool {
        self.selection || self.variable || self.scan_room()
    }

    fn scan_room(&self) -> bool {
        self.reverse || self.all
    }
}

struct Read {
    id: i32,
    kind: Kind,
    deadline: Duration,
    sent: bool,
}

#[derive(Default)]
pub(super) struct Tools {
    switches: Switches,
    checking: bool,
    hovered: Option<FurniId>,
    selected: Option<FurniId>,
    recheck: bool,
    display: display::Display,
    room: Option<i32>,
    cache: Cache,
    pending: Option<Read>,
    manual: Option<(i32, Duration)>,
    editing: Option<i32>,
}

impl EasyBuild {
    pub(super) fn wired_view(&mut self, ui: &mut Ui) {
        let room = Room.info();
        let allowed = room
            .as_ref()
            .is_some_and(|r| self.wired_read.unwrap_or_else(|| r.is_mine()));
        if let Some(info) = room {
            if self.links.room != Some(info.id) {
                self.links.reset();
                self.links.room = Some(info.id);
            }
            if self.wired_read.is_none() && !allowed && !self.links.checking {
                // Enabled after entry? The client only answers this for readers.
                self.links.checking = true;
                Wired.ask_variables();
            }
        } else {
            self.links.reset();
        }
        self.links.view(ui, allowed);
    }

    pub(super) fn reading_links(&self) -> bool {
        self.importing.is_none()
            && !self.layout_running()
            && !self.mover.running()
            && self.links.needs_step()
    }
}

impl Tools {
    pub(super) fn reset(&mut self) {
        self.hide();
        *self = Self::default();
    }

    pub(super) fn hide(&mut self) {
        self.display.clear();
    }

    pub(super) fn checking(&self) -> bool {
        self.checking
    }

    pub(super) fn permission(&mut self, allowed: bool) {
        if allowed {
            self.checking = false;
        } else {
            self.reset();
        }
    }

    fn view(&mut self, ui: &mut Ui, allowed: bool) {
        if !allowed {
            ui.text("You need WIRED inspection rights in this room.")
                .small();
        }
        let before = self.switches;
        ui.enabled(allowed, |ui| {
            ui.toggle("Link WIRED to its selection", &mut self.switches.selection);
            ui.toggle("Link WIRED to variable box", &mut self.switches.variable);
            ui.toggle("Link furni to WIRED *", &mut self.switches.reverse);
            ui.toggle("Show all connections *", &mut self.switches.all);
        });
        ui.text("* Scans every WIRED in the room. Cached boxes are reused.")
            .small();
        if !allowed {
            self.switches = Switches::default();
            return;
        }
        if !self.switches.active() {
            self.hovered = None;
            self.selected = None;
            self.recheck = false;
            self.hide();
            return;
        }
        if before != self.switches {
            self.display.first_page();
            self.sync_selection();
        }
        if self.switches.all {
            ui.text("Shows all furniture and variable links in the room.")
                .small();
        } else {
            ui.text("Hover over an item or select it to keep its links visible.")
                .small();
        }
        self.display.controls(ui);
        if self.switches.selection || self.switches.all {
            ui.text("Blue · Furniture selected by the WIRED")
                .small()
                .color(Color::rgb(0, 100, 145));
        }
        if self.switches.variable || self.switches.all {
            ui.text("Gold · Variable boxes used by the WIRED")
                .small()
                .color(Color::rgb(134, 83, 0));
            if self
                .cache
                .catalog
                .as_ref()
                .is_some_and(|c| c.unavailable(Clock.open_for()))
            {
                ui.text("Variable list unavailable. Refresh links to try again.")
                    .small();
            }
        }
        if self.switches.reverse && !self.switches.all {
            ui.text("Pink · WIREDs that select this furniture")
                .small()
                .color(Color::rgb(154, 37, 91));
        }
        if self.switches.scan_room() && self.cache.indexed {
            ui.text(format!(
                "WIREDs cached · {} / {}",
                self.cache.saved.len(),
                self.cache.boxes.len()
            ))
            .small();
        }
        if !self.cache.missed.is_empty() {
            ui.text(format!(
                "WIREDs without a reply · {}. Some links may be missing.",
                self.cache.missed.len()
            ))
            .small();
            if ui.link("Retry missing boxes").clicked() {
                self.cache.retry();
            }
        }
        if ui.link("Refresh links").clicked() {
            self.hide();
            self.cache = Cache::default();
            self.hovered = None;
            self.sync_selection();
        }
    }

    fn focus(&self) -> Option<FurniId> {
        self.selected.or(self.hovered)
    }

    fn sync_selection(&mut self) {
        self.selected = Furniture.selected().map(|f| {
            self.cache.register(&f);
            f.id
        });
    }

    // The host updates its selection after a click has passed the plugin.
    // Recheck once on the next step even if the pointer never moves.
    pub(super) fn check_selection(&mut self) {
        self.recheck = self.switches.active() && !self.switches.all;
    }

    pub(super) fn clicked(&mut self, target: &Target) {
        if !matches!(target, Target::Window) {
            self.hover(target);
        }
        self.check_selection();
    }

    pub(super) fn hover(&mut self, target: &Target) {
        if !self.switches.active() {
            return;
        }
        if !self.switches.all && self.selected.is_some() {
            self.sync_selection();
        }
        self.hovered = target.furni().map(|f| {
            self.cache.register(f);
            f.id
        });
    }

    fn forward(&self) -> Option<i32> {
        let focus = self.focus()?;
        (!focus.on_wall
            && (self.switches.selection || self.switches.variable)
            && self.cache.unread.contains(&focus.number))
        .then_some(focus.number)
    }

    fn needs_variables(&self) -> bool {
        if self.switches.all {
            return self.cache.uses_variables();
        }
        self.switches.variable
            && self
                .focus()
                .filter(|f| !f.on_wall)
                .and_then(|f| self.cache.saved.get(&f.number))
                .is_some_and(|links| !links.variables.is_empty())
    }

    fn needs_step(&self) -> bool {
        self.recheck
            || self.pending.is_some()
            || self.forward().is_some()
            || (self.switches.scan_room() && (!self.cache.indexed || !self.cache.unread.is_empty()))
            || (self.needs_variables()
                && (!self.cache.indexed
                    || !self.cache.variables.is_empty()
                    || self.cache.catalog.is_none()))
    }

    pub(super) fn tick(&mut self) {
        let now = Clock.open_for();
        if Room.info().is_none_or(|info| Some(info.id) != self.room) {
            self.reset();
            return;
        }
        if std::mem::take(&mut self.recheck) {
            self.sync_selection();
        }
        if let Some(read) = &self.pending {
            if now < read.deadline {
                return;
            }
            if self.cache.unread.contains(&read.id) {
                self.cache.miss(read.id);
            }
            self.pending = None;
        }
        if let Some(id) = self.forward() {
            self.open(id, now);
            return;
        }
        let variables = self.needs_variables();
        if !self.cache.indexed && (self.switches.scan_room() || variables) {
            for item in Furniture.all() {
                self.cache.register(&item);
            }
            self.cache.indexed = true;
            return;
        }
        if variables && self.cache.catalog.is_none() {
            self.cache.catalog = Some(Catalog::request(now));
            return;
        }
        let next = if variables && !self.cache.variables.is_empty() {
            self.cache.variables.first()
        } else if self.switches.scan_room() {
            self.cache.unread.first()
        } else {
            None
        };
        if let Some(&id) = next {
            self.open(id, now);
        }
    }

    fn open(&mut self, id: i32, now: Duration) {
        self.pending = Some(Read {
            id,
            kind: self.cache.boxes[&id].kind,
            deadline: now + crate::export::TIMEOUT,
            sent: false,
        });
        Outgoing::Open.send(id);
    }

    pub(super) fn receive(&mut self, packet: &PacketIn) -> bool {
        match packet.name {
            Incoming::WiredAllVariablesDiffs => {
                self.cache.receive_catalog(&packet.body);
                return false;
            }
            Incoming::WiredSaveSuccess => {
                if let Some(id) = self.editing.take() {
                    self.cache.invalidate(id);
                }
                return false;
            }
            Incoming::WiredValidationError => {
                self.editing = None;
                return false;
            }
            _ => {}
        }
        let pending = self
            .pending
            .as_ref()
            .filter(|r| r.kind.reply() == packet.name);
        let manual = self.manual.and_then(|(id, deadline)| {
            let info = self.cache.boxes.get(&id)?;
            (info.kind.reply() == packet.name && Clock.open_for() < deadline).then_some(id)
        });
        if pending.is_none() && manual.is_none() {
            return false;
        }
        let Ok(def) = decode::definition(packet.name, &packet.body) else {
            return false;
        };
        let ours = pending.is_some_and(|r| r.id == def.id);
        let user = manual == Some(def.id);
        if ours {
            self.pending = None;
        }
        if user {
            self.manual = None;
        }
        if ours || user {
            self.cache.save(def);
        }
        ours && !user
    }

    pub(super) fn outgoing(&mut self, packet: &PacketOut) {
        if self.cache.boxes.is_empty() {
            return;
        }
        let Some(id) = packet.read::<i32>() else {
            return;
        };
        if packet.name == Outgoing::Open {
            // Rustbbo routes the plugin's own Open through packet_out as well.
            // A second Open is the player's, even if it is for the same box.
            if let Some(read) = &mut self.pending
                && read.id == id
                && !read.sent
            {
                read.sent = true;
            } else if self.switches.active() && self.cache.boxes.contains_key(&id) {
                self.manual = Some((id, Clock.open_for() + crate::export::TIMEOUT));
            }
        } else {
            self.editing = self.cache.boxes.contains_key(&id).then_some(id);
        }
    }

    pub(super) fn added(&mut self, f: &Furni) {
        if self.cache.indexed {
            self.cache.register(f);
        }
    }

    pub(super) fn removed(&mut self, id: FurniId) {
        if self.selected == Some(id) {
            self.selected = None;
        }
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        if !id.on_wall && self.pending.as_ref().is_some_and(|r| r.id == id.number) {
            self.pending = None;
        }
        if !id.on_wall && self.manual.is_some_and(|(n, _)| n == id.number) {
            self.manual = None;
        }
        if !id.on_wall && self.editing == Some(id.number) {
            self.editing = None;
        }
        self.cache.remove(id);
    }

    pub(super) fn draw(&mut self, over: &mut Overlay, highlight: bool) {
        if !self.switches.active() {
            return;
        }
        if !self.switches.all && (self.selected.is_some() || self.recheck) {
            self.sync_selection();
        }
        let focus = if self.switches.all {
            None
        } else {
            self.focus()
        };
        self.display
            .draw(over, &mut self.cache, self.switches, focus, highlight);
    }
}
