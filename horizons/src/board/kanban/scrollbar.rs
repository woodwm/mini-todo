//! The bar under a board that is too wide for the window: it shows which
//! columns are visible and scrolls the board when dragged or clicked.
//!
//! `gpui-component` has a scrollbar, but it overlays a viewport and sizes its
//! thumb from its own width. This track sits between two arrows, narrower than
//! the board it scrolls.
use super::*;
use gpui_kit::accesskit::Orientation;
use std::cell::Cell;

/// What the pointer is doing with the bar, kept between frames.
#[derive(Default)]
pub(in crate::board) struct Pointer {
    drag: Cell<Option<Drag>>,
    over: Cell<bool>,
}

impl Pointer {
    pub(in crate::board) fn forget(&self) {
        self.drag.set(None);
        self.over.set(false);
    }
}

/// A press on the bar that has not been released.
#[derive(Clone, Copy)]
struct Drag {
    board: i64,
    /// How far right of the thumb's left edge the pointer holds it.
    grab: Pixels,
}

/// The offset, from 0 to `total - visible`, that puts the thumb's held point
/// under the pointer. `pointer` and `grab` are measured along the track.
fn offset_at(pointer: Pixels, grab: Pixels, track: Pixels, total: f32, visible: f32) -> f32 {
    if track <= px(0.) {
        return 0.;
    }
    // Whole pixels, so that a column edge reached by dragging is exactly there.
    (f32::from(pointer - grab) / f32::from(track) * total)
        .round()
        .clamp(0., total - visible)
}

impl Board {
    /// `total` is the width of all the columns and `visible` that of the
    /// viewport, which is narrower.
    pub(super) fn board_scrollbar(
        &self,
        board: i64,
        total: f32,
        visible: f32,
        p: Palette,
    ) -> Stateful<Div> {
        let end = total - visible;
        let offset = (-f32::from(self.selection.scroll.offset().x)).clamp(0., end);
        let state = self.selection.bar.clone();
        // A hover style cannot change a size, so the line's height comes from here.
        let thick = state.over.get() || state.drag.get().is_some_and(|drag| drag.board == board);
        let scroll = self.selection.scroll.clone();
        let pointer_events = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |track, hitbox, window, _| {
                let view = window.current_view();
                let pressed = hitbox.clone();
                let width = track.size.width;
                let scroll_to = move |scroll: &ScrollHandle, x: Pixels, grab: Pixels| {
                    let to = offset_at(x - track.left(), grab, width, total, visible);
                    scroll.set_offset(point(px(-to), scroll.offset().y));
                };
                window.on_mouse_event({
                    let (scroll, state) = (scroll.clone(), state.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                            return;
                        }
                        // A new press means any earlier release was missed.
                        state.drag.set(None);
                        if !pressed.is_hovered(window) {
                            return;
                        }
                        // Nothing else hears of this press, so it cannot move
                        // focus, close a panel or save what is being typed.
                        cx.stop_propagation();
                        let offset = (-f32::from(scroll.offset().x)).clamp(0., end);
                        let thumb = width * (offset / total);
                        let length = width * (visible / total);
                        let along = event.position.x - track.left();
                        let grab = if along >= thumb && along <= thumb + length {
                            along - thumb
                        } else {
                            // Centre the view on the point, then hold it there.
                            scroll_to(&scroll, event.position.x, length / 2.);
                            length / 2.
                        };
                        state.drag.set(Some(Drag { board, grab }));
                        cx.notify(view);
                    }
                });
                // On the window, so that the drag carries on wherever the pointer goes.
                window.on_mouse_event({
                    let (scroll, state) = (scroll.clone(), state.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let over = hitbox.is_hovered(window);
                        if state.over.replace(over) != over {
                            cx.notify(view);
                        }
                        let Some(held) = state.drag.get().filter(|held| held.board == board) else {
                            return;
                        };
                        if event.pressed_button == Some(MouseButton::Left) {
                            scroll_to(&scroll, event.position.x, held.grab);
                        } else {
                            state.drag.set(None);
                        }
                        cx.notify(view);
                    }
                });
                window.on_mouse_event({
                    let state = state.clone();
                    move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture
                            && event.button == MouseButton::Left
                            && state.drag.take().is_some()
                        {
                            cx.notify(view);
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id("board-scrollbar")
            .debug_selector(|| "board-scrollbar".into())
            .role(Role::ScrollBar)
            .aria_label("Board columns")
            .aria_orientation(Orientation::Horizontal)
            .aria_numeric_value(offset.into())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(end.into())
            .flex_1()
            .h(px(16.))
            .flex()
            .items_center()
            .child(
                div()
                    .debug_selector(|| "board-scrollbar-line".into())
                    .relative()
                    .w_full()
                    .h(px(if thick { 6. } else { 3. }))
                    .rounded_full()
                    .bg(p.line)
                    .child(
                        div()
                            .absolute()
                            .debug_selector(|| "board-visible-columns".into())
                            .left(relative(offset / total))
                            .w(relative(visible / total))
                            .h_full()
                            .rounded_full()
                            .bg(p.muted),
                    ),
            )
            .child(pointer_events)
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn the_held_point_stays_under_the_pointer_between_both_ends() {
    let at = |x: f32| offset_at(px(x), px(20.), px(500.), 1000., 600.);
    assert_eq!(at(20.), 0.);
    assert_eq!(at(120.), 200.);
    assert_eq!(at(220.), 400.);
    assert_eq!(at(-300.), 0.);
    assert_eq!(at(900.), 400.);
    assert_eq!(offset_at(px(50.), px(0.), px(0.), 1000., 600.), 0.);
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod interaction {
    use super::*;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, size};

    fn open<'a>(
        cx: &'a mut TestAppContext,
        root: &std::path::Path,
    ) -> (Entity<Board>, &'a mut VisualTestContext, Workspace) {
        let today = today_date();
        let db = Workspace::open(root, false, today).unwrap();
        seed_board_demo(&db, today).unwrap();
        let (items, projects) = db.read_snapshot(true).unwrap();
        let saved = db.clone();
        cx.update(gpui_kit::init);
        let (board, cx) = cx.add_window_view(|w, cx| {
            let page = Page::Project(projects[0].id);
            let mut b = Board::new(db, items, projects, false, w, cx);
            b.page = page;
            b
        });
        cx.simulate_resize(size(px(560.), px(680.)));
        draw(cx);
        (board, cx, saved)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }

    fn bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(name).unwrap()
    }

    fn offset(board: &Entity<Board>, cx: &mut VisualTestContext) -> f32 {
        board.read_with(cx, |b, _| -f32::from(b.selection.scroll.offset().x))
    }

    fn end(board: &Entity<Board>, cx: &mut VisualTestContext) -> f32 {
        board.read_with(cx, |b, _| f32::from(b.selection.scroll.max_offset().x))
    }

    fn down(cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        draw(cx);
    }

    fn drag(cx: &mut VisualTestContext, to: Point<Pixels>) {
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        draw(cx);
    }

    fn up(cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        draw(cx);
    }

    fn close(a: f32, b: f32) {
        assert!((a - b).abs() <= 1., "{a} is not {b}");
    }

    #[::core::prelude::v1::test]
    fn dragging_the_thumb_scrolls_the_board_until_release() {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx, db) = open(&mut app, root.path());
        let saved = db.load().unwrap();
        let track = bounds(cx, "board-scrollbar");
        let thumb = bounds(cx, "board-visible-columns");
        let row = bounds(cx, "Next column");
        assert_eq!(track.size.height, px(16.));
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(3.));
        let end = end(&board, cx);
        // The columns are wider than the viewport by exactly the hidden part.
        let visible = board.read_with(cx, |b, _| f32::from(b.selection.scroll.bounds().size.width));
        let ratio = (visible + end) / f32::from(track.size.width);

        // The top of the hit area answers, well clear of the thin line.
        let start = point(thumb.center().x, track.top() + px(1.));
        cx.simulate_mouse_move(start, None, Modifiers::default());
        draw(cx);
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(6.));
        assert_eq!(bounds(cx, "board-scrollbar"), track);
        assert_eq!(bounds(cx, "Next column"), row);
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
        draw(cx);
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(3.));
        down(cx, start);
        assert_eq!(offset(&board, cx), 0.);
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(6.));
        assert_eq!(bounds(cx, "board-scrollbar"), track);
        assert_eq!(bounds(cx, "Next column"), row);

        drag(cx, start + point(px(40.), px(0.)));
        close(offset(&board, cx), 40. * ratio);
        close(
            f32::from(bounds(cx, "board-visible-columns").left() - thumb.left()),
            40.,
        );
        // Far above and below the bar, and left of where it started.
        drag(cx, point(start.x + px(20.), px(20.)));
        close(offset(&board, cx), 20. * ratio);
        drag(cx, point(start.x + px(30.), px(900.)));
        close(offset(&board, cx), 30. * ratio);
        drag(cx, point(px(2000.), px(-200.)));
        assert_eq!(offset(&board, cx), end);
        drag(cx, point(px(-500.), start.y));
        assert_eq!(offset(&board, cx), 0.);
        drag(cx, start + point(px(25.), px(0.)));
        close(offset(&board, cx), 25. * ratio);

        // Released outside the window.
        up(cx, point(px(900.), px(900.)));
        let left = offset(&board, cx);
        drag(cx, start + point(px(60.), px(0.)));
        assert_eq!(offset(&board, cx), left);
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
        draw(cx);
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(3.));

        // A release that never arrives ends at the next move with nothing held.
        let thumb = bounds(cx, "board-visible-columns");
        down(cx, thumb.center());
        assert_eq!(offset(&board, cx), left);
        cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
        draw(cx);
        drag(cx, point(px(500.), px(10.)));
        assert_eq!(offset(&board, cx), left);
        assert_eq!(bounds(cx, "board-scrollbar-line").size.height, px(3.));

        assert!(db.load().unwrap() == saved);
        board.read_with(cx, |b, _| {
            assert!(b.selection.ids.is_empty() && !b.planner.can_undo());
        });
    }

    #[::core::prelude::v1::test]
    fn pressing_the_track_centres_the_view_there_and_only_for_the_left_button() {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx, _) = open(&mut app, root.path());
        let track = bounds(cx, "board-scrollbar");
        let thumb = bounds(cx, "board-visible-columns");
        let end = end(&board, cx);
        let visible = board.read_with(cx, |b, _| f32::from(b.selection.scroll.bounds().size.width));
        let total = visible + end;
        let at = |part: f32| point(track.left() + track.size.width * part, track.center().y);

        for press in [at(0.8), thumb.center()] {
            cx.simulate_mouse_down(press, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_move(at(0.9), MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at(0.9), MouseButton::Right, Modifiers::default());
            draw(cx);
            assert_eq!(offset(&board, cx), 0.);
        }

        // Just past the thumb, which covers a little over half the track.
        assert!(thumb.right() < at(0.6).x);
        down(cx, at(0.6));
        close(offset(&board, cx), 0.6 * total - visible / 2.);
        // Holding on carries the view along.
        drag(cx, at(0.65));
        close(offset(&board, cx), 0.65 * total - visible / 2.);
        up(cx, at(0.65));

        down(cx, at(0.999));
        up(cx, at(0.999));
        assert_eq!(offset(&board, cx), end);
        down(cx, at(0.001));
        up(cx, at(0.001));
        assert_eq!(offset(&board, cx), 0.);
    }

    #[::core::prelude::v1::test]
    fn arrows_and_the_wheel_carry_on_from_where_a_drag_stopped() {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx, _) = open(&mut app, root.path());
        let stop_at = |cx: &mut VisualTestContext, delta: f32| {
            let start = bounds(cx, "board-visible-columns").center();
            down(cx, start);
            drag(cx, start + point(px(delta), px(0.)));
            up(cx, start + point(px(delta), px(0.)));
        };
        stop_at(cx, 40.);
        let partway = offset(&board, cx);
        assert!(partway > 0. && partway < 192., "{partway}");
        for (arrow, target) in [("Next column", 192.), ("Previous column", 0.)] {
            let at = bounds(cx, arrow).center();
            cx.simulate_click(at, Modifiers::default());
            draw(cx);
            assert_eq!(offset(&board, cx), target);
        }
        stop_at(cx, 40.);
        let at = bounds(cx, "Previous column").center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        assert_eq!(offset(&board, cx), 0.);

        let thumb = bounds(cx, "board-visible-columns");
        let view = board.read_with(cx, |b, _| b.selection.scroll.bounds());
        cx.simulate_event(ScrollEvent {
            position: view.center(),
            delta: ScrollDelta::Pixels(point(px(-100.), px(0.))),
            ..Default::default()
        });
        draw(cx);
        assert_eq!(offset(&board, cx), 100.);
        assert!(bounds(cx, "board-visible-columns").left() > thumb.left());
    }

    #[::core::prelude::v1::test]
    fn the_offset_stays_in_range_as_the_board_and_window_change() {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx, _) = open(&mut app, root.path());
        let start = bounds(cx, "board-visible-columns").center();
        down(cx, start);
        drag(cx, start + point(px(1000.), px(0.)));
        let narrow = end(&board, cx);
        assert_eq!(offset(&board, cx), narrow);

        cx.simulate_resize(size(px(700.), px(680.)));
        draw(cx);
        let wider = end(&board, cx);
        assert!(wider < narrow && offset(&board, cx) <= wider);
        drag(cx, start + point(px(1000.), px(0.)));
        assert_eq!(offset(&board, cx), wider);

        board.update(cx, |b, cx| {
            b.planner.projects_mut()[0].columns.pop();
            cx.notify();
        });
        draw(cx);
        assert!(offset(&board, cx) <= end(&board, cx));
        drag(cx, start + point(px(1000.), px(0.)));
        assert_eq!(offset(&board, cx), end(&board, cx));

        // A board that fits has no bar, and forgets the press.
        cx.simulate_resize(size(px(1400.), px(680.)));
        draw(cx);
        assert!(cx.debug_bounds("board-scrollbar").is_none());
        assert_eq!(offset(&board, cx), 0.);
        cx.simulate_resize(size(px(560.), px(680.)));
        draw(cx);
        drag(cx, start + point(px(1000.), px(0.)));
        assert_eq!(offset(&board, cx), 0.);
    }

    #[::core::prelude::v1::test]
    fn pressing_the_bar_leaves_typing_and_open_panels_alone() {
        let root = tempfile::tempdir().unwrap();
        let mut app = TestAppContext::single();
        let (board, cx, db) = open(&mut app, root.path());
        let saved = db.load().unwrap();
        let project = board.read_with(cx, |b, _| b.planner.projects()[0].clone());
        let column = project.columns[0].id;
        board.update_in(cx, |b, w, cx| {
            b.drafts.adding_card = Some(Assignment {
                project: ProjectId(project.id),
                column: Some(ColumnId(column)),
            });
            b.capture.update(cx, |field, cx| field.focus(w, cx));
            cx.notify();
        });
        draw(cx);
        cx.simulate_input("Half typed");
        let at = bounds(cx, "board-visible-columns").center();
        down(cx, at);
        drag(cx, at + point(px(40.), px(0.)));
        up(cx, at + point(px(40.), px(0.)));
        assert!(offset(&board, cx) > 0.);
        board.update_in(cx, |b, w, cx| {
            assert!(b.capture.read(cx).focus_handle(cx).is_focused(w));
            assert_eq!(b.capture.read(cx).value(), "Half typed");
            assert!(b.drafts.adding_card.is_some());
        });

        board.update_in(cx, |b, _, cx| {
            b.drafts.adding_card = None;
            b.editors.panel = Some(Panel::ColumnMenu(project.id, column));
            cx.notify();
        });
        draw(cx);
        let at = bounds(cx, "board-visible-columns").center();
        let menu = bounds(cx, "property-panel");
        assert!(!menu.contains(&at));
        down(cx, at);
        up(cx, at);
        board.read_with(cx, |b, _| assert!(b.editors.panel.is_some()));

        assert!(db.load().unwrap() == saved);
        board.read_with(cx, |b, _| {
            assert!(b.selection.ids.is_empty() && !b.planner.can_undo());
        });
    }
}
