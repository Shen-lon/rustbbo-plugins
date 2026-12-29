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
    skipped: usize,
    pub(in crate::mover) pause: Option<String>,
    waiting: Option<Duration>,
}
impl Batch {
    fn may_recover(&self) -> bool {
        let Some(item) = self.items.get(self.done) else {
            return false;
        };
        let Some(actor) = Me.about() else {
            return false;
        };
        Room.info().is_some_and(|room| {
            room.id == self.room
                && room.can_build()
                && self.action.check_item(&room, actor.id, item).is_ok()
                && (matches!(self.action, Action::Pickup) || Wired.can_edit())
        })
    }

    fn advance(&mut self, details: &crate::preset::Details) -> Result<bool, String> {
        let info = Room
            .info()
            .filter(|r| r.id == self.room && r.can_build())
            .ok_or("Room or building rights changed.")?;
        if self.done == self.items.len() {
            return Ok(true);
        }
        let original = &self.items[self.done];
        let current = original.now();
        if let Action::Set("@state", wanted) = self.action
            && let Some(f) = &current
            && same_except_state(original, f)
            && (wanted < 0
                || original.state < 0
                || crate::details::live_state(f, details).is_none())
        {
            self.waiting = None;
            self.done += 1;
            self.skipped += 1;
            return Ok(self.done == self.items.len());
        }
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
                        crate::labels::name(original),
                        original.id.number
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
            return self.advance(details);
        }
        let f = current
            .filter(|f| match self.action {
                Action::Set("@state", _) => f == original,
                _ => same_except_state(original, f),
            })
            .ok_or("A selected item changed. Select again.")?;
        let actor = Me.about().ok_or("Check room building rights.")?.id;
        self.action.check_item(&info, actor, &f)?;
        // A previous pickup can take seconds. Re-read just this original's
        // replacement pieces immediately before sending its pickup.
        if let Some(groups) = &self.replacements {
            let pieces = groups
                .get(&original.id)
                .ok_or("Replacement could not be verified.")?;
            if pieces.is_empty()
                || pieces.iter().any(|piece| {
                    piece
                        .now()
                        .is_none_or(|now| !same_except_state(piece, &now))
                })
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

impl Action {
    fn check_item(self, info: &RoomInfo, actor: i32, f: &Furni) -> Result<(), &'static str> {
        if actor <= 0 {
            return Err("Check room building rights.");
        }
        // Both floor and wall loans use BC IDs. Rustbbo routes a group
        // admin's Eject button through the same pick_up action.
        let club = placement::club_id(f.id.number);
        if f.owner_id == actor || (club && info.is_mine()) {
            return Ok(());
        }
        match self {
            Self::Pickup if club && info.rights == RoomRights::Admin => Ok(()),
            Self::Pickup if club => {
                Err("Only the room owner or a group admin can return these BC items.")
            }
            Self::Pickup => {
                Err("The selection includes another player's furniture. Deselect it to continue.")
            }
            Self::Set(..) => Err("Select only your furniture or your room's BC items."),
        }
    }

    fn check_selection(self, room: i32, items: &[Furni]) -> Result<(), String> {
        let info = Room
            .info()
            .filter(|r| r.id == room && r.can_build())
            .ok_or("Check room building rights.")?;
        let actor = Me.about().ok_or("Check room building rights.")?.id;
        for f in items {
            self.check_item(&info, actor, f)?;
        }
        Ok(())
    }
}

impl Replacement {
    pub(crate) fn check_pickup(&self) -> Result<(), String> {
        Action::Pickup.check_selection(self.room, &self.originals)
    }

    // Only the confirmed "Replace & pick up originals" path calls this.
    // The recipe can reorder drops. Use the preset index, not the step number.
    pub(crate) fn ready_for_drop(&mut self, index: usize, total: usize) -> Result<bool, String> {
        if self.originals.is_empty() || total == 0 || !total.is_multiple_of(self.originals.len()) {
            return Err("Missing replacement group.".into());
        }
        let original = self
            .originals
            .get(index / (total / self.originals.len()))
            .ok_or("Missing replacement group.")?;
        if !placement::floor_first(&original.class.code) || self.picked_early.contains(&original.id)
        {
            return Ok(true);
        }
        let current = original.now();
        if let Some((id, until)) = self.pending_pickup {
            if id != original.id {
                return Err("Originals changed. Select again.".into());
            }
            if current.is_none() {
                self.picked_early.insert(id);
                self.pending_pickup = None;
                return Ok(true);
            }
            if Clock.open_for() >= until {
                // Retry observes the original again. It never repeats a pickup.
                return Err(format!(
                    "Pickup of {} #{} was not confirmed. Check the original before retrying.",
                    crate::labels::name(original),
                    id.number
                ));
            }
            return Ok(false);
        }
        if !self.matches_original(original, current.as_ref()) {
            return Err("Originals changed. Select again.".into());
        }
        Action::Pickup.check_selection(self.room, std::slice::from_ref(original))?;
        original.pick_up();
        self.pending_pickup = Some((original.id, Clock.open_for() + Duration::from_secs(8)));
        Ok(false)
    }
}

impl Mover {
    pub(super) fn start_batch(&mut self, action: Action) {
        let Some(room) = self.room else { return };
        let mut items: Vec<_> = self.selected.values().cloned().collect();
        if matches!(action, Action::Pickup) {
            items.extend(self.edit.walls.values().cloned());
        }
        if let Err(why) = action.check_selection(room, &items) {
            if self.dismiss_pickup() {
                Chat.notice(&why);
            }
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
        let remaining: Vec<_> = job
            .originals
            .iter()
            .filter(|f| !job.picked_early.contains(&f.id))
            .cloned()
            .collect();
        if remaining.is_empty() {
            Chat.notice(format!(
                "Replaced and picked up {}.",
                crate::count(job.originals.len(), "original")
            ));
            return Ok(());
        }
        if remaining
            .iter()
            .any(|f| groups.get(&f.id).is_none_or(Vec::is_empty))
        {
            return Err("Missing replacement group.".into());
        }
        self.begin_batch(job.room, remaining, Action::Pickup, Some(groups));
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
            skipped: 0,
            pause: None,
            waiting: None,
        });
    }
    pub(in crate::mover) fn batch_tick(&mut self) {
        let Some(batch) = &mut self.batch else { return };
        if batch.pause.is_some() {
            return;
        }
        let message = match batch.advance(&self.details) {
            Ok(false) => return,
            Ok(true) if batch.skipped != 0 => format!(
                "{} confirmed, {} skipped.",
                batch.done - batch.skipped,
                batch.skipped
            ),
            Ok(true) if batch.replacements.is_some() => format!(
                "Replaced and picked up {}.",
                crate::count(batch.done, "original")
            ),
            Ok(true) => format!("Done. {} confirmed.", batch.done),
            Err(why) if batch.may_recover() => {
                self.message = why.clone();
                batch.pause = Some(why);
                crate::EasyBuild::PANEL.open();
                return;
            }
            Err(why) => format!(
                "Stopped after {} of {}. {why}",
                batch.done,
                batch.items.len()
            ),
        };
        if matches!(batch.action, Action::Pickup)
            && (batch.replacements.is_some() || batch.done < batch.items.len())
        {
            Chat.notice(&message);
        }
        self.reset();
        self.message = message;
    }
    pub(in crate::mover) fn batch_progress(&mut self, ui: &mut Ui) -> bool {
        let Some(batch) = &mut self.batch else {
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
            &mut self.eta,
            batch.pause.is_some(),
        );
        if let Some(item) = batch.items.get(batch.done) {
            ui.text(crate::labels::name(item))
                .small()
                .tip(&item.class.code);
        }
        if let Some(reason) = &batch.pause {
            match crate::errors::recheck(ui, batch.waiting.is_some(), reason) {
                crate::errors::Action::Wait => {}
                crate::errors::Action::Retry => {
                    batch.waiting = batch.waiting.map(|_| Clock.open_for());
                    batch.pause = None;
                }
                crate::errors::Action::Skip => {
                    batch.skipped += 1;
                    batch.done += 1;
                    batch.waiting = None;
                    batch.pause = None;
                }
            }
        }
        if ui.button("Stop").clicked() {
            self.cancel();
        }
        true
    }
}
