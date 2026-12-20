//! Real independent SQLite connections, each with its own command history.
use horizons_core::{
    domain::Change,
    mutation::*,
    service::{GetTaskRequest, HorizonsService, ProjectId, QueryContext, TaskId},
    store,
};
use mini_todo_core::Database;
use std::sync::{Arc, Barrier};

fn api(db: &Arc<Database>) -> (HorizonsService, MutationService) {
    let reader = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: "2028-02-29".parse().unwrap(),
            timezone: "UTC".into(),
        },
        Default::default(),
    );
    let writer = MutationService::new(
        db.clone(),
        ExecutionContext {
            workspace_id: "shared".into(),
            actor: Actor {
                id: "one".into(),
                kind: ActorKind::Cli,
            },
            policy: MutationPolicy::full(),
            timezone: "UTC".into(),
        },
        Arc::new(LocalClock),
    );
    (reader, writer)
}

fn request(reader: &HorizonsService, nonce: &str, operation: Operation) -> MutationRequest {
    MutationRequest {
        api_version: 1,
        request_id: format!("{}-{nonce}", chrono::Utc::now().timestamp()),
        generation: reader.generation().unwrap(),
        operations: vec![operation],
    }
}

fn create(project: Option<Board>) -> Operation {
    Operation::CreateTask {
        title: "Task".into(),
        reference: None,
        parent: None,
        project,
        schedule: None,
    }
}

fn target(reader: &HorizonsService, id: TaskId) -> Target {
    let read = reader
        .versioned_task(GetTaskRequest {
            id,
            include_notes: false,
        })
        .unwrap();
    Target::Existing {
        id,
        expected_revision: read.revision,
    }
}

#[test]
fn concurrent_edits_of_the_same_revision_have_exactly_one_winner() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap());
    let (reader, first) = api(&db);
    // Bypass profile ownership only to exercise SQLite-level races on an initialized database.
    let connection = Arc::new(Database::open(&dir.path().join("data.db")).unwrap());
    let (other, second) = api(&connection);
    let id = first
        .apply(request(&reader, "create", create(None)))
        .unwrap()
        .change_set
        .operations[0]
        .task_id;
    let a = request(
        &reader,
        "star",
        Operation::SetPriority {
            target: target(&reader, id),
            priority: true,
        },
    );
    let b = request(
        &other,
        "done",
        Operation::SetCompletion {
            target: target(&other, id),
            completed: true,
        },
    );
    let barrier = Barrier::new(2);
    let (a, b) = std::thread::scope(|s| {
        let left = s.spawn(|| {
            barrier.wait();
            first.apply(a)
        });
        let right = s.spawn(|| {
            barrier.wait();
            second.apply(b)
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
    let items = store::load(&db).unwrap();
    assert_ne!(items[0].priority, items[0].done);
}

#[test]
fn busy_profile_can_retry_without_a_phantom_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap());
    let (reader, writer) = api(&db);
    db.with_connection(|c| c.execute_batch("PRAGMA busy_timeout=0"))
        .unwrap();
    let request = request(&reader, "busy", create(None));
    let mut other = rusqlite::Connection::open(dir.path().join("data.db")).unwrap();
    let reservation = other
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let err = writer.apply(request.clone()).unwrap_err();
    assert_eq!(err.code, Code::ProfileBusy);
    assert!(err.retryable);
    reservation.rollback().unwrap();
    assert_eq!(
        writer.apply(request.clone()).unwrap().status,
        Status::Applied
    );
    assert!(writer.apply(request).unwrap().replayed);
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn stale_board_and_pre_restore_generation_cannot_create_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let (reader, writer) = api(&db);
    store::commit(&db, Change::Project(42, Some("Original".into()))).unwrap();
    let id = ProjectId(42);
    let board = reader.versioned_project(id).unwrap();
    let stale = request(
        &reader,
        "board",
        create(Some(Board {
            id,
            expected_revision: board.revision,
            column_id: None,
        })),
    );
    let backup = store::recovery::snapshot(&db, "manual").unwrap();
    // Simulate a SQLite writer outside Horizons' profile lock.
    let other = Database::open(&dir.path().join("data.db")).unwrap();
    store::commit(&other, Change::Project(42, Some("Renamed".into()))).unwrap();
    assert_eq!(
        writer.apply(stale.clone()).unwrap_err().code,
        Code::RevisionConflict
    );
    drop(other);
    store::recovery::restore(&db, &backup).unwrap();
    assert_eq!(
        writer.apply(stale).unwrap_err().code,
        Code::ProfileGenerationChanged
    );
    assert!(store::load(&db).unwrap().is_empty());
}

#[test]
fn local_and_external_commands_agree_on_board_columns_and_parent_cycles() {
    use horizons_core::service::ColumnId;
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let (reader, writer) = api(&db);
    store::commit(&db, Change::Project(42, Some("Board".into()))).unwrap();
    let make = |name| {
        writer
            .apply(request(&reader, name, create(None)))
            .unwrap()
            .change_set
            .operations[0]
            .task_id
    };
    let parent = make("parent");
    let child = make("child");
    store::commit(&db, Change::Link(child.0, Some(parent.0))).unwrap();
    assert!(store::commit(&db, Change::Link(parent.0, Some(child.0))).is_err());
    let cycle = Operation::SetParent {
        target: target(&reader, parent),
        parent: Some(target(&reader, child)),
    };
    assert_eq!(
        writer
            .apply(request(&reader, "cycle", cycle))
            .unwrap_err()
            .code,
        Code::InvalidParent
    );
    let assign = |column| Operation::AssignTask {
        target: target(&reader, parent),
        project: Some(Board {
            id: ProjectId(42),
            expected_revision: reader.versioned_project(ProjectId(42)).unwrap().revision,
            column_id: Some(ColumnId(column)),
        }),
    };
    assert!(store::commit(&db, Change::Assign(child.0, Some((42, Some(999))))).is_err());
    assert_eq!(
        writer
            .apply(request(&reader, "missing", assign(999)))
            .unwrap_err()
            .code,
        Code::ProjectNotFound
    );
    store::commit(&db, Change::Assign(child.0, Some((42, Some(0))))).unwrap();
    writer.apply(request(&reader, "valid", assign(0))).unwrap();
    for item in store::load(&db).unwrap() {
        assert_eq!((item.project, item.column), (Some(42), Some(0)));
        assert_eq!(item.parent, (item.id == child.0).then_some(parent.0));
    }
}
