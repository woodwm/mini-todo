//! Each test sets up two modes that both want a key and checks which gets it.

use crate::board::*;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.run_until_parked();
}

fn open<'a>(
    app: &'a mut TestAppContext,
    root: &std::path::Path,
    page: Page,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let db = Workspace::open(root, true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    cx.simulate_resize(size(px(900.), px(700.)));
    act(&board, cx, |b, w, cx| b.navigate_to(page, w, cx));
    (board, cx)
}

fn act(
    board: &Entity<Board>,
    cx: &mut VisualTestContext,
    change: impl FnOnce(&mut Board, &mut Window, &mut Context<Board>),
) {
    board.update_in(cx, change);
    draw(cx);
}

fn press(cx: &mut VisualTestContext, key: &'static str) -> DispatchEventResult {
    let keystroke = Keystroke::parse(key).unwrap();
    let result = cx.update(|w, cx| {
        w.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke,
                is_held: false,
                prefer_character_input: false,
            }),
            cx,
        )
    });
    draw(cx);
    result
}

fn open_note(b: &mut Board, w: &mut Window, cx: &mut Context<Board>) {
    let field = cx.new(|cx| InputState::new(w, cx));
    let place = Placement::new(Horizon::Week, b.selected).period_start();
    b.editors.note_editor = Some((place, field));
    cx.notify();
}

fn select_first(b: &mut Board, w: &mut Window, cx: &mut Context<Board>) {
    b.selection.ids = vec![b.list_ids()[0]];
    b.focus.focus(w, cx);
    cx.notify();
}

fn focus_button(b: &Entity<Board>, cx: &mut VisualTestContext) {
    act(b, cx, |b, w, cx| {
        w.focus_next(cx);
        assert!(!b.focus.is_focused(w));
    });
}

#[::core::prelude::v1::test]
fn tab_moves_focus_even_over_history_and_popovers() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    act(&board, cx, |b, _, cx| {
        let id = b.list_ids()[0];
        b.write(Change::Priority(id, !b.item(id).priority), cx);
    });
    act(&board, cx, |b, w, cx| b.show_history(w, cx));
    let result = press(cx, "tab");
    assert!(!result.propagate && result.default_prevented);
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::UndoHistory(1))
        ))
    });

    act(&board, cx, |b, w, cx| {
        b.cancel_plan(w, cx);
        b.open(Panel::Pages, point(px(10.), px(10.)), cx);
    });
    let result = press(cx, "shift-tab");
    assert!(!result.propagate && result.default_prevented);
}

#[::core::prelude::v1::test]
fn a_focused_button_keeps_enter_and_space() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    act(&board, cx, select_first);
    focus_button(&board, cx);
    press(cx, "enter");
    press(cx, "space");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel().is_none() && !b.item(b.selection.ids[0]).done);
    });

    act(&board, cx, |b, w, cx| b.navigate_to(Page::Week, w, cx));
    focus_button(&board, cx);
    press(cx, "enter");
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));

    // The Day overlay would otherwise swallow the key.
    act(&board, cx, |b, w, cx| {
        b.navigate_to(Page::Day, w, cx);
        b.external.detail = Some("event".into());
        cx.notify();
    });
    focus_button(&board, cx);
    assert!(press(cx, "enter").propagate);
}

#[::core::prelude::v1::test]
fn draft_review_comes_before_the_note_editor_and_commands() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Week);
    act(&board, cx, |b, w, cx| {
        b.capture
            .update(cx, |field, cx| field.set_value("Unsaved", w, cx));
        open_note(b, w, cx);
    });
    assert!(!press(cx, "ctrl-shift-d").propagate);
    cx.update(|_, cx| assert!(board.read(cx).drafts.review.is_some()));
}

#[::core::prelude::v1::test]
fn history_and_day_overlays_take_escape_first() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    act(&board, cx, |b, _, cx| {
        let id = b.list_ids()[0];
        b.write(Change::Priority(id, !b.item(id).priority), cx);
    });
    act(&board, cx, select_first);
    act(&board, cx, |b, w, cx| b.show_history(w, cx));
    // Unlike Escape elsewhere, the history panel stops the event.
    assert!(!press(cx, "escape").propagate);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));

    act(&board, cx, |b, w, cx| {
        b.navigate_to(Page::Day, w, cx);
        open_note(b, w, cx);
        b.external.detail = Some("event".into());
    });
    press(cx, "escape");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.external.detail.is_none() && b.editors.note_editor.is_some());
    });
}

#[::core::prelude::v1::test]
fn open_editors_and_popovers_keep_other_keys() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Week);
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let b = board.read(cx);
            (b.sidebar, b.selection.help, b.selected)
        })
    };
    let before = state(cx);
    let try_keys = |cx: &mut VisualTestContext| {
        for key in ["ctrl-b", "?", "right"] {
            press(cx, key);
            assert_eq!(state(cx), before, "{key}");
        }
    };

    act(&board, cx, open_note);
    try_keys(cx);

    act(&board, cx, |b, w, cx| {
        b.editors.note_editor = None;
        b.focus.focus(w, cx);
        b.open(Panel::Pages, point(px(10.), px(10.)), cx);
    });
    try_keys(cx);

    act(&board, cx, |b, w, cx| {
        b.cancel_plan(w, cx);
        let id = b.planner.items().iter().find(|i| !i.done).unwrap().id;
        b.open(Panel::Inspect(id, None), point(px(10.), px(10.)), cx);
    });
    let expand = cx.debug_bounds("expand-document").unwrap().center();
    cx.simulate_click(expand, Modifiers::default());
    draw(cx);
    act(&board, cx, |b, w, cx| {
        assert!(b.editors.full.is_some());
        b.focus.focus(w, cx);
    });
    try_keys(cx);
}

#[::core::prelude::v1::test]
fn help_closes_and_lets_the_key_act() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    let show_help = |cx: &mut VisualTestContext| {
        act(&board, cx, |b, w, cx| {
            b.focus.focus(w, cx);
            b.selection.help = true;
            cx.notify();
        })
    };
    show_help(cx);
    press(cx, "down");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(!b.selection.help && b.selection.ids.len() == 1);
    });

    show_help(cx);
    press(cx, "ctrl-b");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(!b.selection.help && !b.sidebar);
    });
}

#[::core::prelude::v1::test]
fn commands_come_before_typing_and_navigation() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    act(&board, cx, |b, w, cx| {
        b.capture.update(cx, |field, cx| field.focus(w, cx));
    });
    press(cx, "down");
    press(cx, "ctrl-b");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.selection.ids.is_empty() && !b.sidebar);
    });

    act(&board, cx, select_first);
    let selected = cx.update(|_, cx| board.read(cx).selection.ids.clone());
    press(cx, "ctrl-down");
    cx.update(|_, cx| assert_eq!(board.read(cx).selection.ids, selected));

    act(&board, cx, |b, w, cx| b.navigate_to(Page::Week, w, cx));
    let date = cx.update(|_, cx| board.read(cx).selected);
    press(cx, "ctrl-right");
    cx.update(|_, cx| assert_eq!(board.read(cx).selected, date));
}

#[::core::prelude::v1::test]
fn only_pages_without_date_keys_redraw_for_an_unused_key() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Horizons);
    let redraws = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = redraws.clone();
    let _watch = cx.update(|_, cx| cx.observe(&board, move |_, _| count.set(count.get() + 1)));
    for (page, expected) in [(Page::Horizons, true), (Page::Week, false)] {
        act(&board, cx, |b, w, cx| b.navigate_to(page, w, cx));
        redraws.set(0);
        press(cx, "x");
        assert_eq!(redraws.get() > 0, expected, "{}", page.title());
    }
}

fn ring(board: &Entity<Board>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| board.read(cx).keyboard_ring)
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|w, cx| w.focused(cx))
}

fn click(cx: &mut VisualTestContext, button: MouseButton) {
    let at = point(px(450.), px(680.));
    cx.simulate_mouse_down(at, button, Modifiers::default());
    cx.simulate_mouse_up(at, button, Modifiers::default());
    draw(cx);
}

#[::core::prelude::v1::test]
fn the_ring_follows_keys_and_mouse_presses_but_not_mouse_moves() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    assert!(!ring(&board, cx));
    press(cx, "tab");
    assert!(ring(&board, cx));

    let before = focused(cx);
    cx.simulate_mouse_move(point(px(450.), px(350.)), None, Modifiers::default());
    draw(cx);
    assert!(ring(&board, cx));
    assert_eq!(focused(cx), before);

    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        press(cx, "tab");
        assert!(ring(&board, cx));
        click(cx, button);
        assert!(!ring(&board, cx), "{button:?}");
    }

    // A popover covers the page, so elements under it miss the press.
    act(&board, cx, |b, _, cx| {
        b.open(Panel::Pages, point(px(10.), px(10.)), cx)
    });
    press(cx, "tab");
    click(cx, MouseButton::Left);
    assert!(!ring(&board, cx));
}

#[::core::prelude::v1::test]
fn commands_leave_the_ring_as_it_is() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    let commands = ["cmd-b", "ctrl-b", "ctrl-shift-tab"];
    for key in commands {
        press(cx, key);
        assert!(!ring(&board, cx), "{key}");
    }
    press(cx, "tab");
    for key in commands {
        press(cx, key);
        assert!(ring(&board, cx), "{key}");
    }
}

#[::core::prelude::v1::test]
fn the_ring_also_works_on_the_problem_report_page() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox);
    act(&board, cx, |b, w, cx| b.open_problem_report(w, cx));
    cx.update(|_, cx| assert!(board.read(cx).problem_report.is_open()));
    press(cx, "tab");
    assert!(ring(&board, cx));
    click(cx, MouseButton::Left);
    assert!(!ring(&board, cx));
}
