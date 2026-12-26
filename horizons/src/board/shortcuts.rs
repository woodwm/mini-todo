use super::*;

pub(super) const NEW_HINT: &str = if cfg!(target_os = "macos") {
    "New task · ⌘N"
} else {
    "New task · Ctrl+N"
};
pub(super) const SEARCH_HINT: &str = if cfg!(target_os = "macos") {
    "Search tasks · ⌘F"
} else {
    "Search tasks · Ctrl+F"
};
pub(super) const UNDO_HINT: &str = if cfg!(target_os = "macos") {
    "Undo history · ⌘Z undoes the latest change"
} else {
    "Undo history · Ctrl+Z undoes the latest change"
};

/// A row's keys in words.
fn spoken(keys: &[&str]) -> String {
    // The two arrows are alternatives; other keys are pressed together.
    let join = if keys == ["↑", "↓"] { " or " } else { "+" };
    let words: Vec<_> = keys
        .iter()
        .map(|&key| match key {
            "⌘" => "Command",
            "↑" => "Up arrow",
            "↓" => "Down arrow",
            "↑ / ↓" => "Up or Down arrow",
            "F / E / V / H" => "F, E, V or H",
            other => other,
        })
        .collect();
    words.join(join)
}

impl Board {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub(super) fn show_about(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        drop(w.prompt(
            PromptLevel::Info,
            "Bearing",
            Some(concat!("Version ", env!("CARGO_PKG_VERSION"))),
            &["OK"],
            cx,
        ));
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub(super) fn show_getting_started(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        self.selection.help = false;
        self.guide = true;
        cx.notify();
    }

    pub(super) fn dismiss_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.selection.help = false;
        cx.notify();
    }

    pub(super) fn shortcut_help(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Div {
        let size = workspace_size(window);
        let cmd = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        let row = |label: &'static str, keys: &[&'static str]| {
            let text = format!("{label}: {}", spoken(keys));
            div()
                .id(label)
                .role(Role::Label)
                .aria_label(text.clone())
                .aria_value(text)
                .flex()
                .items_center()
                .gap_1()
                .py_1()
                .child(div().flex_1().child(label))
                .children(keys.iter().map(|&key| {
                    div()
                        .rounded_md()
                        .border_1()
                        .border_color(p.line)
                        .bg(p.wash)
                        .min_w(px(24.))
                        .px_1()
                        .text_center()
                        .text_caption()
                        .child(key)
                }))
        };
        let heading = |label: &'static str| {
            div()
                .id(label)
                .role(Role::Heading)
                .aria_label(label)
                .mt_3()
                .mb_1()
                .text_detail()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.muted)
                .child(label)
        };
        let card = div()
            .id("shortcut-help")
            .role(Role::Dialog)
            .aria_label("Keyboard shortcuts")
            .track_focus(&self.editors.focus.help(cx))
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .debug_selector(|| "shortcut-help".into())
            .absolute()
            .right(px(16.))
            .bottom(px(44.))
            .w(px(336.).min(size.width - px(32.)))
            .max_h(size.height - px(56.))
            .overflow_y_scroll()
            .occlude()
            .bg(p.paper)
            .rounded_lg()
            .border_1()
            .border_color(p.line)
            .shadow_lg()
            .p_4()
            .text_body()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Keyboard shortcuts"),
                    )
                    .child(
                        self.action("×", p, cx, |b, _, cx| b.dismiss_shortcuts(cx))
                            .aria_label("Close")
                            .text_title()
                            .tooltip(planning::hint("Close shortcuts · Esc")),
                    ),
            )
            .child(heading("General"))
            .child(row("New task", &[cmd, "N"]))
            .child(row("New Backlog task", &[cmd, "Shift", "I"]))
            .child(row("Search", &[cmd, "F"]))
            .child(row("Review drafts", &[cmd, "Shift", "D"]))
            .child(row("Undo", &[cmd, "Z"]))
            .child(row("Toggle sidebar", &[cmd, "B"]))
            .child(row("Move in sidebar", &["↑", "↓"]))
            .child(row("Toggle shortcuts", &["?"]))
            .when(
                cfg!(any(target_os = "macos", target_os = "windows")),
                |card| {
                    card.child(row("Settings", &[cmd, ","]))
                        .child(heading("Navigation"))
                        .child(row(Page::Inbox.title(), &[cmd, "1"]))
                        .child(row(Page::Day.title(), &[cmd, "2"]))
                        .child(row(Page::Horizons.title(), &[cmd, "3"]))
                        .child(row(Page::CalendarGrid.title(), &[cmd, "4"]))
                        .child(row(Page::Completed.title(), &[cmd, "5"]))
                        .child(row("Go to Today", &[cmd, "T"]))
                },
            )
            .when(cfg!(target_os = "windows"), |card| {
                card.child(row("File, Edit, View, Help", &["Alt", "F / E / V / H"]))
            })
            .child(heading("Typing dates"))
            .child(
                div()
                    .debug_selector(|| "typing-dates".into())
                    .flex()
                    .flex_col()
                    .py_1()
                    .child(ui::readable(
                        div(),
                        "date-words",
                        "Words: today, tomorrow, weekend, next week",
                    ))
                    .child(ui::readable(
                        div(),
                        "date-weekdays",
                        "Next weekday: fri or friday",
                    ))
                    .child(ui::readable(
                        div(),
                        "date-dates",
                        "Dates: 15 jan, 15 jan 2027, 2027-01-15",
                    )),
            )
            .child(heading("Task lists"))
            .child(ui::readable(
                div().text_detail().text_color(p.muted).mb_1(),
                "list-keys",
                "Backlog, Agenda and Completed. Press Esc to leave the input field first.",
            ))
            .child(row("Navigate", &["↑", "↓"]))
            .child(row("Open task", &["Enter"]))
            .child(row("Toggle completion", &["Space"]))
            .child(row("Toggle priority", &["P"]))
            .child(row("Schedule", &["S"]))
            .child(row("Task menu", &["M"]))
            .child(row("Move to column", &["C"]))
            .child(row("Reorder", &["Alt", "↑ / ↓"]))
            .child(row("Select multiple", &[cmd, "Click"]))
            .child(row("Select range", &["Shift", "Click"]));
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .child(
                div()
                    .id("dismiss-shortcuts")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_click(cx.listener(|b, _, _, cx| b.dismiss_shortcuts(cx))),
            )
            .child(card.with_animation(
                "shortcut-fade",
                Animation::new(std::time::Duration::from_millis(120)),
                |card, progress| card.opacity(progress),
            ))
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn shortcuts_preserve_layout_selection_and_draft() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(root.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, vec![], true, w, cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.selection.ids = vec![id];
            b.drafts.inline = Some((b.page, Placement::new(Horizon::Today, day)));
            b.sync_capture(w, cx);
            b.capture.update(cx, |f, cx| {
                f.set_value("Draft", w, cx);
                f.focus(w, cx);
            });
        })
    });
    draw(cx);
    let button = cx.debug_bounds("shortcuts-button").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    assert_eq!(cx.debug_bounds("shortcuts-button"), Some(button));
    let card = cx.debug_bounds("shortcut-help").unwrap();
    assert!(card.bottom() <= button.top());
    cx.simulate_click(card.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("shortcut-help").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("shortcut-help").is_none());
    cx.update(|w, cx| {
        let b = board.read(cx);
        assert_eq!(b.selection.ids, vec![id]);
        assert!(b.drafts.inline.is_some());
        assert_eq!(b.capture.read(cx).value().as_ref(), "Draft");
        assert!(b.capture.read(cx).focus_handle(cx).is_focused(w));
    });
    for target in [button.center(), point(px(10.), px(70.))] {
        cx.simulate_click(button.center(), Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("shortcut-help").is_some());
        cx.simulate_click(target, Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("shortcut-help").is_none());
    }
    cx.update(|w, cx| board.read(cx).focus.clone().focus(w, cx));
    for visible in [true, false] {
        cx.simulate_keystrokes("?");
        draw(cx);
        assert_eq!(cx.debug_bounds("shortcut-help").is_some(), visible);
    }
    let sidebar = cx.update(|_, cx| board.read(cx).sidebar);
    cx.simulate_keystrokes("? cmd-b");
    draw(cx);
    assert!(cx.debug_bounds("shortcut-help").is_none());
    cx.update(|_, cx| assert_eq!(board.read(cx).sidebar, !sidebar));
}
