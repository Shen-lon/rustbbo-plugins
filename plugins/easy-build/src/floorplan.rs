//! An optional whole-room extension to the G-Presets document.
//! Use the base floor, never the tops of furniture or the paste offsets.
use plugins::prelude::*;
use serde::{Deserialize, Serialize};

// The live room map uses base 36, even though Rustbbo's floor editor
// palette stops at w. The digit x is reserved for a hole, never height 33.
pub(crate) fn level_code(z: f32) -> Option<char> {
    if !(0.0..=35.0).contains(&z) || z.fract() != 0. {
        return None;
    }
    char::from_digit(z as u32, 36).filter(|c| *c != 'x')
}

fn tile_level(c: u8) -> Option<f32> {
    if c == b'x' || c.is_ascii_uppercase() {
        return None;
    }
    (c as char).to_digit(36).map(|h| h as f32)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Floorplan {
    pub map: String,
    pub origin: (i32, i32),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrance: Option<Entrance>,
}

pub(crate) struct Scan {
    door: Option<Tile>,
    total: usize,
    tiles: Vec<Tile>,
    rows: Vec<Vec<u8>>,
}

#[derive(Debug)]
pub(crate) enum ScanError {
    Missing(Tile),
    Unsupported(Tile, f32),
    Changed,
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(t) => write!(f, "Rustbbo returned no base height at ({}, {}).", t.x, t.y),
            Self::Unsupported(t, z) => write!(
                f,
                "Tile ({}, {}) has height {z}. This value cannot be encoded in a room map.",
                t.x, t.y
            ),
            Self::Changed => f.write_str("The floor changed. Copy the room again."),
        }
    }
}

impl Scan {
    pub fn begin(info: &RoomInfo) -> Option<Self> {
        if !(1..=64).contains(&info.width) || !(1..=64).contains(&info.length) {
            return None;
        }
        let tiles = Room.tiles();
        if tiles.is_empty() || tiles.len() > 4096 {
            return None;
        }
        Some(Self {
            door: info.door,
            total: tiles.len(),
            tiles,
            rows: vec![vec![b'x'; info.width as usize]; info.length as usize],
        })
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.total - self.tiles.len(), self.total)
    }

    pub fn batch(
        &mut self,
        height: &mut impl FnMut(Tile) -> Option<f32>,
    ) -> Result<bool, ScanError> {
        for _ in 0..384 {
            let Some(&t) = self.tiles.last() else {
                break;
            };
            let z = height(t).ok_or(ScanError::Missing(t))?;
            let code = level_code(z).ok_or(ScanError::Unsupported(t, z))?;
            let cell = self
                .rows
                .get_mut(t.y as usize)
                .and_then(|row| row.get_mut(t.x as usize))
                .ok_or(ScanError::Changed)?;
            *cell = code as u8;
            self.tiles.pop();
        }
        Ok(self.tiles.is_empty())
    }

    pub fn finish(self, origin: (i32, i32)) -> Floorplan {
        let mut map = String::new();
        for row in self.rows {
            map.extend(row.into_iter().map(char::from));
            map.push('\r');
        }
        let mut plan = Floorplan {
            map,
            origin,
            entrance: None,
        };
        if let Some(t) = self.door
            && let Some((width, _)) = plan.size()
            && plan.level(width, t).is_some()
        {
            plan.entrance = Some(plan.facing(width, t));
        }
        plan
    }
}

enum FloorUpdate {
    SetEntrance(Entrance, RoomStyle),
    KeepEntrance,
    RemovePad,
}

impl Floorplan {
    pub fn size(&self) -> Option<(usize, usize)> {
        if self.map.len() > 64 * 65 {
            return None;
        }
        let mut rows = self.map.strip_suffix('\r')?.split('\r').peekable();
        let width = rows.peek()?.len();
        if !(1..=64).contains(&width) {
            return None;
        }
        let mut n = 0;
        let mut floor = false;
        for row in rows {
            n += 1;
            if n > 64 || row.len() != width {
                return None;
            }
            for c in row.bytes() {
                match c {
                    b'x' => {}
                    _ if tile_level(c).is_some() => floor = true,
                    _ => return None,
                }
            }
        }
        floor.then_some((width, n))
    }

    pub fn level(&self, width: usize, t: Tile) -> Option<f32> {
        if t.x < 0 || t.y < 0 || t.x as usize >= width || t.y >= 64 {
            return None;
        }
        let c = *self
            .map
            .as_bytes()
            .get(t.y as usize * (width + 1) + t.x as usize)?;
        tile_level(c)
    }

    fn facing(&self, w: usize, t: Tile) -> Entrance {
        let direction = [
            Direction::East,
            Direction::South,
            Direction::West,
            Direction::North,
        ]
        .into_iter()
        .find(|d| self.level(w, d.from(t)).is_some())
        .unwrap_or(Direction::East);
        Entrance {
            x: t.x,
            y: t.y,
            direction: direction as i32,
        }
    }

    pub fn record(&mut self, door: Entrance) {
        if let Some((w, _)) = self.size()
            && self.level(w, door.tile()).is_some()
            && (0..8).contains(&door.direction)
        {
            self.entrance = Some(door);
        }
    }

    pub fn apply(
        &self,
        room: i32,
        entrance: Option<Entrance>,
        style: RoomStyle,
    ) -> Result<(), String> {
        let update = match entrance {
            Some(door) => FloorUpdate::SetEntrance(door, style),
            None => FloorUpdate::KeepEntrance,
        };
        self.update(room, update)
    }

    pub fn remove_pad(&self, room: i32) -> Result<(), String> {
        self.update(room, FloorUpdate::RemovePad)
    }

    fn update(&self, room: i32, update: FloorUpdate) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| r.id == room && r.is_mine())
            .ok_or("Only the room owner can change the floorplan.")?;
        let (width, _) = self.size().ok_or("Invalid floorplan.")?;
        let occupied = crate::space::occupied_tiles(&info);
        if let FloorUpdate::SetEntrance(door, _) = update {
            if self.level(width, door.tile()).is_none() || !(0..8).contains(&door.direction) {
                return Err("Choose an entrance on a floor tile in the new plan.".into());
            }
            if occupied.contains(&door.tile()) {
                return Err("Clear the entrance tile or choose another one.".into());
            }
        } else if matches!(update, FloorUpdate::RemovePad) {
            // The entrance was already set on permanent floor. A reload can
            // omit its coordinates. Never remove a known door with the pad.
            if info.door.is_some_and(|t| self.level(width, t).is_none()) {
                return Err("The current entrance is outside the saved floor.".into());
            }
        } else if info.door.is_none_or(|t| self.level(width, t).is_none()) {
            return Err("Select an entrance on the new floorplan.".into());
        }
        for tile in occupied {
            if self
                .level(width, tile)
                .is_none_or(|z| Room.floor_height(tile) != Some(z))
            {
                return Err(format!(
                    "Clear furniture at ({}, {}) before changing the floorplan.",
                    tile.x, tile.y
                ));
            }
        }
        if let FloorUpdate::SetEntrance(door, style) = update {
            let (wall, floor) = style.thickness.unwrap_or_default();
            if let Some(height) = style.height {
                Outgoing::UpdateFloorProperties.send((
                    self.map.as_str(),
                    door.x,
                    door.y,
                    door.direction,
                    wall,
                    floor,
                    height,
                ));
            } else {
                Outgoing::UpdateFloorProperties.send((
                    self.map.as_str(),
                    door.x,
                    door.y,
                    door.direction,
                    wall,
                    floor,
                ));
            }
        } else {
            Outgoing::UpdateFloorProperties.send(self.map.as_str());
        }
        Ok(())
    }

    pub fn matches_update(&self, body: &[u8]) -> bool {
        let Some(header) = body.get(5..7) else {
            return false;
        };
        let n = u16::from_be_bytes([header[0], header[1]]) as usize;
        body.get(7..7 + n)
            .and_then(|v| std::str::from_utf8(v).ok())
            .is_some_and(|s| self.same_map(s))
    }

    pub fn same_map(&self, other: &str) -> bool {
        // Room snapshots may trim empty margins on the right and bottom.
        fn rows(map: &str) -> Vec<&str> {
            let mut rows: Vec<_> = map
                .split('\r')
                .map(|r| r.trim_end_matches(['x', 'X']))
                .collect();
            while rows.last() == Some(&"") {
                rows.pop();
            }
            rows
        }
        let a = rows(&self.map);
        let b = rows(other);
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entrance {
    x: i32,
    y: i32,
    direction: i32,
}

fn number(bytes: &[u8], offset: usize) -> Option<i32> {
    Some(i32::from_be_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

impl Entrance {
    pub fn tile(self) -> Tile {
        (self.x, self.y).into()
    }

    pub fn read(body: &[u8]) -> Option<Self> {
        let direction = number(body, 8)?;
        (0..8).contains(&direction).then_some(Self {
            x: number(body, 0)?,
            y: number(body, 4)?,
            direction,
        })
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct RoomStyle {
    thickness: Option<(i32, i32)>,
    height: Option<i32>,
}

impl RoomStyle {
    pub fn observe(&mut self, p: &PacketIn) {
        match p.name {
            Incoming::RoomVisualizationSettings => {
                self.thickness = number(&p.body, 1)
                    .zip(number(&p.body, 5))
                    .filter(|(w, f)| (-2..=1).contains(w) && (-2..=1).contains(f));
            }
            Incoming::FloorHeightMap => self.height = number(&p.body, 1).filter(|h| *h >= 0),
            _ => {}
        }
    }
}

const FACING: [&str; 8] = [
    "North",
    "North-east",
    "East",
    "South-east",
    "South",
    "South-west",
    "West",
    "North-west",
];
const KEEP: &str = "Keep current";

#[derive(Default)]
pub(crate) struct DoorEditor {
    x: String,
    y: String,
    facing: String,
    label: &'static str,
}

impl DoorEditor {
    pub fn new(plan: &Floorplan, w: usize, h: usize) -> Self {
        let info = Room.info();
        let occupied = info
            .as_ref()
            .map(crate::space::occupied_tiles)
            .unwrap_or_default();
        let free = |t: Tile| plan.level(w, t).is_some() && !occupied.contains(&t);
        let current = info.and_then(|r| r.door);
        // Older files only had a map. Prefer a usable existing door, then
        // a single projecting door tile, then another accessible edge.
        let (door, label) = if let Some(e) = plan
            .entrance
            .filter(|e| free(e.tile()) && (0..8).contains(&e.direction))
        {
            (e, "Saved entrance")
        } else if let Some(t) = current.filter(|t| free(*t)) {
            return Self {
                x: t.x.to_string(),
                y: t.y.to_string(),
                facing: KEEP.into(),
                label: "Current entrance",
            };
        } else {
            let best = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| Tile { x, y }))
                .filter(|&t| free(t))
                .min_by_key(|&t| {
                    let exits = [
                        Direction::East,
                        Direction::South,
                        Direction::North,
                        Direction::West,
                    ]
                    .into_iter()
                    .filter(|d| {
                        free(d.from(t))
                            && (plan.level(w, d.from(t)).unwrap() - plan.level(w, t).unwrap()).abs()
                                <= 1.
                    })
                    .count();
                    (
                        exits == 0,
                        t.x != 0 && t.y != 0,
                        exits != 1,
                        exits == 4,
                        t.y,
                        t.x,
                    )
                });
            let Some(t) = best else {
                return Self {
                    label: "Choose an entrance",
                    facing: "East".into(),
                    ..Default::default()
                };
            };
            (plan.facing(w, t), "Suggested entrance")
        };
        Self {
            x: door.x.to_string(),
            y: door.y.to_string(),
            facing: FACING[door.direction as usize].into(),
            label,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, style: RoomStyle) {
        ui.text(self.label).bold();
        let mut edited = false;
        ui.row(|ui| {
            edited |= ui.input("Entrance X", &mut self.x).longest(2).changed();
            edited |= ui.input("Entrance Y", &mut self.y).longest(2).changed();
        });
        if edited && self.facing == KEEP {
            self.facing = "East".into();
        }
        let mut choices = FACING.map(String::from).to_vec();
        if self.facing == KEEP {
            choices.insert(0, KEEP.into());
        }
        edited |= ui.pick_text("Facing", &mut self.facing, &choices).changed();
        if edited {
            self.label = "Custom entrance";
        }
        if self.facing != KEEP && style.thickness.is_none() {
            ui.text("Wall and floor thickness will use Normal. Re-enter the room first to keep its settings.").small();
        }
    }

    pub fn chosen(&self) -> Result<Option<Entrance>, String> {
        if self.facing == KEEP {
            return Ok(None);
        }
        let coord = |s: &str| {
            s.trim()
                .parse::<i32>()
                .map_err(|_| "Enter the X and Y of the new entrance.")
        };
        let direction = FACING
            .iter()
            .position(|&s| s == self.facing)
            .ok_or("Choose a direction.")? as i32;
        Ok(Some(Entrance {
            x: coord(&self.x)?,
            y: coord(&self.y)?,
            direction,
        }))
    }
}
