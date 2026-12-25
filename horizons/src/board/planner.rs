//! The saved planner as this window shows it, with its Undo history.
//!
//! The fields are private, so the window can only change them by applying what
//! the database has saved. Nothing here writes to the database.
use crate::application::{
    Commands, Committed, PreparedCommand,
    document::{DocumentSave, DocumentSession},
};
use crate::domain::{Item, Placement, Project};
use bearing_core::{Workspace, WorkspaceError, sync::Received};
use chrono::NaiveDateTime;
use std::collections::HashMap;

mod questions;
pub(super) use questions::year_months;

pub(super) type PeriodNotes = HashMap<Placement, String>;

pub(super) struct Planner {
    items: Vec<Item>,
    projects: Vec<Project>,
    period_notes: PeriodNotes,
    commands: Commands,
}

impl Planner {
    pub(super) fn new(items: Vec<Item>, projects: Vec<Project>) -> Self {
        Self {
            items,
            projects,
            period_notes: Default::default(),
            commands: Default::default(),
        }
    }

    /// Every task outside Trash, in the order they are kept.
    pub(super) fn items(&self) -> &[Item] {
        &self.items
    }

    /// Every board, with archived boards and templates.
    pub(super) fn projects(&self) -> &[Project] {
        &self.projects
    }

    /// A task, unless it is in Trash.
    pub(super) fn item(&self, id: i64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// A board, even an archived one or a template.
    pub(super) fn project(&self, id: i64) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    /// The note of a week or month, given by its first day.
    pub(super) fn note(&self, period: &Placement) -> Option<&str> {
        self.period_notes.get(period).map(String::as_str)
    }
}

/// Tests can show a planner that was never saved.
#[cfg(test)]
impl Planner {
    #[cfg(all(target_os = "macos", feature = "preview"))]
    pub(super) fn items_mut(&mut self) -> &mut Vec<Item> {
        &mut self.items
    }

    /// Quick Capture tests also run on Windows.
    #[cfg(any(windows_menu, all(target_os = "macos", feature = "preview")))]
    pub(super) fn projects_mut(&mut self) -> &mut Vec<Project> {
        &mut self.projects
    }
}

/// Undo
impl Planner {
    pub(super) fn can_undo(&self) -> bool {
        self.commands.can_undo()
    }

    pub(super) fn undo(&self) -> Option<PreparedCommand> {
        self.commands.undo()
    }

    pub(super) fn undo_count(&self, count: usize) -> Option<PreparedCommand> {
        self.commands.undo_count(count)
    }

    /// What each entry did, newest first.
    pub(super) fn labels(&self) -> impl ExactSizeIterator<Item = &str> {
        self.commands.labels()
    }

    /// Labels with the time of each change, newest first.
    pub(super) fn timed_labels(&self) -> impl ExactSizeIterator<Item = (&str, NaiveDateTime)> {
        self.commands.timed_labels()
    }
}

/// Showing what was saved
impl Planner {
    /// Show a saved change or Undo, with the text it gave to any period notes.
    pub(super) fn saved(
        &mut self,
        committed: Committed,
        notes: impl IntoIterator<Item = (Placement, String)>,
        at: NaiveDateTime,
    ) {
        self.commands
            .apply_at(committed, at, &mut self.items, &mut self.projects);
        for (period, text) in notes {
            if text.is_empty() {
                self.period_notes.remove(&period);
            } else {
                self.period_notes.insert(period, text);
            }
        }
    }

    /// Show an autosaved document, or report why it was not saved.
    pub(super) fn document_saved(
        &mut self,
        db: &Workspace,
        session: &mut DocumentSession,
        save: &DocumentSave,
        at: NaiveDateTime,
    ) -> Result<(), WorkspaceError> {
        db.finish_document(session, save, &mut self.commands, &mut self.items, at)
    }

    /// Show tasks and boards read again. Period notes and Undo stay: a write
    /// from the command line leaves notes alone, and the caller decides on Undo.
    pub(super) fn replace(&mut self, items: Vec<Item>, projects: Vec<Project>) {
        self.items = items;
        self.projects = projects;
    }

    pub(super) fn replace_notes(&mut self, notes: PeriodNotes) {
        self.period_notes = notes;
    }

    /// Drop only the Undo entries that a sync made unsafe.
    pub(super) fn forget(&mut self, received: &Received) {
        self.commands.forget(received);
    }

    pub(super) fn clear_history(&mut self) {
        self.commands.clear_history();
    }

    /// Show nothing, until the profile is read again.
    pub(super) fn clear(&mut self) {
        *self = Self::new(vec![], vec![]);
    }
}
