//! One live snapshot per refresh. Keep stable ghost handles across previews.
use super::*;

impl Mover {
    pub(super) fn clear_visuals(&mut self) {
        self.mouse_tip_until = None;
        self.pending_filter = false;
        self.pending_paint = false;
        self.next_ghost = None;
        self.large = None;
        if self.grouped_rules.is_some() || self.paints.len() > PAINT_LIMIT / 2 {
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
        let mut paints: BTreeMap<_, _> = self
            .selected
            .keys()
            .chain(self.edit.walls.keys().filter(|_| !self.mode.preview()))
            .take(HIGHLIGHT_LIMIT)
            .map(|&id| (id, SELECTED))
            .collect();
        if self.style.paint().is_some() {
            for step in &self.plan.moves {
                if let Some(p) = paints.get_mut(&step.id) {
                    *p = Paint::new().hide();
                }
            }
        }
        let red = Paint::new()
            .show()
            .opacity(90)
            .tint(Color::rgb(255, 100, 100))
            .outline(RED);
        for id in self.plan.blocked.keys() {
            if let Some(p) = paints.get_mut(id) {
                *p = red;
            }
        }
        if paints != self.paints {
            self.highlight(paints);
        }
        // The host gives each callback a separate execution budget.
        self.next_ghost = Some(0);
        if !self.mode.preview() || self.selected.len() <= large::PER_TICK {
            self.render_ghosts();
        }
    }

    pub(super) fn render_ghosts(&mut self) {
        let start = self.next_ghost.take().unwrap_or_default();
        let limit = self.ghost_limit().min(self.plan.moves.len());
        if start == 0 && !self.ghosts.is_empty() {
            let ids: std::collections::BTreeSet<_> =
                self.plan.moves.iter().take(limit).map(|s| s.id).collect();
            self.ghosts.retain(|id, (handle, _)| {
                let keep = ids.contains(id);
                if !keep {
                    handle.remove();
                }
                keep
            });
        }
        let Some(paint) = self.style.paint() else {
            return;
        };
        let end = limit.min(start + large::PER_TICK);
        self.next_ghost = (end < limit).then_some(end);
        for step in &self.plan.moves[start..end] {
            let f = &self.selected[&step.id];
            let state = crate::details::live_state(f, &self.details);
            let mut ghost = f
                .class
                .ghost(step.tile)
                .direction(step.direction)
                .state(state.unwrap_or_default())
                .height(step.height)
                .paint(paint);
            if let Some((handle, previous)) = self.ghosts.get_mut(&step.id) {
                if state.is_some()
                    && previous.tile == ghost.tile
                    && previous.direction == ghost.direction
                    && previous.height == ghost.height
                {
                    ghost.state = previous.state;
                }
                if *previous != ghost {
                    handle.change(&ghost);
                    *previous = ghost;
                }
            } else {
                self.ghosts.insert(step.id, (ghost.show(), ghost));
            }
        }
    }

    pub(super) fn checked_room(&self) -> Result<RoomInfo, String> {
        Room.info()
            .filter(|r| Some(r.id) == self.room && r.can_build())
            .ok_or_else(|| "Room or building rights changed.".into())
    }

    /// Confirmation and resuming after a helper drop always get a full,
    /// fresh room snapshot, even when the preview needed fewer items.
    pub(super) fn snapshot(&mut self) -> Result<Plan, String> {
        let info = self.checked_room()?;
        self.plan_from(&info, &Furniture.all())
    }

    pub(super) fn preview_snapshot(&mut self) -> Result<Plan, String> {
        if self.selected.len() > PAINT_LIMIT / 2
            || !self.offset.stack
            || plan::needs_bare_floor(&self.selected)
        {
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

    pub(super) fn validate_items(&mut self, all: &[Furni]) -> Result<(), String> {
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
                    || now.owner_id != before.owner_id
                    || now.class.code != before.class.code
            } else {
                !same_except_state(before, now)
            }
        }) {
            return Err("The selection changed. Select those items again.".into());
        }
        if helper.is_some_and(|f| live.get(&f.id).copied() != Some(f)) {
            return Err("The stack tile moved. Choose it again.".into());
        }
        // Keep the latest observed state for the next new pose. Updating
        // this snapshot never changes a ghost that is already in place.
        for (id, item) in &mut self.selected {
            item.state = live[id].state;
        }
        Ok(())
    }

    fn plan_from(&mut self, info: &RoomInfo, all: &[Furni]) -> Result<Plan, String> {
        self.validate_items(all)?;
        let helper = self.helper.as_ref().filter(|_| self.offset.stack);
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
        self.mouse_tip_until = None;
        if self.queue_large(large::Purpose::Preview) {
            return;
        }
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
                let floor = self.drag_floor.take().unwrap();
                let result = self.plan_from(&info, &floor);
                self.drag_floor = Some(floor);
                result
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
