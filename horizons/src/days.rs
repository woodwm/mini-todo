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
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_3()
            .border_b_1()
            .border_color(if selected { p.accent } else { p.line })
            .when(today, |s| s.text_color(p.accent))
            .child(
                div()
                    .font_family("Georgia")
                    .text_size(px(22.))
                    .child(date.day().to_string()),
            )
            .child(date.format(if stacked { "%A" } else { "%a" }).to_string())
            .on_click(cx.listener(move |this, _, w, cx| {
                this.selected = date;
                this.focus.focus(w, cx);
                cx.notify()
            }))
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
        let today = date == lane.start(today_date()).unwrap();

        let add = self.inline_add(Placement::new(lane, target), key, p, cx);
        let tasks = div()
            .id(("day-tasks", key))
            .pt_1()
            .when(!stacked, |s| s.flex_1().min_h_0().overflow_y_scroll())
            .children(
                self.items
                    .iter()
                    .filter(|item| {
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
                    .map(|item| self.row(item, p, cx)),
            )
            .child(add);
        div()
            .id(("day", key))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .flex_col()
            .min_w_0()
            .px_1()
            .when(stacked, |s| s.flex_shrink_0().border_b_1())
            .when(!stacked, |s| {
                s.w(relative(width)).flex_shrink_0().border_r_1()
            })
            .border_color(p.line)
            .when(today, |s| s.bg(p.today))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                this.selected = target;
                this.move_task(d.0, place, cx)
            }))
            .when(weekly, |s| {
                s.child(self.week_heading(date, target, align_notes, p, cx))
            })
            .when(!weekly && stacked, |s| {
                s.child(self.day_heading(date, true, p, cx))
            })
            .child(tasks)
    }

    pub(super) fn goals_bar(
        &self,
        place: Placement,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let unit = calendar::name(place.lane);
        let goals = self.items.iter().filter(|i| place.matches(i));
        div()
            .id("planner-goals")
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .items_center()
            .bg(p.wash)
            .rounded_md()
            .px_3()
            .py_1()
            .gap_3()
            .flex_shrink_0()
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| this.move_task(d.0, place, cx)))
            .child(
                div()
                    .id("add-goal")
                    .cursor_pointer()
                    .text_color(p.accent)
                    .py_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{unit} goals  ＋"))
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        this.add_at(place, e.position(), w, cx)
                    })),
            )
            .child(
                div()
                    .id("goals-scroll")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(112.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .when(goals.clone().next().is_none(), |s| {
                                s.child(div().text_xs().text_color(p.muted).child(format!(
                                    "Drag a task here to plan it for the {}.",
                                    unit.to_lowercase()
                                )))
                            })
                            .children(goals.map(|i| {
                                div()
                                    .w(relative(if stacked { 0.5 } else { 0.25 }))
                                    .min_w_0()
                                    .child(self.row(i, p, cx))
                            })),
                    ),
            )
    }

    pub(super) fn planner_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let weekly = self.page == Page::Month;
        let (dates, title, place) = if weekly {
            (
                calendar::weeks(self.selected),
                planning::month_label(self.selected, today_date()),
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
        let min_width = if weekly {
            (dates.len() as f32 * 158.).max(770.)
        } else {
            970.
        };
        let stacked = content_width(w, self.sidebar) < min_width;
        let widths = if weekly || stacked {
            [1. / dates.len() as f32; 7]
        } else {
            day_widths(&self.items, dates[0])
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
                    .justify_between()
                    .h(px(56.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .group("period-header")
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .when(stacked, |s| s.flex_col())
                            .when(!stacked, |s| s.items_center().gap_2())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .font_family("Georgia")
                                            .text_size(px(if stacked { 21. } else { 26. }))
                                            .child(title),
                                    )
                                    .child(self.note_pencil(place, p, cx)),
                            )
                            .when(self.has_note(place), |s| {
                                s.child(
                                    self.note_line(place, p, cx)
                                        .min_w_0()
                                        .when(!stacked, |s| s.flex_1()),
                                )
                            }),
                    )
                    .child(self.controls(5, p, cx)),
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
                                    .border_r_1()
                                    .when(date == today_date(), |s| s.bg(p.today))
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
