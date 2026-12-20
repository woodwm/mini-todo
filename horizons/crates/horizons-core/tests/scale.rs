//! Deterministic, already migrated profiles. See docs/performance.md.
use horizons_core::{service::*, store};
use mini_todo_core::Database;
use std::{sync::Arc, time::Instant};

fn seed(db: &Database, count: i64, mixed: bool) {
    db.with_transaction(|tx| -> rusqlite::Result<()> {
        if mixed {
            tx.execute_batch("INSERT INTO projects(id,name,archived) VALUES (1,'Active',0),(2,'Archive',1),(3,NULL,0);
            INSERT INTO board_columns SELECT id,0,0,'Ready',0,0 FROM projects;")?;
        }
        let mut todo = tx.prepare(
            "INSERT INTO todos(id,title,sort_order,completed)
             VALUES(?1,'Task '||(?1%97),?1,?2)",
        )?;
        let mut place = tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
        let notes = "x".repeat(4096);
        let long = "## Review\n\n- **Plan**\n".repeat(8192);
        for id in 1..=count {
            todo.execute((id, mixed && id % 5 == 0))?;
            let body = match (mixed, id) {
                (false, _) => notes.as_str(),
                (true, 1) => long.as_str(),
                _ => "",
            };
            place.execute((id, body))?;
        }
        if mixed {
            tx.execute_batch("UPDATE placements SET project=CASE item%7 WHEN 0 THEN 2 WHEN 1 THEN 3 ELSE 1 END,
                board_column=0,parent=CASE WHEN item%4!=1 THEN item-(item-1)%4 END,
                deadline=CASE WHEN item%3=0 THEN '2028-03-01' END;
                UPDATE placements SET lane=0, period='2028-02-29',cadence=(item%10=2) WHERE item%2=0;
                INSERT INTO task_spans(task,extra_days) SELECT item,3 FROM placements WHERE item%10=4;")?;
        }
        Ok(())
    }).unwrap()
}

fn reader(db: Arc<Database>, notes: bool, archived: bool) -> HorizonsService {
    HorizonsService::new(
        db,
        QueryContext {
            reference_date: "2028-02-29".parse().unwrap(),
            timezone: "UTC".into(),
        },
        AccessPolicy {
            allow_task_notes: notes,
            allow_archived_projects: archived,
        },
    )
}

#[test]
fn targeted_reads_match_full_policy_projection() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(root.path(), false, "2028-02-29".parse().unwrap()).unwrap());
    seed(&db, 100, true);
    for archived in [false, true] {
        for notes in [false, true] {
            let service = reader(db.clone(), notes, archived);
            let snapshot = service.snapshot().unwrap();
            for id in [1, 2, 4, 5, 6, 7, 8, 13, 14, 15, 16, 98, 101] {
                for include_notes in [false, true] {
                    let request = || GetTaskRequest {
                        id: TaskId(id),
                        include_notes,
                    };
                    let json = |detail| serde_json::to_value(detail).unwrap();
                    let expected = snapshot.get_task(request()).map(json);
                    assert_eq!(service.get_task(request()).map(json), expected);
                    assert_eq!(
                        service.versioned_task(request()).map(|v| json(v.data)),
                        expected
                    );
                }
            }
        }
    }
}

fn sample<T>(case: &str, mut run: impl FnMut() -> T) {
    run();
    let mut times = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let result = run();
        times.push(start.elapsed().as_micros());
        std::hint::black_box(result);
    }
    eprintln!("{case} us {times:?}");
    times.sort_unstable();
    eprintln!(
        "{case} median={} p95={} us",
        (times[14] + times[15]) / 2,
        times[28]
    );
}

#[test]
#[ignore = "manual warm SQLite read timings"]
fn steady_reads() {
    let day = "2028-02-29".parse().unwrap();
    for mixed in [false, true] {
        for count in [0, 100, 1000, 10000] {
            eprintln!("mixed={mixed} count={count}");
            let root = tempfile::tempdir().unwrap();
            let open = || store::open(root.path(), false, day).unwrap();
            let db = open();
            seed(&db, count, mixed);
            drop(db);
            sample("reopen", open);
            let service = reader(Arc::new(open()), true, false);
            sample("status", || service.generation().unwrap());
            if count > 0 {
                for include_notes in [false, true] {
                    sample(if include_notes { "notes" } else { "get" }, || {
                        service
                            .versioned_task(GetTaskRequest {
                                id: TaskId(5),
                                include_notes,
                            })
                            .unwrap()
                    });
                }
            }
            sample("list", || service.list_tasks(Default::default()).unwrap());
            sample("search", || {
                service
                    .search_tasks(SearchRequest {
                        query: "Task 9".into(),
                        include_notes: false,
                        page: Default::default(),
                    })
                    .unwrap()
            });
        }
    }
}

#[test]
#[ignore = "manual independent first open and backup timings"]
fn first_open_and_daily_backup() {
    let day = "2028-02-29".parse().unwrap();
    for _ in 0..5 {
        let root = tempfile::tempdir().unwrap();
        let start = Instant::now();
        let db = store::open(root.path(), false, day).unwrap();
        eprintln!("init={} us", start.elapsed().as_micros());
        seed(&db, 10000, false);
        for case in ["daily", "already backed up"] {
            let start = Instant::now();
            store::recovery::daily(&db).unwrap();
            eprintln!("{case}={} us", start.elapsed().as_micros());
        }
        assert_eq!(store::recovery::snapshots(&db).unwrap().len(), 1);
        assert_eq!(store::recovery::reload(&db).unwrap().items.len(), 10000);
    }
}
