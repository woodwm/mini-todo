use super::*;
use horizons_core::{
    mutation::{
        Actor, ActorKind, Code, ExecutionContext, LocalClock, MutationPolicy, MutationRequest,
        MutationService,
    },
    service::{AccessPolicy, GetTaskRequest, HorizonsService, ProjectId, QueryContext},
};
use serde_json::json;

// A service write before startup must load like any other card. The desktop
// owns the live board; the service must reject stale commands, even after Undo.
#[::core::prelude::v1::test]
fn desktop_autosave_and_undo_invalidate_old_agent_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    store::commit(&db, Change::Project(42, Some("Writing".into()))).unwrap();
    let reads = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: day,
            timezone: "Local".into(),
        },
        AccessPolicy::default(),
    );
    let board = reads.versioned_project(ProjectId(42)).unwrap();
    let service = MutationService::new(
        db.clone(),
        ExecutionContext {
            workspace_id: "demo".into(),
            actor: Actor {
                id: "test".into(),
                kind: ActorKind::Cli,
            },
            policy: MutationPolicy::planner(),
            timezone: "Local".into(),
        },
        Arc::new(LocalClock),
    );
    let request = |nonce: &str, op| MutationRequest {
        api_version: 1,
        request_id: format!("{}-{nonce}", Local::now().timestamp()),
        generation: board.generation.clone(),
        operations: vec![serde_json::from_value(op).unwrap()],
    };
    let result = service
        .apply(request(
            "start",
            json!({
                "op":"create_task", "title":"Review",
                "schedule":{"horizon":"day","date":day,"repeat":"weekly"},
                "project":{"id":"42","expected_revision":board.revision}
            }),
        ))
        .unwrap();
    let id = result.change_set.operations[0].task_id;
    let task = || {
        reads
            .versioned_task(GetTaskRequest {
                id,
                include_notes: false,
            })
            .unwrap()
    };
    let original = task();
    let stale = request(
        "star",
        json!({
            "op":"set_priority","priority":true,
            "target":{"id":id,"expected_revision":original.revision}
        }),
    );

    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| {
        Board::new(
            db.clone(),
            store::load(&db).unwrap(),
            store::load_projects(&db).unwrap(),
            true,
            w,
            cx,
        )
    });
    win.update(&mut app, |b, w, cx| {
        assert!(!b.commands.can_undo());
        assert_eq!(b.item(id.0).project, Some(42));
        b.open(Panel::Inspect(id.0, None), point(px(20.), px(80.)), cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |input, cx| input.set_value("Edited", w, cx));
        b.start_autosave(cx);
    })
    .unwrap();
    app.run_until_parked();
    let edited = task();
    assert_eq!(edited.data.task.title, "Edited");
    assert_ne!(edited.revision, original.revision);
    assert_eq!(
        service.apply(stale.clone()).unwrap_err().code,
        Code::RevisionConflict
    );

    win.update(&mut app, |b, _, cx| {
        b.save_details(cx);
        assert_eq!(b.commands.labels().len(), 1);
        b.write(
            Change::Batch(vec![
                Change::Priority(id.0, false),
                Change::Complete(id.0, true),
            ]),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.commands.labels().len(), 2);
        assert_eq!(b.items.len(), 2);
        let next = b.items.iter().find(|i| i.id != id.0).unwrap();
        assert_eq!(next.project, Some(42));
        assert_eq!(next.title, "Edited");
        assert_eq!(next.period, Some(day + Duration::days(7)));
        b.panel = Some(Panel::UndoHistory(2));
        b.confirm_history(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert!(!b.commands.can_undo());
        assert_eq!(b.items.len(), 1);
        assert_eq!(b.item(id.0).title, "Review");
        assert!(!b.item(id.0).done);
    })
    .unwrap();
    let restored = task();
    assert_ne!(restored.revision, original.revision);
    assert_ne!(restored.revision, edited.revision);
    assert_eq!(
        service.apply(stale).unwrap_err().code,
        Code::RevisionConflict
    );
    assert!(!task().data.task.priority);
    app.quit();
}
