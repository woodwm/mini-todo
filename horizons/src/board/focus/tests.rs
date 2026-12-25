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
    cx.update(|_, cx| assert_eq!(board.read(cx).projects[0].columns[1].name, column));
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
    let changes = cx.update(|_, cx| board.read(cx).commands.labels().len());
    press(cx, "enter");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel.is_none());
        assert_eq!(b.commands.labels().len(), changes);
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
