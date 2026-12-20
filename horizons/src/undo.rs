use super::*;
use crate::domain::{Step, workflow};

#[::core::prelude::v1::test]
fn history_tracks_successful_saves_and_generated_ids() {
    let mut app = TestAppContext::single();
    let root = std::env::temp_dir().join(format!("undo-test-{}", mini_todo_core::ids::new_id()));
    let day = today_date();
    let db = Arc::new(store::open(&root, false, day).unwrap());
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let mut step = |action: &dyn Fn(&mut Board, &mut Context<Board>)| {
        window
            .update(&mut app, |board, _, cx| {
                assert!(!board.busy);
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
        assert_eq!(b.commands.labels().len(), 1);
        b.write(Change::Complete(b.items[0].id, true), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items.len(), 2);
        assert_eq!(b.commands.labels().len(), 2);
        // Invalid board assignment must not replace the undo for completion.
        b.write(Change::Assign(b.items[0].id, Some((-1, None))), cx);
    });
    step(&|b, cx| {
        assert!(b.error.is_some());
        assert_eq!(b.commands.labels().len(), 2);
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items.len(), 1);
        assert!(!b.items[0].done);
        b.write(b.items[0].move_to(Placement::new(Horizon::Inbox, day)), cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items[0].schedule, Schedule::default());
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert_eq!(b.items[0].schedule, schedule);
        assert_eq!(b.items[0].period, Some(day));
        b.undo_last(cx);
    });
    step(&|b, cx| {
        assert!(b.items.is_empty() && !b.commands.can_undo());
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
        assert_eq!(b.projects.len(), 1);
        assert_eq!(b.items.len(), 1);
        b.undo_last(cx);
    });
    step(&|b, _| {
        assert!(b.projects.is_empty() && b.items.is_empty() && !b.commands.can_undo());
    });
    app.quit();
    std::fs::remove_dir_all(root).unwrap();
}

#[core::prelude::v1::test]
fn undo_reopen_preserves_history_without_firing_a_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app
        .add_window(|w, cx| Board::new(db.clone(), store::load(&db).unwrap(), vec![], true, w, cx));
    let id = store::load(&db).unwrap()[0].id;
    store::commit(&db, Change::Complete(id, true)).unwrap();
    for previous in [Some(day - Duration::days(1)), None] {
        db.with_connection(|c| {
            c.execute("DELETE FROM completion_days WHERE task=?1", [id])?;
            if let Some(date) = previous {
                c.execute(
                    "INSERT INTO completion_days VALUES(?1,?2)",
                    (id, date.to_string()),
                )?;
            }
            c.execute(
                "UPDATE placements SET lane=0,period=?1,cadence=1 WHERE item=?2",
                (day.to_string(), id),
            )?;
            Ok(())
        })
        .unwrap();
        let before = store::load(&db).unwrap();
        let count = before.len();
        win.update(&mut app, |b, _, cx| {
            b.items = before;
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
        let after = store::load(&db).unwrap();
        assert_eq!(after.len(), count);
        assert!(after[0].done);
        assert_eq!(after[0].completed_on, previous);
    }
}

#[core::prelude::v1::test]
fn picker_previews_cancels_and_confirms_a_range() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let place = Placement::new(Horizon::Week, day).period_start();
    board.update(cx, |b, cx| {
        for change in [
            Change::Priority(id, true),
            Change::PeriodNote(place, String::new(), "Planning".into()),
            Change::Complete(id, true),
        ] {
            let op = PreparedCommand::new(change, &b.items, &b.projects, day);
            if matches!(op.change(), Change::PeriodNote(..)) {
                assert!(b.commit_note(op, cx));
            } else {
                b.commands
                    .apply(op.execute(&b.db).unwrap(), &mut b.items, &mut b.projects);
            }
        }
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let button = cx.debug_bounds("undo-history").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("down");
    draw(cx);
    cx.update(|_, cx| assert!(matches!(board.read(cx).panel, Some(Panel::UndoHistory(2)))));
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).panel.is_none() && board.read(cx).item(id).done));
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    let second = cx.debug_bounds("undo-row-1").unwrap().center();
    cx.simulate_click(second, Modifiers::default());
    draw(cx);
    let confirm = cx.debug_bounds("confirm-history").unwrap();
    assert!(confirm.bottom() <= px(440.) && confirm.right() <= px(480.));
    cx.simulate_click(confirm.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.panel.is_none() && b.item(id).priority && !b.item(id).done);
        assert_eq!(b.commands.labels().len(), 1);
        assert!(!b.period_notes.contains_key(&place));
        assert!(store::load_period_notes(&b.db).unwrap().is_empty());
    });
}
