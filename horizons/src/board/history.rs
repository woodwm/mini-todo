use super::*;

/// The time of a change, with its date once that day has passed.
pub(super) fn change_time(at: chrono::NaiveDateTime, today: NaiveDate) -> String {
    let time = at.format("%H:%M");
    if at.date() == today {
        time.to_string()
    } else {
        format!("{} {time}", planning::day_label(at.date(), today))
    }
}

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
        self.open(Panel::UndoHistory(1), Point::default(), cx);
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
        let limit = (workspace_size(w).height - px(234.)).clamp(px(80.), px(300.));
        let action_label = if self.busy() {
            "Undoing…".to_owned()
        } else if count == 1 {
            "Undo 1 change".to_owned()
        } else {
            format!("Undo {count} changes")
        };
        let today = today_date();
        let rows = self
            .commands
            .timed_labels()
            .enumerate()
            .map(|(i, (label, at))| {
                let selected = i < count;
                let time = change_time(at, today);
                div()
                    .id(("undo-row", i))
                    .role(Role::Button)
                    .map(|el| ui::keyboard_control(el, p))
                    .aria_label(format!(
                        "Select through {label}, {time}, {}",
                        if selected { "selected" } else { "not selected" }
                    ))
                    .aria_selected(selected)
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
                    .child(
                        div()
                            .debug_selector(move || format!("undo-time-{i}"))
                            .flex_none()
                            .whitespace_nowrap()
                            .text_detail()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.muted)
                            .child(time),
                    )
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
                    .child(ui::readable(
                        div().text_detail().text_color(p.muted),
                        "history-order",
                        "This session · Newest first",
                    )),
            )
            .child(ui::readable(
                div().text_body().text_color(p.muted),
                "history-help",
                "Select a change to undo it and all newer changes.",
            ))
            .child(
                div()
                    .id("undo-list")
                    .track_scroll(&self.history_scroll)
                    .max_h(limit)
                    .overflow_y_scroll()
                    .children(rows),
            )
            .when_some(self.error.clone(), |s, e| {
                let line = div().text_detail().text_color(p.accent);
                s.child(ui::readable(line, "history-error", e))
            })
            .child(
                ui::footer(p)
                    .child(
                        ui::secondary("cancel-history", "Cancel", p)
                            .track_focus(&self.editors.focus.history_cancel(cx))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(debug_assertions, target_os = "macos", feature = "preview"))]
    #[::core::prelude::v1::test]
    fn history_instructions_and_selected_changes_can_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let today = today_date();
        let db = Workspace::open(dir.path(), false, today).unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
        cx.simulate_accessibility_activation();
        board.update(cx, |b, cx| {
            let place = Placement::new(Horizon::Today, today);
            b.create_task("One".into(), place, None, Schedule::default(), cx);
        });
        cx.run_until_parked();
        cx.update(|w, cx| board.update(cx, |b, cx| b.show_history(w, cx)));
        let help = "Select a change to undo it and all newer changes.";
        assert_eq!(ui::node(cx, help)["value"], help);
        let tree = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let row = nodes.find(|n| {
            let label = n["aria"]["label"].as_str();
            label.is_some_and(|l| l.starts_with("Select through "))
        });
        assert_eq!(row.expect("no change listed")["aria"]["selected"], true);
    }

    #[::core::prelude::v1::test]
    fn change_time_adds_the_date_once_the_day_has_passed() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let at = day(22).and_hms_opt(9, 5, 59).unwrap();
        assert_eq!(change_time(at, day(22)), "09:05");
        assert_eq!(change_time(at, day(23)), "Tue 22 Dec 09:05");
        assert_eq!(
            change_time(at, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
            "Tue 22 Dec 2026 09:05"
        );
    }
}
