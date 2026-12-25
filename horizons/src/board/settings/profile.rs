use super::*;

impl Board {
    pub(in crate::board) fn load_profile_preferences(&mut self) {
        self.editors.note_editor = None;
        self.planner.replace_notes(Default::default());
        match self.db.load_period_notes() {
            Ok(notes) => self.planner.replace_notes(notes),
            Err(e) => {
                self.record_problem(crate::report::Operation::LoadData, Some(e.kind()));
                self.error = Some(format!("Could not load period notes: {e}"));
            }
        }
        self.calendar_expanded = self.db.preference("calendar_expanded").as_deref() != Some("off");
        self.guide = self.planner.items().is_empty()
            && self.planner.projects().is_empty()
            && self.db.preference("guide").is_none();
    }

    pub(in crate::board) fn ensure_valid_page(&mut self) {
        if let Page::Project(id) = self.page
            && !self
                .planner
                .projects()
                .iter()
                .any(|p| p.id == id && !p.archived && p.template.is_none())
        {
            self.page = Page::Horizons;
        }
    }
}
