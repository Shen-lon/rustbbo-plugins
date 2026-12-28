//! Draw all controls relative to one tile. Native tile-to-tile lines
//! follow the live stack at each end, even when the preview is in mid-air.
use super::{Mode, Mover};
use plugins::prelude::*;

pub(crate) struct Axes {
    at: Tile,
    height: f32,
    arms: Vec<(usize, Tile)>,
}

// The pointer reports the floor under a sprite. In isometric projection a
// rise of one unit has the same screen displacement as (-1,-1) on the floor.
pub(crate) fn floor_point(t: Tile) -> Tile {
    let z = Room.floor_height(t).unwrap_or_default().round() as i32;
    (t.x - z, t.y - z).into()
}

// The three handles use the same projected pointer motion for every preview.
pub(crate) fn distance(axis: usize, start: Tile, point: Tile) -> i32 {
    let (dx, dy) = (point.x - start.x, point.y - start.y);
    match axis {
        0 => dx,
        1 => dy,
        _ => -50 * (dx + dy),
    }
}

impl Mover {
    fn axes(&self) -> Option<Axes> {
        let start = self.pivot()?;
        let at = self.offset.to(start);
        // Use the preview's landing height, or the base of the selected
        // stack before it has moved. Neighbouring stacks never set the slope.
        let height = self
            .plan
            .moves
            .iter()
            .filter(|s| s.tile == at)
            .map(|s| s.height)
            .min_by(f32::total_cmp)
            .or_else(|| {
                self.selected
                    .values()
                    .filter(|f| f.tile == Some(start))
                    .map(|f| f.height)
                    .min_by(f32::total_cmp)
            })?;
        Some(Axes::new(at, height, self.offset.stack))
    }

    pub(super) fn grab_axis(&mut self, tile: Tile) -> bool {
        let point = floor_point(tile);
        let Some(i) = self.axes().and_then(|axes| axes.hit(point)) else {
            return false;
        };
        self.mouse_tip_until = None;
        self.edits = Default::default();
        self.mode = Mode::Axis(i, point, self.offset);
        self.message.clear();
        true
    }

    pub(super) fn draw_axes(&self, over: &mut Overlay, tip: u8) {
        let active = match self.mode {
            Mode::Axis(i, ..) => Some(i),
            _ => None,
        };
        if let Some(axes) = self.axes() {
            let bottom = axes.draw(over, active);
            if tip > 0 {
                over.tile(axes.at)
                    .text("Click an axis or a floor tile to preview the move.")
                    .background(super::view::INK)
                    .moved(0, bottom + 44)
                    .opacity(tip);
            }
        }
    }
}

impl Axes {
    pub(crate) fn new(at: Tile, height: f32, stack: bool) -> Self {
        let lift = (height - Room.floor_height(at).unwrap_or_default()).round() as i32;
        let mut arms = Vec::with_capacity(3);
        // Even at maximum zoom the three arms fit within 100 overlay marks.
        let reach = if Camera.zoom() == Zoom::Sixteen { 1 } else { 2 };
        for (i, (dx, dy)) in [(1, 0), (0, 1), (-1, -1)].into_iter().enumerate() {
            if i == 2 && !stack {
                break;
            }
            // Near a wall prefer the direction with a clickable floor behind
            // the button. Keep the axes visible even above the room boundary.
            let n = [reach, -reach, 1, -1]
                .into_iter()
                .find(|n| {
                    Room.floor_height((at.x + dx * n - lift, at.y + dy * n - lift))
                        .is_some()
                })
                .unwrap_or(reach);
            arms.push((
                i,
                Tile {
                    x: dx * n,
                    y: dy * n,
                },
            ));
        }
        Self { at, height, arms }
    }

    pub(crate) fn hit(&self, point: Tile) -> Option<usize> {
        // A fractional elevation can put a button on a seam between tiles.
        self.arms.iter().find_map(|&(i, d)| {
            let dx = (self.at.x + d.x - point.x) as f32 - self.height;
            let dy = (self.at.y + d.y - point.y) as f32 - self.height;
            (dx.abs() <= 0.6 && dy.abs() <= 0.6).then_some(i)
        })
    }

    // Return the lowest button centre so a hint can sit below the controls,
    // including when a wall or a mirrored camera reverses an arm.
    pub(crate) fn draw(&self, over: &mut Overlay, active: Option<usize>) -> i32 {
        let unit = crate::markers::pixel_unit();
        let top = Room.height(self.at).unwrap_or_default();
        let base = ((top - self.height) * unit as f32).round() as i32;
        let mut bottom = base;
        for &(i, delta) in &self.arms {
            let right = (delta.x - delta.y) * unit;
            let down = (delta.x + delta.y) * unit / 2;
            bottom = bottom.max(base + down);
            let opacity = if active.is_some_and(|id| id != i) {
                55
            } else {
                100
            };
            let pressed = active == Some(i);
            let button = match (i, pressed) {
                (0, false) => image!("key-x.png"),
                (0, true) => image!("key-x-down.png"),
                (1, false) => image!("key-y.png"),
                (1, true) => image!("key-y-down.png"),
                (_, false) => image!("key-z.png"),
                (_, true) => image!("key-z-down.png"),
            };
            // Overlay images are bottom-centred with a four-pixel gap.
            // A strip spans 16 pixels along the major axis at every zoom.
            let (strip, centre) = match i {
                0 => (image!("axis-x.png"), 11),
                1 => (image!("axis-y.png"), 11),
                _ => (image!("axis-z.png"), 12),
            };
            let parts = right.abs().max(down.abs()) / 16;
            for k in 0..parts {
                let x = right * (2 * k + 1) / (2 * parts);
                let y = down * (2 * k + 1) / (2 * parts);
                over.tile(self.at)
                    .image(strip.clone())
                    .moved(x, base + y + centre)
                    .opacity(opacity);
            }
            over.tile(self.at)
                .image(button)
                .moved(right, base + down + 18)
                .opacity(opacity);
        }
        over.tile(self.at)
            .image(image!("axis-hub.png"))
            .moved(0, base + 10);
        bottom
    }
}
