use super::*;

const WEEK_WIDTH: f32 = 44.;

impl Board {
    pub(super) fn compact_grid(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let today = today_date();
        let mondays = weeks(self.selected);
        // Reserve space for the toolbar, summaries and selected-day list even
        // when a short window must fit all six weeks.
        let height = f32::from(workspace_size(w).height);
        let row_height = ((height - 256.) / mondays.len() as f32)
            .floor()
            .clamp(29., 46.);
        div()
            .debug_selector(|| "compact-calendar-grid".into())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(if height < 500. { 19. } else { 26. }))
                    .text_xs()
                    .text_color(p.muted)
                    .child(div().w(px(WEEK_WIDTH)))
                    .children(
                        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                            .into_iter()
                            .map(|label| div().flex_1().text_center().child(label)),
                    ),
            )
            .children(mondays.into_iter().map(|monday| {
                div()
                    .flex()
                    .h(px(row_height))
                    .border_t_1()
                    .border_color(p.line)
                    .child(self.compact_cell(Placement::new(Horizon::Week, monday), today, p, cx))
                    .children((0..7).map(|n| {
                        let date = monday + Duration::days(n);
                        self.compact_cell(Placement::new(Horizon::Today, date), today, p, cx)
                    }))
            }))
    }

    fn compact_cell(
        &self,
        place: Placement,
        today: NaiveDate,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Placement { lane, date } = place;
        let daily = lane == Horizon::Today;
        let selected = daily && date == self.selected;
        let current = daily && date == today;
        let label = if daily {
            date.day().to_string()
        } else {
            format!("W{}", date.iso_week().week())
        };
        // An unfinished task takes precedence over any number of completed tasks.
        let mut matching = self.items.iter().filter(|item| place.shows(item));
        let dot = matching
            .next()
            .map(|first| first.done && matching.all(|item| item.done));
        let key = date.num_days_from_ce().cast_unsigned() as usize * 5 + lane as usize;
        div()
            .id(("compact-cell", key))
            .debug_selector(|| format!("calendar-{lane:?}-{date}"))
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
            .when(selected, |s| {
                s.bg(p.today).child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_1()
                        .border_color(p.accent)
                        .rounded_md(),
                )
            })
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
                    .when(!daily, |s| s.text_xs())
                    .when(current, |s| {
                        s.debug_selector(|| "calendar-today-badge".into())
                            .w(px(22.))
                            .rounded_full()
                            .bg(p.accent)
                            .text_color(p.paper)
                    })
                    .when(current || selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .child(label),
            )
            // Keep dates aligned even when only some of them have tasks.
            .child(div().size(px(4.)).rounded_full().when_some(dot, |s, done| {
                let state = if done { "done" } else { "open" };
                s.debug_selector(|| format!("calendar-dot-{lane:?}-{state}-{date}"))
                    .bg(if done { p.muted } else { p.accent })
            }))
    }
}
