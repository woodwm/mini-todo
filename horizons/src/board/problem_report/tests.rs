use super::*;
use crate::report::Problem;
use gpui_kit::{TestAppContext, VisualTestContext};

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).expect(id).center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

fn activate(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.update(|w, cx| {
        w.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: Keystroke::parse(key).unwrap(),
            }),
            cx,
        );
    });
    draw(cx);
}

fn open<'a>(
    app: &'a mut TestAppContext,
    db: &Workspace,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let (items, projects) = db.read_snapshot(true).unwrap();
    let db = db.clone();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    board.update(cx, |b, _| b.guide = false);
    cx.simulate_resize(size(px(900.), px(1800.)));
    draw(cx);
    (board, cx)
}

fn shown(board: &Entity<Board>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let open = board.read(cx).problem_report.open.as_ref();
        open.expect("report open").text.clone()
    })
}

fn create(title: &str, lane: Horizon) -> Change {
    Change::Create {
        title: title.into(),
        place: Placement::new(lane, today_date()),
        parent: None,
        project: None,
        schedule: Schedule::default(),
    }
}

#[::core::prelude::v1::test]
fn report_holds_no_content_however_the_profile_is_filled() {
    const SENTINEL: &str = "Zq7Sentinel";
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join(format!("{SENTINEL}-profile"));
    let db = Workspace::open(&profile, false, today_date()).unwrap();
    let task = db
        .commit(create(&format!("{SENTINEL}-title"), Horizon::Today))
        .unwrap()
        .created
        .unwrap();
    db.autosave(
        task,
        &format!("{SENTINEL}-title"),
        &format!("{SENTINEL}-notes person@{SENTINEL}.example"),
        &format!("{SENTINEL}-tag"),
    )
    .unwrap();
    let board_id = Workspace::new_id();
    db.commit(Change::Project(board_id, Some(format!("{SENTINEL}-board"))))
        .unwrap();
    db.commit(Change::PeriodNote(
        Placement::new(Horizon::Week, today_date()),
        String::new(),
        format!("{SENTINEL}-period-note"),
    ))
    .unwrap();
    db.set("saved_searches", &format!(r#"["{SENTINEL}-saved"]"#))
        .unwrap();

    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, &db);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.navigate_to(Page::Inbox, w, cx);
            b.capture.update(cx, |input, cx| {
                input.set_value(format!("{SENTINEL}-draft"), w, cx)
            });
            b.problem_report
                .log
                .as_ref()
                .unwrap()
                .set_enabled(true)
                .unwrap();
        })
    });
    draw(cx);
    // Three real failures whose messages can quote names, SQL or paths.
    board.update(cx, |b, cx| {
        let name = format!("{SENTINEL}-board");
        b.write(Change::Project(Workspace::new_id(), Some(name)), cx);
    });
    draw(cx);
    std::fs::write(profile.join("Exports"), "in the way").unwrap();
    board.update(cx, |b, cx| {
        b.page = Page::Settings;
        b.run_job(settings::Job::Export, cx);
    });
    draw(cx);
    board.update(cx, |b, cx| {
        let missing = profile.join(format!("{SENTINEL}-missing.db"));
        b.run_job(settings::Job::Restore(missing), cx);
    });
    draw(cx);
    if cx.update(|_, cx| board.read(cx).drafts.review.is_some()) {
        board.update(cx, |b, cx| b.confirm_discard(cx));
        draw(cx);
    }
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.search(None, point(px(80.), px(80.)), w, cx);
            if let Some(Panel::Search(None, query)) = &b.editors.panel {
                let text = format!("{SENTINEL}-search");
                query.update(cx, |q, cx| q.set_value(text, w, cx));
            } else {
                panic!("search did not open");
            }
        })
    });
    draw(cx);

    cx.update(|w, cx| board.update(cx, |b, cx| b.open_problem_report(w, cx)));
    draw(cx);
    let text = shown(&board, cx);
    for code in ["save_failed (", "export_failed (", "restore_failed ("] {
        assert!(text.contains(code), "{code} missing from\n{text}");
    }
    assert!(text.contains("Tasks: 1 to 9"), "{text}");
    click(cx, "copy-report");
    let copied = cx.read_from_clipboard().unwrap().text().unwrap();
    click(cx, "save-report");
    let file = root.path().join("report.txt");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(file.clone()));
    draw(cx);
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(copied, text);
    assert_eq!(saved, text);
    println!("{text}");
    let record = std::fs::read_to_string(profile.join("problem-log.txt")).unwrap();
    for output in [&text, &record] {
        assert!(!output.contains(SENTINEL), "{output}");
        assert!(!output.contains(&root.path().display().to_string()));
        for name in ["USER", "HOME"] {
            if let Ok(value) = std::env::var(name) {
                assert!(!output.contains(&value), "{name} in {output}");
            }
        }
    }
}

#[::core::prelude::v1::test]
fn opening_and_copying_change_neither_tasks_nor_undo() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, &db);
    board.update(cx, |b, cx| b.write(create("Keep me", Horizon::Today), cx));
    draw(cx);
    let state = |board: &Entity<Board>, cx: &mut VisualTestContext| {
        let labels = cx.update(|_, cx| board.read(cx).commands.labels().len());
        (format!("{:?}", db.load().unwrap()), labels)
    };
    let before = state(&board, cx);
    assert_eq!(before.1, 1);
    cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx)));
    draw(cx);
    click(cx, "report-problem");
    let text = shown(&board, cx);
    // Off until asked, and a basic report works without it.
    assert!(text.contains("Recording is off."), "{text}");
    assert!(!root.path().join("problem-log.txt").exists());
    assert!(cx.opened_url().is_none() && cx.read_from_clipboard().is_none());
    click(cx, "copy-report");
    click(cx, "open-issue");
    assert_eq!(cx.opened_url().unwrap(), crate::report::NEW_ISSUE_URL);
    // Nothing from the report goes into the address.
    assert!(!crate::report::NEW_ISSUE_URL.contains('?'));
    // Undo does nothing from this page.
    cx.simulate_keystrokes("cmd-z");
    draw(cx);
    click(cx, "close-report");
    assert_eq!(state(&board, cx), before);
}

#[::core::prelude::v1::test]
fn recording_switch_and_keyboard_work_in_a_small_window() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let log = root.path().join("problem-log.txt");
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, &db);
    cx.simulate_resize(size(px(480.), px(440.)));
    cx.dispatch_action(menu::ReportProblem);
    draw(cx);
    for control in [
        "record-errors",
        "report-text",
        "copy-report",
        "save-report",
        "open-issue",
        "close-report",
    ] {
        let bounds = cx.debug_bounds(control).expect(control);
        assert!(
            bounds.left() >= px(0.)
                && bounds.right() <= px(480.)
                && bounds.bottom() <= px(440.)
                && bounds.size.height > px(20.),
            "{control}: {bounds:?}"
        );
    }
    // Tab reaches the switch first, then the text, then Copy.
    cx.simulate_keystrokes("tab");
    draw(cx);
    activate(cx, "space");
    assert!(log.exists());
    assert!(shown(&board, cx).contains("Nothing recorded."));
    board.update(cx, |b, _| b.record_problem(Operation::Backup, None));
    assert_eq!(
        cx.update(|_, cx| board.read(cx).problem_report.log.as_ref().unwrap().events())
            .into_iter()
            .map(|e| e.problem)
            .collect::<Vec<_>>(),
        [Problem::Failure(Operation::Backup, None)]
    );
    // The text on screen stays as it was shown.
    assert!(shown(&board, cx).contains("Nothing recorded."));
    activate(cx, "enter");
    assert!(!log.exists());
    assert!(shown(&board, cx).contains("Recording is off."));
    cx.simulate_keystrokes("tab tab");
    draw(cx);
    activate(cx, "enter");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        shown(&board, cx)
    );
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|w, cx| {
        let b = board.read(cx);
        assert!(!b.problem_report.is_open() && b.focus.is_focused(w));
    });
}

#[::core::prelude::v1::test]
fn report_opens_while_the_profile_needs_reloading() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    db.commit(create("Task", Horizon::Today)).unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, &db);
    board.update(cx, |b, cx| {
        b.require_reload(Recovery::Restore);
        cx.notify();
    });
    draw(cx);
    click(cx, "report-problem");
    let text = shown(&board, cx);
    assert!(
        text.contains("Data state: reload needed after a restore"),
        "{text}"
    );
    // The board was cleared, so counting it would mislead.
    assert!(!text.contains("Tasks:"), "{text}");
    click(cx, "close-report");
    assert!(cx.debug_bounds("report-problem").is_some());
}
