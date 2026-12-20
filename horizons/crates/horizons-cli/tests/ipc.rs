#![cfg(debug_assertions)]

mod common;

use common::Profile;
use horizons_core::store;
use horizons_ipc::{Refusal, serve};
use serde_json::json;
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

#[test]
fn desktop_and_standalone_commands_share_receipts_and_preview_guards() {
    let p = Profile::new();
    let dir = store::profile(p.root.path(), false);
    let status = p.ok(&["status", "--new-request-id"]);
    let capture = [
        "task",
        "create",
        "Before launch",
        "--request-id",
        status["request_id"].as_str().unwrap(),
        "--generation",
        status["generation"].as_str().unwrap(),
    ];
    let original = p.ok(&capture);
    let fresh = p.ok(&["status", "--new-request-id"]);
    let request = json!({
        "api_version":1,"generation":fresh["generation"],"request_id":fresh["request_id"],
        "operations":[{"op":"create_task","title":"While running"}]
    });
    fs::write(
        p.root.path().join("ipc.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    let standalone = p.ok(&["preview", "--file", "ipc.json"]);

    let db = Arc::new(store::open_profile(&dir, false, chrono::Local::now().date_naive()).unwrap());
    let owner = Arc::downgrade(&db);
    let changes = Arc::new(AtomicUsize::new(0));
    let observed = changes.clone();
    let listener = serve(&dir, move |call| {
        let reply = call.execute(owner.upgrade().unwrap(), false);
        if reply.changed() {
            observed.fetch_add(1, Ordering::SeqCst);
        }
        reply.send();
    })
    .unwrap();

    let retry = p.ok(&capture);
    assert_eq!(retry["replayed"], true);
    assert_eq!(retry["change_set"], original["change_set"]);
    let preview = p.ok(&["preview", "--file", "ipc.json"]);
    assert_eq!(standalone["preview_token"], preview["preview_token"]);
    assert_eq!(preview["changes"][0]["after"]["title"], "While running");
    assert_eq!(store::load(&db).unwrap().len(), 1);
    assert_eq!(changes.load(Ordering::SeqCst), 0);

    let apply = [
        "apply",
        "--file",
        "ipc.json",
        "--expect-preview",
        standalone["preview_token"].as_str().unwrap(),
    ];
    // Two clients racing the same reviewed request must publish one change.
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| p.ok(&apply));
        let b = p.ok(&apply);
        (a.join().unwrap(), b)
    });
    let (saved, replay) = if a["replayed"] == true {
        (b, a)
    } else {
        (a, b)
    };
    assert_eq!(saved["status"], "applied");
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["change_set"], saved["change_set"]);
    assert_eq!(changes.load(Ordering::SeqCst), 1);
    assert_eq!(store::load(&db).unwrap().len(), 2);
    drop(listener);
    drop(db);

    let retry = p.ok(&apply);
    assert_eq!(retry["replayed"], true);
    assert_eq!(retry["change_set"], saved["change_set"]);
    assert_eq!(p.ok(&["task", "list"])["total"], 2);
}

#[test]
fn editing_blocks_writes_without_leaking_notes_or_crossing_profiles() {
    let p = Profile::new();
    let day = chrono::Local::now().date_naive();
    let demo = store::profile(p.root.path(), true);
    store::open_profile(&demo, false, day).unwrap();
    let created = p.ok(&["task", "create", "Personal task"]);
    let id = created["change_set"]["operations"][0]["task_id"]
        .as_str()
        .unwrap();
    let dir = store::profile(p.root.path(), false);
    let db = Arc::new(store::open_profile(&dir, false, day).unwrap());
    store::autosave(
        &db,
        id.parse().unwrap(),
        "Personal task",
        "privatecontents",
        "",
    )
    .unwrap();
    let owner = Arc::downgrade(&db);
    let _listener = serve(&dir, move |call| {
        if call.is_write() {
            call.editing()
        } else {
            call.execute(owner.upgrade().unwrap(), false)
                .with_edits()
                .send()
        }
    })
    .unwrap();

    let task = p.ok(&["task", "get", id]);
    assert_eq!(task["desktop_edits_excluded"], true);
    assert_eq!(task["task"]["title"], "Personal task");
    assert!(task.get("notes").is_none());
    assert_eq!(p.ok(&["search", "privatecontents"])["total"], 0);
    assert_eq!(
        p.err(&["task", "create", "Blocked"], 3)["code"],
        "desktop_editing"
    );
    p.ok(&["--profile", "demo", "task", "create", "Demo only"]);
    let demo_list = p.ok(&["--profile", "demo", "task", "list"]);
    assert_eq!(demo_list["total"], 1);
    assert_eq!(demo_list["items"][0]["title"], "Demo only");
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn saved_preview_and_refused_apply_can_resume_after_draft_resolution() {
    let p = Profile::new();
    let dir = store::profile(p.root.path(), false);
    let status = p.ok(&["status", "--new-request-id"]);
    let request = json!({
        "api_version":1, "generation":status["generation"], "request_id":status["request_id"],
        "operations":[{"op":"create_task","title":"Private request title"}]
    });
    fs::write(p.root.path().join("plan.json"), request.to_string()).unwrap();
    let preview = ["preview", "--file", "plan.json"];
    let standalone = p.ok(&preview);
    let apply = [
        "apply",
        "--file",
        "plan.json",
        "--expect-preview",
        standalone["preview_token"].as_str().unwrap(),
    ];

    // Control the desktop decision independently of the real socket and CLI.
    let state = Arc::new(Mutex::new(Some(Refusal::Editing)));
    let desktop = state.clone();
    let db = Arc::new(store::open_profile(&dir, false, chrono::Local::now().date_naive()).unwrap());
    let owner = Arc::downgrade(&db);
    let _listener = serve(&dir, move |call| {
        let reason = *desktop.lock().unwrap();
        match reason {
            Some(Refusal::Editing) if !call.is_write() => call
                .execute(owner.upgrade().unwrap(), false)
                .with_edits()
                .send(),
            Some(reason) => call.refuse(reason),
            None => call.execute(owner.upgrade().unwrap(), false).send(),
        }
    })
    .unwrap();

    let saved = p.ok(&preview);
    assert_eq!(saved["desktop_edits_excluded"], true);
    assert_eq!(saved["preview_token"], standalone["preview_token"]);
    let error = p.err(&apply, 3);
    assert_eq!(error["code"], "desktop_editing");
    assert!(error["message"].as_str().unwrap().contains("Drafts"));
    assert!(!error.to_string().contains("Private request title"));

    for reason in [Refusal::Busy, Refusal::Recovery] {
        *state.lock().unwrap() = Some(reason);
        for args in [&["status"][..], &preview, &apply] {
            let error = p.err(args, 3);
            assert_eq!(error["code"], "profile_busy");
            assert_eq!(error["retryable"], true);
            assert!(!error.to_string().contains("Private request title"));
            if reason == Refusal::Recovery {
                assert!(error["message"].as_str().unwrap().contains("Retry reload"));
            }
        }
    }
    assert!(store::load(&db).unwrap().is_empty());
    *state.lock().unwrap() = None;
    assert_eq!(p.ok(&preview), standalone);
    assert_eq!(p.ok(&apply)["status"], "applied");
    assert_eq!(p.ok(&apply)["replayed"], true);
    assert_eq!(store::load(&db).unwrap().len(), 1);
}

#[test]
fn busy_desktop_rejects_commands_without_a_second_writer() {
    let p = Profile::new();
    let dir = store::profile(p.root.path(), false);
    let status = p.ok(&["status", "--new-request-id"]);
    let db = store::open_profile(&dir, false, chrono::Local::now().date_naive()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let _listener = serve(&dir, move |call| {
        assert!(call.is_write());
        observed.fetch_add(1, Ordering::SeqCst);
        call.busy();
    })
    .unwrap();
    let error = p.err(
        &[
            "task",
            "create",
            "Must not persist",
            "--request-id",
            status["request_id"].as_str().unwrap(),
            "--generation",
            status["generation"].as_str().unwrap(),
        ],
        3,
    );
    assert_eq!(error["retryable"], true);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(store::load(&db).unwrap().is_empty());
}

#[test]
fn lost_reply_returns_the_identity_for_a_safe_retry() {
    let p = Profile {
        root: tempfile::tempdir().unwrap(),
    };
    let dir = store::profile(p.root.path(), false);
    let db = Arc::new(store::open_profile(&dir, false, chrono::Local::now().date_naive()).unwrap());
    let owner = Arc::downgrade(&db);
    let listener = serve(&dir, move |call| {
        let reply = call.execute(owner.upgrade().unwrap(), false);
        // Simulate a lost response after commit, but allow generation discovery.
        if !reply.changed() {
            reply.send();
        }
    })
    .unwrap();
    let error = p.err(&["task", "create", "Exactly once"], 1);
    assert_eq!(error["code"], "outcome_unknown");
    assert_eq!(error["retryable"], false);
    assert_eq!(store::load(&db).unwrap().len(), 1);
    drop(listener);
    drop(db);
    let retry = p.ok(&[
        "task",
        "create",
        "Exactly once",
        "--request-id",
        error["request_id"].as_str().unwrap(),
        "--generation",
        error["generation"].as_str().unwrap(),
    ]);
    assert_eq!(retry["replayed"], true);
    assert_eq!(p.ok(&["task", "list"])["total"], 1);
}
