use super::*;

fn draw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

#[core::prelude::v1::test]
fn title_menu_at_minimum_size_keeps_focus_and_dispatches_commands() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    let mut right = px(0.);
    for id in [
        "windows-file",
        "windows-edit",
        "windows-view",
        "windows-help",
    ] {
        let rect = cx.debug_bounds(id).unwrap();
        assert!(rect.left() >= right && rect.bottom() <= title_height());
        right = rect.right();
        cx.simulate_click(rect.center(), Modifiers::default());
        draw(cx);
        let popup = cx.debug_bounds("windows-popup").unwrap();
        assert!(
            popup.top() >= title_height()
                && popup.right() <= px(480.)
                && popup.bottom() <= px(440.)
        );
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(cx.debug_bounds("windows-popup").is_none());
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
    let edit = cx.debug_bounds("windows-edit").unwrap();
    cx.simulate_click(edit.center(), Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|w, cx| {
        let field = board.read(cx).capture.read(cx);
        assert_eq!(field.value(), "abc");
        assert!(field.focus_handle(cx).is_focused(w));
    });
    // Invoke Edit → Select All using the mouse. Typing should replace only
    // the selected draft and should leave the active view unchanged.
    cx.simulate_click(edit.center(), Modifiers::default());
    draw(cx);
    let select = cx.debug_bounds("windows-popup-6").unwrap();
    cx.simulate_click(select.center(), Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("x");
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).capture.read(cx).value(), "x"));
    cx.simulate_keystrokes("alt-f enter");
    draw(cx);
    cx.update(|_, cx| assert!(matches!(board.read(cx).editors.panel, Some(Panel::Task(_)))));
    cx.simulate_click(edit.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("windows-popup").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| assert!(matches!(board.read(cx).editors.panel, Some(Panel::Task(_)))));
}

#[core::prelude::v1::test]
fn keyboard_opens_calendar_submenu_and_chooses_day() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(1200.), px(720.)));
    draw(cx);
    cx.simulate_keystrokes("f10 right right down down down down down down right");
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
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(1200.), px(720.)));
    draw(cx);
    cx.simulate_keystrokes("alt-f");
    draw(cx);
    let task = cx.debug_bounds("windows-popup-0").unwrap().center();
    let away = point(px(800.), px(310.));
    cx.simulate_mouse_down(task, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel.is_none()));
    cx.simulate_mouse_move(away, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel.is_none()));
    assert!(cx.debug_bounds("windows-popup").is_some());
    cx.simulate_click(point(px(800.), title_height() / 2.), Modifiers::default());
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
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    draw(cx);
    cx.simulate_keystrokes("alt-v");
    draw(cx);
    let parent = cx.debug_bounds("windows-popup").unwrap();
    cx.simulate_keystrokes("down down down down down right");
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
