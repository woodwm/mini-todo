use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

/// The quick lengths: the text shown, the name read out and the minutes.
pub(super) const DURATIONS: [(&str, &str, u16); 4] = [
    ("15m", "15 minutes", 15),
    ("30m", "30 minutes", 30),
    ("1h", "1 hour", 60),
    ("2h", "2 hours", 120),
];

impl Board {
    fn time_grid(
        &self,
        plan: &Plan,
        endpoint: Endpoint,
        start: Option<u16>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let end = endpoint == Endpoint::End;
        let selected = if end {
            hours::parse_clock(plan.end.read(cx).value().trim()).ok()
        } else {
            start
        };
        let grid = div()
            .id("quarter-hours")
            .pr_2()
            .flex_shrink_0()
            .h(px(TIME_ROW * 5.))
            .overflow_y_scroll()
            .track_scroll(&plan.scroll)
            .bg(p.wash)
            .rounded_md()
            .children((0..if end { 25 } else { 24 }).map(|hour| {
                div().flex().h(px(TIME_ROW)).children((0..4).map(|quarter| {
                    let minutes = hour * 60 + quarter * 15;
                    let disabled = end && minutes <= start.unwrap_or(0);
                    div()
                        .id(("time-choice", minutes as usize))
                        // No Tab stop: the field above takes a typed time.
                        .when(minutes <= 1440 && !disabled, |s| {
                            let side = if end { "End" } else { "Start" };
                            s.role(Role::Button)
                                .aria_label(format!("{side} at {}", hours::clock(minutes)))
                                .aria_selected(Some(minutes) == selected)
                        })
                        .debug_selector(|| format!("time-choice-{minutes}"))
                        .flex_1()
                        .text_center()
                        .line_height(px(TIME_ROW))
                        .rounded_md()
                        .when(minutes <= 1440, |s| {
                            s.child(hours::clock(minutes))
                                .when(Some(minutes) == selected, |s| {
                                    s.bg(p.accent).text_color(p.paper)
                                })
                                .when(disabled, |s| s.opacity(0.35))
                                .when(!disabled, |s| {
                                    s.cursor_pointer()
                                        .hover(move |s| {
                                            s.bg(if Some(minutes) == selected {
                                                p.accent
                                            } else {
                                                p.line
                                            })
                                        })
                                        .on_click(cx.listener(move |b, _, w, cx| {
                                            if let Some(plan) = b.plan_mut() {
                                                plan.select_time(endpoint, minutes, w, cx);
                                                b.error = None;
                                                cx.notify()
                                            }
                                        }))
                                })
                        })
                }))
            }));
        div().relative().flex_shrink_0().child(grid).child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(&plan.scroll)
                    .id("time-scroll")
                    .mode(ScrollbarMode::Always)
                    .viewport_from_layout(),
            ),
        )
    }

    pub(super) fn time_editor(&self, plan: &Plan, p: Palette, cx: &mut Context<Self>) -> Div {
        let start = hours::parse_clock(plan.start.read(cx).value().trim())
            .ok()
            .filter(|a| *a < 1440);
        let selected_duration = start.and_then(|a| {
            hours::parse_clock(&plan.end.read(cx).value())
                .ok()?
                .checked_sub(a)
        });
        let field = |endpoint: Endpoint, input: &Entity<InputState>| {
            let open = plan.dropdown == Some(endpoint);
            let (name, spoken) = if endpoint == Endpoint::Start {
                ("Start", "Start time")
            } else {
                ("End", "End time")
            };
            div()
                .flex_1()
                .min_w_0()
                .debug_selector(|| format!("time-{name}"))
                .child(
                    Input::new(input)
                        .aria_label(spoken)
                        .disabled(self.busy())
                        .suffix(icon(
                            if open { "chevron-up" } else { "chevron-down" },
                            if open { p.accent } else { p.muted },
                        )),
                )
                .capture_any_mouse_down(cx.listener(move |b, event: &MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Left
                        && let Some(plan) = b.plan_mut()
                    {
                        plan.show_times(endpoint, cx);
                        cx.notify()
                    }
                }))
        };
        let start_field = field(Endpoint::Start, &plan.start);
        let end_field = field(Endpoint::End, &plan.end);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_1()
            .py_1()
            .text_body()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(start_field)
                    .child(icon("arrow-right", p.muted))
                    .child(end_field),
            )
            .when_some(plan.dropdown, |s, endpoint| {
                s.child(self.time_grid(plan, endpoint, start, p, cx))
            })
            .when(
                !plan.end.read(cx).value().is_empty() || !plan.start.read(cx).value().is_empty(),
                |s| {
                    s.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .text_detail()
                            .when(start.is_some(), |s| {
                                let durations = DURATIONS.into_iter().zip(&plan.durations);
                                s.children(durations.map(|((label, spoken, duration), handle)| {
                                    let valid = start.is_some_and(|a| a + duration <= 1440);
                                    let kept = handle.clone();
                                    self.action(label, p, cx, move |b, w, cx| {
                                        if valid
                                            && let Some(plan) = b.plan_mut()
                                            && let Some(a) = start
                                        {
                                            plan.set_block(Some((a, a + duration)), w, cx);
                                            b.error = None;
                                            cx.notify()
                                        }
                                        // The click moved focus to the panel.
                                        if w.last_input_was_keyboard() {
                                            kept.focus(w, cx);
                                        }
                                    })
                                    .track_focus(handle)
                                    .tab_stop(valid)
                                    .aria_label(spoken)
                                    .aria_selected(selected_duration == Some(duration))
                                    .bg(p.wash)
                                    .when(selected_duration == Some(duration), |s| {
                                        s.bg(p.accent.opacity(0.12))
                                            .text_color(p.accent)
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!valid, |s| s.opacity(0.4))
                                }))
                            })
                            .child(div().flex_1())
                            .child(
                                self.action("Clear time", p, cx, |b, w, cx| {
                                    if let Some(plan) = b.plan_mut() {
                                        // This button goes with the section.
                                        if w.last_input_was_keyboard() {
                                            plan.rows[Section::Time as usize].focus(w, cx);
                                        }
                                        plan.set_block(None, w, cx);
                                        plan.collapse();
                                        b.error = None;
                                        cx.notify();
                                    }
                                })
                                .track_focus(&plan.clear_time)
                                .text_color(p.accent),
                            ),
                    )
                },
            )
    }
}
