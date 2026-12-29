//! Adjust a paste in room coordinates. The saved layout stays relative to
//! its origin, including WIRED snapshots and the heights between items.
use super::*;
use crate::mover::{
    axes::{self, Axes},
    inputs,
};

#[derive(Clone, Copy)]
struct Drag {
    axis: usize,
    start: Tile,
    value: i32,
}

#[derive(Default)]
pub(super) struct Adjust {
    cm: i32,
    draft: Option<String>,
    drag: Option<Drag>,
    lowest: Option<usize>,
    highest: f32,
    pub(super) grounded: Vec<usize>,
}

impl Adjust {
    pub(super) fn new(preset: &Preset) -> Self {
        let mut result = Self::default();
        for (i, item) in preset.furni.iter().enumerate() {
            if placement::floor_first(&item.class_name) {
                result.grounded.push(i);
                continue;
            }
            if result
                .lowest
                .is_none_or(|j| item.location.z < preset.furni[j].location.z)
            {
                result.lowest = Some(i);
            }
            result.highest = result.highest.max(item.location.z);
        }
        result
    }

    pub(super) fn lift(&self) -> f32 {
        self.cm as f32 / 100.
    }

    pub(super) fn active(&self) -> Option<usize> {
        self.drag.map(|d| d.axis)
    }

    pub(super) fn release(&mut self) {
        self.drag = None;
    }
}

impl Import {
    fn can_lift(&self) -> bool {
        // Rollers and other bare-floor items cannot move off the floor.
        self.options.stack.is_some() && self.adjust.lowest.is_some()
    }

    pub(super) fn landing_base(&self) -> f32 {
        self.base + self.adjust.lift()
    }

    pub(super) fn height_error(&self) -> Option<&'static str> {
        if self
            .adjust
            .draft
            .as_ref()
            .is_some_and(|s| inputs::parse(s, true, 8000).is_none())
        {
            return Some("Z accepts -80 to 80, with up to two decimal places.");
        }
        if self.stage == Stage::Ready && self.adjust.cm != 0 {
            let base = self.landing_base();
            if base + self.preset.furni.get(self.adjust.lowest?)?.location.z < 0.
                || base + self.adjust.highest > 80.
            {
                return Some("Keep all furniture between heights 0 and 80.");
            }
        }
        None
    }

    pub(super) fn height_field(&mut self, ui: &mut Ui) {
        if !self.can_lift() {
            return;
        }
        let mut text = self
            .adjust
            .draft
            .clone()
            .unwrap_or_else(|| format!("{:.2}", self.adjust.lift()));
        if ui.input("Z offset", &mut text).longest(9).changed() {
            self.adjust.release();
            if let Some(cm) = inputs::parse(&text, true, 8000) {
                self.set_height(cm);
            }
            self.adjust.draft = Some(text);
        }
    }

    fn set_height(&mut self, cm: i32) {
        self.adjust.draft = None;
        self.adjust.cm = cm.clamp(-8000, 8000);
        if self.adjust.cm != 0 {
            self.flat_ghosts = false;
        }
        self.expires = Clock.open_for() + Duration::from_secs(120);
        // A direct drop at floor height can need a spare just one step up.
        if self.stage == Stage::Ready
            && self.automatic
            && self.options.drop_spare
            && let Some(origin) = self.anchor
            && let Some(info) = Room.info().filter(|info| info.id == self.room)
        {
            let was_direct = self.direct;
            self.direct = self.direct_landing(origin, &info);
            if self.direct {
                self.parking = None;
            } else if was_direct {
                self.auto_spare(&info, origin);
            }
        }
    }

    pub(crate) fn can_nudge(&self, height: bool) -> bool {
        self.in_preview()
            && self.replacement.is_none()
            && self.trigger_review.is_none()
            && (!height || self.can_lift())
            && (self.anchor.is_some()
                || self.picker == Picking::Origin && preview::under_pointer().is_some())
    }

    fn value(&self, tile: Tile, axis: usize) -> i32 {
        match axis {
            0 => tile.x,
            1 => tile.y,
            _ => self.adjust.cm,
        }
    }

    pub(crate) fn nudge(&mut self, axis: usize, delta: i32) {
        let Some(tile) = self.preview_origin() else {
            return;
        };
        self.adjust.release();
        self.shift(tile, axis, self.value(tile, axis) + delta);
    }

    fn shift(&mut self, mut tile: Tile, axis: usize, value: i32) {
        match axis {
            0 => tile.x = value,
            1 => tile.y = value,
            _ if self.adjust.cm != value || self.adjust.draft.is_some() => self.set_height(value),
            _ => {}
        }
        if self.anchor != Some(tile)
            && let Err(why) = self.pin(tile)
        {
            self.message = why;
        }
    }

    pub(super) fn axes(&self) -> Option<Axes> {
        if self.stage != Stage::Ready
            || self.picker != Picking::None
            || self.trigger_review.is_some()
        {
            return None;
        }
        // Anchor the handles on an actual item, even with an empty corner.
        let origin = self.anchor?;
        let item = &self
            .preset
            .furni
            .get(self.adjust.lowest.unwrap_or(0))?
            .location;
        let at = (origin.x + item.x, origin.y + item.y).into();
        let height = if self.flat_ghosts {
            Room.height(at).unwrap_or(self.base)
        } else {
            self.landing_base() + item.z
        };
        Some(Axes::new(at, height, self.can_lift()))
    }

    pub(super) fn handle_click(&mut self, tile: Tile) -> bool {
        if let Some(drag) = self.adjust.drag.take() {
            self.follow(drag, tile);
            return true;
        }
        let Some(axes) = self.axes() else {
            return false;
        };
        let start = axes::floor_point(tile);
        let Some(axis) = axes.hit(start) else {
            return false;
        };
        let Some(origin) = self.anchor else {
            return false;
        };
        self.adjust.drag = Some(Drag {
            axis,
            start,
            value: self.value(origin, axis),
        });
        self.expires = Clock.open_for() + Duration::from_secs(120);
        true
    }

    pub(super) fn track_handle(&mut self) {
        if let Some(drag) = self.adjust.drag
            && let Some(tile) = Pointer.tile()
        {
            self.follow(drag, tile);
        }
    }

    pub(crate) fn release_handle(&mut self) {
        self.adjust.release();
    }

    fn follow(&mut self, drag: Drag, tile: Tile) {
        if let Some(origin) = self.anchor {
            let delta = axes::distance(drag.axis, drag.start, axes::floor_point(tile));
            self.shift(origin, drag.axis, drag.value + delta);
        }
    }
}
