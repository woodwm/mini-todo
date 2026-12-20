use super::*;
use std::path::Path;

type Snapshot = Result<(Vec<Item>, Vec<Project>), horizons_core::WorkspaceError>;

use horizons_ipc::Refusal;

impl Board {
    pub(crate) fn start_ipc(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::bounded(1);
        let listener = horizons_ipc::serve(dir, move |call| {
            if let Err(error) = sender.try_send(call) {
                error.into_inner().busy();
            }
        });
        let Ok(listener) = listener else {
            eprintln!("Horizons CLI connection unavailable");
            return;
        };
        self.ipc_listener = Some(listener);
        cx.spawn(async move |this, cx| {
            while let Ok(call) = receiver.recv().await {
                let write = call.is_write();
                let ready = this.update(cx, |board, cx| {
                    board
                        .begin_queued_ipc(write, cx)
                        .map(|editing| (board.db.clone(), board.demo, editing))
                });
                let (db, demo, editing) = match ready {
                    Ok(Ok(ready)) => ready,
                    Ok(Err(reason)) => {
                        call.refuse(reason);
                        continue;
                    }
                    _ => {
                        call.busy();
                        continue;
                    }
                };
                let (reply, snapshot) = cx
                    .background_executor()
                    .spawn(async move {
                        let reply = call.execute(&db, demo);
                        let snapshot = reply.changed().then(|| db.read_snapshot(true));
                        (reply, snapshot)
                    })
                    .await;
                if write {
                    let _ = this.update(cx, |board, cx| board.finish_ipc(snapshot, cx));
                }
                if editing {
                    reply.with_edits().send();
                } else {
                    reply.send();
                }
            }
        })
        .detach();
    }

    // Quit can be accepted after the listener queued a request but before
    // GPUI dequeues it. Check ownership immediately before reserving a write.
    fn begin_queued_ipc(&mut self, write: bool, cx: &mut Context<Self>) -> Result<bool, Refusal> {
        if self.ipc_listener.is_none() {
            return Err(Refusal::Busy);
        }
        self.begin_ipc(write, cx)
    }

    fn begin_ipc(&mut self, write: bool, cx: &mut Context<Self>) -> Result<bool, Refusal> {
        if self.operations.recovery().is_some() {
            return Err(Refusal::Recovery);
        }
        if self.busy()
            || self.operations.backing_up
            || cx.has_active_drag()
            || self.document_saving()
        {
            return Err(Refusal::Busy);
        }
        #[cfg(target_os = "macos")]
        if self.promised_email.is_some() {
            return Err(Refusal::Busy);
        }
        // Open editors can own a pending autosave even when their text looks clean.
        let editing = !matches!(
            self.panel,
            None | Some(
                Panel::Pages
                    | Panel::Earlier(_)
                    | Panel::List(_)
                    | Panel::Browse(_)
                    | Panel::Search(None, _)
                    | Panel::Boards(None)
                    | Panel::Menu(_)
                    | Panel::BoardMenu(_)
                    | Panel::ColumnMenu(..)
            )
        ) || self.inspector.is_some()
            || self.full.is_some()
            || self.note_editor.is_some()
            || self.drafts.review.is_some()
            || self.draft_count(cx) > 0;
        if write {
            if editing {
                return Err(Refusal::Editing);
            }
            self.operations.start();
            cx.notify();
        }
        Ok(editing)
    }

    fn finish_ipc(&mut self, snapshot: Option<Snapshot>, cx: &mut Context<Self>) {
        // A rejected, replayed or no-op write leaves local undo intact.
        if let Some(snapshot) = snapshot {
            self.commands.clear_history();
            self.move_notice = None;
            match snapshot {
                Ok((items, projects)) => {
                    self.items = items;
                    self.projects = projects;
                    self.ensure_valid_page();
                    if matches!(self.page, Page::Settings | Page::Trash) {
                        self.refresh_tools(cx);
                    }
                    if !self.selection.ids.is_empty() {
                        let visible: std::collections::HashSet<_> =
                            self.list_ids().into_iter().collect();
                        self.selection.ids.retain(|id| visible.contains(id));
                    }
                    if !self.items.is_empty() {
                        self.guide = false;
                    }
                }
                // The commit is durable. Block edits against the old view but allow quit.
                Err(_) => self.require_reload(settings::Recovery::External),
            }
        }
        self.operations.finish();
        cx.notify();
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn ipc_refresh_preserves_navigation_and_only_invalidates_effective_history() {
        let dir = tempfile::tempdir().unwrap();
        let today = today_date();
        let db = Workspace::open(dir.path(), false, today).unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
        window
            .update(&mut app, |b, w, cx| {
                b.navigate_to(Page::Inbox, w, cx);
                b.create_task(
                    "Draft".into(),
                    Placement::new(Horizon::Inbox, today),
                    None,
                    Schedule::default(),
                    cx,
                );
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Busy));
            })
            .unwrap();
        app.run_until_parked();
        window
            .update(&mut app, |b, _, cx| {
                let id = b.items[0].id;
                b.selection.ids.push(id);
                let date = b.selected;
                assert_eq!(b.begin_ipc(true, cx), Ok(false));
                assert!(!b.can_quit(cx));
                b.finish_ipc(None, cx);
                assert!(b.commands.can_undo());
                assert_eq!(b.begin_ipc(true, cx), Ok(false));
                b.db.commit(Change::Priority(id, true)).unwrap();
                b.finish_ipc(Some(b.db.read_snapshot(true)), cx);
                assert!(b.item(id).priority);
                assert!(b.page == Page::Inbox);
                assert_eq!(b.selected, date);
                assert_eq!(b.selection.ids, [id]);
                assert!(!b.busy() && !b.commands.can_undo());
                b.show_completed = false;
                assert_eq!(b.begin_ipc(true, cx), Ok(false));
                b.db.commit(Change::Complete(id, true)).unwrap();
                b.finish_ipc(Some(b.db.read_snapshot(true)), cx);
                assert!(b.selection.ids.is_empty());
            })
            .unwrap();
    }

    #[::core::prelude::v1::test]
    fn ipc_protects_editors_and_allows_quit_after_failed_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let today = today_date();
        let db = Workspace::open(dir.path(), true, today).unwrap();
        let items = db.load().unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
        window
            .update(&mut app, |b, w, cx| {
                let id = b.items[0].id;
                b.open(Panel::Pages, point(px(20.), px(80.)), cx);
                assert_eq!(b.begin_ipc(true, cx), Ok(false));
                b.finish_ipc(None, cx);
                b.open(Panel::Inspect(id, None), point(px(20.), px(80.)), cx);
                b.prepare_details(w, cx);
                assert_eq!(b.begin_ipc(false, cx), Ok(true));
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Editing));
                b.panel = None;
                b.note_editor = Some((Placement::new(Horizon::Week, today), b.capture.clone()));
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Editing));
                b.note_editor = None;
                b.page = Page::Inbox;
                b.sync_capture(today, w, cx);
                b.capture
                    .update(cx, |input, cx| input.set_value("Unsubmitted", w, cx));
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Editing));
                b.page = Page::Today;
                b.sync_capture(today, w, cx);
                assert!(b.capture.read(cx).value().is_empty());
                assert_eq!(b.begin_ipc(false, cx), Ok(true));
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Editing));
                b.page = Page::Inbox;
                b.sync_capture(today, w, cx);
                assert_eq!(b.capture.read(cx).value().as_ref(), "Unsubmitted");
                b.capture
                    .update(cx, |input, cx| input.set_value("  \t", w, cx));
                assert_eq!(b.begin_ipc(false, cx), Ok(false));
                assert_eq!(b.begin_ipc(true, cx), Ok(false));
                b.open(Panel::Inspect(id, None), point(px(20.), px(80.)), cx);
                assert!(b.panel.is_none());
                b.finish_ipc(
                    Some(Err(horizons_core::WorkspaceError::storage(
                        "failed refresh",
                    ))),
                    cx,
                );
                assert!(b.busy() && b.operations.recovery().is_some());
                assert_eq!(b.begin_ipc(false, cx), Err(Refusal::Recovery));
                assert_eq!(b.begin_ipc(true, cx), Err(Refusal::Recovery));
                assert!(b.can_quit(cx));
            })
            .unwrap();
    }

    #[::core::prelude::v1::test]
    fn remote_create_reaches_the_live_board() {
        use horizons_ipc::{Mode, Request, remote};
        use std::{
            thread,
            time::{Duration, Instant},
        };

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let db = Workspace::open(dir.path(), false, today_date()).unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.add_window(|w, cx| {
            let mut board = Board::new(db, vec![], vec![], false, w, cx);
            board.start_ipc(dir.path(), cx);
            assert!(board.ipc_listener.is_some());
            board
        });
        window
            .update(&mut app, |b, w, cx| {
                b.page = Page::Inbox;
                b.sync_capture(today_date(), w, cx);
                b.capture
                    .update(cx, |f, cx| f.set_value("Private draft", w, cx));
                b.page = Page::Today;
                b.sync_capture(today_date(), w, cx);
                assert_eq!(b.draft_count(cx), 1);
            })
            .unwrap();
        let path = dir.path().to_owned();
        let client = thread::spawn(move || {
            let status = remote(&path, Request::Status(true)).unwrap();
            assert_eq!(status["desktop_edits_excluded"], true);
            let request = serde_json::from_value(serde_json::json!({
                "api_version": 1, "request_id":status["request_id"], "generation":status["generation"],
                "operations":[{"op":"create_task", "title":"From CLI"}]
            })).unwrap();
            let error = remote(&path, Request::Mutation(Mode::Apply(None), request)).unwrap_err();
            assert_eq!(error.value["code"], "desktop_editing");
            assert!(!error.value.to_string().contains("Private draft"));
            status
        });
        let start = Instant::now();
        while !client.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(8), "IPC timed out");
            app.run_until_parked();
            thread::sleep(Duration::from_millis(5));
        }
        let status = client.join().unwrap();
        window
            .update(&mut app, |b, w, cx| {
                assert!(b.items.is_empty());
                b.page = Page::Inbox;
                b.sync_capture(today_date(), w, cx);
                assert_eq!(b.capture.read(cx).value().as_ref(), "Private draft");
                b.capture.update(cx, |f, cx| f.set_value("", w, cx));
                assert_eq!(b.draft_count(cx), 0);
            })
            .unwrap();
        let path = dir.path().to_owned();
        let client = thread::spawn(move || {
            let request = serde_json::json!({
                "api_version": 1, "request_id":status["request_id"], "generation":status["generation"],
                "operations":[{"op":"create_task", "title":"From CLI"}]
            });
            for expected in [false, true] {
                let result = remote(
                    &path,
                    Request::Mutation(
                        Mode::Apply(None),
                        serde_json::from_value(request.clone()).unwrap(),
                    ),
                )
                .unwrap();
                assert_eq!(
                    result["status"],
                    if expected {
                        "already_applied"
                    } else {
                        "applied"
                    }
                );
                assert_eq!(result["replayed"], expected);
            }
        });
        let start = Instant::now();
        while !client.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(8), "IPC timed out");
            app.run_until_parked();
            thread::sleep(Duration::from_millis(5));
        }
        client.join().unwrap();
        window
            .update(&mut app, |b, _, cx| {
                assert_eq!(b.items.len(), 1);
                assert_eq!(b.items[0].title, "From CLI");
                assert!(!b.commands.can_undo());
                assert!(b.can_quit(cx));
                assert!(b.ipc_listener.is_none());
                assert_eq!(b.begin_queued_ipc(true, cx), Err(Refusal::Busy));
                assert!(!b.busy());
            })
            .unwrap();
    }
}
