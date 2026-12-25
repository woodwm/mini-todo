//! Durable, scoped retries across service and SQLite connection lifetimes.
use bearing_core::{
    domain::Change,
    mutation::*,
    service::{AccessPolicy, GetTaskRequest, HorizonsService, QueryContext},
    store,
};
use chrono::{DateTime, FixedOffset, Utc};
use mini_todo_core::Database;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Barrier},
};

const ISSUED: i64 = 1_800_000_000;
const WINDOW: i64 = 30 * 86400;
struct Fixed(i64);
impl Clock for Fixed {
    fn now(&self) -> DateTime<FixedOffset> {
        DateTime::<Utc>::from_timestamp(self.0, 0)
            .unwrap()
            .fixed_offset()
    }
}

fn open(path: &Path) -> Arc<Database> {
    Arc::new(store::open(path, false, Fixed(ISSUED).now().date_naive()).unwrap())
}

fn reader(db: &Arc<Database>) -> HorizonsService {
    HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: Fixed(ISSUED).now().date_naive(),
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    )
}

fn context() -> ExecutionContext {
    ExecutionContext {
        actor: Actor {
            id: "agent".into(),
            kind: ActorKind::AiAgent,
        },
        workspace_id: "workspace".into(),
        policy: MutationPolicy::full(),
        timezone: "UTC".into(),
    }
}

fn service(db: &Arc<Database>, context: ExecutionContext, now: i64) -> MutationService {
    MutationService::new(db.clone(), context, Arc::new(Fixed(now)))
}

fn request(db: &Arc<Database>, nonce: &str, operations: Value) -> MutationRequest {
    MutationRequest {
        api_version: 1,
        request_id: format!("{ISSUED}-{nonce}"),
        generation: reader(db).generation().unwrap(),
        operations: serde_json::from_value(operations).unwrap(),
    }
}

fn create(db: &Arc<Database>) -> MutationRequest {
    request(
        db,
        "capture",
        json!([{"op":"create_task","title":"Inbox capture"}]),
    )
}

fn receipts(db: &Database) -> usize {
    db.with_connection(|c| c.query_row("SELECT count(*) FROM mutation_receipts", [], |r| r.get(0)))
        .unwrap()
}

#[test]
fn retries_after_restart_return_original_results_without_storing_private_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = context();
    ctx.policy.allow_note_writes = true;
    ctx.policy.read.allow_task_notes = true;
    let (original, req) = {
        let db = open(dir.path());
        let req = request(
            &db,
            "sensitive",
            json!([
                {"op":"create_task","title":"confidential title","ref":"private-reference"},
                {"op":"update_task","target":{"temp_ref":"private-reference"},"notes":"private note","add_tags":["private-tag"]}
            ]),
        );
        let original = service(&db, ctx.clone(), ISSUED)
            .apply(req.clone())
            .unwrap();
        assert_eq!(original.status, Status::Applied);
        let metadata: String = db
            .with_connection(|c| {
                c.query_row("SELECT metadata FROM mutation_receipts", [], |r| r.get(0))
            })
            .unwrap();
        for sensitive in [
            "confidential title",
            "private-reference",
            "private note",
            "private-tag",
        ] {
            assert!(!metadata.contains(sensitive));
        }
        (original, req)
    };
    let db = open(dir.path());
    let api = service(&db, ctx, ISSUED + 1);
    let replay = api.apply(req.clone()).unwrap();
    assert_eq!(replay.status, Status::AlreadyApplied);
    assert!(replay.replayed);
    assert_eq!(replay.change_set, original.change_set);
    assert_eq!(
        service(&db, context(), ISSUED + 1)
            .apply(req.clone())
            .unwrap_err()
            .code,
        Code::PermissionDenied
    );
    let mut altered = req;
    altered.operations.pop();
    assert_eq!(
        api.apply(altered).unwrap_err().code,
        Code::IdempotencyConflict
    );
    assert_eq!(receipts(&db), 1);
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn expiry_boundary_and_pruning_never_reapply_a_capture() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let req = create(&db);
    let submit = |now| service(&db, context(), now).apply(req.clone());
    assert_eq!(submit(ISSUED - 1).unwrap_err().code, Code::RequestExpired);
    assert!(!submit(ISSUED).unwrap().replayed);
    assert!(submit(ISSUED + WINDOW - 1).unwrap().replayed);
    assert_eq!(
        submit(ISSUED + WINDOW).unwrap_err().code,
        Code::RequestExpired
    );
    let mut fresh = req.clone();
    fresh.request_id = format!("{}-fresh", ISSUED + WINDOW);
    service(&db, context(), ISSUED + WINDOW)
        .apply(fresh)
        .unwrap();
    assert_eq!(receipts(&db), 1);
    assert_eq!(
        submit(ISSUED + WINDOW + 1).unwrap_err().code,
        Code::RequestExpired
    );
    assert_eq!(store::load(&db).unwrap().len(), 2);
}

#[test]
fn identity_includes_workspace_actor_id_and_actor_kind() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let req = create(&db);
    let mut other_actor = context();
    other_actor.actor.id = "other".into();
    let mut other_kind = context();
    other_kind.actor.kind = ActorKind::Cli;
    let mut other_workspace = context();
    other_workspace.workspace_id = "other".into();
    for ctx in [context(), other_actor, other_kind, other_workspace] {
        let api = service(&db, ctx, ISSUED);
        let first = api.apply(req.clone()).unwrap();
        assert!(!first.replayed);
        assert_eq!(api.apply(req.clone()).unwrap().change_set, first.change_set);
    }
    assert_eq!(receipts(&db), 4);
    assert_eq!(store::load(&db).unwrap().len(), 4);
}

#[test]
fn overlapping_connections_commit_only_one_copy() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let req = create(&db);
    let start = Arc::new(Barrier::new(2));
    let spawn = |connection: Arc<Database>| {
        let start = start.clone();
        let req = req.clone();
        std::thread::spawn(move || {
            let api = service(&connection, context(), ISSUED);
            start.wait();
            api.apply(req).unwrap()
        })
    };
    let a = spawn(db.clone());
    // Bypass profile ownership to test receipt serialization across SQLite connections.
    let b = spawn(Arc::new(
        Database::open(&dir.path().join("data.db")).unwrap(),
    ));
    let (a, b) = (a.join().unwrap(), b.join().unwrap());
    assert_ne!(a.replayed, b.replayed);
    assert_eq!(a.change_set, b.change_set);
    assert_eq!(store::load(&db).unwrap().len(), 1);
    assert_eq!(receipts(&db), 1);
}

#[test]
fn receipt_failure_rolls_back_the_entire_write() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let req = create(&db);
    db.with_connection(|c|c.execute_batch("CREATE TRIGGER block_receipt BEFORE INSERT ON mutation_receipts BEGIN SELECT RAISE(ABORT,'interrupted'); END;")).unwrap();
    let api = service(&db, context(), ISSUED);
    assert_eq!(api.apply(req.clone()).unwrap_err().code, Code::StorageError);
    assert_eq!(receipts(&db), 0);
    assert!(store::load(&db).unwrap().is_empty());
    db.with_connection(|c| c.execute_batch("DROP TRIGGER block_receipt"))
        .unwrap();
    assert!(!api.apply(req).unwrap().replayed);
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn replay_requires_permission_for_follow_up_and_visibility_of_both_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let api = service(&db, context(), ISSUED);
    let req = request(
        &db,
        "repeat",
        json!([{"op":"create_task","title":"Daily","schedule":{"horizon":"day","date":"2027-01-15","repeat":"daily"}}]),
    );
    let id = api.apply(req).unwrap().change_set.operations[0]
        .task_id
        .unwrap();
    let parent = api.apply(create(&db)).unwrap().change_set.operations[0]
        .task_id
        .unwrap();
    store::commit(&db, Change::Project(3, Some("Board".into()))).unwrap();
    store::commit(&db, Change::Assign(id.0, Some((3, None)))).unwrap();
    store::commit(&db, Change::Link(id.0, Some(parent.0))).unwrap();
    let version = reader(&db)
        .versioned_task(GetTaskRequest {
            id,
            include_notes: false,
        })
        .unwrap();
    let complete = request(
        &db,
        "finish",
        json!([{"op":"set_completion","target":{"id":id,"expected_revision":version.revision},"completed":true}]),
    );
    let result = api.apply(complete.clone()).unwrap();
    let next = result.change_set.operations[0].occurrence.unwrap();
    // The original follow-up inherited both relationships. Removing them
    // afterwards must not weaken the grants required to retrieve its receipt.
    for task in [next, id] {
        store::commit(&db, Change::Assign(task.0, None)).unwrap();
        store::commit(&db, Change::Link(task.0, None)).unwrap();
    }
    for policy in [
        MutationPolicy {
            allow_create: false,
            ..MutationPolicy::full()
        },
        MutationPolicy {
            allow_schedule: false,
            ..MutationPolicy::full()
        },
        MutationPolicy {
            allow_assign: false,
            ..MutationPolicy::full()
        },
        MutationPolicy {
            allow_reparent: false,
            ..MutationPolicy::full()
        },
    ] {
        assert_eq!(
            service(
                &db,
                ExecutionContext {
                    policy,
                    ..context()
                },
                ISSUED
            )
            .apply(complete.clone())
            .unwrap_err()
            .code,
            Code::PermissionDenied
        );
    }
    store::commit(&db, Change::Organise(3, false, true)).unwrap();
    for task_id in [next, id] {
        store::commit(&db, Change::Assign(task_id.0, Some((3, None)))).unwrap();
        assert_eq!(
            api.apply(complete.clone()).unwrap_err().code,
            Code::PermissionDenied
        );
        store::commit(&db, Change::Assign(task_id.0, None)).unwrap();
    }
    assert_eq!(api.apply(complete).unwrap().change_set, result.change_set);
    assert_eq!(store::load(&db).unwrap().len(), 3);
}

#[test]
fn editing_a_title_preserves_private_notes_and_retry_preserves_newer_work() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    let writer = service(&db, context(), ISSUED);
    let id = writer.apply(create(&db))?.change_set.operations[0]
        .task_id
        .unwrap();
    let details =
        |title: &str| Change::Details(id.0, title.into(), "private".into(), "keep, remove".into());
    store::commit(&db, details("Original"))?;
    let version = reader(&db)
        .versioned_task(GetTaskRequest {
            id,
            include_notes: false,
        })
        .unwrap();
    let target = json!({"id":id,"expected_revision":version.revision});
    let edit = request(
        &db,
        "edit",
        json!([
            {"op":"update_task","target":target,"title":"Edited","remove_tags":["remove"]},
            {"op":"set_deadline","target":target,"deadline":"2028-02-29"},
            {"op":"set_deadline","target":target,"deadline":null}
        ]),
    );
    let preview = writer.preview(edit.clone())?;
    assert!(!serde_json::to_string(&preview).unwrap().contains("private"));
    let applied = writer.apply_preview(preview.plan)?;
    let item = store::load(&db)?.pop().unwrap();
    assert_eq!(item.title, "Edited");
    assert_eq!(item.notes, "private");
    assert_eq!(item.tags, "keep");
    assert!(item.deadline.is_none());
    store::commit(&db, details("Manual edit"))?;
    let replay = writer.apply(edit)?;
    assert!(replay.replayed);
    assert_eq!(replay.change_set, applied.change_set);
    assert_eq!(
        writer.undo(&applied.change_set.id).unwrap_err().code,
        Code::UndoConflict
    );
    assert_eq!(store::load(&db)?[0].title, "Manual edit");
    Ok(())
}
