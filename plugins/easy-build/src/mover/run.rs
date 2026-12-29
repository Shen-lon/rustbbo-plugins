//! One acknowledged room move at a time. Never pick up or recreate a piece.
use super::{Selection, Terrain, plan::Step};
use crate::placement::{self, Helper};
use plugins::prelude::*;

pub(super) struct Run {
    pub done: usize,
    pub total: usize,
    pub stop: bool,
    helper: Option<Helper>,
    // Deadline and the real state at dispatch, independent of the frozen ghost.
    waiting: Option<(Duration, Option<i32>)>,
    settling: Option<Duration>,
    state: Option<placement::StateChange>,
    pub(super) restoring: bool,
    pub(super) skipped: usize,
    multiple_spares: bool,
    error: Option<String>,
    pub(super) pause: Option<String>,
}

impl Run {
    pub fn replace_spare(&mut self, f: &Furni) -> Result<(), String> {
        self.helper = Some(Helper::resume(f)?);
        self.multiple_spares = true;
        Ok(())
    }

    pub fn between_moves(&self) -> bool {
        !self.restoring
            && self.pause.is_none()
            && !self.stop
            && self.waiting.is_none()
            && self.settling.is_none()
            && !self.helper.as_ref().is_some_and(Helper::pending)
    }

    pub fn new(total: usize, helper: Option<&Furni>) -> Result<Self, String> {
        Ok(Self {
            done: 0,
            total,
            stop: false,
            helper: helper.map(Helper::new).transpose()?,
            waiting: None,
            settling: None,
            state: None,
            restoring: false,
            skipped: 0,
            multiple_spares: false,
            error: None,
            pause: None,
        })
    }

    pub(super) fn sent(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn resume(&mut self) {
        self.pause = None;
        self.settling = None;
        // A send may already have succeeded. Leave the receipt check armed.
        if let Some((deadline, _)) = &mut self.waiting {
            *deadline = Clock.open_for() + Duration::from_secs(6);
        }
    }

    pub(super) fn leave_helper(&mut self) {
        self.helper = None;
        self.pause = None;
        self.error = Some("Check the stack tile in the room.".into());
    }

    pub(super) fn skip(&mut self) {
        self.waiting = None;
        self.settling = None;
        self.state = None;
        self.done += 1;
        self.skipped += 1;
    }

    pub fn status(&self) -> Option<&'static str> {
        if self.restoring {
            Some("Returning your stack tile...")
        } else if self.stop {
            Some("Stopping after the current move...")
        } else {
            None
        }
    }

    pub fn tick(
        &mut self,
        selected: &Selection,
        steps: &[Step],
        terrain: &Terrain,
        details: &crate::preset::Details,
    ) -> Option<String> {
        if self.pause.is_some() && !self.stop {
            return None;
        }
        let now = Clock.open_for();
        if !self.restoring {
            match self.advance(selected, steps, terrain, details, now) {
                Ok(false) => return None,
                Ok(true) => {}
                Err(why) if !self.stop => {
                    self.pause = Some(why);
                    return None;
                }
                Err(why) => self.error = Some(why),
            }
            self.restoring = true;
        }
        if !self.multiple_spares
            && let Some(h) = &mut self.helper
        {
            match h.restore(now) {
                Ok(false) => return None,
                Ok(true) => {}
                Err(why) if !self.stop => {
                    self.pause = Some(why);
                    return None;
                }
                Err(why) => {
                    h.cancel();
                    let previous = self.error.take().unwrap_or_default();
                    self.error = Some(format!("{previous} Check your stack tile. {why}"));
                }
            }
        }
        let mut message = format!("Moved {} of {}.", self.done - self.skipped, self.total);
        if self.skipped > 0 {
            message.push_str(&format!(" {} skipped.", self.skipped));
        }
        if let Some(why) = &self.error {
            message.push(' ');
            message.push_str(why);
        } else if self.stop && self.done < self.total {
            message.push_str(" Stopped.");
        }
        Some(message)
    }

    fn advance(
        &mut self,
        selected: &Selection,
        steps: &[Step],
        terrain: &Terrain,
        details: &crate::preset::Details,
        now: Duration,
    ) -> Result<bool, String> {
        let Some(step) = steps.get(self.done) else {
            return Ok(true);
        };
        let before = &selected[&step.id];
        let f = before
            .now()
            .filter(|f| {
                f.id == before.id
                    && f.class.code == before.class.code
                    && f.owner_id == before.owner_id
            })
            .ok_or_else(|| format!("Item {} changed or left the room.", step.id))?;
        if let Some((deadline, sent_state)) = self.waiting {
            if f.tile == Some(step.tile)
                && f.direction == step.direction
                && super::same_level(f.height, step.height)
            {
                if placement::floor_first(&before.class.code) && !self.stop {
                    let current = crate::details::live_state(&f, details);
                    if current.is_none()
                        && let Some(change) = &mut self.state
                    {
                        change.stop();
                    }
                    if self.state.is_none()
                        && let Some(wanted) = sent_state
                        && current.is_some_and(|value| value != wanted)
                    {
                        self.state = Some(placement::StateChange::on_floor(
                            &f,
                            wanted,
                            step.tile,
                            f.height,
                            f.direction,
                            step.tile,
                            f.height,
                        ));
                    }
                    if !placement::StateChange::poll(&mut self.state, now, None)? {
                        return Ok(false);
                    }
                }
                self.waiting = None;
                self.done += 1;
                return Ok(self.stop || self.done == steps.len());
            }
            if now >= deadline
                || (f.direction != before.direction && f.direction != step.direction)
                || (f.tile != before.tile && f.tile != Some(step.tile))
            {
                return Err(format!(
                    "Check item {}. Its move to ({}, {}) at {:.2} wasn't confirmed.",
                    f.id, step.tile.x, step.tile.y, step.height
                ));
            }
            return Ok(false);
        }
        if self.stop {
            return Ok(true);
        }
        if f.tile != before.tile
            || f.direction != before.direction
            || !super::same_level(f.height, before.height)
        {
            return Err(format!(
                "Item {} changed since preview. Check it before continuing.",
                f.id
            ));
        }
        let size = placement::dimensions(&f.class, step.direction);
        let bare = placement::floor_first(&f.class.code);
        if bare {
            let items = Furniture.all();
            if super::plan::cells(&f, step.tile, step.direction).any(|t| {
                Room.floor_height(t)
                    .is_none_or(|z| !super::same_level(z, step.height))
                    || items
                        .iter()
                        .any(|other| other.id != f.id && placement::occupies(other, t))
            }) {
                return Err(format!(
                    "Clear the floor at ({}, {}) for {}.",
                    step.tile.x, step.tile.y, f.class.code
                ));
            }
        }
        if !bare
            && let Some(h) = &mut self.helper
            && !h.prepare_for(now, step.tile, step.height, size)?
        {
            return Ok(false);
        }
        // Height updates and object updates can arrive on separate ticks.
        // Do not continue onto a different surface from the one previewed.
        let ready = super::plan::cells(&f, step.tile, step.direction).all(|t| {
            Room.floor_height(t).is_some()
                && (placement::occupies(&f, t)
                    || (terrain.blocked(t) != Some(true)
                        && Room
                            .height(t)
                            .is_some_and(|z| placement::at_height(z, step.height))))
        });
        if !ready {
            if now < *self.settling.get_or_insert(now + Duration::from_secs(2)) {
                return Ok(false);
            }
            return Err(format!(
                "The surface at ({}, {}) changed or is blocked. Check the preview again.",
                step.tile.x, step.tile.y
            ));
        }
        self.settling = None;
        Furniture.move_to(f.id, step.tile, step.direction);
        self.waiting = Some((
            now + Duration::from_secs(6),
            crate::details::live_state(&f, details),
        ));
        Ok(false)
    }
}
