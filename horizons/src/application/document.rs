use super::Commands;
use crate::{domain::Item, store};
use mini_todo_core::Database;
use std::sync::Arc;

pub(crate) fn normalize_tags(value: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    value
        .split(',')
        .map(|tag| tag.trim().trim_start_matches(['#', ' ', '\t']))
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
}

// The debounce worker and an immediate navigation/quit flush may meet
// at the same snapshot. Only one of them can write it.
pub(crate) struct DocumentSave {
    id: i64,
    title: String,
    notes: String,
    tags: String,
    result: std::sync::OnceLock<Result<(), String>>,
}

impl DocumentSave {
    pub(crate) fn snapshot(
        item: &Item,
        title: &str,
        notes: &str,
        tags: &str,
    ) -> Result<Option<Self>, &'static str> {
        let title = title.trim();
        if title.is_empty() {
            return Err("Enter a title to save");
        }
        let tags = normalize_tags(tags);
        if item.title == title && item.notes == notes && item.tags == tags {
            return Ok(None);
        }
        Ok(Some(Self {
            id: item.id,
            title: title.to_owned(),
            notes: notes.to_owned(),
            tags,
            result: Default::default(),
        }))
    }

    pub(crate) fn persist(&self, db: &Database) -> &Result<(), String> {
        self.result.get_or_init(|| {
            store::autosave(db, self.id, &self.title, &self.notes, &self.tags)
                .map_err(|e| format!("Save failed: {e}"))
        })
    }
}

#[derive(Default)]
pub(crate) struct DocumentSession {
    pending: Option<Arc<DocumentSave>>,
    undo_slot: Option<usize>,
}

impl DocumentSession {
    pub(crate) fn is_saving(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn start(&mut self, snapshot: DocumentSave) -> Arc<DocumentSave> {
        debug_assert!(!self.is_saving());
        let pending = Arc::new(snapshot);
        self.pending = Some(pending.clone());
        pending
    }

    pub(crate) fn take_pending(&mut self) -> Option<Arc<DocumentSave>> {
        self.pending.take()
    }

    // A flush or a newer editor may have superseded the background callback.
    pub(crate) fn consume(&mut self, save: &Arc<DocumentSave>) -> bool {
        self.pending
            .take_if(|current| Arc::ptr_eq(current, save))
            .is_some()
    }

    pub(crate) fn finish(
        &mut self,
        save: &DocumentSave,
        db: &Database,
        commands: &mut Commands,
        items: &mut [Item],
    ) -> Result<(), String> {
        save.persist(db).as_ref().map_err(Clone::clone)?;
        let item = items
            .iter_mut()
            .find(|i| i.id == save.id)
            .expect("active document");
        self.undo_slot = Some(commands.record_document(item, self.undo_slot));
        item.title.clone_from(&save.title);
        item.notes.clone_from(&save.notes);
        item.tags.clone_from(&save.tags);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn flush_consumes_only_the_current_save_and_retains_one_undo() {
        let root = std::env::temp_dir().join(format!("session-{}", mini_todo_core::ids::new_id()));
        let db = store::open(&root, true, NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()).unwrap();
        let mut items = store::load(&db).unwrap();
        let original = items[0].title.clone();
        let mut session = DocumentSession::default();
        let mut commands = Commands::default();
        assert!(DocumentSave::snapshot(&items[0], " ", "", "").is_err());
        let first = session.start(
            DocumentSave::snapshot(&items[0], " Draft ", "", "work")
                .unwrap()
                .unwrap(),
        );
        first.persist(&db).as_ref().unwrap();
        let pending = session.take_pending().unwrap();
        session
            .finish(&pending, &db, &mut commands, &mut items)
            .unwrap();
        assert!(
            DocumentSave::snapshot(&items[0], "Draft", "", "#Work, Work")
                .unwrap()
                .is_some()
        );
        assert!(
            DocumentSave::snapshot(&items[0], "Draft", "", "#work, Work")
                .unwrap()
                .is_none()
        );
        let latest = session.start(
            DocumentSave::snapshot(&items[0], "Latest", "", "work")
                .unwrap()
                .unwrap(),
        );
        assert!(!session.consume(&first));
        assert!(session.consume(&latest));
        assert!(!session.consume(&latest));
        session
            .finish(&latest, &db, &mut commands, &mut items)
            .unwrap();
        first.persist(&db).as_ref().unwrap();
        assert_eq!(store::load(&db).unwrap()[0].title, "Latest");
        let undone = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(undone, &mut items, &mut vec![]);
        assert_eq!(items[0].title, original);
        assert!(!commands.can_undo());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_autosave_leaves_the_document_and_history_ready_for_retry() {
        let root = std::env::temp_dir().join(format!("retry-{}", mini_todo_core::ids::new_id()));
        let db = store::open(&root, true, NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()).unwrap();
        let mut items = store::load(&db).unwrap();
        let original = items[0].title.clone();
        let mut session = DocumentSession::default();
        let mut commands = Commands::default();
        // Reject the second statement so the title update must also roll back.
        db.with_connection(|c| {
            c.execute_batch(
                "CREATE TRIGGER block_notes BEFORE UPDATE OF notes ON placements
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
            )
        })
        .unwrap();
        let snapshot = |item: &Item| {
            DocumentSave::snapshot(item, "Revised", "Note", "")
                .unwrap()
                .unwrap()
        };
        let failed = session.start(snapshot(&items[0]));
        assert!(failed.persist(&db).is_err());
        assert!(session.consume(&failed));
        assert!(
            session
                .finish(&failed, &db, &mut commands, &mut items)
                .is_err()
        );
        assert_eq!(items[0].title, original);
        assert_eq!(store::load(&db).unwrap()[0].title, original);
        assert!(!commands.can_undo());

        db.with_connection(|c| c.execute_batch("DROP TRIGGER block_notes"))
            .unwrap();
        let retry = snapshot(&items[0]);
        session
            .finish(&retry, &db, &mut commands, &mut items)
            .unwrap();
        assert_eq!(items[0].title, "Revised");
        assert_eq!(store::load(&db).unwrap()[0].notes, "Note");
        let undo = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(undo, &mut items, &mut vec![]);
        assert_eq!(items[0].title, original);
        assert!(!commands.can_undo());
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
    }
}
