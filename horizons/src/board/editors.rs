use super::*;

// The document, compact inspector and property panel can coexist. Keep the
// input entities alive while a property panel covers the compact editor.
#[derive(Default)]
pub(super) struct Editors {
    pub(super) panel: Option<Panel>,
    pub(super) inspector: Option<Panel>,
    pub(super) full: Option<(i64, details::Editor)>,
    pub(super) picker: Option<NaiveDate>,
    pub(super) typing_deadline: bool,
    pub(super) note_editor: Option<(Placement, Entity<InputState>)>,
}

impl Editors {
    pub(super) fn open(&mut self, panel: Panel) {
        if let Some((_, d)) = &mut self.full {
            d.refresh_title = true;
        }
        if let Some(Panel::Inspect(id, Some(_))) = &self.panel
            && matches!(&panel, Panel::When(target,_) | Panel::Boards(Some(target))
                | Panel::Field(Field::Deadline(target), _) if target == id)
        {
            self.inspector = self.panel.take();
        }
        self.picker = None;
        self.typing_deadline = false;
        self.panel = Some(panel);
    }

    pub(super) fn restore_inspector(&mut self) -> bool {
        if let Some(Panel::Inspect(id, _)) = &self.inspector
            && (self.panel.is_none()
                || matches!(&self.panel, Some(Panel::Inspect(next, None)) if next == id))
        {
            self.panel = self.inspector.take();
            return true;
        }
        false
    }

    pub(super) fn close_tasks(&mut self) {
        self.full = None;
        self.inspector = None;
        self.panel = None;
    }

    pub(super) fn blocks_external_writes(&self) -> bool {
        !matches!(
            self.panel,
            None | Some(
                Panel::Pages
                    | Panel::Earlier(_)
                    | Panel::List(_)
                    | Panel::Browse(_)
                    | Panel::Search(None, _)
                    | Panel::Boards(None)
                    | Panel::Menu(_)
                    | Panel::BoardMenu(_)
                    | Panel::ColumnMenu(..)
            )
        ) || self.inspector.is_some()
            || self.full.is_some()
            || self.note_editor.is_some()
    }
}
