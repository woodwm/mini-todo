use super::*;

// Keep the month in view when selecting a week that begins in the previous month.
pub(super) fn week_anchor(selected: NaiveDate, monday: NaiveDate) -> NaiveDate {
    if Horizon::Week.start(selected) == Some(monday) {
        selected
    } else {
        monday.max(selected.with_day(1).unwrap())
    }
}

pub(super) fn week_progress(items: &[Item], monday: NaiveDate) -> String {
    progress_label(items, monday).unwrap_or_else(|| "No week goals".into())
}

fn progress_label(items: &[Item], monday: NaiveDate) -> Option<String> {
    let place = Placement::new(Horizon::Week, monday);
    let goals = items.iter().filter(|item| place.matches(item));
    let total = goals.clone().count();
    let done = goals.filter(|item| item.done).count();
    match total {
        0 => None,
        1 => Some(format!("{done} of 1 week goal done")),
        _ => Some(format!("{done} of {total} week goals done")),
    }
}

fn month_week_range(start: NaiveDate, year: i32) -> String {
    let end = start + Duration::days(6);
    if start.month() == end.month() {
        return format!("{}–{}", start.day(), end.format("%-d %b"));
    }
    let label = |date: NaiveDate| {
        date.format(if date.year() == year {
            "%-d %b"
        } else {
            "%-d %b %Y"
        })
        .to_string()
    };
    format!("{} – {}", label(start), label(end))
}

impl Board {
    pub(super) fn week_heading(
        &self,
        monday: NaiveDate,
        target: NaiveDate,
        align_notes: bool,
        stacked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = Placement::new(Horizon::Week, monday);
        let selected = Horizon::Week.start(self.selected) == Some(monday);
        let current = Horizon::Week.start(today_date()) == Some(monday);
        let label = if stacked {
            progress_label(self.planner.items(), monday)
        } else {
            Some(week_progress(self.planner.items(), monday))
        };
        let range = month_week_range(monday, self.selected.year());
        let week = monday.iso_week().week();
        // The whole heading opens the week for the mouse. The title is the control,
        // so that the note pencil is not a button inside a button.
        let title = div()
            .id((
                "week-title",
                monday.num_days_from_ce().cast_unsigned() as usize,
            ))
            .role(Role::Button)
            .aria_label(format!("Open week {week}, {range}"))
            .map(|s| ui::keyboard_control(s, p))
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                this.open_planner(Page::Week, target, w, cx)
            }));
        div()
            .id((
                "week-heading",
                monday.num_days_from_ce().cast_unsigned() as usize,
            ))
            .group("period-header")
            .cursor_pointer()
            .px_2()
            .py_2()
            .min_w_0()
            .when(stacked, |s| s.w_full())
            .border_b_1()
            .border_color(if selected { p.accent } else { p.line })
            .hover(move |s| s.text_color(p.accent))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        title
                            .serif()
                            .when(current, |s| s.text_color(p.accent))
                            .map(|s| {
                                if stacked {
                                    s.text_title()
                                } else {
                                    s.text_heading()
                                }
                            })
                            .child(format!("Week {week}")),
                    )
                    .when(stacked, |s| {
                        s.child(div().text_body().text_color(p.muted).child(range.clone()))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(self.note_pencil(place, p, cx))
                            .child("›"),
                    ),
            )
            .when(!stacked, |s| s.child(div().text_detail().child(range)))
            .when(align_notes || self.has_note(place), |s| {
                s.child(self.note_line(place, p, cx).h(px(20.)))
            })
            .when_some(label, |s, label| {
                s.child(div().text_color(p.muted).text_detail().mt_1().child(label))
            })
            .on_click(
                cx.listener(move |this, _, w, cx| this.open_planner(Page::Week, target, w, cx)),
            )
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

#[core::prelude::v1::test]
fn month_headers_show_only_years_outside_the_month_title() {
    let monday = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
    assert_eq!(month_week_range(monday, 2026), "28 Dec – 3 Jan 2027");
    assert_eq!(month_week_range(monday, 2027), "28 Dec 2026 – 3 Jan");
    assert_eq!(
        month_week_range(monday - Duration::days(7), 2026),
        "21–27 Dec"
    );
}
