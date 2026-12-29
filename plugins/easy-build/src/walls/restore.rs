//! An explicit, independent wall pass. Only reviewed IDs can be moved.
//! The client resolves interactivity, note content and BC loans via its cursor.
use super::{Positions, Spot, page};
use plugins::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

type Layout = BTreeMap<String, Vec<Spot>>;
#[derive(Clone, PartialEq, Eq)]
enum Source {
    Existing(i32, Spot),
    Inventory(i32),
}
#[derive(Clone, PartialEq, Eq)]
struct Change {
    code: String,
    to: Spot,
    source: Source,
}

#[derive(Default)]
pub(crate) struct Restore {
    eta: crate::progress::Eta,
    room: Option<i32>,
    targets: Layout,
    changes: Vec<Change>,
    page: usize,
    inventory: bool,
    reviewed: bool,
    active: bool,
    paused: bool,
    skipped: usize,
    done: usize,
    matched: usize,
    stamp: u64,
    waiting: Option<Duration>,
    known: BTreeSet<i32>,
    message: String,
}
fn wall(id: i32) -> FurniId {
    FurniId {
        number: id,
        on_wall: true,
    }
}

impl Restore {
    pub fn running(&self) -> bool {
        self.active
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn visible(&self) -> bool {
        self.room.is_some()
    }
    pub fn open(&mut self, room: i32, targets: &Layout) {
        *self = Self {
            room: Some(room),
            targets: targets.clone(),
            ..Self::default()
        };
    }

    fn rights(&self) -> Result<(i32, bool), String> {
        let info = Room
            .info()
            .filter(|r| Some(r.id) == self.room && r.can_build())
            .ok_or("Room or building rights changed.")?;
        let actor = Me
            .about()
            .map(|m| m.id)
            .filter(|n| *n > 0)
            .ok_or("Cannot verify ownership.")?;
        Ok((actor, info.is_mine()))
    }

    fn review(&mut self, positions: &Positions, inventory: bool) -> Result<(), String> {
        self.changes.clear();
        self.reviewed = false;
        self.page = 0;
        self.done = 0;
        self.paused = false;
        self.skipped = 0;
        self.eta = Default::default();
        self.matched = 0;
        self.message.clear();
        self.known.clear();
        self.inventory = inventory;
        self.stamp = positions.revision;
        let (actor, mine) = self.rights()?;
        let mut wanted: BTreeMap<(&str, Spot), usize> = BTreeMap::new();
        for (code, spots) in &self.targets {
            for spot in spots {
                *wanted.entry((code, *spot)).or_default() += 1;
            }
        }
        let mut by_type: BTreeMap<String, Vec<Source>> = BTreeMap::new();
        let mut items: Vec<_> = Furniture
            .all()
            .into_iter()
            .filter(|f| f.id.on_wall)
            .collect();
        items.sort_by_key(|f| f.id.number);
        for f in items {
            let id = f.id.number;
            self.known.insert(id);
            let Some((code, _)) = self.targets.get_key_value(&f.class.code) else {
                continue;
            };
            let Some(&spot) = positions.by_id.get(&id) else {
                return Err("Re-enter the room to load the wall positions.".into());
            };
            if let Some(left) = wanted.get_mut(&(code.as_str(), spot))
                && *left > 0
            {
                self.matched += 1;
                *left -= 1;
            } else if !inventory && (f.owner_id == actor || (mine && crate::placement::club_id(id)))
            {
                by_type
                    .entry(f.class.code)
                    .or_default()
                    .push(Source::Existing(id, spot));
            }
        }
        if inventory {
            let owned = Inventory.furni();
            if !Inventory.is_loaded(Belongings::Furni) {
                return Err("Inventory is loading. Try again shortly.".into());
            }
            for f in owned {
                if f.class.on_wall
                    && f.id > 0
                    && self.targets.contains_key(&f.class.code)
                    && !matches!(
                        f.class.code.as_str(),
                        "post_it" | "post_it_vd" | "wallpaper" | "floor" | "landscape"
                    )
                    && !f.class.code.starts_with("post_it")
                {
                    by_type
                        .entry(f.class.code)
                        .or_default()
                        .push(Source::Inventory(f.id));
                }
            }
        }
        for ((code, to), n) in wanted {
            if let Some(items) = by_type.get_mut(code) {
                for _ in 0..n {
                    let Some(source) = items.pop() else {
                        break;
                    };
                    self.changes.push(Change {
                        code: code.into(),
                        source,
                        to,
                    });
                }
            }
        }
        self.reviewed = true;
        Ok(())
    }

    pub fn view(&mut self, ui: &mut Ui, positions: &Positions) {
        ui.title("Saved wall positions");
        if self.active {
            crate::progress::Progress::new(self.done, self.changes.len()).show(
                ui,
                "Restoring walls",
                &mut self.eta,
                self.paused,
            );
            if let Some(item) = self.changes.get(self.done) {
                ui.text(crate::labels::named(&item.code))
                    .small()
                    .tip(&item.code);
            }
            if self.paused {
                match crate::errors::recheck(ui, self.waiting.is_some(), &self.message) {
                    crate::errors::Action::Wait => {}
                    crate::errors::Action::Retry => {
                        self.waiting = self.waiting.map(|_| Clock.open_for());
                        self.paused = false;
                    }
                    crate::errors::Action::Skip => {
                        self.done += 1;
                        self.skipped += 1;
                        self.waiting = None;
                        self.paused = false;
                        if self.done == self.changes.len() {
                            self.finish("Wall pass complete.");
                        }
                    }
                }
            }
            if ui.button("Stop").clicked() {
                self.finish("Stopped. Check the last item before retrying.");
            }
            return;
        }
        let total: usize = self.targets.values().map(Vec::len).sum();
        ui.text(format!(
            "{} with saved positions",
            crate::count(total, "wall item")
        ))
        .bold();
        ui.text("Match by type. Items already in place stay put. For BC, hang items first and use Align existing.").small();
        ui.row(|ui| {
            let existing = ui.button("Align existing").clicked();
            let inventory = ui.button("Use inventory").clicked();
            if (existing || inventory)
                && let Err(why) = self.review(positions, inventory)
            {
                self.message = why;
            }
        });
        if self.reviewed && self.stamp != positions.revision {
            self.reviewed = false;
            self.message = "The wall changed. Review it again.".into();
        }
        if self.reviewed {
            let n = self.changes.len();
            ui.text(format!(
                "{} in place, {n} ready, {} unmatched",
                self.matched,
                total - self.matched - n
            ))
            .small();
            if n > 0 {
                let size = page(ui, &mut self.page, n);
                ui.list(146, |ui| {
                    for change in self.changes.iter().skip(self.page).take(size) {
                        let action = match change.source {
                            Source::Inventory(_) => "Inventory".into(),
                            Source::Existing(id, _) => format!("Room #{id}"),
                        };
                        ui.text(format!("{}   {action}", crate::labels::named(&change.code)))
                            .bold()
                            .tip(&change.code);
                        ui.text(change.to.label()).small();
                    }
                });
                let verb = if self.inventory { "Place" } else { "Move" };
                if ui
                    .button(format!("{verb} {}", crate::count(n, "wall item")))
                    .clicked()
                {
                    self.active = true;
                    self.reviewed = false;
                    self.waiting = None;
                }
            }
        }
        if !self.message.is_empty() {
            ui.text(&self.message).small();
        }
        if !self.active && ui.link("Back to wall items").clicked() {
            *self = Self::default();
        }
    }

    fn finish(&mut self, why: &str) {
        self.active = false;
        self.paused = false;
        self.reviewed = false;
        self.waiting = None;
        self.message = format!(
            "{} of {} confirmed. {why}",
            self.done - self.skipped,
            self.changes.len()
        );
    }
    pub fn tick(&mut self, positions: &Positions) {
        if !self.paused
            && let Err(why) = self.advance(positions)
        {
            if self.rights().is_err()
                || (self.waiting.is_none() && self.stamp != positions.revision)
            {
                // A revised plan is available through Align existing / Use inventory.
                self.finish(&why);
            } else {
                self.message = why;
                self.paused = true;
                crate::EasyBuild::PANEL.open();
            }
        }
    }
    fn advance(&mut self, positions: &Positions) -> Result<(), String> {
        let (actor, mine) = self.rights()?;
        let change = &self.changes[self.done];
        let now = Clock.open_for();
        if let Some(sent) = self.waiting {
            let confirmed = match change.source {
                Source::Existing(id, _) => {
                    positions.by_id.get(&id) == Some(&change.to)
                        && Furniture
                            .with_id(wall(id))
                            .is_some_and(|f| f.class.code == change.code)
                }
                Source::Inventory(_) => positions
                    .by_id
                    .iter()
                    .find_map(|(&id, spot)| {
                        if self.known.contains(&id) || *spot != change.to {
                            return None;
                        }
                        Furniture
                            .with_id(wall(id))
                            .filter(|f| f.class.code == change.code && f.owner_id == actor)
                            .map(|_| id)
                    })
                    .is_some_and(|id| self.known.insert(id)),
            };
            if !confirmed {
                if now.saturating_sub(sent) >= Duration::from_secs(8) {
                    return Err("No confirmation. Check the wall before trying again.".into());
                }
                return Ok(());
            }
            self.waiting = None;
            self.done += 1;
            // Each confirmed action changes a single tracked position. A
            // concurrent room edit invalidates the remainder of the review.
            if positions.revision != self.stamp.wrapping_add(1) && self.done < self.changes.len() {
                return Err("Other wall positions changed. Review the remaining items.".into());
            }
            self.stamp = positions.revision;
            if self.done == self.changes.len() {
                self.finish("Wall pass complete.");
                return Ok(());
            }
        }
        if self.stamp != positions.revision {
            return Err("Wall layout changed. Review it again.".into());
        }
        let change = &self.changes[self.done];
        let location = change.to.wire();
        match change.source {
            Source::Existing(id, from) => {
                if positions.by_id.get(&id) != Some(&from)
                    || Furniture.with_id(wall(id)).is_none_or(|f| {
                        f.class.code != change.code
                            || !(f.owner_id == actor || (mine && crate::placement::club_id(id)))
                    })
                {
                    return Err("The selected wall item changed.".into());
                }
                Outgoing::MoveWallItem.send((id, location));
            }
            Source::Inventory(id) => {
                if !Inventory.is_loaded(Belongings::Furni)
                    || !Inventory
                        .furni()
                        .iter()
                        .any(|f| f.id == id && f.class.on_wall && f.class.code == change.code)
                {
                    return Err("Inventory changed. Review it again.".into());
                }
                Outgoing::PlaceObject.send(format!("{id} {location}"));
            }
        }
        self.waiting = Some(now);
        Ok(())
    }
}
