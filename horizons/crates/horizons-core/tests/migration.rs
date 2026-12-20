//! Revision tracking must cover desktop writes as well as the command service.
use horizons_core::{
    domain::{Change, Horizon, Placement, Repeat, Schedule, workflow},
    store::{autosave, commit, open},
};
use mini_todo_core::Database;
use rusqlite::Result;

fn task(db: &Database, id: i64) -> i64 {
    db.with_connection(|c| {
        c.query_row(
            "SELECT revision FROM task_revisions WHERE task_id=?1",
            [id],
            |r| r.get(0),
        )
    })
    .unwrap()
}

fn project(db: &Database, id: i64) -> i64 {
    db.with_connection(|c| {
        c.query_row(
            "SELECT revision FROM project_revisions WHERE project_id=?1",
            [id],
            |r| r.get(0),
        )
    })
    .unwrap()
}

fn counter(db: &Database) -> i64 {
    db.with_connection(|c| c.query_row("SELECT counter FROM workspace_metadata", [], |r| r.get(0)))
        .unwrap()
}

fn add(db: &Database, parent: Option<i64>, schedule: Schedule) -> i64 {
    commit(
        db,
        Change::Create {
            title: "Draft".into(),
            place: Placement::new(Horizon::Today, "2028-02-29".parse().unwrap()),
            parent,
            project: None,
            schedule,
        },
    )
    .unwrap()
    .created
    .unwrap()
}

#[test]
fn revisions_follow_committed_writes_but_not_noops_or_rolled_back_batches() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let id = add(&db, None, Schedule::default());
    let untouched = add(&db, None, Schedule::default());
    let original = task(&db, untouched);
    let mut rev = task(&db, id);
    autosave(&db, id, "Draft", "Private note", "Work")?;
    assert!(task(&db, id) > rev);
    rev = task(&db, id);
    for change in [
        Change::Priority(id, true),
        Change::Priority(id, false),
        Change::Deadline(id, Some(day)),
        Change::Edit(
            id,
            "Draft".into(),
            Placement::new(Horizon::Today, day),
            Schedule {
                extra_days: 2,
                ..Default::default()
            },
        ),
        Change::Complete(id, true),
        Change::Complete(id, false),
        Change::Delete(id),
        Change::Restore(id, vec![]),
    ] {
        commit(&db, change)?;
        let current = task(&db, id);
        assert!(current > rev && current <= counter(&db));
        rev = current;
    }
    assert_eq!(task(&db, untouched), original);
    let before = counter(&db);
    commit(&db, Change::Complete(id, false))?;
    assert!(
        commit(
            &db,
            Change::Batch(vec![
                Change::Priority(id, true),
                Change::Complete(i64::MAX, true)
            ])
        )
        .is_err()
    );
    assert_eq!(counter(&db), before);
    assert_eq!(task(&db, id), rev);
    commit(&db, Change::RemoveCreated(id))?;
    assert!(
        task(&db, id) > rev,
        "a hard deletion must retain a tombstone"
    );
    Ok(())
}

#[test]
fn child_progress_and_recurrence_invalidate_related_records() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap();
    let parent = add(&db, None, Schedule::default());
    let other = add(&db, None, Schedule::default());
    let before = task(&db, parent);
    let child = add(
        &db,
        Some(parent),
        Schedule {
            repeat: Repeat::Weekly,
            ..Default::default()
        },
    );
    assert!(task(&db, parent) > before);
    let old = task(&db, parent);
    let new = task(&db, other);
    commit(&db, Change::Link(child, Some(other)))?;
    assert!(task(&db, parent) > old);
    assert!(task(&db, other) > new);
    let linked = task(&db, other);
    let next = commit(&db, Change::Complete(child, true))?.created.unwrap();
    assert!(task(&db, other) > linked);
    assert!(task(&db, next) > 0);
    let completed = task(&db, child);
    commit(&db, Change::RemoveCreated(next))?;
    assert!(task(&db, child) > completed);
    let previous = task(&db, other);
    commit(&db, Change::Complete(child, false))?;
    assert!(task(&db, other) > previous);
    let previous = task(&db, other);
    commit(&db, Change::Delete(child))?;
    assert!(task(&db, other) > previous);
    Ok(())
}

#[test]
fn project_revisions_track_renames_layout_and_archiving() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap();
    commit(&db, Change::Project(12, Some("One".into())))?;
    for change in [
        Change::Project(12, Some("Renamed".into())),
        Change::Layout(12, workflow(2), vec![]),
        Change::Organise(12, false, true),
        Change::Project(12, None),
    ] {
        let previous = project(&db, 12);
        commit(&db, change)?;
        let current = project(&db, 12);
        assert!(current > previous && current <= counter(&db));
    }
    Ok(())
}
