use chrono::NaiveDate;
use horizons_core::{
    domain::{Change, Horizon, Placement, Repeat, Schedule},
    service::*,
    store,
};
use std::sync::Arc;

fn fixture(notes: bool) -> (tempfile::TempDir, HorizonsService, TaskId, TaskId) {
    let dir = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let save = |c| store::commit(&db, c).unwrap().created;
    save(Change::Project(10, Some("Research".into())));
    let parent = save(Change::Create {
        title: "Write".into(),
        place: Placement::new(Horizon::Today, day.pred_opt().unwrap()),
        parent: None,
        schedule: Schedule {
            extra_days: 2,
            ..Default::default()
        },
        project: Some((10, None)),
    })
    .unwrap();
    let child = save(Change::Create {
        title: "Draft".into(),
        place: Placement::new(Horizon::Today, day),
        parent: Some(parent),
        schedule: Schedule {
            repeat: Repeat::Monthly,
            anchor: Some(31),
            block: Some((540, 1440)),
            extra_days: 0,
        },
        project: Some((10, None)),
    })
    .unwrap();
    save(Change::Priority(child, true));
    save(Change::Deadline(child, day.pred_opt()));
    save(Change::Details(
        child,
        "Draft".into(),
        "secret #private".into(),
        "Work, 校园".into(),
    ));
    let service = HorizonsService::new(
        db,
        QueryContext {
            reference_date: day,
            timezone: "Australia/Brisbane".into(),
        },
        AccessPolicy {
            allow_task_notes: notes,
            ..Default::default()
        },
    );
    (dir, service, TaskId(parent), TaskId(child))
}

#[test]
fn task_detail_preserves_schedule_and_links() {
    let (_dir, service, parent, child) = fixture(false);
    let detail = |id| {
        service
            .get_task(GetTaskRequest {
                id,
                include_notes: false,
            })
            .unwrap()
    };
    assert_eq!(detail(parent).child_ids, vec![child]);
    let item = detail(child);
    assert_eq!(item.task.parent_id, Some(parent));
    assert_eq!(item.parent_title.as_deref(), Some("Write"));
    assert_eq!(item.project_name.as_deref(), Some("Research"));
    assert_eq!(item.column_name.as_deref(), Some("To do"));
    assert_eq!(item.task.column_id, Some(ColumnId(0)));
    assert!(matches!(item.repeat, RepeatRule::Monthly));
    assert_eq!(item.anchor, Some(31));
    assert_eq!(
        serde_json::to_value(item.task.block.unwrap()).unwrap(),
        serde_json::json!({"start":"09:00","end":"24:00"})
    );
    let missing = TaskId(i64::MAX);
    assert_eq!(
        service
            .get_task(GetTaskRequest {
                id: missing,
                include_notes: false
            })
            .unwrap_err(),
        ServiceError::TaskNotFound(missing)
    );
}

#[test]
fn filters_overlap_spans_and_sort_before_paging() {
    let (_dir, service, parent, child) = fixture(false);
    let day = "2028-02-29".parse().unwrap();
    let today = DateRange {
        start: day,
        end: day,
    };
    let page = service
        .list_tasks(TaskFilter {
            scheduled: Some(today),
            sort: TaskSort::Deadline,
            page: PageRequest {
                limit: 1,
                offset: 0,
            },
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page.total, 2);
    assert!(page.has_more);
    assert_eq!(page.items[0].id, child);
    let list = service
        .list_tasks(TaskFilter {
            parent_id: Some(parent),
            project_id: Some(ProjectId(10)),
            overdue: Some(true),
            priority: Some(true),
            completed: Some(false),
            tags: vec!["#work".into(), "校园".into()],
            period: Some(today),
            horizon: Some(ApiHorizon::Day),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(list.total, 1);
    assert_eq!(list.items[0].id, child);
    assert_eq!(
        service
            .list_tasks(TaskFilter {
                deadline: Some(today),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        service
            .list_tasks(TaskFilter {
                tags: vec!["#".into()],
                ..Default::default()
            })
            .unwrap_err(),
        ServiceError::InvalidFilter
    );
}

#[test]
fn note_matching_and_output_require_both_permission_and_opt_in() {
    for allowed in [false, true] {
        let (_dir, service, _, child) = fixture(allowed);
        // Reuse a populated snapshot so opt-out is tested even when notes were loaded.
        let snapshot = service.snapshot().unwrap();
        let search = |query: &str, include_notes| {
            snapshot.search_tasks(SearchRequest {
                query: query.into(),
                include_notes,
                page: PageRequest::default(),
            })
        };
        let get = |include_notes| {
            service.get_task(GetTaskRequest {
                id: child,
                include_notes,
            })
        };
        assert_eq!(
            search("board:research #work is:starred when:overdue", false)
                .unwrap()
                .total,
            1
        );
        assert_eq!(search("secret", false).unwrap().total, 0);
        assert_eq!(search("#private", false).unwrap().total, 0);
        assert!(
            serde_json::to_value(get(false).unwrap())
                .unwrap()
                .get("notes")
                .is_none()
        );
        if allowed {
            let found = search("#private", true).unwrap();
            assert_eq!(found.total, 1);
            assert!(!serde_json::to_string(&found).unwrap().contains("secret"));
            assert_eq!(get(true).unwrap().notes.as_deref(), Some("secret #private"));
        } else {
            assert_eq!(
                search("secret", true).unwrap_err(),
                ServiceError::PermissionDenied
            );
            assert_eq!(get(true).unwrap_err(), ServiceError::PermissionDenied);
        }
    }
}
