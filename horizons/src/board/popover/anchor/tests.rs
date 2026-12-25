use super::super::super::*;
use calendar::shift;

fn open_board<'a>(
    app: &'a mut TestAppContext,
    root: &std::path::Path,
) -> (Entity<Board>, &'a mut VisualTestContext) {
    let day = today_date();
    let db = Workspace::open(root, false, day).unwrap();
    seed_board_demo(&db, day).unwrap();
    let (items, projects) = db.read_snapshot(false).unwrap();
    app.update(gpui_kit::init);
    app.add_window_view(|w, cx| Board::new(db, items, projects, false, w, cx))
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

fn resize(cx: &mut VisualTestContext, width: f32, height: f32) {
    cx.simulate_resize(size(px(width), px(height)));
    draw(cx);
}

fn show(cx: &mut VisualTestContext, board: &Entity<Board>, page: Page) {
    board.update(cx, |b, cx| {
        b.page = page;
        cx.notify()
    });
    draw(cx);
}

fn bounds(cx: &mut VisualTestContext, key: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(key)
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn close(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("property-panel").is_none());
}

/// Points near the left edge, the middle and the right edge of a control.
fn across(control: Bounds<Pixels>) -> [Point<Pixels>; 3] {
    let y = control.center().y;
    [
        point(control.left() + px(3.), y),
        control.center(),
        point(control.right() - px(3.), y),
    ]
}

/// Opens the control's panel from three places and checks that it does not move.
fn steady(cx: &mut VisualTestContext, key: &'static str) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let control = bounds(cx, key);
    let panels = across(control).map(|at| {
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        let panel = bounds(cx, "property-panel");
        close(cx);
        panel
    });
    assert_eq!(panels[0], panels[1], "{key}");
    assert_eq!(panels[1], panels[2], "{key}");
    (control, panels[0])
}

fn inside(panel: Bounds<Pixels>, width: f32, height: f32) {
    assert!(
        panel.left() >= px(0.) && panel.right() <= px(width),
        "{panel:?}"
    );
    assert!(
        panel.top() >= title_height() + px(52.) && panel.bottom() <= px(height),
        "{panel:?}"
    );
}

fn clear_of(panel: Bounds<Pixels>, control: Bounds<Pixels>) {
    assert!(
        !panel.intersects(&control),
        "panel {panel:?} covers {control:?}"
    );
}

fn press_enter(cx: &mut VisualTestContext) {
    let keystroke = Keystroke::parse("enter").unwrap();
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    draw(cx);
}

fn project(cx: &mut VisualTestContext, board: &Entity<Board>) -> (i64, i64) {
    board.update(cx, |b, _| {
        let project = b
            .planner
            .projects()
            .iter()
            .find(|p| !p.archived && p.template.is_none() && !p.columns.is_empty())
            .unwrap();
        (project.id, project.columns[0].id)
    })
}

#[core::prelude::v1::test]
fn board_menus_hang_from_their_buttons_wherever_they_are_clicked() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open_board(&mut app, root.path());
    let (id, col) = project(cx, &board);
    resize(cx, 1180., 680.);
    show(cx, &board, Page::Project(id));
    let column: &'static str = format!("column-options-{col}").leak();

    for (width, height) in [(1180., 680.), (560., 680.), (480., 680.), (480., 440.)] {
        resize(cx, width, height);
        let (button, panel) = steady(cx, "board-options");
        inside(panel, width, height);
        clear_of(panel, button);
        assert_eq!(panel.top(), button.bottom() + px(6.), "{width}");
        // The button is near the right edge, so the panel ends where it does.
        assert!((panel.right() - button.right()).abs() <= px(1.), "{width}");

        let (button, panel) = steady(cx, column);
        inside(panel, width, height);
        clear_of(panel, button);
        assert_eq!(panel.top(), button.bottom() + px(6.), "{width}");
        // Or, where it fits neither way, as far right as the window allows.
        assert!(
            (panel.left() - button.left()).abs() <= px(1.)
                || (panel.right() - button.right()).abs() <= px(1.)
                || panel.right() == px(width - 10.),
            "{width}: {panel:?} {button:?}"
        );
    }
}

#[core::prelude::v1::test]
fn keyboard_resize_and_follow_on_panels_keep_the_button() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open_board(&mut app, root.path());
    let (id, _) = project(cx, &board);
    resize(cx, 1180., 680.);
    show(cx, &board, Page::Project(id));
    let (button, clicked) = steady(cx, "board-options");

    // Releasing elsewhere focuses the button without clicking it.
    cx.simulate_mouse_down(button.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(
        point(px(5.), px(400.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    assert!(cx.debug_bounds("property-panel").is_none());
    press_enter(cx);
    // The focus ring may move the button itself by a pixel.
    let typed = bounds(cx, "property-panel");
    assert!((typed.left() - clicked.left()).abs() <= px(1.), "{typed:?}");
    assert!((typed.top() - clicked.top()).abs() <= px(1.), "{typed:?}");
    assert_eq!(typed.size, clicked.size);
    let clicked = typed;

    // What Rename board and Delete do: they stay with the menu that led to them.
    for confirm in [false, true] {
        cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                if confirm {
                    b.open(Panel::ConfirmBoard(id), b.position, cx)
                } else {
                    b.edit_field(Field::BoardName(id), b.position, w, cx)
                }
            })
        });
        draw(cx);
        let next = bounds(cx, "property-panel");
        assert!((next.top() - clicked.top()).abs() <= px(1.), "{next:?}");
        assert!((next.right() - clicked.right()).abs() <= px(1.), "{next:?}");
    }
    close(cx);

    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    for (width, height) in [(900., 680.), (480., 440.), (1440., 900.)] {
        resize(cx, width, height);
        let button = bounds(cx, "board-options");
        let panel = bounds(cx, "property-panel");
        inside(panel, width, height);
        assert_eq!(panel.top(), button.bottom() + px(6.), "{width}");
        assert!((panel.right() - button.right()).abs() <= px(1.), "{width}");
    }
}

#[core::prelude::v1::test]
fn calendar_panels_stay_with_their_day_and_open_upwards_at_the_bottom() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open_board(&mut app, root.path());
    let day = today_date();
    resize(cx, 1180., 900.);
    board.update(cx, |b, _| b.selected = day);
    show(cx, &board, Page::CalendarGrid);

    // Empty space in a day.
    let cell: &'static str = format!("calendar-Today-{day}").leak();
    let cell_bounds = bounds(cx, cell);
    let panels = [0.2, 0.5, 0.8].map(|x| {
        let at = point(
            cell_bounds.left() + cell_bounds.size.width * x,
            cell_bounds.bottom() - px(4.),
        );
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        let panel = bounds(cx, "property-panel");
        close(cx);
        panel
    });
    assert_eq!(panels[0], panels[1]);
    assert_eq!(panels[1], panels[2]);
    inside(panels[0], 1180., 900.);
    clear_of(panels[0], cell_bounds);

    // The Add link of the month's last day has no room below it. A day of the next
    // month would turn the calendar to that month.
    let last = shift(day.with_day(1).unwrap(), Horizon::Month, 1) - Duration::days(1);
    let add: &'static str = format!("calendar-add-Today-{last}").leak();
    let day_cell: &'static str = format!("calendar-Today-{last}").leak();
    let (_, panel) = steady(cx, add);
    let day_cell = bounds(cx, day_cell);
    inside(panel, 1180., 900.);
    clear_of(panel, day_cell);
    assert_eq!(panel.bottom(), day_cell.top() - px(6.));
}

#[core::prelude::v1::test]
fn time_slots_anchor_and_context_menus_stay_at_the_pointer() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open_board(&mut app, root.path());
    // Today's hours stretch to the current time, which can push 09:00 out of view.
    let day = today_date().succ_opt().unwrap();
    board.update(cx, |b, _| b.selected = day);
    resize(cx, 1180., 900.);
    show(cx, &board, Page::Day);
    let (slot, panel) = steady(cx, "hour-slot-540");
    inside(panel, 1180., 900.);
    clear_of(panel, slot);
    resize(cx, 480., 440.);
    show(cx, &board, Page::Day);
    let slot = bounds(cx, "hour-slot-540");
    cx.simulate_click(slot.center(), Modifiers::default());
    draw(cx);
    inside(bounds(cx, "property-panel"), 480., 440.);
    close(cx);

    // A menu opened from a button first, so that a stale control would show.
    let (id, _) = project(cx, &board);
    resize(cx, 1180., 900.);
    show(cx, &board, Page::Project(id));
    steady(cx, "board-options");
    let task = board.update(cx, |b, _| b.planner.items()[0].id);
    for at in [point(px(300.), px(300.)), point(px(420.), px(360.))] {
        cx.update(|_, cx| board.update(cx, |b, cx| b.open(Panel::Menu(task), at, cx)));
        draw(cx);
        let menu = bounds(cx, "property-panel");
        assert_eq!(menu.origin, at + point(px(10.), px(-20.)));
        close(cx);
    }

    // A context menu asked for while a button's panel is open goes to the pointer too.
    let button = bounds(cx, "board-options");
    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    let at = point(px(300.), px(300.));
    cx.update(|_, cx| board.update(cx, |b, cx| b.open(Panel::Menu(task), at, cx)));
    draw(cx);
    let menu = bounds(cx, "property-panel");
    assert_eq!(menu.origin, at + point(px(10.), px(-20.)));
}

#[core::prelude::v1::test]
fn docked_details_and_batch_buttons_place_menus_by_their_control() {
    let root = tempfile::tempdir().unwrap();
    let mut app = TestAppContext::single();
    let (board, cx) = open_board(&mut app, root.path());
    resize(cx, 1180., 900.);
    let task = board.update(cx, |b, _| b.planner.items()[0].id);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(task, None), point(px(20.), px(90.)), cx);
            b.prepare_details(w, cx);
        })
    });
    draw(cx);
    let details = bounds(cx, "details-panel");
    let add = bounds(cx, "add-child-button");
    for at in across(add) {
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        let form = bounds(cx, "property-panel");
        assert!(form.right() <= details.left(), "{form:?} {details:?}");
        inside(form, 1180., 900.);
        assert_eq!(form.bottom(), (add.top() + form.size.height).min(px(890.)));
        close(cx);
    }
    let more = bounds(cx, "detail-actions");
    let tops = across(more).map(|at| {
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        cx.update(|_, cx| {
            board.update(cx, |b, cx| {
                b.open(Panel::ConfirmDelete(task), b.position, cx)
            })
        });
        draw(cx);
        let confirm = bounds(cx, "property-panel");
        assert!(confirm.right() <= details.left(), "{confirm:?}");
        close(cx);
        confirm
    });
    assert_eq!(tops[0], tops[1]);
    assert_eq!(tops[1], tops[2]);
    close_details(cx, &board);

    board.update(cx, |b, cx| {
        b.selection.ids = vec![task];
        cx.notify()
    });
    draw(cx);
    let button = bounds(cx, "batch-delete");
    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    let panel = bounds(cx, "property-panel");
    assert_eq!(panel.top(), button.bottom() + px(6.));
    assert_eq!(panel.left(), button.left());
}

fn close_details(cx: &mut VisualTestContext, board: &Entity<Board>) {
    cx.update(|w, cx| board.update(cx, |b, cx| b.close_details(w, cx)));
    draw(cx);
}

/// Checks a menu that is open and returns its bounds.
fn command_menu(
    cx: &mut VisualTestContext,
    width: f32,
    window: (f32, f32),
    commands: &[&str],
) -> Bounds<Pixels> {
    let menu = bounds(cx, "property-panel");
    assert_eq!(menu.size.width, px(width), "{commands:?}");
    inside(menu, window.0, window.1);
    // The border and the margin around the commands.
    let (left, right) = (menu.left() + px(9.), menu.right() - px(9.));
    for label in commands {
        let selector: &'static str = if label.ends_with(" priority") {
            "toggle-priority"
        } else {
            format!("action-{label}").leak()
        };
        let command = bounds(cx, selector);
        assert_eq!((command.left(), command.right()), (left, right), "{label}");
        // One line of body text and its padding. A label that wraps is taller.
        assert_eq!(command.size.height, px(28.), "{label}");
    }
    menu
}

/// A heading is as wide as the commands and padded like them, so their text lines up.
fn one_line_heading(cx: &mut VisualTestContext, menu: Bounds<Pixels>, line: f32) {
    let heading = bounds(cx, "menu-heading");
    assert_eq!(heading.left(), menu.left() + px(9.));
    assert_eq!(heading.right(), menu.right() - px(9.));
    assert_eq!(heading.size.height, px(line));
}

#[core::prelude::v1::test]
fn command_menus_fit_their_content() {
    let root = tempfile::tempdir().unwrap();
    // The usual test text system gives every letter the same width.
    let mut app = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new()),
    );
    let (board, cx) = open_board(&mut app, root.path());
    let (id, _) = project(cx, &board);
    let long = "A very long name that cannot fit on one line of any menu ".repeat(3);
    let (col, task, parent) = board.update(cx, |b, _| {
        let project = b
            .planner
            .projects_mut()
            .iter_mut()
            .find(|p| p.id == id)
            .unwrap();
        project.columns[1].name = long.clone();
        let col = project.columns[1].id;
        let (task, parent) = (b.planner.items()[0].id, b.planner.items()[1].id);
        b.planner.items_mut()[0].title = long.clone();
        b.planner.items_mut()[0].project = Some(id);
        (col, task, parent)
    });
    let column: &'static str = format!("column-options-{col}").leak();

    for other_labels in [false, true] {
        board.update(cx, |b, cx| {
            let project = b
                .planner
                .projects_mut()
                .iter_mut()
                .find(|p| p.id == id)
                .unwrap();
            project.favourite = other_labels;
            project.archived = other_labels;
            if other_labels {
                b.horizon_lists.insert(id);
                project.columns[1].color = 255;
            }
            let item = b
                .planner
                .items_mut()
                .iter_mut()
                .find(|i| i.id == task)
                .unwrap();
            item.priority = other_labels;
            item.done = other_labels;
            item.parent = other_labels.then_some(parent);
            cx.notify()
        });
        for window in [(1180., 680.), (480., 440.)] {
            resize(cx, window.0, window.1);
            show(cx, &board, Page::Project(id));

            let button = bounds(cx, "board-options");
            cx.simulate_click(button.center(), Modifiers::default());
            draw(cx);
            let labels = if other_labels {
                ["Group list by column", "Remove favourite", "Restore board"]
            } else {
                ["Group list by horizon", "Favourite", "Archive board"]
            };
            let rest = [
                "Rename board",
                "Duplicate board",
                "Save as template…",
                "Delete board",
            ];
            let menu = command_menu(cx, 200., window, &[&labels[..], &rest].concat());
            assert!((menu.right() - button.right()).abs() <= px(1.));
            close(cx);

            let button = bounds(cx, column);
            cx.simulate_click(button.center(), Modifiers::default());
            draw(cx);
            let colour = if other_labels {
                "✓ No colour"
            } else {
                "No colour"
            };
            let commands = [
                colour,
                "Rename column",
                "Move left",
                "Move right",
                "Collapse",
                "Delete column…",
            ];
            let menu = command_menu(cx, 224., window, &commands);
            one_line_heading(cx, menu, 20.);
            let circles = ["tint-0", "tint-1", "tint-2", "tint-3", "tint-4", "tint-5"]
                .map(|key| bounds(cx, key));
            for circle in circles {
                assert_eq!(circle.size, size(px(26.), px(26.)));
                assert_eq!(circle.top(), circles[0].top());
                assert!(circle.left() >= menu.left() + px(1.), "{circle:?}");
                assert!(circle.right() <= menu.right() - px(1.), "{circle:?}");
            }
            for pair in circles.windows(2) {
                assert_eq!(pair[1].left() - pair[0].right(), px(8.));
            }
            close(cx);

            // A right click near the far corner.
            let at = point(px(window.0 - 20.), px(window.1 - 20.));
            cx.update(|_, cx| board.update(cx, |b, cx| b.open(Panel::Menu(task), at, cx)));
            draw(cx);
            let (priority, done) = if other_labels {
                ("Remove priority", "Reopen")
            } else {
                ("Mark priority", "Complete")
            };
            let parents: &[&str] = if other_labels {
                &["Change parent…", "Unlink parent"]
            } else {
                &["Link to parent…"]
            };
            let rest = [
                priority,
                done,
                "When…",
                "Move to column…",
                "Move to board…",
                "Delete…",
            ];
            let add = board.update(cx, |b, _| match b.item(task).lane {
                Horizon::Today | Horizon::Week | Horizon::Inbox => "Add subtask",
                _ => "Add subgoal",
            });
            let commands = [&[add][..], &rest, parents].concat();
            let menu = command_menu(cx, 240., window, &commands);
            one_line_heading(cx, menu, 18.);
            close(cx);
        }
    }
}
