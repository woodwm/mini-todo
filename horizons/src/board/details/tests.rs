use super::*;

#[::core::prelude::v1::test]
fn displayed_tags_preserve_first_spelling_and_round_trip_with_one_prefix() {
    for (input, normalized, shown) in [
        (" , , ", "", ""),
        (" #, , ##", "", ""),
        (
            " Home, ,work, home,WORK, next week, ",
            "Home, work, next week",
            "#Home, #work, #next week",
        ),
        (
            "work, #Work, ##home, #, C#, next week",
            "work, home, C#, next week",
            "#work, #home, #C#, #next week",
        ),
    ] {
        assert_eq!(normalize_tags(input), normalized, "{input:?}");
        assert_eq!(display_tags(input), shown, "{input:?}");
        assert_eq!(normalize_tags(shown), normalized, "{shown:?}");
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn full_editor_autosaves_and_returns_to_original_view() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let title = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.page = Page::CalendarGrid;
        b.open(Panel::Inspect(id, None), point(px(60.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.expand_document(w, cx);
        let d = &b.editors.full.as_ref().unwrap().1;
        d.title.update(cx, |v, cx| v.set_value("New draft", w, cx));
        d.notes.update(cx, |v, cx| {
            v.set_value("Draft", w, cx);
            v.select_all(w, cx);
        });
        b.format_notes("**", "**", "bold", w, cx);
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    app.run_until_parked();
    app.executor()
        .advance_clock(std::time::Duration::from_millis(650));
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].notes, "**Draft**");
    win.update(&mut app, |b, w, cx| {
        b.toggle_source(w, cx);
        assert!(!b.editors.full.as_ref().unwrap().1.editing);
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, w, cx| {
        b.toggle_source(w, cx);
        b.editors
            .full
            .as_ref()
            .unwrap()
            .1
            .notes
            .update(cx, |v, cx| v.set_value("Final draft", w, cx));
        b.editors
            .full
            .as_ref()
            .unwrap()
            .1
            .title
            .update(cx, |field, cx| {
                field.set_value("Title before schedule", w, cx)
            });
        b.open_when(id, point(px(20.), px(20.)), w, cx);
        assert!(b.busy());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert!(matches!(b.editors.panel(), Some(Panel::When(..))));
        assert_eq!(b.item(id).title, "Title before schedule");
        b.editors.close_panel();
        b.prepare_details(w, cx);
        b.leave_document(true, w, cx);
        assert!(matches!(
            b.editors.panel(),
            Some(Panel::Inspect(_, Some(_)))
        ));
        assert_eq!(b.item(id).notes, "Final draft");
        assert_eq!(b.planner.labels().len(), 1);
        b.expand_document(w, cx);
        b.leave_document(false, w, cx);
        assert!(b.editors.full.is_none() && b.page == Page::CalendarGrid);
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    let saved = db.load().unwrap();
    assert_eq!(saved[0].title, title);
    assert_eq!(saved[0].notes, "");
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn live_shortcuts_preserve_markdown() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(55.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.expand_document(w, cx);
        let d = &b.editors.full.as_ref().unwrap().1;
        d.notes.update(cx, |v, cx| {
            v.set_value("Go **bold** [here](https://example.org)", w, cx);
            v.set_selected_range(0..2, cx);
        });
        d.title.update(cx, |v, cx| v.focus(w, cx));
    })
    .unwrap();
    let keys = |app: &mut TestAppContext, keys: &str| {
        app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        app.simulate_keystrokes(win.into(), keys);
        app.run_until_parked();
    };
    keys(&mut app, "enter");
    win.update(&mut app, |b, _, cx| {
        let d = &b.editors.full.as_ref().unwrap().1;
        assert!(d.editing);
        let f = &d.live.as_ref().unwrap().field;
        assert_eq!(f.read(cx).value().as_ref(), "Go bold here");
    })
    .unwrap();
    keys(&mut app, "cmd-b");
    win.update(&mut app, |b, _, cx| {
        let d = &b.editors.full.as_ref().unwrap().1;
        assert_eq!(
            d.notes.read(cx).value().as_ref(),
            "**Go** **bold** [here](https://example.org)"
        );
    })
    .unwrap();
    keys(&mut app, "cmd-z");
    keys(&mut app, "cmd-i");
    let check = |app: &mut TestAppContext, prefix: &str| {
        win.update(app, |b, _, cx| {
            let d = &b.editors.full.as_ref().unwrap().1;
            assert_eq!(
                d.notes.read(cx).value().as_ref(),
                format!("{prefix} **bold** [here](https://example.org)")
            );
        })
        .unwrap()
    };
    check(&mut app, "*Go*");
    keys(&mut app, "cmd-z");
    check(&mut app, "Go");
    keys(&mut app, "cmd-shift-z");
    check(&mut app, "*Go*");
    win.update(&mut app, |b, _, cx| {
        let f = &b
            .editors
            .full
            .as_ref()
            .unwrap()
            .1
            .live
            .as_ref()
            .unwrap()
            .field;
        f.update(cx, |v, cx| {
            let at = v.value().find("bold").unwrap() + 2;
            v.set_selected_range(at..at, cx);
        });
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        let f = &b
            .editors
            .full
            .as_ref()
            .unwrap()
            .1
            .live
            .as_ref()
            .unwrap()
            .field;
        assert_eq!(f.read(cx).value().as_ref(), "Go **bold** here");
    })
    .unwrap();
    keys(&mut app, "x");
    win.update(&mut app, |b, _, cx| {
        let d = &b.editors.full.as_ref().unwrap().1;
        assert_eq!(
            d.notes.read(cx).value().as_ref(),
            "*Go* **boxld** [here](https://example.org)"
        );
    })
    .unwrap();
    keys(&mut app, "cmd-z");
    check(&mut app, "*Go*");
    keys(&mut app, "escape");
    win.update(&mut app, |b, _, _| {
        assert!(!b.editors.full.as_ref().unwrap().1.editing)
    })
    .unwrap();
    keys(&mut app, "escape");
    win.update(&mut app, |b, _, _| assert!(b.editors.full.is_none()))
        .unwrap();
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn long_email_click_and_scroll_survive_editing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("long.eml");
    let mut message="Subject: Review\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>See <a href='https://example.org/'>manuscript</a> here.</p>".to_owned();
    for i in 0..700 {
        message.push_str(&format!(
            "<p>Section {i} — <strong>review</strong> the latest changes in this paragraph.</p>\r\n"
        ));
    }
    std::fs::write(&path, message).unwrap();
    let email = crate::email::read(&path).unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let mut items = db.load().unwrap();
    let id = items[0].id;
    items[0].notes = email.notes.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    let field = cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), point(px(55.), px(90.)), cx);
            b.prepare_details(w, cx);
            b.expand_document(w, cx);
            b.editors
                .full
                .as_ref()
                .unwrap()
                .1
                .live
                .as_ref()
                .unwrap()
                .field
                .clone()
        })
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| w.draw(cx).clear(cx));
        cx.run_until_parked();
    };
    draw(cx);
    let location = |needle: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let f = field.read(cx);
            let at = f.value().find(needle).unwrap() + 3;
            let bounds = f.range_to_bounds(&(at..at)).expect("target on screen");
            bounds.center()
        })
    };
    let link = location("manuscript", cx);
    cx.simulate_click(link, Modifiers::default());
    assert!(cx.has_pending_prompt(), "link at {link:?}");
    cx.simulate_prompt_answer("Cancel");
    cx.update(|_, cx| {
        field.update(cx, |v, cx| {
            v.set_scroll_offset(point(px(0.), px(-16000.)), cx)
        })
    });
    draw(cx);
    draw(cx);
    let before = cx.update(|_, cx| field.read(cx).scroll_offset());
    assert!(before.y < px(-10000.));
    cx.update(|w, cx| board.update(cx, |b, cx| b.toggle_source(w, cx)));
    draw(cx);
    cx.update(|_, cx| {
        let f = field.read(cx);
        assert!(
            f.visible_row_range()
                .unwrap()
                .contains(&(f.cursor_position().line as usize))
        );
        assert_eq!(f.scroll_offset(), before);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    let section = "Section 310";
    let here = location(section, cx);
    cx.simulate_click(here, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let d = &board.read(cx).editors.full.as_ref().unwrap().1;
        assert!(d.editing);
        assert_eq!(
            d.notes.read(cx).cursor(),
            email.notes.find(section).unwrap() + 3
        );
    });
    assert_eq!(location(section, cx), here);
    cx.simulate_keystrokes("x");
    draw(cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let d = &board.read(cx).editors.full.as_ref().unwrap().1;
        assert!(!d.editing);
        assert_eq!(field.read(cx).scroll_offset(), before);
        assert!(d.notes.read(cx).value().as_ref() == email.notes.replace(section, "Secxtion 310"));
    });
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn compact_editor_autosaves_and_guards_empty_titles() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let original = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(20.), px(80.)), cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.replace_all("Updated", w, cx));
    })
    .unwrap();
    app.run_until_parked();
    app.executor()
        .advance_clock(std::time::Duration::from_millis(650));
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].title, "Updated");
    win.update(&mut app, |b, w, cx| {
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.set_value("", w, cx));
        b.save_details(cx);
        assert!(b.editors.panel().is_some());
        assert!(b.error.is_some());
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.set_value("Finished", w, cx));
        b.save_details(cx);
        assert!(b.busy() && b.editors.panel().is_some());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert!(!b.busy() && b.editors.panel().is_none());
    })
    .unwrap();
    assert_eq!(db.load().unwrap()[0].title, "Finished");
    win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].title, original);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn task_without_board_keeps_edits_and_independent_deadline() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    let at = point(px(20.), px(40.));
    let inbox = Placement::new(Horizon::Inbox, today);
    win.update(&mut app, |b, w, cx| {
        b.add_at(inbox, at, w, cx);
        let Some(Panel::Task(task)) = b.editors.panel() else {
            panic!()
        };
        task.title.update(cx, |f, cx| f.set_value("Draft", w, cx));
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        let id = b.planner.items()[0].id;
        assert_eq!(b.item(id).project, None);
        b.open(Panel::Inspect(id, None), at, cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |f, cx| f.set_value("Final title", w, cx));
        b.edit_field(Field::Deadline(id), at, w, cx);
        assert!(b.busy());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        let Some(Panel::Field(_, input)) = b.editors.panel() else {
            panic!()
        };
        input.update(cx, |f, cx| f.set_value(today.to_string(), w, cx));
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        b.prepare_details(w, cx);
        let id = b.planner.items()[0].id;
        let title = b.active_editor().unwrap().title.clone();
        b.open_when(id, at, w, cx);
        assert!(b.editors.inspector().is_some());
        assert_eq!(title.read(cx).value().as_ref(), "Final title");
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, w, cx| {
        b.editors.close_panel();
        b.prepare_details(w, cx);
        assert!(matches!(
            b.editors.panel(),
            Some(Panel::Inspect(_, Some(_)))
        ));
        assert!(b.editors.inspector().is_none());
    })
    .unwrap();
    let saved = db.load().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].title, "Final title");
    assert_eq!(saved[0].deadline, Some(today));
    assert_eq!(saved[0].project, None);
    assert!(inbox.matches(&saved[0]));

    // A scheduling command separates text undo groups even when the
    // inspector remains open and keeps the same input entities.
    let tomorrow = today + Duration::days(1);
    win.update(&mut app, |b, w, cx| {
        b.open_when(saved[0].id, at, w, cx);
        b.plan_mut().unwrap().lane = Horizon::Today;
        b.pick_date(tomorrow, w, cx);
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .notes
            .update(cx, |f, cx| f.set_value("New note", w, cx));
        b.close_details(w, cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].notes, "New note");
    for (title, deadline, lane) in [
        ("Final title", Some(today), Horizon::Today),
        ("Final title", Some(today), Horizon::Inbox),
        ("Final title", None, Horizon::Inbox),
        ("Draft", None, Horizon::Inbox),
    ] {
        win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
        app.run_until_parked();
        let restored = &db.load().unwrap()[0];
        assert_eq!(restored.title, title);
        assert_eq!(restored.deadline, deadline);
        assert_eq!(restored.lane, lane);
        assert!(restored.notes.is_empty());
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn closing_during_autosave_keeps_latest_text_and_one_undo() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let original = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(10.), px(10.)), cx);
        b.prepare_details(w, cx);
        let title = b.active_editor().unwrap().title.clone();
        title.update(cx, |f, cx| f.set_value("In flight", w, cx));
        b.start_autosave(cx);
        title.update(cx, |f, cx| f.set_value("Latest", w, cx));
        b.save_details(cx);
        assert!(b.busy() && b.editors.panel().is_some());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert!(!b.busy() && b.editors.panel().is_none());
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].title, "Latest");
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.planner.labels().len(), 1);
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].title, original);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn deadline_can_be_typed_in_details_or_picked_from_the_calendar() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let original = items[0].deadline;
    let typed = day + Duration::days(53);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    cx.simulate_resize(size(px(1100.), px(900.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Modifiers::default());
    };
    let saved = || {
        db.load()
            .unwrap()
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .deadline
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), point(px(20.), px(90.)), cx);
            b.prepare_details(w, cx);
        })
    });
    draw(cx);
    let replace_date = |cx: &mut VisualTestContext, value: &str| {
        click(cx, "deadline-input");
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(value);
    };

    replace_date(cx, "invalid");
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let editor = b.active_editor().unwrap();
            assert!(editor.deadline.read(cx).focus_handle(cx).is_focused(w));
            assert_eq!(editor.deadline.read(cx).value().as_ref(), "invalid");
        })
    });
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|w, cx| {
        let help = board.read(cx).date_help(w, cx).unwrap();
        assert!(help.error, "{}", help.text);
    });
    assert!(cx.debug_bounds("date-error").is_some());
    assert!(cx.debug_bounds("date-invalid").is_some());
    assert!(cx.debug_bounds("property-panel").is_none());
    assert_eq!(saved(), original);

    replace_date(cx, &typed.to_string());
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(saved(), Some(typed));
    assert!(cx.debug_bounds("date-invalid").is_none());
    assert!(cx.debug_bounds("deadline-input").is_some());

    click(cx, "deadline-calendar-button");
    draw(cx);
    cx.simulate_keystrokes("shift-tab");
    draw(cx);
    cx.update(|w, cx| assert!(board.read(cx).deadline_apply.is_focused(w)));
    cx.simulate_keystrokes("tab");
    draw(cx);
    cx.update(|w, cx| {
        let Some(Panel::Field(Field::Deadline(_), field)) = board.read(cx).editors.panel() else {
            panic!("deadline calendar closed while tabbing");
        };
        assert!(field.focus_handle(cx).contains_focused(w, cx));
        assert!(!board.read(cx).deadline_apply.is_focused(w));
    });
    assert!(cx.debug_bounds("date-shortcut-Today").is_none());
    // The calendar opens on the deadline's month, so pick its neighbour.
    let other = typed + Duration::days(if typed.day() > 1 { -1 } else { 1 });
    let cell: &'static str = Box::leak(format!("pick-{other}").into_boxed_str());
    click(cx, cell);
    draw(cx);
    assert_eq!(saved(), Some(typed));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("deadline-calendar").is_none());
    assert_eq!(saved(), Some(typed));

    click(cx, "deadline-calendar-button");
    draw(cx);
    click(cx, cell);
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(saved(), Some(other));
    board.update(cx, |b, cx| {
        let editor = b.active_editor().unwrap();
        assert_eq!(editor.deadline.read(cx).value().as_ref(), other.to_string());
    });

    replace_date(cx, "");
    cx.simulate_keystrokes("backspace");
    draw(cx);
    click(cx, "apply-inline-deadline");
    draw(cx);
    assert_eq!(saved(), None);
    assert!(cx.debug_bounds("deadline-input").is_some());
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn unapplied_deadline_protects_close_and_back() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let original = items[0].deadline;
    let saved = day + Duration::days(53);
    let draft = day + Duration::days(61);
    let deadline = || {
        db.load()
            .unwrap()
            .into_iter()
            .find(|item| item.id == id)
            .unwrap()
            .deadline
    };
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let open = |w: &mut Window, b: &mut Board, cx: &mut Context<Board>, date: NaiveDate| {
        b.open(Panel::Inspect(id, None), point(px(20.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .deadline
            .update(cx, |field, cx| field.set_value(date.to_string(), w, cx));
    };

    cx.simulate_resize(size(px(1100.), px(900.)));
    cx.update(|w, cx| board.update(cx, |b, cx| open(w, b, cx, saved)));
    draw(cx);
    // Clicking outside opens the confirmation without changing the board or task.
    cx.simulate_click(point(px(5.), px(700.)), Modifiers::default());
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Keep editing");
    draw(cx);
    assert_eq!(deadline(), original);
    board.update(cx, |b, cx| {
        assert_eq!(
            b.active_editor()
                .unwrap()
                .deadline
                .read(cx)
                .value()
                .as_ref(),
            saved.to_string()
        );
    });

    let close = cx.debug_bounds("close-details").unwrap().center();
    cx.simulate_click(close, Modifiers::default());
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Apply and close");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.panel().is_none()));
    assert_eq!(deadline(), Some(saved));

    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            open(w, b, cx, draft);
            b.expand_document(w, cx);
            b.leave_document(true, w, cx);
            assert!(b.has_deadline_draft(cx));
            b.expand_document(w, cx);
            b.leave_document(false, w, cx);
        })
    });
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Discard deadline");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).editors.full.is_none()));
    assert_eq!(deadline(), Some(saved));
}

#[cfg(all(target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn flush_and_tools_return_while_the_profile_is_locked() {
    use std::time::{Duration, Instant};
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    let trace = |label: &str, action: &mut dyn FnMut()| {
        let db = db.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        // The timeout releases a blocked UI in case a synchronous read or
        // write is reintroduced. Successful runs never wait for a timer.
        let (release, unlocked) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            db.hold_connection(|| {
                tx.send(()).unwrap();
                unlocked
                    .recv_timeout(Duration::from_secs(5))
                    .expect("UI blocked on profile access");
            })
            .unwrap()
        });
        rx.recv().unwrap();
        let start = Instant::now();
        action();
        eprintln!("trace {label} {:?}", start.elapsed());
        release.send(()).unwrap();
        thread.join().unwrap();
    };
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(0.), px(0.)), cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |f, cx| f.set_value("Trace", w, cx));
        trace("document", &mut || b.save_details(cx));
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        let field = cx.new(|cx| InputState::new(w, cx).default_value("Trace"));
        b.editors.note_editor = Some((Placement::new(Horizon::Week, day).period_start(), field));
        trace("note", &mut || {
            b.flush_before(cx, |_, _, _| {});
        });
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        trace("tools", &mut || b.refresh_tools(cx))
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap()[0].title, "Trace");
    assert_eq!(
        db.load_period_notes().unwrap()[&Placement::new(Horizon::Week, day).period_start()],
        "Trace"
    );
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn closing_five_documents_releases_input_entities() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    db.seed_context_tasks(5).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app
        .add_window_view(|w, cx| Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx));
    for id in 1..=5 {
        live::PARSES.take();
        let notes = cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                b.open(Panel::Inspect(id, None), point(px(60.), px(90.)), cx);
                b.prepare_details(w, cx);
                b.expand_document(w, cx);
                let editor = &b.editors.full.as_ref().unwrap().1;
                editor.title.update(cx, |field, cx| {
                    field.set_value(format!("Edited {id}"), w, cx)
                });
                editor.notes.downgrade()
            })
        });
        cx.run_until_parked();
        cx.update(|w, cx| board.update(cx, |b, cx| b.leave_document(false, w, cx)));
        cx.run_until_parked();
        // Clear the previous frame's input listeners.
        for _ in 0..2 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        assert!(notes.upgrade().is_none(), "retained editor {id}");
        assert_eq!(live::PARSES.take(), 1, "reparsed unchanged Markdown");
        if std::env::var("BEARING_TRACE").as_deref() == Ok("memory") {
            let stats = std::process::Command::new("/bin/ps")
                .args(["-o", "rss=", "-p", &std::process::id().to_string()])
                .output()
                .unwrap();
            assert!(stats.status.success());
            eprintln!(
                "cycle={id} rss_kib={}",
                String::from_utf8_lossy(&stats.stdout).trim()
            );
        }
    }
    assert!(
        db.load()
            .unwrap()
            .iter()
            .all(|i| i.title == format!("Edited {}", i.id))
    );
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn task_property_pickers_follow_their_rows() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    seed_board_demo(&db, day).unwrap();
    let (items, projects) = db.read_snapshot(false).unwrap();
    let id = items.iter().find(|item| item.column.is_some()).unwrap().id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };

    cx.simulate_resize(size(px(1100.), px(900.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), point(px(20.), px(90.)), cx);
            b.prepare_details(w, cx);
        })
    });
    draw(cx);
    for full in [false, true] {
        if full {
            cx.update(|w, cx| board.update(cx, |b, cx| b.expand_document(w, cx)));
            draw(cx);
        }
        for key in [
            "detail-when",
            "detail-deadline",
            "detail-board",
            "document-column",
        ] {
            if key == "document-column" && !full {
                continue;
            }
            let row = cx.debug_bounds(key).unwrap();
            let trigger = if key == "detail-deadline" {
                cx.debug_bounds("deadline-calendar-button")
                    .unwrap()
                    .center()
            } else {
                // Click the label to verify the picker still aligns with the value.
                point(row.left() + px(12.), row.center().y)
            };
            cx.simulate_click(trigger, Modifiers::default());
            draw(cx);
            for (width, height) in [
                (1100., 900.),
                (980., 900.),
                (if full { 900. } else { 480. }, 440.),
            ] {
                cx.simulate_resize(size(px(width), px(height)));
                draw(cx);
                let row = cx.debug_bounds(key).unwrap();
                let panel = cx.debug_bounds("property-panel").unwrap();
                if panel.top() >= row.bottom() {
                    assert!((panel.top() - row.bottom() - px(4.)).abs() <= px(1.));
                } else {
                    // The Windows title bar can leave too little room below the row.
                    assert!(px(height) - row.bottom() - px(14.) < px(72.));
                    assert!(
                        (row.top() - panel.bottom() - px(4.)).abs() <= px(1.),
                        "{key}: {panel:?} {row:?}"
                    );
                }
                assert!(panel.bottom() <= px(height), "{key}: {panel:?}");
                assert!(
                    (panel.right() - row.right()).abs() <= px(1.),
                    "{key}: {panel:?} {row:?}"
                );
            }
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(cx.debug_bounds("property-panel").is_none());
            cx.simulate_resize(size(px(1100.), px(900.)));
            draw(cx);
        }
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn closing_inspector_cancels_picker_and_flushes_only_text() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(dir.path(), true, today).unwrap();
    let items = db.load().unwrap();
    let task = items
        .iter()
        .find(|i| !i.done && i.lane == Horizon::Inbox)
        .unwrap();
    let (id, deadline, old) = (task.id, task.deadline, task.title.clone());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.page = Page::Inbox;
        b.selection.page = Some(Page::Inbox);
        let at = point(px(20.), px(80.));
        b.open(Panel::Inspect(id, None), at, cx);
        b.prepare_details(w, cx);
        let title = b.active_editor().unwrap().title.clone();
        b.edit_field(Field::Deadline(id), at, w, cx);
        let Some(Panel::Field(_, date)) = b.editors.panel() else {
            panic!()
        };
        date.update(cx, |f, cx| f.set_value(today.to_string(), w, cx));
        title.update(cx, |f, cx| f.set_value("Saved text", w, cx));
        b.close_details(w, cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(b.editors.inspector().is_none() && b.editors.panel().is_none());
        assert_eq!(b.item(id).deadline, deadline);
        assert_eq!(b.item(id).title, "Saved text");
        assert_eq!(b.selection.ids, vec![id]);
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(
        db.load()
            .unwrap()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .title,
        old
    );
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn inspector_discard_keeps_saved_title_and_delete_reveals_neighbor() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    let (first, next) = win
        .update(&mut app, |b, w, cx| {
            b.page = Page::Inbox;
            b.selection.page = Some(Page::Inbox);
            let ids = b.list_ids();
            b.open(Panel::Inspect(ids[0], None), point(px(20.), px(80.)), cx);
            b.prepare_details(w, cx);
            b.active_editor()
                .unwrap()
                .title
                .update(cx, |f, cx| f.set_value("Saved title", w, cx));
            b.start_autosave(cx);
            (ids[0], ids[1])
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |f, cx| f.set_value("", w, cx));
        b.close_details(w, cx);
        assert!(b.error.is_some());
        assert!(b.editors.panel().is_some());
        b.dismiss_details(cx);
        assert_eq!(b.item(first).title, "Saved title");
        assert_eq!(b.planner.labels().len(), 1);
        b.write(Change::Delete(first), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert_eq!(b.selection.ids, vec![next]);
        assert!(!b.list_ids().contains(&first));
    })
    .unwrap();
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn task_detail_icons_edit_tags_and_open_the_subtask_form() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let mut items = db.load().unwrap();
    let item = items.iter_mut().find(|i| i.progress.1 == 0).unwrap();
    item.tags = "research, draft".into();
    let id = item.id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    for (full, key, width) in [(false, "enter", 560.), (true, "space", 1180.)] {
        cx.simulate_resize(size(px(width), px(850.)));
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                b.open(Panel::Inspect(id, None), point(px(30.), px(50.)), cx);
                b.prepare_details(w, cx);
                b.focus.focus(w, cx);
            })
        });
        draw(cx);
        let expand = cx.debug_bounds("expand-document").unwrap();
        let more = cx.debug_bounds("detail-actions").unwrap();
        let close = cx.debug_bounds("close-details").unwrap();
        assert_eq!(expand.size, size(px(28.), px(28.)));
        assert_eq!(expand.size, more.size);
        assert_eq!(expand.size, close.size);
        assert_eq!(more.center().y, expand.center().y);
        assert_eq!(close.center().y, expand.center().y);
        assert_eq!(more.left() - expand.right(), px(4.));
        assert_eq!(close.left() - more.right(), px(4.));
        if full {
            cx.simulate_click(expand.center(), Modifiers::default());
            draw(cx);
            cx.update(|_, cx| {
                assert!(matches!(board.read(cx).editors.full, Some((task, _)) if task == id));
            });
        }
        let tag = cx.debug_bounds("tag-editor-button").unwrap();
        let subtask = cx.debug_bounds("add-child-button").unwrap();
        assert_eq!(tag.size, size(px(28.), px(28.)));
        assert_eq!(subtask.size, tag.size);
        if !full {
            assert_eq!(tag.top(), subtask.top());
            assert_eq!(subtask.left() - tag.right(), px(4.));
        }
        // Opening details focuses a control in them; count back from the board.
        cx.update(|w, cx| board.update(cx, |b, cx| b.focus.focus(w, cx)));
        // The tag icon precedes the subtask icon in the keyboard order.
        for _ in 0..2 {
            cx.update(|w, cx| w.focus_prev(cx));
            draw(cx);
        }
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
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                let d = b.active_editor().unwrap();
                assert!(d.editing_tags);
                assert!(d.tags.read(cx).focus_handle(cx).is_focused(w));
                assert_eq!(d.tags.read(cx).value().as_ref(), "#research, #draft");
            })
        });

        let subtask = cx.debug_bounds("add-child-button").unwrap();
        cx.simulate_click(subtask.center(), Modifiers::default());
        draw(cx);
        cx.update(|_, cx| {
            let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
                panic!("subtask editor did not open");
            };
            assert_eq!(task.parent, Some(id));
        });
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_task_footer_stays_visible_and_children_survive_pending_edits() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let items = db.load().unwrap();
    let id = items
        .iter()
        .find(|i| i.title == "Write introduction")
        .unwrap()
        .id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), Point::default(), cx);
            b.prepare_details(w, cx);
        })
    });
    draw(cx);

    let body = cx.debug_bounds("details-body").unwrap();
    let panel = cx.debug_bounds("details-panel").unwrap();
    let tag = cx.debug_bounds("tag-editor-button").unwrap();
    let add = cx.debug_bounds("add-child-button").unwrap();
    assert!(body.bottom() <= add.top());
    assert!(add.bottom() <= panel.bottom());
    assert_eq!(tag.top(), add.top());

    cx.simulate_click(tag.center(), Modifiers::default());
    draw(cx);
    let children = cx.debug_bounds("details-subtasks").unwrap();
    assert!(children.top() >= body.top() && children.bottom() <= body.bottom());
    assert_eq!(cx.debug_bounds("add-child-button").unwrap(), add);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let editor = b.active_editor().unwrap();
            assert!(editor.editing_tags && editor.tags.read(cx).focus_handle(cx).is_focused(w));
            editor.title.update(cx, |field, cx| {
                field.set_value("Introduction in progress", w, cx);
            });
        })
    });
    draw(cx);
    board.update(cx, |b, cx| assert!(b.details_changed(cx)));
    assert_eq!(cx.debug_bounds("details-subtasks").unwrap(), children);
    assert_eq!(cx.debug_bounds("add-child-button").unwrap(), add);

    cx.simulate_click(add.center(), Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        assert!(matches!(board.read(cx).editors.panel(), Some(Panel::Task(task)) if task.parent == Some(id)));
    });
    assert_eq!(
        db.load()
            .unwrap()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .title,
        "Introduction in progress"
    );
}

#[cfg(all(debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn compact_deadline_draft_survives_subtask_creation_and_link_navigation() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let items = db.load().unwrap();
    let parent = items
        .iter()
        .find(|i| i.title == "Write introduction")
        .unwrap();
    let (id, original) = (parent.id, parent.deadline);
    let child = items.iter().find(|i| i.parent == Some(id)).unwrap().id;
    let due = today + Duration::days(43);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    cx.simulate_resize(size(px(1180.), px(900.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |cx: &mut VisualTestContext, selector| {
        let at = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    let check_pending = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let b = board.read(cx);
            let (open, editor) = b.inline_deadline_editor().unwrap();
            assert_eq!(open, id);
            assert_eq!(editor.deadline.read(cx).value().as_ref(), due.to_string());
            assert_eq!(b.item(id).deadline, original);
        })
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), Point::default(), cx);
            b.prepare_details(w, cx);
            b.active_editor()
                .unwrap()
                .deadline
                .update(cx, |field, cx| field.set_value(due.to_string(), w, cx));
        });
    });
    draw(cx);

    click(cx, "add-child-button");
    cx.simulate_keystrokes("escape");
    draw(cx);
    check_pending(cx);

    click(cx, "add-child-button");
    cx.update(|w, cx| {
        let Some(Panel::Task(task)) = board.read(cx).editors.panel() else {
            panic!("expected the subtask form");
        };
        assert_eq!(task.parent, Some(id));
        assert!(task.title.read(cx).focus_handle(cx).is_focused(w));
    });
    cx.simulate_input("Follow up on the draft");
    cx.simulate_keystrokes("shift-tab enter");
    draw(cx);
    check_pending(cx);
    assert!(
        db.load()
            .unwrap()
            .iter()
            .any(|item| { item.parent == Some(id) && item.title == "Follow up on the draft" })
    );

    let child_row: &'static str = format!("inspect-child-{child}").leak();
    click(cx, child_row);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Keep editing");
    draw(cx);
    check_pending(cx);

    click(cx, child_row);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Apply and continue");
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(matches!(b.editors.panel(), Some(Panel::Inspect(open, _)) if *open == child));
        assert_eq!(b.item(id).deadline, Some(due));
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn compact_title_actions_toggle_state_and_delete_after_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let items = db.load().unwrap();
    let id = items
        .iter()
        .find(|i| i.lane == Horizon::Inbox && !i.done && !i.priority)
        .unwrap()
        .id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |cx: &mut VisualTestContext, selector| {
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Modifiers::default());
        draw(cx);
    };
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), Point::default(), cx);
            b.prepare_details(w, cx);
        })
    });
    draw(cx);

    let press_enter = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("enter");
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse("enter").unwrap(),
                }),
                cx,
            );
        });
        draw(cx);
    };

    click(cx, "details-priority");
    click(cx, "details-completion");
    board.update(cx, |b, _| {
        assert!(b.item(id).priority);
        assert!(b.item(id).done);
        assert!(matches!(b.editors.panel(), Some(Panel::Inspect(open, _)) if *open == id));
    });
    click(cx, "details-completion");
    board.update(cx, |b, _| assert!(!b.item(id).done));

    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.active_editor().unwrap().deadline.update(cx, |field, cx| {
                field.set_value("tomorrow", w, cx);
            });
        })
    });
    draw(cx);

    click(cx, "detail-actions");
    let menu = cx.debug_bounds("property-panel").unwrap();
    let trigger = cx.debug_bounds("detail-actions").unwrap();
    assert!(menu.top() >= trigger.bottom());
    board.update(cx, |b, _| {
        assert!(matches!(b.editors.panel(), Some(Panel::InspectMenu(open, _)) if *open == id));
        assert!(b.planner.item(id).is_some());
    });
    click(cx, "details-delete-menu-item");
    assert!(cx.debug_bounds("confirm-delete-task").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    board.update(cx, |b, cx| {
        assert!(matches!(b.editors.panel(), Some(Panel::Inspect(open, _)) if *open == id));
        assert_eq!(
            b.active_editor()
                .unwrap()
                .deadline
                .read(cx)
                .value()
                .as_ref(),
            "tomorrow",
        );
    });

    click(cx, "detail-actions");
    cx.update(|w, cx| {
        let Some(Panel::InspectMenu(_, focus)) = board.read(cx).editors.panel() else {
            panic!("expected the task actions menu");
        };
        assert!(focus.is_focused(w));
    });
    press_enter(cx);
    assert!(cx.debug_bounds("confirm-delete-task").is_some());
    cx.simulate_keystrokes("tab");
    draw(cx);
    cx.update(|w, cx| {
        let focus = board.read(cx).editors.confirmation.as_ref().unwrap();
        assert!(focus.submit.is_focused(w));
    });
    press_enter(cx);
    board.update(cx, |b, _| {
        assert!(b.planner.items().iter().all(|item| item.id != id));
        assert!(b.editors.inspector().is_none() && b.editors.panel().is_none());
    });
    assert!(db.load().unwrap().iter().all(|item| item.id != id));
}
