//! One live snapshot per refresh. Keep stable ghost handles across previews.
use super::*;

impl Mover {
    pub(super) fn clear_visuals(&mut self) {
        self.pending_filter = false;
        self.pending_paint = false;
        if self.grouped_rules.is_some() || self.paints.len() > LIMIT {
            self.clear_highlights();
        }
        if self.previewing_pickup() {
            Scenery.clean_all();
            self.edit.menu = editing::Menu::Closed;
        }
        self.marks.take();
        self.drag_floor = None;
        for (_, (id, _)) in std::mem::take(&mut self.ghosts) {
            id.remove();
        }
        for (id, _) in std::mem::take(&mut self.paints) {
            Things::OneFurni(id).clean();
        }
    }

    pub(super) fn paint(&mut self, id: FurniId, paint: Paint) {
        if self.paints.get(&id) == Some(&paint) {
            return;
        }
        let item = Things::OneFurni(id);
        if self.paints.insert(id, paint).is_some() {
            item.clean();
        }
        item.paint(&paint);
    }

    pub(super) fn render(&mut self) {
        self.marks.take();
        let mut desired = BTreeMap::new();
        let style = self.style.paint();
        if let Some(paint) = style {
            for step in self.plan.moves.iter().take(self.ghost_limit()) {
                let f = &self.selected[&step.id];
                desired.insert(
                    f.id,
                    f.class
                        .ghost(step.tile)
                        .direction(step.direction)
                        .state(f.state)
                        .height(step.height)
                        .paint(paint),
                );
            }
        }
        self.ghosts.retain(|id, (handle, _)| {
            let keep = desired.contains_key(id);
            if !keep {
                handle.remove();
            }
            keep
        });
        let overflow: std::collections::BTreeSet<_> = self
            .plan
            .moves
            .iter()
            .skip(self.ghost_limit())
            .map(|s| s.id)
            .collect();
        let ids: Vec<_> = self.selected.keys().copied().collect();
        for id in ids {
            let paint = if let Some(ghost) = desired.remove(&id) {
                if let Some((handle, previous)) = self.ghosts.get_mut(&id) {
                    if *previous != ghost {
                        handle.change(&ghost);
                        *previous = ghost;
                    }
                } else {
                    self.ghosts.insert(id, (ghost.show(), ghost));
                }
                Paint::new().hide()
            } else if style.is_some() && overflow.contains(&id) {
                Paint::new().hide()
            } else if self.plan.blocked.contains_key(&id) {
                Paint::new()
                    .show()
                    .opacity(90)
                    .tint(Color::rgb(255, 100, 100))
                    .outline(RED)
            } else {
                SELECTED
            };
            self.paint(id, paint);
        }
        if !self.mode.preview() {
            for id in self
                .edit
                .walls
                .keys()
                .take(LIMIT)
                .copied()
                .collect::<Vec<_>>()
            {
                self.paint(id, SELECTED);
            }
        }
    }

    fn checked_room(&self) -> Result<RoomInfo, String> {
        Room.info()
            .filter(|r| Some(r.id) == self.room && r.can_build())
            .ok_or_else(|| "Room or building rights changed.".into())
    }

    /// Confirmation and resuming after a helper drop always get a full,
    /// fresh room snapshot, even when the preview needed fewer items.
    pub(super) fn snapshot(&self) -> Result<Plan, String> {
        let info = self.checked_room()?;
        self.plan_from(&info, &Furniture.all())
    }

    pub(super) fn preview_snapshot(&self) -> Result<Plan, String> {
        if !self.offset.stack || plan::needs_bare_floor(&self.selected) {
            return self.snapshot();
        }
        let info = self.checked_room()?;
        // Stacker previews only need the selected items and optional helper.
        // Query live IDs so moved and missing furniture still invalidate them.
        let items: Vec<_> = self
            .selected
            .keys()
            .copied()
            .chain(self.helper.iter().map(|f| f.id))
            .filter_map(|id| Furniture.with_id(id))
            .collect();
        self.plan_from(&info, &items)
    }

    fn plan_from(&self, info: &RoomInfo, all: &[Furni]) -> Result<Plan, String> {
        let helper = self.helper.as_ref().filter(|_| self.offset.stack);
        // Keep only the IDs needed for verification, even in a full room.
        let live: BTreeMap<_, _> = all
            .iter()
            .filter(|f| self.selected.contains_key(&f.id) || helper.is_some_and(|h| h.id == f.id))
            .map(|f| (f.id, f))
            .collect();
        let completed: BTreeMap<_, _> = self
            .plan
            .moves
            .iter()
            .take(self.resume_at)
            .map(|s| (s.id, s))
            .collect();
        if self.selected.iter().any(|(id, before)| {
            let Some(now) = live.get(id).copied() else {
                return true;
            };
            if let Some(step) = completed.get(id) {
                now.tile != Some(step.tile)
                    || !same_level(now.height, step.height)
                    || now.direction != step.direction
                    || now.state != before.state
                    || now.owner_id != before.owner_id
                    || now.class.code != before.class.code
            } else {
                now != before
            }
        }) {
            return Err("The selection changed. Select those items again.".into());
        }
        if helper.is_some_and(|f| live.get(&f.id).copied() != Some(f)) {
            return Err("The stack tile moved. Choose it again.".into());
        }
        plan::build(
            &self.selected,
            all,
            self.offset,
            helper.filter(|_| self.temporary.is_none()),
            &self.terrain,
            info.door,
        )
    }

    pub(super) fn rebuild(&mut self) {
        // A drag only changes the target. Reuse an event-invalidated view of
        // the stationary floor. Apply still reads the complete live room.
        let current = if !self.offset.stack || plan::needs_bare_floor(&self.selected) {
            self.checked_room().and_then(|info| {
                if self.drag_floor.is_none() {
                    let mut floor = Furniture.all();
                    if !plan::needs_bare_floor(&self.selected) {
                        // Only the original surfaces can be revealed by moving an item.
                        // Other destinations use the client's live height map.
                        let from: std::collections::BTreeSet<_> = self
                            .selected
                            .values()
                            .flat_map(|f| plan::footprint(f, f.tile.unwrap()))
                            .collect();
                        floor.retain(|f| {
                            self.selected.contains_key(&f.id)
                                || self.helper.as_ref().is_some_and(|h| h.id == f.id)
                                || (!self.terrain.known() && (f.class.can_sit || f.class.can_lie))
                                || f.tile.is_some_and(|t| {
                                    plan::footprint(f, t).any(|p| from.contains(&p))
                                })
                        });
                    }
                    self.drag_floor = Some(floor);
                }
                self.plan_from(&info, self.drag_floor.as_deref().unwrap())
            })
        } else {
            self.preview_snapshot()
        };

        self.update_preview(current);
    }

    pub(super) fn update_preview(&mut self, current: Result<Plan, String>) {
        self.dirty = false;
        match current {
            Err(why) => {
                self.clear_visuals();
                self.plan = Plan::default();
                self.message = why;
            }
            Ok(plan) => {
                if plan != self.plan {
                    self.revision = self.revision.wrapping_add(1);
                }
                self.plan = plan;
                self.message.clear();
                self.render();
            }
        }
    }
}
