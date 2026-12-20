use super::*;

pub(super) fn parse_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    let date = match text.as_str() {
        "today" => today,
        "tomorrow" => today + Duration::days(1),
        "next week" => Horizon::Week.start(today)? + Duration::weeks(1),
        "weekend" | "this weekend" => {
            today
                + Duration::days((5 - today.weekday().num_days_from_monday() as i64).rem_euclid(7))
        }
        _ => {
            if let Ok(day) = text.parse::<chrono::Weekday>() {
                today
                    + Duration::days(
                        1 + (day.num_days_from_monday() as i64
                            - today.weekday().num_days_from_monday() as i64
                            - 1)
                        .rem_euclid(7),
                    )
            } else {
                text.parse().ok()?
            }
        }
    };
    (1..=9999).contains(&date.year()).then_some(date)
}

#[derive(Clone)]
pub(super) struct Reorder(pub i64);
impl Render for Reorder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .rounded_md()
            .p_2()
            .child("Move here")
    }
}

struct Hint(&'static str);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .text_xs()
            .rounded_md()
            .px_2()
            .py_1()
            .child(self.0)
    }
}
pub(super) fn hint(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| Hint(text)).into()
}

pub(super) fn when_label(lane: Horizon, date: Option<NaiveDate>, today: NaiveDate) -> String {
    match lane {
        Horizon::Inbox => "Inbox · Unscheduled".into(),
        Horizon::Lifetime => "Lifetime · Anytime".into(),
        lane => match date {
            None => "Choose a date".into(),
            Some(d) => match lane {
                Horizon::Today if d == today => format!("Today, {}", d.format("%-d %b")),
                Horizon::Today if d == today + Duration::days(1) => {
                    format!("Tomorrow, {}", d.format("%-d %b"))
                }
                Horizon::Today => d.format("%a, %-d %b %Y").to_string(),
                Horizon::Week => lane
                    .start(d)
                    .unwrap()
                    .format("Week of %-d %b %Y")
                    .to_string(),
                _ => lane.subtitle(d),
            },
        },
    }
}

impl Board {
    fn reorder_group(&self, i: &Item, target: &Item) -> bool {
        if i.done || target.done {
            return false;
        }
        match self.page {
            Page::Project(id) => {
                i.project == Some(id) && target.project == Some(id) && i.column == target.column
            }
            Page::Today | Page::Upcoming => agenda::same_group(i, target, self.page),
            _ => i.lane == target.lane && i.period == target.period,
        }
    }

    fn reorder(&mut self, from: i64, to: i64, cx: &mut Context<Self>) {
        if from == to || self.busy {
            return;
        }
        let target = self.item(to);
        let mut ids: Vec<_> = self
            .items
            .iter()
            .filter(|i| self.reorder_group(i, target))
            .map(|i| i.id)
            .collect();
        let (Some(a), Some(b)) = (
            ids.iter().position(|id| *id == from),
            ids.iter().position(|id| *id == to),
        ) else {
            self.error = Some(
                match self.page {
                    Page::Today => "Reorder within the same section and start time.",
                    Page::Upcoming => "Reorder within a date. Use When to change dates.",
                    Page::Project(_) => "Reorder within the same column.",
                    _ => "Reorder open tasks within the same period.",
                }
                .into(),
            );
            cx.notify();
            return;
        };
        ids.remove(a);
        ids.insert(b, from);
        self.write(Change::Order(ids), cx);
    }

    pub(super) fn row_tools(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let flag = item.priority;
        // Keep narrow horizons aligned. Their star doubles as the drag handle.
        if self.page == Page::Horizons {
            return div().flex_shrink_0().child(
                div()
                    .id(("compact-priority", id as u64))
                    .tooltip(hint("Click to toggle priority · Drag to reorder"))
                    .cursor(CursorStyle::OpenHand)
                    .py_1()
                    .text_color(if flag { p.accent } else { p.muted })
                    .hover(move |s| s.text_color(p.accent))
                    .child(if flag { "★" } else { "☆" })
                    .on_drag(Reorder(id), |d, _, _, cx| cx.new(|_| d.clone()))
                    .on_click(
                        cx.listener(move |b, _, _, cx| b.write(Change::Priority(id, !flag), cx)),
                    ),
            );
        }
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(!self.selection.review, |s| {
                s.child(
                    div()
                        .id(("sort", id as u64))
                        .tooltip(hint("Drag to reorder within this group"))
                        .cursor(CursorStyle::OpenHand)
                        .text_color(p.muted)
                        .px_1()
                        .py_1()
                        .child("⠿")
                        .on_drag(Reorder(id), |d, _, _, cx| cx.new(|_| d.clone())),
                )
            })
            .child(
                div()
                    .id(("priority", id as u64))
                    .tooltip(hint(if flag {
                        "Remove priority"
                    } else {
                        "Mark as priority"
                    }))
                    .cursor_pointer()
                    .px_1()
                    .py_1()
                    .rounded_sm()
                    .text_color(if flag { p.accent } else { p.muted })
                    .hover(move |s| s.bg(p.line))
                    .child(if flag { "★" } else { "☆" })
                    .on_click(
                        cx.listener(move |b, _, _, cx| b.write(Change::Priority(id, !flag), cx)),
                    ),
            )
    }
    pub(super) fn sort_target(
        &self,
        el: Stateful<Div>,
        id: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let board = cx.weak_entity();
        el.drag_over::<Reorder>(move |s, d, _, cx| {
            let Some(entity) = board.upgrade() else {
                return s;
            };
            let board = entity.read(cx);
            if d.0 == id || board.busy {
                return s;
            }
            let Some((from, source)) = board.items.iter().enumerate().find(|(_, i)| i.id == d.0)
            else {
                return s;
            };
            let Some((to, target)) = board.items.iter().enumerate().find(|(_, i)| i.id == id)
            else {
                return s;
            };
            if !board.reorder_group(source, target) {
                return s;
            }
            let s = s.bg(p.wash).border_color(p.accent);
            if (from < to) != (board.page == Page::Inbox) {
                s.border_b_1()
            } else {
                s.border_t_1()
            }
        })
        .on_drop(cx.listener(move |b, d: &Reorder, _, cx| b.reorder(d.0, id, cx)))
    }

    fn apply_when(&mut self, id: i64, place: Placement, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.panel = None;
        self.picker = None;
        self.move_task(id, place, cx);
        cx.notify();
    }

    pub(super) fn when_menu(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        let today = today_date();
        let item = self.item(id);
        let initial = if item.lane.undated() {
            Horizon::Today
        } else {
            item.lane
        };
        let calendar = self.action("Choose date…", p, cx, move |b, _, cx| {
            b.open(Panel::ChooseDate(id, initial), b.position, cx)
        });
        let mut choice = |label, lane, date| {
            let place = Placement::new(lane, date);
            self.action(label, p, cx, move |b, _, cx| b.apply_when(id, place, cx))
                .when(place.matches(item), |s| s.bg(p.wash).text_color(p.accent))
        };
        let divider = || div().h(px(1.)).my_1().bg(p.line);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .px_2()
                    .pb_1()
                    .text_xs()
                    .text_color(p.muted)
                    .child("When"),
            )
            .child(choice("Today", Horizon::Today, today))
            .child(choice(
                "Tomorrow",
                Horizon::Today,
                today + Duration::days(1),
            ))
            .child(calendar)
            .child(divider())
            .child(choice("This week", Horizon::Week, today))
            .child(choice("This month", Horizon::Month, today))
            .child(choice("This year", Horizon::Year, today))
            .child(divider())
            .child(choice("Lifetime", Horizon::Lifetime, today))
            .child(choice("Inbox", Horizon::Inbox, today))
            .when(item.lane == Horizon::Today, |s| {
                let time = item
                    .schedule
                    .block
                    .map(hours::range)
                    .unwrap_or_else(|| "Add time".into());
                s.child(divider())
                    .child(editor::property_row("Time", time, p).on_click(cx.listener(
                        move |b, e: &ClickEvent, w, cx| {
                            b.edit_field(Field::Time(id), e.position(), w, cx)
                        },
                    )))
                    .child(
                        editor::property_row("Repeat", item.schedule.repeat.label().into(), p)
                            .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                b.open(Panel::Repeat(id), e.position(), cx)
                            })),
                    )
            })
    }

    pub(super) fn choose_period(
        &self,
        id: i64,
        lane: Horizon,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = [Horizon::Today, Horizon::Week, Horizon::Month, Horizon::Year].map(|unit| {
            self.action(calendar::name(unit), p, cx, move |b, _, cx| {
                b.panel = Some(Panel::ChooseDate(id, unit));
                cx.notify()
            })
            .flex_1()
            .text_center()
            .when(unit == lane, |s| s.bg(p.ink).text_color(p.paper))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.action("‹ When", p, cx, move |b, _, cx| {
                    b.open(Panel::When(id), b.position, cx)
                })
                .text_color(p.muted),
            )
            .child(div().flex().gap_1().children(choices))
            .when(lane != Horizon::Today, |s| {
                s.child(div().text_xs().text_color(p.muted).child(format!(
                    "Pick any day in the {} you want.",
                    calendar::name(lane).to_lowercase()
                )))
            })
            .child(self.picker(self.item(id).period, true, p, cx))
    }

    fn pick_date(&mut self, date: NaiveDate, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.picker = None;
        self.error = None;
        match &self.panel {
            Some(Panel::BatchSchedule) => self.batch(
                |i| Some(i.move_to(Placement::new(Horizon::Today, date))),
                cx,
            ),
            Some(Panel::ChooseDate(id, lane)) => {
                let (id, lane) = (*id, *lane);
                self.apply_when(id, Placement::new(lane, date), cx);
            }
            Some(Panel::Task(t)) => t
                .date
                .update(cx, |input, cx| input.set_value(date.to_string(), w, cx)),
            Some(Panel::Field(Field::Deadline(_), f)) => {
                f.update(cx, |input, cx| input.set_value(date.to_string(), w, cx))
            }
            _ => {}
        }
        cx.notify()
    }

    pub(super) fn picker(
        &self,
        selected: Option<NaiveDate>,
        direct: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let today = today_date();
        let month = self.picker.or(selected).unwrap_or(today);
        let expanded = direct || self.picker.is_some();
        let show_shortcuts =
            !matches!(self.panel, Some(Panel::ChooseDate(_, lane)) if lane != Horizon::Today);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .when(show_shortcuts, |s| {
                s.child(
                    div().flex().justify_between().children(
                        ["Today", "Tomorrow", "Weekend", "Next week"]
                            .into_iter()
                            .map(|label| {
                                self.action(label, p, cx, move |b, w, cx| {
                                    b.pick_date(parse_date(label, today).unwrap(), w, cx)
                                })
                                .px_1()
                                .text_color(p.accent)
                            }),
                    ),
                )
            })
            .when(!direct, |s| {
                s.child(
                    self.action(
                        if expanded {
                            "Hide calendar"
                        } else {
                            "Choose date…"
                        },
                        p,
                        cx,
                        move |b, _, cx| {
                            b.picker = (!expanded).then_some(month);
                            cx.notify()
                        },
                    )
                    .text_color(p.accent),
                )
            })
            .when(expanded, |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            self.action("‹", p, cx, move |b, _, cx| {
                                b.picker = Some(month - Months::new(1));
                                cx.notify()
                            })
                            .text_lg(),
                        )
                        .child(month.format("%B %Y").to_string())
                        .child(
                            self.action("›", p, cx, move |b, _, cx| {
                                b.picker = Some(month + Months::new(1));
                                cx.notify()
                            })
                            .text_lg(),
                        ),
                )
                .child(
                    div().flex().children(
                        ["M", "T", "W", "T", "F", "S", "S"].map(|name| {
                            div().flex_1().text_center().text_color(p.muted).child(name)
                        }),
                    ),
                )
                .children(calendar::weeks(month).into_iter().map(|week| {
                    div().flex().children((0..7).map(|i| {
                        let day = week + Duration::days(i);
                        div()
                            .id(("date-pick", day.num_days_from_ce() as u64))
                            .flex_1()
                            .py_1()
                            .text_center()
                            .rounded_md()
                            .when(day.month() != month.month(), |s| s.text_color(p.muted))
                            .when(day == today, |s| {
                                s.text_color(p.accent).font_weight(FontWeight::BOLD)
                            })
                            .when(Some(day) == selected, |s| {
                                s.bg(p.accent).text_color(p.paper)
                            })
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.ink).text_color(p.paper))
                            .child(day.day().to_string())
                            .on_click(cx.listener(move |b, _, w, cx| b.pick_date(day, w, cx)))
                    }))
                }))
            })
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn dates_cross_boundaries() {
    let day = "2026-12-31".parse().unwrap();
    assert_eq!(
        parse_date("Tomorrow", day).unwrap().to_string(),
        "2027-01-01"
    );
    assert_eq!(
        parse_date("next week", day).unwrap().to_string(),
        "2027-01-04"
    );
    assert_eq!(parse_date("Monday", day), parse_date("next week", day));
    assert!(parse_date("2026-02-29", day).is_none());
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn priority_and_order_persist_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    let items = store::load(&db).unwrap();
    let ids = items
        .iter()
        .filter(|i| i.lane == Horizon::Today && !i.done)
        .map(|i| i.id)
        .collect::<Vec<_>>();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, _, cx| {
        let other = b
            .items
            .iter()
            .find(|i| !i.done && i.lane != Horizon::Today)
            .unwrap()
            .id;
        b.page = Page::Horizons;
        b.reorder(ids[0], other, cx);
        assert!(b.error.is_some());
        b.reorder(ids[0], ids[1], cx);
        assert!(b.error.is_none());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        b.write(Change::Priority(ids[1], true), cx)
    })
    .unwrap();
    app.run_until_parked();
    let rows = store::load(&db).unwrap();
    let first = rows.iter().find(|i| ids.contains(&i.id)).unwrap();
    assert_eq!(first.id, ids[1]);
    assert!(first.priority);
    for _ in 0..2 {
        win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
        app.run_until_parked();
    }
    let rows = store::load(&db).unwrap();
    assert_eq!(
        rows.iter()
            .filter(|i| ids.contains(&i.id))
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert!(!rows.iter().find(|i| i.id == ids[1]).unwrap().priority);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn schedule_changes_preserve_the_title_and_undo_independently() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Arc::new(store::open(root.path(), true, today).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    let at = point(px(10.), px(10.));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), at, cx);
        b.prepare_details(w, cx);
        let Some(Panel::Inspect(_, Some(_))) = &b.panel else {
            panic!()
        };
        b.open(Panel::When(id), at, cx);
        b.apply_when(id, Placement::new(Horizon::Today, today), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        b.page = Page::Today;
        b.show_completed = true;
        b.selection.ids = vec![id];
        assert!(b.list_keys("s", cx));
        assert!(matches!(b.panel, Some(Panel::When(task)) if task == id));
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let original = win
        .update(&mut app, |b, w, cx| {
            let item = b.item(id);
            assert_eq!(item.period, Some(today));
            let original = (item.title.clone(), item.schedule);
            b.edit_field(Field::Time(id), at, w, cx);
            let Some(Panel::Field(_, field)) = &b.panel else {
                panic!()
            };
            field.update(cx, |f, cx| f.set_value("09:15-10:45", w, cx));
            b.save(cx);
            original
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.item(id).schedule.block, Some((555, 645)));
        assert_eq!(b.item(id).schedule.repeat, original.1.repeat);
        b.open(Panel::Repeat(id), at, cx);
        b.change_schedule(id, |s| s.repeat = Repeat::Weekly, cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.item(id).schedule.repeat, Repeat::Weekly);
        assert_eq!(b.item(id).schedule.block, Some((555, 645)));
        b.open(Panel::ChooseDate(id, Horizon::Month), at, cx);
        b.pick_date(today, w, cx);
        assert!(matches!(b.panel,Some(Panel::ConfirmMove(_,place)) if place.lane==Horizon::Month));
        b.panel = None;
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.item(id).schedule.repeat, original.1.repeat);
        assert_eq!(b.item(id).schedule.block, Some((555, 645)));
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| {
        assert_eq!(b.item(id).title, original.0);
        assert_eq!(b.item(id).schedule, original.1);
    })
    .unwrap();
}
