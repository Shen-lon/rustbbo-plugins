//! One persistent filter for Copy and Move. Paste always reads the full save.
use plugins::prelude::*;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct ClassFilter {
    pub include: String,
    pub exclude: String,
    pub for_move: bool,
    pub for_copy: bool,
    pub exclude_walls: bool,
}

impl Default for ClassFilter {
    fn default() -> Self {
        Self {
            include: String::new(),
            exclude: String::new(),
            for_move: true,
            for_copy: true,
            exclude_walls: false,
        }
    }
}

pub(crate) fn names(input: &str) -> impl Iterator<Item = &str> {
    input
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
}

fn matches(patterns: &[&str], code: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| match pattern.strip_suffix('*') {
            Some(prefix) => code
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix)),
            None => pattern.eq_ignore_ascii_case(code),
        })
}

impl ClassFilter {
    pub fn active(&self) -> bool {
        names(&self.include).next().is_some() || names(&self.exclude).next().is_some()
    }

    // Split the lists once per selection, even for large rooms.
    pub fn matcher(&self, enabled: bool) -> impl Fn(&str) -> bool + '_ {
        let include: Vec<_> = names(&self.include).collect();
        let exclude: Vec<_> = names(&self.exclude).collect();
        move |code| {
            !enabled
                || ((include.is_empty() || matches(&include, code)) && !matches(&exclude, code))
        }
    }

    pub fn inputs(&mut self, ui: &mut Ui) -> bool {
        let changed = ui
            .input("Include only", &mut self.include)
            .placeholder("All classes")
            .longest(500)
            .changed();
        ui.input("Exclude", &mut self.exclude)
            .placeholder("None")
            .longest(500)
            .changed()
            || changed
    }

    pub fn clear(&mut self) {
        self.include.clear();
        self.exclude.clear();
    }

    pub fn add_from(&mut self, target: &Target, include: bool) -> Option<bool> {
        let f = target
            .furni()
            .filter(|f| (f.id.on_wall || f.tile.is_some()) && !f.class.code.is_empty())?;
        let list = if include {
            &mut self.include
        } else {
            &mut self.exclude
        };
        if names(list).any(|s| s.eq_ignore_ascii_case(&f.class.code)) {
            return Some(false);
        }
        if !list.trim().is_empty() {
            list.push_str(", ");
        }
        list.push_str(&f.class.code);
        Some(true)
    }

    pub fn picker(&mut self, ui: &mut Ui, pick: &mut Option<bool>) -> bool {
        let mut changed = false;
        ui.grid(2, |ui| {
            for (include, label) in [(true, "Pick to include"), (false, "Pick to exclude")] {
                ui.id(include, |ui| {
                    ui.column(|ui| {
                        let picking = *pick == Some(include);
                        if ui
                            .button(if picking { "Stop picking" } else { label })
                            .clicked()
                        {
                            *pick = (!picking).then_some(include);
                        }
                        let list = if include {
                            &mut self.include
                        } else {
                            &mut self.exclude
                        };
                        changed |= icons(ui, list);
                    })
                });
            }
        });

        changed
    }

    // Scope toggles on the other tab should not disturb the current selection.
    pub fn settings(&mut self, ui: &mut Ui, state: &mut SettingsPicker, copying: bool) -> bool {
        ui.title("Classname filter");
        let was_active = (if copying {
            self.for_copy
        } else {
            self.for_move
        }) && self.active();
        ui.row(|ui| {
            ui.text("Apply to").bold();
            ui.toggle("Move / Pick up", &mut self.for_move);
            ui.toggle("Save", &mut self.for_copy);
        });
        let mut changed = if state.editing {
            self.inputs(ui)
        } else {
            self.picker(ui, &mut state.pick)
        };
        if let Some(include) = state.pick {
            state.last_seen = Some(Clock.open_for());
            ui.text(if include {
                "Click room items to include their classes."
            } else {
                "Click room items to exclude their classes."
            })
            .bold();
        }
        ui.row(|ui| {
            if ui
                .link(if state.editing {
                    "Show icons"
                } else {
                    "Edit names"
                })
                .clicked()
            {
                state.editing = !state.editing;
                state.pick = None;
            }
            if self.active() && ui.link("Clear filters").clicked() {
                self.clear();
                state.pick = None;
                changed = true;
            }
        });
        if !self.for_copy && !self.for_move {
            ui.text("Filter paused. Choose where to apply the filter.")
                .bold();
        }
        ui.text("An empty include list allows all classes. Exclude wins.")
            .small();
        ui.text("Separate classnames with commas. For WIRED except triggers, include wf_* and exclude wf_trg_*.").small();
        let now_active = (if copying {
            self.for_copy
        } else {
            self.for_move
        }) && self.active();
        was_active != now_active || (changed && now_active)
    }
}

#[derive(Default)]
pub(crate) struct SettingsPicker {
    pub pick: Option<bool>,
    editing: bool,
    last_seen: Option<Duration>,
}

impl SettingsPicker {
    pub fn expires_at(&self) -> Option<Duration> {
        self.pick?;
        Some(self.last_seen.unwrap_or_default() + Duration::from_secs(2))
    }
    pub fn expire(&mut self) {
        if self.pick.is_some()
            && self
                .last_seen
                .is_none_or(|t| Clock.open_for().saturating_sub(t) > Duration::from_secs(2))
        {
            self.pick = None;
        }
    }
}

// Class codes, including the *N colour suffix, are what Rustbbo uses to
// render the same miniatures as its furniture list. A prefix has no icon.
fn icons(ui: &mut Ui, input: &mut String) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let codes: Vec<_> = names(input)
        .filter(|s| seen.insert(s.to_ascii_lowercase()))
        .collect();
    if codes.is_empty() {
        return false;
    }
    let mut remove = None;
    let mut draw = |ui: &mut Ui| {
        ui.row(|ui| {
            for &code in &codes {
                let clicked = ui.id(code, |ui| {
                    let tip = format!("{code} - Click to remove");
                    if code.ends_with('*') {
                        ui.link(code).tip(tip).clicked()
                    } else {
                        ui.furni_icon(code.to_ascii_lowercase()).tip(tip).clicked()
                    }
                });
                if clicked {
                    remove = Some(code);
                }
            }
        });
    };
    if codes.len() > 6 {
        ui.list(90, draw);
    } else {
        draw(ui);
    }
    if let Some(remove) = remove {
        *input = codes
            .iter()
            .copied()
            .filter(|code| !code.eq_ignore_ascii_case(remove))
            .collect::<Vec<_>>()
            .join(", ");
        return true;
    }
    false
}
