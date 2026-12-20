use super::*;
use crate::domain::{Horizon, Placement, Repeat, Schedule};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
}

fn create(title: &str) -> Change {
    Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, day()),
        parent: None,
        schedule: Schedule {
            repeat: Repeat::Weekly,
            ..Default::default()
        },
        project: None,
    }
}

#[test]
fn failed_writes_and_failed_undo_preserve_the_last_command() {
    let root = std::env::temp_dir().join(format!("commands-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = vec![];
    let mut projects = vec![];
    let saved = PreparedCommand::new(create("A"), &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    let id = items[0].id;
    let change = Change::Priority(id, true);
    let saved = PreparedCommand::new(change, &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    let invalid = Change::Assign(id, Some((-1, None)));
    assert!(
        PreparedCommand::new(invalid, &items, &projects, day())
            .execute(&db)
            .is_err()
    );
    db.with_connection(|c| {
        c.execute_batch(
            "CREATE TRIGGER block_undo BEFORE DELETE ON priorities
                         BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
    })
    .unwrap();
    assert!(commands.undo().unwrap().execute(&db).is_err());
    assert!(items[0].priority && store::load(&db).unwrap()[0].priority);
    db.with_connection(|c| c.execute_batch("DROP TRIGGER block_undo"))
        .unwrap();
    let saved = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert!(!items[0].priority);

    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn batch_undo_removes_only_generated_occurrences() {
    let root = std::env::temp_dir().join(format!("batch-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = vec![];
    let mut projects = vec![];
    for change in [create("A"), create("B")] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    let batch = Change::Batch(items.iter().map(|i| Change::Complete(i.id, true)).collect());
    let saved = PreparedCommand::new(batch, &items, &projects, day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 4);
    let saved = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| !i.done));
    for _ in 0..2 {
        let command = commands.undo().unwrap();
        commands.apply(command.execute(&db).unwrap(), &mut items, &mut projects);
    }
    assert!(!commands.can_undo());
    assert!(items.is_empty() && store::load(&db).unwrap().is_empty());
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn document_saves_share_the_original_inverse_until_another_command() {
    let root = std::env::temp_dir().join(format!("document-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day()).unwrap();
    let mut items = store::commit(&db, create("Original")).unwrap().items;
    let mut commands = Commands::default();
    let item = &mut items[0];
    let slot = commands.record_document(item, None);
    item.title = "Draft".into();
    assert_eq!(commands.record_document(item, Some(slot)), slot);
    assert!(
        matches!(commands.undo().unwrap().change(), Change::Details(_, title, ..) if title == "Original")
    );
    let change = Change::Priority(item.id, true);
    let saved = PreparedCommand::new(change, &items, &[], day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut vec![]);
    assert_eq!(commands.record_document(&items[0], Some(slot)), slot + 2);
    commands.clear_history();
    assert!(commands.undo().is_none());
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}
