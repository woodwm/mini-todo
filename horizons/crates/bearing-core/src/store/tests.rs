use super::{Saved, commit, load, load_projects, mutations::commit_inner, open, profile, recovery};
use crate::domain::{Change, Horizon::*, Item, Placement, Repeat, Schedule};
use chrono::NaiveDate;
use mini_todo_core::Database;
use rusqlite::Result;

// The v4 and v7 fixtures alter placements, so remove the v9 triggers first.
pub(super) fn remove_v9_schema(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let triggers = tx
        .prepare(
            "SELECT name FROM sqlite_schema WHERE type='trigger' AND name GLOB 'hz_revision_*'",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>>>()?;
    for name in triggers {
        tx.execute_batch(&format!("DROP TRIGGER {name}"))?;
    }
    tx.execute_batch(
        "DROP TABLE task_revisions;
         DROP TABLE project_revisions;
         DROP TABLE mutation_receipts;
         DROP TABLE workspace_metadata;
         DELETE FROM horizons_migrations WHERE version>=9;",
    )
}

fn populate_large_tasks(db: &Database, count: i64) {
    db.with_transaction(|tx| -> Result<()> {
        let mut insert =
            tx.prepare("INSERT INTO todos(id,title,sort_order) VALUES(?1,'Test task',?1)")?;
        let mut place = tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
        let notes = "x".repeat(4096);
        let start = tx.query_row("SELECT count(*) FROM todos", [], |r| r.get::<_, i64>(0))?;
        for id in start + 1..=count {
            insert.execute([id])?;
            place.execute((id, &notes))?;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
#[ignore = "local snapshot read benchmark with 4 KiB of notes per task"]
fn measure_snapshot_read() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), false, "2026-12-20".parse().unwrap()).unwrap();
    for count in [100, 1_000, 10_000] {
        populate_large_tasks(&db, count);
        for include_notes in [false, true] {
            let mut times = [std::time::Duration::ZERO; 11];
            for elapsed in &mut times {
                let start = std::time::Instant::now();
                let (items, _) = super::read_snapshot(&db, include_notes)?;
                *elapsed = start.elapsed();
                assert_eq!(items.len(), count as usize);
                assert_eq!(items[0].notes.len(), if include_notes { 4096 } else { 0 });
            }
            times.sort_unstable();
            eprintln!(
                "{count} tasks, include_notes={include_notes}, median {:?}",
                times[5]
            );
        }
    }
    Ok(())
}

// cargo test --locked measure_task_refresh -- --ignored --nocapture
#[test]
#[ignore = "local SQLite performance comparison"]
fn measure_task_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let day = "2026-12-20".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    for count in [1000, 10000] {
        populate_large_tasks(&db, count);
        let mut items = load(&db).unwrap();
        let mut projects = load_projects(&db).unwrap();
        for incremental in [false, true] {
            let mut times = vec![];
            for n in 0..11 {
                let t = std::time::Instant::now();
                commit_inner(&db, Change::Priority(count, n % 2 == 0), incremental)
                    .unwrap()
                    .update(&mut items, &mut projects);
                times.push(t.elapsed());
            }
            times.sort_unstable();
            eprintln!(
                "{count} tasks, incremental={incremental}, median {:?}",
                times[5]
            );
        }
    }
}

#[test]
fn incremental_commit_refreshes_only_changed_rows_and_direct_progress() {
    let day = "2026-12-20".parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), true, day).unwrap();
    let mut items = load(&db).unwrap();
    let mut projects = load_projects(&db).unwrap();
    let parent = items[0].id;
    let (done, total) = items[0].progress;
    let apply =
        |saved: Saved, items: &mut Vec<Item>, projects: &mut Vec<crate::domain::Project>| {
            saved.update(items, projects);
            let (tasks, boards) = super::read_snapshot(&db, true).unwrap();
            assert_eq!(*items, tasks);
            assert_eq!(*projects, boards);
        };
    let incremental = |change| commit_inner(&db, change, true).unwrap();
    let saved = incremental(Change::Create {
        title: "Repeat".into(),
        place: Placement::new(Today, day),
        parent: Some(parent),
        schedule: Schedule {
            repeat: Repeat::Daily,
            ..Default::default()
        },
        project: None,
    });
    let child = saved.created.unwrap();
    assert_eq!(saved.items.len(), 2);
    apply(saved, &mut items, &mut projects);
    assert_eq!(items[0].progress, (done, total + 1));
    let saved = incremental(Change::Complete(child, true));
    let next = saved.outcomes[0].occurrence.unwrap();
    assert_eq!(saved.created, Some(next));
    assert!(
        saved
            .items
            .iter()
            .any(|i| i.id == next && i.parent == Some(parent))
    );
    assert_eq!(saved.items.len(), 3);
    apply(saved, &mut items, &mut projects);
    assert_eq!(items[0].progress, (done + 1, total + 2));
    let saved = incremental(Change::Priority(child, true));
    assert_eq!(saved.items.len(), 1);
    apply(saved, &mut items, &mut projects);
    // A structural change must still return the entire snapshot.
    let saved = incremental(Change::Project(42, Some("Board".into())));
    assert_eq!(saved.items.len(), items.len());
    assert!(saved.projects.iter().any(|p| p.id == 42));
    apply(saved, &mut items, &mut projects);
    let place = Placement::new(Today, day);
    for change in [
        Change::Complete(child, false),
        Change::RestoreCompletion(child, Some(day)),
        Change::Assign(child, Some((42, Some(0)))),
        Change::Details(child, "Title".into(), "Notes".into(), "Work".into()),
        Change::Deadline(child, Some(day)),
        Change::Edit(
            next,
            "Later".into(),
            place,
            Schedule {
                extra_days: 2,
                ..Default::default()
            },
        ),
        Change::Email(
            crate::domain::Email {
                title: "Mail".into(),
                notes: "Text".into(),
            },
            place,
            Schedule::default(),
            Some((42, None)),
        ),
    ] {
        let saved = incremental(change);
        assert!(saved.outcomes[0].changed);
        assert!(saved.items.len() <= 2);
        apply(saved, &mut items, &mut projects);
    }
    let week = Placement::new(Week, day).period_start();
    for (text, changed) in [(" Note ", true), ("Note", false), ("", true)] {
        let saved = incremental(Change::PeriodNote(week, String::new(), text.into()));
        assert_eq!(saved.outcomes[0].changed, changed);
        assert!(saved.items.is_empty());
        apply(saved, &mut items, &mut projects);
        let notes = super::load_period_notes(&db).unwrap();
        assert_eq!(notes.get(&week).map_or("", String::as_str), text.trim());
    }
}

fn create(title: String, place: Placement, parent: Option<i64>) -> Change {
    Change::Create {
        title,
        place,
        parent,
        schedule: Schedule::default(),
        project: None,
    }
}

fn apply(db: &Database, change: Change) -> Result<Vec<Item>> {
    let creating = matches!(change, Change::Create { .. });
    let Saved { items, created, .. } = commit(db, change)?;
    assert_eq!(created.is_some(), creating);
    if let Some(id) = created {
        assert_eq!(items.last().unwrap().id, id);
    }
    Ok(items)
}
#[test]
fn moving_recurring_tasks_preserves_only_applicable_schedule_fields() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-02-29".parse().unwrap();
    let db = open(root.path(), false, day).unwrap();
    let place = Placement::new(Today, day);
    let schedule = Schedule {
        block: Some((540, 600)),
        repeat: Repeat::Monthly,
        extra_days: 0,
        anchor: Some(31),
    };
    let items = apply(
        &db,
        Change::Create {
            title: "Review".into(),
            place,
            parent: None,
            schedule,
            project: None,
        },
    )
    .unwrap();
    let task = &items[0];
    let renamed = apply(
        &db,
        task.edit(
            "Read".into(),
            place,
            Schedule {
                anchor: None,
                ..schedule
            },
        ),
    )
    .unwrap();
    assert_eq!(renamed[0].schedule, schedule);

    let tomorrow = Placement::new(Today, day.succ_opt().unwrap());
    let moved = apply(&db, renamed[0].move_to(tomorrow)).unwrap();
    assert_eq!(
        moved[0].schedule,
        Schedule {
            anchor: None,
            ..schedule
        }
    );
    let inbox = apply(&db, moved[0].move_to(Placement::new(Inbox, day))).unwrap();
    assert_eq!(inbox[0].schedule, Schedule::default());
    assert_eq!(inbox[0].title, "Read");
    let restored = apply(
        &db,
        Change::Edit(task.id, task.title.clone(), place, schedule),
    )
    .unwrap();
    assert_eq!(restored[0].schedule, schedule);
    assert!(place.matches(&restored[0]));
}

#[test]
fn migrate_legacy_email_and_personal_notes_once() {
    let root = tempfile::tempdir().unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    let db = open(root.path(), false, date).unwrap();
    let id = apply(
        &db,
        create("Review".into(), Placement::new(Inbox, date), None),
    )
    .unwrap()[0]
        .id;
    db.with_transaction(|tx|->Result<()>{
            remove_v9_schema(tx)?;
            tx.execute_batch("ALTER TABLE placements ADD COLUMN email_html TEXT;
                DELETE FROM horizons_migrations WHERE version>=8;
                INSERT INTO horizons_migrations VALUES(7);")?;
            tx.execute("UPDATE placements SET notes='My own edits', email_html='<p>Please <b>review</b></p>' WHERE item=?1",[id])?;
            Ok(())
        }).unwrap();
    drop(db);
    for _ in 0..2 {
        let db = open(root.path(), false, date).unwrap();
        let item = load(&db).unwrap().remove(0);
        assert!(item.notes.starts_with("My own edits"));
        assert_eq!(item.notes.matches("**review**").count(), 1);
    }
}

#[test]
fn inbox_details_and_parent_survive_reopening_and_rescheduling() {
    let root = tempfile::tempdir().unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    let db = open(root.path(), true, date).unwrap();
    let original = load(&db).unwrap();
    let parent = original.iter().find(|i| i.lane == Week).unwrap().id;
    let inbox = Placement::new(Inbox, date);
    let items = apply(&db, create("Idea".into(), inbox, Some(parent))).unwrap();
    let id = items.last().unwrap().id;
    apply(
        &db,
        Change::Details(id, "Review".into(), "a\nb".into(), "work, home".into()),
    )
    .unwrap();
    drop(db);
    let db = open(root.path(), true, date).unwrap();
    let saved = load(&db).unwrap();
    assert_eq!(saved.len(), original.len() + 1);
    let initial_count = original.iter().filter(|i| inbox.matches(i)).count();
    assert_eq!(
        saved.iter().filter(|i| inbox.matches(i)).count(),
        initial_count + 1
    );
    let saved_idea = saved.last().unwrap();
    assert_eq!(saved_idea.title, "Review");
    assert_eq!(saved_idea.lane, Inbox);
    assert!(!Placement::new(Lifetime, date).matches(saved_idea));
    let day = Placement::new(Today, date);
    let scheduled = apply(&db, saved_idea.move_to(day)).unwrap();
    let task = scheduled.last().unwrap();
    assert!(day.matches(task));
    assert_eq!(task.notes, "a\nb");
    assert_eq!(task.tags, "work, home");
    assert_eq!(task.parent, Some(parent));
    assert_eq!(
        scheduled.iter().filter(|i| inbox.matches(i)).count(),
        initial_count
    );
    apply(&db, Change::Complete(id, true)).unwrap();
    let back = apply(
        &db,
        Change::Edit(id, "Idea".into(), inbox, Schedule::default()),
    )
    .unwrap();
    let idea = back.last().unwrap();
    assert!(inbox.matches(idea) && idea.done);
    assert_eq!(idea.id, id);
    assert_eq!(idea.parent, Some(parent));
}

#[test]
fn schedule_across_year_and_undo() {
    let root = tempfile::tempdir().unwrap();
    let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    let db = open(root.path(), false, day).unwrap();
    let weekly = Placement::new(Week, day);
    let parent = apply(&db, create("Paper".into(), weekly, None)).unwrap()[0].id;
    let id = apply(&db, create("Review".into(), weekly, Some(parent))).unwrap()[1].id;
    assert_eq!(Week.start(day).unwrap().to_string(), "2026-12-28");
    let edit = |lane, date| {
        Change::Edit(
            id,
            "Read".into(),
            Placement::new(lane, date),
            Schedule::default(),
        )
    };
    apply(&db, edit(Today, day)).unwrap();
    let tomorrow = day.succ_opt().unwrap();
    apply(&db, edit(Today, tomorrow)).unwrap();
    drop(db);
    let db = open(root.path(), false, day).unwrap();
    let saved = load(&db).unwrap();
    assert!(Placement::new(Today, tomorrow).matches(&saved[1]));
    assert_eq!(saved[1].parent, Some(parent));
    assert!(weekly.matches(&apply(&db, edit(Week, day)).unwrap()[1]));
    assert_eq!(
        apply(&db, Change::RemoveCreated(id)).unwrap()[0].progress,
        (0, 0)
    );
}

#[test]
fn isolated_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 4, 15).unwrap();
    let personal = profile(root.path(), false);
    let demo = profile(root.path(), true);
    let samples = open(&demo, true, day).unwrap();
    let initial = load(&samples).unwrap();
    assert_eq!(initial.len(), 22);
    assert_eq!(initial.iter().filter(|i| i.lane == Inbox).count(), 3);
    assert_eq!(
        initial
            .iter()
            .filter(|i| i.schedule.block.is_some())
            .count(),
        2
    );
    let projects = load_projects(&samples).unwrap();
    assert_eq!(projects.len(), 1);
    let cards: Vec<_> = initial
        .iter()
        .filter(|i| i.project == Some(projects[0].id))
        .collect();
    assert_eq!(cards.len(), 3);
    assert_eq!(cards.iter().filter(|i| i.period > Some(day)).count(), 2);
    assert_eq!(cards.iter().filter(|i| i.deadline > Some(day)).count(), 1);
    let intro = initial
        .iter()
        .find(|i| i.title == "Write introduction")
        .unwrap();
    assert_eq!(intro.progress, (1, 2));
    let child = initial
        .iter()
        .find(|i| i.parent == Some(intro.id) && !i.done)
        .unwrap();
    let items = apply(&samples, Change::Complete(child.id, true)).unwrap();
    let updated = items.iter().find(|i| i.id == intro.id).unwrap();
    assert_eq!(updated.progress, (2, 2));
    assert!(!updated.done);
    drop(samples);
    let db = open(&personal, false, day).unwrap();
    assert!(load(&db).unwrap().is_empty());
    let created = apply(&db, create("Draft".into(), Placement::new(Week, day), None)).unwrap();
    let id = created[0].id;
    apply(
        &db,
        Change::Edit(
            id,
            "Proposal".into(),
            Placement::new(Today, day),
            Schedule::default(),
        ),
    )
    .unwrap();
    apply(&db, Change::Complete(id, true)).unwrap();
    assert!(
        apply(
            &db,
            create("Invalid".into(), Placement::new(Today, day), Some(-1))
        )
        .is_err()
    );
    assert_eq!(
        db.with_connection(
            |c| c.query_row("SELECT count(*) FROM todos", [], |r| r.get::<_, usize>(0))
        )
        .unwrap(),
        1
    );
    drop(db);
    let saved = load(&open(&personal, false, day).unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].lane, Today);
    assert_eq!(saved[0].id, id);
    assert!(saved[0].done);
    assert_eq!(saved[0].title, "Proposal");
    assert_eq!(
        load(&open(&demo, true, day).unwrap()).unwrap().len(),
        initial.len()
    );
}
#[test]
fn trash_survives_restart_and_skips_only_cyclic_links() {
    let root = tempfile::tempdir().unwrap();
    let day = "2027-02-01".parse().unwrap();
    let db = open(root.path(), false, day).unwrap();
    let add = |name: &str, parent| {
        apply(&db, create(name.into(), Placement::new(Today, day), parent))
            .unwrap()
            .last()
            .unwrap()
            .id
    };
    let a = add("A", None);
    let b = add("B", Some(a));
    let c = add("C", Some(b));
    let d = add("D", Some(b));
    apply(&db, Change::Delete(b)).unwrap();
    drop(db);
    let db = open(root.path(), false, day).unwrap();
    assert_eq!(recovery::trash(&db).unwrap(), vec![(b, "B".into())]);
    apply(&db, Change::Link(a, Some(c))).unwrap();
    let items = apply(&db, Change::Restore(b, vec![])).unwrap();
    assert!(recovery::trash(&db).unwrap().is_empty());
    let parent = |id| items.iter().find(|i| i.id == id).unwrap().parent;
    assert_eq!(
        (parent(a), parent(b), parent(c), parent(d)),
        (Some(c), Some(a), None, Some(b))
    );
}

#[test]
fn link_delete_restore_preserves_dates_and_progress() {
    let root = tempfile::tempdir().unwrap();
    let day = "2027-02-01".parse().unwrap();
    let db = open(root.path(), false, day).unwrap();
    let add = |name: &str, lane| {
        apply(&db, create(name.into(), Placement::new(lane, day), None))
            .unwrap()
            .last()
            .unwrap()
            .id
    };
    let (a, b, c) = (add("A", Year), add("B", Month), add("C", Today));
    apply(&db, Change::Link(b, Some(a))).unwrap();
    apply(&db, Change::Link(c, Some(b))).unwrap();
    assert!(apply(&db, Change::Link(a, Some(c))).is_err());
    assert!(apply(&db, Change::Link(a, Some(a))).is_err());
    apply(&db, Change::Complete(c, true)).unwrap();
    let before = load(&db).unwrap();
    assert_eq!(before[1].progress, (1, 1));
    let deleted = apply(&db, Change::Delete(b)).unwrap();
    assert_eq!(deleted.len(), 2);
    assert_eq!(deleted[0].progress, (0, 0));
    assert_eq!((deleted[1].parent, deleted[1].period), (None, Some(day)));
    let restored = apply(&db, Change::Restore(b, vec![c])).unwrap();
    assert_eq!(restored[1].parent, Some(a));
    assert_eq!(restored[1].progress, (1, 1));
    let unlinked = apply(&db, Change::Link(c, None)).unwrap();
    assert_eq!(unlinked[1].progress, (0, 0));
}
#[test]
fn recurring_blocks_stay_on_board_and_undo_atomically() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-01-31".parse().unwrap();
    let db = open(root.path(), false, day).unwrap();
    let save = |change| commit(&db, change).unwrap();
    save(Change::Project(10, Some("Work".into())));
    let parent = save(create("Project".into(), Placement::new(Year, day), None))
        .created
        .unwrap();
    let schedule = Schedule {
        repeat: Repeat::Monthly,
        block: Some((510, 570)),
        extra_days: 0,
        anchor: None,
    };
    let id = commit(
        &db,
        Change::Create {
            title: "Review".into(),
            place: Placement::new(Today, day),
            parent: Some(parent),
            schedule,
            project: Some((10, None)),
        },
    )
    .unwrap()
    .created
    .unwrap();
    let second = save(Change::Complete(id, true)).created.unwrap();
    save(Change::Complete(id, false));
    assert!(save(Change::Complete(id, true)).created.is_none());
    let items = load(&db).unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[2].period.unwrap().to_string(), "2028-02-29");
    assert_eq!(items[2].schedule.block, schedule.block);
    assert_eq!(items[2].parent, Some(parent));
    assert_eq!(items[2].project, Some(10));
    let third = save(Change::Complete(second, true));
    assert_eq!(third.items[3].period.unwrap().to_string(), "2028-03-31");
    let undone = save(Change::UndoOccurrence(second, third.created.unwrap()));
    assert!(!undone.items[2].done);
    assert_eq!(undone.items.len(), 3);
    save(Change::Project(10, Some("Research".into())));
    drop(db);
    let db = open(root.path(), false, day).unwrap();
    assert_eq!(load_projects(&db).unwrap()[0].name, "Research");
    let items = apply(&db, Change::Assign(second, None)).unwrap();
    assert_eq!(items[2].project, None);
    assert_eq!(items[1].project, Some(10));
    assert_eq!(items[2].schedule.repeat, Repeat::Monthly);
}

#[test]
fn multi_day_task_round_trip_and_boundaries() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-02-28".parse().unwrap();
    let mid = day.succ_opt().unwrap();
    let end: NaiveDate = "2028-03-01".parse().unwrap();
    let db = open(root.path(), false, day).unwrap();
    let old = recovery::snapshot(&db, "manual").unwrap();
    let place = Placement::new(Today, day);
    let schedule = Schedule {
        extra_days: 2,
        ..Default::default()
    };
    let created = apply(
        &db,
        Change::Create {
            title: "Trip".into(),
            place,
            parent: None,
            schedule,
            project: None,
        },
    )
    .unwrap();
    let item = &created[0];
    assert_eq!(item.day_range(), Some((day, end)));
    assert!(item.scheduled_on(mid) && item.scheduled_on(end));
    assert!(!item.overdue(end) && item.overdue(end.succ_opt().unwrap()));
    assert!(!item.scheduled_on(day.pred_opt().unwrap()));
    let id = item.id;
    let items = apply(&db, Change::Deadline(id, Some(day))).unwrap();
    assert!(items[0].overdue(mid));
    for bad in [
        Schedule {
            repeat: Repeat::Weekly,
            ..schedule
        },
        Schedule {
            block: Some((480, 540)),
            ..schedule
        },
    ] {
        assert!(commit(&db, Change::Edit(id, "Invalid".into(), place, bad)).is_err());
    }
    let next: NaiveDate = "2028-12-31".parse().unwrap();
    let items = apply(&db, item.move_to(Placement::new(Today, next))).unwrap();
    assert_eq!(
        items[0].day_range(),
        Some((next, "2029-01-02".parse().unwrap()))
    );
    assert_eq!(items[0].deadline, Some(day));
    let snapshot = recovery::snapshot(&db, "manual").unwrap();
    let export = recovery::export(&db).unwrap();
    for file in ["Tasks.csv", "Tasks.md", "Tasks.json"] {
        assert!(
            std::fs::read_to_string(export.join(file))
                .unwrap()
                .contains("2029-01-02")
        );
    }
    let items = apply(&db, Change::Complete(id, true)).unwrap();
    assert!(items[0].done && !items[0].overdue(next));
    let items = apply(&db, items[0].move_to(Placement::new(Week, next))).unwrap();
    assert_eq!(items[0].schedule, Schedule::default());
    recovery::restore(&db, &old).unwrap();
    assert!(load(&db).unwrap().is_empty());
    recovery::restore(&db, &snapshot).unwrap();
    drop(db);
    let db = open(root.path(), false, day).unwrap();
    assert_eq!(load(&db).unwrap()[0].schedule, schedule);
}

#[test]
fn snapshot_reads_committed_data_while_another_writer_is_active() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), false, "2026-12-20".parse().unwrap()).unwrap();
    commit(&db, Change::Project(7, Some("Original".into())))?;
    let id = commit(
        &db,
        create(
            "Task".into(),
            Placement::new(Inbox, "2026-12-20".parse().unwrap()),
            None,
        ),
    )?
    .created
    .unwrap();
    super::autosave(&db, id, "Task", "private", "work")?;
    db.with_connection(|c| c.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=0"))?;
    let mut writer = rusqlite::Connection::open(dir.path().join("data.db"))?;
    let tx = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("UPDATE projects SET name='New' WHERE id=7", [])?;
    tx.execute("UPDATE todos SET title='Edited' WHERE id=?1", [id])?;
    let (items, boards) = super::read_snapshot(&db, false)?;
    assert_eq!(boards[0].name, "Original");
    assert_eq!(items[0].title, "Task");
    assert_eq!(items[0].tags, "work");
    assert!(items[0].notes.is_empty());
    tx.commit()?;
    let (items, boards) = super::read_snapshot(&db, true)?;
    assert_eq!(boards[0].name, "New");
    assert_eq!(items[0].title, "Edited");
    assert_eq!(items[0].notes, "private");
    Ok(())
}

#[test]
fn snapshot_skips_decoding_unrequested_notes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), true, "2026-12-20".parse().unwrap()).unwrap();
    db.with_connection(|c| c.execute("UPDATE placements SET notes=CAST(x'FF' AS TEXT)", []))?;
    assert!(!super::read_snapshot(&db, false)?.0.is_empty());
    assert!(super::read_snapshot(&db, true).is_err());
    Ok(())
}

#[test]
fn migration_from_v8_is_atomic_and_reopening_does_not_reseed_revisions() -> Result<()> {
    use super::revisions;
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    commit(&db, Change::Project(7, Some("Research".into())))?;
    let task = commit(
        &db,
        create("Draft".into(), Placement::new(Today, day), None),
    )?
    .created
    .unwrap();
    commit(&db, Change::Assign(task, Some((7, None))))?;
    super::autosave(&db, task, "Draft", "Personal notes", "Work")?;
    db.with_transaction(|tx| -> Result<()> {
        remove_v9_schema(tx)?;
        // A v8 profile may have never used these optional features.
        tx.execute_batch(
            "DROP TABLE completion_days;
             DROP TABLE task_spans;
             DROP TABLE period_notes;
             CREATE TRIGGER fail_upgrade BEFORE INSERT ON horizons_migrations
             WHEN NEW.version=9 BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
        )
    })?;
    drop(db);
    assert!(open(dir.path(), false, day).is_err());
    {
        let c = rusqlite::Connection::open(dir.path().join("data.db"))?;
        let version: i64 =
            c.query_row("SELECT max(version) FROM horizons_migrations", [], |r| {
                r.get(0)
            })?;
        assert_eq!(version, 8);
        assert!(
            !c.prepare(
                "SELECT 1 FROM sqlite_schema WHERE name IN ('workspace_metadata','task_revisions',
             'project_revisions','mutation_receipts','completion_days','task_spans','period_notes')
             OR name GLOB 'hz_revision_*'",
            )?
            .exists([])?
        );
        c.execute_batch("DROP TRIGGER fail_upgrade")?;
    }
    let snapshot = |db: &Database| {
        db.with_connection(|c| {
            Ok((
                revisions::generation(c)?,
                revisions::counter(c)?,
                revisions::task(c, task)?,
                revisions::project(c, 7)?,
            ))
        })
    };
    let db = open(dir.path(), false, day).unwrap();
    let item = load(&db)?.remove(0);
    assert_eq!(item.id, task);
    assert_eq!(item.project, Some(7));
    assert_eq!(item.notes, "Personal notes");
    assert_eq!(item.tags, "Work");
    let seeded = snapshot(&db)?;
    assert_eq!(seeded.0.len(), 32);
    assert!(seeded.2 > 0 && seeded.3 > 0);
    commit(&db, Change::Priority(task, true))?;
    let edited = snapshot(&db)?;
    assert!(edited.2 > seeded.2);
    drop(db);
    let db = open(dir.path(), false, day).unwrap();
    assert_eq!(snapshot(&db)?, edited);
    Ok(())
}

#[test]
fn an_upgraded_v8_profile_saves_spans_completions_and_period_notes() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-28".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let today = Placement::new(Today, day);
    let task = commit(&db, create("Trip".into(), today, None))?
        .created
        .unwrap();
    db.with_transaction(|tx| {
        remove_v9_schema(tx)?;
        tx.execute_batch(
            "DROP TABLE completion_days;
             DROP TABLE task_spans;
             DROP TABLE period_notes;",
        )
    })?;
    drop(db);
    let db = open(dir.path(), false, day).unwrap();
    let schedule = Schedule {
        extra_days: 2,
        ..Default::default()
    };
    let week = Placement::new(Week, day).period_start();
    commit(&db, Change::Edit(task, "Trip".into(), today, schedule))?;
    commit(&db, Change::Complete(task, true))?;
    commit(
        &db,
        Change::PeriodNote(week, String::new(), "Travel".into()),
    )?;
    let item = load(&db)?.remove(0);
    assert_eq!(item.schedule, schedule);
    assert!(item.done && item.completed_on.is_some());
    assert_eq!(super::load_period_notes(&db)?[&week], "Travel");
    Ok(())
}

#[test]
fn unsupported_horizons_version_is_left_intact() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = open(dir.path(), false, day).unwrap();
    let generation = db.with_connection(super::revisions::generation)?;
    db.with_connection(|c| c.execute_batch("INSERT INTO horizons_migrations VALUES(10)"))?;
    drop(db);
    assert!(open(dir.path(), false, day).is_err());
    let c = rusqlite::Connection::open(dir.path().join("data.db"))?;
    assert_eq!(super::revisions::generation(&c)?, generation);
    assert_eq!(
        c.query_row("SELECT max(version) FROM horizons_migrations", [], |r| r
            .get::<_, i64>(0))?,
        10
    );
    Ok(())
}

#[test]
fn task_snapshot_decodes_only_immediate_links_and_one_requested_note() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path(), false, "2028-02-29".parse().unwrap()).unwrap();
    populate_large_tasks(&db, 100);
    db.with_transaction(|tx| {
        tx.execute_batch(
            "UPDATE placements SET parent=1 WHERE item IN (2,3);
            UPDATE placements SET parent=2 WHERE item IN (4,5);
            UPDATE placements SET parent=4 WHERE item=6;
            UPDATE placements SET removed=1 WHERE item=5;
            INSERT INTO projects(id,name) VALUES(1,'Linked'),(2,'Unrelated');
            INSERT INTO board_columns SELECT id,0,0,'Ready',0,0 FROM projects;
            UPDATE placements SET project=CASE WHEN item=4 THEN 1 ELSE 2 END WHERE item>3;",
        )?;
        for notes in [false, true] {
            let (items, boards) = super::queries::task_snapshot(tx, 2, notes)?;
            assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 2, 4]);
            assert_eq!(boards.iter().map(|b| b.id).collect::<Vec<_>>(), [1]);
            for item in items {
                assert_eq!(
                    item.notes.len(),
                    if notes && item.id == 2 { 4096 } else { 0 }
                );
            }
        }
        Ok(())
    })
}
