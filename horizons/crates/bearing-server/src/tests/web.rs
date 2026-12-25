//! The page's requests, as a browser sends them.
use super::*;
use chrono::{Duration as Days, NaiveDate, Utc};
use serde_json::{Value, json};

struct Browser<'a> {
    server: &'a Server,
    cookie: String,
}

impl<'a> Browser<'a> {
    fn sign_in(server: &'a Server, home: &Path) -> Self {
        let body = json!({ "key": key(home).unwrap() }).to_string();
        let (status, head, _) = send(server, "POST /api/sign-in", "Host: test", &body);
        assert_eq!(status, 204);
        let cookie = head
            .lines()
            .find_map(|l| l.strip_prefix("set-cookie: "))
            .unwrap();
        Self {
            server,
            cookie: cookie.split(';').next().unwrap().to_owned(),
        }
    }

    fn call(&self, line: &str, body: &str) -> (u16, Value) {
        let headers = format!("Host: test\r\nCookie: other=1; {}", self.cookie);
        let (status, _, body) = send(self.server, line, &headers, body);
        (status, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    fn plan(&self, query: &str) -> Value {
        let (status, plan) = self.call(&format!("GET /api/planner?{query}"), "");
        assert_eq!(status, 200, "{query}");
        plan
    }

    /// The only task of an answer, asked for in full.
    fn task(&self) -> (Value, Value) {
        let plan = self.plan("offset=0");
        let tasks = plan["changes"]["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 1, "{tasks:?}");
        (plan.clone(), tasks[0].clone())
    }

    fn edit(&self, plan: &Value, nonce: &str, operation: Value) -> Value {
        json!({ "offset": 0, "request": {
            "api_version": 1,
            "request_id": format!("{}-{nonce}", plan["now"]),
            "generation": plan["generation"],
            "operations": [operation],
        }})
    }

    fn apply(&self, edit: &Value) -> (u16, Value) {
        self.call("POST /api/apply", &edit.to_string())
    }
}

fn titles(plan: &Value) -> Vec<&str> {
    let tasks = plan["changes"]["tasks"].as_array().unwrap().iter();
    tasks.map(|t| t["title"].as_str().unwrap()).collect()
}

fn target(task: &Value) -> Value {
    json!({ "id": task["id"], "expected_revision": task["revision"] })
}

#[test]
fn only_the_page_itself_is_public() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    for (path, kind) in [
        ("/", "text/html"),
        ("/app.js", "text/javascript"),
        ("/style.css", "text/css"),
        ("/model.js", "text/javascript"),
        ("/icon.png", "image/png"),
        ("/manifest.webmanifest", "application/manifest+json"),
    ] {
        let (status, head, _) = send(&server, &format!("GET {path}"), "Host: test", "");
        assert_eq!(status, 200, "{path}");
        assert!(head.contains(&format!("content-type: {kind}")), "{head}");
        assert!(head.contains("content-security-policy: default-src 'none'"));
        assert!(head.contains("cache-control: no-store"));
    }
    let key = key(home.path()).unwrap();
    // The key of the devices does not open the page's requests, nor the reverse.
    for headers in [
        "Host: test".to_owned(),
        "Host: test\r\nCookie: bearing_session=".into(),
        format!("Host: test\r\nCookie: bearing_session={key}"),
        format!("Host: test\r\nAuthorization: Bearer {key}"),
    ] {
        for line in [
            "GET /api/planner?offset=0",
            "POST /api/apply",
            "POST /api/undo",
        ] {
            assert_eq!(send(&server, line, &headers, "{}").0, 401, "{line}");
        }
    }
    let browser = Browser::sign_in(&server, home.path());
    let headers = format!("Host: test\r\nCookie: {}", browser.cookie);
    assert_eq!(send(&server, "GET /v1/planner", &headers, "").0, 401);
}

#[test]
fn signing_in_sets_a_cookie_that_only_this_page_can_use() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    let key = key(home.path()).unwrap();
    let sign_in = |host: &str, key: &str| {
        let body = json!({ "key": key }).to_string();
        let (status, head, _) = send(
            &server,
            "POST /api/sign-in",
            &format!("Host: {host}"),
            &body,
        );
        let cookie = head.lines().find_map(|l| l.strip_prefix("set-cookie: "));
        (status, cookie.map(str::to_owned))
    };
    assert_eq!(sign_in("test", "wrong"), (401, None));
    for (host, secure) in [
        ("bearing.example.com", true),
        ("bearing.example.com:8443", true),
        ("localhost.example.com", true),
        ("127.0.0.1:7717", false),
        ("localhost:7717", false),
        ("[::1]:7717", false),
    ] {
        let (status, cookie) = sign_in(host, &format!(" {key} "));
        let cookie = cookie.unwrap();
        assert_eq!(status, 204);
        assert!(cookie.contains("; HttpOnly; SameSite=Strict"), "{cookie}");
        assert_eq!(cookie.contains("; Secure"), secure, "{host}");
        assert!(!cookie.contains(&key));
    }
}

#[test]
fn a_phone_captures_moves_completes_and_undoes() {
    let (home, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());
    let plan = browser.plan("offset=0");
    let today: NaiveDate = plan["today"].as_str().unwrap().parse().unwrap();
    let schedule = json!({ "horizon": "day", "date": today, "start": "09:00", "end": "09:30", "repeat": "daily" });
    let create = browser.edit(
        &plan,
        "a",
        json!({ "op": "create_task", "title": "Stretch <b>", "schedule": schedule }),
    );
    assert_eq!(browser.apply(&create).1["status"], "applied");
    // The reply was lost, so the phone sends the same request again.
    let (status, replay) = browser.apply(&create);
    assert_eq!((status, &replay["replayed"]), (200, &json!(true)));

    let (plan, task) = browser.task();
    let moved = json!({ "op": "set_schedule", "target": target(&task), "schedule":
        { "horizon": "day", "date": today + Days::days(1), "start": "09:00", "end": "09:30" } });
    assert_eq!(
        browser.apply(&browser.edit(&plan, "b", moved.clone())).0,
        200
    );
    // The phone still showed the old version.
    let (status, stale) = browser.apply(&browser.edit(&plan, "c", moved));
    assert_eq!((status, &stale["code"]), (409, &json!("revision_conflict")));

    let (plan, task) = browser.task();
    assert_eq!(task["scheduled_start"], json!(today + Days::days(1)));
    assert_eq!(task["block"], json!({ "start": "09:00", "end": "09:30" }));
    assert_eq!(task["repeat"], "daily");

    let done = json!({ "op": "set_completion", "target": target(&task), "completed": true });
    let (status, result) = browser.apply(&browser.edit(&plan, "d", done));
    assert_eq!(status, 200);
    let next = browser.plan("offset=0");
    assert_eq!(titles(&next), ["Stretch <b>", "Stretch <b>"]);
    // Undo also takes back the next occurrence.
    let undo = json!({ "offset": 0, "change": result["change_set"]["id"] }).to_string();
    assert_eq!(browser.call("POST /api/undo", &undo).0, 200);
    let (plan, task) = browser.task();
    assert_eq!(task["completed"], false);
    assert_eq!(browser.call("POST /api/undo", &undo).0, 409);

    let inbox = json!({ "op": "set_schedule", "target": target(&task), "schedule": { "horizon": "inbox" } });
    assert_eq!(browser.apply(&browser.edit(&plan, "e", inbox)).0, 200);
    assert_eq!(browser.task().1["horizon"], "inbox");

    // A desktop receives what the phone did.
    let db = device(dir.path());
    db.sync_offer(
        &serde_json::from_str::<Status>(
            &request(&server, "GET /v1/status", &key(home.path()).unwrap(), "").1,
        )
        .unwrap()
        .server,
    )
    .unwrap();
    round(&server, &key(home.path()).unwrap(), &db);
    assert_eq!(super::titles(&db), ["Stretch <b>"]);
}

#[test]
fn today_follows_the_phone() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());
    for minutes in [-720, -210, 0, 345, 600, 840] {
        let local = || {
            (Utc::now() + Days::minutes(minutes))
                .date_naive()
                .to_string()
        };
        let before = local();
        let plan = browser.plan(&format!("offset={minutes}"));
        let today = plan["today"].as_str().unwrap().to_owned();
        assert!(today == before || today == local(), "{minutes}");
    }
    for refused in [
        "",
        "offset=7",
        "offset=9000",
        "offset=0&generation=x&counter=soon",
    ] {
        let (status, _) = browser.call(&format!("GET /api/planner?{refused}"), "");
        assert_eq!(status, 400, "{refused}");
    }
}

#[test]
fn a_page_cannot_do_more_than_it_offers() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());
    let plan = browser.plan("offset=0");
    let create = json!({ "op": "create_task", "title": "One" });
    let mut two = browser.edit(&plan, "a", create.clone());
    two["request"]["operations"] = json!([create, create]);
    let (status, error) = browser.apply(&two);
    assert_eq!((status, &error["code"]), (422, &json!("permission_denied")));
    let mut old = browser.edit(&plan, "b", create.clone());
    old["request"]["generation"] = json!("0".repeat(32));
    assert_eq!(browser.apply(&old).0, 409);
    assert!(titles(&browser.plan("offset=0")).is_empty());
    // A form on another site cannot send JSON without the browser asking first.
    let mut stream = TcpStream::connect(server.address()).unwrap();
    let body = browser.edit(&plan, "c", create).to_string();
    write!(stream, "POST /api/apply HTTP/1.1\r\nHost: test\r\nConnection: close\r\nCookie: {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}", browser.cookie, body.len()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 415"), "{reply}");
}

#[test]
fn a_new_key_signs_every_browser_out_and_keeps_the_planner() {
    let home = tempfile::tempdir().unwrap();
    assert!(new_key(home.path()).is_err());
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());
    let create = json!({ "op": "create_task", "title": "Kept" });
    let edit = browser.edit(&browser.plan("offset=0"), "a", create);
    assert_eq!(browser.apply(&edit).0, 200);
    let cookie = browser.cookie.clone();
    let old = key(home.path()).unwrap();
    let status = |server: &Server, key: &str| request(server, "GET /v1/status", key, "");
    let before = status(&server, &old).1;
    drop(server);

    let new = new_key(home.path()).unwrap();
    assert_ne!(new, old);
    assert_eq!(key(home.path()).unwrap(), new);
    let server = Server::start(home.path(), local()).unwrap();
    assert_eq!(status(&server, &old).0, 401);
    assert_eq!(status(&server, &new), (200, before));
    let headers = format!("Host: test\r\nCookie: {cookie}");
    assert_eq!(
        send(&server, "GET /api/planner?offset=0", &headers, "").0,
        401
    );
    let browser = Browser::sign_in(&server, home.path());
    assert_eq!(titles(&browser.plan("offset=0")), ["Kept"]);
}

#[test]
fn a_page_is_sent_only_what_changed() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    let browser = Browser::sign_in(&server, home.path());
    let add = |title: &str| {
        let create = json!({ "op": "create_task", "title": title });
        let edit = browser.edit(&browser.plan("offset=0"), title, create);
        browser.apply(&edit).1["change_set"]["operations"][0]["task_id"].clone()
    };
    let since = |plan: &Value| {
        let text = |field: &str| plan[field].as_str().unwrap().to_owned();
        let (generation, counter) = (text("generation"), text("counter"));
        browser.plan(&format!(
            "offset=0&generation={generation}&counter={counter}"
        ))
    };
    let (one, two) = (add("One"), add("Two"));
    let first = browser.plan("offset=0");
    assert_eq!(first["changes"]["full"], true);
    assert_eq!(first["changes"]["order"], json!([one, two]));
    assert_eq!(since(&first)["changes"], Value::Null);

    let notes = json!({ "op": "update_task", "target": target(&first["changes"]["tasks"][1]),
        "notes": "Bring the map", "add_tags": ["trip"] });
    assert_eq!(browser.apply(&browser.edit(&first, "n", notes)).0, 200);
    let next = since(&first);
    assert_eq!(next["changes"]["full"], false);
    assert_eq!(titles(&next), ["Two"]);
    assert_eq!(next["changes"]["tasks"][0]["notes"], "Bring the map");
    assert_eq!(next["changes"]["tasks"][0]["tags"], json!(["trip"]));
    assert_eq!(next["changes"]["order"], json!([one, two]));
    // Another copy of the planner, or a counter this one never reached.
    for held in [
        "generation=other&counter=1".to_owned(),
        format!(
            "generation={}&counter=99999999",
            first["generation"].as_str().unwrap()
        ),
    ] {
        let plan = browser.plan(&format!("offset=0&{held}"));
        assert_eq!(plan["changes"]["full"], true);
        assert_eq!(titles(&plan), ["One", "Two"]);
    }
}
