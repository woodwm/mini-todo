use super::*;

impl Board {
    pub(in crate::board) fn pick_date(
        &mut self,
        date: NaiveDate,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        self.editors.picker = None;
        self.error = None;
        let outside = self.when_row_outside(w);
        match self.editors.panel() {
            Some(Panel::DatePicker | Panel::GoToDate) => return self.go_to_date(date, w, cx),
            Some(Panel::BatchSchedule) => self.batch(
                |i| Some(i.move_to(Placement::new(Horizon::Today, date))),
                cx,
            ),
            Some(Panel::Browse(lane)) => {
                self.periods[*lane as usize] = date;
                self.editors.close_panel();
                self.focus.focus(w, cx);
            }
            Some(Panel::When(..) | Panel::Task(_)) => {
                let Some(plan) = self.editors.plan_mut() else {
                    return;
                };
                let typing = plan.date.focus_handle(cx).is_focused(w);
                if plan.picking_end && plan.lane == Horizon::Today {
                    // Unreadable text leaves the last chosen day as the start.
                    let start = plan.day(cx).unwrap_or(plan.picked);
                    if date < start {
                        self.error = Some("Choose an end date on or after the start.".into());
                        cx.notify();
                        return;
                    }
                    plan.extra_days = (date - start).num_days() as u32;
                    plan.set_day(start, w, cx);
                } else {
                    // Before the day is set, so the field reads as a date again.
                    if plan.lane == Horizon::Inbox {
                        plan.lane = Horizon::Today;
                    }
                    plan.set_day(date, w, cx);
                }
                if outside {
                    // The calendar stays, and Return in the row applies the day.
                    plan.picking_end = false;
                    plan.date.update(cx, |field, cx| field.focus(w, cx));
                } else {
                    plan.collapse();
                    // Picking a day closes the field, which must not keep the keyboard.
                    if typing {
                        plan.focus_date_row(w, cx);
                    }
                }
            }
            Some(Panel::Field(Field::Deadline(_), f)) => {
                f.update(cx, |input, cx| input.set_value(date.to_string(), w, cx))
            }
            _ => {}
        }
        cx.notify()
    }

    pub(in crate::board) fn picker(
        &self,
        selected: Option<NaiveDate>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let today = today_date();
        let month = self.editors.picker.or(selected).unwrap_or(today);
        let navigating = matches!(
            self.editors.panel(),
            Some(Panel::DatePicker | Panel::GoToDate)
        );
        let browsing = matches!(self.editors.panel(), Some(Panel::Browse(_)));
        let lane = match self.editors.panel() {
            Some(Panel::DatePicker) => self.page.calendar_scale(),
            Some(Panel::Browse(lane)) => *lane,
            // A task with no date still gets the Day calendar.
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => match plan.lane {
                Horizon::Inbox => Horizon::Today,
                lane => lane,
            },
            _ => Horizon::Today,
        };
        let range = match self.editors.panel() {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. }))
                if plan.lane == Horizon::Today =>
            {
                plan.day(cx)
                    .map(|start| (start, start + Duration::days(plan.extra_days.into())))
            }
            _ => None,
        };
        let shortcuts: &[&str] = match lane {
            Horizon::Week => &["This week", "Next week"],
            Horizon::Month => &["This month", "Next month"],
            Horizon::Year => &["This year", "Next year"],
            _ => &["Today", "Tomorrow", "Weekend", "Next week"],
        };
        // Scheduling has the calendar and a typed date. Elsewhere "Today" navigates.
        let scheduling = self.editors.panel_kind() == Some(PanelKind::DateForm);
        // In the schedule forms the arrows are in the Tab order of `schedule_keys`.
        let arrows = match self.editors.panel() {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => {
                Some(plan.arrows.clone())
            }
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .line_height(px(18.))
            .text_detail()
            .when(!scheduling, |s| {
                s.child(div().flex().justify_between().children(
                    shortcuts.iter().copied().enumerate().map(|(i, label)| {
                        let date = if lane == Horizon::Today {
                            parse_date(label, today).unwrap()
                        } else {
                            calendar::shift(today, lane, i as i32)
                        };
                        self.action(label, p, cx, move |b, w, cx| b.pick_date(date, w, cx))
                            .debug_selector(|| format!("date-shortcut-{label}"))
                            .px_1()
                            .when(navigating || browsing, |s| s.text_detail().px_2())
                            .text_color(p.accent)
                    }),
                ))
            })
            .map(|s| {
                let (heading, step) = match lane {
                    Horizon::Month => (month.year().to_string(), 12),
                    Horizon::Year => {
                        let start = month.year() / 10 * 10;
                        (format!("{} – {}", start.max(1), start + 9), 120)
                    }
                    _ => (month.format("%B %Y").to_string(), 1),
                };
                let mut arrow = |label, delta| {
                    let next = calendar::shift(month, Horizon::Month, delta);
                    let valid = (1..=9999).contains(&next.year());
                    let name = match (lane, delta < 0) {
                        (Horizon::Month, true) => "Previous year",
                        (Horizon::Month, false) => "Next year",
                        (Horizon::Year, true) => "Previous decade",
                        (Horizon::Year, false) => "Next decade",
                        (_, true) => "Previous month",
                        (_, false) => "Next month",
                    };
                    let focus = arrows.as_ref().map(|a| a[usize::from(delta > 0)].clone());
                    let kept = focus.clone();
                    self.action(label, p, cx, move |b, w, cx| {
                        if valid {
                            b.editors.picker = Some(next);
                            cx.notify()
                        }
                        // The click moved focus to the panel.
                        if w.last_input_was_keyboard()
                            && let Some(focus) = &kept
                        {
                            focus.focus(w, cx);
                        }
                    })
                    .when_some(focus, |s, focus| s.track_focus(&focus))
                    .tab_stop(valid)
                    .aria_label(name)
                    .text_title()
                    .when(navigating && delta < 0, |s| {
                        s.debug_selector(|| "picker-previous".into())
                    })
                    .when(!valid, |s| s.opacity(0.3))
                };
                let s = s.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(arrow("‹", -step))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
                        .child(arrow("›", step)),
                );
                let cell = |date: NaiveDate| {
                    let valid = (1..=9999).contains(&date.year());
                    let picked = lane.start(date) == selected.and_then(|d| lane.start(d));
                    let name = match lane {
                        Horizon::Week => format!("Week of {date}"),
                        Horizon::Month => date.format("%B %Y").to_string(),
                        Horizon::Year => date.year().to_string(),
                        _ => date.to_string(),
                    };
                    div()
                        .id(("date-pick", date.num_days_from_ce() as u64))
                        .when(!navigating || lane != Horizon::Week, |s| {
                            s.debug_selector(|| format!("pick-{date}"))
                        })
                        // While navigating by week, each day in the row is the
                        // button instead.
                        .when(valid && !(navigating && lane == Horizon::Week), |s| {
                            let s = s.role(Role::Button).aria_label(name).aria_selected(picked);
                            // Scheduling takes a typed date and arrow keys, so
                            // its days are not Tab stops.
                            if browsing || navigating {
                                ui::keyboard_control(s, p)
                            } else {
                                s
                            }
                        })
                        .flex_1()
                        .py(px(3.))
                        .text_center()
                        .rounded_md()
                        .when(lane.start(date) == lane.start(today), |s| {
                            s.text_color(p.accent).font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(range.is_some_and(|(a, b)| a <= date && date <= b), |s| {
                            s.bg(p.accent.opacity(0.14))
                        })
                        .when(picked, |s| {
                            ui::focus_ring(s, p, ui::Ring::Outside)
                                .bg(p.accent)
                                .text_color(p.paper)
                        })
                        .when(navigating && lane == Horizon::Today && date == today, |s| {
                            s.underline()
                        })
                        .when(!valid, |s| s.opacity(0.3))
                        .when(valid, |s| {
                            s.cursor_pointer()
                                .hover(move |s| s.bg(if picked { p.accent } else { p.line }))
                        })
                };
                if matches!(lane, Horizon::Month | Horizon::Year) {
                    let years = lane == Horizon::Year;
                    let columns = if years { 5 } else { 3 };
                    return s.children((0..if years { 2 } else { 4 }).map(|row| {
                        div().flex().gap_1().children((0..columns).map(|col| {
                            let index = row * columns + col;
                            let date = if years {
                                NaiveDate::from_ymd_opt(month.year() / 10 * 10 + index, 1, 1)
                            } else {
                                month.with_day(1).unwrap().with_month(index as u32 + 1)
                            }
                            .unwrap();
                            cell(date)
                                .py_1()
                                .child(date.format(if years { "%Y" } else { "%b" }).to_string())
                                .on_click(cx.listener(move |b, _, w, cx| {
                                    if date.year() > 0 {
                                        b.pick_date(date, w, cx)
                                    }
                                }))
                        }))
                    }));
                }
                let mut weeks = calendar::weeks(month);
                if navigating || browsing {
                    // Keep the popup height steady as the user browses months.
                    let first = weeks[0];
                    weeks.extend((weeks.len()..6).map(|i| first + Duration::weeks(i as i64)));
                }
                s.child(
                    div().flex().children(
                        ["M", "T", "W", "T", "F", "S", "S"].map(|name| {
                            div().flex_1().text_center().text_color(p.muted).child(name)
                        }),
                    ),
                )
                .children(weeks.into_iter().map(|week| {
                    let days = (0..7).map(|i| week + Duration::days(i));
                    if lane == Horizon::Week {
                        // Planning assigns a week by its Monday. Navigation keeps the
                        // actual clicked day so opening Day shows that same date.
                        if navigating {
                            return cell(week)
                                .flex_none()
                                .flex()
                                .py_0()
                                .w_full()
                                .children(days.map(|day| {
                                    let valid = (1..=9999).contains(&day.year());
                                    div()
                                        .id(("week-date", day.num_days_from_ce() as u64))
                                        .debug_selector(|| format!("pick-{day}"))
                                        .flex_1()
                                        .py(px(3.))
                                        .text_center()
                                        .when(day == today, |s| {
                                            s.underline().font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .when(day.month() != month.month(), |s| s.opacity(0.6))
                                        .child(day.day().to_string())
                                        .when(valid, |s| {
                                            ui::keyboard_control(s, p)
                                                .role(Role::Button)
                                                .aria_label(format!("Week of {day}"))
                                                .aria_selected(Some(day) == selected)
                                                // The picked week fills its row with accent.
                                                .when(
                                                    selected.and_then(|d| lane.start(d))
                                                        == lane.start(week),
                                                    |s| ui::focus_ring(s, p, ui::Ring::OnAccent),
                                                )
                                                .on_click(cx.listener(move |b, _, w, cx| {
                                                    b.pick_date(day, w, cx)
                                                }))
                                        })
                                }))
                                .into_any_element();
                        }
                        return cell(week)
                            .flex_none()
                            .flex()
                            .w_full()
                            .children(days.map(|day| {
                                div()
                                    .flex_1()
                                    .text_center()
                                    .when(day == today, |s| s.underline())
                                    .when(day.month() != month.month(), |s| s.opacity(0.6))
                                    .child(day.day().to_string())
                            }))
                            .on_click(cx.listener(move |b, _, w, cx| b.pick_date(week, w, cx)))
                            .into_any_element();
                    }
                    div()
                        .flex()
                        .children(days.map(|day| {
                            cell(day)
                                .when(day.month() != month.month() && Some(day) != selected, |s| {
                                    s.opacity(0.55)
                                })
                                .child(day.day().to_string())
                                .on_click(cx.listener(move |b, _, w, cx| {
                                    if (1..=9999).contains(&day.year()) {
                                        b.pick_date(day, w, cx)
                                    }
                                }))
                        }))
                        .into_any_element()
                }))
            })
    }
}
