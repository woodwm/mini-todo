use super::*;
use calendar::Dragged;

fn week_dates(date: NaiveDate) -> [NaiveDate; 7] {
    let monday = Horizon::Week.start(date).unwrap();
    std::array::from_fn(|i| monday + Duration::days(i as i64))
}

fn week_label(days: &[NaiveDate; 7]) -> String {
    let (start, end) = (days[0], days[6]);
    let format = if start.year() != end.year() {
        "%-d %b %Y"
    } else if start.month() != end.month() {
        "%-d %b"
    } else {
        "%-d"
    };
    format!("{} – {}", start.format(format), end.format("%-d %b %Y"))
}

impl Board {
    pub(super) fn reveal_day(&self) {
        self.agenda
            .scroll_to_item(self.selected.weekday().num_days_from_monday() as usize);
    }

    pub(super) fn open_days(&mut self, date: NaiveDate, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.page = Page::Days;
        self.panel = None;
        self.selected = date;
        self.reveal_day();
        self.focus.focus(w, cx);
        cx.notify()
    }

    fn day_column(
        &self,
        date: NaiveDate,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = Placement::new(Horizon::Today, date);
        let key = date.num_days_from_ce().cast_unsigned() as usize;
        let today = date == today_date();
        let selected = date == self.selected;
        let heading = div()
            .id(("select-day", key))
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
            }));
        let add = div()
            .id(("add-day", key))
            .cursor_pointer()
            .px_2()
            .py_2()
            .rounded_md()
            .text_color(p.muted)
            .hover(move |s| s.bg(p.wash).text_color(p.accent))
            .child("＋ Add")
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.selected = date;
                this.add_at(place, e.position(), w, cx)
            }));
        let tasks = div()
            .id(("day-tasks", key))
            .pt_1()
            .when(!stacked, |s| s.flex_1().min_h_0().overflow_y_scroll())
            .children(
                self.items
                    .iter()
                    .filter(|item| place.matches(item))
                    .map(|item| self.row(item, p, cx)),
            )
            .child(add);
        div()
            .id(("day", key))
            .flex()
            .flex_col()
            .min_w_0()
            .px_1()
            .when(stacked, |s| s.flex_shrink_0().border_b_1())
            .when(!stacked, |s| s.flex_1().border_r_1())
            .border_color(p.line)
            .when(today, |s| s.bg(p.today))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                this.selected = date;
                this.move_task(d.0, place, cx)
            }))
            .child(heading)
            .child(tasks)
    }

    fn week_goals(
        &self,
        monday: NaiveDate,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = Placement::new(Horizon::Week, monday);
        let goals = self.items.iter().filter(|i| place.matches(i));
        div()
            .id("weekly-goals")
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
                    .id("add-week")
                    .cursor_pointer()
                    .text_color(p.accent)
                    .py_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Week goals  ＋")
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
                                s.child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted)
                                        .child("Drag a task here to plan it for the week."),
                                )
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

    pub(super) fn days_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let days = week_dates(self.selected);
        let stacked = w.viewport_size().width < px(970.);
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
                            .font_family("Georgia")
                            .text_size(px(if stacked { 21. } else { 26. }))
                            .child(week_label(&days)),
                    )
                    .child(self.controls(5, p, cx)),
            )
            .child(self.week_goals(days[0], stacked, p, cx))
            .child(
                div()
                    .id("week-days")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .mt_2()
                    .when(stacked, |s| {
                        s.flex_col().track_scroll(&self.agenda).overflow_y_scroll()
                    })
                    .children(
                        days.into_iter()
                            .map(|date| self.day_column(date, stacked, p, cx)),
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
    assert_eq!(week_label(&leap), "28 Feb – 5 Mar 2028");
}
