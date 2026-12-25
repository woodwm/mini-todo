use super::*;

fn draw(cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    })
}

/// A board holding these tasks, in the order given, with the screen reader on.
fn board<'a>(
    app: &'a mut TestAppContext,
    root: &std::path::Path,
    titles: &[&str],
    place: Placement,
) -> (Entity<Board>, Vec<i64>, &'a mut VisualTestContext) {
    let db = Workspace::open(root, false, today_date()).unwrap();
    for title in titles {
        db.commit(Change::Create {
            title: (*title).into(),
            place,
            parent: None,
            schedule: Schedule::default(),
            project: None,
        })
        .unwrap();
    }
    let (items, projects) = db.read_snapshot(true).unwrap();
    let ids = items.iter().map(|i| i.id).collect();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    cx.simulate_accessibility_activation();
    (board, ids, cx)
}

fn said(board: &Entity<Board>, cx: &mut VisualTestContext) -> (usize, String) {
    draw(cx);
    board.update(cx, |b, _| (b.announcer.count, b.announcer.text.to_string()))
}

#[::core::prelude::v1::test]
fn the_live_region_is_polite() {
    let element = Live(
        div()
            .id("live")
            .role(Role::Status)
            .aria_label("Saved")
            .aria_value("Saved"),
    );
    let mut node = accesskit::Node::new(element.a11y_role().unwrap());
    element.write_a11y_info(&mut node);
    assert_eq!(node.live(), Some(accesskit::Live::Polite));
    assert_eq!(node.value(), Some("Saved"));
    assert_eq!(node.label(), Some("Saved"));
}

#[::core::prelude::v1::test]
fn reordering_announces_the_new_place_and_both_ends() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let place = Placement::new(Horizon::Today, today_date());
    let (board, ids, cx) = board(&mut app, root.path(), &["One", "Two", "Three"], place);
    let move_task = |id, down, cx: &mut VisualTestContext| {
        board.update(cx, |b, cx| b.move_in_group(id, down, cx))
    };

    move_task(ids[0], true, cx);
    assert_eq!(said(&board, cx).1, "Moved to 2 of 3");
    assert!(draw(cx).contains("\"Moved to 2 of 3\""));
    move_task(ids[0], true, cx);
    assert_eq!(said(&board, cx).1, "Moved to 3 of 3");
    move_task(ids[0], true, cx);
    let (first, text) = said(&board, cx);
    assert_eq!(text, "Already last");
    // The same words again are a new announcement.
    move_task(ids[0], true, cx);
    let (again, text) = said(&board, cx);
    assert!(again > first && text == "Already last");
    move_task(ids[1], false, cx);
    assert_eq!(said(&board, cx).1, "Already first");
}

#[::core::prelude::v1::test]
fn backlog_places_count_from_the_newest() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let place = Placement::new(Horizon::Inbox, today_date());
    let (board, ids, cx) = board(&mut app, root.path(), &["Old", "Middle", "New"], place);
    board.update(cx, |b, _| b.page = Page::Inbox);

    board.update(cx, |b, cx| b.move_in_group(ids[0], false, cx));
    assert_eq!(said(&board, cx).1, "Moved to 2 of 3");
    board.update(cx, |b, cx| b.move_in_group(ids[2], false, cx));
    assert_eq!(said(&board, cx).1, "Already first");
}

#[::core::prelude::v1::test]
fn completing_deleting_and_errors_are_announced() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let place = Placement::new(Horizon::Today, today_date());
    let (board, ids, cx) = board(&mut app, root.path(), &["One", "Two"], place);

    board.update(cx, |b, cx| b.write(Change::Complete(ids[0], true), cx));
    assert_eq!(said(&board, cx).1, "Completed One");
    board.update(cx, |b, cx| b.write(Change::Delete(ids[1]), cx));
    assert_eq!(said(&board, cx).1, "Deleted Two");

    board.update(cx, |b, cx| {
        b.error = Some("Save failed: disk full".into());
        cx.notify()
    });
    let (count, text) = said(&board, cx);
    assert_eq!(text, "Save failed: disk full");
    // Drawing again does not repeat it.
    assert_eq!(said(&board, cx).0, count);
    let tree = draw(cx);
    // Once on the status line and once in the live region, each as label and value.
    assert_eq!(
        tree.matches("\"Save failed: disk full\"").count(),
        4,
        "{tree}"
    );
}

#[::core::prelude::v1::test]
fn confirmations_and_rows_can_be_read() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let day = today_date() - Duration::days(1);
    let place = Placement::new(Horizon::Today, today_date());
    let (board, ids, cx) = board(&mut app, root.path(), &["One"], place);
    board.update(cx, |b, cx| b.write(Change::Deadline(ids[0], Some(day)), cx));
    cx.run_until_parked();
    board.update(cx, |b, cx| b.write(Change::Priority(ids[0], true), cx));

    let tree = draw(cx);
    let late = format!(
        "Overdue, was due {}",
        planning::day_label(day, today_date())
    );
    assert!(
        tree.contains(&late) && tree.contains("Priority. Plan: "),
        "{tree}"
    );

    board.update(cx, |b, cx| {
        b.open(Panel::ConfirmDelete(ids[0]), point(px(80.), px(80.)), cx)
    });
    let tree = draw(cx);
    assert!(tree.contains("Delete “One”?"), "{tree}");
    assert!(
        tree.contains("Linked steps will keep their dates and become independent."),
        "{tree}"
    );
}

#[::core::prelude::v1::test]
fn cards_are_described_and_announce_their_column() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].clone();
    let [from, to] = [project.columns[0].id, project.columns[1].id];
    let card = items
        .iter()
        .find(|i| i.project == Some(project.id) && i.column == Some(from))
        .unwrap()
        .id;
    let there = items
        .iter()
        .filter(|i| i.project == Some(project.id) && i.column == Some(to))
        .count();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.page = Page::Project(project.id);
        b
    });
    cx.simulate_accessibility_activation();
    let deadline = today + Duration::days(3);
    board.update(cx, |b, cx| {
        b.write(Change::Deadline(card, Some(deadline)), cx)
    });
    let due = format!("Due {}", planning::day_label(deadline, today));
    let tree = draw(cx);
    assert!(tree.contains(&due), "{tree}");

    board.update(cx, |b, cx| {
        b.write(Change::Assign(card, Some((project.id, Some(to)))), cx)
    });
    let name = &project.columns[1].name;
    let text = said(&board, cx).1;
    assert!(
        text.starts_with(&format!("Moved to {name}, ")) && text.ends_with(&(there + 1).to_string()),
        "{text}"
    );

    let mut columns = project.columns.clone();
    columns.swap(0, 1);
    board.update(cx, |b, cx| {
        b.announcer.moving = Some(from);
        b.write(Change::Layout(project.id, columns, vec![]), cx)
    });
    let count = project.columns.len();
    assert_eq!(said(&board, cx).1, format!("Moved to 2 of {count}"));
}

#[::core::prelude::v1::test]
fn a_card_below_a_completed_one_is_not_called_first() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    let cards = |col| {
        items
            .iter()
            .filter(|i| i.project == Some(project) && i.column == Some(col))
            .map(|i| i.id)
            .collect::<Vec<_>>()
    };
    let mut columns = projects[0].columns.iter().map(|c| cards(c.id));
    let ids = columns.find(|ids| ids.len() > 1).unwrap();
    for &id in &ids {
        db.commit(Change::Complete(id, id == ids[0])).unwrap();
    }
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    cx.simulate_accessibility_activation();
    board.update(cx, |b, cx| {
        b.page = Page::Project(project);
        b.move_in_group(ids[1], false, cx)
    });
    assert_eq!(said(&board, cx).1, "Can’t move up from here");
}
