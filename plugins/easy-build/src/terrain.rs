//! The SDK's Room.height reports the surface but omits the stackable flag.
//! Remember the room's own height map and incremental changes, read-only.
use plugins::prelude::*;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

// Move, the paste preview and its running placements read the same room.
// Only the incoming packet handler updates it. A new room gets a new handle.
#[derive(Clone, Default)]
pub(crate) struct Terrain(Rc<RefCell<Grid>>);

#[derive(Default)]
struct Grid {
    width: usize,
    cells: Vec<u16>,
    // When enabled mid-room, the first packet may be a patch.
    updates: BTreeMap<Tile, u16>,
}

impl Terrain {
    pub fn receive(&mut self, p: &PacketIn) -> bool {
        if !matches!(p.name, Incoming::HeightMap | Incoming::HeightMapUpdate) {
            return false;
        }
        self.0.borrow_mut().receive(p)
    }

    pub fn known(&self) -> bool {
        !self.0.borrow().cells.is_empty()
    }

    pub fn blocked(&self, t: Tile) -> Option<bool> {
        let grid = self.0.borrow();
        let v = if grid.cells.is_empty() {
            *grid.updates.get(&t)?
        } else {
            if t.x < 0
                || t.y < 0
                || t.x as usize >= grid.width
                || t.y as usize >= grid.cells.len() / grid.width
            {
                return None;
            }
            grid.cells[t.y as usize * grid.width + t.x as usize]
        };
        // The default stack mask is bit 14. Reject negative/void cells too.
        Some(v & 0xc000 != 0)
    }

    pub fn blocked_area(&self, at: Tile, (w, h): (i32, i32)) -> bool {
        (at.x..at.x + w)
            .any(|x| (at.y..at.y + h).any(|y| self.blocked(Tile { x, y }) == Some(true)))
    }
}

impl Grid {
    fn receive(&mut self, p: &PacketIn) -> bool {
        let b = &p.body;
        match p.name {
            Incoming::HeightMap => {
                *self = Self::default();
                if b.len() < 8 {
                    return true;
                }
                let width = u32::from_be_bytes(b[0..4].try_into().unwrap()) as usize;
                let count = u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize;
                if width == 0
                    || width > 1024
                    || count > 1024 * 1024
                    || !count.is_multiple_of(width)
                    || b.len() != 8 + count * 2
                {
                    return true;
                }
                self.width = width;
                self.cells = b[8..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_be_bytes([p[0], p[1]]))
                    .collect();
            }
            Incoming::HeightMapUpdate => {
                if b.is_empty() || b.len() != 1 + b[0] as usize * 4 {
                    *self = Self::default();
                    return true;
                }
                for v in b[1..].as_chunks::<4>().0 {
                    let x = v[0] as usize;
                    if self.cells.is_empty() {
                        self.updates.insert(
                            (i32::from(v[0]), i32::from(v[1])).into(),
                            u16::from_be_bytes([v[2], v[3]]),
                        );
                    } else if x < self.width
                        && let Some(cell) = self.cells.get_mut(v[1] as usize * self.width + x)
                    {
                        *cell = u16::from_be_bytes([v[2], v[3]]);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
