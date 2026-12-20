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

#[test]
fn period_notes_share_boundary_weeks_and_undo_independently_of_tasks() {
    let root = std::env::temp_dir().join(format!("period-notes-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day()).unwrap();
    let mut commands = Commands::default();
    let (mut items, mut projects) = (vec![], vec![]);
    let monday = Placement::new(Horizon::Week, "2026-02-23".parse().unwrap());
    let sunday = Placement::new(Horizon::Week, "2026-03-01".parse().unwrap());
    let month = Placement::new(Horizon::Month, sunday.date);
    assert!(store::load_period_notes(&db).unwrap().is_empty());
    for (place, old, new) in [
        (monday, "", "Week 1"),
        (sunday, "Week 1", "Teaching Week 1"),
        (month, "", "Teaching"),
        (monday, "Teaching Week 1", " "),
    ] {
        let change = Change::PeriodNote(place, old.into(), new.into());
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    assert_eq!(store::load_period_notes(&db).unwrap().len(), 1);
    for expected in ["Teaching Week 1", "Teaching Week 1", "Week 1"] {
        let saved = commands.undo().unwrap().execute(&db).unwrap();
        commands.apply(saved, &mut items, &mut projects);
        assert_eq!(store::load_period_notes(&db).unwrap()[&monday], expected);
    }
    assert!(store::load(&db).unwrap().is_empty());
    drop(db);
    let db = store::open(&root, false, day()).unwrap();
    assert_eq!(store::load_period_notes(&db).unwrap()[&monday], "Week 1");
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn history_range_is_atomic_and_flattens_bulk_actions() {
    let root = std::env::temp_dir().join(format!("range-{}", mini_todo_core::ids::new_id()));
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
    let id = items[0].id;
    for change in [
        Change::Priority(id, true),
        Change::Batch(items.iter().map(|i| Change::Complete(i.id, true)).collect()),
    ] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply(saved, &mut items, &mut projects);
    }
    assert_eq!(
        commands.labels().collect::<Vec<_>>(),
        [
            "Completed · 2 tasks",
            "Starred · A",
            "Created · B",
            "Created · A"
        ]
    );
    assert!(commands.undo_count(0).is_none() && commands.undo_count(5).is_none());
    db.with_connection(|c| c.execute_batch("CREATE TRIGGER block_range BEFORE DELETE ON priorities BEGIN SELECT RAISE(ABORT,'blocked'); END;")).unwrap();
    assert!(commands.undo_count(2).unwrap().execute(&db).is_err());
    let persisted = store::load(&db).unwrap();
    assert_eq!(persisted.len(), 4);
    assert!(persisted[0].priority && persisted[0].done && persisted[1].done);
    assert_eq!(commands.labels().len(), 4);
    db.with_connection(|c| c.execute_batch("DROP TRIGGER block_range"))
        .unwrap();
    commands.apply(
        commands.undo_count(2).unwrap().execute(&db).unwrap(),
        &mut items,
        &mut projects,
    );
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| !i.done && !i.priority));
    assert_eq!(commands.labels().len(), 2);
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn undo_child_then_parent_deletion_restores_all_links() {
    let root = std::env::temp_dir().join(format!("links-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Parent")).unwrap().items;
    let mut projects = vec![];
    let parent = items[0].id;
    for title in ["First", "Second"] {
        let mut child = create(title);
        if let Change::Create { parent: link, .. } = &mut child {
            *link = Some(parent);
        }
        items = store::commit(&db, child).unwrap().items;
    }
    for count in [1, 2] {
        for id in [items[1].id, parent] {
            let saved = PreparedCommand::new(Change::Delete(id), &items, &projects, day())
                .execute(&db)
                .unwrap();
            commands.apply(saved, &mut items, &mut projects);
        }
        while commands.can_undo() {
            let saved = commands.undo_count(count).unwrap().execute(&db).unwrap();
            commands.apply(saved, &mut items, &mut projects);
        }
        assert_eq!(items[0].progress, (0, 2));
        assert!(items[1..].iter().all(|item| item.parent == Some(parent)));
    }
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}
