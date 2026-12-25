//! Edits made apart to related parts of the planner.
use super::*;

/// Two devices that already share one task.
fn pair(title: &str) -> (Device, Device, i64) {
    let mut a = Device::new();
    let b = Device::new();
    let id = a.add(0, title);
    sync(&a, &b);
    (a, b, id)
}

#[test]
fn a_new_device_receives_the_whole_planner() {
    let mut a = Device::with(true);
    let items = a.items();
    a.edit(1, write_notes(&items[0], "Line one\nLine \"two\" — ünï 📌"));
    a.edit(2, Edit::Delete(items[1].id));
    a.edit(3, Edit::Priority(items[2].id, true));
    a.edit(4, Edit::Deadline(items[3].id, Some(day())));
    let week = Placement::new(Horizon::Week, day()).period_start();
    a.edit(5, Edit::PeriodNote(week, String::new(), "Focus".into()));
    let span = Schedule {
        extra_days: 3,
        ..Default::default()
    };
    let place = Placement::new(Horizon::Today, day());
    a.edit(6, items[4].edit("Trip".into(), place, span));
    let board = a.board(7, "Reading", 3);
    a.edit(8, Edit::Organise(board, true, true));
    let mut template = project(crate::Workspace::new_id(), "Template", 2);
    template.template = Some(vec![crate::domain::Step {
        title: "First step".into(),
        lane: Horizon::Week,
        parent: None,
        column: 1,
    }]);
    a.edit(9, Edit::Start(template, vec![], day()));

    let before = a.planner();
    let b = Device::new();
    sync(&a, &b);
    assert_eq!(a.planner(), before, "sending must not alter the sender");
    assert_eq!(a.items(), b.items());
    assert_eq!(a.boards(), b.boards());
}

#[test]
fn edits_to_different_fields_of_a_task_all_survive() {
    let (mut a, mut b, id) = pair("Draft");
    a.edit(10, rename(&a.item(id), "Final"));
    a.edit(11, Edit::Deadline(id, Some(day())));
    let tomorrow = Placement::new(Horizon::Today, day().succ_opt().unwrap());
    b.edit(12, b.item(id).move_to(tomorrow));
    b.edit(13, Edit::Complete(id, true));
    b.edit(14, Edit::Priority(id, true));
    sync(&a, &b);
    let item = a.item(id);
    assert_eq!(item.title, "Final");
    assert_eq!(item.deadline, Some(day()));
    assert_eq!(item.period, Some(tomorrow.date));
    assert!(item.done && item.priority);
}

#[test]
fn the_later_edit_wins_whichever_device_syncs_first() {
    for swap in [false, true] {
        let (mut a, mut b, id) = pair("Draft");
        a.edit(20, rename(&a.item(id), "Later"));
        b.edit(10, rename(&b.item(id), "Earlier"));
        if swap {
            sync(&b, &a);
        } else {
            sync(&a, &b);
        }
        assert_eq!(a.item(id).title, "Later");
    }
}

#[test]
fn an_edit_replaces_what_its_author_saw_even_with_a_slow_clock() {
    let (mut a, mut b, id) = pair("Draft");
    a.edit(1_000_000, rename(&a.item(id), "From a fast clock"));
    sync(&a, &b);
    b.edit(-1_000_000, rename(&b.item(id), "Written after it"));
    sync(&a, &b);
    assert_eq!(a.item(id).title, "Written after it");
}

#[test]
fn doing_and_undoing_something_is_not_an_edit() {
    let (mut a, mut b, id) = pair("Draft");
    a.edit(10, rename(&a.item(id), "Kept"));
    b.edit(20, rename(&b.item(id), "Mistake"));
    b.undo(30);
    sync(&a, &b);
    assert_eq!(b.item(id).title, "Kept");
}

#[test]
fn notes_written_apart_are_both_kept_until_someone_edits_them() {
    let (mut a, mut b, id) = pair("Draft");
    let mut c = Device::new();
    sync(&a, &c);
    a.edit(10, write_notes(&a.item(id), "From the desktop"));
    b.edit(20, write_notes(&b.item(id), "From the phone"));
    sync(&a, &b);
    let both = a.item(id).notes;
    assert!(both.starts_with("From the phone") && both.ends_with("From the desktop"));

    // Syncing again must not add copies.
    sync(&b, &c);
    sync(&a, &c);
    assert_eq!(c.item(id).notes, both);

    c.edit(30, write_notes(&c.item(id), "Tidied"));
    sync(&a, &c);
    sync(&a, &b);
    assert_eq!(b.item(id).notes, "Tidied");
}

#[test]
fn week_notes_written_apart_are_both_kept() {
    let (mut a, mut b) = (Device::new(), Device::new());
    let week = Placement::new(Horizon::Week, day()).period_start();
    a.edit(1, Edit::PeriodNote(week, String::new(), "One".into()));
    b.edit(2, Edit::PeriodNote(week, String::new(), "Two".into()));
    sync(&a, &b);
    let both = store::load_period_notes(&a.db).unwrap()[&week].clone();
    assert!(both.starts_with("Two") && both.ends_with("One"));
    a.edit(3, Edit::PeriodNote(week, both, String::new()));
    sync(&a, &b);
    assert!(store::load_period_notes(&b.db).unwrap().is_empty());
}

#[test]
fn completing_a_repeating_task_twice_creates_one_next_task() {
    let mut a = Device::new();
    let mut b = Device::new();
    let id = a
        .edit(
            0,
            Edit::Create {
                title: "Water plants".into(),
                place: Placement::new(Horizon::Today, day()),
                parent: None,
                schedule: Schedule {
                    repeat: Repeat::Daily,
                    ..Default::default()
                },
                project: None,
            },
        )
        .unwrap();
    sync(&a, &b);
    let next = a.edit(10, Edit::Complete(id, true)).unwrap();
    assert_eq!(b.edit(20, Edit::Complete(id, true)), Some(next));
    // One device is already a day ahead and has edited the shared next task.
    let after = b.edit(30, Edit::Complete(next, true)).unwrap();
    a.edit(40, rename(&a.item(next), "Water all plants"));
    sync(&a, &b);
    assert_eq!(a.items().len(), 3);
    assert!(a.item(next).done);
    assert_eq!(a.item(next).title, "Water all plants");
    assert!(!a.item(after).done);

    // An undone occurrence can be created again under the same ID.
    let last = a.edit(50, Edit::Complete(after, true)).unwrap();
    sync(&a, &b);
    a.undo(60);
    sync(&a, &b);
    assert!(b.find(last).is_none() && !b.item(after).done);
    assert_eq!(b.edit(70, Edit::Complete(after, true)), Some(last));
    sync(&a, &b);
    assert_eq!(a.items().len(), 4);
}

#[test]
fn moves_made_apart_both_apply() {
    let mut a = Device::new();
    let mut b = Device::new();
    let ids: Vec<_> = (0..8).map(|n| a.add(n, &format!("T{n}"))).collect();
    sync(&a, &b);
    let order = |moved: usize, to: usize| {
        let mut order = ids.clone();
        let id = order.remove(moved);
        order.insert(to, id);
        Edit::Order(order)
    };
    a.edit(20, order(0, 7));
    b.edit(30, order(6, 0));
    a.add(40, "A8");
    b.add(50, "B8");
    sync(&a, &b);
    // B8 and T0 were both placed after T7 by devices that could not see the
    // other one, so either may come first.
    let titles = a.titles();
    let at = |title: &str| titles.iter().position(|t| t == title).unwrap();
    assert_eq!(titles[..7], ["T6", "T1", "T2", "T3", "T4", "T5", "T7"]);
    assert!(at("T0") < at("A8"));
    assert_eq!(titles.len(), 10);
}

#[test]
fn two_links_that_form_a_loop_keep_the_later_one() {
    let mut a = Device::new();
    let mut b = Device::new();
    let (one, two) = (a.add(0, "One"), a.add(1, "Two"));
    sync(&a, &b);
    a.edit(10, Edit::Link(one, Some(two)));
    b.edit(20, Edit::Link(two, Some(one)));
    sync(&a, &b);
    assert_eq!((a.item(one).parent, a.item(two).parent), (None, Some(one)));
    // Linking again by hand is a new edit, although the field already said so.
    a.edit(30, Edit::Link(two, None));
    a.edit(31, Edit::Link(one, Some(two)));
    sync(&a, &b);
    assert_eq!((b.item(one).parent, b.item(two).parent), (Some(two), None));
}

#[test]
fn a_child_added_to_a_trashed_parent_returns_with_it() {
    let (mut a, mut b, parent) = pair("Parent");
    let old = a.add(1, "Old child");
    a.edit(2, Edit::Link(old, Some(parent)));
    sync(&a, &b);
    a.edit(10, Edit::Delete(parent));
    let new = b.add(20, "New child");
    b.edit(21, Edit::Link(new, Some(parent)));
    sync(&a, &b);
    assert!(b.find(parent).is_none());
    assert_eq!(b.item(new).parent, None);
    // Restore it on the device that did not delete it.
    b.edit(30, Edit::Restore(parent, vec![]));
    sync(&a, &b);
    for child in [old, new] {
        assert_eq!(a.item(child).parent, Some(parent));
    }
}

#[test]
fn a_task_in_trash_returns_if_it_was_edited_later_elsewhere() {
    let (mut a, mut b, id) = pair("Draft");
    a.edit(10, Edit::Delete(id));
    b.edit(20, rename(&b.item(id), "Report"));
    sync(&a, &b);
    assert_eq!(
        (a.titles(), b.titles()),
        (vec!["Report".into()], vec!["Report".into()])
    );
    // An earlier edit does not bring it back, whichever arrives first.
    b.edit(30, rename(&b.item(id), "Late"));
    a.edit(40, Edit::Delete(id));
    sync(&a, &b);
    assert!(a.find(id).is_none() && b.find(id).is_none());
    // Neither does an edit that the deleting device already had, from a device
    // whose clock is ahead.
    b.edit(50, Edit::Restore(id, vec![]));
    b.edit(900, rename(&b.item(id), "Fast clock"));
    sync(&a, &b);
    a.edit(60, Edit::Delete(id));
    sync(&a, &b);
    assert!(a.find(id).is_none() && b.find(id).is_none());
    b.edit(70, Edit::Restore(id, vec![]));
    sync(&a, &b);
    assert_eq!(a.titles(), ["Fast clock"]);
}

#[test]
fn boards_named_alike_stay_separate() {
    let (mut a, mut b) = (Device::new(), Device::new());
    let first = a.board(1, "Work", 0);
    let second = b.board(2, "work", 0);
    a.board(3, "Work (2)", 0);
    sync(&a, &b);
    let boards = a.boards();
    let name = |id| &boards.iter().find(|p| p.id == id).unwrap().name;
    assert_eq!(
        (name(first).as_str(), name(second).as_str()),
        ("Work", "work (3)")
    );
    // Freeing the name gives it back.
    a.edit(10, Edit::Project(first, Some("Office".into())));
    sync(&a, &b);
    assert!(
        b.boards()
            .iter()
            .any(|p| p.id == second && p.name == "work")
    );
}

#[test]
fn column_edits_merge_and_a_board_keeps_one_column() {
    let (mut a, mut b, task) = pair("Card");
    let board = a.board(1, "Work", 2);
    a.edit(2, Edit::Assign(task, Some((board, Some(1)))));
    sync(&a, &b);
    let mut renamed = workflow(2);
    renamed[0].name = "Ideas".into();
    a.edit(10, Edit::Layout(board, renamed, vec![]));
    let mut added = workflow(2);
    added.push(crate::domain::Column {
        id: 99,
        name: "Archive".into(),
        color: 1,
        collapsed: false,
    });
    b.edit(20, Edit::Layout(board, added, vec![]));
    sync(&a, &b);
    let names = |d: &Device| -> Vec<_> {
        let columns = d.boards().remove(0).columns;
        columns.into_iter().map(|c| c.name).collect()
    };
    assert_eq!(
        names(&a),
        ["Ideas", "In progress", "Review", "Done", "Archive"]
    );

    let columns = a.boards().remove(0).columns;
    let only = |id| vec![columns.iter().find(|c| c.id == id).unwrap().clone()];
    a.edit(30, Edit::Layout(board, only(1), vec![]));
    b.edit(40, Edit::Layout(board, only(2), vec![]));
    sync(&a, &b);
    // The later layout wins, and the card moves to the column that is left.
    assert_eq!(names(&a), ["Review"]);
    assert_eq!(a.item(task).column, Some(2));
}

#[test]
fn undoing_a_new_task_removes_it_unless_it_was_edited_elsewhere() {
    let mut a = Device::new();
    let mut b = Device::new();
    let plain = a.add(0, "Plain");
    sync(&a, &b);
    a.undo(10);
    sync(&a, &b);
    assert!(b.find(plain).is_none());

    let edited = a.add(20, "Edited");
    sync(&a, &b);
    a.undo(30);
    b.edit(40, write_notes(&b.item(edited), "Do not lose this"));
    sync(&a, &b);
    assert_eq!(a.item(edited).notes, "Do not lose this");

    // The same for a board that received a task elsewhere.
    let board = a.board(50, "Short-lived", 0);
    sync(&a, &b);
    let card = b.add(60, "Card");
    b.edit(61, Edit::Assign(card, Some((board, None))));
    a.undo(70);
    sync(&a, &b);
    assert!(b.boards().is_empty());
    assert_eq!(b.item(card).project, None);
}

#[test]
fn undo_still_works_after_another_device_changes_something_else() {
    let (mut a, mut b, id) = pair("Mine");
    let other = b.add(1, "Theirs");
    a.edit(10, rename(&a.item(id), "Renamed"));
    b.edit(20, rename(&b.item(other), "Changed"));
    sync(&a, &b);
    a.undo(30);
    sync(&a, &b);
    assert_eq!(b.titles(), ["Mine", "Changed"]);
}
