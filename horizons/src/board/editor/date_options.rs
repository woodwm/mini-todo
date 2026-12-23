use super::*;

impl Board {
    pub(super) fn date_options(
        &self,
        plan: &Plan,
        date: Option<NaiveDate>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = Horizon::ALL.into_iter().map(|lane| {
            ui::segment(
                ("choice", lane as usize),
                calendar::name(lane),
                plan.lane == lane,
                p,
            )
            .on_click(cx.listener(move |b, _, w, cx| {
                if let Some(plan) = b.plan_mut() {
                    plan.lane = lane;
                    plan.typing_date = false;
                    plan.picking_end = false;
                    if lane.undated() {
                        plan.section = None;
                    }
                    b.editors.picker = None;
                    b.error = None;
                    b.focus.focus(w, cx);
                    cx.notify()
                }
            }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(ui::segments(p).children(choices))
            .when(!plan.lane.undated() && !plan.typing_date, |s| {
                s.child(
                    self.picker(
                        if plan.picking_end {
                            date.map(|d| d + Duration::days(plan.extra_days.into()))
                        } else {
                            date
                        },
                        p,
                        cx,
                    )
                    .debug_selector(|| "schedule-calendar".to_string()),
                )
            })
            .when(plan.typing_date, |s| {
                s.child(ui::field(&plan.date, self.busy(), p))
            })
            .when(plan.lane == Horizon::Today, |s| {
                let typing = plan.typing_date;
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .when(!typing, |s| {
                            let label = if plan.picking_end {
                                "Cancel"
                            } else if plan.extra_days > 0 {
                                "Edit end date"
                            } else {
                                "＋ Add end date"
                            };
                            s.when(plan.picking_end, |s| {
                                s.child(div().text_xs().child("Select the last day"))
                                    .child(div().flex_1())
                            })
                            .child(
                                self.action(label, p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
                                        if plan.repeat != Repeat::Off
                                            || !plan.start.read(cx).value().trim().is_empty()
                                            || !plan.end.read(cx).value().trim().is_empty()
                                        {
                                            b.error = Some(
                                                "Clear the time and turn off repeat first.".into(),
                                            );
                                        } else {
                                            plan.picking_end = !plan.picking_end;
                                            b.editors.picker = None;
                                            b.error = None;
                                            b.focus.focus(w, cx);
                                        }
                                        cx.notify();
                                    }
                                })
                                .debug_selector(|| "choose-end-date".into())
                                .text_xs()
                                .text_color(p.accent),
                            )
                            .when(
                                plan.extra_days > 0 && !plan.picking_end,
                                |s| {
                                    s.child(
                                        self.action("Clear end", p, cx, |b, _, cx| {
                                            if let Some(plan) = b.plan_mut() {
                                                plan.extra_days = 0;
                                                plan.picking_end = false;
                                                b.editors.picker = None;
                                                b.error = None;
                                                cx.notify();
                                            }
                                        })
                                        .text_xs()
                                        .text_color(p.muted),
                                    )
                                },
                            )
                        })
                        .when(!plan.picking_end, |s| {
                            s.child(div().flex_1()).child(
                                self.action(
                                    if typing {
                                        "Show calendar"
                                    } else {
                                        "Type date…"
                                    },
                                    p,
                                    cx,
                                    move |b, w, cx| {
                                        if let Some(plan) = b.plan_mut() {
                                            plan.typing_date = !typing;
                                            if !typing {
                                                plan.date.update(cx, |f, cx| f.focus(w, cx));
                                            } else {
                                                b.focus.focus(w, cx);
                                            }
                                            b.editors.picker = None;
                                            cx.notify()
                                        }
                                    },
                                )
                                .text_xs()
                                .text_color(p.muted),
                            )
                        }),
                )
            })
    }
}
