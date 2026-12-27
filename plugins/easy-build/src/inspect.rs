use plugins::prelude::*;
pub(crate) fn available(key: &str) -> bool {
    Wired.can_edit()
        && Wired
            .variables()
            .iter()
            .any(|v| v.holder == Holder::Furni && v.name == key && v.has_value)
}
