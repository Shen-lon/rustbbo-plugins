//! Translate class codes only at the UI boundary. Presets, filters and
//! placement matching always keep the exact class code.
use plugins::prelude::*;

pub fn name(f: &Furni) -> &str {
    if f.class.name.trim().is_empty() {
        &f.class.code
    } else {
        &f.class.name
    }
}

pub fn named(code: &str) -> String {
    FurniClass::named(code)
        .filter(|f| f.code.eq_ignore_ascii_case(code) && !f.name.trim().is_empty())
        .map_or_else(|| code.to_owned(), |f| f.name)
}

pub fn shortage(line: &str) -> String {
    if let Some((count, code)) = line.split_once(" × ")
        && count.parse::<usize>().is_ok()
        && !code.contains(' ')
    {
        format!("{count} × {}", named(code))
    } else if let Some((code, amount)) = line.split_once(" · ") {
        format!("{} · {amount}", named(code))
    } else {
        line.to_owned()
    }
}

pub fn describe(raw: &str, code: Option<&str>) -> String {
    let Some(code) = code.filter(|s| !s.is_empty() && raw.contains(s)) else {
        return raw.to_owned();
    };
    let name = if code.starts_with("wf_") {
        wired(code)
    } else {
        named(code)
    };
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '#');
    let mut result = String::new();
    let mut last = 0;
    for (at, _) in raw.match_indices(code) {
        let end = at + code.len();
        if !raw[..at].ends_with(part) && !raw[end..].starts_with(part) {
            result.push_str(&raw[last..at]);
            result.push_str(&name);
            last = end;
        }
    }
    result.push_str(&raw[last..]);
    result
}

// Rustbbo translates whole widgets automatically. Translate fragments here
// when a notice combines the problem, a variable type and a furniture name.
pub fn translated(text: &str) -> String {
    let result = Hotel.translate(text);
    if result.is_empty() {
        text.to_owned()
    } else {
        result
    }
}

pub fn variable_kind(code: &str) -> &'static str {
    match code {
        "wf_var_context" => "Context variable",
        "wf_var_room" => "Room variable",
        "wf_var_user" => "User variable",
        "wf_var_furni" => "Furniture variable",
        "wf_var_reference" => "Variable reference",
        _ => "Variable",
    }
}

pub fn wired(code: &str) -> String {
    let name = named(code);
    if name != code && !name.starts_with("wf_") {
        return name;
    }
    let label = match code {
        "wf_act_toggle_state" => "Toggle furniture state",
        "wf_trg_click_furni" => "Click furniture",
        "wf_cnd_var_val_match" => "Compare variable values",
        "wf_xtra_filter_users_by_var" => "Users with highest/lowest variable",
        "wf_xtra_text_output_variable" => "Variable placeholder",
        "wf_act_change_var_val" => "Change variable value",
        "wf_xtra_var_lvlup_system" => "Level up system",
        "wf_xtra_var_time_util" => "Time utilities",
        "wf_xtra_var_import" => "Import variable",
        _ if code.starts_with("wf_var_") => variable_kind(code),
        _ if code.starts_with("wf_cnd_") => "WIRED condition",
        _ if code.starts_with("wf_act_") => "WIRED effect",
        _ if code.starts_with("wf_slc_") => "WIRED selector",
        _ if code.starts_with("wf_trg_") => "WIRED trigger",
        _ => "WIRED add-on",
    };
    translated(label)
}
