use super::*;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let at = cx.debug_bounds(name).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[::core::prelude::v1::test]
fn compact_month_selection_add_and_resize_share_one_date() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2026-03-01".parse().unwrap();
    assert_eq!(weeks(day).len(), 6);
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), vec![], vec![], false, w, cx);
        b.guide = false;
        b.page = Page::CalendarGrid;
        b.selected = day;
        b
    });
    for (width, height) in [(480., 440.), (560., 680.), (720., 800.), (899., 680.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let grid = cx.debug_bounds("compact-calendar-grid").unwrap();
        let add = cx.debug_bounds("compact-day-add").unwrap();
        let rows = cx.debug_bounds("compact-day-rows").unwrap();
        assert!(
            grid.bottom() <= add.top() && add.bottom() <= px(height) - px(28.),
            "{width}: {grid:?} {add:?}"
        );
        assert!(rows.size.height >= px(34.), "{width}: {rows:?}");
        assert!(cx.debug_bounds("compact-day-empty").is_some());
    }
    click(cx, "calendar-Today-2026-03-31");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(b.selected.day(), 31);
        assert!(b.editors.panel().is_none());
    });
    cx.simulate_keystrokes("right");
    draw(cx);
    let next: NaiveDate = "2026-04-01".parse().unwrap();
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        let Some(Panel::List(place)) = board.read(cx).editors.panel() else {
            panic!("missing day list")
        };
        assert_eq!(place.lane, Horizon::Today);
        assert_eq!(place.date, next);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    click(cx, "compact-day-add");
    cx.update(|_, cx| {
        let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
            panic!("missing editor")
        };
        assert_eq!(task.plan.read(cx).unwrap().0.date, next);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    for (name, lane) in [
        ("compact-week-goals", Horizon::Week),
        ("compact-month-goals", Horizon::Month),
    ] {
        click(cx, name);
        cx.update(|_, cx| {
            let Some(Panel::List(place)) = board.read(cx).editors.panel() else {
                panic!("missing goal list")
            };
            assert_eq!(place.lane, lane);
            assert_eq!(place.date, next);
        });
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
    for width in [900., 1180., 560.] {
        cx.simulate_resize(size(px(width), px(680.)));
        draw(cx);
        assert_eq!(cx.debug_bounds("compact-day-list").is_some(), width < 900.);
        cx.update(|_, cx| assert_eq!(board.read(cx).selected, next));
    }
    assert!(db.load().unwrap().is_empty());
}

#[::core::prelude::v1::test]
fn compact_range_continuation_drags_from_selected_date() {
    let root = tempfile::tempdir().unwrap();
    let start: NaiveDate = "2026-03-10".parse().unwrap();
    let db = Workspace::open(root.path(), false, start).unwrap();
    let id = db
        .commit(Change::Create {
            title: "Write a report".into(),
            place: Placement::new(Horizon::Today, start),
            parent: None,
            project: None,
            schedule: Schedule {
                extra_days: 2,
                ..Default::default()
            },
        })
        .unwrap()
        .created
        .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.page = Page::CalendarGrid;
        b.selected = start;
        b
    });
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    click(cx, "calendar-Today-2026-03-11");
    for dot in [
        "calendar-dot-Today-open-2026-03-10",
        "calendar-dot-Today-open-2026-03-11",
        "calendar-dot-Today-open-2026-03-12",
    ] {
        assert!(cx.debug_bounds(dot).is_some());
    }
    let row = cx.debug_bounds("compact-day-task").unwrap();
    let add = cx.debug_bounds("compact-day-add").unwrap();
    assert!(add.top() >= row.bottom());
    click(cx, "compact-day-add");
    cx.update(|_, cx| {
        let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
            panic!("missing editor")
        };
        assert_eq!(
            task.plan.read(cx).unwrap().0.date,
            start + Duration::days(1)
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    let from = point(row.left() + px(64.), row.top() + px(16.));
    let to = cx
        .debug_bounds("calendar-Today-2026-03-13")
        .unwrap()
        .center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        from + point(px(10.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert_eq!(
        db.load().unwrap()[0].day_range(),
        Some((start + Duration::days(2), start + Duration::days(4)))
    );
    board.update(cx, |b, cx| b.undo_last(cx));
    draw(cx);
    assert_eq!(db.load().unwrap()[0].period, Some(start));
    board.update(cx, |b, cx| b.write(Change::Complete(id, true), cx));
    draw(cx);
    assert!(
        cx.debug_bounds("calendar-dot-Today-done-2026-03-11")
            .is_some()
    );
}

#[::core::prelude::v1::test]
fn compact_calendar_keyboard_controls_use_the_selected_date() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2027-01-01".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, vec![], vec![], false, w, cx);
        b.guide = false;
        b.page = Page::CalendarGrid;
        b.selected = day;
        b
    });
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    // Tab backwards from the footer through the empty day's Add, the week numbers
    // of the month and both goal shortcuts.
    let weeks = weeks(day).len();
    for (tabs, lane) in [
        (2, Horizon::Today),
        (weeks + 3, Horizon::Week),
        (weeks + 4, Horizon::Month),
    ] {
        cx.update(|w, cx| board.read(cx).focus.clone().focus(w, cx));
        draw(cx);
        for _ in 0..tabs {
            cx.simulate_keystrokes("shift-tab");
            draw(cx);
        }
        // GPUI synthesizes button clicks on release. simulate_keystrokes only sends key-down.
        let key = if lane == Horizon::Week {
            "space"
        } else {
            "enter"
        };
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
        cx.update(|_, cx| {
            let b = board.read(cx);
            match b.editors.panel() {
                Some(Panel::Task(task)) if lane == Horizon::Today => {
                    assert_eq!(task.plan.read(cx).unwrap().0.date, day)
                }
                Some(Panel::List(place)) => assert_eq!(*place, Placement::new(lane, day)),
                _ => panic!("keyboard activation failed for {lane:?}"),
            }
        });
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}

#[::core::prelude::v1::test]
fn calendar_availability_opens_the_day_without_creating_a_task() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2026-06-01".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), vec![], vec![], true, w, cx);
        b.guide = false;
        b.page = Page::CalendarGrid;
        b.selected = day;
        b.external.visible = true;
        b.external.selected = vec!["sample-work".into()];
        b
    });
    let badge = "calendar-availability-2026-06-01";
    for width in [560., 1240.] {
        cx.simulate_resize(size(px(width), px(760.)));
        board.update(cx, |b, cx| {
            b.page = Page::CalendarGrid;
            cx.notify();
        });
        draw(cx);
        if width < 900. {
            assert!(cx.debug_bounds("calendar-marker-2026-06-01").is_some());
        }
        click(cx, badge);
        cx.update(|_, cx| {
            let b = board.read(cx);
            assert!(b.page == Page::Day && b.selected == day);
            assert!(b.editors.panel().is_none());
        });
        board.update(cx, |b, cx| {
            b.page = Page::Month;
            cx.notify();
        });
        draw(cx);
        click(cx, badge);
        cx.update(|_, cx| assert!(board.read(cx).page == Page::Week));
        click(cx, badge);
        cx.update(|_, cx| assert!(board.read(cx).page == Page::Day));
    }
    assert!(db.load().unwrap().is_empty());
}
