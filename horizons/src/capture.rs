//! The native panel can open over other apps. Keep its draft separate from the
//! board's inline fields, popovers and full-window document.
use super::*;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

actions!(horizons, [QuickCapture]);

pub(super) const SHORTCUTS: [&str; 3] = ["⌥Space", "⌃⌥Space", "Off"];

thread_local! {
    static ACTIVE: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

pub(super) fn shortcut_label() -> &'static str {
    SHORTCUTS
        .get(ACTIVE.get() as usize)
        .copied()
        .unwrap_or("Unavailable")
}

pub(super) fn set_shortcut(choice: i32) {
    // AppKit registration runs on the main thread and retains the old
    // shortcut if another app owns the requested combination.
    ACTIVE.set(unsafe { hz_shortcut(choice) });
}

enum Event {
    Open,
    Save(String, Option<i64>),
}

static EVENTS: OnceLock<async_channel::Sender<Event>> = OnceLock::new();

unsafe extern "C" {
    fn hz_shortcut(choice: i32) -> i32;
    fn hz_capture_begin(demo: bool);
    fn hz_capture_stop();
    fn hz_capture_board(id: i64, name: *const c_char);
    fn hz_capture_show();
    fn hz_capture_finish(error: *const c_char);
}

#[unsafe(no_mangle)]
extern "C" fn hz_request_capture() {
    if let Some(events) = EVENTS.get() {
        let _ = events.try_send(Event::Open);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn hz_capture_save(title: *const c_char, board: i64) {
    // AppKit owns this UTF-8 buffer for the duration of the callback.
    let title = unsafe { CStr::from_ptr(title) }
        .to_string_lossy()
        .trim()
        .to_owned();
    if let Some(events) = EVENTS.get() {
        let _ = events.try_send(Event::Save(title, (board != 0).then_some(board)));
    }
}

pub(crate) fn install(cx: &mut App, board: WeakEntity<Board>) {
    let (tx, rx) = async_channel::unbounded();
    EVENTS.set(tx).expect("one Horizons window");
    set_shortcut(-1);
    cx.on_app_quit(|_| {
        if let Some(events) = EVENTS.get() {
            events.close();
        }
        // GPUI invokes the observer on the app thread before awaiting the future.
        unsafe { hz_capture_stop() };
        std::future::ready(())
    })
    .detach();
    cx.on_action(|_: &QuickCapture, _| hz_request_capture());
    cx.spawn(async move |cx| {
        while let Ok(event) = rx.recv().await {
            if rx.is_closed() {
                break;
            }
            if board
                .update(cx, |board, cx| match event {
                    Event::Open if board.operations.recovery().is_some() => {}
                    Event::Open => {
                        // AppKit copies each name before returning.
                        unsafe {
                            hz_capture_begin(board.demo);
                            for project in board
                                .projects
                                .iter()
                                .filter(|p| !p.archived && p.template.is_none())
                            {
                                if let Ok(name) = CString::new(project.name.as_str()) {
                                    hz_capture_board(project.id, name.as_ptr());
                                }
                            }
                            hz_capture_show();
                        }
                    }
                    Event::Save(title, project) => {
                        if let Err(error) = board.quick_capture(title, project, cx) {
                            finish(Some(error));
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

fn finish(error: Option<&str>) {
    let message = error.map(|s| CString::new(s).unwrap_or_default());
    // The panel copies the error before dispatching its UI update.
    unsafe { hz_capture_finish(message.as_ref().map_or(std::ptr::null(), |s| s.as_ptr())) };
}

impl Board {
    fn quick_capture(
        &mut self,
        title: String,
        project: Option<i64>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let title = crate::application::document::task_title(&title)?.to_owned();
        if self.busy() {
            return Err("Horizons is saving. Try again in a moment.");
        }
        if let Some(id) = project
            && !self
                .projects
                .iter()
                .any(|p| p.id == id && !p.archived && p.template.is_none())
        {
            return Err("That board is unavailable. Choose another board.");
        }
        if !self.flush_before(cx, |_, _, _| {}) {
            return Err("Finish editing the current task in Horizons first.");
        }
        let change = Change::Create {
            title,
            place: Placement::new(Horizon::Inbox, today_date()),
            parent: None,
            schedule: Schedule::default(),
            project: project.map(|id| {
                Assignment {
                    project: ProjectId(id),
                    column: None,
                }
                .target()
            }),
        };
        self.submit(change, Some(finish), cx);
        Ok(())
    }
}

#[cfg(all(test, feature = "preview"))]
#[::core::prelude::v1::test]
fn capture_preserves_drafts_and_can_be_undone() {
    let mut app = TestAppContext::single();
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let saved = db
        .commit(Change::Project(42, Some("Writing".into())))
        .unwrap();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], saved.projects, false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.capture.update(cx, |f, cx| f.set_value("Draft", w, cx));
        b.search(None, point(px(50.), px(50.)), w, cx);
        for invalid in ["", "　 ", "a\0b"] {
            assert!(b.quick_capture(invalid.into(), None, cx).is_err());
        }
        assert!(b.quick_capture("Task".into(), Some(88), cx).is_err());
        b.quick_capture("　Report 日本語　".into(), Some(42), cx)
            .unwrap();
        assert!(b.quick_capture("Duplicate".into(), None, cx).is_err());
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(matches!(b.editors.panel, Some(Panel::Search(..))));
        assert_eq!(b.capture.read(cx).value().as_ref(), "Draft");
        assert_eq!(b.items.len(), 1);
        assert_eq!(b.items[0].title, "Report 日本語");
        assert_eq!(b.items[0].project, Some(42));
        assert_eq!(b.items[0].column, Some(b.projects[0].columns[0].id));
        assert_eq!(b.items[0].lane, Horizon::Inbox);
        assert_eq!(b.items[0].period, None);
        b.editors.panel = None;
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    assert!(db.load().unwrap().is_empty());
}
