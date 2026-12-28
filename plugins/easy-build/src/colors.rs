//! Request one native palette change per confirmed item. Keep the actual
//! room color separate until Rustbbo reports a change, including for white.
use plugins::prelude::*;
use std::collections::BTreeMap;

pub(crate) type Rgb = [u8; 3];

pub(crate) fn channels(color: Color) -> Rgb {
    let [_, r, g, b] = color.number().to_be_bytes();
    [r, g, b]
}

pub(crate) fn preset_color(id: i32, color: Color) -> serde_json::Value {
    let [r, g, b] = channels(color).map(|v| v.to_string());
    serde_json::json!({"furniId":id, "red":r, "green":g, "blue":b})
}

struct TargetColor {
    at: Tile,
    wanted: Rgb,
    actual: Option<Rgb>,
}

#[derive(Default)]
pub(crate) struct Colors(BTreeMap<i32, TargetColor>);

impl Colors {
    pub fn restore(&mut self, f: &Furni, wanted: Rgb) -> Result<(), String> {
        let at = f.tile.ok_or("Recolorable is no longer on the floor.")?;
        let actual = f.color().map(channels);
        self.0
            .insert(f.id.number, TargetColor { at, wanted, actual });
        if actual != Some(wanted) {
            let [r, g, b] = wanted;
            let color = Color::rgb(r, g, b);
            if f.palette().contains(&color) {
                f.recolor(color);
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: i32) {
        self.0.remove(&id);
    }

    pub fn update(&mut self, id: i32, rgb: Rgb) {
        if let Some(item) = self.0.get_mut(&id) {
            item.actual = Some(rgb);
        }
    }

    fn pending(&self) -> impl Iterator<Item = (&i32, &TargetColor)> {
        self.0.iter().filter(|(_, c)| Some(c.wanted) != c.actual)
    }

    pub fn ready(&self) -> bool {
        self.pending().next().is_none()
    }

    pub fn draw(&self, over: &mut Overlay) {
        if let Some((_, item)) = self.pending().next() {
            let [r, g, b] = item.wanted;
            over.tile(item.at).paint(Color::rgb(r, g, b)).opacity(90);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let Some((&id, item)) = self.pending().next() else {
            if !self.0.is_empty() {
                ui.text("No colors pending.");
            }
            return;
        };
        let [r, g, b] = item.wanted;
        ui.separator();
        ui.text(format!("Apply color ({} left)", self.pending().count()))
            .bold();
        ui.text(format!("Room ID {id} at ({}, {})", item.at.x, item.at.y))
            .small();
        ui.row(|ui| {
            ui.text("██████").color(Color::rgb(r, g, b));
            ui.text(format!("#{r:02X}{g:02X}{b:02X}   RGB {r}, {g}, {b}"))
                .bold();
        });
        ui.text("Use Recolor on the marked item. Apply to this item only. Matching colors advance automatically.").small();
        if ui.button("Skip color").clicked() {
            self.0.remove(&id);
        }
    }
}
