use super::*;

pub(super) use bearing_core::service::agenda::{
    counts_today, next_date, today_workload, upcoming_date,
};
use bearing_core::service::agenda::{due, section};

pub(super) fn same_group(a: &Item, b: &Item, page: Page) -> bool {
    if page == Page::Agenda {
        next_date(a) == next_date(b)
    } else {
        due(a, today_date())
            && section(a, today_date()) == section(b, today_date())
            && a.schedule.block.map(|t| t.0) == b.schedule.block.map(|t| t.0)
    }
}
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

impl Board {
    pub(super) fn groups(&self, today: NaiveDate) -> Groups<'_> {
        let page = self.page;
        if self.selection.review && page == Page::Today {
            let mut groups = Groups::new();
            let week = Horizon::Week.start(today);
            for i in self.items.iter().filter(|i| !i.done) {
                let index = if i.overdue(today) {
                    0
                } else if i.lane == Horizon::Inbox {
                    1
                } else if i.lane == Horizon::Week && i.period <= week {
                    2
                } else {
                    continue;
                };
                groups.entry((index, None)).or_default().push(i);
            }
            return groups;
        }
        let mut rows: Vec<_> = self
            .items
            .iter()
            .filter(|i| match page {
                Page::Today => !i.done && due(i, today),
                Page::Agenda => upcoming_date(i, today).is_some(),
                _ => i.done,
            })
            .collect();
        let mut groups = std::collections::BTreeMap::new();
        if page == Page::Today {
            rows.sort_by_key(|i| i.schedule.block.map(|b| b.0).unwrap_or(u16::MAX));
        }
        for item in rows {
            let group = match page {
                Page::Completed => (0, None),
                Page::Agenda => (0, next_date(item)),
                _ => (section(item, today), None),
            };
            groups.entry(group).or_insert_with(Vec::new).push(item);
        }
        groups
    }

    pub(super) fn daily_page(&mut self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.page == Page::Completed {
            let mut rows = vec![None];
            rows.extend(
                self.items
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.done)
                    .map(|(index, _)| Some(index)),
            );
            let empty = rows.len() == 1; // Only the heading remains.
            let list = self.task_rows(rows, p, cx, move |_, _| {
                let title = div()
                    .font_family("Georgia")
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .mb_3()
                    .child("Completed tasks");
                div()
                    .pt_6()
                    .flex()
                    .flex_col()
                    .child(title)
                    .when(empty, |s| {
                        s.child(div().text_color(p.muted).rounded_lg().bg(p.wash).p_4().mt_3().child(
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
        let review = page == Page::Today && self.selection.review;
        let groups = self.groups(today);
        let completed: Vec<_> = self
            .items
            .iter()
            .filter(|i| i.done && counts_today(i, today))
            .collect();
        let empty = groups.is_empty();
        let stats = today_workload(&self.items, today);
        let planned = stats.progress.total;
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
                            .font_family("Georgia")
                            .text_size(px(28.))
                            .line_height(px(36.))
                            .child(match page {
                                Page::Today if review=>"Plan & review".into(),
                                Page::Today => planning::day_label(today,today),
                                _ => "Agenda".into(),
                            }),
                    )
                    .when(page == Page::Today, |s| {
                        s.child(
                            self.action("Day →", p, cx, move |b, w, cx| {
                                b.open_planner(Page::Day, today, w, cx)
                            })
                            .text_sm()
                            .text_color(p.accent),
                        )
                    }),
            )
            .when(page == Page::Today, |s| {
                let minutes = stats.scheduled_minutes;
                let mut workload = format!("{} open today", planned - stats.progress.completed);
                if minutes>0 {
                    let duration=match (minutes/60,minutes%60) {
                        (0,m)=>format!("{m}m"),(h,0)=>format!("{h}h"),(h,m)=>format!("{h}h {m}m")
                    };
                    workload.push_str(&format!(" · {duration} scheduled"));
                }
                let label = if review { "Back to Today" } else { "Plan & review →" };
                let toggle = self.action(label, p, cx, |b,w,cx| {
                    b.selection.review = !b.selection.review;
                    b.selection.ids.clear();
                    b.selection.scroll.set_offset(Default::default());
                    b.focus.focus(w,cx);
                    cx.notify()
                });
                s.child(div().flex().flex_wrap().items_center().justify_between().mb_2().text_sm()
                    .child(div().text_color(p.muted).child(workload))
                    .child(toggle.text_color(p.accent)))
                    .when(review, |s| s.child(div().text_sm().text_color(p.muted)
                        .child("Reschedule unfinished tasks, sort Inbox and review weekly goals. Deadlines stay fixed when you change the plan.")))
            })
            .when(!review && page == Page::Today, |s| s.child(self.capture_bar(p, cx)))
            .when(page == Page::Agenda, |s| {
                s.child(
                    div()
                        .text_sm()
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
                        .child(match page {
                            Page::Today if review=>"All caught up. No overdue tasks, Inbox items or unfinished goals through this week.",
                            Page::Today => {
                                "Nothing outstanding today. Add a task above to plan your day."
                            }
                            _ => "Nothing scheduled after today. Add a task or set a future deadline.",
                        })
                        .when(page==Page::Agenda,|s|s.child(div().mt_2().flex().child(self.action("Add for tomorrow",p,cx,move|b,w,cx| {
                            b.add_at(Placement::new(Horizon::Today,today+Duration::days(1)),point(px(240.),px(100.)),w,cx)
                        }).text_color(p.accent)))),
                )
            });
        for ((section, date), items) in groups {
            let title = match page {
                Page::Agenda => planning::day_label(date.unwrap(), today),
                Page::Today if review => {
                    ["Overdue", "Inbox", "Open goals through this week"][section].into()
                }
                _ => ["Overdue", "Focus", "Scheduled", "Today"][section].into(),
            };
            body = body
                .child(
                    div()
                        .mt_4()
                        .mb_1()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if page == Page::Today && section == 0 {
                            p.accent
                        } else {
                            p.muted
                        })
                        .child(if page == Page::Agenda {
                            let noun = if items.len() == 1 { "task" } else { "tasks" };
                            format!("{title}  ·  {} {noun}", items.len())
                        } else {
                            format!("{title}   {}", items.len())
                        }),
                )
                .children(items.into_iter().map(|i| self.agenda_row(i, p, cx)));
        }
        if page == Page::Agenda {
            let mut goals = undated_goals(&self.items, today).peekable();
            if goals.peek().is_some() {
                body = body
                    .child(
                        div()
                            .mt_4()
                            .text_sm()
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
                                .text_sm()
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
        if page == Page::Today && !review {
            if self.inbox_count() > 0 {
                body = body.child(div().mt_4().text_color(p.accent).child(self.action(
                    "Plan from Inbox →",
                    p,
                    cx,
                    |b, w, cx| b.open_inbox(w, cx),
                )));
            }
            if !completed.is_empty() {
                body = body
                    .child(self.completed_toggle("today-done", completed.len(), p, cx))
                    .when(self.show_completed, |s| {
                        s.children(completed.into_iter().map(|i| self.agenda_row(i, p, cx)))
                    });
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

    pub(super) fn agenda_row(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        div()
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
            .when(self.selection.review && item.lane != Horizon::Inbox, |s| {
                let weekly = item.lane == Horizon::Week;
                let label = if weekly { "Next week" } else { "Tomorrow" };
                s.child(
                    ui::keyboard_control(div().id(("postpone", id as u64)), p)
                        .role(Role::Button)
                        .aria_label(format!("Move {} to {label}", item.title))
                        .text_sm()
                        .cursor_pointer()
                        .text_color(p.muted)
                        .rounded_md()
                        .p_1()
                        .hover(move |s| s.bg(p.wash).text_color(p.accent))
                        .child(label)
                        .on_click(cx.listener(move |b, _, _, cx| {
                            let today = today_date();
                            let place = if weekly {
                                Placement::new(Horizon::Week, today + Duration::weeks(1))
                                    .period_start()
                            } else {
                                Placement::new(Horizon::Today, today + Duration::days(1))
                            };
                            b.move_task(id, place, cx)
                        })),
                )
            })
            .when(
                !item.done
                    && (self.page == Page::Inbox
                        || (self.selection.review && item.lane == Horizon::Inbox)),
                |s| {
                    s.child(
                        div()
                            .id(("today", id as u64))
                            .role(Role::Button)
                            .map(|el| ui::keyboard_control(el, p))
                            .aria_label(format!("Do today: {}", item.title))
                            .flex_shrink_0()
                            .cursor_pointer()
                            .text_sm()
                            .text_color(p.accent)
                            .p_2()
                            .rounded_md()
                            .hover(move |s| s.bg(p.wash).text_color(p.accent))
                            .child("Do today")
                            .tooltip(planning::hint("Move to Today"))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.move_task(id, Placement::new(Horizon::Today, today_date()), cx)
                            })),
                    )
                },
            )
            .when(!item.done, |s| {
                s.child(
                    div()
                        .id(("plan-agenda", id as u64))
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .aria_label(format!("When to schedule {}", item.title))
                        .rounded_md()
                        .flex_shrink_0()
                        .hover(move |s| s.bg(p.wash).text_color(p.accent))
                        .cursor_pointer()
                        .p_2()
                        .text_color(
                            if matches!(self.page, Page::Inbox | Page::Today | Page::Agenda) {
                                p.muted
                            } else {
                                p.accent
                            },
                        )
                        .text_sm()
                        .tooltip(planning::hint("Choose a day or longer period"))
                        .child("When…")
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
    let command = PreparedCommand::new(Change::Complete(id, true), &created.items, &[], today);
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
