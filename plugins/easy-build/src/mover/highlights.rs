//! Rustbbo 1.4 accepts 2,000 paint rules per plugin. A room or class
//! rule can cover many IDs. Keep the actual picks independent of paint.
use super::*;

type Highlights = BTreeMap<FurniId, Paint>;

fn paint_group(next: &Highlights, room: &[Furni]) -> Option<usize> {
    // Large moves hide the originals using the same grouping as picks.
    let hidden = Paint::new().hide();
    let common = if next.values().filter(|&&p| p == hidden).count() > next.len() / 2 {
        hidden
    } else {
        SELECTED
    };
    let extra = next.values().filter(|&&p| p != common).count();
    let outside = room.iter().filter(|f| !next.contains_key(&f.id));
    let exceptions: Vec<_> = outside.map(|f| f.id).collect();
    let rules = 1 + exceptions.len() + extra;
    if rules <= PAINT_LIMIT {
        Things::Furni.paint(&common);
        // A bare layer exempts this ID from the broader room rule.
        for id in exceptions {
            Things::OneFurni(id).clean();
        }
        for (&id, paint) in next.iter().filter(|(_, p)| **p != common) {
            Things::OneFurni(id).paint(paint);
        }
        return Some(rules);
    }

    // In a sparse selection, group only classes whose every member is picked.
    let mut classes = BTreeMap::<&str, Option<usize>>::new();
    for f in room {
        let count = classes.entry(&f.class.code).or_insert(Some(0));
        if next.get(&f.id) != Some(&common) {
            *count = None;
        } else if let Some(n) = count {
            *n += 1;
        }
    }
    classes.retain(|_, count| count.is_some_and(|n| n > 1));
    let savings: usize = classes.values().flatten().map(|n| n - 1).sum();
    let rules = next.len().saturating_sub(savings);
    if rules > PAINT_LIMIT {
        return None;
    }
    for &code in classes.keys() {
        Things::Class(code.to_owned()).paint(&common);
    }
    for f in room {
        if let Some(paint) = next.get(&f.id)
            && !classes.contains_key(f.class.code.as_str())
        {
            Things::OneFurni(f.id).paint(paint);
        }
    }
    Some(rules)
}

impl Mover {
    pub(super) fn clear_highlights(&mut self) {
        // Individual clean calls can leave bare layers in the SDK budget.
        // Selection owns the scenery until a move or paste preview starts.
        Scenery.clean_all();
        // clean_all also removes the ghosts associated with this scenery.
        self.ghosts.clear();
        self.pending_paint = false;
        self.paints.clear();
        self.grouped_rules = None;
    }

    pub(super) fn highlight(&mut self, next: Highlights) {
        if self.grouped_rules.is_some()
            || self.paints.len() > PAINT_LIMIT / 2
            || next.len() > PAINT_LIMIT / 2
        {
            self.clear_highlights();
        } else {
            self.paints.retain(|id, _| {
                if next.contains_key(id) {
                    return true;
                }
                Things::OneFurni(*id).clean();
                false
            });
        }
        if next.len() > PAINT_LIMIT {
            self.paints = next;
            self.pending_paint = true;
            return;
        }
        for (id, paint) in next {
            self.paint(id, paint);
        }
    }

    pub(super) fn quick_aim_ready(&self) -> bool {
        self.quick && !self.selected.is_empty() && !self.mode.preview() && !self.running()
    }

    pub(crate) fn advance_selection(&mut self, filter: &ClassFilter) -> bool {
        if let Some(work) = self.large.take() {
            self.advance_large(*work);
            return true;
        }
        if self.pending_filter {
            self.refilter(filter);
            return true;
        }
        if !std::mem::take(&mut self.pending_paint) {
            if self.next_ghost.is_some() {
                self.render_ghosts();
                return true;
            }
            if self.quick_aim_ready() {
                self.aim();
                return true;
            }
            return false;
        }
        let mut next = std::mem::take(&mut self.paints);
        if let Some(count) = paint_group(&next, &Furniture.all()) {
            self.grouped_rules = Some(count);
        } else {
            // Never make an unrelated item look selected. Preserve green
            // pattern samples when the remaining rules must go to individuals.
            let samples = next
                .values()
                .filter(|&&p| p == PATTERN)
                .count()
                .min(PAINT_LIMIT);
            let mut plain = PAINT_LIMIT - samples;
            let mut green = samples;
            next.retain(|_, paint| {
                let left = if *paint == PATTERN {
                    &mut green
                } else {
                    &mut plain
                };
                if *left == 0 {
                    return false;
                }
                *left -= 1;
                true
            });
            for (&id, paint) in &next {
                Things::OneFurni(id).paint(paint);
            }
        }
        self.paints = next;
        true
    }

    pub(crate) fn exclude_new_arrival(&mut self, id: FurniId) {
        let Some(count) = &mut self.grouped_rules else {
            return;
        };
        if !self.paints.contains_key(&id) {
            if *count < PAINT_LIMIT {
                Things::OneFurni(id).clean();
                *count += 1;
            } else {
                let next = std::mem::take(&mut self.paints);
                self.highlight(next);
            }
        }
    }

    pub(super) fn highlight_notice(&self, ui: &mut Ui, total: usize) {
        if total > self.paints.len() && !self.previewing_pickup() {
            ui.text(format!(
                "Only the first {} items are highlighted.",
                self.paints.len()
            ))
            .small();
        }
    }
}
