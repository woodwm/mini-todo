#![cfg(debug_assertions)]

mod common;

use common::Profile;
use serde_json::{Value, json};
use std::{fs, io::Write, process::Stdio};

fn capture_request(p: &Profile) -> Value {
    let status = p.ok(&["status", "--new-request-id"]);
    json!({
        "api_version":1,
        "request_id":status["request_id"],
        "generation":status["generation"],
        "operations":[{"op":"create_task","title":"Plan","ref":"plan"}]
    })
}

#[test]
fn explicit_retries_and_stale_task_revisions() {
    let p = Profile::new();
    let status = p.ok(&["status", "--new-request-id"]);
    let request = status["request_id"].as_str().unwrap();
    let generation = status["generation"].as_str().unwrap();
    let create = [
        "task",
        "create",
        "Review",
        "--request-id",
        request,
        "--generation",
        generation,
        "--date",
        "2028-02-29",
        "--start",
        "09:00",
        "--end",
        "10:30",
    ];
    let created = p.ok(&create);
    assert_eq!(created["request_id"], request);
    assert_eq!(created["generation"], generation);
    assert_eq!(created["status"], "applied");
    assert!(created.get("api_version").is_none());
    let replay = p.ok(&create);
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["change_set"], created["change_set"]);
    let mut altered = create;
    altered[2] = "Another title";
    assert_eq!(p.err(&altered, 1)["code"], "idempotency_conflict");
    let id = created["change_set"]["operations"][0]["task_id"]
        .as_str()
        .unwrap();
    let before = p.ok(&["task", "get", id]);
    assert_eq!(before["task"]["scheduled_start"], "2028-02-29");
    assert_eq!(
        before["task"]["block"],
        json!({"start":"09:00","end":"10:30"})
    );
    let revision = before["revision"].as_str().unwrap();
    let complete = [
        "task",
        "complete",
        id,
        "--revision",
        revision,
        "--generation",
        generation,
    ];
    let done = p.ok(&complete);
    assert_eq!(done["status"], "applied");
    assert_eq!(p.err(&complete, 1)["code"], "revision_conflict");
    let after = p.ok(&["task", "get", id]);
    assert_ne!(after["revision"], revision);
    let reopened = p.ok(&[
        "task",
        "reopen",
        id,
        "--revision",
        after["revision"].as_str().unwrap(),
        "--generation",
        generation,
    ]);
    assert_eq!(reopened["status"], "applied");
}

#[test]
fn preview_from_stdin_and_guarded_apply_across_processes() {
    let p = Profile::new();
    let req = capture_request(&p);
    let file = p.root.path().join("plan.json");
    let payload = serde_json::to_vec(&req).unwrap();
    fs::write(&file, &payload).unwrap();
    let file = file.to_str().unwrap();
    let mut child = p
        .command()
        .arg("preview")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&payload).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    let data = &preview["data"];
    assert_eq!(data["request_id"], req["request_id"]);
    assert_eq!(data["generation"], req["generation"]);
    assert!(data.get("api_version").is_none());
    let token = data["preview_token"].as_str().unwrap();
    assert_eq!(p.ok(&["task", "list"])["total"], 0);
    p.ok(&["task", "create", "Intervening edit"]);
    assert_eq!(
        p.err(&["apply", "--file", file, "--expect-preview", token], 1)["code"],
        "preview_stale"
    );
    let fresh = p.ok(&["preview", "--file", file]);
    let apply = [
        "apply",
        "--file",
        file,
        "--expect-preview",
        fresh["preview_token"].as_str().unwrap(),
    ];
    let applied = p.ok(&apply);
    assert_eq!(applied["status"], "applied");
    assert_eq!(p.ok(&apply)["replayed"], true);
}

#[test]
fn invalid_or_sensitive_requests_never_echo_private_text() {
    let p = Profile::new();
    let created = p.ok(&["task", "create", "Draft"]);
    let op = &created["change_set"]["operations"][0];
    let mut request = capture_request(&p);
    request["operations"] = json!([{
        "op":"update_task",
        "target":{"id":op["task_id"],"expected_revision":op["after_revision"]},
        "notes":"secret body"
    }]);
    let path = p.root.path().join("input.json");
    let file = path.to_str().unwrap();
    fs::write(&path, serde_json::to_vec(&request).unwrap()).unwrap();
    for cmd in ["preview", "apply"] {
        let out = p.command().args([cmd, "--file", file]).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("secret body"));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("secret body"));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["error"]["code"],
            "permission_denied"
        );
    }
    fs::write(&path, b"invalid secret body").unwrap();
    let err = p.err(&["apply", "--file", file], 2);
    assert!(!err.to_string().contains("secret body"));
    fs::write(&path, vec![b' '; 1_048_577]).unwrap();
    assert_eq!(
        p.err(&["preview", "--file", file], 2)["code"],
        "batch_limit_exceeded"
    );
    p.err(&["task", "create", "Draft", "--generation", "abc"], 2);
    p.err(&["task", "create", "Draft", "--request-id", "abc"], 2);
}
