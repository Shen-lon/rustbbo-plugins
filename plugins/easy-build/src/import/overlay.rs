//! Ghost previews and room highlights for the selected destination.
use super::*;

// Client paint layers have a separate limit from the 5,000 ghost handles.
// Never hide by class, which would affect unselected copies elsewhere.
const MAX_HIDDEN_ORIGINALS: usize = 2_000;

impl Import {
    pub fn clear_ghosts(&mut self) {
        self.replacement_bounds = None;
        if std::mem::take(&mut self.originals_hidden) {
            // Replace owns this plugin's scenery while it previews. Individual
            // clean calls can leave bare layers in Rustbbo's paint budget.
            Scenery.clean_all();
            self.ghosts = Ghosts::default();
        } else {
            self.ghosts.clear();
        }
    }

    pub fn replacement_footprint_only(&self, style: Style) -> bool {
        self.replacement.as_ref().is_some_and(|job| {
            job.originals.len() > MAX_HIDDEN_ORIGINALS
                || style.paint().is_none()
                || (!self.preset.furni.is_empty()
                    && !preview::use_ghosts(&self.preset.furni, style))
        })
    }

    pub(super) fn update_replacement(&mut self, info: &RoomInfo, style: Style) {
        // Inventory and catalog checks start after the complete layout has
        // been parsed and validated. No ghost can outlive a dismissed preview.
        if !matches!(
            self.stage,
            Stage::Inventory
                | Stage::Stock
                | Stage::Club
                | Stage::Allocate
                | Stage::Missing
                | Stage::Check
                | Stage::Ready
        ) || self.partial.is_some()
        {
            self.clear_ghosts();
            return;
        }
        if self.stage == Stage::Ready
            && let Some(origin) = self.anchor
        {
            self.check_ground(info, origin);
        }
        let Some(job) = &self.replacement else { return };
        let origin = job.origin;
        let bounds = self.replacement_bounds.unwrap_or_else(|| {
            // The cart can be empty until stock is known. The original pattern
            // already contains every relative anchor that will be displayed.
            let mut max = origin;
            for item in &self.preset.furni {
                max.x = max.x.max(origin.x.saturating_add(item.location.x));
                max.y = max.y.max(origin.y.saturating_add(item.location.y));
            }
            Area::between(origin, max)
        });
        if job.room != info.id || bounds.validate(info).is_err() {
            self.clear_ghosts();
            return;
        }
        if self.replacement_footprint_only(style) {
            if self.originals_hidden {
                self.clear_ghosts();
            }
            self.replacement_bounds = Some(bounds);
            return;
        }
        self.replacement_bounds = Some(bounds);
        if !self.originals_hidden {
            // Remove leftover selection paint before reserving one layer per ID.
            Scenery.clean_all();
        }
        self.ghosts.show(
            origin,
            &self.preset,
            &self.cart,
            preview::Elevation {
                floor: Some(0.),
                blocked: &self.ground.blocked,
                ..Default::default()
            },
            style,
        );
        if !self.originals_hidden && self.ghosts.base(origin).is_some() {
            for original in &job.originals {
                Things::OneFurni(original.id).paint(&Paint::new().hide());
            }
            self.originals_hidden = true;
        }
    }

    pub(super) fn preview_origin(&self) -> Option<Tile> {
        if self.picker == Picking::Origin {
            preview::under_pointer()
        } else {
            self.anchor
        }
    }

    pub fn repaint(&mut self, style: Style) {
        if self.replacement_footprint_only(style) || self.preset.furni.len() > style.limit() {
            self.clear_ghosts();
        } else {
            self.ghosts.repaint(style);
        }
    }

    pub(super) fn update_ghosts(&mut self, info: &RoomInfo, style: Style) {
        if self.stage == Stage::Check || (self.stage == Stage::Preview && self.anchor.is_some()) {
            return;
        }
        if self.height_error().is_some() {
            self.clear_ghosts();
            return;
        }
        let Some(origin) = self
            .preview_origin()
            .filter(|&t| self.area(t).validate(info).is_ok())
        else {
            self.clear_ghosts();
            return;
        };
        self.check_ground(info, origin);
        if !preview::use_ghosts(&self.preset.furni, style) {
            return;
        }
        let pinned = (self.stage == Stage::Ready).then_some(self.base);
        self.ghosts.show(
            origin,
            &self.preset,
            &self.cart,
            preview::Elevation {
                floor: pinned,
                lift: self.adjust.lift(),
                flat: self.flat_ghosts,
                blocked: &self.ground.blocked,
            },
            style,
        );
    }

    pub fn draw(&mut self, over: &mut Overlay) {
        if self.stage == Stage::End
            && let Some(run) = &self.run
        {
            run.colors.draw(over);
        }
        if self.replacement.is_some() {
            if !self.originals_hidden
                && let Some(bounds) = self.replacement_bounds
            {
                bounds.draw(over);
            }
            if !matches!(self.picker, Picking::Helper | Picking::Area) {
                return;
            }
        }
        if !self.in_preview() || (self.anchor.is_none() && self.picker == Picking::None) {
            return;
        }
        if self.replacement.is_none()
            && let Some(origin) = self.preview_origin()
        {
            let area = self.area(origin);
            if let Some(axes) = self.axes() {
                axes.draw(over, self.adjust.active());
            }
            let heights = !self.flat_ghosts && self.ghosts.base(origin).is_some();
            let start = format!("Start ({}, {})", origin.x, origin.y);
            if heights {
                // Leave the furniture unobstructed unless labels are requested.
                area.draw_with_limit(over, 0);
                over.corner(Corner::TopLeft)
                    .text(start)
                    .background(Color::rgb(20, 83, 103));
                if self.show_heights
                    && let Some(base) = self.ghosts.base(origin)
                {
                    crate::markers::draw(over, &self.preset.furni, origin, base);
                }
            } else {
                area.draw_with_limit(
                    over,
                    if self.ground.blocked.is_empty() {
                        190
                    } else {
                        115
                    },
                );
                over.tile(origin)
                    .text(start)
                    .background(Color::rgb(20, 83, 103))
                    .moved(0, -14);
            }
            if !heights
                && self.cart.anchors.len() <= 80
                && self.picker != Picking::Helper
                && self.parking.is_none()
            {
                for tile in &self.cart.anchors {
                    over.tile((tile.x + origin.x, tile.y + origin.y))
                        .paint(Color::rgb(76, 240, 177))
                        .opacity(53);
                }
            }
            if !heights {
                self.draw_conflicts(over, origin);
            }
        }
        let hint = match self.picker {
            Picking::Origin => "Click where to paste. Esc cancels.",
            Picking::Helper => "Click your stack tile outside the layout",
            Picking::Area => "Click an empty spot for the triggers.",
            Picking::None if self.adjust.active().is_some() => {
                "Click a destination to pin the preview."
            }
            Picking::None => "Check the preview. Esc clears it.",
        };
        over.corner(Corner::TopLeft)
            .text(hint)
            .background(Color::rgb(18, 53, 70));
        let trigger = if self.picker == Picking::Area {
            preview::under_pointer()
        } else {
            self.staging.as_ref().and_then(Staging::anchor)
        };
        if let Some(t) = trigger {
            let blocked = self.reserved(t)
                || (!self.options.drop_spare && self.parking_area().is_some_and(|a| a.contains(t)));
            let color = if blocked {
                Color::rgb(235, 78, 71)
            } else {
                Color::rgb(195, 133, 255)
            };
            if self.picker != Picking::Area
                && let Some(stage) = &self.staging
            {
                for &slot in stage.tiles.iter().skip(1).take(120) {
                    over.tile(slot).paint(color).opacity(56);
                }
            }
            over.tile(t).paint(color).opacity(70);
            over.tile(t)
                .text(if self.recipe.trigger_count > 0 {
                    "Triggers"
                } else {
                    "stack tile"
                })
                .background(Color::rgb(87, 49, 126))
                .moved(0, -14);
        }
        let parking = if self.picker == Picking::Helper {
            preview::under_pointer()
        } else {
            self.parking
        };
        if let Some(t) = parking
            && let Some(code) = self.options.stack
            && let Some((mut width, mut length)) = placement::stack_size(code)
        {
            let selected = if self.picker == Picking::Helper {
                Furniture.under_pointer()
            } else {
                self.helper.clone()
            };
            if !self.options.drop_spare
                && selected
                    .is_some_and(|f| matches!(f.direction, Direction::East | Direction::West))
            {
                std::mem::swap(&mut width, &mut length);
            }
            for x in t.x..t.x + width {
                for y in t.y..t.y + length {
                    let inside = self.reserved((x, y).into())
                        || (self.recipe.trigger_count > 0 && trigger == Some((x, y).into()));
                    let color = if inside {
                        Color::rgb(235, 78, 71)
                    } else {
                        Color::rgb(250, 188, 58)
                    };
                    over.tile((x, y)).paint(color).opacity(56);
                }
            }
            over.tile(t)
                .text(format!("{} stack tile", self.options.stack_label()))
                .background(Color::rgb(143, 94, 12));
        }
    }
}
