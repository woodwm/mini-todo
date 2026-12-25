use super::super::popover::anchor::{AnchorSource, Anchors, Hang};
use super::*;

impl Board {
    /// The selected day's tasks, open ones first.
    pub(super) fn day_list_items(&self) -> Vec<&Item> {
        let place = Placement::new(Horizon::Today, self.selected);
        let mut tasks: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter(|item| place.shows(item))
            .collect();
        // Preserve manual order within each group. A deadline alone is not a placement.
        tasks.sort_by_key(|item| item.done);
        tasks
    }

    pub(super) fn compact_day_list(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let place = Placement::new(Horizon::Today, self.selected);
        let tasks = self.day_list_items();
        let open = tasks.iter().take_while(|item| !item.done).count();
        let done = tasks.len() - open;
        let empty = tasks.is_empty();
        div()
            .debug_selector(|| "compact-day-list".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(38.))
                    .flex_shrink_0()
                    .px_1()
                    .child(
                        div()
                            .serif()
                            .text_title()
                            .min_w_0()
                            .truncate()
                            .child(planning::day_label(self.selected, today_date())),
                    )
                    .children(self.availability(self.selected, p, cx))
                    .when(!empty, |s| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(p.muted)
                                .flex_shrink_0()
                                .child(format!("{open} open · {done} done")),
                        )
                    })
                    .when(empty, |s| {
                        s.child(div().flex_1()).child(Self::compact_add(
                            place,
                            &self.editors.anchors,
                            &self.row_handle(
                                crate::board::focus::PAGE,
                                crate::board::focus::ADD,
                                cx,
                            ),
                            p,
                            cx,
                        ))
                    }),
            )
            .child(
                div()
                    .id((
                        "compact-day-rows",
                        self.selected.num_days_from_ce().cast_unsigned() as usize,
                    ))
                    .debug_selector(|| "compact-day-rows".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(empty, |s| {
                        s.child(
                            div()
                                .debug_selector(|| "compact-day-empty".into())
                                .px_2()
                                .py_2()
                                .text_color(p.muted)
                                .text_body()
                                .child(ui::readable(
                                    div(),
                                    "day-empty-text",
                                    "No tasks planned for this day.",
                                )),
                        )
                    })
                    .children(tasks.into_iter().map(|item| {
                        self.tracked_row(item, p, cx)
                            .flex_shrink_0()
                            .debug_selector(|| "compact-day-task".into())
                    }))
                    .when(!empty, |s| {
                        s.child(div().flex().child(Self::compact_add(
                            place,
                            &self.editors.anchors,
                            &self.row_handle(
                                crate::board::focus::PAGE,
                                crate::board::focus::ADD,
                                cx,
                            ),
                            p,
                            cx,
                        )))
                    }),
            )
    }

    fn compact_add(
        place: Placement,
        anchors: &Anchors,
        focus: &FocusHandle,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id("compact-day-add")
            .map(|el| ui::keyboard_control(el, p))
            .role(Role::Button)
            .aria_label("Add task for selected day")
            .debug_selector(|| "compact-day-add".into())
            .cursor_pointer()
            .flex_shrink_0()
            .text_color(p.accent)
            .text_body()
            .px_2()
            .py_1()
            .rounded_md()
            .hover(move |s| s.bg(p.wash))
            .child("＋ Add")
            .track_focus(focus)
            .anchor_source(anchors, "compact-day-add", Hang::Control)
            .on_click(
                cx.listener(move |b, e: &ClickEvent, w, cx| b.add_at(place, e.position(), w, cx)),
            )
    }

    pub(super) fn compact_goals(&self, lane: Horizon, p: Palette, cx: &mut Context<Self>) -> Div {
        let place = Placement::new(lane, self.selected);
        let count = self
            .planner
            .items()
            .iter()
            .filter(|item| place.shows(item))
            .count();
        let label = if lane == Horizon::Week {
            format!("W{} goals · {count}", self.selected.iso_week().week())
        } else {
            format!("Month goals · {count}")
        };
        let selector = if lane == Horizon::Week {
            "compact-week-goals"
        } else {
            "compact-month-goals"
        };
        div().flex_shrink_0().child(
            div()
                .id(selector)
                .role(Role::Button)
                .aria_label(format!(
                    "Open {} goals for {}, {count} total",
                    name(lane),
                    period_label(lane, self.selected, today_date())
                ))
                .map(|el| ui::keyboard_control(el, p))
                .email_drop(Destination::At(place), p, cx)
                .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.accent.opacity(0.16)))
                .on_drop(
                    cx.listener(move |b, drag: &Dragged, _, cx| b.move_task(drag.0, place, cx)),
                )
                .debug_selector(move || selector.into())
                .flex()
                .items_center()
                .justify_between()
                .h(px(30.))
                .px_2()
                .rounded_md()
                .text_body()
                .text_color(p.ink)
                .bg(p.wash)
                .cursor_pointer()
                .hover(move |s| s.bg(p.line))
                .child(label)
                .child(icon("chevron-right", p.muted).size(px(14.)))
                .anchor_source(&self.editors.anchors, selector, Hang::Control)
                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                    b.open(Panel::List(place), e.position(), cx)
                })),
        )
    }
}
