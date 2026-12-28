//! Local appearance controls shared by paste and move previews.
use plugins::prelude::*;

const MAX_GHOSTS: u16 = 5_000;

fn default_limit() -> u16 {
    MAX_GHOSTS
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Style {
    visible: bool,
    opacity: u8,
    cyan: bool,
    #[serde(default = "default_limit")]
    limit: u16,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            visible: true,
            opacity: 78,
            cyan: true,
            limit: MAX_GHOSTS,
        }
    }
}

impl Style {
    pub fn limit(self) -> usize {
        self.limit.clamp(1, MAX_GHOSTS) as usize
    }

    pub fn paint(self) -> Option<Paint> {
        if !self.visible || self.opacity == 0 {
            return None;
        }
        let paint = Paint::new().opacity(self.opacity);
        Some(if self.cyan {
            paint.outline(Color::rgb(73, 226, 243))
        } else {
            paint
        })
    }

    pub fn controls(&mut self, ui: &mut Ui) -> bool {
        let before = *self;
        ui.row(|ui| {
            if ui.toggle("Show ghosts", &mut self.visible).changed() && self.visible {
                self.show();
            }
            ui.toggle("Cyan highlight", &mut self.cyan);
        });
        if ui
            .slider("Opacity (%)", &mut self.opacity, 0..=100)
            .changed()
        {
            self.visible = self.opacity != 0;
        }
        ui.slider("Ghost limit", &mut self.limit, 1..=MAX_GHOSTS)
            .tip("Larger layouts show their footprint. Lower this if previews slow down.");
        *self != before
    }

    pub fn show(&mut self) {
        self.visible = true;
        if self.opacity == 0 {
            self.opacity = Self::default().opacity;
        }
    }
}

/// Rustbbo replaces the whole ghost on change. Keep an unpainted definition
/// so switching to plain or visible also removes the old outline or hide flag.
#[derive(Default)]
pub struct Handles {
    ghosts: Vec<(GhostId, Ghost)>,
    applied: Style,
    blocked: Vec<usize>,
}

impl Handles {
    pub fn blocked(&self) -> &[usize] {
        &self.blocked
    }

    fn paint(style: Style, blocked: bool) -> Paint {
        match style.paint() {
            None => Paint::new().hide(),
            Some(paint) if blocked => paint
                .tint(Color::rgb(255, 100, 100))
                .outline(Color::rgb(243, 67, 62)),
            Some(paint) => paint,
        }
    }

    pub fn visible(&self) -> bool {
        self.applied.paint().is_some()
    }

    pub fn update(&mut self, ghosts: Vec<Ghost>, style: Style, blocked: &[usize]) {
        while self.ghosts.len() > ghosts.len() {
            if let Some((id, _)) = self.ghosts.pop() {
                id.remove();
            }
        }
        for (i, ghost) in ghosts.into_iter().enumerate() {
            let red = blocked.binary_search(&i).is_ok();
            if let Some((id, previous)) = self.ghosts.get_mut(i) {
                if *previous != ghost
                    || self.applied != style
                    || self.blocked.binary_search(&i).is_ok() != red
                {
                    id.change(&ghost.clone().paint(Self::paint(style, red)));
                    *previous = ghost;
                }
            } else {
                let id = ghost.clone().paint(Self::paint(style, red)).show();
                self.ghosts.push((id, ghost));
            }
        }
        self.blocked.clear();
        self.blocked.extend_from_slice(blocked);
        self.applied = style;
    }

    pub fn repaint(&mut self, style: Style) {
        if self.applied == style {
            return;
        }
        for (i, (id, ghost)) in self.ghosts.iter().enumerate() {
            id.change(
                &ghost
                    .clone()
                    .paint(Self::paint(style, self.blocked.binary_search(&i).is_ok())),
            );
        }
        self.applied = style;
    }

    pub fn remove(self) {
        for (id, _) in self.ghosts {
            id.remove();
        }
    }
}
