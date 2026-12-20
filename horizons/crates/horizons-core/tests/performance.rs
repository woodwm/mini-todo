//! cargo test --release -p horizons-core --test performance -- --ignored --nocapture
//! One timed operation per case, after fixture creation. No latency assertions.
use horizons_core::{
    mutation::*,
    service::{ApiHorizon, GetTaskRequest, HorizonsService, QueryContext, TaskId},
    store,
};
use mini_todo_core::Database;
use std::{sync::Arc, time::Instant};

fn measure<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = f();
    eprintln!("  {name}: {:.2} ms", start.elapsed().as_secs_f64() * 1_000.);
    value
}

// Count allocated SQLite pages, including pages still in the WAL. This excludes
// exported snapshots and the size of the WAL container itself.
fn bytes(db: &Database) -> i64 {
    db.with_connection(|c| {
        c.query_row(
            "SELECT page_count*page_size FROM pragma_page_count, pragma_page_size",
            [],
            |row| row.get(0),
        )
    })
    .unwrap()
}

fn seed_v8(db: &Database, count: i64) {
    db.with_transaction(|tx| -> rusqlite::Result<()> {
        let names = tx
            .prepare(
                "SELECT name FROM sqlite_schema WHERE type='trigger' AND name GLOB 'hz_revision_*'",
            )?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for name in names {
            tx.execute_batch(&format!("DROP TRIGGER {name}"))?;
        }
        tx.execute_batch(
            "DROP TABLE mutation_receipts; DROP TABLE task_revisions;
             DROP TABLE project_revisions; DROP TABLE workspace_metadata;
             DELETE FROM horizons_migrations WHERE version=9;",
        )?;
        let mut task =
            tx.prepare("INSERT INTO todos(id,title,sort_order) VALUES(?1,'Task '||?1,?1)")?;
        let mut place = tx.prepare("INSERT INTO placements(item,lane,notes) VALUES(?1,5,?2)")?;
        let notes = "x".repeat(4096);
        for id in 1..=count {
            task.execute([id])?;
            place.execute((id, &notes))?;
        }
        Ok(())
    })
    .unwrap()
}

#[test]
#[ignore = "large local SQLite mutation and recovery benchmark"]
fn measure_mutations() {
    for count in [100, 1_000, 10_000] {
        let root = tempfile::tempdir().unwrap();
        let day = "2028-02-29".parse().unwrap();
        let open = || store::open(root.path(), false, day).unwrap();
        let db = open();
        seed_v8(&db, count);
        let old_size = bytes(&db);
        drop(db);
        eprintln!("{count} tasks, 4 KiB notes each");
        let db = Arc::new(measure("open + v8 migration", open));
        let migrated_size = bytes(&db);
        let reader = HorizonsService::new(
            db.clone(),
            QueryContext {
                reference_date: day,
                timezone: "UTC".into(),
            },
            Default::default(),
        );
        let writer = MutationService::new(
            db.clone(),
            ExecutionContext {
                workspace_id: "bench".into(),
                actor: Actor {
                    id: "tester".into(),
                    kind: ActorKind::Cli,
                },
                policy: MutationPolicy::full(),
                timezone: "UTC".into(),
            },
            Arc::new(LocalClock),
        );
        let generation = reader.generation().unwrap();
        let request = |nonce: &str, operations| MutationRequest {
            api_version: 1,
            request_id: format!("{}-{nonce}", chrono::Utc::now().timestamp()),
            generation: generation.clone(),
            operations,
        };
        let create = |i| Operation::CreateTask {
            title: format!("Test {i}"),
            reference: None,
            schedule: None,
            parent: None,
            project: None,
        };
        let single = request("one", vec![create(0)]);
        let retry = single.clone();
        measure("single create", || writer.apply(single).unwrap());
        assert!(measure("receipt replay", || writer.apply(retry).unwrap()).replayed);
        let id = TaskId(1);
        let version = measure("versioned task", || {
            reader
                .versioned_task(GetTaskRequest {
                    id,
                    include_notes: false,
                })
                .unwrap()
        });
        let update = request(
            "update",
            vec![Operation::UpdateTask {
                target: Target::Existing {
                    id,
                    expected_revision: version.revision,
                },
                title: Patch::Set("Updated".into()),
                notes: Patch::Unchanged,
                add_tags: vec![],
                remove_tags: vec![],
            }],
        );
        measure("single update", || writer.apply(update).unwrap());
        let batch = request("batch", (1..=100).map(create).collect());
        measure("100 creates", || writer.apply(batch).unwrap());
        let targets = db
            .with_connection(|c| {
                c.prepare(
                    "SELECT task_id,revision FROM task_revisions WHERE task_id BETWEEN 1 AND 100",
                )?
                .query_map([], |r| {
                    Ok(Target::Existing {
                        id: TaskId(r.get(0)?),
                        expected_revision: r.get::<_, i64>(1)?.to_string(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap();
        assert_eq!(targets.len(), 100);
        let schedule = request(
            "schedule",
            targets
                .into_iter()
                .map(|target| Operation::SetSchedule {
                    target,
                    schedule: When {
                        horizon: ApiHorizon::Day,
                        date: Some(day),
                        end_date: None,
                        start: None,
                        end: None,
                        repeat: None,
                    },
                })
                .collect(),
        );
        let preview = measure("preview 100 schedules", || {
            writer.preview(schedule).unwrap()
        });
        let result = measure("apply 100 schedules", || {
            writer.apply_preview(preview.plan).unwrap()
        });
        measure("undo 100 schedules", || {
            writer.undo(&result.change_set.id).unwrap()
        });
        let end_size = bytes(&db);
        let path = measure("snapshot", || {
            store::recovery::snapshot(&db, "manual").unwrap()
        });
        measure("restore", || store::recovery::restore(&db, &path).unwrap());
        eprintln!(
            "  allocated bytes: v8={old_size}, v9={migrated_size}, after={end_size}, restore={}, migration delta={}, mutations delta={}",
            bytes(&db),
            migrated_size - old_size,
            end_size - migrated_size
        );
    }
}
