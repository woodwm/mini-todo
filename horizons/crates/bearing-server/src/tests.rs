use super::*;

mod rules;
mod web;
use bearing_core::{
    domain::{Change, Horizon, Placement, Schedule},
    sync::{
        PROTOCOL,
        wire::{Exchange, Hello, Status, Welcome},
    },
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    net::TcpStream,
};

fn local() -> SocketAddr {
    ([127, 0, 0, 1], 0).into()
}

fn device(dir: &Path) -> Workspace {
    Workspace::open(dir, false, chrono::Local::now().date_naive()).unwrap()
}

fn add(db: &Workspace, title: &str) {
    db.commit(Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, chrono::Local::now().date_naive()),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    })
    .unwrap();
}

fn titles(db: &Workspace) -> Vec<String> {
    let mut titles: Vec<_> = db.load().unwrap().into_iter().map(|i| i.title).collect();
    titles.sort();
    titles
}

fn request(server: &Server, line: &str, key: &str, body: &str) -> (u16, String) {
    let (status, _, body) = send(
        server,
        line,
        &format!("Host: test\r\nAuthorization: Bearer {key}"),
        body,
    );
    (status, body)
}

/// Returns the status, the headers and the body.
fn send(server: &Server, line: &str, headers: &str, body: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(server.address()).unwrap();
    // In one piece: the server may refuse a request without reading its body, and
    // closing with some of it still to come resets the connection on macOS.
    let request = format!(
        "{line} HTTP/1.1\r\n{headers}\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head.to_owned(), body.to_owned())
}

fn post<T: DeserializeOwned>(server: &Server, key: &str, path: &str, body: &impl Serialize) -> T {
    let body = serde_json::to_string(body).unwrap();
    let (status, reply) = request(server, &format!("POST {path}"), key, &body);
    assert_eq!(status, 200, "{path}");
    serde_json::from_str(&reply).unwrap()
}

fn round(server: &Server, key: &str, db: &Workspace) {
    let session = db.sync_session().unwrap();
    let hello = Hello {
        protocol: PROTOCOL,
        session: session.clone(),
    };
    let welcome: Welcome = post(server, key, "/v1/hello", &hello);
    db.sync_confirm(&session).unwrap();
    let exchange = Exchange {
        cursors: db.sync_cursors().unwrap(),
        message: db.sync_changes(&welcome.copy, &welcome.cursors).unwrap(),
    };
    let reply = post(server, key, "/v1/exchange", &exchange);
    db.sync_receive(&reply).unwrap();
}

#[test]
fn two_devices_meet_through_a_server_that_restarts() {
    let (home, a, b) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (a, b) = (device(a.path()), device(b.path()));
    add(&a, "From a");
    let server = Server::start(home.path(), local()).unwrap();
    let key = key(home.path()).unwrap();
    let status = || -> Status {
        let (code, body) = request(&server, "GET /v1/status", &key, "");
        assert_eq!(code, 200);
        serde_json::from_str(&body).unwrap()
    };
    assert!(status().empty);
    a.sync_offer(&status().server).unwrap();
    b.sync_offer(&status().server).unwrap();
    round(&server, &key, &a);
    assert!(!status().empty);
    let id = status().server;
    round(&server, &key, &b);
    assert_eq!(titles(&b), ["From a"]);
    drop(server);

    // Both keep working without it.
    add(&a, "Offline a");
    add(&b, "Offline b");
    let server = Server::start(home.path(), local()).unwrap();
    let (_, body) = request(&server, "GET /v1/status", &key, "");
    assert_eq!(serde_json::from_str::<Status>(&body).unwrap().server, id);
    for db in [&a, &b, &a] {
        round(&server, &key, db);
    }
    assert_eq!(titles(&a), ["From a", "Offline a", "Offline b"]);
    assert_eq!(titles(&a), titles(&b));
}

#[test]
fn every_request_needs_the_key() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::start(home.path(), local()).unwrap();
    let right = key(home.path()).unwrap();
    assert_eq!(right.len(), 64);
    for line in [
        "GET /v1/status",
        "GET /v1/planner",
        "POST /v1/hello",
        "POST /v1/exchange",
    ] {
        for wrong in ["", "wrong", &right[1..]] {
            assert_eq!(request(&server, line, wrong, "{}").0, 401, "{line}");
        }
    }
    for key in ["wrong", &right] {
        assert_eq!(request(&server, "GET /other", key, "").0, 404);
    }
}

#[test]
fn unusable_requests_are_refused_and_change_nothing() {
    let (home, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = Server::start(home.path(), local()).unwrap();
    let key = key(home.path()).unwrap();
    let db = device(dir.path());
    add(&db, "Kept");
    db.sync_offer("server").unwrap();
    let send = |path: &str, body: &str| request(&server, &format!("POST {path}"), &key, body).0;

    assert_eq!(send("/v1/exchange", "not json"), 400);
    let session = db.sync_session().unwrap();
    let mut hello = Hello {
        protocol: PROTOCOL + 1,
        session,
    };
    let body = |hello: &Hello| serde_json::to_string(hello).unwrap();
    assert_eq!(send("/v1/hello", &body(&hello)), 426);
    hello.protocol = PROTOCOL;
    assert_eq!(send("/v1/hello", &body(&hello)), 200);
    // The device never confirmed, so its next attempt holds a spent token.
    hello.session = db.sync_session().unwrap();
    assert_eq!(send("/v1/hello", &body(&hello)), 409);

    let mut exchange = serde_json::to_value(Exchange {
        cursors: Default::default(),
        message: db.sync_changes("", &Default::default()).unwrap(),
    })
    .unwrap();
    exchange["message"]["changes"][0]["versions"] = serde_json::json!([]);
    assert_eq!(send("/v1/exchange", &exchange.to_string()), 422);
    exchange["message"]["changes"] = serde_json::json!([]);
    exchange["message"]["after"] = serde_json::json!(5);
    assert_eq!(send("/v1/exchange", &exchange.to_string()), 422);
    let (_, status) = request(&server, "GET /v1/status", &key, "");
    assert!(serde_json::from_str::<Status>(&status).unwrap().empty);
}

#[test]
fn a_desktop_profile_is_never_taken_over() {
    let dir = tempfile::tempdir().unwrap();
    let db = device(dir.path());
    add(&db, "Mine");
    drop(db);
    let error = Server::start(dir.path(), local()).err().unwrap();
    assert!(error.to_string().contains("not server data"), "{error}");
    assert!(!dir.path().join("server.json").exists());
    assert!(device(dir.path()).sync_server().unwrap().is_none());
}

#[test]
fn a_second_server_cannot_share_the_folder() {
    let home = tempfile::tempdir().unwrap();
    let _first = Server::start(home.path(), local()).unwrap();
    let error = Server::start(home.path(), local()).err().unwrap();
    assert!(error.to_string().contains("already in use"), "{error}");
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_key() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("new");
    drop(Server::start(&dir, local()).unwrap());
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir.join("server.json")), 0o600);
    assert_eq!(mode(&dir), 0o700);
}
