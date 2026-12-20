pub(crate) mod document;
mod history;
pub(crate) mod planning;
#[cfg(test)]
mod tests;

use crate::domain::{Change, Item, Project};
use crate::store;
use chrono::NaiveDate;
use history::{Pending, Snapshot};
use mini_todo_core::Database;

#[derive(Default)]
pub(crate) struct Commands {
    history: Vec<Change>,
}

pub(crate) struct PreparedCommand {
    change: Change,
    pending: Pending,
}

// Only a successful transaction can produce a history update.
pub(crate) struct Committed {
    saved: store::Saved,
    pending: Pending,
}

impl PreparedCommand {
    pub fn new(change: Change, items: &[Item], projects: &[Project], today: NaiveDate) -> Self {
        let pending = Snapshot {
            items,
            projects,
            today,
        }
        .inverse(&change);
        Self { change, pending }
    }

    pub fn change(&self) -> &Change {
        &self.change
    }

    pub fn is_undo(&self) -> bool {
        matches!(self.pending, Pending::Pop)
    }

    pub fn execute(self, db: &Database) -> rusqlite::Result<Committed> {
        let saved = store::commit_for_board(db, self.change)?;
        Ok(Committed {
            saved,
            pending: self.pending,
        })
    }
}

impl Commands {
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    #[cfg(all(test, target_os = "macos", feature = "preview"))]
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn undo(&self) -> Option<PreparedCommand> {
        Some(PreparedCommand {
            change: self.history.last()?.clone(),
            pending: Pending::Pop,
        })
    }

    pub fn apply(
        &mut self,
        committed: Committed,
        items: &mut Vec<Item>,
        projects: &mut Vec<Project>,
    ) {
        let Committed { pending, mut saved } = committed;
        pending.apply(&mut self.history, &mut saved);
        saved.update(items, projects);
    }

    // Called after a successful autosave, before replacing the displayed values.
    // Consecutive saves in one editor session share the first inverse.
    pub fn record_document(&mut self, item: &Item, slot: Option<usize>) -> usize {
        if slot != Some(self.history.len()) {
            self.history.push(Change::Details(
                item.id,
                item.title.clone(),
                item.notes.clone(),
                item.tags.clone(),
            ));
        }
        self.history.len()
    }
}
