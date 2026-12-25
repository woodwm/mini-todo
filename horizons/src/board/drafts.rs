use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CaptureKey {
    page: Page,
    lane: Horizon,
    date: Option<NaiveDate>,
    column: Option<ColumnId>,
}

const INBOX: CaptureKey = CaptureKey {
    page: Page::Inbox,
    lane: Horizon::Inbox,
    date: None,
    column: None,
};

impl CaptureKey {
    fn project(id: i64, column: Option<ColumnId>) -> Self {
        Self {
            page: Page::Project(id),
            column,
            ..INBOX
        }
    }

    #[cfg(test)]
    fn today(day: NaiveDate) -> Self {
        Self {
            page: Page::Horizons,
            lane: Horizon::Today,
            date: Some(day),
            column: None,
        }
    }
}

pub(super) enum Review {
    Browse,
    Quit,
    Restore(std::path::PathBuf),
}

#[derive(Default)]
pub(super) struct CaptureDrafts {
    pub(super) adding_card: Option<Assignment>,
    pub(super) inline: Option<(Page, Placement)>,
    active: Option<CaptureKey>,
    pending: std::collections::HashMap<CaptureKey, String>,
    saved: Option<(CaptureKey, String)>,
    pub(super) review: Option<Review>,
    selected: usize,
    scroll: ScrollHandle,
}

impl CaptureDrafts {
    // Closing the inputs leaves pending text available for draft review.
    pub(super) fn close_inputs(&mut self) {
        self.inline = None;
        self.adding_card = None;
    }

    fn submitted(&self, text: &str) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|(key, title)| self.active == Some(*key) && text == title)
    }

    // Matching content at a different destination is a different draft.
    pub(super) fn saved(&mut self, key: CaptureKey, title: String) {
        if self.active == Some(key) {
            self.saved = Some((key, title));
        } else if self.pending.get(&key) == Some(&title) {
            self.pending.remove(&key);
        }
    }

    fn switch(&mut self, target: Option<CaptureKey>, text: &str) -> Option<String> {
        let clear = self.submitted(text);
        self.saved = None;
        if self.active == target {
            return clear.then(String::new);
        }
        if let Some(old) = self.active
            && !clear
            && !text.trim().is_empty()
        {
            self.pending.insert(old, text.to_owned());
        }
        self.active = target;
        Some(
            target
                .and_then(|key| self.pending.remove(&key))
                .unwrap_or_default(),
        )
    }
}

impl Board {
    fn capture_key(&self) -> Option<CaptureKey> {
        match self.page {
            Page::Project(id) if self.lists.contains(&id) => Some(CaptureKey::project(id, None)),
            Page::Project(id) => self
                .active_column(id)
                .map(|col| CaptureKey::project(id, Some(col))),
            Page::Inbox => Some(INBOX),
            page => self
                .drafts
                .inline
                .filter(|(active, _)| *active == page)
                .map(|(_, place)| CaptureKey {
                    page,
                    lane: place.lane,
                    date: place.lane.start(place.date),
                    column: None,
                }),
        }
    }

    pub(super) fn draft_submission(&self, cx: &App) -> Option<(CaptureKey, String)> {
        let text = self.capture.read(cx).value();
        self.drafts.active.map(|key| (key, text.to_string()))
    }

    pub(super) fn draft_count(&self, cx: &App) -> usize {
        let text = self.capture.read(cx).value();
        self.drafts.pending.len()
            + usize::from(!text.trim().is_empty() && !self.drafts.submitted(&text))
    }

    pub(super) fn sync_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.capture_key();
        self.switch_capture(target, window, cx);
    }

    fn switch_capture(
        &mut self,
        target: Option<CaptureKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drafts.active == target && self.drafts.saved.is_none() {
            return;
        }
        let text = self.capture.read(cx).value();
        if let Some(draft) = self.drafts.switch(target, &text) {
            let placeholder = match target.map(|key| key.page) {
                Some(Page::Inbox) => "Add to Backlog…",
                _ => "Add a task or idea…",
            };
            self.capture.update(cx, |field, cx| {
                field.set_placeholder(placeholder, window, cx);
                field.set_value(draft, window, cx);
            });
        }
    }

    pub(super) fn review_drafts(&mut self, review: Review, cx: &mut Context<Self>) {
        let Some(review) =
            self.flush_with(cx, review, |b, _, cx, review| b.review_drafts(review, cx))
        else {
            return;
        };
        self.drafts.review = Some(review);
        self.drafts.selected = 0;
        self.drafts.scroll = ScrollHandle::new();
        cx.notify();
    }

    fn destination(&self, key: CaptureKey) -> Option<String> {
        let CaptureKey {
            page,
            lane,
            date,
            column,
        } = key;
        match page {
            Page::Project(id) => {
                let board = self
                    .planner
                    .projects()
                    .iter()
                    .find(|p| p.id == id && !p.archived && p.template.is_none())?;
                if let Some(col) = column {
                    let column = board
                        .columns
                        .iter()
                        .find(|c| c.id == col.0 && !c.collapsed)?;
                    return Some(format!("{} · {}", board.name, column.name));
                }
                Some(board.name.clone())
            }
            Page::Inbox => Some("Backlog".into()),
            _ => Some(format!(
                "{} · {} {}",
                page.title(),
                calendar::name(lane),
                date.map(|d| d.to_string()).unwrap_or_default()
            )),
        }
    }

    fn resolve_draft(
        &mut self,
        key: CaptureKey,
        discard: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() || !self.drafts.pending.contains_key(&key) {
            return;
        }
        if discard {
            self.drafts.pending.remove(&key);
            self.drafts.selected = self
                .drafts
                .selected
                .min(self.drafts.pending.len().saturating_sub(1));
            if self.drafts.pending.is_empty() && matches!(self.drafts.review, Some(Review::Browse))
            {
                self.drafts.review = None;
            }
            cx.notify();
            return;
        }
        let CaptureKey {
            page,
            lane,
            date,
            column,
        } = if self.destination(key).is_none() {
            if self.drafts.pending.contains_key(&INBOX) {
                self.error = Some(
                    "Finish the existing Backlog draft before moving another draft there.".into(),
                );
                cx.notify();
                return;
            }
            let text = self.drafts.pending.remove(&key).unwrap();
            self.drafts.pending.insert(INBOX, text);
            INBOX
        } else {
            key
        };
        self.drafts.review = None;
        self.error = None;
        self.editors.close_tasks();
        self.drafts.close_inputs();
        self.selection = Default::default();
        let day = today_date();
        let date = date.unwrap_or(day);
        self.navigate_to(page, w, cx);
        match page {
            Page::Inbox => {}
            Page::Project(id) => {
                if let Some(col) = column {
                    self.lists.remove(&id);
                    self.drafts.adding_card = Some(Assignment {
                        project: ProjectId(id),
                        column: Some(col),
                    });
                } else {
                    self.lists.insert(id);
                }
            }
            _ => {
                if page == Page::Horizons {
                    self.periods[lane as usize] = date;
                    self.reveal_lane(lane);
                } else {
                    self.open_planner(page, date, w, cx);
                }
                self.drafts.inline = Some((page, Placement::new(lane, date)));
            }
        }
        self.sync_capture(w, cx);
        self.capture.update(cx, |input, cx| input.focus(w, cx));
        cx.notify();
    }

    pub(super) fn confirm_discard(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        match self.drafts.review.take() {
            Some(Review::Quit) => {
                self.drafts.pending.clear();
                if self.can_quit(cx) {
                    cx.quit();
                }
            }
            Some(Review::Restore(path)) => self.restore_after_review(path, cx),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn draft_page(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        self.switch_capture(None, w, cx);
        self.focus.focus(w, cx);
        let mut keys = self.drafts.pending.keys().copied().collect::<Vec<_>>();
        keys.sort_by_cached_key(|key| self.destination(*key));
        let selected = self.drafts.selected;
        let restoring = matches!(self.drafts.review, Some(Review::Restore(_)));
        let rows = keys
            .iter()
            .copied()
            .enumerate()
            .map(|(i, key)| {
                let label = self.destination(key);
                let action = if label.is_some() {
                    "Resume"
                } else {
                    "Move to Backlog"
                };
                let text = self.drafts.pending[&key].clone();
                let resume = format!("{action}: draft “{text}”");
                let discard = format!("Discard draft “{text}”");
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .when(i == selected, |s| s.bg(p.wash))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(ui::readable(
                                div().truncate().text_color(p.muted),
                                ("draft-destination", i),
                                label.unwrap_or_else(|| "Destination unavailable".into()),
                            ))
                            .child(
                                ui::readable(div().truncate(), ("draft-text", i), text)
                                    .aria_selected(i == selected),
                            ),
                    )
                    .child(
                        ui::secondary(("resume-draft", i), action, p)
                            .aria_label(resume)
                            .text_color(p.accent)
                            .on_click(
                                cx.listener(move |b, _, w, cx| b.resolve_draft(key, false, w, cx)),
                            ),
                    )
                    .when(!restoring, |s| {
                        s.child(
                            ui::danger(("discard-draft", i), "Discard", p)
                                .aria_label(discard)
                                .on_click(cx.listener(move |b, _, w, cx| {
                                    b.resolve_draft(key, true, w, cx)
                                })),
                        )
                    })
            })
            .collect::<Vec<_>>();
        let confirm = match self.drafts.review {
            Some(Review::Restore(_)) => Some("Discard all and restore"),
            Some(Review::Quit) => Some("Discard all and quit"),
            _ => None,
        };
        div()
            .size_full()
            .p_4()
            .bg(p.paper)
            .text_color(p.ink)
            .flex()
            .flex_col()
            .gap_2()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |b, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => b.drafts.review = None,
                    "up" | "down" => {
                        b.drafts.selected = if e.keystroke.key == "up" {
                            selected.saturating_sub(1)
                        } else {
                            (selected + 1).min(keys.len().saturating_sub(1))
                        };
                        b.drafts.scroll.scroll_to_item(b.drafts.selected);
                    }
                    "enter"
                        if confirm.is_some()
                            && e.keystroke.modifiers.shift
                            && (e.keystroke.modifiers.platform
                                || e.keystroke.modifiers.control) =>
                    {
                        b.confirm_discard(cx)
                    }
                    "delete" | "backspace" if restoring => return,
                    "enter" | "delete" | "backspace" => {
                        if let Some(key) = keys.get(selected) {
                            b.resolve_draft(*key, e.keystroke.key != "enter", w, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(ui::heading(
                div(),
                "drafts-heading",
                format!("Unsubmitted drafts ({})", rows.len()),
                1,
            ))
            .child(ui::spoken(
                div().text_body().text_color(p.muted),
                "drafts-help",
                if restoring {
                    "Up and Down select, Return resumes, Escape cancels"
                } else {
                    "Up and Down select, Return resumes, Delete discards, Escape cancels"
                },
                if restoring {
                    "↑ ↓ Select · Return Resume · Esc Cancel"
                } else {
                    "↑ ↓ Select · Return Resume · Delete Discard · Esc Cancel"
                },
            ))
            .when_some(confirm, |s, label| {
                s.child(ui::readable(
                    div().text_body(),
                    "drafts-confirm",
                    format!("Ctrl+Shift+Return · {label}"),
                ))
            })
            .when_some(self.error.clone(), |s, e| {
                s.child(ui::readable(div(), "draft-error", e))
            })
            .child(
                div()
                    .id("draft-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.drafts.scroll)
                    .children(rows),
            )
            .child(
                ui::footer(p)
                    .child(
                        ui::secondary("cancel-drafts", "Cancel", p).on_click(cx.listener(
                            |b, _, _, cx| {
                                b.drafts.review = None;
                                cx.notify();
                            },
                        )),
                    )
                    .when_some(confirm, |s, label| {
                        s.child(
                            ui::danger("discard-all", label, p)
                                .on_click(cx.listener(|b, _, _, cx| b.confirm_discard(cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn switching_destinations_preserves_only_unsaved_text() {
        let inbox = Some(INBOX);
        let column = CaptureKey::project(1, Some(ColumnId(2)));
        let project = Some(column);
        let mut drafts = CaptureDrafts::default();
        drafts.switch(inbox, "");
        drafts.saved(INBOX, "First".into());
        assert_eq!(drafts.switch(project, "Second").as_deref(), Some(""));
        drafts.saved(column, " Project task ".into());
        assert_eq!(
            drafts.switch(inbox, " Project task ").as_deref(),
            Some("Second")
        );
        assert_eq!(drafts.switch(project, "").as_deref(), Some(""));
    }

    #[::core::prelude::v1::test]
    fn submitted_column_cannot_clear_another_column_or_a_new_day() {
        let first = CaptureKey::project(1, Some(ColumnId(0)));
        let second = CaptureKey::project(1, Some(ColumnId(1)));
        let mut drafts = CaptureDrafts::default();
        drafts.switch(Some(first), "");
        drafts.switch(Some(second), "Same");
        drafts.saved(first, "Same".into());
        assert!(drafts.pending.is_empty());
        let day = today_date();
        let today = CaptureKey::today(day);
        drafts.switch(Some(today), "Same");
        drafts.switch(Some(CaptureKey::today(day + Duration::days(1))), "Old day");
        assert_eq!(drafts.pending[&today], "Old day");
        assert_eq!(drafts.pending[&second], "Same");
        drafts.switch(None, "   ");
        assert_eq!(drafts.pending.len(), 2);
    }

    #[cfg(all(target_os = "macos", feature = "preview"))]
    #[::core::prelude::v1::test]
    fn board_draft_survives_delete_undo_and_explicit_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let today = today_date();
        let db = Workspace::open(dir.path(), false, today).unwrap();
        let saved = db
            .commit(Change::Project(42, Some("Writing".into())))
            .unwrap();
        let key = CaptureKey::project(42, None);
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let win = app.add_window(|w, cx| Board::new(db, vec![], saved.projects, false, w, cx));
        win.update(&mut app, |b, w, cx| {
            b.page = Page::Project(42);
            b.lists.insert(42);
            b.sync_capture(w, cx);
            b.capture
                .update(cx, |f, cx| f.set_value("Recover me", w, cx));
            b.navigate_to(Page::Settings, w, cx);
            b.sync_capture(w, cx);
            b.write(Change::Project(42, None), cx);
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, _, cx| {
            assert!(b.destination(key).is_none());
            assert_eq!(b.draft_count(cx), 1);
            b.undo_last(cx);
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, w, cx| {
            assert_eq!(b.destination(key).as_deref(), Some("Writing"));
            b.review_drafts(Review::Browse, cx);
            b.resolve_draft(key, false, w, cx);
            assert_eq!(b.capture.read(cx).value().as_ref(), "Recover me");
            b.navigate_to(Page::Settings, w, cx);
            b.sync_capture(w, cx);
            b.write(Change::Project(42, None), cx);
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, w, cx| {
            assert!(!b.can_quit(cx));
            assert!(matches!(b.drafts.review, Some(Review::Quit)));
            b.resolve_draft(key, false, w, cx);
            assert!(b.page == Page::Inbox);
            assert_eq!(b.capture.read(cx).value().as_ref(), "Recover me");
            b.capture_item(cx);
            b.capture
                .update(cx, |f, cx| f.set_value("Next task", w, cx));
        })
        .unwrap();
        app.run_until_parked();
        win.update(&mut app, |b, w, cx| {
            b.sync_capture(w, cx);
            assert_eq!(b.planner.items()[0].title, "Recover me");
            assert_eq!(b.capture.read(cx).value().as_ref(), "Next task");
        })
        .unwrap();
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_review_resumes_and_discards_hidden_draft_by_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open_inbox(w, cx);
            b.capture
                .update(cx, |input, cx| input.set_value("Draft", w, cx));
            b.navigate_to(Page::Settings, w, cx);
        })
    });
    draw(cx);
    let button = cx.debug_bounds("drafts").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.page == Page::Inbox);
        assert_eq!(b.capture.read(cx).value().as_ref(), "Draft");
    });
    let button = cx.debug_bounds("drafts").unwrap().center();
    cx.simulate_click(button, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("backspace");
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).draft_count(cx), 0));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn draft_review_names_each_draft_and_its_buttons() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    cx.simulate_accessibility_activation();
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open_inbox(w, cx);
            b.capture
                .update(cx, |input, cx| input.set_value("Outline", w, cx));
            b.navigate_to(Page::Settings, w, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    board.update(cx, |b, cx| b.review_drafts(Review::Browse, cx));
    let heading = ui::node(cx, "Unsubmitted drafts (1)");
    assert_eq!(heading["role"], "Heading");
    assert_eq!(ui::node(cx, "Outline")["selected"], true);
    assert_eq!(ui::node(cx, "Resume: draft “Outline”")["role"], "Button");
    assert_eq!(ui::node(cx, "Discard draft “Outline”")["role"], "Button");
}
