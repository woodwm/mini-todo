use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
enum Part {
    Start,
    Body,
    End,
}

pub(super) struct State {
    scroll: ScrollHandle,
    // The day under the pointer when a bar was pressed.
    grab: Rc<Cell<NaiveDate>>,
}

impl State {
    pub(super) fn new(today: NaiveDate) -> Self {
        Self {
            scroll: ScrollHandle::new(),
            grab: Rc::new(Cell::new(today)),
        }
    }
}

#[derive(Clone)]
pub(super) struct SpanDrag {
    id: i64,
    start: NaiveDate,
    end: NaiveDate,
    monday: NaiveDate,
    grid: ScrollHandle,
    part: Part,
    grabbed: Rc<Cell<NaiveDate>>,
}

impl SpanDrag {
    fn day(&self, x: Pixels) -> NaiveDate {
        let bounds = self.grid.bounds();
        let column =
            (7. * f32::from(x - bounds.left()) / f32::from(bounds.size.width)).floor() as i64;
        self.monday + Duration::days(column.clamp(0, 6))
    }

    fn proposed(&self, x: Pixels) -> (NaiveDate, NaiveDate) {
        let day = self.day(x);
        match self.part {
            Part::Start => (day.min(self.end), self.end),
            Part::End => (self.start, day.max(self.start)),
            Part::Body => {
                let delta = day - self.grabbed.get();
                (self.start + delta, self.end + delta)
            }
        }
    }
}

impl Render for SpanDrag {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (a, b) = self.proposed(w.mouse_position().x);
        let label = if a == b {
            planning::day_label(a, today_date())
        } else {
            planning::range_label(a, b)
        };
        calendar::drag_preview(w, cx, label)
    }
}

impl Board {
    pub(super) fn drop_span(&mut self, drag: &SpanDrag, w: &Window, cx: &mut Context<Self>) {
        let (a, b) = drag.proposed(w.mouse_position().x);
        if (a, b) == (drag.start, drag.end) {
            return;
        }
        let Some(item) = self
            .planner
            .items()
            .iter()
            .find(|i| i.id == drag.id && i.day_range() == Some((drag.start, drag.end)))
        else {
            return;
        };
        let schedule = Schedule {
            extra_days: (b - a).num_days() as u32,
            ..item.schedule
        };
        self.write(
            item.edit(
                item.title.clone(),
                Placement::new(Horizon::Today, a),
                schedule,
            ),
            cx,
        );
    }

    /// The tasks of several days that touch a week, in the order drawn.
    pub(super) fn week_bars(&self, monday: NaiveDate) -> Vec<(NaiveDate, NaiveDate, &Item)> {
        let sunday = monday + Duration::days(6);
        let mut spans: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter_map(|i| {
                let (a, b) = i.day_range()?;
                (a < b && a <= sunday && b >= monday).then_some((a, b, i))
            })
            .collect();
        spans.sort_by_key(|(a, b, _)| (*a, *b));
        spans
    }

    pub(super) fn week_spans(&self, monday: NaiveDate, p: Palette, cx: &mut Context<Self>) -> Div {
        let sunday = monday + Duration::days(6);
        let spans = self.week_bars(monday);
        if spans.is_empty() {
            return div();
        }
        // Reuse the first free row. Clip only the visual segment, never its dates.
        let mut ends = Vec::new();
        let mut bars = div().relative().w_full().flex_shrink_0();
        for (start, end, item) in spans {
            let row = ends.iter().position(|&d| d < start).unwrap_or(ends.len());
            if row == ends.len() {
                ends.push(end)
            } else {
                ends[row] = end;
            }
            let first = (start.max(monday) - monday).num_days();
            let last = (end.min(sunday) - monday).num_days();
            let id = item.id;
            let drag = |part| SpanDrag {
                id,
                start,
                end,
                monday,
                grid: self.spans.scroll.clone(),
                part,
                // A redraw can replace the gesture handler between mouse-down and drag start.
                grabbed: self.spans.grab.clone(),
            };
            let edge = |left: bool| {
                let clipped = if left { start < monday } else { end > sunday };
                div()
                    .id((if left { "span-left" } else { "span-right" }, id as u64))
                    .debug_selector(|| {
                        if left {
                            "span-left".into()
                        } else {
                            "span-right".into()
                        }
                    })
                    .w(px(10.))
                    .h_full()
                    .flex_shrink_0()
                    .text_detail()
                    .text_color(p.muted)
                    .when(clipped, |s| s.child(if left { "‹" } else { "›" }))
                    .when(!clipped, |s| {
                        s.cursor(CursorStyle::ResizeLeftRight)
                            .hover(move |s| s.bg(p.accent.opacity(0.25)))
                            .on_drag(
                                drag(if left { Part::Start } else { Part::End }),
                                |d, _, _, cx| cx.new(|_| d.clone()),
                            )
                    })
            };
            let body = drag(Part::Body);
            let down = body.clone();
            bars = bars.child(
                div()
                    .absolute()
                    .top(px(row as f32 * 30. + 2.))
                    .left(relative(first as f32 / 7.))
                    .w(relative((last - first + 1) as f32 / 7.))
                    .px(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .rounded_md()
                            .overflow_hidden()
                            .h(px(26.))
                            .bg(p.accent.opacity(0.10))
                            .child(edge(true))
                            .child(self.tick(item, p, cx))
                            .child(
                                div()
                                    .id(("span-body", id as u64))
                                    .debug_selector(|| "span-body".into())
                                    .role(Role::Button)
                                    .aria_label(format!(
                                        "{}, {} to {}",
                                        item.title,
                                        start.format("%-d %b"),
                                        end.format("%-d %b")
                                    ))
                                    .map(|s| crate::board::date_picker::quiet_focus(s, p))
                                    .track_focus(&self.row_handle(id, focus::TASK, cx))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_detail()
                                    .line_height(px(26.))
                                    .when(item.done, |s| s.line_through().text_color(p.muted))
                                    .cursor_pointer()
                                    .hover(move |s| s.text_color(p.accent))
                                    .child(item.title.clone())
                                    .on_mouse_down(MouseButton::Left, move |e, _, _| {
                                        down.grabbed.set(down.day(e.position.x))
                                    })
                                    .on_drag(body, |d, _, _, cx| cx.new(|_| d.clone()))
                                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                        b.open(Panel::Inspect(id, None), e.position(), cx)
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |b, e: &MouseDownEvent, _, cx| {
                                            b.open(Panel::Menu(id), e.position, cx)
                                        }),
                                    ),
                            )
                            .child(edge(false)),
                    ),
            );
        }
        let height = px(ends.len() as f32 * 30.);
        div().flex_shrink_0().child(
            div()
                .id("week-spans")
                .debug_selector(|| "week-spans".into())
                .h(height.min(px(90.)))
                .track_scroll(&self.spans.scroll)
                .overflow_y_scroll()
                .child(bars.h(height)),
        )
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn schedule_and_resize_a_week_span() {
    let temp = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2027-03-08".parse().unwrap();
    let db = Workspace::open(temp.path(), false, day).unwrap();
    let id = db
        .commit(Change::Create {
            title: "Conference".into(),
            place: Placement::new(Horizon::Today, day),
            parent: None,
            schedule: Schedule::default(),
            project: None,
        })
        .unwrap()
        .created
        .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.selected = day;
        b.page = Page::Week;
        b
    });
    cx.simulate_resize(size(px(1230.), px(820.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    draw(cx);
    assert!(cx.debug_bounds("week-spans").is_none());
    cx.update(|w, cx| board.update(cx, |b, cx| b.open_when(id, point(px(32.), px(50.)), w, cx)));
    draw(cx);
    let add = cx.debug_bounds("choose-end-date").unwrap().center();
    cx.simulate_click(add, Modifiers::default());
    draw(cx);
    let early = cx.debug_bounds("pick-2027-03-07").unwrap().center();
    cx.simulate_click(early, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).error.is_some()));
    let end = cx.debug_bounds("pick-2027-03-10").unwrap().center();
    cx.simulate_click(end, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| board.update(cx, |b, cx| b.save(cx)));
    draw(cx);
    let check = |start: i64, end: i64| {
        let tasks = db.load().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(
            tasks[0].day_range(),
            Some((day + Duration::days(start), day + Duration::days(end)))
        );
    };
    check(0, 2);
    let bounds = cx.debug_bounds("week-spans").unwrap();
    let drag = |source: &'static str, to: usize, cx: &mut VisualTestContext| {
        let from = cx.debug_bounds(source).unwrap().center();
        let target = point(
            bounds.left() + bounds.size.width * ((to as f32 + 0.5) / 7.),
            from.y,
        );
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(
            from + point(px(7.), px(0.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        draw(cx);
        cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("task-drag-preview").is_some());
        cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
        draw(cx);
    };
    let right = cx.debug_bounds("span-right").unwrap().center();
    cx.simulate_mouse_down(right, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        right + point(px(100.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(right, MouseButton::Left, Modifiers::default());
    draw(cx);
    check(0, 2);
    drag("span-right", 4, cx);
    check(0, 4);
    drag("span-left", 1, cx);
    check(1, 4);
    drag("span-body", 4, cx);
    check(2, 5);
    drag("span-left", 5, cx);
    check(5, 5);
    assert!(cx.debug_bounds("week-spans").is_none());
    cx.simulate_keystrokes("cmd-z");
    draw(cx);
    check(2, 5);
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::CalendarGrid;
            cx.notify()
        })
    });
    draw(cx);
    let from = cx
        .debug_bounds("calendar-range-2027-03-11")
        .unwrap()
        .center();
    let to = cx
        .debug_bounds("calendar-Today-2027-03-12")
        .unwrap()
        .center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        from + point(px(8.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    draw(cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    draw(cx);
    check(3, 6);
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::Week;
            cx.notify()
        })
    });
    // A continuation and a later disjoint task can share a row.
    for (offset, extra_days) in [(-2, 3), (2, 1)] {
        db.commit(Change::Create {
            title: "Trip".into(),
            place: Placement::new(Horizon::Today, day + Duration::days(offset)),
            parent: None,
            schedule: Schedule {
                extra_days,
                ..Default::default()
            },
            project: None,
        })
        .unwrap();
    }
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            *b.planner.items_mut() = db.load().unwrap();
            cx.notify()
        })
    });
    draw(cx);
    assert_eq!(cx.debug_bounds("week-spans").unwrap().size.height, px(60.));
    cx.simulate_resize(size(px(560.), px(620.)));
    draw(cx);
    assert!(cx.debug_bounds("week-spans").is_none());
}
