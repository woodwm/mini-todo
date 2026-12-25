use super::popover::anchor::{AnchorSource, Hang};
use super::*;

pub(super) use bearing_core::service::agenda::{next_date, plan_workload, upcoming_date};

type Groups<'a> = std::collections::BTreeMap<(usize, Option<NaiveDate>), Vec<&'a Item>>;
fn undated_goals(
    items: &[Item],
    today: NaiveDate,
) -> impl Iterator<Item = (Page, usize, &'static str)> + use<'_> {
    [
        (Horizon::Week, Page::Week, "week"),
        (Horizon::Month, Page::Month, "month"),
        (Horizon::Year, Page::Year, "year"),
    ]
    .into_iter()
    .filter_map(move |(lane, page, unit)| {
        let place = Placement::new(lane, today);
        let count = items
            .iter()
            .filter(|i| !i.done && place.matches(i) && next_date(i).is_none())
            .count();
        (count > 0).then_some((page, count, unit))
    })
}

// The timeline already renders every scheduled task, including continuations.
fn needs_attention(item: &Item, date: NaiveDate) -> bool {
    !item.done && !item.scheduled_on(date) && item.deadline == Some(date)
}

impl Board {
    pub(super) fn daily_summary(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let today = today_date();
        let current = self.selected == today;
        let tasks = self
            .planner
            .items()
            .iter()
            .filter(|i| needs_attention(i, self.selected));
        let count = tasks.clone().count();
        let waiting = if self.selected < today {
            0
        } else {
            self.backlog_count()
        };
        if !current && count == 0 && waiting == 0 {
            return div();
        }
        let expanded = self.day_attention_expanded;
        let mut bar = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .text_detail()
            .text_color(p.muted);
        if current {
            let stats = plan_workload(self.planner.items(), today);
            let mut workload = format!(
                "{} of {} done",
                stats.progress.completed, stats.progress.total
            );
            let minutes = stats.scheduled_minutes;
            if minutes > 0 {
                let duration = match (minutes / 60, minutes % 60) {
                    (0, m) => format!("{m}m"),
                    (h, 0) => format!("{h}h"),
                    (h, m) => format!("{h}h {m}m"),
                };
                workload.push_str(&format!(" · {duration} scheduled"));
            }
            bar = bar.child(workload);
        }
        if count > 0 {
            let label = format!("Deadlines ({count})");
            bar = bar.child(
                ui::keyboard_control(div().id("day-attention"), p)
                    .debug_selector(|| "day-attention".into())
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .aria_expanded(expanded)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .rounded_md()
                    .hover(move |s| s.bg(p.wash))
                    .text_color(p.accent)
                    .child(
                        icon(
                            if expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            p.accent,
                        )
                        .size(px(12.)),
                    )
                    .child(label)
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.day_attention_expanded = !b.day_attention_expanded;
                        cx.notify()
                    })),
            );
        }
        if waiting > 0 {
            bar = bar.child(div().flex_1()).child(self.choose_link(
                self.selected,
                format!("Choose from Backlog ({waiting})"),
                None,
                p,
                cx,
            ));
        }
        div().child(bar).when(expanded, |s| {
            s.children(tasks.map(|i| self.agenda_row(i, p, cx)))
        })
    }

    pub(super) fn groups(&self, today: NaiveDate) -> Groups<'_> {
        let page = self.page;
        let mut groups = Groups::new();
        for item in self.planner.items() {
            let date = if page == Page::Agenda {
                let Some(date) = upcoming_date(item, today) else {
                    continue;
                };
                Some(date)
            } else if item.done {
                None
            } else {
                continue;
            };
            groups.entry((0, date)).or_default().push(item);
        }
        groups
    }

    pub(super) fn daily_page(&mut self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.page == Page::Completed {
            let mut rows = vec![None];
            rows.extend(
                self.planner
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.done)
                    .map(|(index, _)| Some(index)),
            );
            let empty = rows.len() == 1; // Only the heading remains.
            let list =
                self.task_rows(rows, p, cx, move |_, _, _| {
                    let title = div().serif().text_display().mb_3().child("Completed tasks");
                    div()
                        .pt_6()
                        .flex()
                        .flex_col()
                        .child(title)
                        .when(empty, |s| {
                            s.child(ui::readable(
                            div().text_color(p.muted).rounded_lg().bg(p.wash).p_4().mt_3(),
                            "completed-empty",
                            "Completed tasks will appear here. Click a checkmark to reopen one.",
                        ))
                        })
                        .into_any_element()
                });
            return div()
                .id("daily-Completed")
                .flex()
                .flex_col()
                .items_center()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .px_5()
                .child(list.max_w(px(740.)).pb_6());
        }
        let today = today_date();
        let page = self.page;
        let groups = self.groups(today);
        let empty = groups.is_empty();
        let mut body = div()
            .w_full()
            .max_w(px(740.))
            .pb_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_3()
                    .child(
                        div()
                            .serif()
.text_display()
                            .child("Agenda"),
                    )
            )
            .when(page == Page::Agenda, |s| {
                s.child(
                    div()
                        .text_body()
                        .text_color(p.muted)
                        .child("Open tasks appear here when the earlier of their planned day and deadline is after today."),
                )
            })
            .when(empty, |s| {
                s.child(
                    div()
                        .rounded_lg()
                        .bg(p.wash)
                        .p_4()
                        .mt_3()
                        .text_color(p.muted)
                        .child(ui::readable(
                            div(),
                            "agenda-empty",
                            "Nothing scheduled after today. Add a task or set a future deadline.",
                        ))
                        .when(page==Page::Agenda,|s|s.child(div().mt_2().flex().child(self.action("Add for tomorrow",p,cx,move|b,w,cx| {
                            b.add_at(Placement::new(Horizon::Today,today+Duration::days(1)),point(px(240.),px(100.)),w,cx)
                        }).anchor_source(&self.editors.anchors, "add-tomorrow", Hang::Control).text_color(p.accent)))),
                )
            });
        for ((_, date), items) in groups {
            // Only Agenda has groups here, one for each date.
            let title = planning::day_label(date.unwrap(), today);
            let noun = if items.len() == 1 { "task" } else { "tasks" };
            let heading = format!("{title}  ·  {} {noun}", items.len());
            body = body
                .child(
                    div()
                        .id(SharedString::from(title))
                        .role(Role::Heading)
                        .aria_label(heading.clone())
                        .mt_4()
                        .mb_1()
                        .text_body()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .child(heading),
                )
                .children(items.into_iter().map(|i| self.agenda_row(i, p, cx)));
        }
        if page == Page::Agenda {
            let mut goals = undated_goals(self.planner.items(), today).peekable();
            if goals.peek().is_some() {
                body = body
                    .child(
                        div()
                            .id("undated-goals")
                            .role(Role::Heading)
                            .aria_label("Undated goals")
                            .mt_4()
                            .text_body()
                            .text_color(p.muted)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Undated goals"),
                    )
                    .child(div().mt_2().flex().flex_wrap().gap_2().children(goals.map(
                        |(destination, count, unit)| {
                            let noun = if count == 1 { "goal" } else { "goals" };
                            ui::keyboard_control(div().id(unit), p)
                                .role(Role::Button)
                                .debug_selector(move || format!("agenda-{unit}"))
                                .aria_label(format!(
                                    "{count} undated {noun} this {unit}. Open {}",
                                    destination.title()
                                ))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .h(px(34.))
                                .rounded_md()
                                .bg(p.wash)
                                .text_body()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.line))
                                .child(format!("This {unit}"))
                                .child(div().text_color(p.muted).child(count.to_string()))
                                .child(icon("chevron-right", p.muted).size(px(14.)))
                                .on_click(cx.listener(move |b, _, w, cx| {
                                    b.open_planner(destination, today, w, cx)
                                }))
                        },
                    )));
            }
        }
        div()
            .id(SharedString::from(format!("daily-{}", page.title())))
            .flex_1()
            .min_w_0()
            .track_scroll(&self.selection.scroll)
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .px_5()
                    .pt_6()
                    .child(body),
            )
    }

    pub(super) fn completed_toggle(
        &self,
        id: &'static str,
        count: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let marker = if self.show_completed { "▾" } else { "▸" };
        ui::keyboard_control(div().id(id), p)
            .role(Role::Button)
            .aria_label(format!("Completed ({count})"))
            .aria_expanded(self.show_completed)
            .py_3()
            .cursor_pointer()
            .text_color(p.muted)
            .child(format!("{marker} Completed ({count})"))
            .on_click(cx.listener(|b, _, _, cx| {
                b.selection.ids.clear();
                b.show_completed = !b.show_completed;
                cx.notify()
            }))
    }

    // Backlog rows stay quiet until pointed at, focused or selected.
    fn row_action(&self, el: Stateful<Div>, id: i64, p: Palette) -> Stateful<Div> {
        let selected = self.selection.ids.contains(&id);
        el.when(!selected, |s| {
            s.opacity(0.)
                .group_hover("list-row", |s| s.opacity(1.))
                // This replaces the shared focus style, so it restates it.
                .focus_visible(move |s| {
                    s.opacity(1.)
                        .bg(p.accent)
                        .text_color(p.paper)
                        .border_1()
                        .border_color(p.ink)
                })
        })
    }

    fn quick_plan(
        &self,
        item: &Item,
        key: &'static str,
        label: &'static str,
        date: NaiveDate,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        ui::keyboard_control(div().id((key, id as u64)), p)
            .debug_selector(move || format!("backlog-{key}-{id}"))
            .role(Role::Button)
            .aria_label(format!("Plan {} for {}", item.title, label.to_lowercase()))
            .flex_shrink_0()
            .cursor_pointer()
            .text_body()
            .text_color(p.accent)
            .p_2()
            .rounded_md()
            .hover(move |s| s.bg(p.wash))
            .child(label)
            .on_click(cx.listener(move |b, _, _, cx| b.plan_from_backlog(id, date, cx)))
            .when(self.list_page(), |s| {
                let control = if key == "today" {
                    focus::TODAY
                } else {
                    focus::TOMORROW
                };
                s.track_focus(&self.row_handle(id, control, cx))
            })
            .map(|el| self.row_action(el, id, p))
    }

    pub(super) fn agenda_row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        div()
            .group("list-row")
            .relative()
            .when(self.selection.ids.contains(&id), |s| {
                s.bg(p.wash).border_l_2().border_color(p.accent)
            })
            .when(self.selection.reveal.get() == Some(id), |s| {
                s.child(self.selection.marker())
            })
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(p.line)
            .py_1()
            .child(div().flex_1().min_w_0().child(self.row(item, p, cx)))
            .when(!item.done && self.page == Page::Inbox, |s| {
                let today = today_date();
                s.child(self.quick_plan(item, "today", "Today", today, p, cx))
                    .when(self.backlog.wide, |s| {
                        s.child(self.quick_plan(
                            item,
                            "tomorrow",
                            "Tomorrow",
                            today + Duration::days(1),
                            p,
                            cx,
                        ))
                    })
            })
            .when(!item.done, |s| {
                s.child(
                    div()
                        .id(("plan-agenda", id as u64))
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .when(self.page == Page::Inbox, |s| self.row_action(s, id, p))
                        .when(self.list_page(), |s| {
                            s.track_focus(&self.row_handle(id, focus::WHEN, cx))
                        })
                        .aria_label(format!("When to schedule {}", item.title))
                        .rounded_md()
                        .flex_shrink_0()
                        .hover(move |s| s.bg(p.wash).text_color(p.accent))
                        .cursor_pointer()
                        .p_2()
                        .text_color(if matches!(self.page, Page::Inbox | Page::Agenda) {
                            p.muted
                        } else {
                            p.accent
                        })
                        .text_body()
                        .tooltip(planning::hint("Choose a day or longer period"))
                        .child("When…")
                        .anchor_source(&self.editors.anchors, ("when", id as u64), Hang::Control)
                        .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                            b.open_when(id, e.position(), w, cx)
                        })),
                )
            })
    }
}

#[cfg(all(test, target_os = "macos"))]
#[::core::prelude::v1::test]
fn overdue_progress_survives_edits_and_resets_tomorrow() {
    use bearing_core::service::agenda::counts_today;

    let dir = tempfile::tempdir().unwrap();
    let today = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
    let db = Workspace::open(dir.path(), false, today).unwrap();
    let created = db
        .commit(Change::Create {
            title: "Overdue".into(),
            place: Placement::new(Horizon::Today, today - Duration::days(1)),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        })
        .unwrap();
    let id = created.created.unwrap();
    assert!(counts_today(&created.items[0], today));
    let command = PreparedCommand::new(Change::Complete(id, true), today);
    db.execute_at(command, today).unwrap();
    db.autosave(id, "Edited", "", "").unwrap();
    let rows = db.load().unwrap();
    let item = rows.iter().find(|i| i.id == id).unwrap();
    assert_eq!(item.completed_on, Some(today));
    assert!(counts_today(item, today));
    assert!(!counts_today(item, today + Duration::days(1)));
    let rows = db.commit(Change::Complete(id, false)).unwrap().items;
    let item = rows.iter().find(|i| i.id == id).unwrap();
    assert_eq!(item.completed_on, None);
    assert!(counts_today(item, today + Duration::days(1)));
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn upcoming_groups_include_inbox_deadlines_and_exclude_ongoing_spans() {
    let dir = tempfile::tempdir().unwrap();
    let day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
    let tomorrow = day.succ_opt().unwrap();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let create = |title: &str, place, extra| Change::Create {
        title: title.into(),
        place,
        parent: None,
        project: None,
        schedule: Schedule::new(place, extra, None, Repeat::Off).unwrap(),
    };
    let items = db
        .commit(Change::Batch(vec![
            create("In progress", Placement::new(Horizon::Today, day), 1),
            create("Deadline", Placement::new(Horizon::Inbox, day), 0),
        ]))
        .unwrap()
        .items;
    let deadline = items
        .iter()
        .find(|item| item.title == "Deadline")
        .unwrap()
        .id;
    let items = db
        .commit(Change::Deadline(deadline, Some(tomorrow)))
        .unwrap()
        .items;
    // Range matching is covered in bearing-core/tests/service_agenda.rs.
    // This exercises the desktop's actual date grouping.
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, items, vec![], false, w, cx));
    win.update(&mut app, |b, _, _| {
        b.page = Page::Agenda;
        let groups = b.groups(day);
        assert_eq!(groups.len(), 1);
        let upcoming = &groups[&(0, Some(tomorrow))];
        assert_eq!(upcoming.len(), 1);
        assert_eq!(upcoming[0].id, deadline);
    })
    .unwrap();
}

#[::core::prelude::v1::test]
fn period_links_and_week_totals_follow_placement() {
    let root = tempfile::tempdir().unwrap();
    let today = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let mut items = db.load().unwrap();
    let goals = |rows: &[Item]| {
        undated_goals(rows, today)
            .map(|(page, n, _)| (page.title(), n))
            .collect::<Vec<_>>()
    };
    assert_eq!(goals(&items), [("Week", 3), ("Month", 3), ("Year", 3)]);
    for i in &mut items {
        if i.lane == Horizon::Week {
            i.deadline = Some(today);
        }
    }
    assert_eq!(goals(&items), [("Month", 3), ("Year", 3)]);
    let monday = Horizon::Week.start(today).unwrap();
    items.retain(|i| i.lane == Horizon::Week);
    assert_eq!(
        super::weeks::week_progress(&items, monday),
        "1 of 4 week goals done"
    );
    for i in &mut items {
        i.lane = Horizon::Today;
        i.period = Some(today);
    }
    assert_eq!(super::weeks::week_progress(&items, monday), "No week goals");
    assert!(goals(&items).is_empty());
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn agenda_shortcuts_open_current_planners() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), true, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app
        .add_window_view(|w, cx| Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(850.)));
    for (selector, destination) in [
        ("agenda-week", Page::Week),
        ("agenda-month", Page::Month),
        ("agenda-year", Page::Year),
    ] {
        board.update(cx, |b, cx| {
            b.page = Page::Agenda;
            b.guide = false;
            b.selected = today - Duration::days(400);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(bounds.right() <= px(480.));
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = board.read(cx);
            assert!(b.page == destination, "{selector}");
            assert_eq!(b.selected, today);
        });
    }
}

#[::core::prelude::v1::test]
fn day_attention_adds_only_missing_deadlines() {
    let dir = tempfile::tempdir().unwrap();
    let today = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
    let yesterday = today.pred_opt().unwrap();
    let tomorrow = today.succ_opt().unwrap();
    let db = Workspace::open(dir.path(), true, today).unwrap();
    let mut item = db.load().unwrap().into_iter().next().unwrap();
    item.lane = Horizon::Inbox;
    item.period = None;
    item.done = false;
    item.schedule = Schedule::default();
    item.deadline = Some(tomorrow);
    assert!(!needs_attention(&item, today));
    assert!(needs_attention(&item, tomorrow));
    item.deadline = Some(today);
    assert!(needs_attention(&item, today));
    item.done = true;
    assert!(!needs_attention(&item, today));
    item.done = false;
    item.lane = Horizon::Today;
    item.period = Some(today);
    assert!(!needs_attention(&item, today));
    item.period = Some(yesterday);
    item.schedule.extra_days = 1;
    assert!(!needs_attention(&item, today));
    // A slipped day waits in Backlog instead.
    item.schedule.extra_days = 0;
    item.deadline = None;
    assert!(!needs_attention(&item, today));
    assert!(!needs_attention(&item, tomorrow));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn day_backlog_list_and_attention_toggle() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(dir.path(), true, today).unwrap();
    let mut items = db.load().unwrap();
    let task = items
        .iter_mut()
        .find(|i| !i.done && i.lane == Horizon::Inbox)
        .unwrap();
    task.deadline = Some(today);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.guide = false;
            b.open_planner(Page::Day, today, w, cx);
        })
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    draw(cx);
    for expanded in [true, false] {
        let button = cx.debug_bounds("day-attention").unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        draw(cx);
        cx.update(|_, cx| assert_eq!(board.read(cx).day_attention_expanded, expanded));
    }
    let choose = cx.debug_bounds("choose-backlog").unwrap();
    assert!(choose.right() <= px(480.));
    cx.simulate_click(choose.center(), Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        assert!(
            matches!(&board.read(cx).editors.panel, Some(Panel::Choose(list)) if list.date == today)
        );
    });
    let done = cx.debug_bounds("choose-done").unwrap();
    cx.simulate_click(done.center(), Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.page == Page::Day && b.editors.panel.is_none());
        assert_eq!(b.selected, today);
    });
}
