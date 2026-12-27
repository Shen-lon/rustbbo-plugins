//! Selection-only height bands from a typed value or a single floor item.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Above,
    Only,
    Below,
}

#[derive(Default)]
pub(super) struct Height {
    pub(super) expanded: bool,
    low: Option<i32>,
    high: Option<i32>,
    only: Option<i32>,
    picking: Option<Edge>,
    input: String,
}

fn cm(z: f32) -> i32 {
    (z * 100.).round() as i32
}
fn label(z: i32) -> String {
    format!("{:.2}", z as f64 / 100.)
}

impl Height {
    pub(super) fn allows(&self, height: f32) -> bool {
        let z = cm(height);
        self.only.is_none_or(|v| z == v)
            && self.low.is_none_or(|v| z > v)
            && self.high.is_none_or(|v| z < v)
    }
    pub(super) fn stop(&mut self) -> bool {
        self.picking.take().is_some()
    }
    pub(super) fn picking(&self) -> bool {
        self.picking.is_some()
    }
    fn choose(&mut self, z: i32) {
        self.input = label(z);
        self.only = None;
        match self.picking.take().unwrap_or(Edge::Only) {
            Edge::Only => {
                self.low = None;
                self.high = None;
                self.only = Some(z);
            }
            Edge::Above => {
                if self.high.is_some_and(|v| v <= z) {
                    self.high = None;
                }
                self.low = Some(z);
            }
            Edge::Below => {
                if self.low.is_some_and(|v| v >= z) {
                    self.low = None;
                }
                self.high = Some(z);
            }
        }
    }
    fn summary(&self) -> String {
        match (self.only, self.low, self.high) {
            (Some(z), _, _) => format!("Only Z {}", label(z)),
            (_, Some(a), Some(b)) => format!("Above {} and below {}", label(a), label(b)),
            (_, Some(z), _) => format!("Above Z {}", label(z)),
            (_, _, Some(z)) => format!("Below Z {}", label(z)),
            _ => "All heights".into(),
        }
    }
}
impl Mover {
    pub(super) fn sample_height(&mut self, target: &Target, filter: &ClassFilter) {
        if let Target::Furni(f) = target
            && !f.id.on_wall
            && f.tile.is_some()
            && f.height.is_finite()
        {
            self.edit.height.choose(cm(f.height));
            self.refilter(filter);
        } else {
            self.message = "Pick a floor item to use its height.".into();
        }
    }
    pub(super) fn height_view(&mut self, ui: &mut Ui, filter: &ClassFilter) {
        let h = &mut self.edit.height;
        if !h.expanded {
            if ui.link("Filter by height").clicked() {
                h.expanded = true;
                if self.mode == Mode::Idle {
                    self.mode = Mode::Ready;
                }
            }
            return;
        }
        let mut reset = false;
        ui.row(|ui| {
            ui.text(h.summary()).bold();
            reset = ui.link("Reset height").clicked();
        });
        if reset {
            *h = Height::default();
            self.refilter(filter);
            return;
        }
        ui.row(|ui| {
            for (name, edge) in [
                ("Above", Edge::Above),
                ("Same height", Edge::Only),
                ("Below", Edge::Below),
            ] {
                if ui.button(name).clicked() {
                    self.classes.pick = None;
                    self.message.clear();
                    h.picking = (h.picking != Some(edge)).then_some(edge);
                }
            }
        });
        ui.text(match h.picking {
            Some(Edge::Above) => "Keep items above the height you enter or click.",
            Some(Edge::Only) => "Match the height you enter or click.",
            Some(Edge::Below) => "Keep items below the height you enter or click.",
            None => "Enter an exact height, or choose a filter and click a piece.",
        })
        .small();
        let mut apply = false;
        ui.row(|ui| {
            ui.input("Height", &mut h.input)
                .longest(9)
                .placeholder("0.00");
            apply = ui.button("Apply height").clicked();
        });
        if apply {
            let Some(z) = inputs::parse(&h.input, true, i32::MAX) else {
                self.message = "Enter a height with up to two decimals, such as 1.25.".into();
                return;
            };
            self.classes.pick = None;
            h.choose(z);
            self.refilter(filter);
        }
        if self.selected.is_empty() && self.candidates.keys().any(|id| !id.on_wall) {
            ui.text("No picks match. Reset the filters to see them again.")
                .small();
        }
    }
}
