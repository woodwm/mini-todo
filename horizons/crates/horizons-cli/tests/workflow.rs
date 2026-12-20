#![cfg(debug_assertions)]

mod common;

use common::Profile;
use serde_json::{Value, json};
use std::{fs, time::Instant};

// Each Profile invocation starts a fresh process. Reuse the exact serialized
// request so a retry tests the persisted receipt, not in-process state.
fn plan(p: &Profile, operations: Vec<Value>) {
    let status = p.ok(&["status", "--new-request-id"]);
    let request = json!({
        "api_version": 1,
        "request_id": status["request_id"],
        "generation": status["generation"],
        "operations": operations,
    });
    fs::write(
        p.root.path().join("plan.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
}

fn guarded_apply(p: &Profile, preview: &Value) -> Value {
    let args = [
        "apply",
        "--file",
        "plan.json",
        "--expect-preview",
        preview["preview_token"].as_str().unwrap(),
    ];
    let result = p.ok(&args);
    assert_eq!(result["status"], "applied");
    let again = p.ok(&args);
    assert_eq!(again["status"], "already_applied");
    assert_eq!(again["change_set"], result["change_set"]);
    result
}

#[test]
fn plan_twenty_subtasks_reschedule_and_complete_a_monthly_task_once() {
    let p = Profile::new();
    let mut ops = vec![json!({"op":"create_task","title":"Research","ref":"root"})];
    for i in 1..=20 {
        ops.push(json!({
            "op":"create_task","title":format!("Review {i}"),
            "parent":{"temp_ref":"root"}
        }));
    }
    plan(&p, ops);
    let preview = p.ok(&["preview", "--file", "plan.json"]);
    let changes = preview["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 21);
    for child in &changes[1..] {
        assert_eq!(child["after"]["parent"], changes[0]["target"]);
    }
    assert_eq!(p.ok(&["task", "list"])["total"], 0);
    let created = guarded_apply(&p, &preview);
    let ops = &created["change_set"]["operations"];
    let parent = ops[0]["task_id"].as_str().unwrap();
    let child = ops[1]["task_id"].as_str().unwrap();
    assert_eq!(p.ok(&["task", "list", "--parent", parent])["total"], 20);
    let target = json!({"id":child,"expected_revision":ops[1]["after_revision"]});
    plan(
        &p,
        vec![
            json!({"op":"set_schedule","target":target,
            "schedule":{"horizon":"day","date":"2028-01-31","repeat":"monthly"}}),
            json!({"op":"set_deadline","target":target,"deadline":"2028-02-10"}),
        ],
    );
    let preview = p.ok(&["preview", "--file", "plan.json"]);
    assert_eq!(preview["changes"][0]["after"]["repeat"], "monthly");
    guarded_apply(&p, &preview);

    let current = p.ok(&["task", "get", child]);
    let target = json!({"id":child,"expected_revision":current["revision"]});
    plan(
        &p,
        vec![json!({"op":"set_schedule","target":target,
        "schedule":{"horizon":"day","date":"2028-02-29"}})],
    );
    let preview = p.ok(&["preview", "--file", "plan.json"]);
    assert!(
        preview["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["kind"] == "scheduled_after_deadline")
    );
    guarded_apply(&p, &preview);
    let current = p.ok(&["task", "get", child]);
    assert_eq!(current["task"]["deadline"], "2028-02-10");
    assert_eq!(current["repeat"], "monthly");
    let status = p.ok(&["status", "--new-request-id"]);
    let complete = [
        "task",
        "complete",
        child,
        "--generation",
        current["generation"].as_str().unwrap(),
        "--revision",
        current["revision"].as_str().unwrap(),
        "--request-id",
        status["request_id"].as_str().unwrap(),
    ];
    let done = p.ok(&complete);
    assert_eq!(p.ok(&complete)["change_set"], done["change_set"]);
    let next = done["change_set"]["operations"][0]["occurrence"]
        .as_str()
        .unwrap();
    let next_task = p.ok(&["task", "get", next]);
    assert_eq!(next_task["task"]["parent_id"], parent);
    assert_eq!(next_task["task"]["scheduled_start"], "2028-03-29");
    assert_eq!(
        p.ok(&["task", "get", parent])["task"]["progress"],
        json!({"completed":1,"total":21})
    );
    assert_eq!(p.ok(&["task", "list"])["total"], 22);
}

#[test]
fn undo_bulk_completion_of_a_repeating_child_survives_reopen() {
    use horizons_core::{
        application::{Commands, PreparedCommand},
        domain::Change,
    };

    let p = Profile::new();
    plan(
        &p,
        vec![
            json!({"op":"create_task","title":"Parent","ref":"root"}),
            json!({"op":"create_task","title":"Weekly","parent":{"temp_ref":"root"}}),
            json!({"op":"create_task","title":"Once","parent":{"temp_ref":"root"}}),
        ],
    );
    let created = guarded_apply(&p, &p.ok(&["preview", "--file", "plan.json"]));
    let ops = &created["change_set"]["operations"];
    let parent = ops[0]["task_id"].as_str().unwrap();
    let child = ops[1]["task_id"].as_str().unwrap();
    plan(
        &p,
        vec![json!({
            "op":"set_schedule",
            "target":{"id":child,"expected_revision":ops[1]["after_revision"]},
            "schedule":{"horizon":"day","date":"2028-02-29","repeat":"weekly"}
        })],
    );
    guarded_apply(&p, &p.ok(&["preview", "--file", "plan.json"]));

    // Only the desktop session owns an undo stack. Complete both children
    // through its command path and reopen from independent CLI processes.
    let day = chrono::Local::now().date_naive();
    let db = p.open_at(day);
    let (mut items, mut projects) = db.read_snapshot(true).unwrap();
    let mut commands = Commands::default();
    let batch = Change::Batch(
        items
            .iter()
            .filter(|item| item.parent.is_some())
            .map(|item| Change::Complete(item.id, true))
            .collect(),
    );
    let saved = db
        .execute(PreparedCommand::new(batch, &items, &projects, day))
        .unwrap();
    commands.apply(saved, &mut items, &mut projects);
    assert_eq!(items.iter().filter(|item| item.done).count(), 2);
    let occurrence = items
        .iter()
        .find(|item| item.parent.is_some() && !item.done)
        .unwrap();
    assert_eq!(occurrence.parent.unwrap().to_string(), parent);
    assert_eq!(occurrence.period.unwrap().to_string(), "2028-03-07");
    let undone = db.execute(commands.undo().unwrap()).unwrap();
    commands.apply(undone, &mut items, &mut projects);
    assert!(!commands.can_undo());
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|item| !item.done));
    drop(db);

    assert_eq!(p.ok(&["task", "list", "--open"])["total"], 3);
    assert_eq!(p.ok(&["task", "list", "--completed"])["total"], 0);
    let reopened = p.ok(&["task", "get", child]);
    assert_eq!(reopened["repeat"], "weekly");
    assert_eq!(reopened["task"]["scheduled_start"], "2028-02-29");
    assert_eq!(
        p.ok(&["task", "get", parent])["task"]["progress"],
        json!({"completed":0,"total":2})
    );
}

#[test]
fn direct_and_desktop_routes_preserve_order_revisions_rollback_and_receipts() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    fn run(remote: bool) -> Value {
        let p = Profile::uninitialized();
        let db = p.open();
        let writes = Arc::new(AtomicUsize::new(0));
        let listener = if remote {
            let db = Arc::new(db);
            let changes = writes.clone();
            let owner = Arc::downgrade(&db);
            let listener = horizons_ipc::serve(&p.dir(), move |call| {
                let reply = call.execute(&owner.upgrade().unwrap(), false);
                if reply.changed() {
                    changes.fetch_add(1, Ordering::SeqCst);
                }
                reply.send();
            })
            .unwrap();
            Some((listener, db))
        } else {
            drop(db);
            None
        };
        plan(
            &p,
            vec![
                json!({"op":"create_task","title":"Parent","ref":"root"}),
                json!({"op":"create_task","title":"Child","parent":{"temp_ref":"root"},"schedule":{"horizon":"day","date":"2028-01-31","repeat":"monthly"}}),
            ],
        );
        let created = guarded_apply(&p, &p.ok(&["preview", "--file", "plan.json"]));
        let ops = &created["change_set"]["operations"];
        let parent = ops[0]["task_id"].as_str().unwrap();
        let child = ops[1]["task_id"].as_str().unwrap();
        let before = p.ok(&["task", "get", child]);
        let target = json!({"id":child,"expected_revision":before["revision"]});
        plan(
            &p,
            vec![
                json!({"op":"set_priority","target":target,"priority":true}),
                json!({"op":"set_schedule","target":target,
                    "schedule":{"horizon":"day","date":"2028-02-29","start":"11:00","end":"09:00"}}),
                json!({"op":"create_task","title":"Never committed"}),
            ],
        );
        // A middle failure must leave the earlier edit and revision untouched
        // and prevent the following create on both routes.
        let errors = ["preview", "apply"].map(|command| {
            let error = p.err(&[command, "--file", "plan.json"], 2);
            assert_eq!(error["code"], "invalid_schedule");
            assert_eq!(error["operation_index"], 1);
            assert_eq!(p.ok(&["task", "get", child]), before);
            assert_eq!(p.ok(&["task", "list"])["total"], 2);
            error
        });

        let status = p.ok(&["status", "--new-request-id"]);
        let complete = [
            "task",
            "complete",
            child,
            "--revision",
            before["revision"].as_str().unwrap(),
            "--generation",
            status["generation"].as_str().unwrap(),
            "--request-id",
            status["request_id"].as_str().unwrap(),
        ];
        let done = p.ok(&complete);
        let next = done["change_set"]["operations"][0]["occurrence"]
            .as_str()
            .unwrap();
        assert_eq!(p.ok(&complete)["change_set"], done["change_set"]);
        assert_eq!(writes.load(Ordering::SeqCst), if remote { 2 } else { 0 });
        // Reopen without the listener and prove the original receipt survived.
        drop(listener);
        let replay = p.ok(&complete);
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["change_set"], done["change_set"]);
        let (parent_row, child_row, next_row) = (
            p.ok(&["task", "get", parent]),
            p.ok(&["task", "get", child]),
            p.ok(&["task", "get", next]),
        );
        assert_eq!(
            parent_row["task"]["progress"],
            json!({"completed":1,"total":2})
        );
        assert_eq!(next_row["task"]["parent_id"], parent);
        assert_eq!(next_row["task"]["scheduled_start"], "2028-02-29");
        assert_ne!(before["revision"], child_row["revision"]);
        let list = p.ok(&["task", "list"]);
        assert_eq!(list["total"], 3);
        assert!(child_row["completed_on"].is_string());
        let role = |id: &Value| {
            let id = id.as_str().unwrap();
            if id == parent {
                "parent"
            } else if id == child {
                "child"
            } else {
                assert_eq!(id, next);
                "next"
            }
        };
        let mut rows = list["items"].as_array().unwrap().clone();
        for row in &mut rows {
            row["id"] = json!(role(&row["id"]));
            if !row["parent_id"].is_null() {
                row["parent_id"] = json!(role(&row["parent_id"]));
            }
        }
        json!({
            "rows":rows,
            "errors":errors,
            "revisions":[before["revision"],parent_row["revision"],child_row["revision"],next_row["revision"]]
        })
    }
    assert_eq!(run(false), run(true));
}

// cargo test -p horizons-cli --test workflow -- --ignored --nocapture
#[test]
#[ignore = "manual process timing, including profile open and JSON output"]
fn measure_cli_context_and_batch_preview() {
    for count in [100, 1_000, 10_000] {
        let p = Profile::uninitialized();
        let db = p.open();
        let operations = db.seed_context_tasks(count).unwrap().into_iter().map(|(id, revision)| {
            json!({"op":"set_schedule","target":{"id":id.to_string(),"expected_revision":revision.to_string()},
                   "schedule":{"horizon":"day","date":"2028-03-01"}})
        }).collect();
        drop(db);
        plan(&p, operations);
        for args in [
            ["context", "--scope", "week"],
            ["preview", "--file", "plan.json"],
        ] {
            let mut samples = Vec::new();
            for _ in 0..3 {
                let start = Instant::now();
                let result = p.ok(&args);
                samples.push(start.elapsed());
                if args[0] == "context" {
                    assert_eq!(result["total"], count);
                } else {
                    assert_eq!(result["changes"].as_array().unwrap().len(), 100);
                }
            }
            samples.sort_unstable();
            eprintln!(
                "{count} tasks with 4 KiB notes, {args:?}, median over 3 processes {:?}",
                samples[1]
            );
        }
    }
}

#[test]
#[ignore = "debug-only process timings on isolated direct and live IPC profiles"]
fn measure_routes() {
    use std::sync::Arc;
    for remote in [false, true] {
        for trial in 0..5 {
            let p = Profile::uninitialized();
            let db = Arc::new(p.open());
            db.seed_context_tasks(10_000).unwrap();
            let owner = Arc::downgrade(&db);
            let _listener = if remote {
                let listener = horizons_ipc::serve(&p.dir(), move |call| {
                    let db = owner.upgrade().unwrap();
                    let response = call.execute(&db, false);
                    if response.changed() {
                        let start = Instant::now();
                        let (items, _) = db.read_snapshot(true).unwrap();
                        eprintln!("refresh={} us", start.elapsed().as_micros());
                        assert_eq!(items.len(), 10_001);
                    }
                    response.send();
                })
                .unwrap();
                Some((listener, db))
            } else {
                drop(db);
                None
            };
            if trial == 0 {
                for args in [&["status"][..], &["task", "get", "5"], &["task", "list"]] {
                    p.ok(args);
                    let mut samples = Vec::new();
                    for _ in 0..30 {
                        let start = Instant::now();
                        p.ok(args);
                        samples.push(start.elapsed().as_micros());
                    }
                    samples.sort_unstable();
                    eprintln!(
                        "ipc={remote} {args:?} median={} p95={} us {samples:?}",
                        (samples[14] + samples[15]) / 2,
                        samples[28]
                    );
                }
            }
            plan(&p, vec![json!({"op":"create_task","title":"New task"})]);
            let time = |name: &str, args: &[&str]| {
                let start = Instant::now();
                let response = p.ok(args);
                eprintln!("ipc={remote} {name}={} us", start.elapsed().as_micros());
                response
            };
            let preview = time("preview", &["preview", "--file", "plan.json"]);
            let args = [
                "apply",
                "--file",
                "plan.json",
                "--expect-preview",
                preview["preview_token"].as_str().unwrap(),
            ];
            let applied = time("apply", &args);
            let replay = time("replay", &args);
            assert_eq!(applied["change_set"], replay["change_set"]);
            assert_eq!(replay["replayed"], true);
        }
    }
}
