use super::*;
use serde_json::Value;

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
}

/// Presses and releases a key, as a focused button needs.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap().clone();
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    settle(cx);
}

fn tree(cx: &mut VisualTestContext) -> Value {
    let json = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
    serde_json::from_str(&json).unwrap()
}

/// The focused node, which must be a named one.
fn focused(cx: &mut VisualTestContext) -> Value {
    let tree = tree(cx);
    let id = tree["gpui_focus"].as_str().expect("focus has no node");
    tree["nodes"][id]["aria"].clone()
}

fn label(cx: &mut VisualTestContext) -> String {
    focused(cx)["label"].as_str().unwrap_or("").to_owned()
}

/// Whether the focused node is in the node with this label.
fn focus_within(cx: &mut VisualTestContext, name: &str) -> bool {
    let tree = tree(cx);
    let nodes = tree["nodes"].as_object().unwrap();
    let mut at = tree["gpui_focus"].as_str().map(str::to_owned);
    while let Some(id) = at {
        if nodes[&id]["aria"]["label"] == name {
            return true;
        }
        at = nodes
            .iter()
            .find(|(_, n)| {
                n["children"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|c| c == id.as_str()))
            })
            .map(|(k, _)| k.clone());
    }
    false
}

fn backlog<'a>(
    root: &std::path::Path,
    app: &'a mut TestAppContext,
) -> (Workspace, Entity<Board>, &'a mut VisualTestContext) {
    let db = Workspace::open(root, true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    app.update(gpui_kit::init);
    let data = db.clone();
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(data, items, projects, true, w, cx);
        b.guide = false;
        b.page = Page::Inbox;
        b
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    (db, board, cx)
}

fn titles(board: &Entity<Board>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let b = board.read(cx);
        b.list_ids()
            .into_iter()
            .map(|id| b.item(id).title.clone())
            .collect()
    })
}

#[::core::prelude::v1::test]
fn a_menu_and_details_take_focus_keep_it_and_give_it_back() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, board, cx) = backlog(root.path(), &mut app);
    let rows = titles(&board, cx);
    press(cx, "down");
    assert_eq!(label(cx), rows[0]);
    assert_eq!(focused(cx)["selected"], true);
    press(cx, "down");
    press(cx, "up");
    assert_eq!(label(cx), rows[0]);

    press(cx, "m");
    let menu = format!("Actions for “{}”", rows[0]);
    let first = label(cx);
    assert!(focus_within(cx, &menu), "{first}");
    press(cx, "shift-tab");
    assert_eq!(label(cx), "Delete…");
    press(cx, "tab");
    assert_eq!(label(cx), first);
    press(cx, "up");
    assert_eq!(label(cx), "Delete…");
    press(cx, "down");
    assert_eq!(label(cx), first);
    press(cx, "escape");
    assert_eq!(label(cx), rows[0]);

    press(cx, "enter");
    let details = format!("Details of “{}”", rows[0]);
    for _ in 0..12 {
        assert!(focus_within(cx, &details), "{}", label(cx));
        press(cx, "tab");
    }
    press(cx, "shift-tab");
    assert!(focus_within(cx, &details));
    press(cx, "escape");
    assert_eq!(label(cx), rows[0]);
}

#[::core::prelude::v1::test]
fn space_completes_once_and_focus_goes_to_the_next_task() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (db, board, cx) = backlog(root.path(), &mut app);
    let done = |db: &Workspace| db.load().unwrap().iter().filter(|i| i.done).count();
    let before = done(&db);
    let rows = titles(&board, cx);
    press(cx, "down");
    press(cx, "space");
    assert_eq!(done(&db), before + 1);
    assert_eq!(label(cx), rows[1]);
    assert_eq!(focused(cx)["selected"], true);
}

#[::core::prelude::v1::test]
fn deleting_a_task_focuses_the_next_one() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, board, cx) = backlog(root.path(), &mut app);
    let rows = titles(&board, cx);
    press(cx, "down");
    press(cx, "m");
    press(cx, "up");
    press(cx, "enter");
    assert_eq!(label(cx), "Cancel");
    assert!(focus_within(cx, &format!("Delete “{}”?", rows[0])));
    press(cx, "tab");
    press(cx, "enter");
    assert_eq!(titles(&board, cx)[0], rows[1]);
    assert_eq!(label(cx), rows[1]);
}

#[::core::prelude::v1::test]
fn moving_a_column_returns_to_its_options_button() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    let column = projects[0].columns[0].name.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.guide = false;
        b.page = Page::Project(project);
        b
    });
    cx.simulate_resize(size(px(1400.), px(800.)));
    cx.simulate_accessibility_activation();
    settle(cx);
    let mut opener = String::new();
    for _ in 0..60 {
        press(cx, "tab");
        let name = label(cx);
        if name.contains(&column) && name.to_lowercase().contains("options") {
            opener = name;
            break;
        }
    }
    assert!(!opener.is_empty(), "no options button");
    press(cx, "enter");
    assert!(focus_within(cx, &format!("Options for column “{column}”")));
    while label(cx) != "Move right" {
        press(cx, "tab");
    }
    press(cx, "enter");
    cx.update(|_, cx| assert_eq!(board.read(cx).planner.projects()[0].columns[1].name, column));
    assert_eq!(label(cx), opener);
}

#[::core::prelude::v1::test]
fn nested_pickers_and_help_return_to_their_openers() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, board, cx) = backlog(root.path(), &mut app);
    let rows = titles(&board, cx);
    press(cx, "down");
    press(cx, "enter");
    for _ in 0..20 {
        if label(cx).starts_with("When:") {
            break;
        }
        press(cx, "tab");
    }
    let when = label(cx);
    press(cx, "enter");
    press(cx, "tab");
    press(cx, "escape");
    assert_eq!(label(cx), when);
    press(cx, "escape");
    assert_eq!(label(cx), rows[0]);

    press(cx, "?");
    assert_eq!(label(cx), "Keyboard shortcuts");
    press(cx, "escape");
    assert_eq!(label(cx), rows[0]);

    press(cx, "p");
    cx.update(|w, cx| board.update(cx, |b, cx| b.show_history(w, cx)));
    settle(cx);
    assert_eq!(label(cx), "Undo history");
    while label(cx) != "Cancel" {
        press(cx, "tab");
    }
    let changes = cx.update(|_, cx| board.read(cx).planner.labels().len());
    press(cx, "enter");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel().is_none());
        assert_eq!(b.planner.labels().len(), changes);
    });
}

#[::core::prelude::v1::test]
fn opening_details_with_the_mouse_highlights_no_field() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, board, cx) = backlog(root.path(), &mut app);
    let first = cx.update(|_, cx| board.read(cx).list_ids()[0]);
    // Click the row's title, well to the left of its Today button.
    let today = cx.debug_bounds(format!("backlog-today-{first}").leak());
    let today = today.unwrap();
    cx.simulate_click(
        point(today.left() - px(400.), today.center().y),
        Modifiers::default(),
    );
    settle(cx);
    let title = titles(&board, cx)[0].clone();
    assert_eq!(focused(cx)["role"], "Dialog");
    assert_eq!(label(cx), format!("Details of “{title}”"));
}

/// A page over a temporary profile, drawn with a screen reader attached.
fn open<'a>(
    db: &Workspace,
    app: &'a mut TestAppContext,
    page: Page,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let (items, projects) = db.read_snapshot(true).unwrap();
    app.update(gpui_kit::init);
    let data = db.clone();
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(data, items, projects, true, w, cx);
        b.guide = false;
        b.page = page;
        b
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.simulate_accessibility_activation();
    settle(cx);
    // A key press, so that what follows counts as keyboard use.
    press(cx, "tab");
    (board, cx)
}

fn focus_on(board: &Entity<Board>, cx: &mut VisualTestContext, id: i64, control: u8) {
    cx.update(|w, cx| board.update(cx, |b, cx| b.focus_row(id, control, w, cx)));
    board.update(cx, |_, cx| cx.notify());
    settle(cx);
}

fn tab_to(cx: &mut VisualTestContext, name: &str) {
    for _ in 0..40 {
        if label(cx) == name {
            return;
        }
        press(cx, "tab");
    }
    panic!("no control named {name}");
}

/// Deletes the focused task through its menu.
fn delete_focused(cx: &mut VisualTestContext) {
    press(cx, "m");
    press(cx, "up");
    press(cx, "enter");
    press(cx, "tab");
    press(cx, "enter");
}

/// A board whose first column holds every card.
fn one_column_board(root: &std::path::Path) -> (Workspace, i64, Vec<(i64, String)>) {
    let db = Workspace::open(root, false, today_date()).unwrap();
    seed_board_demo(&db, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let (project, column) = (projects[0].id, projects[0].columns[0].id);
    for item in &items {
        db.commit(Change::Assign(item.id, Some((project, Some(column)))))
            .unwrap();
    }
    let columns = projects[0].columns.iter();
    let columns = columns.map(|c| (c.id, c.name.clone())).collect();
    (db, project, columns)
}

fn group(board: &Entity<Board>, cx: &mut VisualTestContext, key: i64) -> Vec<(i64, String)> {
    cx.update(|w, cx| {
        let b = board.read(cx);
        let groups = b.focus_groups(TASK, w);
        let ids = &groups.iter().find(|g| g.0 == key).unwrap().1;
        ids.iter()
            .map(|&id| (id, b.item(id).title.clone()))
            .collect()
    })
}

#[::core::prelude::v1::test]
fn a_deleted_or_moved_card_gives_focus_to_its_neighbour() {
    let root = tempfile::tempdir().unwrap();
    let (db, project, columns) = one_column_board(root.path());
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Project(project));
    let first = columns[0].0;
    let cards = group(&board, cx, first);

    focus_on(&board, cx, cards[1].0, TASK);
    assert_eq!(label(cx), cards[1].1);
    delete_focused(cx);
    assert_eq!(label(cx), cards[2].1);
    cx.update(|_, cx| assert!(board.read(cx).selection.ids.is_empty()));

    let (end, before) = (cards.last().unwrap(), &cards[cards.len() - 2]);
    focus_on(&board, cx, end.0, TASK);
    delete_focused(cx);
    assert_eq!(label(cx), before.1);

    // Alt+Up keeps the card that moved.
    press(cx, "alt-up");
    assert_eq!(label(cx), before.1);

    let cards = group(&board, cx, first);
    focus_on(&board, cx, cards[0].0, TASK);
    press(cx, "m");
    tab_to(cx, "Move to column…");
    press(cx, "enter");
    tab_to(cx, &format!("Move to {}", columns[1].1));
    press(cx, "enter");
    // The moved card's details open. Closing them goes on in its old column.
    press(cx, "escape");
    assert_eq!(label(cx), cards[1].1);

    // Completing a card leaves it on screen.
    focus_on(&board, cx, cards[1].0, TICK);
    press(cx, "space");
    assert_eq!(focused(cx)["role"], "CheckBox");
    assert!(label(cx).contains(&cards[1].1));

    // An emptied column offers its Add card button.
    for _ in 1..cards.len() {
        let top = group(&board, cx, first)[0].0;
        focus_on(&board, cx, top, TASK);
        delete_focused(cx);
    }
    assert_eq!(label(cx), format!("Add card to {}", columns[0].1));
}

#[::core::prelude::v1::test]
fn a_deleted_column_gives_focus_to_the_next_options_button() {
    for (at, then) in [(1, 2), (usize::MAX, 0)] {
        let root = tempfile::tempdir().unwrap();
        let (db, project, columns) = one_column_board(root.path());
        let mut app = TestAppContext::single();
        let (board, cx) = open(&db, &mut app, Page::Project(project));
        let at = at.min(columns.len() - 1);
        // The last column has only the one before it.
        let then = if at == columns.len() - 1 {
            at - 1
        } else {
            then
        };
        focus_on(&board, cx, columns[at].0, OPTIONS);
        press(cx, "enter");
        tab_to(cx, "Delete column…");
        press(cx, "enter");
        press(cx, "tab");
        press(cx, "enter");
        assert_eq!(label(cx), format!("{} options", columns[then].1));
    }
}

#[::core::prelude::v1::test]
fn a_board_list_and_horizons_move_on_within_the_group() {
    let root = tempfile::tempdir().unwrap();
    let (db, project, columns) = one_column_board(root.path());
    let day = today_date();
    for title in ["One", "Two", "Three"] {
        db.commit(Change::Create {
            title: title.into(),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        })
        .unwrap();
    }
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Project(project));
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.lists.insert(project);
            cx.notify()
        })
    });
    settle(cx);
    let rows = group(&board, cx, columns[0].0);
    focus_on(&board, cx, rows[0].0, TASK);
    delete_focused(cx);
    assert_eq!(label(cx), rows[1].1);

    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::Horizons;
            cx.notify()
        })
    });
    settle(cx);
    let lane = Horizon::Today as i64;
    let rows = group(&board, cx, lane);
    let at = rows.iter().position(|r| r.1 == "One").unwrap();
    focus_on(&board, cx, rows[at].0, TASK);
    // Completed tasks stay in their lane.
    focus_on(&board, cx, rows[at].0, TICK);
    press(cx, "space");
    assert_eq!(focused(cx)["role"], "CheckBox");
    focus_on(&board, cx, rows[at].0, TASK);
    delete_focused(cx);
    assert_eq!(label(cx), rows[at + 1].1);

    while let Some((id, _)) = group(&board, cx, lane).pop() {
        focus_on(&board, cx, id, TASK);
        delete_focused(cx);
    }
    assert_eq!(label(cx), "Add to Day");
}

#[::core::prelude::v1::test]
fn agenda_and_completed_move_on_and_so_does_a_backlog_task_given_a_day() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let create = |title: &str, lane: Horizon, date: NaiveDate| {
        let change = Change::Create {
            title: title.into(),
            place: Placement::new(lane, date),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        };
        db.commit(change).unwrap().created.unwrap()
    };
    for n in 1..4 {
        let later = day + Duration::days(n);
        create(&format!("Later {n}"), Horizon::Today, later);
        create(&format!("Someday {n}"), Horizon::Inbox, day);
    }
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Agenda);
    let show = |cx: &mut VisualTestContext, page| {
        cx.update(|_, cx| {
            board.update(cx, |b, cx| {
                b.page = page;
                cx.notify()
            })
        });
        settle(cx);
    };

    press(cx, "down");
    assert_eq!(label(cx), "Later 1");
    press(cx, "space");
    assert_eq!(label(cx), "Later 2");

    show(cx, Page::Inbox);
    press(cx, "down");
    let rows = titles(&board, cx);
    press(cx, "s");
    // The first Down on the date chooses today.
    press(cx, "down");
    tab_to(cx, "Apply");
    press(cx, "enter");
    assert_eq!(titles(&board, cx).len(), rows.len() - 1);
    assert_eq!(label(cx), rows[1]);

    press(cx, "space");
    show(cx, Page::Completed);
    let rows = titles(&board, cx);
    assert_eq!(rows.len(), 2);
    press(cx, "down");
    press(cx, "space");
    assert_eq!(label(cx), rows[1]);
}

#[::core::prelude::v1::test]
fn changing_page_selects_no_task_there() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    for n in 1..4 {
        for (lane, date) in [
            (Horizon::Today, day + Duration::days(n)),
            (Horizon::Inbox, day),
            (Horizon::Today, day),
        ] {
            db.commit(Change::Create {
                title: format!("Task {n}"),
                place: Placement::new(lane, date),
                parent: None,
                project: None,
                schedule: Schedule::default(),
            })
            .unwrap();
        }
    }
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Inbox);
    for page in [Page::Agenda, Page::Horizons] {
        cx.update(|_, cx| {
            board.update(cx, |b, cx| {
                b.page = Page::Inbox;
                cx.notify()
            })
        });
        settle(cx);
        press(cx, "down");
        press(cx, "down");
        cx.update(|w, cx| {
            let b = board.read(cx);
            assert!(b.focused_row(w, cx).is_some());
        });
        cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(page, w, cx)));
        settle(cx);
        cx.update(|w, cx| {
            let b = board.read(cx);
            assert!(b.page == page && (b.list_ids().len() > 2 || page == Page::Horizons));
            assert!(b.selection.ids.is_empty(), "selected on another page");
            assert!(b.focused_row(w, cx).is_none(), "focused on another page");
        });
    }
}

/// Adds tasks in Day until the lane is far taller than the window.
fn fill_day(db: &Workspace, board: Option<(i64, i64)>) {
    let day = today_date();
    for n in 0..30 {
        let change = Change::Create {
            title: format!("Filler {n}"),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        };
        let id = db.commit(change).unwrap().created.unwrap();
        if let Some((project, column)) = board {
            db.commit(Change::Assign(id, Some((project, Some(column)))))
                .unwrap();
        }
    }
}

#[::core::prelude::v1::test]
fn focus_scrolls_boards_and_horizons_to_the_row() {
    let root = tempfile::tempdir().unwrap();
    let (db, project, columns) = one_column_board(root.path());
    fill_day(&db, Some((project, columns[0].0)));
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Project(project));
    cx.simulate_resize(size(px(560.), px(500.)));
    settle(cx);

    let last = group(&board, cx, columns[0].0).pop().unwrap().0;
    focus_on(&board, cx, last, TASK);
    cx.update(|_, cx| {
        let list = board.read(cx).selection.columns.borrow()[&columns[0].0].clone();
        assert!(list.offset().y < px(0.));
    });
    let end = columns.last().unwrap().0;
    focus_on(&board, cx, end, OPTIONS);
    cx.update(|_, cx| assert!(board.read(cx).selection.scroll.offset().x < px(0.)));

    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.lists.insert(project);
            cx.notify()
        })
    });
    settle(cx);
    let last = group(&board, cx, columns[0].0).pop().unwrap().0;
    focus_on(&board, cx, last, TASK);
    cx.update(|_, cx| assert!(board.read(cx).selection.list.offset().y < px(0.)));

    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::Horizons;
            cx.notify()
        })
    });
    settle(cx);
    let lane = Horizon::Today as usize;
    let last = group(&board, cx, lane as i64).pop().unwrap().0;
    focus_on(&board, cx, last, TASK);
    cx.update(|_, cx| assert!(board.read(cx).selection.lanes[lane].offset().y < px(0.)));
}

#[::core::prelude::v1::test]
fn an_emptied_group_in_a_board_list_goes_to_the_nearest_task() {
    let root = tempfile::tempdir().unwrap();
    let (db, project, columns) = one_column_board(root.path());
    let cards: Vec<i64> = db.load().unwrap().iter().map(|i| i.id).collect();
    for &id in &cards[1..] {
        db.commit(Change::Assign(id, Some((project, Some(columns[1].0)))))
            .unwrap();
    }
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Project(project));
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.lists.insert(project);
            cx.notify()
        })
    });
    settle(cx);
    let next = group(&board, cx, columns[1].0);
    focus_on(&board, cx, cards[0], TASK);
    delete_focused(cx);
    assert_eq!(label(cx), next[0].1);

    for _ in 0..next.len() {
        let top = group(&board, cx, columns[1].0)[0].0;
        focus_on(&board, cx, top, TASK);
        delete_focused(cx);
    }
    assert_eq!(label(cx), "Add");
}

#[::core::prelude::v1::test]
fn cards_name_their_keys_and_how_to_reorder() {
    let root = tempfile::tempdir().unwrap();
    let (db, project, columns) = one_column_board(root.path());
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Project(project));
    let cards = group(&board, cx, columns[0].0);
    let card = cx.update(|_, cx| {
        let b = board.read(cx);
        cards.iter().find(|c| !b.item(c.0).done).unwrap().0
    });
    focus_on(&board, cx, card, TASK);
    let node = focused(cx);
    let description = node["description"].as_str().unwrap();
    assert!(
        description.ends_with("Alt+Up or Alt+Down reorders"),
        "{description}"
    );
    cx.update(|_, cx| {
        let b = board.read(cx);
        let keys = b.task_keys(b.item(card));
        assert_eq!(keys.as_deref(), Some("Alt+ArrowUp Alt+ArrowDown M S P C"));
    });
}

#[::core::prelude::v1::test]
fn shortcut_help_reads_row_by_row() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (_, _, cx) = backlog(root.path(), &mut app);
    press(cx, "down");
    press(cx, "?");
    let tree = tree(cx).to_string();
    for name in ["Toggle completion: Space", "Task lists", "Close"] {
        assert!(tree.contains(&format!("\"{name}\"")), "{name}");
    }
    press(cx, "tab");
    assert_eq!(label(cx), "Close");
}

/// An open task in `lane` on `date`, with a time of day or several days.
fn task(db: &Workspace, title: &str, lane: Horizon, date: NaiveDate, schedule: Schedule) -> i64 {
    let change = Change::Create {
        title: title.into(),
        place: Placement::new(lane, date),
        parent: None,
        project: None,
        schedule,
    };
    db.commit(change).unwrap().created.unwrap()
}

/// The titles of a calendar page's tasks, in the order focus walks them.
fn drawn(board: &Entity<Board>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|w, cx| {
        let b = board.read(cx);
        let groups = b.focus_groups(TASK, w);
        groups[0]
            .1
            .iter()
            .map(|&id| b.item(id).title.clone())
            .collect()
    })
}

fn delete(board: &Entity<Board>, cx: &mut VisualTestContext, id: i64) {
    cx.update(|_, cx| board.update(cx, |b, cx| b.write(Change::Delete(id), cx)));
    settle(cx);
}

#[::core::prelude::v1::test]
fn day_moves_on_through_rows_and_blocks_but_not_to_another_date() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let timed = Schedule {
        block: Some((540, 600)),
        ..Default::default()
    };
    let lane = Horizon::Today;
    let block = task(&db, "Timed", lane, day, timed);
    let one = task(&db, "One", lane, day, Schedule::default());
    let two = task(&db, "Two", lane, day, Schedule::default());
    task(
        &db,
        "Later",
        lane,
        day + Duration::days(1),
        Schedule::default(),
    );
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Day);
    assert_eq!(drawn(&board, cx), ["One", "Two", "Timed"]);

    focus_on(&board, cx, one, TASK);
    delete_focused(cx);
    assert_eq!(label(cx), "Two");
    delete(&board, cx, two);
    assert!(label(cx).starts_with("Timed"), "{}", label(cx));

    // Another date takes no focus along.
    press(cx, "right");
    assert_ne!(label(cx), "Later");
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.selected = day;
            cx.notify()
        })
    });
    settle(cx);

    focus_on(&board, cx, block, TASK);
    delete(&board, cx, block);
    assert_eq!(label(cx), "Add an untimed task");
}

#[::core::prelude::v1::test]
fn week_moves_on_from_goals_to_bars_to_days() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let monday = Horizon::Week.start(day).unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let long = Schedule {
        extra_days: 1,
        ..Default::default()
    };
    let single = task(&db, "Single", Horizon::Today, monday, Schedule::default());
    let bar = task(&db, "Bar", Horizon::Today, monday, long);
    let goal = task(&db, "Goal", Horizon::Week, monday, Schedule::default());
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Week);
    assert_eq!(drawn(&board, cx), ["Goal", "Bar", "Single"]);

    focus_on(&board, cx, goal, TASK);
    delete_focused(cx);
    assert!(label(cx).starts_with("Bar, "), "{}", label(cx));
    delete(&board, cx, bar);
    assert_eq!(label(cx), "Single");
    delete(&board, cx, single);
    assert_eq!(label(cx), "Add to Week goals");
}

#[::core::prelude::v1::test]
fn calendar_tracks_one_day_of_a_long_task_and_moves_on() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date().with_day(10).unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let long = Schedule {
        extra_days: 2,
        ..Default::default()
    };
    let first = task(&db, "Long", Horizon::Today, day, long);
    let last = task(
        &db,
        "Short",
        Horizon::Today,
        day + Duration::days(1),
        Schedule::default(),
    );
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::CalendarGrid);
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.selected = day;
            cx.notify()
        })
    });
    settle(cx);
    assert_eq!(drawn(&board, cx), ["Long", "Short"]);

    focus_on(&board, cx, first, TASK);
    delete_focused(cx);
    assert_eq!(label(cx), "Short");
    delete(&board, cx, last);
    assert!(label(cx).starts_with("Add task for "), "{}", label(cx));
}

#[::core::prelude::v1::test]
fn a_lane_heading_holds_a_button_that_opens_its_page() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open(&db, &mut app, Page::Horizons);
    tab_to(cx, "Today, open");
    assert_eq!(focused(cx)["role"], "Button");
    assert!(focus_within(cx, "Today"));
    press(cx, "enter");
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Day));
}
