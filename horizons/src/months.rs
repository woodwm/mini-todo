use super::*;
use calendar::Dragged;

pub(super) fn columns(width: f32) -> usize {
    if width < 850. { 2 } else { 4 }
}

fn year_months(date: NaiveDate) -> [NaiveDate; 12] {
    let first = Horizon::Year.start(date).unwrap();
    std::array::from_fn(|i| first + Months::new(i as u32))
}

impl Board {
    pub(super) fn reveal_month(&self, w: &Window) {
        // Keep January visible when the full grid fits. On short or two-column
        // layouts scroll only far enough to reveal the selected row.
        self.month_scroll.scroll_to_item(
            self.selected.month0() as usize / columns(content_width(w, self.sidebar)),
        );
    }

    fn month_cell(
        &self,
        first: NaiveDate,
        align_notes: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = first.num_days_from_ce().cast_unsigned() as usize;
        let selected = Horizon::Month.start(self.selected) == Some(first);
        let current = Horizon::Month.start(today_date()) == Some(first);
        let target = if selected { self.selected } else { first };
        let place = Placement::new(Horizon::Month, target);
        let items = self.items.iter().filter(|item| place.matches(item));
        let count = items.clone().count();
        let done = items.clone().filter(|item| item.done).count();
        let heading = div()
            .group("period-header")
            .flex()
            .items_center()
            .gap_2()
            .px_1()
            .py_1()
            .child(
                div()
                    .id(("month-title", key))
                    .role(Role::Button)
                    .aria_label(planning::month_label(first, today_date()))
                    .cursor_pointer()
                    .font_family("Georgia")
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .when(current, |s| s.text_color(p.accent))
                    .hover(move |s| s.text_color(p.accent))
                    .child(format!("{} ›", first.format("%B")))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.open_planner(Page::Month, target, w, cx)
                    })),
            )
            .child(div().flex_1())
            .child(self.note_pencil(place, p, cx))
            .when(count > 0, |s| {
                s.child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .child(format!("{done}/{count}")),
                )
            });
        div()
            .id(("month", key))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .border_t_1()
            .border_r_1()
            .border_color(p.line)
            .when(current, |s| s.bg(p.today))
            .when(selected, |s| s.border_t_2().border_color(p.accent))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.wash).border_color(p.accent))
            .on_drop(cx.listener(move |this, drag: &Dragged, _, cx| {
                this.selected = target;
                this.move_task(drag.0, place, cx)
            }))
            .child(heading)
            .when(align_notes, |s| {
                s.child(self.note_line(place, p, cx).h(px(20.)).px_1())
            })
            .child(self.inline_add(place, key, p, cx))
            .children(items.map(|i| self.row(i, p, cx)))
            .child(
                div()
                    .id(("select-month", key))
                    .flex_1()
                    .min_h(px(12.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.selected = target;
                        this.focus.focus(w, cx);
                        cx.notify()
                    })),
            )
    }

    pub(super) fn months_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let months = year_months(self.selected);
        let cols = columns(content_width(w, self.sidebar));
        let year = Placement::new(Horizon::Year, self.selected);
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
                            .text_size(px(26.))
                            .child(self.selected.year().to_string()),
                    )
                    .child(self.controls(5, p, cx)),
            )
            .child(self.goals_bar(year, cols == 2, p, cx))
            .child(
                div()
                    .id("year-grid")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .mt_2()
                    .track_scroll(&self.month_scroll)
                    .overflow_y_scroll()
                    .children(months.chunks(cols).map(|row| {
                        let align_notes = row
                            .iter()
                            .any(|&date| self.has_note(Placement::new(Horizon::Month, date)));
                        div()
                            .flex()
                            .flex_grow(1.)
                            .flex_shrink_0()
                            .min_h(px(92.))
                            .children(
                                row.iter()
                                    .map(|date| self.month_cell(*date, align_notes, p, cx)),
                            )
                    })),
            )
    }
}

#[core::prelude::v1::test]
fn months_follow_the_selected_year() {
    let leap: NaiveDate = "2028-02-29".parse().unwrap();
    let dates = year_months(leap);
    for (i, date) in dates.into_iter().enumerate() {
        assert_eq!(
            (date.year(), date.month0(), date.day()),
            (2028, i as u32, 1)
        );
    }
    assert_eq!(
        calendar::shift(dates[11], Horizon::Month, 1).to_string(),
        "2029-01-01"
    );
    assert_eq!(
        calendar::shift(dates[0], Horizon::Month, -1).to_string(),
        "2027-12-01"
    );
}
