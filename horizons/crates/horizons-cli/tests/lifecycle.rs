#![cfg(debug_assertions)]

mod common;
use common::Profile;
use horizons_core::store::{self, recovery};
use std::{fs, process::Stdio};

#[test]
fn help_and_errors_do_not_create_profiles() {
    let p = Profile::uninitialized();
    for args in [
        &["--help"][..],
        &["--version"],
        &["apply", "--help"],
        &["task", "create", "--help"],
    ] {
        let out = p.command().args(args).output().unwrap();
        assert!(out.status.success() && !out.stdout.is_empty() && out.stderr.is_empty());
    }
    let error = p.err(&["unknown", "confidential"], 2);
    assert!(!error.to_string().contains("confidential"));
    assert_eq!(p.ok(&["status"])["initialized"], false);
    for args in [&["today"][..], &["task", "create", "Draft"]] {
        assert_eq!(p.err(args, 1)["code"], "profile_not_initialized");
    }
    assert!(!p.root.path().join("Horizons").exists());
    let dir = store::profile(p.root.path(), false);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("data.db");
    fs::write(&file, []).unwrap();
    assert_eq!(p.ok(&["status"])["initialized"], false);
    assert_eq!(fs::metadata(file).unwrap().len(), 0);
}

#[test]
fn desktop_ownership_and_profile_isolation() {
    let p = Profile::uninitialized();
    let day = chrono::Local::now().date_naive();
    let personal = store::profile(p.root.path(), false);
    let db = store::open(&personal, false, day).unwrap();
    store::open(&store::profile(p.root.path(), true), true, day).unwrap();
    assert_eq!(
        p.ok(&["--profile", "demo", "--pretty", "status"])["profile"],
        "demo"
    );
    assert!(p.command().arg("--help").output().unwrap().status.success());
    p.err(&["task", "get", "0"], 2);
    fs::write(p.root.path().join("bad.json"), "{").unwrap();
    p.err(&["apply", "--file", "bad.json"], 2);
    for args in [&["today"][..], &["status"], &["task", "create", "blocked"]] {
        let err = p.err(args, 3);
        assert_eq!(err["code"], "profile_busy");
        assert_eq!(err["retryable"], true);
    }
    assert!(store::load(&db).unwrap().is_empty());
    drop(db);
    let title = "论文 🦀 \"$HOME\" ';& | <输出>";
    p.ok(&["task", "create", title]);
    let db = store::open(&personal, false, day).unwrap();
    assert_eq!(store::load(&db).unwrap()[0].title, title);
    let backups = recovery::snapshots(&db).unwrap();
    assert_eq!(backups.len(), 1);
    recovery::restore(&db, &backups[0]).unwrap();
    assert!(store::load(&db).unwrap().is_empty());
}

#[test]
fn restart_after_restore_rejects_receipts_from_the_old_generation() {
    let p = Profile::new();
    let day = chrono::Local::now().date_naive();
    let dir = store::profile(p.root.path(), false);
    let status = p.ok(&["status", "--new-request-id"]);
    let create = [
        "task",
        "create",
        "Keep",
        "--generation",
        status["generation"].as_str().unwrap(),
        "--request-id",
        status["request_id"].as_str().unwrap(),
    ];
    p.ok(&create);
    let db = store::open_profile(&dir, false, day).unwrap();
    let backup = recovery::snapshot(&db, "manual").unwrap();
    drop(db);
    p.ok(&["task", "create", "After snapshot"]);
    let db = store::open_profile(&dir, false, day).unwrap();
    recovery::restore(&db, &backup).unwrap();
    drop(db);

    let restored = p.ok(&["status"]);
    assert_ne!(restored["generation"], status["generation"]);
    assert_eq!(p.err(&create, 1)["code"], "profile_generation_changed");
    let tasks = p.ok(&["task", "list"]);
    assert_eq!(tasks["total"], 1);
    assert_eq!(tasks["items"][0]["title"], "Keep");
    let fresh = p.ok(&["task", "create", "New work"]);
    assert_eq!(fresh["generation"], restored["generation"]);
    assert_eq!(p.ok(&["task", "list"])["total"], 2);
}

#[test]
fn lost_response_replays_even_when_backup_storage_is_unavailable() {
    let p = Profile::new();
    let status = p.ok(&["status", "--new-request-id"]);
    let args = [
        "task",
        "create",
        "Capture",
        "--generation",
        status["generation"].as_str().unwrap(),
        "--request-id",
        status["request_id"].as_str().unwrap(),
    ];
    assert!(
        p.command()
            .args(args)
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    let dir = store::profile(p.root.path(), false);
    fs::rename(dir.join("Snapshots"), dir.join("old")).unwrap();
    fs::write(dir.join("Snapshots"), "unavailable").unwrap();
    assert_eq!(p.ok(&args)["replayed"], true);
    assert_eq!(
        p.err(&["task", "create", "new"], 1)["code"],
        "backup_failed"
    );
    assert_eq!(p.ok(&["task", "list"])["total"], 1);
    let db = store::open(&dir, false, chrono::Local::now().date_naive()).unwrap();
    recovery::set(&db, "daily", "off").unwrap();
    drop(db);
    p.ok(&["task", "create", "new"]);
    assert_eq!(p.ok(&["task", "list"])["total"], 2);
}

// Race a real process termination against one atomic request. Scheduling may
// let the child finish first. Both outcomes must converge on one complete batch.
#[test]
fn interrupted_batch_can_be_retried_without_partial_or_duplicate_tasks() {
    use std::time::{Duration, Instant};
    let p = Profile::new();
    let status = p.ok(&["status", "--new-request-id"]);
    let dir = store::profile(p.root.path(), false);
    let snapshots = dir.join("Snapshots");
    assert!(!snapshots.exists());
    let operations: Vec<_> = (0..100)
        .map(|n| serde_json::json!({"op":"create_task","title":format!("Task {n}")}))
        .collect();
    let request = serde_json::json!({"api_version":1,"request_id":status["request_id"],"generation":status["generation"],"operations":operations});
    fs::write(p.root.path().join("batch.json"), request.to_string()).unwrap();
    let args = ["apply", "--file", "batch.json"];
    let mut child = p
        .command()
        .args(args)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CLI did not finish or acquire the profile");
        }
        // First daily backup signals that the CLI owns this fresh profile.
        if snapshots.exists() {
            std::thread::sleep(Duration::from_millis(12));
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    child.wait().unwrap();
    let total = p.ok(&["task", "list"])["total"].as_u64().unwrap();
    assert!(matches!(total, 0 | 100));
    assert_eq!(p.ok(&args)["replayed"], total == 100);
    assert_eq!(p.ok(&["task", "list"])["total"], 100);
}
