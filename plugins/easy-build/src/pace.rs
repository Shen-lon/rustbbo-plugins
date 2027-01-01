use crate::{EasyBuild, export::Export};
use plugins::prelude::*;

const NORMAL: u16 = 200;
const MIN: u16 = 100;
const MAX: u16 = 1000;

impl EasyBuild {
    pub(super) fn advanced_link(&mut self, ui: &mut Ui) {
        if !self.advanced && ui.link("Advanced").clicked() {
            self.settings_picker = Default::default();
            self.advanced = true;
        }
    }

    pub(super) fn rate_settings(&mut self, ui: &mut Ui) {
        ui.title("Advanced");
        ui.text("Only change the rate limit if you know what you're doing.")
            .bold()
            .color(Color::rgb(157, 35, 37));
        ui.text("Shorter delays can cause failed actions. Longer delays slow down saving, pasting and moving.").small();
        self.step_ms = self.step_ms.clamp(MIN, MAX);
        ui.slider("Step delay (ms)", &mut self.step_ms, MIN..=MAX)
            .step(f64::from(MIN));
        ui.text(format!(
            "Default is {NORMAL} ms. Actions still wait for confirmation."
        ))
        .small();
        ui.row(|ui| {
            if ui.button("Reset to default").clicked() {
                self.step_ms = NORMAL;
            }
            if ui.link("Back to settings").clicked() {
                self.advanced = false;
            }
        });
    }

    pub(super) fn step_due(&mut self, now: Duration) -> bool {
        let active = self.reading_links()
            || self.mover.running()
            || self.importing.as_ref().is_some_and(|job| job.placing())
            || self.job.as_ref().is_some_and(Export::reading_wired);
        // Keep local previews, file parsing and availability checks at the old pace.
        let ms = if active {
            self.step_ms.clamp(MIN, MAX)
        } else {
            NORMAL
        };
        if self
            .last_advance
            .is_some_and(|last| now.saturating_sub(last) < Duration::from_millis(ms.into()))
        {
            return false;
        }
        self.last_advance = Some(now);
        true
    }
}
