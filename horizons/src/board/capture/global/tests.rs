use super::*;
use std::{cell::Cell, rc::Rc};

mod custom;

/// Answers like a platform backend with one combination that another app owns.
struct Fake {
    events: Sender<Event>,
    taken: Rc<Cell<Option<Choice>>>,
    stopped: Rc<Cell<bool>>,
}

impl Hotkey for Fake {
    fn set(&self, choice: Choice, persist: bool) {
        let result = if self.taken.get() == Some(choice) {
            Err("Another application may be using it.".into())
        } else {
            Ok(choice.label(Platform::current()))
        };
        let _ = self.events.try_send(Event::Report {
            choice,
            persist,
            result,
        });
    }

    fn stop(&mut self) {
        self.stopped.set(true);
    }
}

struct Harness {
    app: TestAppContext,
    board: Entity<Board>,
    main: AnyWindowHandle,
    db: Workspace,
    events: Sender<Event>,
    taken: Rc<Cell<Option<Choice>>>,
    _dir: tempfile::TempDir,
}

fn harness() -> Harness {
    harness_on(Platform::Windows)
}

/// A board as `platform` shows it, with the shortcut installed and no real registration.
fn harness_on(platform: Platform) -> Harness {
    Platform::pretend(platform);
    // A restart begins with nothing registered, and reads what was saved.
    STATUS.take();
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    db.commit(Change::Project(42, Some("Writing".into())))
        .unwrap();
    let mut projects = db
        .commit(Change::Project(43, Some("Archived".into())))
        .unwrap()
        .projects;
    projects.iter_mut().find(|p| p.id == 43).unwrap().archived = true;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db.clone(), vec![], projects, false, w, cx));
    let board = window.root(&mut app).unwrap();
    let taken = Rc::new(Cell::new(None));
    let channel = Rc::new(RefCell::new(None));
    app.update(|cx| {
        let (channel, taken) = (channel.clone(), taken.clone());
        install_with(cx, board.downgrade(), move |events, _| {
            *channel.borrow_mut() = Some(events.clone());
            Box::new(Fake {
                events,
                taken,
                stopped: Default::default(),
            })
        });
    });
    app.run_until_parked();
    let events = channel.borrow_mut().take().unwrap();
    Harness {
        app,
        board,
        main: window.into(),
        db,
        events,
        taken,
        _dir: dir,
    }
}

impl Harness {
    /// Asks for Quick Capture as the global shortcut does, and returns the open window.
    fn capture(&mut self) -> (AnyWindowHandle, Entity<window::CaptureWindow>) {
        self.events.try_send(Event::Open).unwrap();
        self.app.run_until_parked();
        let (handle, view) = self.app.update(|cx| window::current(cx)).unwrap();
        self.draw(handle);
        (handle, view)
    }

    fn draw(&mut self, handle: AnyWindowHandle) {
        self.app.run_until_parked();
        let _ = handle.update(&mut self.app, |_, w, cx| w.draw(cx).clear(cx));
    }

    fn keys(&mut self, handle: AnyWindowHandle, keys: &str) {
        self.app.simulate_keystrokes(handle, keys);
        self.draw(handle);
    }

    fn type_text(&mut self, handle: AnyWindowHandle, text: &str) {
        self.app.simulate_input(handle, text);
        self.draw(handle);
    }

    fn windows(&mut self) -> usize {
        self.app.update(|cx| cx.windows().len())
    }
}

#[::core::prelude::v1::test]
fn window_keeps_one_draft_and_saves_with_enter() {
    let mut h = harness();
    let (handle, view) = h.capture();
    assert_eq!(h.windows(), 2);
    h.type_text(handle, "Outline");
    // A second request brings back the same window and text.
    let (again, _) = h.capture();
    assert_eq!(again, handle);
    assert_eq!(h.windows(), 2);
    h.app.update(|cx| cx.dispatch_action(&QuickCapture));
    h.app.run_until_parked();
    assert_eq!(h.windows(), 2);
    view.read_with(&h.app, |v, cx| {
        assert_eq!(v.field.read(cx).value(), "Outline");
    });
    h.keys(handle, "enter");
    assert_eq!(h.windows(), 1);
    let items = h.db.load().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Outline");
    assert_eq!(items[0].project, None);
    assert_eq!(items[0].lane, Horizon::Inbox);
    h.board.clone().update(&mut h.app, |b, cx| b.undo_last(cx));
    h.app.run_until_parked();
    assert!(h.db.load().unwrap().is_empty());
}

#[::core::prelude::v1::test]
fn arrows_choose_a_board_and_escape_discards() {
    let mut h = harness();
    let (handle, view) = h.capture();
    h.type_text(handle, "Throw away");
    h.keys(handle, "tab");
    handle
        .update(&mut h.app, |_, w, cx| {
            let field = view.read(cx).field.focus_handle(cx);
            assert!(!field.is_focused(w) && w.focused(cx).is_some());
        })
        .unwrap();
    h.keys(handle, "escape");
    assert_eq!(h.windows(), 1);
    assert!(h.db.load().unwrap().is_empty());
    drop(view);

    let (handle, view) = h.capture();
    view.read_with(&h.app, |v, cx| {
        assert_eq!(v.field.read(cx).value(), "");
    });
    h.type_text(handle, "Chapter");
    // The archived board is not offered, so the second press stays on Writing.
    h.keys(handle, "down down");
    view.read_with(&h.app, |v, _| assert_eq!(v.selected, 1));
    h.keys(handle, "enter");
    let items = h.db.load().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].project, Some(42));
    assert!(items[0].column.is_some());
}

#[::core::prelude::v1::test]
fn errors_keep_the_text_and_saving_ignores_more_input() {
    let mut h = harness();
    let (handle, view) = h.capture();
    h.type_text(handle, "Keep me");
    h.keys(handle, "down");
    h.board.clone().update(&mut h.app, |b, _| {
        b.planner
            .projects_mut()
            .iter_mut()
            .for_each(|p| p.archived = true);
    });
    h.keys(handle, "enter");
    assert_eq!(h.windows(), 2);
    view.read_with(&h.app, |v, cx| {
        assert!(v.error.as_ref().unwrap().contains("unavailable"));
        assert_eq!(v.field.read(cx).value(), "Keep me");
        assert!(!v.saving);
    });
    h.keys(handle, "up");
    // Submit twice and cancel before the write can finish.
    handle
        .update(&mut h.app, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.submit(w, cx);
                assert!(v.saving);
                v.submit(w, cx);
                assert!(v.error.is_none());
            });
            w.dispatch_action(Box::new(gpui_kit::base::input::Escape), cx);
        })
        .unwrap();
    h.app.run_until_parked();
    assert_eq!(h.db.load().unwrap().len(), 1);
    assert_eq!(h.windows(), 1);
}

#[::core::prelude::v1::test]
fn closing_the_capture_window_leaves_the_board_alone() {
    let mut h = harness();
    let main = h.main;
    main.update(&mut h.app, |_, w, cx| {
        h.board.update(cx, |b, cx| {
            b.capture.update(cx, |f, cx| f.set_value("Draft", w, cx));
            b.search(None, point(px(50.), px(50.)), w, cx);
        })
    })
    .unwrap();
    let (handle, _) = h.capture();
    h.type_text(handle, "Unsaved");
    h.keys(handle, "ctrl-w");
    assert_eq!(h.windows(), 1);
    h.board.read_with(&h.app, |b, cx| {
        assert!(matches!(b.editors.panel(), Some(Panel::Search(..))));
        assert_eq!(b.capture.read(cx).value(), "Draft");
    });
}

#[::core::prelude::v1::test]
fn recovery_blocks_capture() {
    let mut h = harness();
    h.board.clone().update(&mut h.app, |b, _| {
        b.operations
            .require_reload(super::super::super::settings::Recovery::External);
    });
    h.events.try_send(Event::Open).unwrap();
    h.app.run_until_parked();
    assert_eq!(h.windows(), 1);
}

#[::core::prelude::v1::test]
fn a_refused_shortcut_keeps_the_previous_one() {
    let h = harness();
    let (first, second) = (Choice::Preset(0), Choice::Preset(1));
    assert_eq!(active_choice(), Some(first));
    assert_eq!(saved_preference().0, first);
    h.taken.set(Some(second));
    h.app.update(|cx| set_choice(second, cx));
    h.app.run_until_parked();
    assert_eq!(active_choice(), Some(first));
    assert_eq!(shortcut_label(), "Ctrl+Alt+Space");
    assert_eq!(saved_preference().0, first);
    assert!(hint().starts_with("Ctrl+Shift+Space is unavailable."));
    h.app.update(|cx| set_choice(Choice::Off, cx));
    h.app.run_until_parked();
    assert_eq!(shortcut_label(), "Off");
    assert_eq!(saved_preference().0, Choice::Off);
    assert_eq!(hint(), "The global shortcut is off.");
}

#[::core::prelude::v1::test]
fn a_shortcut_taken_at_startup_shows_as_unavailable() {
    report(
        Choice::Preset(0),
        false,
        Err("Another application may be using it.".into()),
    );
    assert_eq!(active_choice(), None);
    assert_eq!(shortcut_label(), "Unavailable");
    assert!(hint().contains("still opens from Bearing"));
}

#[::core::prelude::v1::test]
fn quitting_releases_the_shortcut() {
    let h = harness();
    let stopped = Rc::new(Cell::new(false));
    h.app.update(|cx| {
        cx.global_mut::<Service>().0 = Box::new(Fake {
            events: h.events.clone(),
            taken: Default::default(),
            stopped: stopped.clone(),
        });
        cx.shutdown();
    });
    assert!(stopped.get());
}

// Windows and Linux builds show these routes. On macOS they exist with `windows-preview`.
#[cfg(any(windows_menu, not(target_os = "macos")))]
#[::core::prelude::v1::test]
fn view_switcher_opens_capture_in_a_narrow_window() {
    let mut h = harness();
    let main = h.main;
    h.app.simulate_window_resize(main, size(px(480.), px(440.)));
    h.board.clone().update(&mut h.app, |b, cx| {
        b.open(Panel::Pages, point(px(10.), px(10.)), cx)
    });
    h.draw(main);
    let mut cx = VisualTestContext::from_window(main, &h.app);
    // The switcher is taller than the smallest window, so scroll to the entry.
    let panel = cx.debug_bounds("property-panel").unwrap();
    cx.simulate_event(ScrollEvent {
        position: panel.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-1000.))),
        ..Default::default()
    });
    h.draw(main);
    let entry = cx.debug_bounds("sidebar-quick-capture").unwrap();
    assert!(
        entry.top() >= panel.top() && entry.bottom() <= panel.bottom(),
        "{entry:?} outside {panel:?}"
    );
    cx.simulate_click(entry.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(h.windows(), 2);
    h.board
        .read_with(&h.app, |b, _| assert!(b.editors.panel().is_none()));
}

#[cfg(windows_menu)]
#[::core::prelude::v1::test]
fn windows_menu_offers_capture_and_ignores_keys_from_its_window() {
    let mut h = harness();
    let main = h.main;
    h.draw(main);
    main.update(&mut h.app, |_, w, cx| {
        let menus = h.board.read(cx).windows_menus(w, cx);
        assert!(menus[0].items.iter().any(|item| matches!(
            item,
            MenuItem::Action { name, disabled: false, .. } if name == "Quick Capture…"
        )));
    })
    .unwrap();
    let (handle, _) = h.capture();
    h.keys(handle, "alt-f");
    h.board
        .read_with(&h.app, |b, _| assert!(b.windows_menu.is_none()));
}
