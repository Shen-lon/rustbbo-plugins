//! A construction tool produces ordinary layout data. No inventory, helpers,
//! room writes, or placement acknowledgements belong to this module.
use super::*;
use crate::preset::{Location, Place, Preset};

pub(super) fn eligible(item: &Furni) -> bool {
    let code = &item.class.code;
    item.tile.is_some()
        && !item.id.on_wall
        && !code.is_empty()
        && crate::preset::Kind::from_code(code).is_none()
        && placement::stack_size(code).is_none()
        && !code.starts_with("ads_")
}

pub(super) struct Draft {
    columns: String,
    rows: String,
    gap: String,
    rise: String,
    layout: Option<Vec<u8>>,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            columns: "4".into(),
            rows: "1".into(),
            gap: "0".into(),
            rise: "0.00".into(),
            layout: None,
        }
    }
}
struct Grid {
    columns: i32,
    rows: i32,
    dx: i32,
    dy: i32,
    rise: i32,
}
impl Draft {
    fn grid(&self, item: &Furni) -> Result<Grid, &'static str> {
        let number = |text: &str| {
            super::inputs::parse(text, false, 64)
                .filter(|n| *n > 0)
                .ok_or("Rows and columns must be between 1 and 64.")
        };
        let columns = number(&self.columns)?;
        let rows = number(&self.rows)?;
        let gap = super::inputs::parse(&self.gap, false, 63)
            .filter(|v| *v >= 0)
            .ok_or("Use a gap between 0 and 63 tiles.")?;
        let rise = super::inputs::parse(&self.rise, true, 8000)
            .filter(|v| *v >= 0)
            .ok_or("Enter a rise from 0 to 80, with up to two decimals.")?;
        if rise > 0 && placement::floor_first(&item.class.code) {
            return Err("This piece must go directly on the floor.");
        }
        let (w, h) = placement::dimensions(&item.class, item.direction);
        let (dx, dy) = (w + gap, h + gap);
        if w < 1
            || h < 1
            || dx * (columns - 1) + w > 64
            || dy * (rows - 1) + h > 64
            || rise * (columns - 1) > 8000
        {
            return Err("Keep the grid within 64 × 64 tiles and height 80.");
        }
        Ok(Grid {
            columns,
            rows,
            dx,
            dy,
            rise,
        })
    }
}
impl Grid {
    fn layout(
        &self,
        item: &Furni,
        color: Option<Color>,
        details: &crate::preset::Details,
    ) -> Preset {
        let mut p = Preset::default();
        let state = crate::details::live_state(item, details);
        for row in 0..self.rows {
            for col in 0..self.columns {
                let id = row * self.columns + col + 1;
                let location = Location {
                    x: col * self.dx,
                    y: row * self.dy,
                    z: (col * self.rise) as f32 / 100.,
                };
                p.furni.push(Place {
                    id,
                    location,
                    class_name: item.class.code.clone(),
                    name: format!("{}[{id}]", item.class.code),
                    rotation: item.direction as u8,
                    state: state.map(|value| value.to_string()),
                });
                if let Some(color) = color {
                    let [r, g, b] = crate::colors::channels(color).map(|v| v.to_string());
                    p.recolorables
                        .push(serde_json::json!({"furniId":id,"red":r,"green":g,"blue":b}));
                }
            }
        }
        p
    }
}
impl Mover {
    pub(crate) fn take_array(&mut self) -> Option<Vec<u8>> {
        self.edit.array.layout.take()
    }
    pub(super) fn array_controls(&mut self, ui: &mut Ui) {
        let Some(f) = self
            .selected
            .values()
            .next()
            .filter(|f| self.selected.len() == 1 && eligible(f))
        else {
            ui.text("Select one ordinary floor item.");
            return;
        };
        let d = &mut self.edit.array;
        ui.title("Row, grid or staircase");
        ui.text("Use one row for a line. Each column rises by the amount below.")
            .small();
        ui.grid(2, |ui| {
            ui.input("Columns", &mut d.columns).longest(2);
            ui.input("Rows", &mut d.rows).longest(2);
            ui.input("Gap in tiles", &mut d.gap).longest(2);
            ui.input("Rise per column", &mut d.rise).longest(5);
        });
        match d.grid(f) {
            Err(why) => {
                ui.text(why).small();
            }
            Ok(grid) => {
                ui.text(format!(
                    "{} new items · the sample stays in place",
                    grid.columns * grid.rows
                ))
                .bold();
                if ui.button("Preview grid").clicked() {
                    let Some(current) = f.now().filter(|now| same_except_state(f, now)) else {
                        self.message = "The sample changed. Select it again.".into();
                        return;
                    };
                    let layout = grid.layout(&current, current.color(), &self.details);
                    match serde_json::to_vec(&layout) {
                        Ok(data) => d.layout = Some(data),
                        Err(why) => self.message = why.to_string(),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_rotated_stairs_are_an_ordinary_paste_plan() {
        let mut f = Furni {
            tile: Some((4, 2).into()),
            direction: Direction::East,
            ..Default::default()
        };
        f.class.code = "stool".into();
        f.class.width = 2;
        f.class.length = 1;
        let mut d = Draft {
            columns: "3".into(),
            rows: "2".into(),
            rise: "0.25".into(),
            ..Default::default()
        };
        let grid = d.grid(&f).unwrap();
        let p = grid.layout(&f, None, &Default::default());
        assert_eq!(p.furni.len(), 6);
        let protected =
            crate::preset::Details::from([(f.id.number, crate::details::Detail::default())]);
        assert!(
            grid.layout(&f, None, &protected)
                .furni
                .iter()
                .all(|item| item.state.is_none())
        );
        f.state = -1;
        assert!(
            grid.layout(&f, None, &Default::default())
                .furni
                .iter()
                .all(|item| item.state.is_none())
        );
        let at = &p.furni[5].location;
        assert_eq!((at.x, at.y, at.z), (2, 2, 0.5));
        assert_eq!(p.furni[5].rotation, 2);
        crate::plan::build(&p).unwrap();
        d.columns = "20".into();
        d.rows = "20".into();
        let large = d.grid(&f).unwrap().layout(&f, None, &Default::default());
        assert_eq!(large.furni.len(), 400);
        crate::plan::build(&large).unwrap();
        d.columns = "64".into();
        d.rows = "64".into();
        assert!(d.grid(&f).is_err());
    }
}
