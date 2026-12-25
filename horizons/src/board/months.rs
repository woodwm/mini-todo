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

    /// The Year page's tasks, in the order drawn: its goals, then each month's.
    pub(super) fn year_ids(&self) -> Vec<i64> {
        let year = Placement::new(Horizon::Year, self.selected);
        let months = year_months(self.selected).map(|first| Placement::new(Horizon::Month, first));
        std::iter::once(year)
            .chain(months)
            .flat_map(|place| {
                self.planner
                    .items()
                    .iter()
                    .filter(move |i| place.matches(i))
            })
            .map(|i| i.id)
            .collect()
    }

    fn month_cell(
        &self,
        first: NaiveDate,
        align_notes: bool,
        compact: bool,
        abbreviate: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = first.num_days_from_ce().cast_unsigned() as usize;
        let selected = Horizon::Month.start(self.selected) == Some(first);
        let current = Horizon::Month.start(today_date()) == Some(first);
        let target = if selected { self.selected } else { first };
        let place = Placement::new(Horizon::Month, target);
        let items = self
            .planner
            .items()
            .iter()
            .filter(|item| place.matches(item));
        let count = items.clone().count();
        let done = items.clone().filter(|item| item.done).count();
        // Keep the editor below the heading when entering the first goal.
        let header_add = compact
            && count == 0
            && !self.drafts.inline.is_some_and(|(page, active)| {
                page == Page::Year && active.period_start() == place.period_start()
            });
        let name = first.format(if abbreviate { "%b" } else { "%B" });
        let heading = div()
            .group("period-header")
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .min_h(px(36.))
            .when(selected, |s| s.border_b_1().border_color(p.accent))
            .child(
                div()
                    .id(("month-title", key))
                    .role(Role::Button)
                    .aria_label(planning::month_label(first, today_date()))
                    .map(|s| ui::keyboard_control(s, p))
                    .cursor_pointer()
                    .serif()
                    .map(|s| {
                        if compact {
                            s.text_title()
                        } else {
                            s.text_heading()
                        }
                    })
                    .when(current, |s| s.text_color(p.accent))
                    .hover(move |s| s.text_color(p.accent))
                    .child(format!("{name} ›"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.open_planner(Page::Month, target, w, cx)
                    })),
            )
            .child(div().flex_1())
            .child(self.note_pencil(place, p, cx))
            .when(header_add, |s| {
                s.child(self.inline_button(place, key, true, p, cx))
            })
            .when(count > 0, |s| {
                s.child(
                    div()
                        .text_detail()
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
            .border_color(p.wash)
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.wash).border_color(p.accent))
            .on_drop(cx.listener(move |this, drag: &Dragged, _, cx| {
                this.selected = target;
                this.move_task(drag.0, place, cx)
            }))
            .child(heading)
            .when(align_notes, |s| {
                s.child(self.note_line(place, p, cx).h(px(20.)).px_1())
            })
            .children(items.map(|i| self.tracked_row(i, p, cx)))
            .when(!header_add, |s| s.child(self.inline_add(place, key, p, cx)))
            .child(
                div()
                    .id(("select-month", key))
                    .flex_1()
                    .min_h(px(if header_add { 4. } else { 12. }))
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
        let width = content_width(w, self.sidebar);
        let cols = columns(width);
        let compact = cols == 2;
        let abbreviate = (width - 24.) / (cols as f32) < 210.;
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
                    .h(px(56.))
                    .flex_shrink_0()
                    .child(self.period_heading(
                        self.selected.year().to_string(),
                        DISPLAY,
                        p,
                        w,
                        cx,
                    )),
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
                            .min_h(px(if compact { 48. } else { 92. }))
                            .children(row.iter().map(|date| {
                                self.month_cell(*date, align_notes, compact, abbreviate, p, cx)
                            }))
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_year_add_uses_header_only_for_empty_months() {
    let root = tempfile::tempdir().unwrap();
    let january = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let february = january + Months::new(1);
    let db = Workspace::open(root.path(), false, january).unwrap();
    db.commit(Change::Create {
        title: "January goal".into(),
        place: Placement::new(Horizon::Month, january),
        parent: None,
        project: None,
        schedule: Schedule::default(),
    })
    .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx);
        b.page = Page::Year;
        b.selected = january;
        b
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    let populated = cx.debug_bounds("inline-add-Month-739617").unwrap();
    let empty = cx.debug_bounds("inline-add-Month-739648").unwrap();
    assert!(populated.top() > empty.bottom());
    assert!(empty.center().x > px(480.));
    cx.simulate_click(empty.center(), Modifiers::default());
    draw(cx);
    let input = cx.debug_bounds("inline-input").unwrap();
    assert!(input.size.width > px(200.) && input.left() > px(270.));
    board.update(cx, |b, _| {
        assert_eq!(b.selected, february);
        assert!(b.drafts.inline == Some((Page::Year, Placement::new(Horizon::Month, february))));
    });
}
