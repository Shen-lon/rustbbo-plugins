//! Explain a WIRED rejection after restoring any temporary poses.
//! The localization key is for conflict handling and the optional error details.
use super::*;

pub(super) struct Rejection {
    pub key: String,
    parameters: Vec<(String, String)>,
}

impl Rejection {
    pub fn read(packet: &PacketIn) -> Self {
        let (key, parameters) = packet
            .read::<(String, Vec<(String, String)>)>()
            .unwrap_or_else(|| (packet.read::<String>().unwrap_or_default(), vec![]));
        Self { key, parameters }
    }

    fn detail(&self) -> String {
        let key = self.key.trim();
        let short = key.strip_prefix("wiredfurni.error.").unwrap_or(key);
        if !matches!(short, "" | "title")
            && let Some(text) = Hotel.text(key)
            && !text.trim().is_empty()
            && text.trim() != key
            && text.trim() != short
            && let Some(message) = fill(&text, &self.parameters)
            && !message.is_empty()
        {
            return message;
        }
        let fallback = match short {
            "invalid_furni_source_count" => {
                "Check the number of furniture sources in this WIRED box."
            }
            "invalid_user_source_count" => "Check the number of user sources in this WIRED box.",
            "placeholder.name_length" => "Use 1 to 40 characters for the placeholder name.",
            "placeholder.name_syntax" => {
                "Use only letters, numbers and underscores in the placeholder name."
            }
            "placeholder.delimiter_empty" => "Choose a separator for multiple values.",
            "placeholder.reserved" => "Choose a different placeholder name. This one is reserved.",
            "variables.name_length" => "Use 1 to 40 characters for the variable name.",
            "variables.name_syntax" => {
                "Use only letters, numbers and underscores in the variable name."
            }
            "variables.permanent_limit" => {
                "The room has reached its limit for permanent variables of this type."
            }
            "variables.permissions.1" => "Only the variable owner can make this change.",
            "variables.permissions.2" => {
                "Only the variable owner or room owner can make this change."
            }
            "variables.reference.already_exists" => {
                "This room already has a reference to that variable."
            }
            "variables.reference.valid" | "reference_not_found" => {
                "Check the variable reference in this room."
            }
            "invalid_delay" => "Choose a valid delay for this WIRED.",
            "too_much_text" => "Shorten the text in this WIRED.",
            "owner_only" => "Only the owner of this WIRED can change it.",
            _ if short.ends_with("missing_variable") => {
                "Choose an available variable for this WIRED."
            }
            "" | "title" => "Habbo did not say which setting failed. Open this WIRED to check it.",
            _ => {
                let setting = short.replace(['.', '_'], " ");
                return labels::translated(&format!(
                    "Habbo reported “{setting}”. Check this WIRED and retry."
                ));
            }
        };
        labels::translated(fallback)
    }
}

// Replace named parameters once, ignoring case as the client does. A value
// containing another placeholder is data, never a second template.
fn fill(template: &str, parameters: &[(String, String)]) -> Option<String> {
    let mut rest = template;
    let mut out = String::new();
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        if let Some((key, tail)) = after.split_once('%')
            && !key.is_empty()
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            let (_, value) = parameters
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))?;
            out.push_str(value);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    Some(
        out.replace("\\n", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

impl Recipe {
    // When several variables are involved we cannot tell which one the
    // hotel rejected. Never guess or display a numeric ID as its name.
    fn single_variable(&self, row: &Row) -> Option<&str> {
        let mut ids = row
            .variable_ids
            .iter()
            .filter(|id| save::requires_mapping(id))
            .map(|id| save::variable_parent(id));
        let id = ids.next()?;
        if ids.any(|other| other != id) {
            return None;
        }
        self.names.get(id).map(String::as_str)
    }
}

impl Run {
    pub(super) fn rejection_message(
        &self,
        p: &Preset,
        recipe: &Recipe,
        kind: Kind,
        i: usize,
        rejection: &Rejection,
    ) -> String {
        let (row, class) = recipe.row(p, kind, i);
        let dest = &p.furni[recipe.members[&row.wired_id]].location;
        let target: Tile = (self.origin.x + dest.x, self.origin.y + dest.y).into();
        let mut at = target;
        // Triggers can occupy separate parking tiles until all saves finish.
        if kind == Kind::Trigger
            && let Some(stage) = &self.staging
            && let Some(&id) = self.live.get(&row.wired_id)
            && let Ok(parked) = stage.slot(id)
        {
            at = parked;
        }
        let variable = if kind == Kind::Variable && class != "wf_var_reference" {
            Some(row.config.as_str())
        } else {
            recipe.single_variable(row)
        };
        let name = labels::wired(class);
        let mut label = labels::translated(&format!("{name} at ({}, {})", at.x, at.y));
        if at != target {
            label.push_str(&format!(" → ({}, {})", target.x, target.y));
        }
        let mut blank = false;
        if class == "wf_xtra_text_output_variable" {
            // The tab, when present, separates the name from a list delimiter.
            let name = row.config.split('\t').next().unwrap_or_default().trim();
            blank = name.is_empty();
            if !blank {
                label.push_str(&format!(" · ${name}"));
            }
        }
        if let Some(name) = variable.filter(|s| !s.trim().is_empty()) {
            label.push_str(&format!(" · ‘{name}’"));
        }
        let mut message = format!("{label}. {}", rejection.detail());
        if blank {
            message.push(' ');
            message.push_str(&labels::translated(
                "The preset has a blank placeholder name. Skip this save to set it up later.",
            ));
        }
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::testing::Client;

    #[test]
    fn hotel_parameters_are_named_and_never_recursive() {
        let pairs = vec![
            ("limit".into(), "20".into()),
            ("field".into(), "%limit%".into()),
        ];
        assert_eq!(
            fill("Use %FIELD% up to %limit% (100%).", &pairs).unwrap(),
            "Use %limit% up to 20 (100%)."
        );
        assert!(fill("Use %missing%.", &pairs).is_none());
    }

    #[test]
    fn no_description_never_invents_a_setting_or_shows_a_raw_key() {
        let mut c = Client::with(crate::EasyBuild::default());
        let empty = PacketIn::new(Incoming::WiredValidationError, vec![]);
        assert!(Rejection::read(&empty).detail().contains("did not say"));
        let key = "wiredfurni.error.label.invalid_settings";
        c.when(|| Hotel.text(key), Some(key.into()));
        let mut response = PacketIn::new(Incoming::WiredValidationError, vec![]);
        response.write(key);
        let message = Rejection::read(&response).detail();
        assert!(
            message.contains("label invalid settings") && !message.contains("wiredfurni.error."),
            "{message}"
        );
    }
}
