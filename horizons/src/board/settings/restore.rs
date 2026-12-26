use super::*;

impl Board {
    pub(in crate::board) fn restore_after_review(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.run_job(Job::Restore(path), cx);
    }

    pub(super) fn request_restore(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.draft_count(cx) > 0 {
            self.editors.close_panel();
            self.review_drafts(drafts::Review::Restore(path), cx);
        } else {
            self.run_job(Job::Restore(path), cx);
        }
    }

    pub(in crate::board) fn confirm_restore(
        &self,
        file: &std::path::Path,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = file.to_owned();
        let warning = "Replaces tasks, boards, Trash and settings in this profile. Undo history will be cleared. A safety copy is made first.";
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(ui::readable(
                div().font_weight(FontWeight::SEMIBOLD),
                "confirm-title",
                "Restore this backup?",
            ))
            .child(ui::readable(div(), "confirm-backup", backup_label(&path)))
            .child(ui::readable(
                div().text_body().text_color(p.muted),
                "confirm-detail",
                warning,
            ))
            .child(
                self.dialog_actions(
                    ui::danger("restore-backup", "Restore backup", p).on_click(
                        cx.listener(move |b, _, _, cx| b.request_restore(path.clone(), cx)),
                    ),
                    p,
                    cx,
                ),
            )
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn restore_reloads_live_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    db.set("calendar_expanded", "off").unwrap();
    db.set("theme", "Dark").unwrap();
    let backup = db.snapshot("manual").unwrap();
    db.set("theme", "Light").unwrap();
    db.set("calendar_expanded", "on").unwrap();
    db.set("guide", "seen").unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |b, _, cx| {
        assert!(b.calendar_expanded && !b.guide);
        assert_eq!(theme::Choice::current(cx), theme::Choice::Light);
        b.page = Page::Settings;
        b.run_job(Job::Restore(backup), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert!(!b.calendar_expanded && b.guide);
        assert!(theme::is_dark(w, cx));
    })
    .unwrap();
}
