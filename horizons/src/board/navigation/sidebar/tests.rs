use super::*;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    draw(cx);
}

/// GPUI clicks a focused button when the key is released.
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

/// A wide demo window on `page`, with focus on the board.
fn open<'a>(
    app: &'a mut TestAppContext,
    root: &std::path::Path,
    page: Page,
    expanded: bool,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let db = Workspace::open(root, true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.guide = false;
        b.page = page;
        b.calendar_expanded = expanded;
        b
    });
    cx.simulate_resize(size(px(1180.), px(880.)));
    draw(cx);
    (board, cx)
}

fn focused(board: &Entity<Board>, cx: &mut VisualTestContext) -> Option<Item> {
    cx.update(|w, cx| board.read(cx).sidebar_nav.focused_item(w))
}

/// Tabs from the header into the sidebar.
fn enter(board: &Entity<Board>, cx: &mut VisualTestContext) -> Item {
    for _ in 0..10 {
        press(cx, "tab");
        if let Some(item) = focused(board, cx) {
            return item;
        }
    }
    panic!("Tab did not reach the sidebar");
}

#[::core::prelude::v1::test]
fn tab_enters_at_the_current_page_and_leaves_in_one_step() {
    for page in [Page::Inbox, Page::Day, Page::Settings] {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx) = open(&mut app, root.path(), page, true);
        assert!(enter(&board, cx) == Item::Page(page), "{}", page.title());
        press(cx, "tab");
        assert!(focused(&board, cx).is_none(), "{}", page.title());
        press(cx, "shift-tab");
        assert!(focused(&board, cx) == Some(Item::Page(page)));
        press(cx, "shift-tab");
        assert!(focused(&board, cx).is_none(), "{}", page.title());
        press(cx, "tab");
        assert!(focused(&board, cx) == Some(Item::Page(page)));
    }
}

#[::core::prelude::v1::test]
fn arrows_follow_the_visual_order_and_keep_the_date() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Day, true);
    let date = cx.update(|_, cx| board.read(cx).selected);
    let expected = cx.update(|_, cx| {
        let projects = board.read(cx).planner.projects();
        let mut items = vec![
            Item::Page(Page::Inbox),
            Item::Page(Page::Horizons),
            Item::Page(Page::CalendarGrid),
            Item::CalendarViews,
        ];
        items.extend(Page::CALENDAR.map(Item::Page));
        items.push(Item::CreateBoard);
        items.extend(
            projects
                .iter()
                .filter(|b| b.template.is_none() && !b.archived)
                .map(|b| Item::Page(Page::Project(b.id))),
        );
        if projects.iter().any(|b| b.archived) {
            items.push(Item::Archives);
        }
        if cfg!(windows_menu) {
            items.push(Item::QuickCapture);
        }
        items.extend(Page::UTILITIES.map(Item::Page));
        items
    });
    enter(&board, cx);
    for _ in 0..expected.len() {
        press(cx, "up");
    }
    for item in &expected {
        assert!(focused(&board, cx) == Some(*item));
        press(cx, "down");
    }
    assert!(focused(&board, cx) == expected.last().copied());
    for item in expected.iter().rev() {
        assert!(focused(&board, cx) == Some(*item));
        press(cx, "up");
    }
    assert!(focused(&board, cx) == expected.first().copied());
    press(cx, "shift-down");
    assert!(focused(&board, cx) == expected.first().copied());
    cx.update(|_, cx| assert_eq!(board.read(cx).selected, date));
}

#[::core::prelude::v1::test]
fn collapsed_calendar_is_entered_at_its_parent_and_keeps_the_disclosure() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Week, false);
    assert!(enter(&board, cx) == Item::Page(Page::CalendarGrid));
    press(cx, "down");
    for expanded in [true, false] {
        activate(cx, "enter");
        assert!(focused(&board, cx) == Some(Item::CalendarViews));
        cx.update(|_, cx| assert_eq!(board.read(cx).calendar_expanded, expanded));
    }
}

#[::core::prelude::v1::test]
fn focus_scrolls_the_sidebar() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Inbox, true);
    cx.simulate_resize(size(px(1180.), px(440.)));
    draw(cx);
    enter(&board, cx);
    let offset = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| board.read(cx).sidebar_nav.scroll.offset().y)
    };
    // The last item that scrolls comes just before the utilities.
    let steps = cx.update(|_, cx| {
        let items = board.read(cx).sidebar_items();
        items.iter().rposition(|item| item.scrolls()).unwrap()
    });
    for _ in 0..steps {
        press(cx, "down");
    }
    draw(cx);
    assert!(offset(cx) < px(0.));
    for _ in 0..steps {
        press(cx, "up");
    }
    draw(cx);
    assert_eq!(offset(cx), px(0.));
}

#[::core::prelude::v1::test]
fn focus_stays_in_the_window_when_its_item_disappears() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Horizons, false);
    for remove_board in [true, false] {
        cx.update(|w, cx| board.read(cx).focus.clone().focus(w, cx));
        draw(cx);
        enter(&board, cx);
        if remove_board {
            // Past Calendar, its disclosure and "Create a board".
            for _ in 0..4 {
                press(cx, "down");
            }
            assert!(matches!(
                focused(&board, cx),
                Some(Item::Page(Page::Project(_)))
            ));
        }
        board.update(cx, |b, cx| {
            if remove_board {
                for project in b.planner.projects_mut() {
                    project.archived = true;
                }
            } else {
                b.sidebar = false;
            }
            cx.notify();
        });
        // The first frame drops the item; the next one sees that it has gone.
        draw(cx);
        draw(cx);
        assert!(focused(&board, cx).is_none());
        cx.update(|w, cx| assert!(board.read(cx).focus.contains_focused(w, cx)));
    }
}

#[::core::prelude::v1::test]
fn view_switcher_keeps_every_link_a_tab_stop() {
    /// Every control that Tab reaches before it comes round again.
    fn stops(cx: &mut VisualTestContext) -> Vec<FocusHandle> {
        let mut seen: Vec<FocusHandle> = Vec::new();
        for _ in 0..300 {
            press(cx, "tab");
            let handle = cx.update(|w, cx| w.focused(cx)).unwrap();
            if seen.contains(&handle) {
                return seen;
            }
            seen.push(handle);
        }
        panic!("Tab did not come round again");
    }
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&mut app, root.path(), Page::Completed, true);
    cx.simulate_resize(size(px(560.), px(880.)));
    // An empty page keeps the other stops few.
    board.update(cx, |b, cx| {
        b.planner.items_mut().clear();
        cx.notify();
    });
    draw(cx);
    let closed = stops(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.editors.panel = Some(Panel::Pages);
            b.focus.focus(w, cx);
            cx.notify();
        })
    });
    draw(cx);
    // The primary and calendar links, the disclosure, "Boards…" and utilities.
    let links = Page::PRIMARY.len() + Page::CALENDAR.len() + Page::UTILITIES.len() + 2;
    let added = stops(cx)
        .iter()
        .filter(|handle| !closed.contains(handle))
        .count();
    assert!(added >= links, "{added}");
}
