//! Wall positions are observed separately from floor tiles. Confirm each ID
//! against an incoming wall update before continuing.
use super::*;
use crate::walls::{Positions, Spot};

#[derive(Clone)]
struct Change {
    id: FurniId,
    code: String,
    from: Spot,
    to: Spot,
}

struct WallMovement {
    room: i32,
    changes: Vec<Change>,
}
impl WallMovement {
    fn check(&self, positions: &Positions, all: bool, index: usize) -> Result<(), String> {
        let room = Room
            .info()
            .filter(|r| r.id == self.room && r.can_build())
            .ok_or("Check the room and building rights.")?;
        let actor = Me.about().ok_or("Enter the room again.")?.id;
        for change in self
            .changes
            .iter()
            .skip(index)
            .take(if all { self.changes.len() } else { 1 })
        {
            if positions.by_id.get(&change.id.number) != Some(&change.from)
                || Furniture.with_id(change.id).is_none_or(|f| {
                    f.class.code != change.code
                        || !(f.owner_id == actor
                            || room.is_mine() && placement::club_id(f.id.number))
                })
            {
                return Err(format!(
                    "Check the position and ownership of #{}.",
                    change.id.number
                ));
            }
        }
        Ok(())
    }
}
struct Run {
    group: WallMovement,
    done: usize,
    sent: Option<Duration>,
    pause: Option<String>,
    skipped: usize,
}
#[derive(Default)]
pub(super) struct Control {
    delta: [String; 2],
    exact: Option<([String; 4], bool)>,
    run: Option<Run>,
}
impl Control {
    pub(super) fn paused(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.pause.is_some())
    }
    pub(super) fn running(&self) -> bool {
        self.run.is_some()
    }

    fn destination(&self, from: Spot) -> Option<Spot> {
        if let Some((v, right)) = &self.exact {
            return Spot::new(
                v[0].parse().ok()?,
                v[1].parse().ok()?,
                v[2].parse().ok()?,
                v[3].parse().ok()?,
                *right,
            );
        }
        let number = |v: &str| {
            if v.trim().is_empty() {
                Some(0)
            } else {
                inputs::parse(v, false, 8192)
            }
        };
        from.offset(number(&self.delta[0])?, number(&self.delta[1])?)
    }

    fn controls(&mut self, ui: &mut Ui, spot: Spot, one: bool) {
        if one {
            let mut exact = self.exact.is_some();
            if ui.toggle("Exact position", &mut exact).changed() {
                self.exact = exact.then(|| spot.fields());
            }
        } else {
            self.exact = None;
        }
        if let Some((v, right)) = &mut self.exact {
            for (labels, fields) in [["Wall X", "Wall Y"], ["Local X", "Local Y"]]
                .into_iter()
                .zip(v.chunks_mut(2))
            {
                ui.row(|ui| {
                    for (label, value) in labels.into_iter().zip(fields) {
                        ui.input(label, value).longest(5);
                    }
                });
            }
            ui.toggle("Right wall", right);
        } else {
            for ((label, minus, plus), value) in [
                ("Horizontal (px)", "Left", "Right"),
                ("Altitude (px)", "Down", "Up"),
            ]
            .into_iter()
            .zip(&mut self.delta)
            {
                ui.row(|ui| {
                    ui.input(label, value).longest(5).placeholder("0");
                    let by = if ui.button(minus).clicked() {
                        -1
                    } else if ui.button(plus).clicked() {
                        1
                    } else {
                        0
                    };
                    if by != 0 {
                        *value = (inputs::parse(value, false, 8192).unwrap_or(0) + by)
                            .clamp(-8192, 8192)
                            .to_string();
                    }
                });
            }
        }
    }
}

impl Mover {
    pub(super) fn wall_adjust(&mut self, ui: &mut Ui, positions: &Positions) {
        let Some(first) = self.edit.walls.keys().next() else {
            return;
        };
        let Some(&spot) = positions.by_id.get(&first.number) else {
            ui.text("Re-enter the room to load wall positions.").small();
            return;
        };
        let one = self.edit.walls.len() == 1;
        self.walls.controls(ui, spot, one);
        let mut changes = vec![];
        for f in self.edit.walls.values() {
            let Some(&from) = positions.by_id.get(&f.id.number) else {
                ui.text("Re-enter the room to load wall positions.").small();
                return;
            };
            let Some(to) = self.walls.destination(from) else {
                ui.text("Check the wall coordinates and offsets.").small();
                return;
            };
            if one {
                ui.text(format!("Target  {}", to.label())).small();
            }
            if from != to {
                changes.push(Change {
                    id: f.id,
                    code: f.class.code.clone(),
                    from,
                    to,
                });
            }
        }
        ui.row(|ui| {
            ui.enabled(!changes.is_empty(), |ui| {
                if ui.button("Move on wall").clicked()
                    && let Some(room) = self.room
                {
                    let group = WallMovement { room, changes };
                    if let Err(why) = self.start_wall_move(group, positions) {
                        self.message = why;
                    }
                }
            });
            if ui.link("Reset offsets").clicked() {
                self.walls = Control::default();
            }
        });
    }

    fn start_wall_move(
        &mut self,
        group: WallMovement,
        positions: &Positions,
    ) -> Result<(), String> {
        group.check(positions, true, 0)?;
        self.message.clear();
        self.walls.run = Some(Run {
            group,
            done: 0,
            sent: None,
            pause: None,
            skipped: 0,
        });
        Ok(())
    }

    pub(super) fn wall_progress(&mut self, ui: &mut Ui) -> bool {
        let Some(run) = &mut self.walls.run else {
            return false;
        };
        ui.title("Moving wall items");
        crate::progress::Progress::new(run.done, run.group.changes.len()).show(
            ui,
            "Moved",
            &mut self.eta,
            run.pause.is_some(),
        );
        if let Some(item) = run.group.changes.get(run.done)
            && let Some(f) = self.selected.get(&item.id)
        {
            ui.text(crate::labels::name(f)).small();
        }
        if let Some(reason) = &run.pause {
            match crate::errors::recheck(ui, run.sent.is_some(), reason) {
                crate::errors::Action::Wait => {}
                crate::errors::Action::Retry => {
                    run.sent = run.sent.map(|_| Clock.open_for());
                    run.pause = None;
                }
                crate::errors::Action::Skip => {
                    run.sent = None;
                    run.done += 1;
                    run.skipped += 1;
                    run.pause = None;
                }
            }
        }
        if ui.button("Stop").clicked() {
            self.cancel();
        }
        true
    }

    pub(crate) fn tick_walls(&mut self, positions: &Positions) -> bool {
        let Some(mut run) = self.walls.run.take() else {
            return false;
        };
        if Room
            .info()
            .is_none_or(|r| r.id != run.group.room || !r.can_build())
        {
            self.message = "Room or building rights changed.".into();
            return true;
        }
        if run.pause.is_some() {
            self.walls.run = Some(run);
            return true;
        }
        let now = Clock.open_for();
        if let Some(sent) = run.sent {
            let change = &run.group.changes[run.done];
            if positions.by_id.get(&change.id.number) != Some(&change.to) {
                if now.saturating_sub(sent) >= Duration::from_secs(8) {
                    self.message =
                        format!("No confirmation for #{}. Check the wall.", change.id.number);
                    run.pause = Some(self.message.clone());
                    crate::EasyBuild::PANEL.open();
                }
                self.walls.run = Some(run);
                return true;
            }
            run.sent = None;
            run.done += 1;
        }
        if run.done == run.group.changes.len() {
            self.walls = Control::default();
            self.message = if run.skipped == 0 {
                "Wall move complete.".into()
            } else {
                format!(
                    "{} confirmed, {} skipped.",
                    run.done - run.skipped,
                    run.skipped
                )
            };
            return true;
        }
        if let Err(why) = run.group.check(positions, false, run.done) {
            self.message = why.clone();
            run.pause = Some(why);
            self.walls.run = Some(run);
            crate::EasyBuild::PANEL.open();
            return true;
        }
        let change = &run.group.changes[run.done];
        Outgoing::MoveWallItem.send((change.id.number, change.to.wire()));
        run.sent = Some(now);
        self.walls.run = Some(run);
        true
    }
}
