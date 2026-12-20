pub mod document;
mod history;
pub mod planning;
#[cfg(test)]
mod tests;

use crate::domain::{Change, Item, Project};
use crate::store;
use chrono::NaiveDate;
use history::{Pending, Snapshot, Update};
use mini_todo_core::Database;

#[derive(Default)]
pub struct Commands {
    history: Vec<history::Entry>,
}

pub struct PreparedCommand {
    change: Change,
    pending: rusqlite::Result<Pending>,
}

// Only a successful transaction can produce a history update.
pub struct Committed {
    saved: store::Saved,
    update: Update,
}

impl Committed {
    pub fn outcomes(&self) -> &[crate::execution::OperationOutcome] {
        &self.saved.outcomes
    }
}

impl PreparedCommand {
    pub fn new(change: Change, items: &[Item], projects: &[Project], today: NaiveDate) -> Self {
        let pending = Snapshot {
            items,
            projects,
            today,
        }
        .prepare(&change);
        Self { change, pending }
    }

    pub fn change(&self) -> &Change {
        &self.change
    }

    pub fn is_undo(&self) -> bool {
        matches!(self.pending, Ok(Pending::Pop(_)))
    }

    pub fn execute(self, db: &Database) -> rusqlite::Result<Committed> {
        db.with_transaction(|tx| self.execute_in(tx))
    }

    pub(crate) fn execute_in(self, tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<Committed> {
        self.execute_in_at(tx, None)
    }

    /// The mutation host resolves the profile's civil date once for the whole
    /// request. Desktop commands retain SQLite's local completion date.
    pub(crate) fn execute_in_at(
        self,
        tx: &rusqlite::Transaction<'_>,
        completion_day: Option<NaiveDate>,
    ) -> rusqlite::Result<Committed> {
        let (saved, update) = self.pending?.execute(tx, self.change, completion_day)?;
        Ok(Committed { saved, update })
    }
}

impl Commands {
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn undo(&self) -> Option<PreparedCommand> {
        self.undo_count(1)
    }

    pub fn labels(&self) -> impl ExactSizeIterator<Item = &str> {
        self.history.iter().rev().map(|entry| entry.label.as_str())
    }

    pub fn undo_count(&self, count: usize) -> Option<PreparedCommand> {
        if count == 0 || count > self.history.len() {
            return None;
        }
        let change = if count == 1 {
            self.history.last()?.inverse.clone()
        } else {
            // Flatten bulk actions so the whole range runs in one SQLite transaction.
            let mut changes = Vec::new();
            for entry in self.history.iter().rev().take(count) {
                match &entry.inverse {
                    Change::Batch(batch) => changes.extend_from_slice(batch),
                    inverse => changes.push(inverse.clone()),
                }
            }
            Change::Batch(changes)
        };
        Some(PreparedCommand {
            change,
            pending: Ok(Pending::Pop(count)),
        })
    }

    pub fn apply(
        &mut self,
        committed: Committed,
        items: &mut Vec<Item>,
        projects: &mut Vec<Project>,
    ) {
        let Committed { update, saved } = committed;
        match update {
            Update::Pop(count) => self
                .history
                .truncate(self.history.len().saturating_sub(count)),
            Update::Push(entry) => self.history.push(entry),
            Update::Unchanged => {}
        }
        saved.update(items, projects);
    }

    // Called after a successful autosave, before replacing the displayed values.
    // Consecutive saves in one editor session share the first inverse.
    fn record_document(&mut self, item: &Item, slot: Option<usize>) -> usize {
        if slot != Some(self.history.len()) {
            self.history.push(history::Entry {
                label: format!("Edited · {}", item.title),
                inverse: Change::Details(
                    item.id,
                    item.title.clone(),
                    item.notes.clone(),
                    item.tags.clone(),
                ),
            });
        }
        self.history.len()
    }
}
