use super::*;

impl Board {
    pub(super) fn show_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy()
            || self.editors.panel.is_some()
            || self.editors.full.is_some()
            || !self.commands.can_undo()
            || !self.flush_before(cx, Self::show_history)
        {
            return;
        }
        self.history_scroll = ScrollHandle::new();
        self.open(
            Panel::UndoHistory(1),
            point(w.viewport_size().width - px(4.), title_height() + px(72.)),
            cx,
        );
        self.focus.focus(w, cx);
    }

    pub(super) fn confirm_history(&mut self, cx: &mut Context<Self>) {
        if !self.busy()
            && let Some(Panel::UndoHistory(count)) = self.editors.panel
            && let Some(command) = self.commands.undo_count(count)
        {
            self.dispatch(command, None, cx);
        }
    }

    pub(super) fn history_panel(
        &self,
        count: usize,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let limit = (workspace_size(w).height - px(194.)).clamp(px(80.), px(300.));
        let action_label = if self.busy() {
            "Undoing…".to_owned()
        } else if count == 1 {
            "Undo 1 change".to_owned()
        } else {
            format!("Undo {count} changes")
        };
        let rows = self.commands.labels().enumerate().map(|(i, label)| {
            let selected = i < count;
            div()
                .id(("undo-row", i))
                .role(Role::Button)
                .map(|el| ui::keyboard_control(el, p))
                .aria_label(format!(
                    "Select through {label}, {}",
                    if selected { "selected" } else { "not selected" }
                ))
                .debug_selector(move || format!("undo-row-{i}"))
                .flex()
                .items_center()
                .gap_2()
                .h(px(34.))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .when(selected, |s| s.bg(p.today))
                .when(i + 1 == count, |s| {
                    s.bg(p.wash)
                        .text_color(p.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(move |s| s.bg(p.line))
                .child(div().w(px(18.)).text_color(p.accent).child(if selected {
                    "✓"
                } else {
                    ""
                }))
                .child(div().flex_1().min_w_0().truncate().child(label.to_owned()))
                .on_click(cx.listener(move |b, _, _, cx| {
                    if !b.busy() {
                        b.editors.panel = Some(Panel::UndoHistory(i + 1));
                        cx.notify();
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Undo history"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .child("This session · Newest first"),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child("Select a change to undo it and all newer changes."),
            )
            .child(
                div()
                    .id("undo-list")
                    .track_scroll(&self.history_scroll)
                    .max_h(limit)
                    .overflow_y_scroll()
                    .children(rows),
            )
            .when_some(self.error.clone(), |s, e| {
                s.child(div().text_xs().text_color(p.accent).child(e))
            })
            .child(
                ui::footer(p)
                    .child(
                        ui::secondary("cancel-history", "Cancel", p)
                            .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx))),
                    )
                    .child(
                        ui::primary_button("confirm-history", p)
                            .debug_selector(|| "confirm-history".into())
                            .aria_label(action_label.clone())
                            .child(action_label)
                            .on_click(cx.listener(|b, _, _, cx| b.confirm_history(cx))),
                    ),
            )
    }
}
