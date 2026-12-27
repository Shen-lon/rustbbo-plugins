use super::*;

impl EasyBuild {
    pub(super) fn preview_last(&mut self) -> Result<(), String> {
        if self.latest.is_empty() {
            return Err("Copy a tile or area first.".into());
        }
        self.library.requested = None;
        self.next_tab = Some("Paste");
        let name = if self.last.is_empty() {
            "Last copy"
        } else {
            &self.last
        };
        self.start_paste((name.to_owned(), self.latest.clone()))
    }
}
