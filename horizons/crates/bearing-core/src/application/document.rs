use super::Commands;
use crate::{domain::Item, store};
use chrono::NaiveDateTime;
use mini_todo_core::Database;
use std::sync::Arc;

/// Validate user content independently of any transport limits.
pub fn task_title(value: &str) -> Result<&str, &'static str> {
    let text = value.trim();
    if text.is_empty() {
        Err("Enter a title to save")
    } else if text.contains('\0') {
        Err("Remove the null character from the title.")
    } else {
        Ok(text)
    }
}

pub fn note_text(value: &str) -> Result<&str, &'static str> {
    if value.contains('\0') {
        Err("Remove the null character from the note.")
    } else {
        Ok(value)
    }
}

pub fn tags_changed(current: &str, displayed: &str) -> bool {
    normalize_tags(displayed) != normalize_tags(current)
}

pub fn normalize_tags(value: &str) -> String {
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
pub struct DocumentSave {
    id: i64,
    title: String,
    notes: String,
    tags: String,
    result: std::sync::OnceLock<DocumentResult>,
}

struct DocumentResult {
    status: Result<(), String>,
    changed: bool,
}

impl DocumentSave {
    pub fn snapshot(
        item: &Item,
        title: &str,
        notes: &str,
        tags: &str,
    ) -> Result<Option<Self>, &'static str> {
        // The editor displays normalized tags. Preserve older representations
        // and validate only changed fields when editing unrelated content.
        let title = if title.trim() == item.title.trim() {
            item.title.as_str()
        } else {
            task_title(title)?
        };
        if notes != item.notes {
            note_text(notes)?;
        }
        let tags = if tags_changed(&item.tags, tags) {
            let normalized = normalize_tags(tags);
            if normalized.chars().any(char::is_control) {
                return Err("Remove control characters from tags.");
            }
            normalized
        } else {
            item.tags.clone()
        };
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

    pub fn persist(&self, db: &Database) -> &Result<(), String> {
        &self.persist_once(db).status
    }

    fn persist_once(&self, db: &Database) -> &DocumentResult {
        self.result.get_or_init(|| {
            let result = store::persist_document(db, self.id, &self.title, &self.notes, &self.tags);
            DocumentResult {
                changed: result.as_ref().is_ok_and(|outcome| outcome.changed),
                status: result.map(drop).map_err(|e| format!("Save failed: {e}")),
            }
        })
    }
}

#[derive(Default)]
pub struct DocumentSession {
    pending: Option<Arc<DocumentSave>>,
    undo_slot: Option<usize>,
}

impl DocumentSession {
    pub fn is_saving(&self) -> bool {
        self.pending.is_some()
    }

    pub fn start(&mut self, snapshot: DocumentSave) -> Arc<DocumentSave> {
        debug_assert!(!self.is_saving());
        let pending = Arc::new(snapshot);
        self.pending = Some(pending.clone());
        pending
    }

    pub fn take_pending(&mut self) -> Option<Arc<DocumentSave>> {
        self.pending.take()
    }

    // A flush or a newer editor may have superseded the background callback.
    pub fn consume(&mut self, save: &Arc<DocumentSave>) -> bool {
        self.pending
            .take_if(|current| Arc::ptr_eq(current, save))
            .is_some()
    }

    pub fn finish(
        &mut self,
        save: &DocumentSave,
        db: &Database,
        commands: &mut Commands,
        items: &mut [Item],
        at: NaiveDateTime,
    ) -> Result<(), String> {
        let outcome = save.persist_once(db);
        outcome.status.as_ref().map_err(Clone::clone)?;
        let item = items
            .iter_mut()
            .find(|i| i.id == save.id)
            .expect("active document");
        // A second writer can already have committed these values. Bring the
        // editor up to date without adding an inverse for someone else's edit.
        if outcome.changed {
            self.undo_slot = Some(commands.record_document(item, self.undo_slot, at));
        }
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

    fn at(hour: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 1, 5)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
    }

    #[test]
    fn editing_notes_preserves_legacy_title_and_tags() {
        let root = tempfile::tempdir().unwrap();
        let db = store::open(root.path(), true, "2028-02-29".parse().unwrap()).unwrap();
        let id = store::load(&db).unwrap()[0].id;
        let legacy = format!("  {} ", "世".repeat(1100));
        let raw = " #Work, work,  资料 ";
        store::autosave(&db, id, &legacy, "Before", raw).unwrap();
        let item = store::load(&db)
            .unwrap()
            .into_iter()
            .find(|i| i.id == id)
            .unwrap();
        let snapshot = |title: &str, notes: &str, tags: &str| {
            DocumentSave::snapshot(&item, title, notes, tags)
        };
        assert!(snapshot("　 ", "", "").is_err());
        assert!(snapshot("a\0b", "", "").is_err());
        assert!(snapshot("Title", "a\0b", "").is_err());
        assert!(snapshot("Title", "", "a\0b").is_err());
        let displayed = "#Work, #资料";
        assert!(snapshot(&legacy, "Before", displayed).unwrap().is_none());
        let save = snapshot(&legacy, "After", displayed).unwrap().unwrap();
        save.persist(&db).as_ref().unwrap();
        let saved = store::load(&db)
            .unwrap()
            .into_iter()
            .find(|i| i.id == id)
            .unwrap();
        assert_eq!(saved.title, legacy);
        assert_eq!(saved.notes, "After");
        assert_eq!(saved.tags, raw);
        let edit = snapshot("　新しい　", "", " #Été, été, #资料 ")
            .unwrap()
            .unwrap();
        assert_eq!(edit.title, "新しい");
        assert_eq!(edit.tags, "Été, 资料");
    }

    #[test]
    fn flush_consumes_only_the_current_save_and_retains_one_undo() {
        let root = tempfile::tempdir().unwrap();
        let db = store::open(
            root.path(),
            true,
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        )
        .unwrap();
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
            .finish(&pending, &db, &mut commands, &mut items, at(9))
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
            .finish(&latest, &db, &mut commands, &mut items, at(10))
            .unwrap();
        // The merged entry shows when the latest save happened.
        assert_eq!(
            commands
                .timed_labels()
                .map(|(_, at)| at)
                .collect::<Vec<_>>(),
            [at(10)]
        );
        first.persist(&db).as_ref().unwrap();
        assert_eq!(store::load(&db).unwrap()[0].title, "Latest");
        let undone = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(undone, &mut items, &mut vec![]);
        assert_eq!(items[0].title, original);
        assert!(!commands.can_undo());
    }

    #[test]
    fn already_applied_document_refreshes_the_editor_without_an_undo_or_revision() {
        let root = tempfile::tempdir().unwrap();
        let db = store::open(root.path(), true, "2028-02-29".parse().unwrap()).unwrap();
        let mut items = store::load(&db).unwrap();
        let id = items[0].id;
        let save = DocumentSave::snapshot(&items[0], "Shared", "Note", "work")
            .unwrap()
            .unwrap();
        store::autosave(&db, id, "Shared", "Note", "work").unwrap();
        let revision = || {
            db.with_connection(|c| {
                c.query_row(
                    "SELECT revision FROM task_revisions WHERE task_id=?1",
                    [id],
                    |r| r.get::<_, i64>(0),
                )
            })
            .unwrap()
        };
        let before = revision();
        let mut commands = Commands::default();
        DocumentSession::default()
            .finish(&save, &db, &mut commands, &mut items, at(9))
            .unwrap();
        assert!(!commands.can_undo());
        assert_eq!(revision(), before);
        assert_eq!(items, store::load(&db).unwrap());
    }

    #[test]
    fn failed_autosave_leaves_the_document_and_history_ready_for_retry() {
        let root = tempfile::tempdir().unwrap();
        let db = store::open(
            root.path(),
            true,
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
        )
        .unwrap();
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
                .finish(&failed, &db, &mut commands, &mut items, at(9))
                .is_err()
        );
        assert_eq!(items[0].title, original);
        assert_eq!(store::load(&db).unwrap()[0].title, original);
        assert!(!commands.can_undo());

        db.with_connection(|c| c.execute_batch("DROP TRIGGER block_notes"))
            .unwrap();
        let retry = snapshot(&items[0]);
        session
            .finish(&retry, &db, &mut commands, &mut items, at(9))
            .unwrap();
        assert_eq!(items[0].title, "Revised");
        assert_eq!(store::load(&db).unwrap()[0].notes, "Note");
        let undo = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(undo, &mut items, &mut vec![]);
        assert_eq!(items[0].title, original);
        assert!(!commands.can_undo());
    }
}
