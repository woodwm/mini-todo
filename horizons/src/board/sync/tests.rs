use super::*;
use bearing_server::Server;

struct Home {
    dir: tempfile::TempDir,
    server: Option<Server>,
    connection: Connection,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start(dir.path(), ([127, 0, 0, 1], 0).into()).unwrap();
        let key = bearing_server::key(dir.path()).unwrap();
        let address = format!("http://{}", server.address());
        Self {
            connection: Connection::parse(&address, &key).unwrap(),
            server: Some(server),
            dir,
        }
    }

    fn stop(&mut self) -> std::net::SocketAddr {
        self.server.take().unwrap().address()
    }
}

/// An open demo window with its own profile.
struct Device {
    dir: tempfile::TempDir,
    window: WindowHandle<Board>,
}

impl Device {
    fn new(app: &mut TestAppContext, titles: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Workspace::open(dir.path(), false, today_date()).unwrap();
        for title in titles {
            db.commit(create(title)).unwrap();
        }
        let items = db.load().unwrap();
        let path = dir.path().to_owned();
        let window = app.add_window(move |w, cx| {
            let mut board = Board::new(db, items, vec![], true, w, cx);
            board.start_sync(&path, w, cx);
            board
        });
        app.run_until_parked();
        Self { dir, window }
    }

    fn update<T>(
        &self,
        app: &mut TestAppContext,
        change: impl FnOnce(&mut Board, &mut Window, &mut Context<Board>) -> T,
    ) -> T {
        let result = self.window.update(app, change).unwrap();
        app.run_until_parked();
        result
    }

    fn join(&self, app: &mut TestAppContext, home: &Home) {
        self.update(app, |b, _, cx| b.connect_sync(home.connection.clone(), cx));
    }

    fn sync(&self, app: &mut TestAppContext) {
        self.update(app, |b, _, cx| b.sync_now(cx));
    }

    fn write(&self, app: &mut TestAppContext, change: Change) {
        self.update(app, |b, _, cx| b.write(change, cx));
    }

    fn titles(&self, app: &mut TestAppContext) -> Vec<String> {
        self.update(app, |b, _, _| {
            // The view and the database must always agree.
            let mut shown: Vec<_> = b.planner.items().iter().map(|i| i.title.clone()).collect();
            let mut stored: Vec<_> = b.db.load().unwrap().into_iter().map(|i| i.title).collect();
            shown.sort();
            stored.sort();
            assert_eq!(shown, stored);
            shown
        })
    }

    fn id(&self, app: &mut TestAppContext, title: &str) -> i64 {
        self.update(app, |b, _, _| {
            b.planner
                .items()
                .iter()
                .find(|i| i.title == title)
                .unwrap()
                .id
        })
    }

    fn status(&self, app: &mut TestAppContext) -> String {
        self.update(app, |b, _, _| b.sync_status().0)
    }
}

fn create(title: &str) -> Change {
    Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, today_date()),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    }
}

fn app() -> TestAppContext {
    let app = TestAppContext::single();
    app.update(gpui_kit::init);
    app
}

/// Two devices that share one task.
fn pair(app: &mut TestAppContext, home: &Home) -> (Device, Device) {
    let a = Device::new(app, &["Shared"]);
    a.join(app, home);
    let b = Device::new(app, &[]);
    b.join(app, home);
    assert_eq!(b.titles(app), ["Shared"]);
    (a, b)
}

#[::core::prelude::v1::test]
fn windows_share_edits_and_keep_unaffected_undo() {
    let (mut app, home) = (app(), Home::new());
    let app = &mut app;
    let (a, b) = pair(app, &home);
    let shared = a.id(app, "Shared");
    a.write(app, create("Only a"));
    a.write(app, Change::Priority(shared, true));
    let week = Placement::new(Horizon::Week, today_date()).period_start();
    b.write(app, Change::Deadline(shared, Some(today_date())));
    b.write(
        app,
        Change::PeriodNote(week, String::new(), "From b".into()),
    );
    b.sync(app);
    a.sync(app);
    a.update(app, |board, _, _| {
        assert!(board.item(shared).priority);
        assert_eq!(board.item(shared).deadline, Some(today_date()));
        assert_eq!(board.planner.note(&week), Some("From b"));
        let left: Vec<_> = board.planner.labels().collect();
        assert_eq!(left, ["Created · Only a"]);
        assert!(!board.busy());
    });
    b.sync(app);
    assert_eq!(b.titles(app), ["Only a", "Shared"]);
    // An undo is an edit like any other.
    a.update(app, |board, _, cx| board.undo_last(cx));
    a.sync(app);
    b.sync(app);
    assert_eq!(b.titles(app), ["Shared"]);
}

#[::core::prelude::v1::test]
fn a_failed_reload_after_a_sync_blocks_editing_until_a_retry() {
    use crate::board::settings::{Job, Recovery};
    let mut app = app();
    let app = &mut app;
    let a = Device::new(app, &["Shared"]);
    let shared = a.id(app, "Shared");
    a.write(app, Change::Priority(shared, true));
    a.update(app, |b, _, cx| {
        assert!(b.planner.can_undo());
        let error = bearing_core::WorkspaceError::recovery("Injected reload failure");
        b.show_planner(Err(error), cx);
    });
    a.update(app, |b, _, cx| {
        assert!(b.busy() && b.operations.recovery().is_some());
        assert!(b.planner.items().is_empty() && !b.planner.can_undo());
        b.run_job(Job::Retry(Recovery::External), cx);
    });
    a.update(app, |b, _, _| {
        assert!(!b.busy() && b.item(shared).priority);
        assert!(!b.planner.can_undo());
    });
}

#[::core::prelude::v1::test]
fn an_open_editor_is_left_alone_until_it_closes() {
    let (mut app, home) = (app(), Home::new());
    let app = &mut app;
    let (a, b) = pair(app, &home);
    let shared = a.id(app, "Shared");
    a.update(app, |board, w, cx| {
        board.open(Panel::Inspect(shared, None), point(px(20.), px(80.)), cx);
        board.prepare_details(w, cx);
    });
    b.write(app, create("From b"));
    b.write(app, Change::Deadline(shared, Some(today_date())));
    b.sync(app);
    for _ in 0..3 {
        a.sync(app);
        assert_eq!(a.titles(app), ["Shared"]);
        assert!(a.status(app).contains("until you finish editing"));
        a.update(app, |board, _, _| assert!(board.editors.panel().is_some()));
    }
    // An edit made meanwhile counts as well.
    a.update(app, |board, _, _| {
        let item = board.item(shared);
        board
            .db
            .autosave(shared, &item.title, "Typed here", &item.tags)
            .unwrap();
    });
    a.update(app, |board, _, _| board.editors.close_tasks());
    a.sync(app);
    a.sync(app);
    b.sync(app);
    for device in [&a, &b] {
        assert_eq!(device.titles(app), ["From b", "Shared"]);
        device.update(app, |board, _, _| {
            assert_eq!(board.item(shared).notes, "Typed here");
            assert_eq!(board.item(shared).deadline, Some(today_date()));
        });
        assert!(device.status(app).starts_with("Synced"));
    }
}

#[::core::prelude::v1::test]
fn joining_asks_before_it_replaces_a_planner() {
    let (mut app, home) = (app(), Home::new());
    let app = &mut app;
    let a = Device::new(app, &["On the server"]);
    a.join(app, &home);
    let b = Device::new(app, &["Mine"]);
    b.join(app, &home);
    assert_eq!(b.titles(app), ["Mine"]);
    b.update(app, |board, _, _| {
        assert!(matches!(board.sync.status, Status::Confirm(..)));
        assert!(board.sync.connection.is_none());
    });
    let backups = |app: &mut TestAppContext| {
        b.update(app, |board, _, _| {
            let files = board.db.snapshots().unwrap();
            files
                .into_iter()
                .filter(|f| f.to_string_lossy().ends_with("before sync.db"))
                .collect::<Vec<_>>()
        })
    };
    assert!(backups(app).is_empty());
    // An unfinished draft stops the replacement, and the question stays.
    let answer = |board: &mut Board, cx: &mut Context<Board>| {
        let Status::Confirm(connection, offer) = std::mem::take(&mut board.sync.status) else {
            panic!("no question");
        };
        board.replace_from_sync(connection, *offer, cx);
    };
    b.update(app, |board, w, cx| {
        board.page = Page::Inbox;
        board.sync_capture(w, cx);
        board
            .capture
            .update(cx, |input, cx| input.set_value("Draft", w, cx));
        answer(board, cx);
        assert!(board.error.as_ref().unwrap().contains("open edits"));
        board
            .capture
            .update(cx, |input, cx| input.set_value("", w, cx));
    });
    assert_eq!(b.titles(app), ["Mine"]);
    b.update(app, |board, _, cx| answer(board, cx));
    assert_eq!(b.titles(app), ["On the server"]);
    a.sync(app);
    assert_eq!(a.titles(app), ["On the server"]);

    // The safety copy brings the old planner back, and sync waits for a choice.
    let copy = backups(app).pop().unwrap();
    b.update(app, |board, _, cx| {
        board.run_job(super::super::settings::Job::Restore(copy), cx)
    });
    b.sync(app);
    assert_eq!(b.titles(app), ["Mine"]);
    b.update(app, |board, _, _| {
        assert!(matches!(board.sync.status, Status::Unknown))
    });
    a.sync(app);
    assert_eq!(a.titles(app), ["On the server"]);
}

#[::core::prelude::v1::test]
fn restoring_a_backup_waits_for_a_choice() {
    for choice in [Restore::CatchUp, Restore::UseEverywhere] {
        let (mut app, home) = (app(), Home::new());
        let app = &mut app;
        let (a, b) = pair(app, &home);
        let backup = a.update(app, |board, _, _| board.db.snapshot("manual").unwrap());
        a.write(app, create("Later"));
        a.sync(app);
        b.sync(app);
        a.update(app, |board, _, cx| {
            board.run_job(super::super::settings::Job::Restore(backup), cx)
        });
        a.sync(app);
        assert!(a.status(app).contains("restored a backup"));
        assert_eq!(a.titles(app), ["Shared"]);
        a.update(app, |board, _, cx| board.rejoin_sync(choice, cx));
        a.sync(app);
        b.sync(app);
        let expected: &[&str] = match choice {
            Restore::CatchUp => &["Later", "Shared"],
            Restore::UseEverywhere => &["Shared"],
        };
        assert_eq!(a.titles(app), expected, "{choice:?}");
        assert_eq!(b.titles(app), expected, "{choice:?}");
    }
}

#[::core::prelude::v1::test]
fn a_device_works_without_its_server_and_catches_up() {
    let (mut app, mut home) = (app(), Home::new());
    let app = &mut app;
    let (a, b) = pair(app, &home);
    let address = home.stop();
    a.write(app, create("Offline"));
    a.sync(app);
    assert!(a.status(app).contains("will sync later"));
    a.update(app, |board, _, _| {
        assert!(board.error.is_none() && !board.busy())
    });
    home.server = Some(Server::start(home.dir.path(), address).unwrap());
    a.sync(app);
    b.sync(app);
    assert_eq!(b.titles(app), ["Offline", "Shared"]);
}

#[::core::prelude::v1::test]
fn turning_sync_off_and_on_carries_on() {
    let (mut app, home) = (app(), Home::new());
    let app = &mut app;
    let (a, b) = pair(app, &home);
    assert!(Connection::load(a.dir.path()).is_some());
    a.update(app, |board, _, cx| board.turn_off_sync(cx));
    assert!(Connection::load(a.dir.path()).is_none());
    a.write(app, create("While off"));
    a.sync(app);
    b.sync(app);
    assert_eq!(b.titles(app), ["Shared"]);
    b.write(app, create("From b"));
    b.sync(app);
    a.join(app, &home);
    b.sync(app);
    for device in [&a, &b] {
        assert_eq!(device.titles(app), ["From b", "Shared", "While off"]);
    }
}

#[::core::prelude::v1::test]
fn a_wrong_key_is_named_in_the_form() {
    let (mut app, home) = (app(), Home::new());
    let app = &mut app;
    let a = Device::new(app, &["Mine"]);
    let address = format!("http://{}", home.server.as_ref().unwrap().address());
    let fill = |app: &mut TestAppContext, address: &str, key: &str| {
        a.update(app, |board, w, cx| {
            if board.sync.form.is_none() {
                board.open_sync_form(w, cx);
            }
            let form = board.sync.form.as_ref().unwrap();
            let (first, second) = (form.address.clone(), form.key.clone());
            first.update(cx, |i, cx| i.set_value(address.to_owned(), w, cx));
            second.update(cx, |i, cx| i.set_value(key.to_owned(), w, cx));
            board.submit_sync_form(cx);
        });
        a.update(app, |board, _, _| {
            board.sync.form.as_ref().and_then(|f| f.error.clone())
        })
    };
    let error = |found: Option<String>| found.expect("an error");
    assert!(error(fill(app, "http://example.com", "abc")).contains("https"));
    assert!(error(fill(app, &address, "wrong")).contains("key"));
    assert!(error(fill(app, "http://127.0.0.1:1", "abc")).contains("Cannot reach"));
    a.update(app, |board, _, _| {
        assert!(board.sync.connection.is_none());
        assert!(board.db.sync_server().unwrap().is_none());
    });
    let key = bearing_server::key(home.dir.path()).unwrap();
    assert!(fill(app, &address, &key).is_none());
    assert!(a.status(app).starts_with("Synced"));
}

#[::core::prelude::v1::test]
fn only_demo_profiles_offer_sync() {
    let mut app = app();
    let home = Home::new();
    for demo in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        home.connection.save(dir.path()).unwrap();
        let db = Workspace::open(dir.path(), false, today_date()).unwrap();
        let path = dir.path().to_owned();
        let (board, cx) = app.add_window_view(|w, cx| {
            let mut board = Board::new(db, vec![], vec![], demo, w, cx);
            board.start_sync(&path, w, cx);
            board
        });
        cx.simulate_resize(size(px(900.), px(3000.)));
        cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx)));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(cx.debug_bounds("settings-sync").is_some(), demo);
        cx.update(|_, cx| {
            let b = board.read(cx);
            assert_eq!(b.sync.connection.is_some(), demo);
            assert_eq!(b.sync_available(), demo);
        });
    }
}
