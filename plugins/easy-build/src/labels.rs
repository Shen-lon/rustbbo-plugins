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
    let name = named(code);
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
