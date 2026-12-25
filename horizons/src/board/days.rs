use super::popover::anchor::{AnchorSource, Hang};
use super::*;
use calendar::Dragged;

fn week_dates(date: NaiveDate) -> [NaiveDate; 7] {
    let monday = Horizon::Week.start(date).unwrap();
    std::array::from_fn(|i| monday + Duration::days(i as i64))
}

fn week_label(days: &[NaiveDate; 7]) -> String {
    planning::range_label(days[0], days[6])
}

// A span's resize handles use seven equal hit targets. Preserve those boundaries
// whenever a span crosses this week, including spans beginning before Monday.
fn day_widths(items: &[Item], monday: NaiveDate) -> [f32; 7] {
    let mut busy = [false; 7];
    for (start, end) in items.iter().filter_map(Item::day_range) {
        let offset = (start - monday).num_days();
        if offset >= 7 || end < monday {
            continue;
        }
        if end != start {
            return [1. / 7.; 7];
        }
        busy[offset as usize] = true;
    }
    column_weights(busy)
}

fn column_weights(busy: [bool; 7]) -> [f32; 7] {
    // At 970 px the narrowest empty column still has room for a date and Add.
    let weights = busy.map(|has_tasks| if has_tasks { 1.28 } else { 1.0 });
    let total = weights.iter().sum::<f32>();
    weights.map(|weight| weight / total)
}

#[core::prelude::v1::test]
fn populated_days_borrow_from_empty_days() {
    let widths = column_weights([true, false, false, false, false, false, false]);
    assert!(widths[0] > widths[1]);
    assert!((widths.iter().sum::<f32>() - 1.).abs() < 0.0001);
    assert_eq!(column_weights([false; 7]), [1. / 7.; 7]);
    assert!(column_weights([true, true, true, true, true, true, false])[6] * 946. >= 108.);
}

impl Board {
    pub(super) fn reveal_period(&self) {
        let index = if self.page == Page::Month {
            let first = Horizon::Week
                .start(self.selected.with_day(1).unwrap())
                .unwrap();
            (self.selected - first).num_weeks() as usize
        } else {
            self.selected.weekday().num_days_from_monday() as usize
        };
        self.agenda.scroll_to_item(index);
    }

    fn day_heading(
        &self,
        date: NaiveDate,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = date.num_days_from_ce().cast_unsigned() as usize;
        let today = date == today_date();
        let selected = date == self.selected;
        div()
            .id(("select-day", key))
            .role(Role::Button)
            .aria_label(planning::day_label(date, today_date()))
            .aria_selected(selected)
            .map(|s| crate::board::date_picker::quiet_focus(s, p))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .when(stacked, |s| s.py_1().flex_1())
            .when(!stacked, |s| s.py_3())
            .border_b_1()
            .border_color(if selected { p.accent } else { p.line })
            .child(
                div()
                    .when(today, |s| s.text_color(p.accent))
                    .serif()
                    .text_heading()
                    // A day number sits in a compact row and has no descenders.
                    .line_height(px(24.))
                    .child(date.day().to_string()),
            )
            .child(date.format(if stacked { "%A" } else { "%a" }).to_string())
            .on_click(cx.listener(move |this, _, w, cx| {
                this.selected = date;
                this.focus.focus(w, cx);
                cx.notify()
            }))
    }

    /// The tasks of a week or month column, in the order drawn. A stacked week
    /// lists a task of several days on the first of them that it shows.
    fn column_items(&self, date: NaiveDate, stacked: bool) -> impl Iterator<Item = &Item> {
        let weekly = self.page == Page::Month;
        let lane = if weekly {
            Horizon::Week
        } else {
            Horizon::Today
        };
        let place = Placement::new(lane, date);
        self.planner.items().iter().filter(move |item| {
            if item.schedule.extra_days == 0 {
                return place.matches(item);
            }
            stacked
                && !weekly
                && item.day_range().is_some_and(|(a, b)| {
                    let monday = Horizon::Week.start(self.selected).unwrap();
                    date == a.max(monday) && date <= b
                })
        })
    }

    /// Whether the week or month columns are too wide to sit side by side.
    fn planner_stacked(&self, w: &Window) -> bool {
        let min_width = if self.page == Page::Month {
            (calendar::weeks(self.selected).len() as f32 * 158.).max(770.)
        } else {
            970.
        };
        content_width(w, self.sidebar) < min_width
    }

    /// The Week or Month page's tasks, in the order drawn.
    pub(super) fn planner_ids(&self, w: &Window) -> Vec<i64> {
        let weekly = self.page == Page::Month;
        let stacked = self.planner_stacked(w);
        let (dates, place) = if weekly {
            (
                calendar::weeks(self.selected),
                Placement::new(Horizon::Month, self.selected),
            )
        } else {
            let days = week_dates(self.selected);
            (days.to_vec(), Placement::new(Horizon::Week, days[0]))
        };
        let goals = self.planner.items().iter().filter(|i| place.matches(i));
        let mut ids: Vec<_> = goals.map(|i| i.id).collect();
        if !weekly && !stacked {
            ids.extend(self.planner.week_bars(dates[0]).iter().map(|bar| bar.2.id));
        }
        for date in dates {
            ids.extend(self.column_items(date, stacked).map(|i| i.id));
        }
        ids
    }

    fn period_column(
        &self,
        date: NaiveDate,
        stacked: bool,
        align_notes: bool,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let weekly = self.page == Page::Month;
        let lane = if weekly {
            Horizon::Week
        } else {
            Horizon::Today
        };
        let place = Placement::new(lane, date);
        let target = if weekly {
            weeks::week_anchor(self.selected, date)
        } else {
            date
        };
        let key = date.num_days_from_ce().cast_unsigned() as usize;

        let mut rows = self.column_items(date, stacked).peekable();
        // Keep the active editor full width even on an otherwise empty day.
        let header_add = stacked
            && rows.peek().is_none()
            && !self.drafts.inline.is_some_and(|(page, active)| {
                page == self.page && active.period_start() == place.period_start()
            });
        let tasks = div()
            .id(("day-tasks", key))
            .pt_1()
            .when(!stacked, |s| s.flex_1().min_h_0().overflow_y_scroll())
            .children(rows.map(|item| self.tracked_row(item, p, cx)));
        div()
            .id(("day", key))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .flex_col()
            .min_w_0()
            .px_1()
            .when(stacked, |s| s.flex_shrink_0())
            .when(stacked && !header_add, |s| s.border_b_1())
            .when(!stacked, |s| {
                s.w(relative(width)).flex_shrink_0().border_r_1()
            })
            .border_color(p.wash)
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                this.selected = target;
                this.move_task(d.0, place, cx)
            }))
            .when(weekly, |s| {
                let heading = self.week_heading(date, target, align_notes, stacked, p, cx);
                if header_add {
                    s.child(
                        div()
                            .flex()
                            .items_center()
                            .child(heading)
                            .child(self.inline_button(
                                Placement::new(lane, target),
                                key,
                                true,
                                p,
                                cx,
                            )),
                    )
                } else {
                    s.child(heading)
                }
            })
            .when(!weekly && stacked, |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .child(self.day_heading(date, true, p, cx))
                        .when(header_add, |s| {
                            s.child(self.inline_button(place, key, true, p, cx))
                        }),
                )
            })
            .children(self.availability(date, p, cx))
            .when(!header_add, |s| {
                s.child(tasks.child(self.inline_add(Placement::new(lane, target), key, p, cx)))
            })
    }

    pub(super) fn goals_bar(
        &self,
        place: Placement,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let unit = calendar::name(place.lane);
        let cell_width = relative(if stacked { 0.5 } else { 0.25 });
        let goals = self.planner.items().iter().filter(|i| place.matches(i));
        div()
            .id("planner-goals")
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .when(stacked, |s| s.flex_col().gap_1())
            .when(!stacked, |s| s.items_center().gap_3())
            .bg(p.field_hover)
            .rounded_md()
            .px_3()
            .py_1()
            .flex_shrink_0()
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| this.move_task(d.0, place, cx)))
            .child(
                div()
                    .py_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{unit} goals")),
            )
            .child(
                div()
                    .id("goals-scroll")
                    .track_scroll(&self.goal_scroll)
                    .when(!stacked, |s| s.flex_1())
                    .min_w_0()
                    // Two filled compact rows plus the next Add goal slot.
                    .max_h(px(if stacked { 156. } else { 112. }))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .children(goals.map(|i| {
                        div()
                            .w(cell_width)
                            .min_w_0()
                            .flex_shrink_0()
                            .child(self.tracked_row(i, p, cx))
                    }))
                    .child(
                        ui::keyboard_control(div().id("add-goal"), p)
                            .debug_selector(|| "add-goal".into())
                            .role(Role::Button)
                            .aria_label(format!("Add to {unit} goals"))
                            .cursor_pointer()
                            .w(cell_width)
                            .min_w_0()
                            .flex_shrink_0()
                            .rounded_md()
                            .p_2()
                            .text_color(p.muted)
                            .hover(move |s| s.bg(p.wash).text_color(p.ink))
                            .child("＋ Add goal")
                            .track_focus(&self.row_handle(focus::PAGE, focus::ADD, cx))
                            .anchor_source(&self.editors.anchors, "add-goal", Hang::Control)
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                this.add_at(place, e.position(), w, cx)
                            })),
                    ),
            )
    }

    pub(super) fn planner_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let weekly = self.page == Page::Month;
        let (dates, title, place) = if weekly {
            (
                calendar::weeks(self.selected),
                self.selected.format("%B %Y").to_string(),
                Placement::new(Horizon::Month, self.selected),
            )
        } else {
            let days = week_dates(self.selected);
            (
                days.to_vec(),
                week_label(&days),
                Placement::new(Horizon::Week, days[0]),
            )
        };
        let stacked = self.planner_stacked(w);
        let widths = if weekly || stacked {
            [1. / dates.len() as f32; 7]
        } else {
            day_widths(self.planner.items(), dates[0])
        };
        let align_notes = weekly
            && !stacked
            && dates
                .iter()
                .any(|&date| self.has_note(Placement::new(Horizon::Week, date)));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .px_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .group("period-header")
                    .h(px(56.))
                    .flex_shrink_0()
                    .when(stacked, |s| s.flex_col().justify_center().items_start())
                    .when(!stacked, |s| s.gap_2())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .max_w_full()
                            .gap_1()
                            .child(self.period_heading(
                                title,
                                if stacked { HEADING } else { DISPLAY },
                                p,
                                w,
                                cx,
                            ))
                            .child(self.note_pencil(place, p, cx))
                            .children(self.availability_status(p, cx)),
                    )
                    .when(self.has_note(place), |s| {
                        s.child(
                            self.note_line(place, p, cx)
                                .min_w_0()
                                .when(stacked, |s| s.w_full())
                                .when(!stacked, |s| s.flex_1()),
                        )
                    }),
            )
            .child(self.goals_bar(place, stacked, p, cx))
            .child(
                div()
                    .id("week-planner-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .on_drop(
                        cx.listener(|b, drag: &spans::SpanDrag, w, cx| b.drop_span(drag, w, cx)),
                    )
                    .when(!weekly && !stacked, |s| {
                        s.child(div().flex().flex_shrink_0().mt_2().children(
                            dates.iter().enumerate().map(|(index, &date)| {
                                let day = Placement::new(Horizon::Today, date);
                                self.day_heading(date, false, p, cx)
                                    .w(relative(widths[index]))
                                    .flex_shrink_0()
                                    .min_w_0()
                                    .email_drop(Destination::At(day), p, cx)
                                    .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
                                    .on_drop(cx.listener(move |b, d: &Dragged, _, cx| {
                                        b.selected = date;
                                        b.move_task(d.0, day, cx);
                                    }))
                            }),
                        ))
                        .child(self.week_spans(dates[0], p, cx))
                    })
                    .child(
                        div()
                            .id("week-days")
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when(stacked || weekly, |s| s.mt_2())
                            .when(stacked, |s| {
                                s.flex_col().track_scroll(&self.agenda).overflow_y_scroll()
                            })
                            .children(dates.into_iter().enumerate().map(|(index, date)| {
                                self.period_column(date, stacked, align_notes, widths[index], p, cx)
                            })),
                    ),
            )
    }
}

#[core::prelude::v1::test]
fn week_boundaries() {
    let days = week_dates("2027-01-01".parse().unwrap());
    assert_eq!(week_label(&days), "28 Dec 2026 – 3 Jan 2027");
    assert_eq!(week_dates(days[6]), days);
    assert_eq!(
        week_dates(days[6].succ_opt().unwrap())[0].to_string(),
        "2027-01-04"
    );
    let leap = week_dates("2028-02-29".parse().unwrap());
    assert!(week_label(&leap).starts_with("28 Feb – 5 Mar"));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_week_add_opens_full_width_for_the_correct_day() {
    let root = tempfile::tempdir().unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx);
        b.page = Page::Week;
        b.selected = day + Duration::days(1);
        b
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    let id = "inline-add-Today-739964"; // 14 December 2026, indexed by day from CE.
    let button = cx.debug_bounds(id).unwrap();
    assert!(button.center().x > px(480.));
    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("inline-input").unwrap().size.width > px(440.));
    board.update(cx, |b, _| {
        assert_eq!(b.selected, day);
        assert!(b.drafts.inline == Some((Page::Week, Placement::new(Horizon::Today, day))));
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn goal_button_advances_and_stays_visible_after_save() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx);
        b.page = Page::Month;
        b
    });
    cx.simulate_resize(size(px(560.), px(680.)));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    let first = cx.debug_bounds("add-goal").unwrap();
    cx.simulate_click(first.center(), Modifiers::default());
    draw(cx);
    let place = Placement::new(Horizon::Month, day);
    board.update(cx, |b, cx| {
        let Some(Panel::Task(task)) = &b.editors.panel else {
            panic!("Missing goal editor")
        };
        assert_eq!(
            task.plan.read(cx).unwrap().0.period_start(),
            place.period_start()
        );
    });
    for index in 0..12 {
        board.update(cx, |b, cx| {
            b.create_task(
                format!("Goal {index}"),
                place,
                None,
                Schedule::default(),
                cx,
            )
        });
        cx.run_until_parked();
        draw(cx);
        draw(cx);
        let add = cx.debug_bounds("add-goal").unwrap();
        assert_eq!(add.left() > first.left(), index % 2 == 0);
        board.update(cx, |b, _| {
            assert_eq!(b.planner.items().len(), index + 1);
            assert!(add.bottom() <= b.goal_scroll.bounds().bottom() + px(1.));
        });
    }
}
