use horizons_core::{domain::Change, service::*, store};
use std::sync::Arc;

#[test]
fn desktop_edit_and_restore_invalidate_preconditions() {
    let root = tempfile::tempdir().unwrap();
    let day = "2028-08-30".parse().unwrap();
    let db = Arc::new(store::open(root.path(), true, day).unwrap());
    let reads = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    let id = reads.list_tasks(Default::default()).unwrap().items[0].id;
    let task = || {
        reads
            .versioned_task(GetTaskRequest {
                id,
                include_notes: false,
            })
            .unwrap()
    };
    let original = task();
    let backup = store::recovery::snapshot(&db, "manual").unwrap();
    store::autosave(&db, id.0, "Edited", "secret", "").unwrap();
    let edited = task();
    assert_ne!(edited.revision, original.revision);
    assert_eq!(edited.generation, original.generation);
    assert!(edited.data.notes.is_none());
    assert_eq!(edited.data.task.title, "Edited");
    store::commit(&db, Change::Priority(id.0, edited.data.task.priority)).unwrap();
    assert_eq!(task().revision, edited.revision);
    store::recovery::restore(&db, &backup).unwrap();
    assert_ne!(task().generation, original.generation);
    assert_eq!(task().data.task.title, original.data.task.title);
    assert_eq!(reads.generation().unwrap(), task().generation);
}
