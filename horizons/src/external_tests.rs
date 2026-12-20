use super::*;
use crate::external::demo;

fn writes(db: &Database) -> i64 {
    db.with_connection(|c| c.query_row("SELECT total_changes()", [], |r| r.get(0)))
        .unwrap()
}

fn refresh(b: &mut Board, day: NaiveDate) {
    let snapshot = demo(day);
    b.external.visible = true;
    b.external.selected = vec![snapshot.sources[0].id.clone()];
    let old = b.external.begin(day.pred_opt().unwrap());
    let current = b.external.begin(day);
    b.external.apply(current, Ok(snapshot));
    assert!(!b.external.events(day).is_empty());
    b.external.apply(old, Err("stale response".into()));
    assert!(!b.external.events(day).is_empty());
}

#[::core::prelude::v1::test]
fn refresh_preserves_schedule_draft_and_month_end_undo() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2028-01-31".parse().unwrap();
    let place = Placement::new(Horizon::Today, day);
    let db = Arc::new(store::open(root.path(), false, day).unwrap());
    let create = |title: &str, schedule| {
        store::commit(
            &db,
            Change::Create {
                title: title.into(),
                place,
                parent: None,
                schedule,
                project: None,
            },
        )
        .unwrap()
        .created
        .unwrap()
    };
    let id = create(
        "Busy",
        Schedule {
            block: Some((540, 600)),
            repeat: Repeat::Monthly,
            ..Default::default()
        },
    );
    create(
        "Trip",
        Schedule {
            extra_days: 3,
            ..Default::default()
        },
    );
    store::commit(
        &db,
        Change::Details(id, "Busy".into(), "Keep me".into(), "research".into()),
    )
    .unwrap();
    store::commit(&db, Change::Deadline(id, day.succ_opt())).unwrap();
    let before = format!("{:?}", store::load(&db).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| {
        let mut b = Board::new(db.clone(), store::load(&db).unwrap(), vec![], true, w, cx);
        b.page = Page::Hours;
        b.selected = day;
        b
    });
    let mut step = |f: &dyn Fn(&mut Board, &mut Window, &mut Context<Board>)| {
        win.update(&mut app, |b, w, cx| {
            assert!(!b.busy);
            f(b, w, cx);
            cx.notify();
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    };

    // Replay the identical task operations on the same IDs, first as a control.
    for enabled in [false, true] {
        step(&|b, w, cx| {
            b.open_when(id, point(px(30.), px(40.)), w, cx);
            b.plan_mut()
                .unwrap()
                .date
                .update(cx, |input, cx| input.set_value("2028-02-02", w, cx));
        });
        let count = writes(&db);
        if enabled {
            step(&|b, _, _| refresh(b, day));
            step(&|b, _, _| {
                let ticket = b.external.begin(day);
                b.external.apply(ticket, Err("unavailable".into()));
            });
            step(&|b, _, _| refresh(b, day));
        }
        step(&|b, w, cx| {
            assert_eq!(
                b.plan_mut().unwrap().date.read(cx).value().as_ref(),
                "2028-02-02"
            );
            assert_eq!(b.commands.labels().len(), 0);
            assert_eq!(format!("{:?}", b.items), before);
            b.cancel_plan(w, cx);
        });
        assert_eq!(writes(&db), count);
        step(&|b, _, cx| b.write(Change::Complete(id, true), cx));
        let count = writes(&db);
        if enabled {
            step(&|b, _, _| refresh(b, day));
            step(&|b, _, _| {
                let ticket = b.external.begin(day);
                b.external.disconnect();
                b.external.apply(ticket, Ok(demo(day)));
                assert!(b.external.events(day).is_empty());
            });
        }
        assert_eq!(writes(&db), count);
        step(&|b, _, cx| {
            assert_eq!(b.commands.labels().len(), 1);
            assert_eq!(b.items.len(), 3);
            assert!(b.item(id).done);
            let next = b
                .items
                .iter()
                .find(|i| i.id != id && i.schedule.repeat == Repeat::Monthly)
                .unwrap();
            assert_eq!(next.period, Some("2028-02-29".parse().unwrap()));
            assert_eq!(next.schedule.anchor, Some(31));
            assert_eq!(next.schedule.block, Some((540, 600)));
            assert_eq!(next.notes, "Keep me");
            assert_eq!(next.tags, "research");
            assert_eq!(next.deadline, None);
            b.undo_last(cx);
        });
        step(&|b, _, _| {
            assert!(!b.commands.can_undo());
            assert_eq!(format!("{:?}", b.items), before);
        });
        assert_eq!(format!("{:?}", store::load(&db).unwrap()), before);
    }
    app.quit();
    drop(app);
    drop(db);
    let reopened = store::open(root.path(), false, day).unwrap();
    assert_eq!(format!("{:?}", store::load(&reopened).unwrap()), before);
}

#[cfg(debug_assertions)]
#[::core::prelude::v1::test]
fn demo_calendars_require_selection_and_disconnect_clears_session() {
    let root = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Arc::new(store::open(root.path(), false, day).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), store::load(&db).unwrap(), vec![], true, w, cx);
        b.page = Page::Hours;
        b.selected = day;
        b
    });
    let before = writes(&db);
    let click = |cx: &mut VisualTestContext, name: &'static str| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} missing"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(480.), px(540.)));
    click(cx, "calendar-manage");
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Settings));
    click(cx, "calendar-connect");
    cx.update(|_, cx| assert!(board.read(cx).external.events(day).is_empty()));
    click(cx, "calendar-source-1");
    cx.update(|w, cx| {
        let c = &board.read(cx).external;
        assert_eq!(c.selected, ["sample-work"]);
        assert!(c.events(day).is_empty());
        board.update(cx, |b, cx| b.navigate_to(Page::Hours, w, cx));
    });
    click(cx, "calendar-options");
    click(cx, "calendar-visibility-0");
    cx.update(|_, cx| {
        let c = &board.read(cx).external;
        assert_eq!(c.selected, ["sample-work"]);
        assert!(c.events(day).is_empty());
    });
    click(cx, "calendar-visibility-0");
    click(cx, "calendar-options");
    cx.update(|_, cx| assert_eq!(board.read(cx).external.events(day).len(), 4));
    click(cx, "calendar-all-day");
    click(cx, "calendar-event-list");
    cx.update(|_, cx| assert!(board.read(cx).external.list_open));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(!board.read(cx).external.list_open));
    click(cx, "calendar-hide");
    cx.update(|_, cx| assert!(board.read(cx).external.sources().is_empty()));
    click(cx, "calendar-show");
    cx.update(|_, cx| assert_eq!(board.read(cx).external.events(day).len(), 4));
    click(cx, "calendar-hide");
    click(cx, "calendar-manage");
    click(cx, "calendar-disconnect");
    cx.update(|_, cx| assert!(board.read(cx).external.selected.is_empty()));
    assert_eq!(writes(&db), before);
}
