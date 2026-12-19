use super::*;

// Keep the month in view when selecting a week that begins in the previous month.
pub(super) fn week_anchor(selected: NaiveDate, monday: NaiveDate) -> NaiveDate {
    if Horizon::Week.start(selected) == Some(monday) {
        selected
    } else {
        monday.max(selected.with_day(1).unwrap())
    }
}

impl Board {
    pub(super) fn open_weeks(&mut self, date: NaiveDate, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.page = Page::Weeks;
        self.panel = None;
        self.selected = date;
        self.reveal_period();
        self.focus.focus(w, cx);
        cx.notify()
    }

    pub(super) fn week_heading(
        &self,
        monday: NaiveDate,
        target: NaiveDate,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = Horizon::Week.start(self.selected) == Some(monday);
        let current = Horizon::Week.start(today_date()) == Some(monday);
        let daily = self.items.iter().filter(|item| {
            item.lane == Horizon::Today
                && item
                    .period
                    .is_some_and(|day| day >= monday && day < monday + Duration::weeks(1))
        });
        let total = daily.clone().count();
        let done = daily.filter(|item| item.done).count();
        let label = if total == 0 {
            "No daily tasks".into()
        } else {
            format!("{done} of {total} daily tasks done")
        };
        div()
            .id((
                "week-heading",
                monday.num_days_from_ce().cast_unsigned() as usize,
            ))
            .cursor_pointer()
            .px_2()
            .py_3()
            .border_b_1()
            .border_color(if selected { p.accent } else { p.line })
            .when(current, |s| s.text_color(p.accent))
            .hover(move |s| s.text_color(p.accent))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_size(px(21.))
                            .line_height(px(30.))
                            .child(format!("Week {}", monday.iso_week().week())),
                    )
                    .child("›"),
            )
            .child(Horizon::Week.subtitle(monday))
            .child(div().text_color(p.muted).text_xs().mt_1().child(label))
            .on_click(cx.listener(move |this, _, w, cx| this.open_days(target, w, cx)))
    }
}

#[core::prelude::v1::test]
fn boundary_week_keeps_month_and_placement() {
    let jan: NaiveDate = "2027-01-19".parse().unwrap();
    let first = calendar::weeks(jan)[0];
    let target = week_anchor(jan, first);
    assert_eq!(target.to_string(), "2027-01-01");
    assert_eq!(Horizon::Week.start(target), Some(first));
    assert_eq!(first.iso_week().week(), 53);
    assert_eq!(week_anchor(jan, Horizon::Week.start(jan).unwrap()), jan);
    for month in 1..=12 {
        let date = jan.with_month(month).unwrap();
        for monday in calendar::weeks(date) {
            let anchor = week_anchor(date, monday);
            assert_eq!(anchor.month(), month);
            assert_eq!(Horizon::Week.start(anchor), Some(monday));
        }
    }
}
