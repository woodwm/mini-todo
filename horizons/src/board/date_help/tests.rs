use super::*;
use std::rc::Rc;

/// A board with one task dated today and one without a date, driven by clicks and keys.
struct Harness<'a> {
    board: Entity<Board>,
    db: Workspace,
    cx: &'a mut VisualTestContext,
    dated: i64,
    undated: i64,
    _root: Rc<tempfile::TempDir>,
}

fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

impl<'a> Harness<'a> {
    fn new(app: &'a mut TestAppContext) -> Self {
        let root = Rc::new(tempfile::tempdir().unwrap());
        let today = today_date();
        let db = Workspace::open(root.path(), false, today).unwrap();
        app.update(gpui_kit::init);
        let (board, cx) =
            app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
        cx.simulate_resize(size(px(1180.), px(720.)));
        for (title, lane) in [("Dated", Horizon::Today), ("Undated", Horizon::Inbox)] {
            cx.update(|w, cx| {
                board.update(cx, |b, cx| {
                    b.guide = false;
                    let at = Some(point(px(20.), px(90.)));
                    b.open_task(None, Placement::new(lane, today), None, at, w, cx);
                    let Some(Panel::Task(task)) = b.editors.panel() else {
                        panic!()
                    };
                    task.title.update(cx, |f, cx| f.set_value(title, w, cx));
                    b.save(cx);
                })
            });
            cx.run_until_parked();
        }
        let items = db.load().unwrap();
        let id = |title: &str| items.iter().find(|i| i.title == title).unwrap().id;
        let (dated, undated) = (id("Dated"), id("Undated"));
        let mut harness = Self {
            board,
            db,
            cx,
            dated,
            undated,
            _root: root,
        };
        harness.draw();
        harness
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        for _ in 0..2 {
            self.cx.update(|w, cx| w.draw(cx).clear(cx));
        }
    }

    fn details(&mut self, id: i64, full: bool) {
        let board = self.board.clone();
        self.cx.update(|_, cx| {
            board.update(cx, |b, cx| {
                b.open(Panel::Inspect(id, None), point(px(20.), px(90.)), cx)
            })
        });
        self.draw();
        if full {
            self.click("expand-document");
        }
    }

    fn bounds(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(leak(selector.to_owned()))
    }

    fn shows(&mut self, selector: &str) -> bool {
        self.bounds(selector).is_some()
    }

    #[track_caller]
    fn click(&mut self, selector: &str) {
        let at = self
            .bounds(selector)
            .unwrap_or_else(|| panic!("Missing {selector}"))
            .center();
        self.click_at(at);
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.cx.simulate_click(at, Modifiers::default());
        self.draw();
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            self.cx.simulate_keystrokes(key);
            self.draw();
        }
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.draw();
    }

    fn retype(&mut self, text: &str) {
        self.keys("cmd-a backspace");
        self.type_text(text);
    }

    fn rest(&mut self, pause: Duration) {
        self.cx.executor().advance_clock(pause);
        self.draw();
    }

    fn help(&mut self) -> Option<(String, bool)> {
        let board = self.board.clone();
        self.cx.update(|w, cx| {
            board
                .read(cx)
                .date_help(w, cx)
                .map(|help| (help.text.to_string(), help.error))
        })
    }

    /// The draft: its day, its typed text, and whether the cursor is in the date field.
    fn draft(&mut self) -> Option<(Option<NaiveDate>, String, bool)> {
        let board = self.board.clone();
        self.cx
            .update(|w, cx| match board.read(cx).editors.panel() {
                Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => Some((
                    plan.day(cx),
                    plan.date.read(cx).value().to_string(),
                    plan.date.focus_handle(cx).is_focused(w),
                )),
                _ => None,
            })
    }

    fn saved(&self, id: i64) -> Item {
        let items = self.db.load().unwrap();
        items.into_iter().find(|i| i.id == id).unwrap()
    }

    fn undo_steps(&mut self) -> usize {
        let board = self.board.clone();
        self.cx
            .update(|_, cx| board.read(cx).planner.labels().len())
    }

    /// The task details, or the full editor, are still there under a closed picker.
    fn assert_details(&mut self, full: bool) {
        let board = self.board.clone();
        self.cx.update(|_, cx| {
            let b = board.read(cx);
            assert_eq!(b.editors.full.is_some(), full);
            if !full {
                assert!(matches!(b.editors.panel(), Some(Panel::Inspect(..))));
            } else {
                assert!(b.editors.panel().is_none());
            }
        });
    }
}

fn full_day(day: NaiveDate) -> (String, bool) {
    (day.format("%a %-d %b %Y").to_string(), false)
}

fn hint_shown() -> Option<(String, bool)> {
    Some((HINT.to_owned(), false))
}

#[::core::prelude::v1::test]
fn one_click_types_in_the_row_and_the_calendar_follows() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.dated, today_date());
        let steps = h.undo_steps();
        h.details(id, full);
        assert!(h.draft().is_none());
        h.click("detail-when");
        assert_eq!(h.draft(), Some((Some(today), "".into(), true)), "{full}");
        // The picker has no heading and no second When row, and hangs below the row.
        assert!(!h.shows("schedule-When"));
        let row = h.bounds("detail-when").unwrap();
        let picker = h.bounds("property-panel").unwrap();
        assert!(picker.top() >= row.bottom(), "{picker:?} {row:?}");
        assert!(h.shows("schedule-calendar"));

        h.type_text("tomorro");
        assert_eq!(h.draft(), Some((None, "tomorro".into(), true)));
        assert!(h.shows("schedule-calendar"));
        h.type_text("w");
        let tomorrow = today + chrono::Duration::days(1);
        assert_eq!(h.draft().unwrap().0, Some(tomorrow));

        // Another click in the field, or on the row, keeps the draft.
        h.click("schedule-date");
        h.click_at(point(row.left() + px(40.), row.center().y));
        assert_eq!(h.draft(), Some((Some(tomorrow), "tomorrow".into(), true)));
        assert!(h.shows("schedule-calendar"));
        assert_eq!(h.saved(id).period, Some(today));

        // A picked day updates the row and leaves the calendar open.
        let next = today + chrono::Duration::days(2);
        h.click(&format!("pick-{next}"));
        assert_eq!(h.draft(), Some((Some(next), "".into(), true)));
        assert!(h.shows("schedule-calendar") && h.shows("schedule-date"));
        assert_eq!(h.saved(id).period, Some(today));

        h.keys("enter");
        assert!(h.draft().is_none());
        assert_eq!(h.saved(id).period, Some(next), "{full}");
        assert_eq!(h.undo_steps(), steps + 1);
        h.assert_details(full);
    }
}

#[::core::prelude::v1::test]
fn apply_saves_and_escape_cancel_and_clicking_away_drop_the_draft() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.dated, today_date());
        let steps = h.undo_steps();
        h.details(id, full);
        for leave in ["escape", "cancel", "away", "details"] {
            h.click("detail-when");
            h.type_text("tomorrow");
            match leave {
                "escape" => h.keys("escape"),
                "cancel" => h.click("cancel-panel"),
                "away" => h.click_at(point(px(300.), px(500.))),
                // Elsewhere in the details closes the picker and does nothing more.
                // The picker covers the rows below, so click something above it.
                _ => h.click(if full {
                    "document-title-area"
                } else {
                    "details-priority"
                }),
            }
            assert!(h.draft().is_none(), "{leave} {full}");
            assert_eq!(h.saved(id).period, Some(today), "{leave}");
            assert!(!h.saved(id).priority);
            h.assert_details(full);
        }
        assert_eq!(h.undo_steps(), steps);

        h.click("detail-when");
        h.type_text("tomorrow");
        h.click("save-plan");
        let tomorrow = today + chrono::Duration::days(1);
        assert_eq!(h.saved(id).period, Some(tomorrow));
        assert_eq!(h.undo_steps(), steps + 1);
        h.assert_details(full);
    }
}

#[::core::prelude::v1::test]
fn unreadable_text_is_kept_and_never_saved_and_a_task_with_no_date_takes_one() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.undated, today_date());
        h.details(id, full);
        h.click("detail-when");
        assert_eq!(h.draft().unwrap().2, true);
        h.type_text("31 feb");
        assert_eq!(h.help(), hint_shown());
        let refused = Some(("February doesn't have 31 days".to_owned(), true));
        h.keys("enter");
        assert_eq!(h.help(), refused);
        assert_eq!(h.draft(), Some((None, "31 feb".into(), true)));
        assert!(h.shows("date-invalid") && h.shows("date-error"));
        assert_eq!(h.saved(id).lane, Horizon::Inbox);
        // The status bar says it once; the picker does not repeat it.
        let board = h.board.clone();
        h.cx.update(|_, cx| assert_eq!(board.read(cx).error, None));
        h.click("save-plan");
        assert_eq!(h.help(), refused);
        assert_eq!(h.saved(id).lane, Horizon::Inbox);

        h.retype("tomorrow");
        h.keys("enter");
        assert_eq!(h.saved(id).period, Some(today + chrono::Duration::days(1)));
        assert_eq!(h.saved(id).lane, Horizon::Today);
    }
}

#[::core::prelude::v1::test]
fn ranges_periods_and_the_folded_calendar_keep_one_draft() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.dated, today_date());
        let day = |n| today + chrono::Duration::days(n);
        h.details(id, full);
        h.click("detail-when");
        h.click("choose-end-date");
        h.click("schedule-date");
        h.click(&format!("pick-{}", day(2)));
        assert!(h.shows("schedule-calendar"));
        // Typing moves the start and keeps the length.
        h.click("schedule-date");
        h.type_text("tomorrow");
        h.keys("enter");
        let saved = h.saved(id);
        assert_eq!((saved.period, saved.schedule.extra_days), (Some(day(1)), 2));

        // Time and Repeat fold the calendar; the row brings it back with the draft kept.
        h.click("detail-when");
        h.click("choose-end-date");
        h.click("choose-end-date");
        h.click(&format!("pick-{}", day(3)));
        h.keys("escape");
        h.click("detail-when");
        let board = h.board.clone();
        h.cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                let plan = b.plan_mut().unwrap();
                plan.extra_days = 0;
                plan.show_day(w, cx);
                cx.notify();
            })
        });
        h.draw();
        h.type_text("tomorrow");
        for section in ["schedule-Time", "schedule-Repeat"] {
            h.click(section);
            assert!(!h.shows("schedule-calendar"), "{section}");
            assert!(h.shows("schedule-date"));
            h.click("detail-when");
            assert!(h.shows("schedule-calendar"));
            assert_eq!(h.draft(), Some((Some(day(1)), "tomorrow".into(), true)));
        }

        // Weeks, months, years and Lifetime are plain text in the row, under the same tabs.
        for lane in ["Week", "Month", "Year", "Lifetime", "Day"] {
            h.click(&format!("tab-{lane}"));
            assert_eq!(h.shows("schedule-date"), lane == "Day", "{lane}");
            h.click("detail-when");
            assert!(h.shows("tab-Day"), "{lane}");
            assert_eq!(h.draft().unwrap().2, lane == "Day");
        }
        h.click("tab-Week");
        h.click("save-plan");
        assert_eq!(h.saved(id).lane, Horizon::Week);
    }
}

#[::core::prelude::v1::test]
fn tab_moves_between_the_row_the_field_and_the_form() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let id = h.dated;
        h.details(id, full);
        h.click("detail-when");
        let focused = |h: &mut Harness| {
            let board = h.board.clone();
            h.cx.update(|w, cx| {
                let Some(Panel::When(_, plan)) = board.read(cx).editors.panel() else {
                    panic!()
                };
                if plan.date.focus_handle(cx).is_focused(w) {
                    "field"
                } else if plan.rows[0].is_focused(w) {
                    "row"
                } else if plan.rows[1].is_focused(w) {
                    "time"
                } else if plan.submit.is_focused(w) {
                    "apply"
                } else {
                    "other"
                }
            })
        };
        // Left and right move the cursor in the field.
        h.type_text("fri");
        h.keys("left left");
        h.type_text("x");
        assert_eq!(h.draft().unwrap().1, "fxri");
        h.keys("backspace");
        h.keys("shift-tab");
        assert_eq!(focused(&mut h), "row");
        // From the row they change tabs, also after the calendar was folded.
        h.keys("right");
        assert!(!h.shows("schedule-date"));
        h.keys("left");
        assert!(h.shows("schedule-date"));
        h.keys("tab");
        assert_eq!(focused(&mut h), "field");
        // The arrows, the end date and Clear date follow the field, then Time.
        h.keys("tab tab tab tab tab");
        assert_eq!(focused(&mut h), "time");
        h.keys("shift-tab shift-tab shift-tab shift-tab shift-tab");
        assert_eq!(focused(&mut h), "field");
        h.keys("shift-tab shift-tab");
        assert_eq!(focused(&mut h), "apply");
        // Return on the row puts the cursor back in its field.
        h.keys("tab enter");
        assert_eq!(focused(&mut h), "field");
    }
}

#[::core::prelude::v1::test]
fn without_task_details_the_picker_keeps_its_own_row() {
    let mut app = TestAppContext::single();
    let mut h = Harness::new(&mut app);
    let (id, today) = (h.dated, today_date());
    let board = h.board.clone();
    h.cx.update(|w, cx| board.update(cx, |b, cx| b.open_when(id, point(px(300.), px(90.)), w, cx)));
    h.draw();
    assert!(h.shows("schedule-When") && h.shows("schedule-date"));
    h.click("schedule-date");
    assert_eq!(h.help(), hint_shown());
    h.type_text("tomorrow");
    h.keys("enter");
    assert_eq!(h.saved(id).period, Some(today + chrono::Duration::days(1)));
}

#[::core::prelude::v1::test]
fn the_status_bar_reads_the_date_after_a_pause_or_return() {
    let mut app = TestAppContext::single();
    let mut h = Harness::new(&mut app);
    let (id, today) = (h.dated, today_date());
    h.details(id, false);
    let footer = h.bounds("shortcuts-button").unwrap();
    assert!(!h.shows("date-help"));
    h.click("detail-when");
    assert_eq!(h.help(), hint_shown());
    assert!(h.shows("date-help"));
    h.type_text("tomorrow");
    assert_eq!(h.help(), Some(full_day(today + chrono::Duration::days(1))));

    // Half-typed words are not called out, and each key starts the pause again.
    h.retype("tomo");
    h.rest(PAUSE / 2);
    h.type_text("r");
    h.rest(PAUSE * 3 / 4);
    assert_eq!(h.help(), hint_shown());
    assert!(!h.shows("date-invalid"));
    h.rest(PAUSE / 2);
    let unknown = Some(("Not a date. Try tomorrow, fri or 15 jan".to_owned(), true));
    assert_eq!(h.help(), unknown);
    assert!(h.shows("date-invalid"));
    assert_eq!(h.bounds("shortcuts-button"), Some(footer));
    // More typing clears the message and the mark at once.
    h.type_text("x");
    assert_eq!(h.help(), hint_shown());
    assert!(!h.shows("date-invalid"));

    // A save error is never hidden by date help.
    let board = h.board.clone();
    h.cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.error = Some("Could not save".into());
            cx.notify();
        })
    });
    h.draw();
    assert!(!h.shows("date-help") && !h.shows("date-error"));
    h.cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.error = None;
            cx.notify();
        })
    });

    // Leaving the field brings back the summary and keeps the mark.
    h.keys("tab");
    assert_eq!(h.help(), None);
    assert!(!h.shows("date-help") && !h.shows("date-error"));
    assert!(h.shows("date-invalid"));
    // Closing drops the draft, its mark and its pending message.
    h.keys("escape");
    h.rest(PAUSE * 2);
    assert!(!h.shows("date-invalid"));
    h.click("detail-when");
    assert_eq!(h.help(), hint_shown());
}

#[::core::prelude::v1::test]
fn the_deadline_uses_the_same_reading_and_help() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.dated, today_date());
        h.details(id, full);
        h.click("deadline-input");
        assert_eq!(h.help(), hint_shown());
        h.type_text("1/2");
        h.keys("enter");
        let refused = Some(("Write the month as a word: 1 feb or 2 jan".to_owned(), true));
        assert_eq!(h.help(), refused);
        assert!(h.shows("date-invalid") && h.shows("date-error"));
        assert_eq!(h.saved(id).deadline, None);
        // Apply with the same text returns the cursor to the field.
        h.click("apply-inline-deadline");
        assert_eq!(h.help(), refused);

        h.retype("tomorrow");
        let tomorrow = today + chrono::Duration::days(1);
        assert_eq!(h.help(), Some(full_day(tomorrow)));
        h.keys("enter");
        assert_eq!(h.saved(id).deadline, Some(tomorrow));
        // The field now shows its saved value.
        assert_eq!(h.help(), hint_shown());
    }
}

#[::core::prelude::v1::test]
fn a_new_task_has_the_same_help() {
    let mut app = TestAppContext::single();
    let mut h = Harness::new(&mut app);
    h.keys("cmd-n");
    h.type_text("Another");
    h.click("schedule-When");
    h.click("schedule-date");
    assert_eq!(h.help(), hint_shown());
    h.type_text("thu 23 dec 2026");
    h.keys("enter");
    assert_eq!(
        h.help(),
        Some(("23 Dec 2026 is a Wednesday".to_owned(), true))
    );
    assert_eq!(h.db.load().unwrap().len(), 2);
}

#[::core::prelude::v1::test]
fn the_longest_messages_fit_a_small_window() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let id = h.dated;
        h.details(id, full);
        let board = h.board.clone();
        for typed in [
            "10/11",
            "12/11",
            "10/11/2027",
            "29 feb 2027",
            "30 september",
            "31 september",
            "blah",
        ] {
            // In a wide window the message has all the room it wants.
            h.cx.simulate_resize(size(px(1180.), px(720.)));
            h.draw();
            h.click("detail-when");
            h.type_text(typed);
            h.keys("enter");
            let Some(natural) = h.bounds("date-error") else {
                // A day that exists saves.
                continue;
            };
            h.cx.simulate_resize(size(px(480.), px(440.)));
            h.draw();
            if full {
                // A narrow full editor keeps its properties in a drawer.
                h.cx.update(|_, cx| {
                    board.update(cx, |b, cx| {
                        b.editors.full.as_mut().unwrap().1.show_sidebar();
                        cx.notify();
                    })
                });
                h.draw();
            }
            let message = h.bounds("date-error").unwrap();
            assert_eq!(message.size, natural.size, "{typed} is cut short");
            assert!(message.size.height <= px(20.), "{typed}: {message:?}");
            assert!(message.bottom() <= px(440.), "{typed}: {message:?}");
            // The picker keeps clear of the message under it.
            let picker = h.bounds("property-panel").unwrap();
            assert!(picker.bottom() <= message.top(), "{picker:?} {message:?}");
            if !full {
                let toggle = h.bounds("shortcuts-button").unwrap();
                assert!(toggle.right() <= px(480.), "{typed}: {toggle:?}");
                assert!(message.right() <= toggle.left(), "{typed}: {message:?}");
            }
            h.keys("escape");
        }
    }
}

#[::core::prelude::v1::test]
fn typing_dates_are_listed_with_the_shortcuts() {
    let mut app = TestAppContext::single();
    let mut h = Harness::new(&mut app);
    h.cx.simulate_resize(size(px(480.), px(440.)));
    h.draw();
    h.click("shortcuts-button");
    let card = h.bounds("shortcut-help").unwrap();
    let words = h.bounds("typing-dates").unwrap();
    assert!(card.bottom() <= px(440.) && words.size.width <= card.size.width);
}

// Opening a picker first saves pending text, which delays the panel by a frame or more.
#[::core::prelude::v1::test]
fn the_cursor_reaches_the_row_after_a_pending_save() {
    for full in [false, true] {
        let mut app = TestAppContext::single();
        let mut h = Harness::new(&mut app);
        let (id, today) = (h.dated, today_date());
        h.details(id, full);
        h.click(if full {
            "document-title-area"
        } else {
            "details-priority"
        });
        let board = h.board.clone();
        h.cx.update(|w, cx| {
            board.update(cx, |b, cx| {
                let title = match (&b.editors.full, b.editors.panel()) {
                    (Some((_, d)), _) => d.title_field(),
                    (_, Some(Panel::Inspect(_, Some(d)))) => d.title_field(),
                    _ => panic!("no details"),
                };
                title.update(cx, |f, cx| f.set_value("Renamed", w, cx));
                b.open_when(id, point(px(20.), px(90.)), w, cx);
                assert!(b.busy());
            })
        });
        h.draw();
        assert_eq!(h.draft(), Some((Some(today), "".into(), true)), "{full}");
        assert_eq!(h.saved(id).title, "Renamed");
    }
}
