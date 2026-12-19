use super::*;

pub(super) fn name(lane: Horizon) -> &'static str {
    ["Day", "Week", "Month", "Year", "Lifetime"][lane as usize]
}

pub(super) fn shift(date: NaiveDate, lane: Horizon, n: i32) -> NaiveDate {
    match lane {
        Horizon::Today => date + Duration::days(n.into()),
        Horizon::Week => date + Duration::weeks(n.into()),
        Horizon::Month | Horizon::Year => {
            let count = Months::new(n.unsigned_abs() * if lane == Horizon::Year { 12 } else { 1 });
            if n < 0 { date - count } else { date + count }
        }
        Horizon::Lifetime => date,
    }
}

fn weeks(date: NaiveDate) -> Vec<NaiveDate> {
    let first = date.with_day(1).unwrap();
    let start = Horizon::Week.start(first).unwrap();
    (0..6)
        .map(|n| start + Duration::weeks(n))
        .take_while(|d| *d < first + Months::new(1))
        .collect()
}

#[derive(Clone)]
pub(super) struct Dragged(i64, String);
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x382f2a))
            .text_color(rgb(0xffffff))
            .rounded_md()
            .p_2()
            .max_w(px(220.))
            .truncate()
            .child(self.1.clone())
    }
}

impl Board {
    pub(super) fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if key == "escape" {
            cx.stop_active_drag(w);
            if !self.busy {
                self.panel = None;
                self.focus.focus(w, cx);
                cx.notify()
            }
            return;
        }
        if self.panel.is_some() {
            return;
        }
        if e.keystroke.modifiers.platform || e.keystroke.modifiers.control {
            match key {
                "b" => self.sidebar = !self.sidebar,
                "z" if !e.keystroke.modifiers.shift => self.undo_last(cx),
                _ => return,
            }
        } else if self.calendar {
            let days = match key {
                "left" => -1,
                "right" => 1,
                "up" => -7,
                "down" => 7,
                "enter" => {
                    self.open(
                        Panel::List(Placement::new(Horizon::Today, self.selected)),
                        Horizon::Today,
                        point(px(100.), px(100.)),
                        w,
                        cx,
                    );
                    return;
                }
                _ => return,
            };
            self.selected += Duration::days(days);
        }
        cx.notify()
    }

    pub(super) fn navigation(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let wide = w.viewport_size().width >= px(1120.);
        div()
            .flex()
            .items_center()
            .gap_2()
            .when(wide, |s| {
                s.child(
                    div()
                        .id("toggle")
                        .cursor_pointer()
                        .text_size(px(20.))
                        .text_color(p.accent)
                        .child("☰")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sidebar = !this.sidebar;
                            cx.notify()
                        })),
                )
            })
            .when(!wide || !self.sidebar, |s| {
                s.child(
                    div()
                        .id("switch")
                        .cursor_pointer()
                        .rounded_md()
                        .bg(p.wash)
                        .px_2()
                        .py_1()
                        .child(if self.calendar {
                            "Horizons"
                        } else {
                            "Calendar"
                        })
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.calendar = !this.calendar;
                            this.focus.focus(w, cx);
                            cx.notify()
                        })),
                )
            })
    }

    pub(super) fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(120.))
            .flex_shrink_0()
            .bg(p.wash)
            .p_2()
            .pt_4()
            .border_r_1()
            .border_color(p.line)
            .children(
                ["Horizons", "Calendar"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        let calendar = i == 1;
                        div()
                            .id(label)
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_2()
                            .mb_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.line))
                            .when(calendar == self.calendar, |s| {
                                s.bg(p.paper)
                                    .text_color(p.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(if calendar { "▦" } else { "◒" })
                            .child(label)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.calendar = calendar;
                                this.focus.focus(w, cx);
                                cx.notify()
                            }))
                    }),
            )
    }

    fn controls(&self, id: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap_1()
            .items_center()
            .children([-1, 0, 1].into_iter().map(|step| {
                div()
                    .id(("period-step", id * 3 + (step + 1) as usize))
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(move |s| s.bg(p.line))
                    .text_color(p.muted)
                    .text_size(px(if step == 0 { 12. } else { 19. }))
                    .child(match step {
                        -1 => "‹",
                        1 => "›",
                        _ if id == 5 => "Today",
                        _ => "Current",
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let now = today_date();
                        let advance = |d, l| if step == 0 { now } else { shift(d, l, step) };
                        match id {
                            5 => {
                                this.selected = advance(this.selected, Horizon::Month);
                                this.focus.focus(w, cx)
                            }
                            6 => {
                                let d: NaiveDate = this
                                    .date_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .parse()
                                    .unwrap_or(now);
                                let date = advance(
                                    if (1..=9999).contains(&d.year()) {
                                        d
                                    } else {
                                        now
                                    },
                                    this.lane,
                                );
                                this.date_input.update(cx, |field, cx| {
                                    field.set_value(date.to_string(), w, cx)
                                });
                            }
                            _ => this.periods[id] = advance(this.periods[id], Horizon::ALL[id]),
                        }
                        cx.notify()
                    }))
            }))
    }

    pub(super) fn period_controls(&self, lane: Horizon, p: Palette, cx: &mut Context<Self>) -> Div {
        self.controls(lane as usize, p, cx)
    }
    pub(super) fn date_editor(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .child(Input::new(&self.date_input).disabled(self.busy)),
            )
            .child(self.controls(6, p, cx))
    }

    fn cell(
        &self,
        place: Placement,
        limit: usize,
        horizontal: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let date = place.date;
        let lane = place.lane;
        let daily = lane == Horizon::Today;
        let label = match lane {
            Horizon::Today if date.month() != self.selected.month() => {
                date.format("%-d %b").to_string()
            }
            Horizon::Today => date.day().to_string(),
            Horizon::Week => format!("W{}", date.iso_week().week()),
            _ => "Month goals".into(),
        };
        let items: Vec<_> = self.items.iter().filter(|i| place.matches(i)).collect();
        let count = items.len();
        let current = lane.start(date) == lane.start(today_date());
        let key = date.num_days_from_ce().cast_unsigned() as usize * 5 + lane as usize;
        div()
            .id(("cell", key))
            .flex()
            .when(!horizontal, |s| s.flex_col())
            .when(horizontal, |s| s.items_center().gap_2())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .border_1()
            .border_color(p.line)
            .px_1()
            .py(px(2.))
            .when(!daily || date.month() != self.selected.month(), |s| {
                s.bg(p.wash)
            })
            .when(current && daily, |s| s.bg(p.today))
            .when(daily && date == self.selected, |s| s.border_color(p.accent))
            .hover(move |s| s.border_color(p.accent))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line).border_color(p.accent))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                let item = this.item(d.0);
                if !place.matches(item) {
                    this.write(Change::Edit(item.id, item.title.clone(), place), cx)
                }
            }))
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                if daily {
                    this.selected = date
                }
                this.add_at(place, e.position(), w, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .h(px(22.))
                    .flex_shrink_0()
                    .px_1()
                    .child(
                        div()
                            .id(("date", key))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if current {
                                p.accent
                            } else if daily && date.month() == self.selected.month() {
                                p.ink
                            } else {
                                p.muted
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                if daily {
                                    this.selected = date
                                }
                                this.open(Panel::List(place), lane, e.position(), w, cx)
                            })),
                    )
                    .child(div().text_color(p.muted).cursor_pointer().child("+")),
            )
            .children(items.into_iter().take(limit).map(|item| {
                let id = item.id;
                div()
                    .flex()
                    .items_center()
                    .when(horizontal, |s| s.flex_1().min_w_0())
                    .h(px(25.))
                    .flex_shrink_0()
                    .child(self.tick(item, p, cx))
                    .child(
                        div()
                            .id(("entry", id as u64))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .cursor_pointer()
                            .when(item.done, |s| s.line_through().text_color(p.muted))
                            .hover(move |s| s.text_color(p.accent))
                            .child(item.title.clone())
                            .on_drag(Dragged(id, item.title.clone()), |d, _, _, cx| {
                                cx.new(|_| d.clone())
                            })
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                this.open(Panel::Inspect(id), lane, e.position(), w, cx)
                            })),
                    )
            }))
            .when(count > limit, |s| {
                s.child(
                    div()
                        .id(("more", key))
                        .px_1()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(p.accent)
                        .child(format!("+{} more", count - limit))
                        .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            this.open(Panel::List(place), lane, e.position(), w, cx)
                        })),
                )
            })
    }

    pub(super) fn calendar_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let narrow = w.viewport_size().width < px(900.);
        let rows = weeks(self.selected);
        let horizontal_limit = ((f32::from(w.viewport_size().width) - 300.) / 200.) as usize;
        let height = (f32::from(w.viewport_size().height) - 212.) / rows.len() as f32;
        let limit = (((height - 50.) / 25.) as usize).clamp(1, 6);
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
                    .h(px(48.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_size(px(26.))
                            .child(self.selected.format("%B %Y").to_string()),
                    )
                    .child(self.controls(5, p, cx)),
            )
            .child(div().flex().h(px(42.)).flex_shrink_0().child(self.cell(
                Placement::new(Horizon::Month, self.selected),
                horizontal_limit.max(1),
                true,
                p,
                cx,
            )))
            .child(
                div().flex().py_1().text_xs().text_color(p.muted).children(
                    [
                        "Mon",
                        "Tue",
                        "Wed",
                        "Thu",
                        "Fri",
                        "Sat",
                        "Sun",
                        "Week goals",
                    ]
                    .into_iter()
                    .take(if narrow { 7 } else { 8 })
                    .map(|label| div().flex_1().px_2().child(label)),
                ),
            )
            .child(
                div()
                    .id("calendar-grid")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows.into_iter().map(|monday| {
                        let week = Placement::new(Horizon::Week, monday);
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(if narrow { 120. } else { 76. }))
                            .when(narrow, |s| {
                                s.child(div().flex().h(px(42.)).child(self.cell(
                                    week,
                                    horizontal_limit.max(1),
                                    true,
                                    p,
                                    cx,
                                )))
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .children((0..7).map(|day| {
                                        self.cell(
                                            Placement::new(
                                                Horizon::Today,
                                                monday + Duration::days(day),
                                            ),
                                            if narrow { 1 } else { limit },
                                            false,
                                            p,
                                            cx,
                                        )
                                    }))
                                    .when(!narrow, |s| {
                                        s.child(self.cell(week, limit, false, p, cx))
                                    }),
                            )
                    })),
            )
    }
}

#[core::prelude::v1::test]
fn calendar_boundaries() {
    let leap = "2028-02-29".parse().unwrap();
    assert_eq!(shift(leap, Horizon::Year, 1).to_string(), "2029-02-28");
    assert_eq!(shift(leap, Horizon::Month, -2).to_string(), "2027-12-29");
    assert_eq!(weeks("2021-02-01".parse().unwrap()).len(), 4);
    let dec = weeks("2026-12-01".parse().unwrap());
    assert_eq!(dec.len(), 5);
    assert_eq!(dec[4].iso_week().week(), 53);
    assert_eq!(dec[4], weeks("2027-01-01".parse().unwrap())[0]);
    assert_eq!(weeks("2028-02-29".parse().unwrap()).len(), 5);
    assert_eq!(weeks("2026-03-01".parse().unwrap()).len(), 6);
}
