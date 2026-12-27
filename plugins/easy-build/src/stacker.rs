//! Shared stack tile recovery and ownership checks for Move and Paste.
use crate::{placement, supply};
use plugins::prelude::*;

mod adaptive;
pub(crate) use adaptive::{Kit, Target as Landing, sizes};

pub enum Action {
    Wait,
    Abort,
    Done(&'static str),
}

// Done only searches the live room. Never retry a drop on an uncertain reply.
pub fn recovery(ui: &mut Ui, size: &mut String, message: &mut String, auto: bool) -> Action {
    ui.title(if auto {
        "Couldn't drop a stack tile"
    } else {
        "Choose a stack tile"
    });
    ui.text(format!(
        "Place a {size} stack tile outside the work area, then click Done."
    ));
    let before = size.clone();
    ui.pick_text(
        "Stack tile size",
        size,
        &supply::SIZES.map(|(label, _)| label.to_string()),
    );
    if before != *size {
        message.clear();
    }
    if !message.is_empty() {
        ui.text(&*message).color(Color::rgb(161, 43, 35));
    }
    let mut action = Action::Wait;
    ui.row(|ui| {
        if ui.button("Abort").clicked() {
            action = Action::Abort;
        }
        if ui.button("Done").clicked() {
            action = Action::Done(supply::stack_code(size));
        }
    });
    action
}

/// Filter first so looking for a single manual tile never sorts an entire room.
/// A temporary floorplan pad has priority on Paste. Move uses stable ID order.
pub fn candidates(code: &str, preferred: impl Fn(&Furni) -> bool) -> impl Iterator<Item = Furni> {
    let mut tiles = Furniture.all();
    tiles.retain(|f| f.class.code == code && !f.id.on_wall);
    tiles.sort_unstable_by_key(|f| (!preferred(f), f.id));
    tiles.into_iter()
}

pub fn pick_up(spare: &Furni) -> Option<(FurniId, Duration)> {
    let current = Furniture.with_id(spare.id)?;
    if current.id != spare.id
        || current.class.code != spare.class.code
        || current.owner_id != spare.owner_id
        || !placement::is_helper(&current)
    {
        return None;
    }
    Furniture.pick_up(spare.id);
    Some((spare.id, Clock.open_for() + Duration::from_secs(8)))
}
