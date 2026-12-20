use horizons_core::{
    domain::{Change, Horizon, Placement, Schedule},
    service::*,
    store,
};
use serde_json::{from_value, json, to_value};
use std::sync::Arc;

#[test]
fn wire_ids_errors_and_page_boundaries() {
    let id = TaskId(i64::MAX);
    assert_eq!(to_value(id).unwrap(), json!("9223372036854775807"));
    assert_eq!(from_value::<TaskId>(to_value(id).unwrap()).unwrap(), id);
    for bad in [
        json!(7),
        json!("01"),
        json!("0"),
        json!("-1"),
        json!("+3"),
        json!("9223372036854775808"),
    ] {
        assert!(from_value::<TaskId>(bad).is_err());
    }
    assert_eq!(from_value::<ColumnId>(json!("0")).unwrap(), ColumnId(0));
    assert!(from_value::<TaskFilter>(json!({"allow_task_notes":true})).is_err());
    let response: Response<()> = Err(ServiceError::StorageError).into();
    assert_eq!(
        to_value(response).unwrap(),
        json!({
            "api_version":1,"error":{"code":"storage_error","message":"Unable to read the planner.","retryable":false}
        })
    );
    let page = Page::new(
        vec![1, 2],
        PageRequest {
            offset: usize::MAX,
            limit: 1,
        },
    )
    .unwrap();
    assert_eq!(page.total, 2);
    assert!(page.items.is_empty() && !page.has_more);
    assert!(
        PageRequest {
            offset: 0,
            limit: 101
        }
        .validate()
        .is_err()
    );
}

#[test]
fn snapshot_is_stable_and_hidden_links_do_not_leak() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2026-12-20".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let service = HorizonsService::new(
        db.clone(),
        QueryContext {
            reference_date: day,
            timezone: "Australia/Brisbane".into(),
        },
        AccessPolicy::default(),
    );
    let before = service.snapshot().unwrap();
    let save = |change| store::commit(&db, change).unwrap();
    save(Change::Project(10, Some("Archive".into())));
    let add = |title: &str, parent, project| {
        save(Change::Create {
            title: title.into(),
            place: Placement::new(Horizon::Inbox, day),
            parent,
            schedule: Schedule::default(),
            project,
        })
        .created
        .unwrap()
    };
    let root = add("Review", None, None);
    let hidden = add("Hidden", Some(root), Some((10, None)));
    let leaf = add("Leaf", Some(hidden), None);
    save(Change::Organise(10, false, true));
    assert_eq!(before.list_tasks(Default::default()).unwrap().total, 0);
    let tasks = service.list_tasks(Default::default()).unwrap();
    assert_eq!(tasks.total, 2);
    assert_eq!(
        tasks
            .items
            .iter()
            .find(|t| t.id == TaskId(root))
            .unwrap()
            .progress
            .total,
        0
    );
    assert_eq!(
        tasks
            .items
            .iter()
            .find(|t| t.id == TaskId(leaf))
            .unwrap()
            .parent_id,
        None
    );
    let details = |id| {
        service.get_task(GetTaskRequest {
            id: TaskId(id),
            include_notes: false,
        })
    };
    assert!(details(root).unwrap().child_ids.is_empty());
    assert!(details(leaf).unwrap().parent_title.is_none());
    assert!(matches!(
        details(hidden),
        Err(ServiceError::TaskNotFound(_))
    ));
    let context = service.context(Default::default()).unwrap();
    let json = to_value(Response::from(Ok(context))).unwrap();
    assert_eq!(json["api_version"], 1);
    assert_eq!(
        json["data"]["tasks"][root.to_string()],
        json!({"title":"Review","horizon":"inbox"})
    );
    assert!(!json.to_string().contains(&hidden.to_string()));

    // Deleting the board keeps the task, without exposing its old project or column.
    save(Change::Organise(10, false, false));
    save(Change::Project(10, None));
    let kept = details(hidden).unwrap();
    assert_eq!(kept.task.project_id, None);
    assert_eq!(kept.task.column_id, None);
    assert_eq!(kept.task.parent_id, Some(TaskId(root)));
    assert_eq!(details(root).unwrap().child_ids, vec![TaskId(hidden)]);
    assert_eq!(details(leaf).unwrap().task.parent_id, Some(TaskId(hidden)));
    assert_eq!(service.list_tasks(Default::default()).unwrap().total, 3);
    assert!(matches!(details(0), Err(ServiceError::InvalidId)));
    assert!(matches!(
        service.context(ContextRequest {
            scope: ContextScope::Project(ProjectId(0)),
            ..Default::default()
        }),
        Err(ServiceError::InvalidId)
    ));
}

#[test]
fn summary_contract_and_read_only_connection() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let id = store::commit(
        &db,
        Change::Create {
            title: "Interview".into(),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            schedule: Schedule {
                block: Some((540, 600)),
                ..Default::default()
            },
            project: None,
        },
    )
    .unwrap()
    .created
    .unwrap();
    db.with_connection(|c| c.execute_batch("PRAGMA query_only = ON"))
        .unwrap();
    let service = HorizonsService::new(
        db,
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    let page = service.list_tasks(Default::default()).unwrap();
    assert_eq!(
        to_value(Response::from(Ok(page))).unwrap(),
        json!({
            "api_version":1,"data":{"items":[{
                "id":id.to_string(),"title":"Interview","horizon":"day","period_start":"2028-02-29",
                "scheduled_start":"2028-02-29","scheduled_end":"2028-02-29","deadline":null,
                "block":{"start":"09:00","end":"10:00"},"priority":false,"completed":false,
                "project_id":null,"column_id":null,"parent_id":null,"tags":[],"progress":{"completed":0,"total":0}
            }],"total":1,"limit":25,"offset":0,"has_more":false}
        })
    );
    assert_eq!(service.today().unwrap().scheduled_minutes, 60);
}

#[test]
fn malformed_storage_returns_a_redacted_error() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    db.with_connection(|c| {
        c.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE placements SET lane=99;")
    })
    .unwrap();
    let service = HorizonsService::new(
        db,
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    assert!(matches!(service.today(), Err(ServiceError::StorageError)));
}
