#![cfg(debug_assertions)]

mod common;

use common::Profile;
use horizons_core::{
    Workspace,
    domain::{Change, Horizon, Placement, Schedule},
};
use serde_json::json;

const BOARD: i64 = 9_007_199_254_740_993;

// Seed through the desktop command store and drop the profile lock before
// invoking the CLI. The child spans leap day and the board ID exceeds 2^53.
fn seed(p: &Profile) -> (String, String) {
    let day = "2000-02-28".parse().unwrap();
    let db = Workspace::open(&Workspace::profile(p.root.path(), false), false, day).unwrap();
    let save = |change| db.commit(change).unwrap();
    save(Change::Project(BOARD, Some("Research".into())));
    let create = |title: &str, lane, parent, extra_days| {
        save(Change::Create {
            title: title.into(),
            place: Placement::new(lane, day),
            parent,
            project: Some((BOARD, None)),
            schedule: Schedule {
                extra_days,
                ..Default::default()
            },
        })
        .created
        .unwrap()
    };
    let parent = create("Paper", Horizon::Inbox, None, 0);
    let child = create("Review", Horizon::Today, Some(parent), 2);
    save(Change::Priority(child, true));
    save(Change::Details(
        child,
        "Review".into(),
        "privatecontents".into(),
        "Work, Research".into(),
    ));
    let done = create("Submitted", Horizon::Today, None, 0);
    save(Change::Complete(done, true));
    (parent.to_string(), child.to_string())
}

#[test]
fn list_search_and_versioned_details_share_task_ids_and_omit_notes() {
    let p = Profile::uninitialized();
    let (parent, child) = seed(&p);
    let board = BOARD.to_string();
    let list = p.ok(&[
        "task",
        "list",
        "--open",
        "--priority",
        "--overdue",
        "--parent",
        &parent,
        "--project",
        &board,
        "--horizon",
        "day",
        "--tag",
        "#work",
        "--tag",
        "Research",
    ]);
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], child);
    let done = p.ok(&["task", "list", "--completed"]);
    assert_eq!(done["total"], 1);
    assert_eq!(done["items"][0]["title"], "Submitted");
    let page = p.ok(&["task", "list", "--offset", "1", "--limit", "1"]);
    assert_eq!(page["items"], list["items"]);
    assert_eq!(page["has_more"], true);
    let found = p.ok(&[
        "search",
        "review #work board:research is:open",
        "--limit",
        "1",
    ]);
    assert_eq!(found["items"], list["items"]);
    assert_eq!(p.ok(&["search", "privatecontents"])["total"], 0);
    let detail = p.ok(&["task", "get", &child]);
    assert_eq!(detail["task"], list["items"][0]);
    assert_eq!(detail["parent_title"], "Paper");
    assert!(detail.get("notes").is_none());
    assert!(detail["revision"].is_string());
    assert_eq!(p.ok(&["task", "get", &parent])["child_ids"], json!([child]));
    let projects = p.ok(&["project", "list", "--limit", "1", "--offset", "0"]);
    assert_eq!(projects["items"][0]["id"], board);
    let project = p.ok(&["project", "get", &board]);
    assert_eq!(project["name"], "Research");
    assert_eq!(project["progress"], json!({"completed":1,"total":3}));
    assert_eq!(project["columns"][0]["id"], "0");
    assert!(project["revision"].is_string());
    assert!(project["generation"].is_string());
    assert_eq!(project["generation"], detail["generation"]);
}

#[test]
fn today_agenda_and_budgeted_context_include_the_right_work() {
    let p = Profile::uninitialized();
    let (_, child) = seed(&p);
    assert_eq!(p.ok(&["today"])["overdue"][0]["id"], child);
    let agenda = p.ok(&["agenda", "--from", "2000-02-29", "--to", "2000-03-01"]);
    assert_eq!(agenda["entries"].as_array().unwrap().len(), 1);
    assert_eq!(agenda["entries"][0]["task"]["id"], child);
    let completed = p.ok(&[
        "agenda",
        "--from",
        "2000-02-28",
        "--to",
        "2000-02-28",
        "--include-completed",
    ]);
    assert_eq!(completed["entries"].as_array().unwrap().len(), 2);
    let limited = p.ok(&[
        "context",
        "--scope",
        "week",
        "--max-tasks",
        "1",
        "--max-text-chars",
        "4",
    ]);
    assert_eq!(limited["scope"], "week");
    assert_eq!(limited["truncated"], true);
    assert_eq!(limited["tasks"].as_object().unwrap().len(), 1);
    assert!(
        limited["tasks"][&child]["title"]
            .as_str()
            .unwrap()
            .chars()
            .count()
            <= 4
    );
    let project = p.ok(&["context", "--project", &BOARD.to_string()]);
    assert_eq!(project["scope"], json!({"project":BOARD.to_string()}));
    assert_eq!(project["total"], 2);
}

#[test]
fn invalid_read_arguments_are_rejected_before_dispatch() {
    let p = Profile::new();
    for args in [
        &["task", "get", "01"][..],
        &["project", "get", "0"],
        &["task", "list", "--open", "--completed"],
        &["task", "list", "--parent", "9223372036854775808"],
        &["context", "--scope", "year", "--project", "7"],
        &["agenda", "--from", "2027-02-29", "--to", "2027-03-01"],
    ] {
        assert_eq!(p.err(args, 2)["code"], "invalid_arguments", "{args:?}");
    }
}

#[test]
fn core_query_errors_keep_their_machine_readable_codes() {
    let p = Profile::new();
    for (args, code) in [
        (&["task", "list", "--limit", "0"][..], "invalid_pagination"),
        (&["context", "--max-tasks", "201"], "invalid_budget"),
        (
            &["agenda", "--from", "2028-03-01", "--to", "2028-02-29"],
            "invalid_date_range",
        ),
    ] {
        assert_eq!(p.err(args, 2)["code"], code);
    }
    assert_eq!(p.err(&["task", "get", "7"], 1)["code"], "task_not_found");
    assert_eq!(
        p.err(&["project", "get", "7"], 1)["code"],
        "project_not_found"
    );
}
