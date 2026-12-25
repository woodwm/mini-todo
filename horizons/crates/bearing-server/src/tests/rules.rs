//! The rules that the page shares with bearing-core. The page's own tests in
//! `web/tests/rules.test.mjs` check the same files against its JavaScript.
use super::{web::Browser, *};
use bearing_core::{
    domain::{Column, Item, Project, workflow},
    service::agenda,
};
use chrono::NaiveDate;
use serde_json::{Value, json};

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn date(value: &Value) -> Option<NaiveDate> {
    value.as_str().map(|text| text.parse().unwrap())
}

fn item(task: &Value) -> Item {
    let lane = match task["horizon"].as_str().unwrap() {
        "day" => Horizon::Today,
        "week" => Horizon::Week,
        "month" => Horizon::Month,
        "year" => Horizon::Year,
        "lifetime" => Horizon::Lifetime,
        "inbox" => Horizon::Inbox,
        other => panic!("{other}"),
    };
    let span = date(&task["scheduled_start"]).zip(date(&task["scheduled_end"]));
    Item {
        id: 1,
        title: "Task".into(),
        notes: String::new(),
        tags: String::new(),
        lane,
        done: task["completed"] == true,
        completed_on: date(&task["completed_on"]),
        priority: false,
        period: date(&task["period_start"]),
        parent: None,
        progress: (0, 0),
        schedule: Schedule {
            extra_days: span.map_or(0, |(a, b)| (b - a).num_days().try_into().unwrap()),
            ..Schedule::default()
        },
        project: task["project_id"].as_str().map(|id| id.parse().unwrap()),
        column: None,
        deadline: date(&task["deadline"]),
    }
}

#[test]
fn a_task_is_where_the_page_puts_it() {
    let rules = read(include_str!("../../web/tests/rules.json"));
    let today = date(&rules["today"]).unwrap();
    for case in rules["tasks"].as_array().unwrap() {
        let mut task = rules["defaults"].clone();
        let fields = case["task"].as_object().unwrap().clone();
        task.as_object_mut().unwrap().extend(fields);
        let item = item(&task);
        let planned = agenda::plan_workload(std::slice::from_ref(&item), today).progress;
        let found = [
            ("backlog", item.in_backlog(today)),
            ("finished", planned.completed == 1),
            ("overdue", item.overdue(today)),
            ("planned", planned.total > planned.completed),
        ];
        let found: Vec<_> = found
            .iter()
            .filter(|(_, is)| *is)
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(json!(found), case["is"], "{}", case["why"]);
    }
}

#[test]
fn a_new_board_has_the_columns_that_the_page_gives_it() {
    let rules = read(include_str!("../../web/tests/rules.json"));
    for (style, wanted) in rules["layouts"].as_array().unwrap().iter().enumerate() {
        let columns = workflow(style).into_iter();
        let found: Vec<_> = columns.map(|c| json!([c.name, c.color])).collect();
        assert_eq!(&json!(found), wanted);
    }
}

#[test]
fn an_edit_does_what_the_page_shows() {
    let home = tempfile::tempdir().unwrap();
    let edits = read(include_str!("../../web/tests/edits.json"));
    drop(Server::start(home.path(), local()).unwrap());
    let number = |value: &Value| -> i64 { value.as_str().unwrap().parse().unwrap() };
    let columns = edits["board"]["columns"].as_array().unwrap().iter();
    let board = Project {
        id: number(&edits["board"]["id"]),
        name: "Board".into(),
        style: 0,
        favourite: false,
        archived: false,
        template: None,
        columns: columns
            .map(|id| Column {
                id: number(id),
                name: id.as_str().unwrap().into(),
                color: 0,
                collapsed: false,
            })
            .collect(),
    };
    let day = "2025-01-01".parse().unwrap();
    let db = device(home.path());
    db.commit(Change::Start(board, vec![], day)).unwrap();
    drop(db);
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());

    for (index, step) in edits["steps"].as_array().unwrap().iter().enumerate() {
        let plan = browser.plan("offset=0");
        let find = |plan: &Value, kind: &str, id: &Value| {
            let mut entries = plan["changes"][kind].as_array().unwrap().iter();
            entries.find(|entry| entry["id"] == *id).cloned()
        };
        let versioned = |kind: &str, id: &Value| {
            let found = find(&plan, kind, id).unwrap();
            json!({ "id": id, "expected_revision": found["revision"] })
        };
        // The page fills in the revisions like this.
        let id = &step["id"];
        let mut operations = match step["sent"].as_array() {
            Some(sent) => sent.clone(),
            None => vec![step["change"].clone()],
        };
        for operation in &mut operations {
            if let Some(parent) = operation.get("parent").filter(|p| !p.is_null()).cloned() {
                operation["parent"] = versioned("tasks", &parent);
            }
            if let Some(project) = operation.get("project").filter(|p| !p.is_null()).cloned() {
                operation["project"] = versioned("projects", &project["id"]);
                let column = project.get("column").or(project.get("column_id"));
                operation["project"]["column_id"] = column.cloned().unwrap_or_default();
            }
            if step["board"] != true && operation["op"] != "create_task" {
                operation["target"] = versioned("tasks", id);
            }
        }
        let creates = matches!(
            operations[0]["op"].as_str(),
            Some("create_task" | "create_project")
        );
        let operation = json!(operations);
        let mut edit = browser.edit(&plan, &format!("step{index}"), Value::Null);
        edit["request"]["operations"] = operation.clone();
        edit["origin"] = json!({
            "at": 0,
            "day": step.get("day").unwrap_or(&json!("2025-01-01")),
            "id": creates.then_some(id),
        });
        let (status, result) = browser.apply(&edit);
        if let Some(code) = step.get("refused") {
            assert_eq!((status, &result["code"]), (422, code), "{operation}");
            continue;
        }
        assert_eq!(status, 200, "{operation}: {result}");
        let plan = browser.plan("offset=0");
        let ids: Vec<_> = plan["changes"]["order"]
            .as_array()
            .unwrap()
            .iter()
            .collect();
        if let Some(gone) = step.get("gone") {
            assert!(!ids.contains(&gone), "{operation}");
        }
        if let Some(order) = step["order"].as_array() {
            let found = ids.iter().filter(|id| order.contains(id));
            assert!(found.copied().eq(order), "{operation}: {ids:?}");
        }
        if let Some(boards) = step.get("boards") {
            let names = |of: &Value| -> Vec<Value> {
                let all = of.as_array().unwrap().iter();
                all.map(|one| one["name"].clone()).collect()
            };
            let found = plan["changes"]["projects"].as_array().unwrap().iter();
            let found: Vec<_> = found
                .map(|board| json!([board["name"], names(&board["columns"])]))
                .collect();
            assert_eq!(&json!(found), boards, "{operation}");
        }
        let mut expected = Vec::new();
        expected.extend(step.get("task").map(|task| (id, task)));
        if let Some(also) = step.get("also") {
            let next = &result["change_set"]["operations"][0]["occurrence"];
            let id = &also["id"];
            expected.push((if id == "next" { next } else { id }, also));
        }
        for (id, fields) in expected {
            let task = find(&plan, "tasks", id).unwrap();
            for (field, value) in fields.as_object().unwrap() {
                if field != "id" {
                    assert_eq!(&task[field], value, "{field} after {operation}");
                }
            }
        }
    }
}
