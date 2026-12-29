//! A choice made here only affects the current job.
use plugins::prelude::*;

pub enum Action {
    Wait,
    Retry,
    Skip,
}

pub fn reason(ui: &mut Ui, message: &str) {
    ui.text(message).color(Color::rgb(157, 35, 37));
}

pub struct ErrorCode {
    pub key: String,
    pub expanded: bool,
}

pub fn controls(
    ui: &mut Ui,
    error: Option<&str>,
    error_code: Option<&mut ErrorCode>,
    automatic: Option<&mut bool>,
    can_retry: bool,
    can_skip: bool,
) -> Action {
    if let Some(message) = error {
        reason(ui, message);
        if let Some(code) = error_code.filter(|code| !code.key.trim().is_empty()) {
            let toggle = if code.expanded {
                "Hide error code"
            } else {
                "Show error code"
            };
            if ui.link(toggle).clicked() {
                code.expanded = !code.expanded;
            }
            if code.expanded {
                ui.text(&code.key).small();
            }
        }
    }
    let enabled = automatic.is_some_and(|automatic| {
        (error.is_none() || can_skip)
            && ui
                .toggle("Always skip errors", automatic)
                .tip("WIRED setup and trigger failures always pause for review.")
                .changed()
            && *automatic
    });
    if error.is_none() {
        return Action::Wait;
    }
    let mut action = Action::Wait;
    ui.row(|ui| {
        if can_retry && ui.button("Retry").clicked() {
            action = Action::Retry;
        }
        if can_skip && (ui.button("Skip").clicked() || enabled) {
            action = Action::Skip;
        }
    });
    action
}

// A sent move or pickup can arrive late. Only renew the observation
// deadline, leaving the original request outstanding.
pub fn recheck(ui: &mut Ui, sent: bool, message: &str) -> Action {
    reason(ui, message);
    if sent {
        ui.text("A late reply is possible. Recheck never repeats the request.")
            .small();
    }
    let mut result = Action::Wait;
    ui.row(|ui| {
        if ui.button(if sent { "Recheck" } else { "Retry" }).clicked() {
            result = Action::Retry;
        } else if ui.button("Skip").clicked() {
            result = Action::Skip;
        }
    });
    result
}
