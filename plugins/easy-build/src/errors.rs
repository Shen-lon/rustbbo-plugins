//! A choice made here only affects the current job.
use plugins::prelude::*;

pub enum Action {
    Wait,
    Retry,
    Skip,
}

pub fn notice(message: &str) -> String {
    if message.contains("invalid_furni_source_count") {
        return "Check the number of furniture sources in this WIRED box.".into();
    }
    if message.contains("wiredfurni.error.") {
        return "The hotel rejected these WIRED settings. Check the box and try again.".into();
    }
    message.to_owned()
}

pub fn reason(ui: &mut Ui, message: &str) {
    let color = Color::rgb(157, 35, 37);
    if let Some((context, _)) = message.split_once("invalid_furni_source_count") {
        if !context.is_empty() {
            ui.text(context.trim_end()).small();
        }
        ui.text("Check the number of furniture sources in this WIRED box.")
            .color(color);
        ui.text(&message[context.len()..]).small();
    } else if let Some((context, detail)) = message.split_once("wiredfurni.error.") {
        if !context.is_empty() {
            ui.text(context.trim_end()).small();
        }
        ui.text("The hotel rejected these WIRED settings. Check the box and try again.")
            .color(color);
        ui.text(detail.replace(['_', '.'], " "))
            .small()
            .tip(message);
    } else {
        ui.text(message).color(color);
    }
}

pub fn controls(
    ui: &mut Ui,
    error: Option<&str>,
    automatic: Option<&mut bool>,
    can_retry: bool,
    can_skip: bool,
) -> Action {
    if let Some(message) = error {
        reason(ui, message);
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
