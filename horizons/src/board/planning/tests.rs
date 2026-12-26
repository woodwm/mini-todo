use super::*;

#[::core::prelude::v1::test]
fn priority_and_order_persist_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let ids = items
        .iter()
        .filter(|i| i.lane == Horizon::Week && !i.done)
        .map(|i| i.id)
        .collect::<Vec<_>>();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(1180.), px(680.)));
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            let other = b
                .planner
                .items()
                .iter()
                .find(|i| !i.done && i.lane != Horizon::Week)
                .unwrap()
                .id;
            b.page = Page::Horizons;
            b.reorder(ids[0], other, cx);
            assert!(b.error.is_some());
            b.reorder(ids[0], ids[1], cx);
            assert!(b.error.is_none());
        })
    });
    draw(cx);
    let id = ids[1];
    assert!(cx.debug_bounds("task-priority").is_none());
    // The handle in the lane gutter must remain inside the scroll hit area.
    let handle = cx.debug_bounds("reorder-task").unwrap().center();
    let drag = handle + point(px(0.), px(7.));
    cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(drag, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| assert!(cx.has_active_drag()));
    cx.simulate_mouse_up(drag, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), point(px(20.), px(80.)), cx);
        })
    });
    draw(cx);
    let toggle = cx.debug_bounds("details-priority").unwrap().center();
    cx.simulate_click(toggle, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("details-priority").is_some());
    assert!(cx.debug_bounds("task-priority").is_some());
    let rows = db.load().unwrap();
    let first = rows.iter().find(|i| ids.contains(&i.id)).unwrap();
    assert_eq!(first.id, ids[1]);
    assert!(first.priority);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("details-priority").is_none());
    for _ in 0..2 {
        cx.update(|_, cx| board.update(cx, |b, cx| b.undo_last(cx)));
        draw(cx);
    }
    assert!(cx.debug_bounds("task-priority").is_none());
    let rows = db.load().unwrap();
    assert_eq!(
        rows.iter()
            .filter(|i| ids.contains(&i.id))
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert!(!rows.iter().find(|i| i.id == ids[1]).unwrap().priority);
}

#[cfg(debug_assertions)]
#[core::prelude::v1::test]
fn reorder_drag_matches_the_task_row_and_accepts_the_row_gutter() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    for lane in [Horizon::Today, Horizon::Inbox] {
        for title in [
            "Work on the initial draft of the paper and incorporate reviewer feedback",
            "Send manuscript to coauthors",
        ] {
            db.commit(Change::Create {
                title: title.into(),
                place: Placement::new(lane, day),
                parent: None,
                schedule: Schedule::default(),
                project: None,
            })
            .unwrap();
        }
    }
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let point_in_gutter = |cx: &mut VisualTestContext, selector| {
        let row = cx.debug_bounds(selector).unwrap();
        row.origin + point(px(8.), px(12.))
    };
    for (page, lane, width, height, cancel) in [
        (Page::Horizons, Horizon::Today, 760., 540., true),
        (Page::Inbox, Horizon::Inbox, 480., 440., false),
    ] {
        let order = || {
            db.load()
                .unwrap()
                .into_iter()
                .filter(|item| item.lane == lane)
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        let ids = order();
        let (first, second) = (ids[0], ids[1]);
        let source_row: &'static str = format!("reorder-row-{first}").leak();
        let destination_row: &'static str = format!("reorder-row-{second}").leak();

        board.update(cx, |b, cx| {
            b.page = page;
            cx.notify();
        });
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let source_bounds = cx.debug_bounds(source_row).unwrap();
        let target_bounds = cx.debug_bounds(destination_row).unwrap();
        let source = point_in_gutter(cx, source_row);
        let destination = point_in_gutter(cx, destination_row);
        cx.simulate_mouse_down(source, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(destination, MouseButton::Left, Modifiers::default());
        draw(cx);

        let preview = cx.debug_bounds("task-row-drag-preview").unwrap();
        assert_eq!(preview.size, source_bounds.size);
        assert!(
            !preview.intersects(&target_bounds),
            "{preview:?} covers {target_bounds:?}"
        );
        if cancel {
            assert!(preview.left() > target_bounds.right());
        } else {
            assert!(
                preview.bottom() < target_bounds.top() || preview.top() > target_bounds.bottom(),
                "{preview:?} {target_bounds:?}",
            );
        }
        assert_eq!(cx.debug_bounds(destination_row).unwrap(), target_bounds);

        if cancel {
            cx.simulate_mouse_move(source, MouseButton::Left, Modifiers::default());
            draw(cx);
            let preview = cx.debug_bounds("task-row-drag-preview").unwrap();
            assert_eq!(preview.origin, source + point(px(10.), px(12.)));
            cx.simulate_keystrokes("escape");
        }
        cx.simulate_mouse_up(destination, MouseButton::Left, Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("task-row-drag-preview").is_none());
        if cancel {
            assert_eq!(order(), [first, second]);
        } else {
            assert_eq!(order(), [second, first]);
        }
    }
}

#[cfg(debug_assertions)]
#[core::prelude::v1::test]
fn dragging_a_task_title_onto_a_neighbour_reorders_it() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    for title in ["Submit manuscript", "Run 80 km", "Plan the week"] {
        db.commit(Change::Create {
            title: title.into(),
            place: Placement::new(Horizon::Week, day),
            parent: None,
            schedule: Schedule::default(),
            project: None,
        })
        .unwrap();
    }
    let order = || {
        db.load()
            .unwrap()
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>()
    };
    let ids = order();
    let tasks = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (_, cx) = app.add_window_view(|w, cx| Board::new(db.clone(), tasks, vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(760.), px(540.)));
    draw(cx);

    let row = |cx: &mut VisualTestContext, id: i64| {
        cx.debug_bounds(format!("reorder-row-{id}").leak()).unwrap()
    };
    // Grab the title and drop it on another title, without using the handle.
    let start = row(cx, ids[0]).origin + point(px(60.), px(12.));
    let destination = row(cx, ids[1]).origin + point(px(60.), px(12.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(destination, MouseButton::Left, Modifiers::default());
    draw(cx);
    let preview = cx.debug_bounds("task-row-drag-preview").unwrap();
    assert!(!preview.intersects(&row(cx, ids[1])));
    cx.simulate_mouse_up(destination, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert_eq!(order(), [ids[1], ids[0], ids[2]]);
    assert!(db.load().unwrap().iter().all(|i| i.lane == Horizon::Week));
}

#[cfg(debug_assertions)]
#[core::prelude::v1::test]
fn dragging_a_task_title_between_horizons_keeps_the_full_row_preview() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let title = "Work on the initial draft of the paper and incorporate reviewer feedback";
    db.commit(Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    })
    .unwrap();
    let id = db.load().unwrap()[0].id;
    db.commit(Change::Deadline(id, Some(day))).unwrap();
    let tasks = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (_, cx) = app.add_window_view(|w, cx| Board::new(db.clone(), tasks, vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(760.), px(540.)));
    draw(cx);

    let selector: &'static str = format!("reorder-row-{id}").leak();
    let source = cx.debug_bounds(selector).unwrap();
    // Grab the title itself, past the reorder handle and the checkbox.
    let start = source.origin + point(px(60.), px(12.));
    let week = cx.debug_bounds("lane-header-Week").unwrap();
    let destination = point(week.center().x, week.bottom() + px(50.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(destination, MouseButton::Left, Modifiers::default());
    draw(cx);
    let preview = cx.debug_bounds("task-row-drag-preview").unwrap();
    assert_eq!(preview.size, source.size);
    assert!(preview.size.height > px(45.));
    assert!(cx.debug_bounds("task-drag-preview").is_none());

    cx.simulate_mouse_up(destination, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("task-row-drag-preview").is_none());
    let saved = db.load().unwrap();
    assert_eq!(saved[0].id, id);
    assert_eq!(saved[0].title, title);
    assert_eq!(saved[0].lane, Horizon::Week);
    assert_eq!(saved[0].period, Horizon::Week.start(day));
    assert_eq!(saved[0].deadline, Some(day));
}

#[core::prelude::v1::test]
fn schedule_draft_applies_and_undoes_as_one_change() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let items = db.load().unwrap();
    let item = items
        .iter()
        .find(|i| i.lane == Horizon::Today && !i.done && i.period == Some(today))
        .unwrap();
    // A passed day puts the task in Backlog.
    let yesterday = today - Duration::days(1);
    db.commit(Change::Edit(
        item.id,
        item.title.clone(),
        Placement::new(Horizon::Today, yesterday),
        item.schedule,
    ))
    .unwrap();
    let (id, title, original, deadline) = (
        item.id,
        item.title.clone(),
        item.schedule,
        Some(today - Duration::days(1)),
    );
    db.commit(Change::Deadline(id, deadline)).unwrap();
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    let at = point(px(10.), px(10.));
    let tomorrow = today + Duration::days(1);
    win.update(&mut app, |b, w, cx| {
        b.page = Page::Inbox;
        b.backlog.expanded = true;
        b.show_completed = true;
        b.selection.ids = vec![id];
        assert!(b.list_keys("s", w, cx));
        b.pick_date(tomorrow, w, cx);
        let plan = b.plan_mut().unwrap();
        plan.repeat = Repeat::Weekly;
        plan.open_time();
        plan.start.update(cx, |field, cx| field.focus(w, cx));
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    app.simulate_keystrokes(win.into(), "escape");
    win.update(&mut app, |b, w, cx| {
        assert!(b.editors.panel().is_none());
        assert_eq!(b.item(id).period, Some(yesterday));
        assert_eq!(b.item(id).schedule, original);
        assert!(!b.planner.can_undo());
        b.open(Panel::Inspect(id, None), at, cx);
        b.prepare_details(w, cx);
        b.open_when(id, at, w, cx);
        b.pick_date(tomorrow, w, cx);
        let plan = b.plan_mut().unwrap();
        plan.start.update(cx, |f, cx| f.set_value("09:15", w, cx));
        plan.end.update(cx, |f, cx| f.set_value("08:00", w, cx));
        b.save(cx);
        assert!(b.error.is_some() && !b.busy());
        let plan = b.plan_mut().unwrap();
        plan.end.update(cx, |f, cx| f.set_value("10:45", w, cx));
        plan.repeat = Repeat::Weekly;
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, _, cx| b.save(cx)).unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.item(id).period, Some(tomorrow));
        assert_eq!(b.item(id).schedule.block, Some((555, 645)));
        assert_eq!(b.item(id).schedule.repeat, Repeat::Weekly);
        assert_eq!(b.item(id).deadline, deadline);
        assert_eq!(b.planner.labels().len(), 1);
        b.prepare_details(w, cx);
        assert!(matches!(b.editors.panel(),Some(Panel::Inspect(task,Some(_))) if *task==id));
        b.open_when(id, at, w, cx);
        b.pick_date(today, w, cx);
        assert_eq!(
            b.plan_mut().unwrap().read(cx).unwrap().1.block,
            Some((555, 645))
        );
        b.cancel_plan(w, cx);
        b.prepare_details(w, cx);
        b.editors.close_panel();
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert_eq!(b.item(id).title, title);
        assert_eq!(b.item(id).period, Some(yesterday));
        assert_eq!(b.item(id).schedule, original);
    })
    .unwrap();
}

#[::core::prelude::v1::test]
fn browse_and_reschedule_are_independent() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let items = db.load().unwrap();
    let id = items
        .iter()
        .find(|i| i.lane == Horizon::Today && i.schedule == Schedule::default() && !i.done)
        .unwrap()
        .id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    let at = point(px(50.), px(50.));
    let next = calendar::shift(today, Horizon::Month, 1);
    let later = calendar::shift(today, Horizon::Month, 2);
    let idx = Horizon::Month as usize;
    for lane in [Horizon::Today, Horizon::Week, Horizon::Year, Horizon::Month] {
        win.update(&mut app, |b, _, cx| {
            b.page = Page::Horizons;
            b.open(Panel::Browse(lane), at, cx);
        })
        .unwrap();
        app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    }
    let original = win
        .update(&mut app, |b, w, cx| {
            let original = b.item(id).placement(today);
            let mut expected = b.periods;
            expected[idx] = next;
            b.pick_date(next, w, cx);
            assert_eq!(b.periods, expected);
            assert!(original.matches(b.item(id)));
            assert!(!b.planner.can_undo());
            b.open_when(id, at, w, cx);
            b.plan_mut().unwrap().lane = Horizon::Month;
            b.pick_date(later, w, cx);
            b.save(cx);
            original
        })
        .unwrap();
    app.run_until_parked();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.periods[idx], next);
        assert_eq!(b.move_notice.as_ref().map(|n| n.0), Some(id));
        b.view_moved(id, cx);
        assert!(Placement::new(Horizon::Month, b.periods[idx]).matches(b.item(id)));
        assert!(matches!(b.editors.panel(),Some(Panel::Inspect(task,_)) if *task==id));
        b.editors.close_panel();
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert!(original.matches(b.item(id)));
        assert!(b.move_notice.is_none());
    })
    .unwrap();
}

fn add_task(db: &Workspace, title: &str, day: NaiveDate, block: Option<(u16, u16)>) -> i64 {
    db.commit(Change::Create {
        title: title.into(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        project: None,
        schedule: Schedule {
            block,
            ..Schedule::default()
        },
    })
    .unwrap()
    .created
    .unwrap()
}

fn row_bounds(cx: &mut VisualTestContext, id: i64) -> Bounds<Pixels> {
    // A row with a reorder handle is renamed by its drop target.
    cx.debug_bounds(format!("reorder-row-{id}").leak())
        .or_else(|| cx.debug_bounds(format!("task-row-{id}").leak()))
        .unwrap()
}

#[::core::prelude::v1::test]
fn horizons_today_follows_the_clock_and_only_untimed_tasks_move() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let first = add_task(&db, "Call Mum", day, None);
    let evening = add_task(&db, "Run", day, Some((17 * 60, 18 * 60)));
    let second = add_task(&db, "Email Sam", day, None);
    let morning = add_task(&db, "Lab meeting", day, Some((11 * 60, 12 * 60)));
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b.page = Page::Horizons;
        b
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(1180.), px(680.)));
    draw(cx);
    let order = |cx: &mut VisualTestContext, ids: [i64; 4]| ids.map(|id| row_bounds(cx, id).top());
    let tops = order(cx, [morning, evening, first, second]);
    assert!(tops.is_sorted(), "{tops:?}");

    // A timed task keeps its place; the others still swap.
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.reorder(second, morning, cx);
            assert!(b.error.is_some());
            b.reorder(second, first, cx);
            assert!(b.error.is_none());
        })
    });
    draw(cx);
    let tops = order(cx, [morning, evening, second, first]);
    assert!(tops.is_sorted(), "{tops:?}");
}

#[::core::prelude::v1::test]
fn horizons_keeps_add_and_backlog_in_reach() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let only = add_task(&db, "Only task", day, None);
    add_task(&db, "Left over", day - Duration::days(1), None);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b.page = Page::Horizons;
        b
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(1180.), px(680.)));
    draw(cx);
    // A short list is unchanged: Add follows the last task.
    let gap = cx.debug_bounds("inline-add-Today-0").unwrap().top() - row_bounds(cx, only).bottom();
    assert!(gap >= px(0.) && gap < px(8.), "{gap:?}");

    for n in 0..20 {
        add_task(&db, &format!("Task {n}"), day, None);
    }
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            *b.planner.items_mut() = db.load().unwrap();
            cx.notify();
        })
    });
    draw(cx);
    let list = cx.debug_bounds("lane-list-Day").unwrap();
    let add = cx.debug_bounds("inline-add-Today-0").unwrap();
    let choose = cx.debug_bounds("choose-backlog").unwrap();
    assert!(add.top() >= list.bottom());
    assert!(choose.top() >= add.bottom() && choose.bottom() <= px(680.));

    // Adding from the pinned button brings the new task into view.
    cx.simulate_click(add.center(), Modifiers::default());
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.capture
                .update(cx, |field, cx| field.set_value("Newest", w, cx));
            b.capture_item(cx);
        })
    });
    draw(cx);
    draw(cx);
    let newest = cx
        .update(|_, cx| {
            board
                .read(cx)
                .planner
                .items()
                .iter()
                .find(|i| i.title == "Newest")
                .map(|i| i.id)
        })
        .unwrap();
    let row = row_bounds(cx, newest);
    let list = cx.debug_bounds("lane-list-Day").unwrap();
    assert!(
        row.top() >= list.top() && row.bottom() <= list.bottom() + px(1.),
        "{row:?} {list:?}"
    );
}
