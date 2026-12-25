use super::*;

const WEEK_WIDTH: f32 = 44.;

// One slot per displayed day and week. Only scheduled work contributes
// dots. Any unfinished task takes precedence over completed tasks.
fn dots(items: &[Item], mondays: &[NaiveDate]) -> Vec<Option<bool>> {
    let first = mondays[0];
    let days = mondays.len() * 7;
    let mut dots = vec![None; days + mondays.len()];
    let mut mark = |index: usize, done: bool| {
        dots[index] = Some(dots[index].unwrap_or(true) && done);
    };
    for item in items {
        if let Some((start, end)) = item.day_range() {
            let lo = (start - first).num_days().max(0);
            let hi = (end - first).num_days().min(days as i64 - 1);
            for offset in lo..=hi {
                mark(offset as usize, item.done);
            }
        } else if item.lane == Horizon::Week
            && let Some(date) = item.period
            && let Ok(index) = mondays.binary_search(&date)
        {
            mark(days + index, item.done);
        }
    }
    dots
}

impl Board {
    pub(super) fn compact_grid(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let today = today_date();
        let mondays = weeks(self.selected);
        let dots = dots(self.planner.items(), &mondays);
        let days = mondays.len() * 7;
        // Reserve space for the toolbar, summaries and selected-day list even
        // when a short window must fit all six weeks.
        let height = f32::from(workspace_size(w).height);
        let row_height = ((height - 256.) / mondays.len() as f32)
            .floor()
            .clamp(29., 46.);
        div()
            .id("compact-calendar-grid")
            .role(Role::Grid)
            .aria_label(calendar_heading(self.selected))
            .debug_selector(|| "compact-calendar-grid".into())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(if height < 500. { 19. } else { 26. }))
                    .text_caption()
                    .text_color(p.muted)
                    .child(div().w(px(WEEK_WIDTH)))
                    .children(
                        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                            .into_iter()
                            .map(|label| div().flex_1().text_center().child(label)),
                    ),
            )
            .children(mondays.into_iter().enumerate().map(|(week, monday)| {
                div()
                    .id(("compact-week", week))
                    .role(Role::Row)
                    .flex()
                    .h(px(row_height))
                    .border_t_1()
                    .border_color(p.line)
                    .child(self.compact_cell(
                        Placement::new(Horizon::Week, monday),
                        dots[days + week],
                        today,
                        p,
                        cx,
                    ))
                    .children((0..7).map(|n| {
                        let date = monday + Duration::days(n);
                        self.compact_cell(
                            Placement::new(Horizon::Today, date),
                            dots[week * 7 + n as usize],
                            today,
                            p,
                            cx,
                        )
                    }))
            }))
    }

    fn compact_cell(
        &self,
        place: Placement,
        dot: Option<bool>,
        today: NaiveDate,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Placement { lane, date } = place;
        let daily = lane == Horizon::Today;
        let events = if daily {
            self.external.events(date)
        } else {
            &[]
        };
        let selected = daily && date == self.selected;
        let current = daily && date == today;
        let selected_week = !daily && date.iso_week() == self.selected.iso_week();
        let label = if daily {
            date.day().to_string()
        } else {
            format!("W{}", date.iso_week().week())
        };
        let key = date.num_days_from_ce().cast_unsigned() as usize * 5 + lane as usize;
        div()
            .id(("compact-cell", key))
            .role(Role::GridCell)
            .aria_label(if events.is_empty() {
                period_label(lane, date, today)
            } else {
                format!(
                    "{}, {} calendar events",
                    period_label(lane, date, today),
                    events.len()
                )
            })
            .debug_selector(|| format!("calendar-{lane:?}-{date}"))
            // The arrows choose a day. Nothing else reaches the week numbers.
            .when(!daily, |s| crate::board::date_picker::quiet_focus(s, p))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded_md()
            .relative()
            .when(daily, |s| s.flex_1().min_w_0())
            .when(!daily, |s| s.w(px(WEEK_WIDTH)).flex_shrink_0())
            .when(!selected, |s| s.hover(move |s| s.bg(p.wash)))
            .drag_over::<Dragged>(move |s, _, _, _| {
                s.bg(p.accent.opacity(0.16)).border_color(p.accent)
            })
            .on_drop(cx.listener(move |b, drag: &Dragged, _, cx| {
                let target = if daily {
                    Placement::new(lane, date - drag.2)
                } else {
                    place
                };
                b.move_task(drag.0, target, cx);
            }))
            .on_click(cx.listener(move |b, _: &ClickEvent, w, cx| {
                cx.stop_propagation();
                if b.busy() {
                    return;
                }
                if daily {
                    b.selected = date;
                    b.focus.focus(w, cx);
                    cx.notify();
                } else {
                    b.open_planner(Page::Week, weeks::week_anchor(b.selected, date), w, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(22.))
                    .mb(px(2.))
                    .text_color(if daily && date.month() == self.selected.month() {
                        p.ink
                    } else {
                        p.muted
                    })
                    .when(!daily, |s| s.text_detail())
                    .when(selected_week, |s| {
                        s.text_color(p.accent).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(current && !selected, |s| {
                        s.debug_selector(|| "calendar-today-label".into())
                            .text_color(p.accent)
                    })
                    .when(selected, |s| {
                        s.debug_selector(|| "calendar-selected-badge".into())
                            .w(px(22.))
                            .rounded_full()
                            .bg(p.accent)
                            .text_color(p.paper)
                    })
                    .when(current || selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .child(label),
            )
            // Keep dates aligned even when only some of them have tasks.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .when_some(events.first(), |s, event| {
                        let color = self
                            .external
                            .source(&event.source)
                            .map_or(p.muted, |source| rgb(source.color));
                        s.child(
                            div()
                                .debug_selector(|| format!("calendar-marker-{date}"))
                                .rounded_full()
                                .w(px(10.))
                                .h(px(3.))
                                .bg(color),
                        )
                    })
                    .child(div().size(px(4.)).rounded_full().when_some(dot, |s, done| {
                        let state = if done { "done" } else { "open" };
                        s.debug_selector(|| format!("calendar-dot-{lane:?}-{state}-{date}"))
                            .bg(if done { p.muted } else { p.accent })
                    })),
            )
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn compact_dots_match_placement_scans_across_month_boundaries() {
    let root = tempfile::tempdir().unwrap();
    let day: NaiveDate = "2026-03-01".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    db.seed_context_tasks(6).unwrap();
    let mut items = db.load().unwrap();
    items[0].deadline = Some(day);
    items[1].lane = Horizon::Today;
    items[1].period = Some(day - Duration::days(10));
    items[1].schedule.extra_days = 12;
    items[1].done = true;
    items[2].lane = Horizon::Today;
    items[2].period = Some(day);
    items[3].lane = Horizon::Week;
    items[3].period = Horizon::Week.start(day);
    items[4].lane = Horizon::Today;
    items[4].period = Some(day + Duration::days(29));
    items[4].schedule.extra_days = 300;
    for date in [day, day + Duration::days(31), day - Duration::days(30)] {
        let mondays = weeks(date);
        let actual = dots(&items, &mondays);
        let days = mondays.len() * 7;
        assert_eq!(actual.len(), mondays.len() * 8);
        for (index, dot) in actual.into_iter().enumerate() {
            let place = if index < days {
                Placement::new(Horizon::Today, mondays[0] + Duration::days(index as i64))
            } else {
                Placement::new(Horizon::Week, mondays[index - days])
            };
            let mut matching = items.iter().filter(|i| place.shows(i));
            assert_eq!(
                dot,
                matching.next().map(|i| i.done && matching.all(|i| i.done)),
                "{place:?}"
            );
        }
        items[2].done = true;
    }
}
