use horizons_core::{
    domain::{Change, Horizon, Placement, Schedule, workflow},
    service::*,
    store,
};
use std::sync::Arc;

#[test]
fn project_visibility_requires_permission_and_explicit_archive_filter() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2026-12-20".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    for (id, name) in [(1, "Active"), (2, "Private archive"), (3, "Starred")] {
        store::commit(&db, Change::Project(id, Some(name.into()))).unwrap();
    }
    store::commit(&db, Change::Organise(2, false, true)).unwrap();
    store::commit(&db, Change::Organise(3, true, false)).unwrap();
    let service = |allow_archived_projects| {
        HorizonsService::new(
            db.clone(),
            QueryContext {
                reference_date: day,
                timezone: "UTC".into(),
            },
            AccessPolicy {
                allow_archived_projects,
                ..Default::default()
            },
        )
    };
    let archive_filter = || ProjectFilter {
        include_archived: true,
        ..Default::default()
    };
    let restricted = service(false);
    assert!(matches!(
        restricted.get_project(ProjectId(2)),
        Err(ServiceError::ProjectNotFound(_))
    ));
    assert!(matches!(
        restricted.list_projects(archive_filter()),
        Err(ServiceError::PermissionDenied)
    ));
    let allowed = service(true);
    assert!(allowed.get_project(ProjectId(2)).unwrap().project.archived);
    assert_eq!(allowed.list_projects(archive_filter()).unwrap().total, 3);
    let page = allowed
        .list_projects(ProjectFilter {
            page: PageRequest {
                offset: 0,
                limit: 1,
            },
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page.total, 2);
    assert!(page.has_more);
    assert_eq!(page.items[0].id, ProjectId(3));
    assert_eq!(page.items[0].progress.total, 0);
}

#[test]
fn project_detail_counts_visible_cards_and_preserves_column_order() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2026-12-20".parse().unwrap();
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    let project = 9_007_199_254_740_993;
    store::commit(&db, Change::Project(project, Some("Work".into()))).unwrap();
    let mut columns = workflow(2);
    columns.swap(0, 1);
    store::commit(&db, Change::Layout(project, columns, vec![])).unwrap();
    for n in 0..3 {
        let id = store::commit(
            &db,
            Change::Create {
                title: format!("Card {n}"),
                place: Placement::new(Horizon::Inbox, day),
                schedule: Schedule::default(),
                parent: None,
                // Column 1 was moved to the front. Omission must still differ from zero.
                project: Some(
                    Assignment {
                        project: ProjectId(project),
                        column: (n != 1).then_some(ColumnId(n)),
                    }
                    .target(),
                ),
            },
        )
        .unwrap()
        .created
        .unwrap();
        if n == 1 {
            store::commit(&db, Change::Complete(id, true)).unwrap();
        } else if n == 2 {
            store::commit(&db, Change::Delete(id)).unwrap();
        }
    }
    let service = HorizonsService::new(
        db,
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    let snapshot = service.snapshot().unwrap();
    let detail = snapshot.get_project(ProjectId(project)).unwrap();
    let list = snapshot.list_projects(ProjectFilter::default()).unwrap();
    assert_eq!(list.items[0].progress.completed, 1);
    assert_eq!(list.items[0].progress.total, 2);
    assert_eq!(detail.project.progress.completed, 1);
    assert_eq!(detail.project.progress.total, 2);
    assert_eq!(detail.columns[0].id, ColumnId(1));
    assert_eq!(detail.columns[0].name, "In progress");
    assert_eq!(detail.columns[0].progress.completed, 1);
    assert_eq!(detail.columns[1].progress.total, 1);
    assert_eq!(detail.columns[2].progress.total, 0);
    let json = serde_json::to_value(detail).unwrap();
    assert_eq!(json["id"], project.to_string());
    assert_eq!(json["columns"][1]["id"], "0");
}
