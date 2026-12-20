use super::{commit, load, load_projects, open};
use crate::domain::{Change, Horizon, Placement, Project, Repeat, Schedule, Step, workflow};
use chrono::NaiveDate;
use mini_todo_core::ids;
use rusqlite::Result;

#[test]
fn migrate_board_and_move_cards_without_rescheduling() {
    let root = std::env::temp_dir().join(format!("kanban-test-{}", ids::new_id()));
    let date: NaiveDate = "2027-01-18".parse().unwrap();
    let db = open(&root, false, date).unwrap();
    let schedule = Schedule {
        block: Some((480, 510)),
        repeat: Repeat::Weekly,
        extra_days: 0,
        anchor: None,
    };
    let item = commit(
        &db,
        Change::Create {
            title: "Review".into(),
            place: Placement::new(Horizon::Today, date),
            parent: None,
            schedule,
            project: None,
        },
    )
    .unwrap()
    .created
    .unwrap();
    // Reproduce a v4 project with one assigned, scheduled task.
    db.with_transaction(|tx| -> Result<()> {
        super::tests::remove_v9_schema(tx)?;
        tx.execute_batch(
            "DROP TABLE board_columns;
                ALTER TABLE placements DROP COLUMN board_column;
                ALTER TABLE placements DROP COLUMN deadline;
                ALTER TABLE template_steps DROP COLUMN board_column;
                ALTER TABLE placements DROP COLUMN notes;
                ALTER TABLE placements DROP COLUMN tags;
                DELETE FROM horizons_migrations WHERE version>=5;
                INSERT INTO projects(id,name,style) VALUES (10,'Research',1);
                UPDATE placements SET project=10;",
        )?;
        Ok(())
    })
    .unwrap();
    drop(db);
    let db = open(&root, false, date).unwrap();
    let save = |change| commit(&db, change).unwrap();
    let mut cols = load_projects(&db).unwrap().remove(0).columns;
    assert_eq!(cols.len(), 5);
    assert_eq!(load(&db).unwrap()[0].column, Some(0));
    save(Change::Deadline(item, Some(date)));
    let moved = save(Change::Assign(item, Some((10, Some(2)))));
    assert_eq!(moved.items[0].column, Some(2));
    assert!(!moved.items[0].done);
    cols.swap(0, 2);
    cols[0].color = 5;
    cols[0].collapsed = true;
    cols[0].name = "Drafts".into();
    save(Change::Layout(10, cols.clone(), vec![]));
    let persisted = load_projects(&db).unwrap().remove(0).columns;
    assert_eq!(persisted[0].name, "Drafts");
    assert_eq!(persisted[0].color, 5);
    assert!(persisted[0].collapsed);
    let deleted = save(Change::Layout(10, cols[1..].to_vec(), vec![]));
    assert_eq!(deleted.items[0].column, Some(1));
    save(Change::Layout(10, cols, vec![(item, 2)]));
    assert!(commit(&db, Change::Assign(item, Some((10, Some(99))))).is_err());
    let next = save(Change::Complete(item, true));
    assert_eq!(next.items[1].column, Some(2));
    assert_eq!(next.items[1].deadline, None);
    save(Change::UndoOccurrence(item, next.created.unwrap()));
    drop(db);
    let db = open(&root, false, date).unwrap();
    let items = load(&db).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].column, Some(2));
    assert_eq!(items[0].period, Some(date));
    assert_eq!(items[0].deadline, Some(date));
    assert_eq!(items[0].schedule, schedule);
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn template_snapshot_and_atomic_board_undo() {
    let root = std::env::temp_dir().join(format!("board-test-{}", ids::new_id()));
    let date = "2026-12-19".parse().unwrap();
    let db = open(&root, false, date).unwrap();
    let board = |id| Project {
        id,
        name: format!("Board {id}"),
        style: 3,
        columns: workflow(3),
        favourite: false,
        archived: false,
        template: None,
    };
    let steps = vec![
        Step {
            title: "Read".into(),
            column: 2,
            lane: Horizon::Week,
            parent: Some(1),
        },
        Step {
            title: "Learn".into(),
            column: 0,
            lane: Horizon::Year,
            parent: None,
        },
    ];
    let save = |change| commit(&db, change).unwrap();
    let template = Project {
        template: Some(steps),
        ..board(1)
    };
    assert!(save(Change::Start(template, vec![], date)).items.is_empty());
    let saved = load_projects(&db).unwrap().pop().unwrap().template.unwrap();
    let result = save(Change::Start(board(2), saved, date));
    assert_eq!(result.items[0].column, Some(2));
    assert_eq!(result.items[0].parent, Some(result.items[1].id));
    assert_eq!(result.items[0].period, Horizon::Week.start(date));
    assert_eq!(result.items[1].progress, (0, 1));
    assert!(result.items.iter().all(|i| i.project == Some(2) && !i.done));
    let archived = save(Change::Organise(2, true, true));
    assert!(
        archived
            .projects
            .iter()
            .any(|b| b.id == 2 && b.archived && b.favourite && b.style == 3)
    );
    assert_eq!(archived.items.len(), 2);
    save(Change::Organise(2, false, false));
    let (id, items) = result.started.unwrap();
    let undone = save(Change::UndoStart(id, items));
    assert!(undone.items.is_empty());
    assert_eq!(undone.projects.len(), 1);
    assert!(save(Change::UndoStart(1, vec![])).projects.is_empty());
    let invalid = Step {
        title: "Invalid".into(),
        column: 0,
        lane: Horizon::Inbox,
        parent: Some(9),
    };
    assert!(commit(&db, Change::Start(board(3), vec![invalid], date)).is_err());
    assert!(load_projects(&db).unwrap().is_empty());
    assert!(load(&db).unwrap().is_empty());
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}
