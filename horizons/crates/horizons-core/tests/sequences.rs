//! Reproducible generated sequences. Compare domain state, excluding monotonic
//! revisions, tombstones and receipts which must survive Undo.
use chrono::{DateTime, FixedOffset};
use horizons_core::{
    domain::Item,
    mutation::*,
    service::{ApiHorizon, TaskSummary},
    store,
};
use mini_todo_core::Database;
use std::sync::Arc;

struct Fixed;
impl Clock for Fixed {
    fn now(&self) -> DateTime<FixedOffset> {
        "2028-02-29T23:59:00+10:00".parse().unwrap()
    }
}

// Xorshift64 gives deterministic choices across operating systems.
struct Choices(u64);
impl Choices {
    fn pick(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count as u64) as usize
    }
}

fn state(db: &Database) -> Result<Vec<serde_json::Value>> {
    let items = store::load(db)?;
    for task in &items {
        let mut ancestor = task.parent;
        for _ in 0..items.len() {
            let Some(id) = ancestor else { break };
            assert_ne!(task.id, id, "parent cycle");
            ancestor = items
                .iter()
                .find(|i| i.id == id)
                .expect("dangling parent")
                .parent;
        }
        assert!(ancestor.is_none());
        let children = items.iter().filter(|i| i.parent == Some(task.id));
        assert_eq!(
            task.progress,
            (
                children.clone().filter(|i| i.done).count(),
                children.count()
            )
        );
    }
    Ok(items
        .iter()
        .map(|i| {
            serde_json::json!([
                TaskSummary::from(i),
                i.notes,
                i.completed_on,
                i.schedule.anchor,
                i.schedule.repeat.label()
            ])
        })
        .collect())
}

fn counter(db: &Database) -> i64 {
    db.with_connection(|c| c.query_row("SELECT counter FROM workspace_metadata", [], |r| r.get(0)))
        .unwrap()
}

fn target(db: &Database, task: &Item) -> Target {
    let revision: i64 = db
        .with_connection(|c| {
            c.query_row(
                "SELECT revision FROM task_revisions WHERE task_id=?1",
                [task.id],
                |r| r.get(0),
            )
        })
        .unwrap();
    Target::Existing {
        id: horizons_core::service::TaskId(task.id),
        expected_revision: revision.to_string(),
    }
}

#[test]
fn generated_trees_and_edits_round_trip_through_undo() -> Result<()> {
    for seed in [3, 73, 1987, 0xBEAD_1234] {
        let mut rng = Choices(seed);
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(store::open(dir.path(), false, Fixed.now().date_naive()).unwrap());
        let api = MutationService::new(
            db.clone(),
            ExecutionContext {
                workspace_id: "seeded".into(),
                actor: Actor {
                    id: "test".into(),
                    kind: ActorKind::Automation,
                },
                policy: MutationPolicy::full(),
                timezone: "Australia/Brisbane".into(),
            },
            Arc::new(Fixed),
        );
        let generation: String = db.with_connection(|c| {
            c.query_row("SELECT generation FROM workspace_metadata", [], |r| {
                r.get(0)
            })
        })?;
        let apply = |nonce, operations| {
            api.apply(MutationRequest {
                api_version: 1,
                request_id: format!("{}-{nonce}", Fixed.now().timestamp()),
                generation: generation.clone(),
                operations,
            })
        };

        // Each child chooses a preceding node. Every node reaches the root.
        let tree = apply(
            0,
            (0..8)
                .map(|n| Operation::CreateTask {
                    reference: Some(format!("t{n}")),
                    title: format!("Task {n}"),
                    project: None,
                    schedule: None,
                    parent: (n > 0).then(|| Target::Created {
                        temp_ref: format!("t{}", rng.pick(n)),
                    }),
                })
                .collect(),
        )?;
        let tasks = store::load(&db)?;
        let baseline = state(&db)?;
        let original = counter(&db);
        let root = target(&db, &tasks[0]);
        let cycle = apply(
            1,
            vec![
                Operation::SetPriority {
                    target: root.clone(),
                    priority: true,
                },
                Operation::SetParent {
                    target: root.clone(),
                    parent: Some(target(&db, &tasks[7])),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(
            (cycle.code, cycle.operation_index),
            (Code::InvalidParent, Some(1))
        );
        assert_eq!(state(&db)?, baseline);
        assert_eq!(counter(&db), original);

        let mut history = Vec::new();
        for n in 2..18 {
            let items = store::load(&db)?;
            let index = rng.pick(8);
            let item = &items[index];
            let selected = target(&db, item);
            let before = state(&db)?;
            let mark = counter(&db);
            let date = ["0001-01-01", "2028-02-29", "2028-12-31", "9999-12-31"][rng.pick(4)]
                .parse()
                .unwrap();
            let op = match rng.pick(7) {
                0 => Operation::SetCompletion {
                    target: selected,
                    completed: !item.done,
                },
                1 => Operation::SetParent {
                    target: selected,
                    parent: (index > 0).then(|| target(&db, &items[rng.pick(index)])),
                },
                2 => Operation::SetSchedule {
                    target: selected,
                    schedule: When {
                        horizon: ApiHorizon::Day,
                        date: Some(date),
                        end_date: None,
                        start: Some("23:59".into()),
                        end: Some("24:00".into()),
                        repeat: None,
                    },
                },
                3 => Operation::SetDeadline {
                    target: selected,
                    deadline: Some(date),
                },
                4 => Operation::UpdateTask {
                    target: selected,
                    title: Patch::Set(format!("Revision {n}")),
                    notes: Patch::Unchanged,
                    add_tags: vec!["#review".into()],
                    remove_tags: vec![],
                },
                5 => Operation::SetPriority {
                    target: selected,
                    priority: !item.priority,
                },
                _ => Operation::SetPriority {
                    target: selected,
                    priority: item.priority,
                },
            };
            let outcome = apply(n, vec![op])?;
            let after = state(&db)?;
            if outcome.status == Status::Unchanged {
                assert_eq!(after, before);
                assert_eq!(counter(&db), mark);
            } else {
                assert_eq!(outcome.status, Status::Applied);
                assert_ne!(after, before);
                assert!(counter(&db) > mark);
                history.push((outcome.change_set.id, before, n));
            }
        }
        for (id, before, n) in history.into_iter().rev() {
            let mark = counter(&db);
            assert_eq!(api.undo(&id)?.status, Status::Undone);
            assert_eq!(state(&db)?, before, "seed {seed}, step {n}");
            assert!(counter(&db) > mark);
        }
        api.undo(&tree.change_set.id)?;
        assert!(state(&db)?.is_empty());
        db.with_connection(|c| {
            assert_eq!(
                c.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?,
                "ok"
            );
            assert!(!c.prepare("PRAGMA foreign_key_check")?.exists([])?);
            Ok(())
        })?;
    }
    Ok(())
}
