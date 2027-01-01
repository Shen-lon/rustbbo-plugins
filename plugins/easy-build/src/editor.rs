//! Keep navigation separate from operations. Display labels never identify jobs.
use super::*;

#[view("navigation.html")]
struct Navigation;

const SECTIONS: [&str; 3] = ["Presets", "Build tools", wired_tools::TAB];

fn section(route: &str) -> usize {
    match route {
        "Copy" | "Paste" => 0,
        wired_tools::TAB => 2,
        _ => 1,
    }
}

impl Navigation {
    fn choose(&mut self, current: &'static str) -> &'static str {
        let pages = [
            ("Copy", &mut self.nav_save, &mut self.on_save),
            ("Paste", &mut self.nav_library, &mut self.on_library),
            ("Move", &mut self.nav_move, &mut self.on_move),
            ("Pick", &mut self.nav_pickup, &mut self.on_pickup),
            ("Replace", &mut self.nav_replace, &mut self.on_replace),
            (building::TAB, &mut self.nav_placing, &mut self.on_placing),
        ];
        let mut route = current;
        for (id, button, face) in pages {
            let visible = section(id) == section(current);
            button.show(visible);
            face.show(id == current);
            if visible && (button.clicked() || face.clicked()) {
                route = id;
            }
        }
        route
    }
}

impl EasyBuild {
    // Both the single-sample room click and the explicit Preview button
    // must start the job in the input handler, before the next redraw.
    pub(super) fn preview_replacement(&mut self) {
        if let Some(mut job) = self.mover.take_replacement() {
            let bytes = std::mem::take(&mut job.bytes);
            if let Err(why) = self.start_layout(
                ("Replacement".into(), bytes),
                LayoutSource::Replace(Box::new(job)),
            ) {
                self.notice(why);
            }
        }
    }

    pub(super) fn editor(&mut self, ui: &mut Ui) {
        let requested = self
            .next_tab
            .take()
            .or_else(|| self.active_tab.is_none().then_some("Move"));
        if let Some(route) = requested {
            ui.open_tab(SECTIONS[section(route)]);
        }
        for (index, label) in SECTIONS.into_iter().enumerate() {
            ui.tab(label, |ui| {
                // A programmatic switch can draw the old section first. Keep
                // that page from cancelling the incoming preview or selection.
                if requested.is_some_and(|id| section(id) != index) {
                    return;
                }
                let route = if label == wired_tools::TAB {
                    wired_tools::TAB
                } else {
                    let current = requested
                        .or(self.last_pages[index])
                        .unwrap_or(["Copy", "Move"][index]);
                    ui.view(|nav: &mut Navigation| nav.choose(current))
                };
                self.last_pages[index] = Some(route);
                self.select_tab(route);
                ui.id(route, |ui| match route {
                    "Move" | "Pick" => self.selection_view(ui),
                    "Copy" => self.copy_view(ui),
                    "Paste" => self.paste_view(ui),
                    "Replace" => self.replacement_view(ui),
                    building::TAB => self.tool.view(ui),
                    wired_tools::TAB => self.wired_view(ui),
                    _ => unreachable!(),
                });
                if !self.layout_running() && !self.mover.running() && ui.link("Settings").clicked()
                {
                    self.mover.dismiss_pickup();
                    self.held_nudge = None;
                    if let Some(job) = &mut self.importing {
                        job.release_handle();
                    }
                    self.tool.disarm();
                    self.changing_settings = true;
                    self.advanced = false;
                }
            });
        }
    }

    fn selection_view(&mut self, ui: &mut Ui) {
        self.mover.set_style(self.ghost_style);
        self.mover.automatic = self.stacking == supply::AUTO;
        self.mover.configure(
            supply::Options::from_settings(&self.source, &self.stacking, &self.stack_size),
            &self.stack_size,
        );
        self.mover.view(ui, &mut self.class_filter, &self.positions);
        if let Some(layout) = self.mover.take_array() {
            match self.start_layout(("Array".into(), layout), LayoutSource::Generated) {
                Ok(()) => self.next_tab = Some("Paste"),
                Err(why) => self.notice(why),
            }
        } else if self.mover.take_duplicate()
            && let Err(why) = self.duplicate()
        {
            self.notice(why);
        }
    }

    fn replacement_view(&mut self, ui: &mut Ui) {
        if self.replacement_preview() {
            self.mover.keep_alive();
            self.paste_view(ui);
            return;
        }
        ui.text(format!("Source · {}", self.source)).small();
        self.mover.replace_view(ui);
        self.preview_replacement();
    }
}
