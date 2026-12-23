use super::*;

impl Board {
    pub(in crate::board) fn daily_backup(&mut self, cx: &mut Context<Self>) {
        let day = today_date();
        if self.operations.backing_up || self.tools.backup_day == Some(day) || self.busy() {
            return;
        }
        self.operations.backing_up = true;
        let db = self.db.clone();
        let task = cx.background_executor().spawn(async move { db.daily() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                board.operations.backing_up = false;
                if let Err(e) = result {
                    board.record_problem(crate::report::Operation::Backup, Some(e.kind()));
                    board.error = Some(format!("Backup failed: {e}"));
                } else {
                    board.tools.backup_day = Some(day);
                    if board
                        .error
                        .as_deref()
                        .is_some_and(|e| e.starts_with("Backup failed:"))
                    {
                        board.error = None;
                    }
                }
                if board.page == Page::Settings {
                    board.refresh_tools(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn backup_retries_even_after_render_advanced_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], true, w, cx));
    let path = dir.path().join("Snapshots");
    std::fs::write(&path, "unavailable").unwrap();
    // Render has already advanced the visible date when the timer fires.
    win.update(&mut app, |b, _, _| {
        b.tools.backup_day = Some(day - Duration::days(1));
    })
    .unwrap();
    app.run_until_parked();
    let tick = |app: &mut TestAppContext| {
        app.executor()
            .advance_clock(std::time::Duration::from_secs(60));
        app.run_until_parked();
    };
    tick(&mut app);
    win.update(&mut app, |b, _, _| assert!(b.error.is_some()))
        .unwrap();
    std::fs::remove_file(path).unwrap();
    tick(&mut app);
    win.update(&mut app, |b, _, _| assert!(b.error.is_none()))
        .unwrap();
    assert_eq!(db.snapshots().unwrap().len(), 1);
}
