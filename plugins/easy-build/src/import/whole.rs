//! Whole-room saves can use the saved origin or the regular area picker.
//! Keep the temporary map separate: the JSON, clipboard and cache stay pristine.
use super::*;
use crate::floorplan::{DoorEditor, Floorplan};

#[derive(Default)]
pub(super) struct Whole {
    pub(super) custom_position: bool,
    pad: Option<Pad>,
    applied: bool,
    restoring: bool,
    pub(super) failed: bool,
    changed: bool,
    reload: Option<Reload>,
    settle: Option<Duration>,
    cleanup_at: Option<Duration>,
}

// A room can disappear while the hotel rebuilds it. FloorHeightMap may be
// delivered on either side of RoomEntered, or before the leave event itself.
#[derive(Default)]
struct Reload {
    entered: bool,
    map_seen: bool,
    scan: Option<crate::floorplan::Scan>,
}

struct Pad {
    expanded: Floorplan,
    at: Tile,
    width: i32,
    height: i32,
    trigger: Option<Tile>,
}

#[test]
fn temporary_work_floor_keeps_high_tiles_and_holes() {
    let plan = Floorplan {
        map: "xxxxy\rxzxyz\r".into(),
        origin: (1, 1),
        entrance: None,
    };
    let pad = Pad::build(&plan, Options::default(), 0).unwrap();
    let width = pad.expanded.size().unwrap().0;
    for (x, level) in [None, Some(35.), None, Some(34.), Some(35.)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(pad.expanded.level(width, (x as i32, 1).into()), level);
    }
    assert_eq!(pad.expanded.level(width, pad.at), Some(35.));
}

impl Pad {
    fn contains(&self, t: Tile) -> bool {
        (self.at.x..self.at.x + self.width).contains(&t.x)
            && (self.at.y..self.at.y + self.height).contains(&t.y)
    }

    fn build(saved: &Floorplan, options: Options, triggers: usize) -> Result<Self, String> {
        let (w, h) = saved.size().ok_or("Invalid saved floorplan.")?;
        let (tw, th) = options
            .stack
            .and_then(placement::stack_size)
            .unwrap_or((1, 1));
        let slots = if options.stack.is_some() {
            usize::from(triggers > 0)
        } else {
            triggers
        };
        let width = tw.max(4);
        let height = th.max(4);
        // Keep parked triggers clear of the entire idle stack tile.
        let extra = if options.stack.is_some() && slots > 0 && tw == width && th == height {
            1
        } else if options.stack.is_none() {
            slots
                .saturating_sub((width * height) as usize)
                .div_ceil(width as usize)
        } else {
            0
        };
        if extra > 60 {
            return Err("Not enough floor for the parked triggers.".into());
        }
        let height = height + extra as i32;
        let mut best = None;
        // Never translate the map, cover an existing square or use the door border.
        // Prefer a pad touching the south edge at the east or west end.
        let at_level = |x, y| saved.level(w, Tile { x, y });
        for y in 1..=(64 - height).min(h as i32) {
            for x in 1..=(64 - width).min(w as i32) {
                let new_w = w.max((x + width) as usize);
                let new_h = h.max((y + height) as usize);
                if (new_w - 1) * (new_h - 1) > 3025 && (w - 1) * (h - 1) <= 3025 {
                    continue;
                }
                let above = (x..x + width).find_map(|i| at_level(i, y - 1));
                let left = (y..y + height).find_map(|i| at_level(x - 1, i));
                let right = (y..y + height).find_map(|i| at_level(x + width, i));
                let below = (x..x + width).find_map(|i| at_level(i, y + height));
                let Some(level) = above.or(left).or(right).or(below) else {
                    continue;
                };
                if (y..y + height).any(|j| (x..x + width).any(|i| at_level(i, j).is_some())) {
                    continue;
                }
                let contacts = (x..x + width)
                    .filter(|&i| at_level(i, y - 1).is_some())
                    .count();
                let rank = (above.is_none(), -y, std::cmp::Reverse(contacts), -x);
                if best.as_ref().is_none_or(|(r, _, _)| rank < *r) {
                    best = Some((rank, Tile { x, y }, level));
                }
            }
        }
        let (_, at, level) = best.ok_or("There is no space to extend this floorplan.")?;
        let mut map = String::new();
        for y in 0..(h as i32).max(at.y + height) {
            for x in 0..(w as i32).max(at.x + width) {
                let z = if (at.x..at.x + width).contains(&x) && (at.y..at.y + height).contains(&y) {
                    Some(level)
                } else {
                    at_level(x, y)
                };
                map.push(match z {
                    Some(z) => crate::floorplan::level_code(z).ok_or("Invalid floor height.")?,
                    None => 'x',
                });
            }
            map.push('\r');
        }
        let trigger = (slots > 0).then_some(Tile {
            x: at.x + width - 1,
            y: at.y + height - 1,
        });
        Ok(Self {
            expanded: Floorplan {
                map,
                ..saved.clone()
            },
            at,
            width,
            height,
            trigger,
        })
    }
}

impl Import {
    fn expected_floor(&self) -> Option<&Floorplan> {
        let saved = self.preset.floorplan.as_ref()?;
        Some(if self.whole.restoring {
            saved
        } else {
            self.whole.pad.as_ref().map_or(saved, |p| &p.expanded)
        })
    }

    pub(crate) fn await_return(&mut self, room: i32) -> bool {
        // Never replay a placement, move or WIRED write on re-entry.
        let before_drop = self.whole.applied
            && (matches!(self.stage, Stage::Check | Stage::PrepareSpare)
                || (self.stage == Stage::Drop
                    && self.dropping.as_ref().is_some_and(|p| !p.sent())));
        if room != self.room || (self.floor_wait.is_none() && !before_drop) {
            return false;
        }
        self.floor.clear();
        if before_drop {
            self.kit.discard_initial_stock();
            self.stage = Stage::Whole;
            self.dropping = None;
            self.helper = None;
            self.parking = None;
            self.staging = None;
        }
        self.whole.reload = Some(Reload::default());
        self.floor_wait = Some(Clock.open_for() + Duration::from_secs(30));
        true
    }

    pub(crate) fn entered_after_floor(&mut self, room: &RoomInfo) {
        if self.floor_wait.is_none() {
            return;
        }
        if room.id != self.room {
            self.abandon_reload("Entered a different room. Paste stopped.");
            return;
        }
        self.whole
            .reload
            .get_or_insert_with(Reload::default)
            .entered = true;
    }

    fn abandon_reload(&mut self, why: &str) {
        self.whole.reload = None;
        self.whole.applied = false;
        self.floor_result(Err(why));
    }

    pub(super) fn reload_pending(&self) -> bool {
        self.whole.reload.is_some()
    }

    pub(super) fn wait_for_floor(&mut self, deadline: Duration) {
        let now = Clock.open_for();
        if now >= deadline {
            if self.reload_pending() {
                self.abandon_reload("The room or its floor was not ready in time.");
            } else {
                self.floor_result(Err("No confirmation from the hotel."));
            }
            return;
        }
        if !self.whole.reload.as_ref().is_some_and(|r| r.entered) {
            return;
        }
        let Some(info) = Room.info() else { return };
        if info.id != self.room {
            self.abandon_reload("Entered a different room. Paste stopped.");
            return;
        }
        if !info.is_mine() || (!self.preset.furni.is_empty() && !allowed(&info)) {
            return;
        }
        let reload = self.whole.reload.as_mut().unwrap();
        if !reload.map_seen {
            // Some reloads publish the map before the plugin sees RoomLeft.
            // Confirm the live base floor in bounded batches in that case.
            if reload.scan.is_none() {
                reload.scan = crate::floorplan::Scan::begin(&info);
            }
            let Some(scan) = &mut reload.scan else { return };
            match scan.batch(&mut |t| Room.floor_height(t)) {
                Ok(true) => {}
                Ok(false) => return,
                Err(_) => {
                    reload.scan = None;
                    return;
                }
            }
            let live = reload.scan.take().unwrap().finish((0, 0));
            if self.expected_floor().is_none_or(|f| !f.same_map(&live.map)) {
                return;
            }
        }
        self.whole.reload = None;
        self.confirm_floor();
    }

    fn confirm_floor(&mut self) {
        // UpdateFloorProperties includes the entrance. The matching map confirms both.
        self.whole.applied = !self.whole.restoring && self.whole.pad.is_some();
        self.floor_result(Ok(()));
    }

    pub(super) fn settling(&self) -> bool {
        self.whole
            .settle
            .is_some_and(|until| Clock.open_for() < until)
    }

    pub(super) fn whole_choices(&mut self) {
        let (w, h) = self.preset.floorplan.as_ref().unwrap().size().unwrap();
        self.door = DoorEditor::new(self.preset.floorplan.as_ref().unwrap(), w, h);
        self.whole = Whole::default();
        self.picker = Picking::None;
        self.stage = Stage::Whole;
        self.message.clear();
    }

    pub(super) fn whole_ui(&mut self, ui: &mut Ui) {
        let plan = self.preset.floorplan.as_ref().unwrap();
        let (w, h) = plan.size().unwrap();
        ui.text(format!(
            "{w} × {h} room, {}",
            crate::count(self.preset.furni.len(), "item")
        ))
        .bold();
        if !self.preset.wall_items.is_empty() {
            let total = self.preset.wall_items.values().sum::<usize>();
            let exact = self
                .preset
                .wall_positions
                .values()
                .map(Vec::len)
                .sum::<usize>();
            ui.text(format!("{exact}/{total} wall positions saved."))
                .small();
            if self.preset.furni.is_empty() {
                self.wall_list(ui);
            } else if exact > 0 && ui.link("Review walls only").clicked() {
                self.wall_restore
                    .open(self.room, &self.preset.wall_positions);
            }
        }
        let plan = self.preset.floorplan.as_ref().unwrap();
        if !self.preset.furni.is_empty() {
            let mut saved = false;
            let mut custom = false;
            ui.row(|ui| {
                saved = ui
                    .button("Paste the preset")
                    .tip("Use the saved position on the current floor")
                    .clicked();
                custom = ui
                    .button("Paste the preset at a custom place")
                    .tip("Preview on the current floor. Click a tile or enter X and Y.")
                    .clicked();
            });
            if saved {
                self.start_saved();
                return;
            }
            if custom {
                self.whole = Whole {
                    custom_position: true,
                    ..Whole::default()
                };
                self.requested = None;
                self.coords = Default::default();
                self.pick(Picking::Origin);
                return;
            }
        }
        ui.separator();
        self.door.show(ui, self.room_style);
        let label = if self.preset.furni.is_empty() {
            "Set room floor"
        } else {
            ui.text("Replaces the room floor and starts pasting. Temporary work space is removed at the end.").small();
            "Apply floorplan and paste"
        };
        if ui.button(label).clicked() {
            if let Err(why) = self.apply_room() {
                self.whole.failed = true;
                self.message = format!("Applying the floorplan failed. {why}");
            }
            return;
        }
        let copy = if self.whole.failed {
            ui.button("Copy floorplan").clicked()
        } else {
            ui.link("Copy floorplan").clicked()
        };
        if copy {
            Clipboard.write(&plan.map);
            self.message = "Floorplan copied.".into();
        }
    }

    fn apply_room(&mut self) -> Result<(), String> {
        let saved = self.preset.floorplan.as_ref().ok_or("Missing floorplan.")?;
        let door = self.door.chosen()?;
        let (w, _) = saved.size().ok_or("Invalid saved floorplan.")?;
        if door.is_some_and(|d| saved.level(w, d.tile()).is_none()) {
            return Err("Choose an entrance on a floor tile in the new plan.".into());
        }
        let pad = if self.preset.furni.is_empty() {
            None
        } else {
            let pad = Pad::build(saved, self.options, self.recipe.trigger_count)?;
            let origin = Tile::from(saved.origin);
            self.area(origin).validate(&RoomInfo {
                width: w as i32,
                length: saved.size().unwrap().1 as i32,
                ..Default::default()
            })?;
            for rel in self
                .cart
                .anchors
                .iter()
                .chain(&self.cart.extra_floor)
                .chain(&self.recipe.snapshot_tiles)
            {
                let t = Tile {
                    x: origin.x.saturating_add(rel.x),
                    y: origin.y.saturating_add(rel.y),
                };
                if saved.level(w, t).is_none() {
                    return Err("A saved position is outside the permanent floor.".into());
                }
            }
            Some(pad)
        };
        pad.as_ref()
            .map_or(saved, |p| &p.expanded)
            .apply(self.room, door, self.room_style)?;
        self.whole = Whole {
            pad,
            ..Default::default()
        };
        self.floor_wait = Some(Clock.open_for() + Duration::from_secs(10));
        self.message.clear();
        Ok(())
    }

    fn start_saved(&mut self) {
        self.floor.clear();
        self.whole.failed = false;
        self.anchor = self
            .preset
            .floorplan
            .as_ref()
            .map(|plan| plan.origin.into());
        self.base = f32::INFINITY;
        self.checked = 0;
        self.picker = Picking::None;
        self.stage = Stage::Check;
        self.message.clear();
    }

    pub(super) fn floor_reply(&mut self, p: &PacketIn) {
        if self.floor_wait.is_none() {
            if self.whole.applied
                && p.name == Incoming::FloorHeightMap
                && self
                    .whole
                    .pad
                    .as_ref()
                    .is_some_and(|pad| !pad.expanded.matches_update(&p.body))
            {
                self.whole.changed = true;
            }
            return;
        }
        if p.name == Incoming::FloorHeightMap {
            let matches = self
                .expected_floor()
                .is_some_and(|f| f.matches_update(&p.body));
            if let Some(reload) = &mut self.whole.reload {
                reload.map_seen = matches;
                reload.scan = None;
            } else if !matches {
                self.whole.changed = true;
                self.floor_result(Err("The hotel returned a different floorplan."));
            } else if Room
                .info()
                .is_some_and(|r| r.id == self.room && r.is_mine())
            {
                self.confirm_floor();
            } else {
                self.await_return(self.room);
                if let Some(reload) = &mut self.whole.reload {
                    reload.map_seen = true;
                }
            }
        }
    }

    pub(super) fn floor_result(&mut self, result: Result<(), &str>) {
        self.floor_wait = None;
        if self.whole.restoring {
            self.whole.restoring = false;
            self.whole.applied = false;
            if let Err(why) = result {
                self.whole.failed = true;
                self.message
                    .push_str(&format!(" Removing the temporary floor failed. {why}"));
            }
            self.end();
        } else if let Err(why) = result {
            self.whole.failed = true;
            self.message = format!("Applying the floorplan failed. {why}");
            self.end();
        } else if self.preset.furni.is_empty() {
            self.message = "Floorplan applied.".into();
            self.end();
        } else {
            self.whole.settle = Some(Clock.open_for() + Duration::from_millis(300));
            self.start_saved();
        }
    }

    pub(super) fn restore_floor(&mut self) -> bool {
        if !self.whole.applied {
            return false;
        }
        if self.whole.changed || self.picking_up.is_some() {
            self.whole.applied = false;
            self.message
                .push_str(" Temporary floor left in place. Check the room and stack tile.");
            self.whole.failed = true;
            return false;
        }
        // Start the delay only once pickup has been confirmed, or once the
        // paste finishes when there is no spare. Recheck occupancy afterwards.
        let now = Clock.open_for();
        let cleanup_at = self
            .whole
            .cleanup_at
            .get_or_insert(now + Duration::from_secs(1));
        if now < *cleanup_at {
            self.stage = Stage::Return;
            return true;
        }
        self.whole.applied = false;
        let plan = self.preset.floorplan.as_ref().unwrap();
        let result = plan.remove_pad(self.room);
        if let Err(why) = result {
            self.message
                .push_str(&format!(" Removing the temporary floor failed. {why}"));
            self.whole.failed = true;
            return false;
        }
        self.whole.restoring = true;
        self.stage = Stage::Return;
        self.floor_wait = Some(Clock.open_for() + Duration::from_secs(10));
        true
    }

    pub(super) fn work_origin(&self) -> Option<Tile> {
        self.whole.pad.as_ref().map(|pad| pad.at)
    }

    pub(super) fn on_pad(&self, t: Tile) -> bool {
        self.whole.applied && self.whole.pad.as_ref().is_some_and(|p| p.contains(t))
    }

    pub(super) fn auto_begin(&mut self, club: &mut Club) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| r.id == self.room && allowed(r))
            .ok_or("Room changed.")?;
        let origin = self.anchor.ok_or("Missing saved position.")?;
        self.area(origin).validate(&info)?;
        if self.recipe.trigger_count > 0 {
            let t = if let Some(pad) = &self.whole.pad {
                pad.trigger.unwrap()
            } else {
                crate::space::Space::empty_on(&self.floor, &info, origin, &[(1, 1)], None, |t| {
                    self.reserved(t)
                })
                .map(|(t, _)| t)
                .ok_or("No empty spot for the triggers.")?
            };
            self.staging = self.trigger_space(&info, t, &self.floor)?;
        }
        if let Some(code) = self.options.stack {
            if self.options.drop_spare {
                if let Some(pad) = &self.whole.pad {
                    self.parking = Some(pad.at);
                } else {
                    self.auto_spare(&info, origin);
                }
            } else {
                match self.room_tile(code, &info) {
                    Ok(tile) => {
                        self.parking = tile.tile;
                        self.helper = Some(tile);
                    }
                    Err(why) => {
                        self.message = why;
                        self.stage = Stage::Drop;
                        return Ok(());
                    }
                }
            }
        }
        self.begin(club)
    }
}
