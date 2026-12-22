use super::*;

#[::core::prelude::v1::test]
fn priority_and_order_persist_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let ids = items
        .iter()
        .filter(|i| i.lane == Horizon::Today && !i.done)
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
                .items
                .iter()
                .find(|i| !i.done && i.lane != Horizon::Today)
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
    let toggle = cx.debug_bounds("toggle-priority").unwrap().center();
    cx.simulate_click(toggle, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("toggle-priority").is_some());
    assert!(cx.debug_bounds("task-priority").is_some());
    let rows = db.load().unwrap();
    let first = rows.iter().find(|i| ids.contains(&i.id)).unwrap();
    assert_eq!(first.id, ids[1]);
    assert!(first.priority);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("toggle-priority").is_none());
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
    // A past deadline puts the scheduled task in Plan & review.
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
        b.page = Page::Review;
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
        assert!(b.editors.panel.is_none());
        assert_eq!(b.item(id).period, Some(today));
        assert_eq!(b.item(id).schedule, original);
        assert!(!b.commands.can_undo());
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
        assert_eq!(b.commands.labels().len(), 1);
        b.prepare_details(w, cx);
        assert!(matches!(b.editors.panel,Some(Panel::Inspect(task,Some(_))) if task==id));
        b.open_when(id, at, w, cx);
        b.pick_date(today, w, cx);
        assert_eq!(
            b.plan_mut().unwrap().read(cx).unwrap().1.block,
            Some((555, 645))
        );
        b.cancel_plan(w, cx);
        b.prepare_details(w, cx);
        b.editors.panel = None;
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert_eq!(b.item(id).title, title);
        assert_eq!(b.item(id).period, Some(today));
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
            assert!(!b.commands.can_undo());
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
        assert!(matches!(b.editors.panel,Some(Panel::Inspect(task,_)) if task==id));
        b.editors.panel = None;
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
