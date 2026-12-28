//! The native radio group can have no checked value. Only a user pick
//! arms the tool. A second press releases the pointer without clearing picks.
use super::*;
use std::borrow::Cow;

impl Mode {
    pub(super) fn picker(self) -> Self {
        match self {
            Self::Items | Self::Type | Self::Stack => self,
            Self::Area(_) | Self::AreaReady => Self::Area(None),
            _ => Self::Ready,
        }
    }
}

impl plugins::ui::Choice for Mode {
    const OPTIONS: &'static [Self] = &[Self::Items, Self::Type, Self::Stack, Self::Area(None)];

    fn label(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Items => "Items",
            Self::Type => "By type",
            Self::Stack => "Stack",
            Self::Area(_) | Self::AreaReady => "Area",
            _ => "Off",
        })
    }
}

impl Mover {
    fn hint(&self) -> (&'static str, &'static str) {
        if self.edit.height.picking() {
            return (
                "Sample height",
                "Click a piece to sample its height. Escape cancels.",
            );
        }
        if let Some(include) = self.classes.pick {
            return (
                "Sample class",
                if include {
                    "Click an item to include its type."
                } else {
                    "Click an item to exclude its type."
                },
            );
        }
        match self.mode {
            Mode::Type => (
                "By type",
                "Click a piece to select its type throughout the room.",
            ),
            Mode::Stack => ("Stack", "Click a tile to select the entire stack."),
            Mode::Area(None) => ("Area", "Click the first corner of the area."),
            Mode::Area(Some(_)) => ("Area", "Now click the opposite corner."),
            Mode::AreaReady => (
                "Area ready",
                "Click furniture to start another area, or a floor tile to preview the move.",
            ),
            Mode::Items if self.tool == Tool::Move && !self.selected.is_empty() => (
                "Items",
                "Pick more items or click a floor tile to preview the move.",
            ),
            Mode::Items => (
                "Items",
                "Click furniture to add or remove it from the group.",
            ),
            _ if !self.selected.is_empty() || !self.edit.walls.is_empty() => (
                "Picking off",
                "Your selection is still here. Room clicks work normally.",
            ),
            _ if self.tool == Tool::Pick => (
                "Picking off",
                "Choose a mode to select furniture. Review it before pickup.",
            ),
            _ => (
                "Picking off",
                "Room clicks work normally. Choose a mode to start picking.",
            ),
        }
    }

    pub(super) fn picker(&mut self, ui: &mut Ui) -> Option<SaveChoice> {
        let mut choice = None;
        ui.grid(2, |ui| {
            let current = self.mode.picker();
            let mut mode = current;
            if ui
                .radio("Multi-select", &mut mode)
                .tip("Click the selected mode again to stop picking.")
                .changed()
            {
                self.edit.height.stop();
                self.classes.pick = None;
                self.mode = if mode == current { Mode::Ready } else { mode };
                self.message.clear();
            }
            ui.column(|ui| {
                let (title, hint) = self.hint();
                ui.title(title);
                ui.text(hint).small();
                if self.tools_expanded
                    && self.mode.picker() != Mode::Ready
                    && !self.edit.height.picking()
                    && !self.picking_class()
                {
                    ui.text(format!(
                        "Click {} again to stop picking.",
                        plugins::ui::Choice::label(self.mode.picker())
                    ))
                    .small();
                }
                if ui
                    .link(if self.tools_expanded {
                        "Compact view"
                    } else {
                        "Expand tools"
                    })
                    .clicked()
                {
                    self.tools_expanded = !self.tools_expanded;
                    self.edit.height.stop();
                    self.classes.pick = None;
                }
                if self.tool == super::Tool::Move
                    && self.mode == Mode::Ready
                    && self.candidates.is_empty()
                    && self.edit.walls.is_empty()
                    && ui.link("Quick move").clicked()
                {
                    self.quick(super::Quick::Item);
                }
                if self.copying()
                    && ui
                        .button("Save whole room")
                        .tip("Save all matching furniture in the room")
                        .clicked()
                {
                    choice = Some(SaveChoice::Room);
                }
            });
        });
        choice
    }
}
