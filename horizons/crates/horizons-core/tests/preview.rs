use chrono::{DateTime, FixedOffset};
use horizons_core::{
    domain::{Change, Horizon, Placement, Schedule},
    mutation::*,
    store,
};
use mini_todo_core::Database;
use serde_json::{Value, json};
use std::sync::Arc;

struct StaticClock(DateTime<FixedOffset>);
impl Clock for StaticClock {
    fn now(&self) -> DateTime<FixedOffset> {
        self.0
    }
}

fn now() -> DateTime<FixedOffset> {
    "2028-02-29T13:00:00+10:00".parse().unwrap()
}

fn service(db: &Arc<Database>, actor: &str, date: DateTime<FixedOffset>) -> MutationService {
    let mut policy = MutationPolicy::full();
    policy.allow_note_writes = true;
    policy.read.allow_task_notes = true;
    MutationService::new(
        db.clone(),
        ExecutionContext {
            actor: Actor {
                id: actor.into(),
                kind: ActorKind::Cli,
            },
            workspace_id: "local".into(),
            timezone: "Australia/Brisbane".into(),
            policy,
        },
        Arc::new(StaticClock(date)),
    )
}

fn fixture() -> (tempfile::TempDir, Arc<Database>) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(dir.path(), false, now().date_naive()).unwrap());
    (dir, db)
}

fn request(db: &Database, operations: Value) -> MutationRequest {
    let generation: String = db
        .with_connection(|c| {
            c.query_row("SELECT generation FROM workspace_metadata", [], |r| {
                r.get(0)
            })
        })
        .unwrap();
    MutationRequest {
        api_version: 1,
        request_id: format!("{}-preview", now().timestamp()),
        generation,
        operations: serde_json::from_value(operations).unwrap(),
    }
}

#[test]
fn preview_does_not_write_and_generated_ids_stay_symbolic() -> Result<()> {
    let (_dir, db) = fixture();
    let api = service(&db, "alice", now());
    let req = request(
        &db,
        json!([
            {"op":"create_task","title":"Parent","ref":"root"},
            {"op":"create_task","title":"Child","ref":"sub","parent":{"temp_ref":"root"},
                "schedule":{"horizon":"day","date":"2028-02-29","repeat":"daily"}},
            {"op":"update_task","target":{"temp_ref":"sub"},"notes":"Private contents"},
            {"op":"set_completion","target":{"temp_ref":"sub"},"completed":true}
        ]),
    );
    let writes = || {
        db.with_connection(|c| c.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0)))
    };
    let before = writes()?;
    let preview = api.preview(req.clone())?;
    assert_eq!(before, writes()?);
    assert!(store::load(&db)?.is_empty());
    let wire = serde_json::to_value(&preview).unwrap();
    assert!(wire.get("plan").is_none());
    assert!(!wire.to_string().contains("Private contents"));
    assert_eq!(preview.changes.len(), 3);
    let child = &preview.changes[1];
    assert!(child.notes_changed && child.after.completed);
    assert_eq!(child.operation_indices, [1, 2, 3]);
    assert_eq!(
        child.after.parent.as_ref(),
        Some(&preview.changes[0].target)
    );
    assert_eq!(
        preview.changes[2].target,
        PreviewTarget::Occurrence { operation_index: 3 }
    );
    assert_eq!(
        preview.changes[2].after.period_start,
        now().date_naive().succ_opt()
    );
    let applied = api.apply_preview(preview.plan)?;
    let tasks = store::load(&db)?;
    assert_eq!(tasks.len(), 3);
    for (visible, item) in preview.changes.iter().zip(&tasks) {
        assert_eq!(visible.after.title, item.title);
        assert_eq!(visible.after.completed, item.done);
        assert_eq!(visible.after.period_start, item.period);
    }
    assert_eq!(
        applied.change_set.operations[3].occurrence.unwrap().0,
        tasks[2].id
    );
    assert_eq!(
        api.preview(req).err().unwrap().code,
        Code::IdempotencyConflict
    );
    Ok(())
}

#[test]
fn approval_requires_original_actor_clock_and_workspace_state() -> Result<()> {
    let (_dir, db) = fixture();
    let api = service(&db, "alice", now());
    let req = request(&db, json!([{"op":"create_task","title":"One"}]));
    for other in [
        service(&db, "bob", now()),
        service(&db, "alice", now() + chrono::Duration::days(1)),
        service(
            &db,
            "alice",
            now().with_timezone(&FixedOffset::east_opt(9 * 3600).unwrap()),
        ),
    ] {
        let plan = api.preview(req.clone())?.plan;
        assert_eq!(
            other.apply_preview(plan).unwrap_err().code,
            Code::PreviewStale
        );
    }
    let plan = api.preview(req)?.plan;
    store::commit(&db, Change::Project(3, Some("Changed".into())))?;
    assert_eq!(
        api.apply_preview(plan).unwrap_err().code,
        Code::PreviewStale
    );
    assert!(store::load(&db)?.is_empty());
    Ok(())
}

#[test]
fn warnings_exclude_archived_tasks_and_redact_hidden_parents() -> Result<()> {
    let (_dir, db) = fixture();
    let api = service(&db, "alice", now());
    store::commit(&db, Change::Project(8, Some("Secret".into())))?;
    let add = |project, parent: Option<i64>| {
        store::commit(
            &db,
            Change::Create {
                title: if parent.is_some() { "Child" } else { "Meeting" }.into(),
                place: Placement::new(Horizon::Today, now().date_naive()),
                parent,
                project,
                schedule: Schedule {
                    block: if parent.is_none() {
                        Some((600, 660))
                    } else {
                        None
                    },
                    ..Schedule::default()
                },
            },
        )
    };
    let hidden = add(Some((8, None)), None)?.created.unwrap();
    let child = add(None, Some(hidden))?.created.unwrap();
    store::commit(&db, Change::Organise(8, false, true))?;
    let rev: i64 = db.with_connection(|c| {
        c.query_row(
            "SELECT revision FROM task_revisions WHERE task_id=?1",
            [child],
            |r| r.get(0),
        )
    })?;
    let req = request(
        &db,
        json!([
            {"op":"create_task","title":"Meeting","schedule":{"horizon":"day","date":"2028-02-29","start":"10:30","end":"11:30"}},
            {"op":"set_priority","target":{"id":child.to_string(),"expected_revision":rev.to_string()},"priority":true}
        ]),
    );
    let preview = api.preview(req.clone())?;
    assert!(preview.warnings.is_empty());
    assert!(preview.changes[1].before.as_ref().unwrap().parent.is_none());
    assert!(preview.changes[1].after.parent.is_none());
    store::commit(&db, Change::Organise(8, false, false))?;
    let preview = api.preview(req)?;
    assert!(
        preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DuplicateTitle)
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::Overlap)
    );
    Ok(())
}

#[test]
fn rescheduling_warns_about_discarded_fields_and_deadline_overrun() -> Result<()> {
    let (_dir, db) = fixture();
    let api = service(&db, "alice", now());
    let id = store::commit(
        &db,
        Change::Create {
            title: "Review".into(),
            place: Placement::new(Horizon::Today, now().date_naive()),
            parent: None,
            project: None,
            schedule: Schedule {
                repeat: horizons_core::domain::Repeat::Monthly,
                block: Some((600, 660)),
                ..Schedule::default()
            },
        },
    )?
    .created
    .unwrap();
    let rev: i64 = db.with_connection(|c| {
        c.query_row(
            "SELECT revision FROM task_revisions WHERE task_id=?1",
            [id],
            |r| r.get(0),
        )
    })?;
    let target = json!({"id":id.to_string(),"expected_revision":rev.to_string()});
    let req = request(
        &db,
        json!([
            {"op":"set_schedule","target":target,"schedule":{"horizon":"day","date":"2028-03-02","repeat":"off"}},
            {"op":"set_deadline","target":target,"deadline":"2028-02-28"}
        ]),
    );
    let preview = api.preview(req)?;
    for kind in [
        WarningKind::DeadlineOverrun,
        WarningKind::InPast,
        WarningKind::TimeCleared,
        WarningKind::RecurrenceCleared,
    ] {
        assert!(preview.warnings.iter().any(|w| w.kind == kind), "{kind:?}");
    }
    assert_eq!(preview.changes.len(), 1);
    let change = &preview.changes[0];
    assert!(change.before.as_ref().unwrap().block.is_some());
    assert!(change.after.block.is_none());
    assert_eq!(change.after.repeat, Cadence::Off);
    Ok(())
}
