//! Real independent SQLite connections, each with its own command history.
mod support;

use bearing_core::{domain::Change, mutation::*, service::ProjectId, store};
use mini_todo_core::Database;
use std::sync::Barrier;
use support::Fixture;

fn create(project: Option<Board>) -> Operation {
    Operation::CreateTask {
        title: "Task".into(),
        reference: None,
        parent: None,
        project,
        schedule: None,
    }
}

#[test]
fn concurrent_edits_of_the_same_revision_have_exactly_one_winner() {
    let (dir, f) = Fixture::open(MutationPolicy::full());
    // Bypass profile ownership only to exercise SQLite-level races on an initialized database.
    let connection = Database::open(&dir.path().join("data.db")).unwrap();
    let other = Fixture::new(connection, MutationPolicy::full());
    let id = f
        .writer
        .apply(f.request("create", vec![create(None)]))
        .unwrap()
        .change_set
        .operations[0]
        .task_id
        .unwrap();
    let a = f.request(
        "star",
        vec![Operation::SetPriority {
            target: f.target(id),
            priority: true,
        }],
    );
    let b = other.request(
        "done",
        vec![Operation::SetCompletion {
            target: other.target(id),
            completed: true,
        }],
    );
    let barrier = Barrier::new(2);
    let (a, b) = std::thread::scope(|s| {
        let left = s.spawn(|| {
            barrier.wait();
            f.writer.apply(a)
        });
        let right = s.spawn(|| {
            barrier.wait();
            other.writer.apply(b)
        });
        (left.join().unwrap(), right.join().unwrap())
    });
    let error = match (a, b) {
        (Ok(result), Err(err)) | (Err(err), Ok(result)) => {
            assert_eq!(result.status, Status::Applied);
            err
        }
        _ => panic!("exactly one write should succeed"),
    };
    assert_eq!(error.code, Code::RevisionConflict);
    assert_eq!(error.operation_index, Some(0));
    let items = store::load(&f.db).unwrap();
    assert_ne!(items[0].priority, items[0].done);
}

#[test]
fn busy_profile_can_retry_without_a_phantom_receipt() {
    let (dir, f) = Fixture::open(MutationPolicy::full());
    f.db.with_connection(|c| c.execute_batch("PRAGMA busy_timeout=0"))
        .unwrap();
    let request = f.request("busy", vec![create(None)]);
    let mut other = rusqlite::Connection::open(dir.path().join("data.db")).unwrap();
    let reservation = other
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let err = f.writer.apply(request.clone()).unwrap_err();
    assert_eq!(err.code, Code::ProfileBusy);
    assert!(err.retryable);
    reservation.rollback().unwrap();
    assert_eq!(
        f.writer.apply(request.clone()).unwrap().status,
        Status::Applied
    );
    assert!(f.writer.apply(request).unwrap().replayed);
    assert_eq!(store::load(&f.db).unwrap().len(), 1);
}

#[test]
fn stale_board_and_pre_restore_generation_cannot_create_tasks() {
    let (dir, f) = Fixture::open(MutationPolicy::full());
    store::commit(&f.db, Change::Project(42, Some("Original".into()))).unwrap();
    let id = ProjectId(42);
    let board = f.reader.versioned_project(id).unwrap();
    let stale = f.request(
        "board",
        vec![create(Some(Board {
            id,
            expected_revision: board.revision,
            column_id: None,
        }))],
    );
    let backup = store::recovery::snapshot(&f.db, "manual").unwrap();
    // Simulate a SQLite writer outside Horizons' profile lock.
    let other = Database::open(&dir.path().join("data.db")).unwrap();
    store::commit(&other, Change::Project(42, Some("Renamed".into()))).unwrap();
    assert_eq!(
        f.writer.apply(stale.clone()).unwrap_err().code,
        Code::RevisionConflict
    );
    drop(other);
    store::recovery::restore(&f.db, &backup).unwrap();
    assert_eq!(
        f.writer.apply(stale).unwrap_err().code,
        Code::ProfileGenerationChanged
    );
    assert!(store::load(&f.db).unwrap().is_empty());
}

#[test]
fn local_and_external_commands_agree_on_board_columns_and_parent_cycles() {
    use bearing_core::service::ColumnId;
    let (_dir, f) = Fixture::open(MutationPolicy::full());
    store::commit(&f.db, Change::Project(42, Some("Board".into()))).unwrap();
    let make = |name| {
        f.writer
            .apply(f.request(name, vec![create(None)]))
            .unwrap()
            .change_set
            .operations[0]
            .task_id
            .unwrap()
    };
    let parent = make("parent");
    let child = make("child");
    store::commit(&f.db, Change::Link(child.0, Some(parent.0))).unwrap();
    assert!(store::commit(&f.db, Change::Link(parent.0, Some(child.0))).is_err());
    let cycle = Operation::SetParent {
        target: f.target(parent),
        parent: Some(f.target(child)),
    };
    assert_eq!(
        f.writer
            .apply(f.request("cycle", vec![cycle]))
            .unwrap_err()
            .code,
        Code::InvalidParent
    );
    let assign = |column| Operation::AssignTask {
        target: f.target(parent),
        project: Some(Board {
            id: ProjectId(42),
            expected_revision: f.reader.versioned_project(ProjectId(42)).unwrap().revision,
            column_id: Some(ColumnId(column)),
        }),
    };
    assert!(store::commit(&f.db, Change::Assign(child.0, Some((42, Some(999))))).is_err());
    assert_eq!(
        f.writer
            .apply(f.request("missing", vec![assign(999)]))
            .unwrap_err()
            .code,
        Code::ProjectNotFound
    );
    store::commit(&f.db, Change::Assign(child.0, Some((42, Some(0))))).unwrap();
    f.writer.apply(f.request("valid", vec![assign(0)])).unwrap();
    for item in store::load(&f.db).unwrap() {
        assert_eq!((item.project, item.column), (Some(42), Some(0)));
        assert_eq!(item.parent, (item.id == child.0).then_some(parent.0));
    }
}
