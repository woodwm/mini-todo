use horizons_core::{
    domain::{Change, Horizon, Placement, Repeat, Schedule},
    mutation::*,
    service::{AccessPolicy, GetTaskRequest, HorizonsService, QueryContext, TaskId},
    store,
};
use std::sync::Arc;

#[test]
fn completing_a_recurring_subtask_checks_inherited_permissions_before_any_write() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    store::commit(&db, Change::Project(1, Some("Hidden".into()))).unwrap();
    let create = |parent, project| {
        store::commit(
            &db,
            Change::Create {
                title: "Recurring".into(),
                place: Placement::new(Horizon::Today, day),
                schedule: Schedule {
                    repeat: Repeat::Daily,
                    ..Default::default()
                },
                parent,
                project,
            },
        )
        .unwrap()
        .created
        .unwrap()
    };
    let parent = create(None, Some((1, None)));
    let child = create(Some(parent), None);
    store::commit(&db, Change::Organise(1, false, true)).unwrap();

    let reader = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    let id = TaskId(child);
    let version = reader
        .versioned_task(GetTaskRequest {
            id,
            include_notes: false,
        })
        .unwrap();
    assert_eq!(version.data.task.parent_id, None);
    let target = Target::Existing {
        id,
        expected_revision: version.revision,
    };
    let submit = |policy, op| {
        let context = ExecutionContext {
            actor: Actor {
                id: "user".into(),
                kind: ActorKind::Cli,
            },
            workspace_id: "local".into(),
            policy,
            timezone: "UTC".into(),
        };
        MutationService::new(db.clone(), context, Arc::new(LocalClock)).apply(MutationRequest {
            api_version: 1,
            generation: version.generation.clone(),
            request_id: format!("{}-policy", chrono::Utc::now().timestamp()),
            operations: vec![op],
        })
    };
    let complete = || Operation::SetCompletion {
        target: target.clone(),
        completed: true,
    };
    let unlink = Operation::SetParent {
        target: target.clone(),
        parent: None,
    };
    for op in [complete(), unlink] {
        let err = submit(MutationPolicy::full(), op).unwrap_err();
        assert_eq!(err.code, Code::TaskNotFound);
        assert_eq!(err.operation_index, Some(0));
    }
    store::commit(&db, Change::Organise(1, false, false)).unwrap();
    for policy in [
        MutationPolicy::planner(),
        MutationPolicy {
            allow_create: false,
            ..MutationPolicy::full()
        },
        MutationPolicy {
            allow_schedule: false,
            ..MutationPolicy::full()
        },
    ] {
        assert_eq!(
            submit(policy, complete()).unwrap_err().code,
            Code::PermissionDenied
        );
    }
    let tasks = store::load(&db).unwrap();
    assert_eq!(tasks.len(), 2);
    assert!(tasks.iter().all(|i| !i.done));
    let result = submit(MutationPolicy::full(), complete()).unwrap();
    assert!(result.change_set.operations[0].occurrence.is_some());
    assert_eq!(store::load(&db).unwrap().len(), 3);
}
