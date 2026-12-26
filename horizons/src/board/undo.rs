use super::*;
use crate::domain::{Step, workflow};

#[::core::prelude::v1::test]
fn history_tracks_successful_saves_and_generated_ids() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let mut step = |action: &dyn Fn(&mut Board, &mut Context<Board>)| {
        window
            .update(&mut app, |board, _, cx| {
                assert!(!board.busy());
                action(board, cx);
            })
            .unwrap();
        app.run_until_parked();
    };
    let schedule = Schedule {
        repeat: Repeat::Weekly,
        block: Some((540, 600)),
        extra_days: 0,
        anchor: None,
    };
    step(&|b, cx| {
        b.create_task(
            "Review".into(),
            Placement::new(Horizon::Today, day),
            None,
            schedule,
            cx,
        )
    });
    step(&|b, cx| {
        assert_eq!(b.planner.labels().len(), 1);
        b.write(Change::Complete(b.planner.items()[0].id, true), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.planner.items().len(), 2);
        assert_eq!(b.planner.labels().len(), 2);
        // Invalid board assignment must not replace the undo for completion.
        b.write(
            Change::Assign(b.planner.items()[0].id, Some((-1, None))),
            cx,
        );
    });
    step(&|b, cx| {
        assert!(b.error.is_some());
        assert_eq!(b.planner.labels().len(), 2);
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.planner.items().len(), 1);
        assert!(!b.planner.items()[0].done);
        b.write(
            b.planner.items()[0].move_to(Placement::new(Horizon::Inbox, day)),
            cx,
        );
    });
    step(&|b, cx| {
        assert_eq!(b.planner.items()[0].schedule, Schedule::default());
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.planner.items()[0].schedule, schedule);
        assert_eq!(b.planner.items()[0].period, Some(day));
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert!(b.planner.items().is_empty() && !b.planner.can_undo());
        let board = Project {
            id: 10,
            name: "Work".into(),
            style: 0,
            columns: workflow(0),
            favourite: false,
            archived: false,
            template: None,
        };
        let card = Step {
            title: "Card".into(),
            lane: Horizon::Inbox,
            column: board.columns[0].id,
            parent: None,
        };
        b.write(Change::Start(board, vec![card], day), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.planner.projects().len(), 1);
        assert_eq!(b.planner.items().len(), 1);
        b.undo_last(cx);
    });
    step(&|b, _| {
        assert!(
            b.planner.projects().is_empty()
                && b.planner.items().is_empty()
                && !b.planner.can_undo()
        );
    });
    app.quit();
}

#[core::prelude::v1::test]
fn undo_reopen_preserves_history_without_firing_a_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win =
        app.add_window(|w, cx| Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx));
    let id = db.load().unwrap()[0].id;
    db.commit(Change::Complete(id, true)).unwrap();
    for previous in [Some(day - Duration::days(1)), None] {
        db.seed_completed_repeat(id, day, previous).unwrap();
        let before = db.load().unwrap();
        let count = before.len();
        win.update(&mut app, |b, _, cx| {
            *b.planner.items_mut() = before;
            b.write(Change::Complete(id, false), cx);
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, _, cx| {
            assert!(!b.item(id).done);
            b.undo_last(cx)
        })
        .unwrap();
        app.run_until_parked();
        let after = db.load().unwrap();
        assert_eq!(after.len(), count);
        assert!(after[0].done);
        assert_eq!(after[0].completed_on, previous);
    }
}

#[core::prelude::v1::test]
fn picker_previews_cancels_and_confirms_a_range() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let place = Placement::new(Horizon::Week, day).period_start();
    board.update(cx, |b, _| {
        for change in [
            Change::Priority(id, true),
            Change::PeriodNote(place, String::new(), "Planning".into()),
            Change::Complete(id, true),
        ] {
            let op = PreparedCommand::new(change, day);
            let note = match op.change() {
                Change::PeriodNote(key, _, text) => Some((*key, text.clone())),
                _ => None,
            };
            b.planner
                .saved(b.db.execute(op).unwrap(), note, Local::now().naive_local());
        }
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let button = cx.debug_bounds("undo-history").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("down");
    draw(cx);
    cx.update(|_, cx| {
        assert!(matches!(
            board.read(cx).editors.panel(),
            Some(Panel::UndoHistory(2))
        ))
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        assert!(board.read(cx).editors.panel().is_none() && board.read(cx).item(id).done)
    });
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    let menu = cx.debug_bounds("property-panel").unwrap();
    assert!(menu.top() > cx.debug_bounds("undo-history").unwrap().bottom());
    assert!(menu.bottom() <= px(440.));
    let second = cx.debug_bounds("undo-row-1").unwrap().center();
    cx.simulate_click(second, Modifiers::default());
    draw(cx);
    let confirm = cx.debug_bounds("confirm-history").unwrap();
    assert!(confirm.bottom() <= px(440.) && confirm.right() <= px(480.));
    cx.simulate_click(confirm.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel().is_none() && b.item(id).priority && !b.item(id).done);
        assert_eq!(b.planner.labels().len(), 1);
        assert!(b.planner.note(&place).is_none());
        assert!(b.db.load_period_notes().unwrap().is_empty());
    });
}

#[core::prelude::v1::test]
fn times_stay_inside_a_narrow_panel_beside_long_titles() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    board.update(cx, |b, _| {
        let long = Change::Create {
            title: "A very long title that cannot fit ".repeat(8),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            schedule: Schedule::default(),
            project: None,
        };
        // The second change is from today and the first from the day before.
        for (change, date) in [(long.clone(), day - Duration::days(1)), (long, day)] {
            let op = PreparedCommand::new(change, day);
            let at = date.and_hms_opt(14, 32, 0).unwrap();
            b.planner.saved(b.db.execute(op).unwrap(), None, at);
        }
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let button = cx.debug_bounds("undo-history").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    let panel = cx.debug_bounds("property-panel").unwrap();
    assert!(panel.left() >= px(0.) && panel.right() <= px(480.));
    let rows = ["undo-row-0", "undo-row-1"].map(|id| cx.debug_bounds(id).unwrap());
    let times = ["undo-time-0", "undo-time-1"].map(|id| cx.debug_bounds(id).unwrap());
    for (row, time) in rows.into_iter().zip(times) {
        assert!(time.size.width > px(0.) && time.size.height > px(0.));
        assert!(time.left() > row.left() && time.right() <= row.right());
        assert!(row.right() <= panel.right());
    }
    // Times share a right edge, and the dated one is wider.
    assert_eq!(times[0].right(), times[1].right());
    assert!(times[1].size.width > times[0].size.width);
}
