//! Floor-only previews must check whole rotated footprints. A rug at
//! height zero can obstruct a roller without changing Room.height.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Ground {
    checked: Option<Tile>,
    pub blocked: Vec<usize>,
}

impl Ground {
    pub fn invalidate(&mut self) {
        self.checked = None;
    }
}

impl Import {
    pub(crate) fn ground_changed(&mut self) {
        self.ground.invalidate();
    }

    pub(super) fn check_ground(&mut self, info: &RoomInfo, origin: Tile) {
        if self.adjust.grounded.is_empty()
            || self.using_saved_position()
            || self.ground.checked == Some(origin)
        {
            return;
        }
        let occupied = crate::space::occupied_tiles(info);
        let mut reserved = BTreeMap::new();
        let mut blocked = BTreeSet::new();
        for &i in &self.adjust.grounded {
            let item = &self.preset.furni[i];
            let tile = Tile::from((origin.x + item.location.x, origin.y + item.location.y));
            let (w, h) = placement::oriented(self.cart.sizes[i], item.rotation);
            for x in tile.x..tile.x + w {
                for y in tile.y..tile.y + h {
                    let at = Tile { x, y };
                    if occupied.contains(&at)
                        || (self.replacement.is_some()
                            && !Room
                                .floor_height(at)
                                .is_some_and(|z| placement::at_height(z, item.location.z)))
                    {
                        blocked.insert(i);
                    }
                    if let Some(other) = reserved.insert(at, i) {
                        blocked.insert(other);
                        blocked.insert(i);
                    }
                }
            }
        }
        self.ground.checked = Some(origin);
        self.ground.blocked = blocked.into_iter().collect();
    }

    pub(super) fn draw_conflicts(&self, over: &mut Overlay, origin: Tile) {
        if self.ground.checked != Some(origin) {
            return;
        }
        for &i in self.ground.blocked.iter().take(64) {
            let pos = &self.preset.furni[i].location;
            over.tile((origin.x + pos.x, origin.y + pos.y))
                .paint(Color::rgb(243, 67, 62))
                .opacity(80);
        }
    }
}
