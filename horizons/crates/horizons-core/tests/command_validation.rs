use horizons_core::{
    domain::{Change, Horizon, Placement, Repeat, Schedule},
    store::{commit, load, open},
};

fn create(place: Placement, parent: Option<i64>) -> Change {
    Change::Create {
        title: "Task".into(),
        place,
        parent,
        schedule: Schedule::default(),
        project: None,
    }
}

#[test]
fn missing_and_trashed_targets_fail_even_when_values_look_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let place = Placement::new(Horizon::Inbox, day);
    // A failed batch must roll back insertions as well as edits to existing rows.
    let batch = Change::Batch(vec![create(place, None), Change::Complete(i64::MAX, true)]);
    assert!(commit(&db, batch).is_err());
    assert!(load(&db).unwrap().is_empty());

    let active = commit(&db, create(place, None)).unwrap().created.unwrap();
    let deleted = commit(&db, create(place, None)).unwrap().created.unwrap();
    commit(&db, Change::Delete(deleted)).unwrap();
    for id in [i64::MAX, deleted] {
        assert!(horizons_core::store::autosave(&db, id, "Late edit", "", "").is_err());
        for change in [
            Change::Complete(id, false),
            Change::Priority(id, false),
            Change::Deadline(id, None),
            Change::Details(id, "Task".into(), String::new(), String::new()),
            Change::Edit(id, "Task".into(), place, Schedule::default()),
            Change::Assign(id, None),
            Change::Link(id, None),
            Change::Link(active, Some(id)),
            create(place, Some(id)),
            Change::Order(vec![active, id]),
        ] {
            assert!(
                commit(
                    &db,
                    Change::Batch(vec![Change::Priority(active, true), change])
                )
                .is_err()
            );
            assert!(!load(&db).unwrap()[0].priority);
        }
    }
}

#[test]
fn noops_use_normalized_stored_values_and_leave_rows_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let week = Placement::new(Horizon::Week, day);
    commit(&db, Change::Project(9, Some("Board".into()))).unwrap();
    let parent = commit(&db, create(week, None)).unwrap().created.unwrap();
    let id = commit(&db, create(week, Some(parent)))
        .unwrap()
        .created
        .unwrap();
    commit(&db, Change::Assign(id, Some((9, Some(0))))).unwrap();
    let writes = || {
        db.with_connection(|c| c.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0)))
            .unwrap()
    };
    let before = writes();
    let saved = commit(
        &db,
        Change::Batch(vec![
            Change::Complete(id, false),
            Change::Priority(id, false),
            Change::Link(id, Some(parent)),
            Change::Assign(id, Some((9, None))),
            Change::Deadline(id, None),
            Change::Details(id, "Task".into(), String::new(), String::new()),
            Change::Edit(
                id,
                "Task".into(),
                week,
                Schedule {
                    repeat: Repeat::Weekly,
                    ..Default::default()
                },
            ),
            Change::PeriodNote(week, String::new(), "  ".into()),
            Change::Order(vec![parent, id]),
        ]),
    )
    .unwrap();
    assert_eq!(writes(), before);
    assert_eq!(saved.outcomes.len(), 9);
    assert!(
        saved
            .outcomes
            .iter()
            .all(|o| !o.changed && o.created.is_none() && o.occurrence.is_none())
    );
}

#[test]
fn mixed_batch_sees_earlier_writes_and_detects_span_changes() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let place = Placement::new(Horizon::Today, day);
    let id = commit(&db, create(place, None)).unwrap().created.unwrap();
    let span = Change::Edit(
        id,
        "Task".into(),
        place,
        Schedule {
            extra_days: 2,
            ..Default::default()
        },
    );
    let saved = commit(
        &db,
        Change::Batch(vec![
            span.clone(),
            span,
            Change::Deadline(id, Some(day)),
            Change::Deadline(id, Some(day)),
            Change::Deadline(id, None),
        ]),
    )
    .unwrap();
    assert_eq!(
        saved.outcomes.iter().map(|o| o.changed).collect::<Vec<_>>(),
        [true, false, true, false, true]
    );
    assert_eq!(saved.items[0].schedule.extra_days, 2);
    assert_eq!(saved.items[0].deadline, None);
}

#[test]
fn deleted_board_can_be_inherited_or_restored_but_not_selected_for_new_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let place = Placement::new(Horizon::Inbox, day);
    let board = Some((9, Some(0)));
    commit(&db, Change::Project(9, Some("Work".into()))).unwrap();
    let add = |parent| {
        commit(
            &db,
            Change::Create {
                title: "Task".into(),
                place,
                parent,
                schedule: Schedule::default(),
                project: board,
            },
        )
    };
    let parent = add(None).unwrap().created.unwrap();
    commit(&db, Change::Project(9, None)).unwrap();
    assert!(add(None).is_err());
    let child = add(Some(parent)).unwrap().created.unwrap();
    commit(&db, Change::Assign(child, None)).unwrap();
    commit(&db, Change::Assign(child, board)).unwrap();
    let restored = commit(&db, Change::Project(9, Some("Work".into()))).unwrap();
    assert_eq!(
        restored
            .items
            .iter()
            .filter(|item| item.project == Some(9))
            .count(),
        2
    );
}
