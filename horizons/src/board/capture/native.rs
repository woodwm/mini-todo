//! The native macOS panel in `capture.m` can open over other apps.
use super::*;
use std::ffi::{CStr, CString, c_char};
use std::sync::OnceLock;

pub(in crate::board) const SHORTCUTS: [&str; 3] = ["⌥Space", "⌃⌥Space", "Off"];

thread_local! {
    static ACTIVE: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

pub(in crate::board) fn active_choice() -> Option<usize> {
    usize::try_from(ACTIVE.get()).ok()
}

pub(in crate::board) fn shortcut_label() -> &'static str {
    active_choice()
        .and_then(|choice| SHORTCUTS.get(choice))
        .copied()
        .unwrap_or("Unavailable")
}

pub(in crate::board) fn hint() -> String {
    if active_choice().is_none() {
        "Shortcut unavailable. Choose another combination or try again."
    } else {
        "Open Quick Capture from any app while Bearing is running."
    }
    .into()
}

pub(in crate::board) fn set_shortcut(choice: usize, _: &mut App) {
    register(choice as i32);
}

fn register(choice: i32) {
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
    EVENTS.set(tx).expect("one Bearing window");
    register(-1);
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
                            for project in board.capture_boards() {
                                if let Ok(name) = CString::new(project.name.as_str()) {
                                    hz_capture_board(project.id, name.as_ptr());
                                }
                            }
                            hz_capture_show();
                        }
                    }
                    Event::Save(title, project) => {
                        let done: Finish = Box::new(|error, _| finish(error));
                        if let Err(error) = board.quick_capture(title, project, done, cx) {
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
