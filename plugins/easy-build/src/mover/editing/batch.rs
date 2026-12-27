//! Run one confirmed edit at a time. Never resend a timed-out request.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Pickup,
    Set(&'static str, i32),
}

pub(in crate::mover) struct Batch {
    room: i32,
    action: Action,
    items: Vec<Furni>,
    replacements: Option<BTreeMap<FurniId, Vec<Furni>>>,
    done: usize,
    waiting: Option<Duration>,
}
impl Batch {
    fn advance(&mut self) -> Result<bool, String> {
        let info = Room
            .info()
            .filter(|r| r.id == self.room && r.can_build())
            .ok_or("Room or building rights changed.")?;
        let original = &self.items[self.done];
        let current = original.now();
        let now = Clock.open_for();
        if let Some(sent) = self.waiting {
            let confirmed = match self.action {
                Action::Pickup => current.is_none(),
                Action::Set(key, v) => current.as_ref().is_some_and(|f| {
                    f.id == original.id
                        && f.owner_id == original.owner_id
                        && f.class.code == original.class.code
                        && f.tile == original.tile
                        && value(f, key) == v
                }),
            };
            if !confirmed {
                if now.saturating_sub(sent) >= Duration::from_secs(8) {
                    return Err(format!(
                        "No confirmation for {} #{}. Check it in the room.",
                        original.class.code, original.id.number
                    ));
                }
                return Ok(false);
            }
            self.waiting = None;
            self.done += 1;
            if self.done == self.items.len() {
                return Ok(true);
            }
            // The acknowledgement did not send anything. Start at most one more request.
            return self.advance();
        }
        let f = current
            .filter(|f| f == original)
            .ok_or("A selected item changed. Select again.")?;
        if Me.about().is_none_or(|me| {
            f.owner_id != me.id && !(info.is_mine() && placement::club_id(f.id.number))
        }) {
            return Err("Select only your furniture or your room's BC items.".into());
        }
        // A previous pickup can take seconds. Re-read just this original's
        // replacement pieces immediately before sending its pickup.
        if let Some(groups) = &self.replacements {
            let pieces = groups
                .get(&original.id)
                .ok_or("Replacement could not be verified.")?;
            if pieces.is_empty()
                || pieces
                    .iter()
                    .any(|piece| piece.now().as_ref() != Some(piece))
            {
                return Err(format!(
                    "Replacement changed. Kept original #{}.",
                    original.id.number
                ));
            }
        }
        match self.action {
            Action::Pickup => f.pick_up(),
            Action::Set(key, v) => {
                if !Wired.can_edit() || f.id.on_wall {
                    return Err("Check WIRED editing rights.".into());
                }
                if value(&f, key) == v {
                    self.done += 1;
                    return Ok(self.done == self.items.len());
                }
                f.set_wired_value(key, v);
            }
        }
        self.waiting = Some(now);
        Ok(false)
    }
}
fn value(f: &Furni, key: &str) -> i32 {
    if key == "@altitude" {
        (f.height * 100.).round() as i32
    } else {
        f.state
    }
}

fn check_ownership(room: i32, items: &[Furni]) -> Result<(), String> {
    let info = Room
        .info()
        .filter(|r| r.id == room && r.can_build())
        .ok_or("Check room building rights.")?;
    let actor = Me.about().map(|m| m.id);
    if items
        .iter()
        .any(|f| Some(f.owner_id) != actor && !(info.is_mine() && placement::club_id(f.id.number)))
    {
        return Err("Select only your furniture or your room's BC items.".into());
    }
    Ok(())
}

impl Replacement {
    pub(crate) fn check_pickup(&self) -> Result<(), String> {
        check_ownership(self.room, &self.originals)
    }
}

impl Mover {
    pub(super) fn start_batch(&mut self, action: Action) {
        let Some(room) = self.room else { return };
        let mut items: Vec<_> = self.selected.values().cloned().collect();
        if matches!(action, Action::Pickup) {
            items.extend(self.edit.walls.values().cloned());
        }
        if let Err(why) = check_ownership(room, &items) {
            self.dismiss_pickup();
            self.message = why;
            return;
        }
        self.begin_batch(room, items, action, None);
    }
    pub(crate) fn pickup_originals(
        &mut self,
        job: &Replacement,
        groups: BTreeMap<FurniId, Vec<Furni>>,
    ) -> Result<(), String> {
        job.check_pickup()?;
        if self.running() || job.originals.is_empty() {
            return Err("Finish the current operation before pickup.".into());
        }
        if job
            .originals
            .iter()
            .any(|f| groups.get(&f.id).is_none_or(Vec::is_empty))
        {
            return Err("Missing replacement group.".into());
        }
        self.begin_batch(
            job.room,
            job.originals.clone(),
            Action::Pickup,
            Some(groups),
        );
        Ok(())
    }
    fn begin_batch(
        &mut self,
        room: i32,
        mut items: Vec<Furni>,
        action: Action,
        replacements: Option<BTreeMap<FurniId, Vec<Furni>>>,
    ) {
        if items.is_empty() || self.running() {
            return;
        }
        items.sort_by(|a, b| b.height.total_cmp(&a.height));
        self.reset();
        self.message.clear();
        self.room = Some(room);
        self.batch = Some(Batch {
            room,
            items,
            action,
            replacements,
            done: 0,
            waiting: None,
        });
    }
    pub(in crate::mover) fn batch_tick(&mut self) {
        let Some(batch) = &mut self.batch else { return };
        let message = match batch.advance() {
            Ok(false) => return,
            Ok(true) if batch.replacements.is_some() => format!(
                "Replaced and picked up {}.",
                crate::count(batch.done, "original")
            ),
            Ok(true) => format!("Done. {} confirmed.", batch.done),
            Err(why) => format!(
                "Stopped after {} of {}. {why}",
                batch.done,
                batch.items.len()
            ),
        };
        if batch.replacements.is_some() {
            Chat.notice(&message);
        }
        self.reset();
        self.message = message;
    }
    pub(in crate::mover) fn batch_progress(&mut self, ui: &mut Ui) -> bool {
        let Some(batch) = &self.batch else {
            return false;
        };
        crate::progress::Progress::new(batch.done, batch.items.len()).show(
            ui,
            match batch.action {
                Action::Pickup if batch.replacements.is_some() => "Picking up originals",
                Action::Pickup => "Picking up",
                Action::Set("@state", _) => "Setting state",
                Action::Set(_, _) => "Setting altitude",
            },
        );
        if ui.button("Stop").clicked() {
            self.cancel();
        }
        true
    }
}
