//! Positions are only known after the client observes the room or an item update.
//! Keep structured coordinates. Never save owner records, wall text or raw packet data.
use plugins::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spot {
    x: i16,
    y: i16,
    dx: i16,
    dy: i16,
    right: bool,
}
impl Spot {
    pub fn parse(location: &str) -> Option<Self> {
        fn pair(s: &str) -> Option<(i16, i16)> {
            let (x, y) = s.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        }
        let mut words = location.split_ascii_whitespace();
        let (x, y) = pair(words.next()?.strip_prefix(":w=")?)?;
        let (dx, dy) = pair(words.next()?.strip_prefix("l=")?)?;
        let right = match words.next()? {
            "r" => true,
            "l" => false,
            _ => return None,
        };
        if words.next().is_some() {
            return None;
        }
        Self::new(x.into(), y.into(), dx.into(), dy.into(), right)
    }
    pub fn new(x: i32, y: i32, dx: i32, dy: i32, right: bool) -> Option<Self> {
        let s = Self {
            x: x.try_into().ok()?,
            y: y.try_into().ok()?,
            dx: dx.try_into().ok()?,
            dy: dy.try_into().ok()?,
            right,
        };
        s.valid().then_some(s)
    }
    pub fn valid(self) -> bool {
        (-1..=1024).contains(&self.x)
            && (-1..=1024).contains(&self.y)
            && (-4096..=4096).contains(&self.dx)
            && (-4096..=4096).contains(&self.dy)
    }
    pub fn offset(self, right: i32, up: i32) -> Option<Self> {
        Self::new(
            self.x.into(),
            self.y.into(),
            i32::from(self.dx).checked_add(right)?,
            i32::from(self.dy).checked_sub(up)?,
            self.right,
        )
    }
    pub fn fields(self) -> ([String; 4], bool) {
        (
            [self.x, self.y, self.dx, self.dy].map(|i| i.to_string()),
            self.right,
        )
    }
    pub fn wire(self) -> String {
        format!(
            ":w={},{} l={},{} {}",
            self.x,
            self.y,
            self.dx,
            self.dy,
            if self.right { "r" } else { "l" }
        )
    }
    pub fn label(self) -> String {
        format!(
            "{} ({}, {})  offset {}, {}",
            if self.right { "Right" } else { "Left" },
            self.x,
            self.y,
            self.dx,
            self.dy
        )
    }
}

#[derive(Default)]
pub(crate) struct Positions {
    pub by_id: BTreeMap<i32, Spot>,
    pub revision: u64,
}
impl Positions {
    pub fn clear(&mut self) {
        self.by_id.clear();
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn forget(&mut self, id: i32) {
        if self.by_id.remove(&id).is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub fn observe(&mut self, p: &PacketIn) {
        if p.is_cancelled() {
            return;
        }
        if p.name == Incoming::WiredMovements && self.by_id.is_empty() {
            return;
        }
        let Ok(changes) = crate::details::wall_positions(p.name, &p.body) else {
            // Unreadable position data must not be used by a later restore.
            self.clear();
            return;
        };
        if p.name == Incoming::Items {
            self.clear();
        }
        for (id, spot) in changes {
            if p.name == Incoming::WiredMovements && !self.by_id.contains_key(&id) {
                continue;
            }
            if let Some(s) = spot {
                if self.by_id.insert(id, s) != Some(s) {
                    self.revision = self.revision.wrapping_add(1);
                }
            } else {
                self.forget(id);
            }
        }
    }
}
