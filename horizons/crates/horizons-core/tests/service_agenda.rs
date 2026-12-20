use chrono::NaiveDate;
use horizons_core::{
    domain::{Change, Horizon, Placement, Schedule},
    service::*,
    store,
};
use std::sync::Arc;

#[test]
fn spans_deadlines_and_completions_match_today_and_agenda() {
    let dir = tempfile::tempdir().unwrap();
    let date: NaiveDate = "2026-12-20".parse().unwrap();
    let yesterday = date.pred_opt().unwrap();
    let tomorrow = date.succ_opt().unwrap();
    let db = Arc::new(store::open(dir.path(), false, date).unwrap());
    let create = |title: &str, lane, day, schedule| {
        store::commit(
            &db,
            Change::Create {
                title: title.into(),
                place: Placement::new(lane, day),
                schedule,
                parent: None,
                project: None,
            },
        )
        .unwrap()
        .created
        .unwrap()
    };
    let span = create(
        "Span",
        Horizon::Today,
        yesterday,
        Schedule {
            extra_days: 2,
            ..Default::default()
        },
    );
    store::commit(&db, Change::Deadline(span, Some(date))).unwrap();
    let due = create("Due", Horizon::Week, date, Schedule::default());
    store::commit(&db, Change::Deadline(due, Some(date))).unwrap();
    store::commit(&db, Change::Priority(due, true)).unwrap();
    create("Late", Horizon::Today, yesterday, Schedule::default());
    for start in [750, 600] {
        create(
            "Block",
            Horizon::Today,
            date,
            Schedule {
                block: Some((start, start + 30)),
                ..Default::default()
            },
        );
    }
    let done = create("Done", Horizon::Today, date, Schedule::default());
    store::commit(&db, Change::Complete(done, true)).unwrap();
    store::commit(&db, Change::RestoreCompletion(done, Some(date))).unwrap();
    let service = HorizonsService::new(
        db,
        QueryContext {
            reference_date: date,
            timezone: "UTC".into(),
        },
        AccessPolicy::default(),
    );
    let today = service.today().unwrap();
    assert_eq!(
        (
            today.planned_count,
            today.completed_count,
            today.scheduled_minutes
        ),
        (6, 1, 60)
    );
    assert_eq!(today.completed[0].id, TaskId(done));
    assert_eq!(today.overdue[0].title, "Late");
    assert_eq!(today.other[0].id, TaskId(span));
    assert_eq!(today.priority[0].id, TaskId(due));
    assert_eq!(today.timed[0].block.as_ref().unwrap().start_minute, 600);
    let times = serde_json::to_value(&today.timed[0].block).unwrap();
    assert_eq!(times["start"], "10:00");
    assert_eq!(times["end"], "10:30");
    let request = || AgendaRequest {
        range: DateRange {
            start: date,
            end: date,
        },
        include_completed: false,
        include_overdue: false,
    };
    let entries = service.agenda(request()).unwrap().entries;
    assert_eq!(entries.len(), 4);
    let entry = entries.iter().find(|e| e.task.id == TaskId(span)).unwrap();
    assert!(entry.scheduled_in_range && entry.deadline_in_range && !entry.overdue);
    let entry = entries.iter().find(|e| e.task.id == TaskId(due)).unwrap();
    assert!(entry.deadline_in_range && !entry.scheduled_in_range);
    let all = service
        .agenda(AgendaRequest {
            include_completed: true,
            include_overdue: true,
            ..request()
        })
        .unwrap();
    assert_eq!(all.entries.len(), 6);
    let last = service
        .agenda(AgendaRequest {
            range: DateRange {
                start: tomorrow,
                end: tomorrow,
            },
            ..request()
        })
        .unwrap();
    assert_eq!(last.entries.len(), 1);
    assert!(!last.entries[0].deadline_in_range);
    let invalid = AgendaRequest {
        range: DateRange {
            start: tomorrow,
            end: date,
        },
        ..request()
    };
    assert_eq!(
        service.agenda(invalid).unwrap_err(),
        ServiceError::InvalidDateRange
    );
}
