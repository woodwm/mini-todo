use super::*;

fn draw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn menu_window<'a>(
    app: &'a mut TestAppContext,
    path: &std::path::Path,
    viewport: Size<Pixels>,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let db = Workspace::open(path, false, today_date()).unwrap();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(viewport);
    draw(cx);
    (board, cx)
}

// The headings are behind the menu button, which opens File.
fn open_menu(cx: &mut VisualTestContext, id: &'static str) {
    let button = cx.debug_bounds("windows-menu-button").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    if id != "windows-file" {
        let heading = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(heading, Modifiers::default());
        draw(cx);
    }
}

// Between Go to date and Search, where the row holds no control.
fn free_space(cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.debug_bounds("title-space").unwrap().center()
}

#[core::prelude::v1::test]
fn title_menu_at_minimum_size_keeps_focus_and_dispatches_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = menu_window(&mut app, dir.path(), size(px(480.), px(440.)));
    let mut right = px(0.);
    for id in [
        "windows-file",
        "windows-edit",
        "windows-view",
        "windows-help",
    ] {
        open_menu(cx, id);
        let rect = cx.debug_bounds(id).unwrap();
        assert!(rect.left() >= right && rect.bottom() <= TITLE_ROW);
        right = rect.right();
        let popup = cx.debug_bounds("windows-popup").unwrap();
        assert!(
            popup.top() >= TITLE_ROW
                && popup.left() <= rect.left()
                && popup.right() <= px(480.)
                && popup.bottom() <= px(440.)
        );
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(cx.debug_bounds("windows-popup").is_none());
        assert!(cx.debug_bounds(id).is_none());
    }
    cx.simulate_keystrokes("alt-v enter");
    draw(cx);
    cx.update(|w, cx| {
        let b = board.read(cx);
        assert!(b.page == Page::Inbox);
        assert!(b.capture.read(cx).focus_handle(cx).is_focused(w));
    });
    cx.simulate_keystrokes("a b c");
    draw(cx);
    open_menu(cx, "windows-edit");
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|w, cx| {
        let field = board.read(cx).capture.read(cx);
        assert_eq!(field.value(), "abc");
        assert!(field.focus_handle(cx).is_focused(w));
    });
    // Invoke Edit → Select All using the mouse. Typing should replace only
    // the selected draft and should leave the active view unchanged.
    open_menu(cx, "windows-edit");
    let select = cx.debug_bounds("windows-popup-6").unwrap();
    cx.simulate_click(select.center(), Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("x");
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).capture.read(cx).value(), "x"));
    cx.simulate_keystrokes("alt-f enter");
    draw(cx);
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::Task(_))
        ))
    });
    open_menu(cx, "windows-edit");
    assert!(cx.debug_bounds("windows-popup").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::Task(_))
        ))
    });
}

#[core::prelude::v1::test]
fn keyboard_opens_calendar_submenu_and_chooses_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = menu_window(&mut app, dir.path(), size(px(1200.), px(720.)));
    cx.simulate_keystrokes("f10 right right down down down down down right");
    draw(cx);
    assert!(cx.debug_bounds("windows-submenu").is_some());
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Day));
    assert!(cx.debug_bounds("windows-popup").is_none());
}

#[core::prelude::v1::test]
fn title_click_dismisses_and_releasing_outside_cancels_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = menu_window(&mut app, dir.path(), size(px(1200.), px(720.)));
    cx.simulate_keystrokes("alt-f");
    draw(cx);
    let task = cx.debug_bounds("windows-popup-0").unwrap().center();
    let away = point(px(800.), px(310.));
    cx.simulate_mouse_down(task, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));
    cx.simulate_mouse_move(away, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));
    assert!(cx.debug_bounds("windows-popup").is_some());
    let free = free_space(cx);
    cx.simulate_click(free, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("windows-popup").is_none());
    cx.simulate_keystrokes("alt-h");
    draw(cx);
    cx.simulate_click(away, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("windows-popup").is_none());
}

#[core::prelude::v1::test]
fn narrow_calendar_flyout_fits_beside_the_parent_without_moving_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = menu_window(&mut app, dir.path(), size(px(480.), px(440.)));
    cx.simulate_keystrokes("alt-v");
    draw(cx);
    let parent = cx.debug_bounds("windows-popup").unwrap();
    cx.simulate_keystrokes("down down down down right");
    draw(cx);
    let child = cx.debug_bounds("windows-submenu").unwrap();
    assert_eq!(cx.debug_bounds("windows-popup"), Some(parent));
    assert!(child.left() >= parent.right());
    assert!(child.right() <= px(480.) && child.bottom() <= px(440.));
    let week = cx.debug_bounds("windows-submenu-1").unwrap().center();
    cx.simulate_click(week, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Week));
    assert!(cx.debug_bounds("windows-popup").is_none());
}

#[core::prelude::v1::test]
fn headings_stay_hidden_until_a_menu_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, cx) = menu_window(&mut app, dir.path(), size(px(480.), px(720.)));
    for width in [480., 900., 1440.] {
        cx.simulate_resize(size(px(width), px(720.)));
        draw(cx);
        assert!(cx.debug_bounds("windows-file").is_none(), "{width}");
        open_menu(cx, "windows-file");
        assert!(cx.debug_bounds("windows-help").is_some(), "{width}");
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(cx.debug_bounds("windows-file").is_none(), "{width}");
    }
}

#[core::prelude::v1::test]
fn menu_opens_from_the_keyboard_and_closes_from_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, cx) = menu_window(&mut app, dir.path(), size(px(800.), px(720.)));
    cx.simulate_keystrokes("alt-v");
    draw(cx);
    let view = cx.debug_bounds("windows-view").unwrap();
    let popup = cx.debug_bounds("windows-popup").unwrap();
    assert_eq!(popup.left(), view.left());
    let free = free_space(cx);
    cx.simulate_click(free, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("windows-popup").is_none());
    assert!(cx.debug_bounds("windows-view").is_none());
}

#[core::prelude::v1::test]
fn menu_button_leaves_the_editor_focused() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = menu_window(&mut app, dir.path(), size(px(480.), px(440.)));
    cx.simulate_keystrokes("alt-v enter");
    draw(cx);
    cx.simulate_keystrokes("a b c");
    draw(cx);
    open_menu(cx, "windows-file");
    assert!(cx.debug_bounds("windows-popup").is_some());
    cx.update(|w, cx| {
        let field = board.read(cx).capture.read(cx);
        assert_eq!(field.value(), "abc");
        assert!(field.focus_handle(cx).is_focused(w));
    });
}
