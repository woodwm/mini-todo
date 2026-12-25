use super::*;

#[derive(Clone, Copy)]
pub(in crate::board) enum Recovery {
    Restore,
    External,
}

impl Board {
    // Never apply a callback from a pre-replacement settings read to this profile.
    pub(in crate::board) fn require_reload(&mut self, reason: Recovery) {
        self.reset_calendar_reader();
        self.operations.require_reload(reason);
        self.commands.clear_history();
        self.items.clear();
        self.projects.clear();
        self.period_notes.clear();
        self.saved_searches.clear();
        self.selection = Default::default();
        self.lists.clear();
        self.drafts = Default::default();
        self.tools = Default::default();
        self.editors = Default::default();
        self.task_drag = None;
        self.timeline.pending = None;
        self.timeline.any_time = Default::default();
        self.move_notice = None;
        #[cfg(windows_menu)]
        {
            self.windows_menu = None;
        }
    }

    pub(in crate::board) fn recovery_page(
        &mut self,
        reason: Recovery,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let message = match reason {
            Recovery::Restore => "Backup restored. Your previous data is in a safety backup.",
            Recovery::External => "External changes were saved.",
        };
        let actions =
            div()
                .flex()
                .gap_2()
                .when(self.operations.can_retry(), |row| {
                    row.child(ui::primary("retry-reload", "Retry reload", p).on_click(
                        cx.listener(move |b, _, _, cx| b.run_job(Job::Retry(reason), cx)),
                    ))
                })
                .child(
                    ui::secondary("quit-reload", "Quit", p)
                        .aria_label("Quit Bearing")
                        .on_click(cx.listener(|b, _, _, cx| {
                            if b.can_quit(cx) {
                                cx.quit();
                            }
                        })),
                )
                .child(self.problem_report_button(p, cx));
        div()
            .size_full()
            .bg(p.paper)
            .text_color(p.ink)
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .child(ui::readable(div(), "recovery-message", message))
            .child(ui::readable(
                div(),
                "recovery-detail",
                "Bearing couldn’t reload the saved profile. Retry or quit and reopen Bearing.",
            ))
            .child(actions)
            .child(ui::readable(div(), "recovery-note", self.tools.note.clone()).role(Role::Status))
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn failed_reload_after_restore_blocks_stale_edits() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(dir.path(), false, today).unwrap();
    db.set("daily", "off").unwrap();
    let backup = db.snapshot("manual").unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |b, _, cx| {
        b.create_task(
            "Pre-restore".into(),
            Placement::new(Horizon::Inbox, today),
            None,
            Schedule::default(),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.items.len(), 1);
        assert!(b.commands.can_undo());
        b.open_inbox(w, cx);
        b.capture
            .update(cx, |input, cx| input.set_value("Keep on failure", w, cx));
        b.page = Page::Settings;
        b.sync_capture(w, cx);
        b.request_restore(dir.path().join("missing.db"), cx);
        assert!(matches!(b.drafts.review, Some(drafts::Review::Restore(_))));
        b.confirm_discard(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(b.commands.can_undo() && !b.busy());
        assert_eq!(b.items.len(), 1);
        assert_eq!(b.db.snapshots().unwrap(), std::slice::from_ref(&backup));
        assert_eq!(b.draft_count(cx), 1);
        b.tools.fail_reload = true;
        b.request_restore(backup, cx);
        b.confirm_discard(cx);
    })
    .unwrap();
    app.run_until_parked();
    let generation = |b: &Board| b.db.generation().unwrap();
    let (token, copies) = win
        .update(&mut app, |b, _, cx| {
            assert!(b.db.load().unwrap().is_empty());
            assert_eq!(b.draft_count(cx), 0);
            let copies = b.db.snapshots().unwrap();
            assert_eq!(copies.len(), 2);
            assert!(
                b.busy() && b.operations.recovery().is_some(),
                "{}",
                b.tools.note
            );
            assert!(b.items.is_empty() && !b.commands.can_undo());
            b.tools.fail_reload = true;
            b.run_job(Job::Retry(Recovery::Restore), cx);
            (generation(b), copies)
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(b.busy() && b.operations.recovery().is_some());
        b.run_job(Job::Retry(Recovery::Restore), cx);
        b.run_job(Job::Retry(Recovery::Restore), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(!b.busy() && b.operations.recovery().is_none());
        assert!(b.items.is_empty() && !b.commands.can_undo());
        assert_eq!(generation(b), token);
        assert_eq!(b.db.snapshots().unwrap(), copies);
        assert!(b.can_quit(cx));
    })
    .unwrap();
    drop(app);
    let db = Workspace::open(dir.path(), false, today).unwrap();
    assert!(db.load().unwrap().is_empty());
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn replacement_rejects_pending_calendar_results_without_forgetting_sources() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    win.update(&mut app, |b, _, _| {
        b.external.visible = true;
        b.external.selected = vec!["sample-work".into()];
        let ticket = b.external.begin(day);
        b.external.apply(ticket, Ok(crate::external::demo(day)));
        assert!(!b.external.events(day).is_empty());
        let pending = b.external.begin(day);
        b.require_reload(Recovery::Restore);
        b.external.apply(pending, Ok(crate::external::demo(day)));
        assert!(b.external.events(day).is_empty());
        assert!(!b.external.loading);
        assert_eq!(b.external.selected, ["sample-work"]);
    })
    .unwrap();
}
