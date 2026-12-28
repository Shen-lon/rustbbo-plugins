//! Conservative fast path for independent drops on already suitable surfaces.
//! This is an optimization, never a way to relax the drop acknowledgements.
use super::*;
use std::collections::BTreeSet;

impl Import {
    pub fn set_automatic(&mut self, auto: bool, club: &mut Club) {
        if self.automatic != auto && self.can_change_source() {
            self.automatic = auto;
            if self.in_preview() {
                self.refresh(club);
            }
        }
    }

    pub(super) fn direct_landing(&self, origin: Tile, info: &RoomInfo) -> bool {
        if !self.automatic
            || !self.options.drop_spare
            || self.recipe.trigger_count > 0
            || self.recipe.needs_support
            || !self.recipe.snapshot_tiles.is_empty()
            || self.preset.furni.len() > 300
            || self.cart.sizes.len() != self.preset.furni.len()
            || self.using_saved_position()
        {
            return false;
        }
        let mut checked = BTreeSet::new();
        let mut occupied = None;
        for (f, &size) in self.preset.furni.iter().zip(&self.cart.sizes) {
            if f.state.as_deref().is_some_and(|s| s != "0")
                || placement::stack_size(&f.class_name).is_some()
            {
                return false;
            }
            let (w, h) = placement::oriented(size, f.rotation);
            let loc = &f.location;
            let z = preview::height(f, self.base, self.adjust.lift());
            for x in 0..w {
                for y in 0..h {
                    let tile = Tile::from((origin.x + loc.x + x, origin.y + loc.y + y));
                    if checked.len() >= 1024
                        || !checked.insert(tile)
                        // Room.height strips the stack restriction, even at Z 0.
                        // Without a map, check every occupied square, including
                        // overhangs and originals hidden only in the preview.
                        || self.terrain.blocked(tile).unwrap_or_else(|| {
                            occupied.get_or_insert_with(|| crate::space::occupied_tiles(info)).contains(&tile)
                        })
                        || !Room
                            .height(tile)
                            .is_some_and(|height| placement::same_level(height, z))
                    {
                        return false;
                    }
                }
            }
        }
        !checked.is_empty()
    }
}
