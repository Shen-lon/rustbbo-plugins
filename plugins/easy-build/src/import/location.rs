//! Destination picking, reserved tiles, trigger parking and floor validation.
use super::*;

impl Import {
    pub(super) fn turn(&mut self, turns: u8) -> Result<(), String> {
        if !self.in_preview() || self.replacement.is_some() || self.rotation.turns == turns {
            return Ok(());
        }
        self.rotation
            .apply(turns, &mut self.preset, &mut self.recipe, &mut self.cart)?;
        let anchor = self.anchor;
        let idle = self.picker == Picking::None && anchor.is_none();
        // Discard the old footprint, helper and trigger parking before any
        // confirmation. A pinned location must pass the floor check again.
        self.pick(Picking::Origin);
        if let Some(tile) = anchor {
            self.choose_at(&Target::Tile(tile), tile)?;
        } else if idle {
            self.picker = Picking::None;
        }
        Ok(())
    }

    pub(super) fn area(&self, origin: Tile) -> Area {
        Area::between(
            origin,
            (
                origin.x.saturating_add(self.cart.width - 1),
                origin.y.saturating_add(self.cart.height - 1),
            )
                .into(),
        )
    }

    pub(super) fn pick(&mut self, mode: Picking) {
        self.adjust.release();
        self.trigger_review = None;
        self.accepted_trigger = false;
        self.accepted_area = false;
        self.picker = mode;
        self.expires = Clock.open_for() + Duration::from_secs(120);
        self.message.clear();
        if mode == Picking::Origin {
            self.ground = Default::default();
            self.clear_ghosts();
            self.direct = false;
            self.anchor = None;
            self.parking = None;
            self.staging = None;
            self.helper = None;
            self.stage = Stage::Preview;
        }
    }

    pub fn escape(&mut self) -> bool {
        if !self.in_preview() || (self.picker == Picking::None && self.anchor.is_none()) {
            return false;
        }
        self.pick(Picking::Origin);
        self.picker = Picking::None;
        true
    }

    // Chat can specify an origin before a file is chosen or while the
    // importer is still loading. Always run the same checks as a room click.
    pub fn request_origin(&mut self, tile: Tile) -> Result<(), String> {
        if self
            .replacement
            .as_ref()
            .is_some_and(|job| job.origin != tile)
        {
            return Err("Replacements use the originals' positions.".into());
        }
        if !self.can_change_source() {
            return Err("Choose a location before pasting.".into());
        }
        let info = Room
            .info()
            .filter(|r| r.id == self.room)
            .ok_or("Room changed.")?;
        Area::between(tile, tile).validate(&info)?;
        self.coords = [tile.x.to_string(), tile.y.to_string()];
        if self.in_preview() {
            self.pick(Picking::Origin);
            self.choose_at(&Target::Tile(tile), tile)
        } else {
            self.requested = Some(tile);
            Ok(())
        }
    }

    pub(super) fn parking_area(&self) -> Option<Area> {
        let t = self.parking?;
        let (mut w, mut h) = placement::stack_size(self.options.stack?)?;
        if self
            .helper
            .as_ref()
            .is_some_and(|f| matches!(f.direction, Direction::East | Direction::West))
        {
            std::mem::swap(&mut w, &mut h);
        }
        Some(Area::between(t, (t.x + w - 1, t.y + h - 1).into()))
    }

    pub(super) fn reserved(&self, t: Tile) -> bool {
        Self::reserved_at(self.anchor, &self.cart, &self.recipe, t)
    }

    pub(super) fn reserved_at(anchor: Option<Tile>, cart: &Cart, recipe: &Recipe, t: Tile) -> bool {
        anchor.is_some_and(|a| {
            let rel = Tile {
                x: t.x - a.x,
                y: t.y - a.y,
            };
            cart.anchors.contains(&rel)
                || cart.extra_floor.contains(&rel)
                || recipe.snapshot_tiles.binary_search(&rel).is_ok()
        })
    }

    fn find_space(&self, info: &RoomInfo, at: Tile) -> Result<crate::space::Space, String> {
        self.anchor.ok_or("Choose the layout location first.")?;
        let existing = if self.options.drop_spare {
            None
        } else {
            self.parking_area()
        };
        crate::space::Space::find_on(
            &self.floor,
            info,
            at,
            self.recipe.trigger_count,
            self.options,
            |t| Some(t) == info.door || self.reserved(t) || existing.is_some_and(|a| a.contains(t)),
        )
    }

    pub(super) fn trigger_space(
        &self,
        info: &RoomInfo,
        at: Tile,
        floor: &crate::space::Floor,
    ) -> Result<Option<Staging>, String> {
        let existing = if self.options.drop_spare {
            None
        } else {
            self.parking_area()
        };
        let options = Options {
            drop_spare: false,
            ..self.options
        };
        crate::space::Space::find_on(floor, info, at, self.recipe.trigger_count, options, |t| {
            Some(t) == info.door || self.reserved(t) || existing.is_some_and(|a| a.contains(t))
        })
        .map(|space| space.staging)
    }

    // A normal paste never needs an extra click for the temporary tile.
    // Triggers get first choice of space. Keep them reserved during fallback.
    pub(super) fn auto_spare(&mut self, info: &RoomInfo, near: Tile) {
        let Some(code) = self.options.spare() else {
            return;
        };
        if self.cart.spare.is_none() {
            self.parking = None;
            return;
        }
        self.parking = placement::stack_size(code).and_then(|size| {
            crate::space::Space::empty_on(&self.floor, info, near, &[size], None, |t| {
                self.reserved(t) || self.staging.as_ref().is_some_and(|s| s.contains(t))
            })
            .map(|(at, _)| at)
        });
    }

    pub(super) fn validate_space(
        &self,
        info: &RoomInfo,
        floor: &crate::space::Floor,
    ) -> Result<(), String> {
        if self.recipe.trigger_count > 0 {
            let at = self
                .staging
                .as_ref()
                .and_then(Staging::anchor)
                .ok_or("Choose a spot for the triggers.")?;
            let fresh = self.trigger_space(info, at, floor)?;
            if fresh.as_ref().map(|s| (&s.tiles, s.height))
                != self.staging.as_ref().map(|s| (&s.tiles, s.height))
            {
                return Err("The trigger area changed. Choose it again.".into());
            }
        }
        Ok(())
    }

    pub fn choose(&mut self, target: &Target, under: Option<Tile>) -> bool {
        // The manual stack tile prompt needs the client's normal room click.
        // A confirmed job must not keep the preview's input capture alive.
        if !self.in_preview() || self.trigger_review.is_some() {
            return false;
        }
        if matches!(target, Target::Window | Target::Wall) {
            return false;
        }
        let at = match target {
            Target::Tile(t) => Some(*t),
            Target::Furni(f) => f.tile,
            _ => under,
        };
        let Some(tile) = at else { return false };
        if self.replacement.is_some() && matches!(self.picker, Picking::None | Picking::Origin) {
            return matches!(target, Target::Tile(_) | Target::Furni(_));
        }
        if self.picker == Picking::None {
            if self.replacement.is_none() && self.handle_click(under.unwrap_or(tile)) {
                return true;
            }
            if self.stage == Stage::Check {
                return matches!(target, Target::Tile(_) | Target::Furni(_));
            }
            let can_repin = match self.stage {
                Stage::Preview => self.anchor.is_some(),
                Stage::Ready => self.recipe.trigger_count == 0 && self.helper.is_none(),
                _ => false,
            };
            if !can_repin || !matches!(target, Target::Tile(_) | Target::Furni(_)) {
                return false;
            }
            if self.anchor == Some(tile) {
                return true;
            }
            if let Err(why) = self.request_origin(tile) {
                self.message = why;
            }
            return true;
        }
        if let Err(why) = self.choose_at(target, tile) {
            self.message = why;
        }
        true
    }

    // Clicks, typed coordinates, key repeats and handle drags all invalidate
    // the same floor scan. Keep the last valid pin on out-of-room input.
    pub(super) fn pin(&mut self, tile: Tile) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| r.id == self.room)
            .ok_or("Room changed.")?;
        self.area(tile).validate(&info)?;
        self.ground.invalidate();
        self.coords = [tile.x.to_string(), tile.y.to_string()];
        self.anchor = Some(tile);
        self.checked = 0;
        self.base = f32::INFINITY;
        self.direct = false;
        self.picker = Picking::None;
        self.stage = Stage::Check;
        self.expires = Clock.open_for() + Duration::from_secs(120);
        self.message.clear();
        Ok(())
    }

    fn choose_at(&mut self, target: &Target, tile: Tile) -> Result<(), String> {
        if self.picker == Picking::Origin {
            return self.pin(tile);
        }
        let info = Room
            .info()
            .filter(|r| r.id == self.room)
            .ok_or("Room changed.")?;
        if self.picker == Picking::Area {
            // Prefer a single click. If only the triggers fit, keep their spot
            // and search the rest of the room for the spare.
            match self.find_space(&info, tile) {
                Ok(space) => {
                    self.staging = space.staging;
                    if self.options.drop_spare {
                        self.parking = space.spare;
                    }
                }
                Err(_) if self.options.drop_spare => {
                    self.staging = self.trigger_space(&info, tile, &self.floor)?;
                    self.auto_spare(&info, tile);
                }
                Err(why) => return Err(why),
            }
        } else {
            let code = self
                .options
                .stack
                .ok_or("Choose a stack tile size first.")?;
            let f = target
                .furni()
                .filter(|f| f.class.code == code && placement::is_helper(f))
                .ok_or_else(|| format!("Choose a {} stack tile.", self.options.stack_label()))?;
            self.validate_helper(f, &info)?;
            self.helper = Some(f.clone());
            self.parking = Some(tile);
        }
        self.expires = Clock.open_for() + Duration::from_secs(120);
        self.message.clear();
        self.picker = Picking::None;
        if self.stage == Stage::Ready
            && !self.options.drop_spare
            && self.options.stack.is_some()
            && self.helper.is_none()
        {
            self.pick(Picking::Helper);
        }
        Ok(())
    }

    pub(super) fn check(&mut self) -> Result<(), String> {
        let origin = self.anchor.ok_or("Choose a starting tile.")?;
        let width = self.cart.width;
        if self.checked == 0 && self.using_saved_position() {
            self.area(origin)
                .validate(&Room.info().ok_or("Room changed.")?)?;
        }
        let floor_size = width * self.cart.height;
        let size = floor_size + self.recipe.snapshot_tiles.len() as i32;
        for _ in 0..512 {
            if self.checked >= size {
                break;
            }
            if self.checked >= floor_size {
                let rel = self.recipe.snapshot_tiles[(self.checked - floor_size) as usize];
                let t = Tile {
                    x: origin.x.saturating_add(rel.x),
                    y: origin.y.saturating_add(rel.y),
                };
                let info = Room.info().ok_or("Room changed.")?;
                if t.x < 0
                    || t.y < 0
                    || t.x >= info.width
                    || t.y >= info.length
                    || Room
                        .floor_height(t)
                        .is_none_or(|h| !h.is_finite() || h < 0.0)
                {
                    return Err(format!(
                        "Snapshot position ({}, {}) needs floor. Choose another location.",
                        t.x, t.y
                    ));
                }
                self.checked += 1;
                continue;
            }
            let tile = Tile {
                x: origin.x + self.checked % width,
                y: origin.y + self.checked / width,
            };
            if !self.on_pad(tile)
                && let Some(h) = preview::floor_at(&self.cart, origin, self.checked)?
            {
                self.base = self.base.min(h)
            }
            self.checked += 1;
        }
        if self.checked == size {
            if !self.base.is_finite() {
                return Err("The floor plan is unavailable.".into());
            }
            if self.replacement.is_some() {
                self.base = 0.;
            }
            self.stage = Stage::Ready;
            if self.using_saved_position() {
                return Ok(());
            }
            let info = Room.info().ok_or("Room changed.")?;
            // Moving a layout can cover a previously selected work area.
            if self
                .helper
                .as_ref()
                .is_some_and(|f| self.validate_helper(f, &info).is_err())
            {
                self.parking = None;
                self.helper = None;
            }
            if self.staging.is_some() && self.validate_space(&info, &self.floor).is_err() {
                self.staging = None;
            }
            self.direct = self.direct_landing(origin, &info);
            if self.direct {
                self.parking = None;
            } else if self.recipe.trigger_count > 0 && self.staging.is_none() {
                self.pick(Picking::Area);
            } else if self.options.drop_spare {
                self.auto_spare(&info, origin);
            } else if self.options.stack.is_some() && self.helper.is_none() {
                self.pick(Picking::Helper);
            }
        }
        Ok(())
    }
}
