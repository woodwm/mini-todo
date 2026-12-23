use super::*;
use crate::domain::{Horizon, Placement, Repeat, Schedule};
use chrono::NaiveDateTime;

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
}

fn at(hour: u32, minute: u32) -> NaiveDateTime {
    day().and_hms_opt(hour, minute, 0).unwrap()
}

fn times(commands: &Commands) -> Vec<NaiveDateTime> {
    commands.timed_labels().map(|(_, at)| at).collect()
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
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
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
}

#[test]
fn batch_undo_removes_only_generated_occurrences() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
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
}

#[test]
fn document_saves_share_the_original_inverse_until_another_command() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut items = store::commit(&db, create("Original")).unwrap().items;
    let mut commands = Commands::default();
    let item = &mut items[0];
    let slot = commands.record_document(item, None, at(9, 0));
    item.title = "Draft".into();
    assert_eq!(commands.record_document(item, Some(slot), at(9, 5)), slot);
    assert_eq!(times(&commands), [at(9, 5)]);
    assert!(
        matches!(commands.undo().unwrap().change(), Change::Details(_, title, ..) if title == "Original")
    );
    let change = Change::Priority(item.id, true);
    let saved = PreparedCommand::new(change, &items, &[], day())
        .execute(&db)
        .unwrap();
    commands.apply(saved, &mut items, &mut vec![]);
    assert_eq!(
        commands.record_document(&items[0], Some(slot), at(9, 10)),
        slot + 2
    );
    commands.clear_history();
    assert!(commands.undo().is_none());
}

#[test]
fn period_notes_share_boundary_weeks_and_undo_independently_of_tasks() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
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
    let db = store::open(root.path(), false, day()).unwrap();
    assert_eq!(store::load_period_notes(&db).unwrap()[&monday], "Week 1");
}

#[test]
fn history_range_is_atomic_and_flattens_bulk_actions() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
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
}

#[test]
fn undo_child_then_parent_deletion_restores_all_links() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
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
}

#[test]
fn mixed_batch_records_evolving_values_and_generated_ids_once() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Original")).unwrap().items;
    let mut projects = vec![];
    let id = items[0].id;
    let batch = Change::Batch(vec![
        create("First"),
        Change::Priority(id, false),
        Change::Details(id, "Middle".into(), "private".into(), "abc".into()),
        Change::Details(id, "Final".into(), "updated".into(), "def".into()),
        Change::Complete(id, true),
        Change::Complete(id, true),
        Change::Complete(id, false),
        Change::Complete(id, true),
        create("Last"),
    ]);
    let saved = PreparedCommand::new(batch, &items, &projects, day())
        .execute(&db)
        .unwrap();
    let outcomes = saved.outcomes();
    assert_eq!(outcomes.len(), 9);
    assert!(!outcomes[1].changed && !outcomes[5].changed);
    let (first, next, last) = (
        outcomes[0].created.unwrap(),
        outcomes[4].occurrence.unwrap(),
        outcomes[8].created.unwrap(),
    );
    assert!(outcomes[7].occurrence.is_none());
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.len(), 4);
    assert_eq!(commands.labels().len(), 1);
    let undo = commands.undo().unwrap();
    let Change::Batch(changes) = undo.change() else {
        panic!("expected batch")
    };
    assert_eq!(changes.len(), 7);
    assert!(matches!(changes[0], Change::RemoveCreated(task) if task == last));
    assert!(matches!(changes[1], Change::Complete(task,false) if task == id));
    assert!(matches!(changes[2], Change::RestoreCompletion(task,Some(_)) if task == id));
    assert!(
        matches!(changes[3], Change::UndoOccurrence(task,child) if task == id && child == next)
    );
    assert!(
        matches!(&changes[4], Change::Details(_,title,notes,tags) if title=="Middle" && notes=="private" && tags=="abc")
    );
    assert!(matches!(changes[6], Change::RemoveCreated(task) if task == first));
    commands.apply(undo.execute(&db).unwrap(), &mut items, &mut projects);
    assert!(!commands.can_undo());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Original");
    assert!(!items[0].done && items[0].completed_on.is_none());
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn missing_targets_fail_without_writes_and_noops_skip_history() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let mut items = store::commit(&db, create("Existing")).unwrap().items;
    let mut projects = vec![];
    let id = items[0].id;
    for change in [
        Change::Priority(-1, true),
        Change::Organise(-1, true, false),
        Change::Batch(vec![create("Rollback"), Change::Complete(-1, true)]),
        Change::Batch(vec![Change::Batch(vec![])]),
        Change::RemoveCreated(id),
    ] {
        assert!(
            PreparedCommand::new(change, &items, &projects, day())
                .execute(&db)
                .is_err()
        );
    }
    for change in [
        Change::Complete(id, false),
        Change::Batch(vec![
            Change::Priority(id, false),
            Change::Complete(id, false),
        ]),
    ] {
        let saved = PreparedCommand::new(change, &items, &projects, day())
            .execute(&db)
            .unwrap();
        assert!(saved.outcomes().iter().all(|o| !o.changed));
        commands.apply(saved, &mut items, &mut projects);
    }
    assert!(!commands.can_undo());
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn entries_keep_their_own_time_through_undo() {
    let root = tempfile::tempdir().unwrap();
    let db = store::open(root.path(), false, day()).unwrap();
    let mut commands = Commands::default();
    let (mut items, mut projects) = (vec![], vec![]);
    for (title, made) in [("A", at(9, 0)), ("A", at(10, 30)), ("B", at(11, 45))] {
        let saved = PreparedCommand::new(create(title), &items, &projects, day())
            .execute(&db)
            .unwrap();
        commands.apply_at(saved, made, &mut items, &mut projects);
    }
    assert_eq!(
        commands.timed_labels().collect::<Vec<_>>(),
        [
            ("Created · B", at(11, 45)),
            ("Created · A", at(10, 30)),
            ("Created · A", at(9, 0)),
        ]
    );
    let undo = commands.undo().unwrap().execute(&db).unwrap();
    commands.apply_at(undo, at(12, 0), &mut items, &mut projects);
    assert_eq!(times(&commands), [at(10, 30), at(9, 0)]);
}
