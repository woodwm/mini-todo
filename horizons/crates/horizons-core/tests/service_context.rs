use chrono::NaiveDate;
use horizons_core::{
    domain::{Change, Horizon, Placement, Schedule},
    service::*,
    store,
};
use std::sync::Arc;

#[test]
fn context_counts_before_budgets_and_keeps_titles_unique() {
    let dir = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2026-12-20".parse().unwrap(); // Sunday
    let db = Arc::new(store::open(dir.path(), false, day).unwrap());
    store::commit(&db, Change::Project(1, Some("Project".into()))).unwrap();
    let create = |title: &str, lane, date, project| {
        store::commit(
            &db,
            Change::Create {
                title: title.into(),
                place: Placement::new(lane, date),
                schedule: Schedule::default(),
                parent: None,
                project,
            },
        )
        .unwrap()
        .created
        .unwrap()
    };
    let id = create("🌳中文", Horizon::Today, day, Some((1, None)));
    store::commit(
        &db,
        Change::Details(
            id,
            "🌳中文".into(),
            "private note".into(),
            "private tag".into(),
        ),
    )
    .unwrap();
    store::commit(&db, Change::Priority(id, true)).unwrap();
    store::commit(&db, Change::Deadline(id, Some(day))).unwrap();
    create("Inbox", Horizon::Inbox, day, None);
    let goal = create("This week", Horizon::Week, day, None);
    store::commit(&db, Change::Link(id, Some(goal))).unwrap();
    let done = create("Completed", Horizon::Inbox, day, Some((1, None)));
    store::commit(&db, Change::Complete(done, true)).unwrap();
    store::commit(&db, Change::RestoreCompletion(done, day.pred_opt())).unwrap();
    create("Monday", Horizon::Today, day.succ_opt().unwrap(), None);
    create(
        "January",
        Horizon::Today,
        "2027-01-01".parse().unwrap(),
        None,
    );
    let snapshot = HorizonsService::new(
        db,
        QueryContext {
            reference_date: day,
            timezone: "UTC".into(),
        },
        AccessPolicy {
            allow_task_notes: true,
            ..Default::default()
        },
    )
    .snapshot()
    .unwrap();
    let get = |scope| {
        snapshot
            .context(ContextRequest {
                scope,
                ..Default::default()
            })
            .unwrap()
    };
    let today = get(ContextScope::Today);
    assert_eq!(today.total, 3);
    assert_eq!(today.completed_count, 0);
    assert_eq!(today.reference_date, day);
    assert_eq!(today.timezone, "UTC");
    assert_eq!(today.tasks[&TaskId(id)].parent_id, Some(TaskId(goal)));
    assert_eq!(get(ContextScope::Week).completed_count, 1);
    assert_eq!(get(ContextScope::Project(ProjectId(1))).completed_count, 1);
    assert_eq!(today.tasks.len(), 3);
    assert_eq!(today.priorities.ids, [TaskId(id)]);
    assert_eq!(today.scheduled.ids, today.priorities.ids);
    assert_eq!(today.deadlines.ids, today.priorities.ids);
    assert_eq!(today.goals.total, 1);
    let json = serde_json::to_string(&today).unwrap();
    assert_eq!(json.matches("🌳中文").count(), 1);
    assert!(!json.contains("private"));
    assert_eq!(
        json,
        serde_json::to_string(&get(ContextScope::Today)).unwrap()
    );
    assert_eq!(get(ContextScope::Week).total, 3);
    assert_eq!(get(ContextScope::Month).total, 4);
    assert_eq!(get(ContextScope::Year).total, 4);
    assert_eq!(get(ContextScope::Project(ProjectId(1))).total, 1);
    let budget = |max_tasks, max_text_chars| {
        snapshot.context(ContextRequest {
            budget: ContextBudget {
                max_tasks,
                max_text_chars,
            },
            ..Default::default()
        })
    };
    let one = budget(1, 200).unwrap();
    assert!(one.truncated && one.tasks.len() == 1);
    assert_eq!(one.total, today.total);
    assert_eq!(one.inbox.total, 1);
    assert!(one.inbox.ids.is_empty());
    let short = budget(10, 2).unwrap();
    assert_eq!(short.tasks[&TaskId(id)].title, "🌳中");
    assert!(short.truncated);
    assert_eq!(budget(0, 200).unwrap_err(), ServiceError::InvalidBudget);
    assert_eq!(budget(1, 20_001).unwrap_err(), ServiceError::InvalidBudget);
}
