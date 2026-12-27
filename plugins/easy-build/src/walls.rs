//! The SDK places wall items using the native cursor. Floor tiles cannot
//! represent the wall side or the pixel offset within a wall segment.
use plugins::prelude::*;
mod positions;
mod restore;
pub(crate) use positions::{Positions, Spot};
pub(crate) use restore::Restore;

pub fn place(code: &str, inventory: bool) -> String {
    let Some(class) = Furniture
        .class_named(code)
        .filter(|c| c.on_wall && !code.is_empty())
    else {
        return "Choose a wall item by name or class.".into();
    };
    if inventory {
        let Some(item) = Inventory
            .furni()
            .into_iter()
            .find(|f| f.class.on_wall && f.class.code == class.code)
        else {
            return "Open inventory and check the wall item.".into();
        };
        Inventory.place(item.id);
    } else if Inventory.is_lent(&class.code) {
        Inventory.place_lent(&class.code);
    } else {
        return "This item is unavailable from BC.".into();
    }
    "Click the wall to place the item.".into()
}
pub fn page(ui: &mut Ui, start: &mut usize, len: usize) -> usize {
    const SIZE: usize = 24;
    if *start >= len {
        *start = 0;
    }
    if len > SIZE {
        ui.row(|ui| {
            if *start > 0 && ui.button("Previous").clicked() {
                *start -= SIZE;
            }
            ui.text(format!("{} / {}", 1 + *start / SIZE, len.div_ceil(SIZE)))
                .small();
            if *start + SIZE < len && ui.button("Next").clicked() {
                *start += SIZE;
            }
        });
    }
    SIZE
}
