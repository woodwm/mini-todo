mod support;

use bearing_core::{
    domain::{Change, Horizon, Placement, Schedule},
    mutation::*,
    service::ApiHorizon,
    store,
};
use support::Fixture;

fn create(title: &str, parent: Option<Target>) -> Operation {
    Operation::CreateTask {
        title: title.into(),
        reference: Some(title.into()),
        schedule: None,
        parent,
        project: None,
    }
}

#[test]
fn batch_parent_and_twenty_children_undo_together_and_retry_does_not_recreate() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let mut ops = vec![create("parent", None)];
    for n in 0..20 {
        ops.push(create(
            &format!("child{n}"),
            Some(Target::Created {
                temp_ref: "parent".into(),
            }),
        ));
    }
    let request = f.request("tree", ops);
    let result = f.writer.apply(request.clone()).unwrap();
    assert_eq!(store::load(&f.db).unwrap()[0].progress, (0, 20));
    let id = &result.change_set.id;
    let undone = f.writer.undo(id).unwrap();
    assert_eq!(undone.status, Status::Undone);
    assert_eq!(undone.change_set, result.change_set);
    let replay = f.writer.apply(request).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.status, Status::Undone);
    assert!(store::load(&f.db).unwrap().is_empty());
    assert_eq!(f.writer.undo(id).unwrap_err().code, Code::UndoConflict);
}

#[test]
fn recurrence_successor_is_removed_before_reversing_creation() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let mut op = create("repeat", None);
    if let Operation::CreateTask { schedule, .. } = &mut op {
        *schedule = Some(When {
            horizon: ApiHorizon::Day,
            date: Some("2028-02-29".parse().unwrap()),
            end_date: None,
            start: None,
            end: None,
            repeat: Some(Cadence::Monthly),
        });
    }
    let first = f
        .writer
        .apply(f.request("create", vec![op]))
        .unwrap()
        .change_set;
    let id = first.operations[0].task_id.unwrap();
    let complete = Operation::SetCompletion {
        target: f.target(id),
        completed: true,
    };
    let second = f
        .writer
        .apply(f.request("complete", vec![complete]))
        .unwrap()
        .change_set;
    assert!(second.operations[0].occurrence.is_some());
    assert_eq!(store::load(&f.db).unwrap().len(), 2);
    assert_eq!(
        f.writer.undo(&first.id).unwrap_err().code,
        Code::UndoConflict
    );
    f.writer.undo(&second.id).unwrap();
    let tasks = store::load(&f.db).unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(!tasks[0].done);
    f.writer.undo(&first.id).unwrap();
    assert!(store::load(&f.db).unwrap().is_empty());
}

#[test]
fn external_edits_are_not_absorbed_by_a_later_undo() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let initial = f.request("create", vec![create("original", None)]);
    let first = f.writer.apply(initial.clone()).unwrap().change_set;
    let id = first.operations[0].task_id.unwrap();
    store::autosave(&f.db, id.0, "outside", "private", "").unwrap();
    let op = Operation::SetPriority {
        target: f.target(id),
        priority: true,
    };
    let second = f
        .writer
        .apply(f.request("priority", vec![op]))
        .unwrap()
        .change_set;
    f.writer.undo(&second.id).unwrap();
    assert_eq!(
        f.writer.undo(&first.id).unwrap_err().code,
        Code::UndoConflict
    );
    assert_eq!(
        f.writer.apply(initial).unwrap().status,
        Status::AlreadyApplied
    );
    assert_eq!(store::load(&f.db).unwrap()[0].title, "outside");
}

#[test]
fn unrelated_creation_does_not_block_undo_and_failed_sql_can_be_retried() {
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let request = f.request("create", vec![create("new", None)]);
    let first = f.writer.apply(request.clone()).unwrap().change_set;
    store::commit(
        &f.db,
        Change::Create {
            title: "Unrelated".into(),
            place: Placement::new(Horizon::Inbox, "2028-02-29".parse().unwrap()),
            schedule: Schedule::default(),
            parent: None,
            project: None,
        },
    )
    .unwrap();
    f.db.with_connection(|c|c.execute_batch("CREATE TRIGGER block_delete BEFORE DELETE ON placements BEGIN SELECT RAISE(ABORT,'blocked'); END;")).unwrap();
    assert!(f.writer.undo(&first.id).is_err());
    assert_eq!(
        f.writer.apply(request).unwrap().status,
        Status::AlreadyApplied
    );
    f.db.with_connection(|c| c.execute_batch("DROP TRIGGER block_delete"))
        .unwrap();
    f.writer.undo(&first.id).unwrap();
    let tasks = store::load(&f.db).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Unrelated");
}

#[test]
fn undo_requires_permission_and_matching_generation() {
    let (_capture_dir, capture) = Fixture::open(MutationPolicy::capture());
    let result = capture
        .writer
        .apply(capture.request("capture", vec![create("capture", None)]))
        .unwrap();
    assert_eq!(
        capture.writer.undo(&result.change_set.id).unwrap_err().code,
        Code::PermissionDenied
    );
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    let change = f
        .writer
        .apply(f.request("test", vec![create("task", None)]))
        .unwrap();
    let backup = store::recovery::snapshot(&f.db, "manual").unwrap();
    store::recovery::restore(&f.db, &backup).unwrap();
    assert_eq!(
        f.writer.undo(&change.change_set.id).unwrap_err().code,
        Code::ProfileGenerationChanged
    );
    assert_eq!(store::load(&f.db).unwrap().len(), 1);
}
