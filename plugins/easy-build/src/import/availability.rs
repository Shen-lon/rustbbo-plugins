//! Availability checks, source changes and partial paste planning.
use super::*;
use crate::supply::Catalog;

impl Import {
    // A one-time fallback for a missing spare isn't a change to the user's
    // selection. Compare the controls against the original request.
    pub(super) fn selected_options(&self) -> Options {
        self.partial
            .as_ref()
            .map_or(self.options, |part| part.options)
    }

    // Both the global settings window and the import window can be open.
    // Never leave a job checking a stale source or confirming a stale cart.
    pub fn sync_options(&mut self, mut options: Options, club: &mut Club) {
        if self.partial.is_none() && self.recipe.floor_only() {
            options.stack = None;
            options.drop_spare = false;
        }
        if self.selected_options() == options || !self.can_change_source() {
            return;
        }
        if !matches!(options.source, Source::PreferClub | Source::Club) {
            self.rules = Default::default();
        }
        if let Some(full) = &mut self.partial {
            full.options = options;
            self.refresh(club);
            return;
        }
        self.options = options;
        if !matches!(
            self.stage,
            Stage::Reading | Stage::Plan | Stage::Prepare | Stage::Validate
        ) {
            self.refresh(club);
        }
    }

    pub(super) fn refresh(&mut self, club: &mut Club) {
        self.reusing = false;
        self.rotation.restore(&mut self.preset, &mut self.recipe);
        if let Some(full) = self.partial.take() {
            self.preset = full.original;
            self.recipe = full.recipe;
            self.plan = None;
            self.options = full.options;
        }
        club.cancel();
        self.clear_ghosts();
        self.club_status.clear();
        self.message.clear();
        self.inventory_wait = None;
        self.inventory.clear();
        self.direct = false;
        self.cart = Cart::default();
        self.temporary = false;
        self.kit = Default::default();
        self.picker = Picking::None;
        self.anchor = None;
        self.adjust = Default::default();
        self.ground = Default::default();
        self.floor.clear();
        self.parking = None;
        self.staging = None;
        self.accepted_trigger = false;
        self.accepted_area = false;
        self.trigger_review = None;
        self.helper = None;
        if self.recipe.floor_only() {
            self.options.stack = None;
            self.options.drop_spare = false;
        }
        self.stock = Stock::count(&self.preset, self.options);
        self.stock.forced.clone_from(&self.rules.selected);
        self.rules.recheck = false;
        self.rules.draft = None;
        self.stage = Stage::Inventory;
    }

    pub(super) fn prepare_partial(&mut self) -> Result<(), String> {
        if self.cart.forced_missing {
            return Err("Not enough inventory for the selected types.".into());
        }
        let missing = &self.cart.unavailable;
        if missing.len() >= self.preset.furni.len() {
            return Err("No items are available to paste.".into());
        }
        let (available, settings) = self.recipe.available(&self.preset, missing);
        self.partial = Some(Box::new(Partial {
            original: std::mem::replace(&mut self.preset, available),
            recipe: std::mem::take(&mut self.recipe),
            options: self.options,
            items: missing.len(),
            settings,
            no_spare: self.cart.spare_missing,
        }));
        self.message.clear();
        self.stage = Stage::Plan;
        Ok(())
    }

    pub(super) fn partial_note(&self) -> String {
        let Some(part) = &self.partial else {
            return String::new();
        };
        let mut note = String::new();
        if part.items > 0 {
            note = format!("Skipping {}", crate::count(part.items, "missing item"));
            if part.settings > 0 {
                note.push_str(&format!(
                    " and {}",
                    crate::count(part.settings, "WIRED setup")
                ));
            }
            note.push('.');
            if self.recipe.trigger_count > 0 {
                note.push_str(" Placed triggers still move and may activate incomplete WIREDs.");
            }
        }
        if part.no_spare {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(if self.options.stack.is_some() {
                "Using a room stack tile."
            } else {
                "Using natural stacking."
            });
        }
        note
    }

    pub fn refresh_catalog(&mut self, club: &mut Club) {
        if (self.partial.is_some() && self.can_change_source())
            || matches!(
                self.stage,
                Stage::Club
                    | Stage::Partial
                    | Stage::Missing
                    | Stage::Allocate
                    | Stage::Check
                    | Stage::Preview
                    | Stage::Ready
            )
        {
            self.refresh(club);
        }
    }

    pub(super) fn validate(&mut self, club: &mut Club) -> Result<(), String> {
        self.preset.check_outside()?;
        self.recipe.validate_writes(&self.preset)?;
        if let Some(part) = &self.partial {
            if self.recipe.floor_only() {
                self.options.stack = None;
                self.options.drop_spare = false;
            } else if part.no_spare {
                self.options.drop_spare = false;
                if !self.recipe.needs_support {
                    self.options.stack = None;
                }
            }
            self.stock.needed = Stock::count(&self.preset, self.options).needed;
            self.stage = Stage::Allocate;
        } else {
            self.validated = self.reader.take().map(Reader::into_bytes);
            self.refresh(club);
        }
        Ok(())
    }

    pub(super) fn load_inventory(&mut self) {
        let now = Clock.open_for();
        let source = if self.rules.selected.is_empty() {
            self.options.source
        } else {
            Source::Owned
        };
        match self
            .stock
            .inventory(source, self.inventory_wait.unwrap_or(now), now)
        {
            Ok(Some(items)) => {
                self.rules.recheck = false;
                self.inventory = items;
                self.stage = Stage::Stock;
            }
            Ok(None) => {
                self.inventory_wait.get_or_insert(now);
            }
            Err(why) => {
                self.cart.missing = vec![format!("{why} Open your inventory and refresh.")];
                self.stage = Stage::Missing;
            }
        }
    }

    pub(super) fn check_stock(&mut self, club: &mut Club) {
        self.stock.add(std::mem::take(&mut self.inventory));
        // BC cannot cover a forced type. Show shortages before waiting for
        // a catalogue scan, even if other types still need offers.
        self.stage = if !self.stock.forced_shortages(self.options).is_empty() {
            Stage::Allocate
        } else if self.stock.begin_catalog(self.options, club, self.reusing) {
            Stage::Club
        } else {
            Stage::Allocate
        };
    }

    pub(super) fn check_club(&mut self, club: &mut Club) {
        match self.options.source.poll_catalog(club, Clock.open_for()) {
            Ok(Catalog::Ready) => {
                self.club_status = club.status();
                self.stage = Stage::Allocate;
            }
            Ok(Catalog::Waiting) => self.club_status = club.status(),
            Ok(Catalog::Fallback(why)) => {
                self.club_status.clear();
                self.message = format!("{why} Using verified offers and inventory.");
                self.stage = Stage::Allocate;
            }
            Err(why) => {
                club.cancel();
                self.club_status.clear();
                self.message = why;
                self.stage = Stage::Missing;
            }
        }
    }

    pub(super) fn allocate(&mut self, club: &mut Club) -> Result<(), String> {
        self.reusing = false;
        self.cart = self.stock.allocate(&self.preset, self.options, club)?;
        if self.cart.spare_missing && self.cart.unavailable.is_empty() {
            // A missing tool must not turn a full paste into a partial one.
            let layout = Options {
                drop_spare: false,
                ..self.options
            };
            self.stock.needed = Stock::count(&self.preset, layout).needed;
            self.cart = self.stock.allocate(&self.preset, layout, club)?;
        }
        if self.cart.missing.is_empty() {
            // RoomLeft clears the shared BC scan during a floorplan reload.
            // Keep the verified offers for all helper sizes with this cart.
            self.kit = crate::stacker::Kit::new(self.options, club, &self.cart.items);
            self.kit.floor = Some(self.floor.clone());
            self.kit.owned_tiles = Some(self.stock.tools(&self.cart));
            self.stock = Stock::default();
            if self.rotation.turns != 0 {
                self.rotation.apply(
                    self.rotation.turns,
                    &mut self.preset,
                    &mut self.recipe,
                    &mut self.cart,
                )?;
            } else {
                self.recipe
                    .reserve_snapshots(&self.preset, &self.cart.sizes);
            }
            if !self.message.is_empty() {
                Chat.notice(&self.message);
            }
            self.adjust = adjust::Adjust::new(&self.preset);
            if self.using_saved_position() {
                self.whole_choices();
                return Ok(());
            }
            self.pick(Picking::Origin);
            if let Some(tile) = self
                .requested
                .take()
                .or_else(|| self.replacement.as_ref().map(|job| job.origin))
            {
                if let Err(why) = self.request_origin(tile) {
                    self.message = why;
                }
            } else {
                Chat.notice("Ready to paste. Click a tile or enter X and Y.");
            }
        } else if self.partial.is_some() {
            // The BC allowance changed during the partial check.
            // Ask again using the complete save before dropping anything.
            self.refresh(club);
        } else {
            self.stage = Stage::Missing;
        }
        Ok(())
    }
}
