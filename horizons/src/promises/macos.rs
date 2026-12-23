//! AppKit supplies a promise before a path exists.
use super::{Events, Message, listen, submit};
use crate::{board::Board, email};
use async_channel::Sender;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::{CStr, CString, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

struct Transfer {
    sender: Sender<Message>,
    dir: tempfile::TempDir,
    _path: CString,
}

unsafe extern "C" {
    fn hz_install(view: *mut c_void, events: *mut c_void);
}

pub fn install(window: &mut Window, cx: &mut App, board: WeakEntity<Board>) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let tx = listen(window, cx, board);
    // The NSView retains the event sender until its dealloc. Window setup runs on the main thread.
    unsafe { hz_install(handle.ns_view.as_ptr(), Box::into_raw(Box::new(tx)).cast()) };
}

fn position(x: f64, y: f64) -> Point<Pixels> {
    point(px(x as f32), px(y as f32))
}

// All event pointers are owned by HZPromiseView and borrowed during its callbacks.
#[unsafe(no_mangle)]
extern "C" fn hz_drag(events: &Events, kind: i32, x: f64, y: f64) {
    let position = position(x, y);
    let event = match kind {
        0 => FileDropEvent::Entered {
            position,
            paths: ExternalPaths(Default::default()),
        },
        1 => FileDropEvent::Pending { position },
        _ => FileDropEvent::Exited,
    };
    let _ = events.try_send((event, None));
}

#[unsafe(no_mangle)]
extern "C" fn hz_release_events(events: *mut Events) {
    unsafe { drop(Box::from_raw(events)) };
}

#[unsafe(no_mangle)]
extern "C" fn hz_submit(
    events: &Events,
    x: f64,
    y: f64,
    path: &mut *const c_char,
) -> *mut Transfer {
    let Some(sender) = submit(events, position(x, y)) else {
        return std::ptr::null_mut();
    };
    let Ok(dir) = tempfile::tempdir() else {
        return std::ptr::null_mut();
    };
    let Ok(name) = CString::new(dir.path().as_os_str().as_bytes()) else {
        return std::ptr::null_mut();
    };
    *path = name.as_ptr();
    Box::into_raw(Box::new(Transfer {
        dir,
        sender,
        _path: name,
    }))
}

// HZTransfer is captured by the reader block for the lifetime of all its callbacks.
// Read inside the block while AppKit is coordinating access to the promised file.
#[unsafe(no_mangle)]
extern "C" fn hz_deliver(transfer: &Transfer, path: *const c_char) {
    if path.is_null() {
        return;
    }
    let path = Path::new(OsStr::from_bytes(
        unsafe { CStr::from_ptr(path) }.to_bytes(),
    ));
    if let Ok(dir) = transfer.dir.path().canonicalize()
        && path.parent().and_then(|p| p.canonicalize().ok()).as_ref() == Some(&dir)
    {
        let _ = transfer.sender.try_send(email::read(path));
    }
}

/// Takes over a transfer whose app does not say when the file is ready.
#[unsafe(no_mangle)]
extern "C" fn hz_await(transfer: *mut Transfer) {
    let transfer = unsafe { Box::from_raw(transfer) };
    // If no thread starts, the transfer is dropped and the board reports the failure.
    let _ = thread::Builder::new()
        .name("email drop".into())
        .spawn(move || {
            let dir = transfer.dir.path();
            if let Some(path) = finished_file(dir, &transfer.sender, Duration::from_secs(1)) {
                let _ = transfer.sender.try_send(email::read(&path));
            }
        });
}

/// Waits for a file that has content and has not grown for `quiet`. Thunderbird
/// creates it empty, then fills it. The board closes the channel when it gives up.
/// Any file counts, so that an attachment is refused at once.
fn finished_file(dir: &Path, sender: &Sender<Message>, quiet: Duration) -> Option<PathBuf> {
    let mut last = (0, Instant::now());
    while !sender.is_closed() {
        let file = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .find(|entry| !entry.file_name().as_bytes().starts_with(b"."));
        let size = file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
        if size != last.0 {
            last = (size, Instant::now());
        } else if size > 0 && last.1.elapsed() >= quiet {
            return file.map(|f| f.path());
        }
        thread::sleep(Duration::from_millis(50));
    }
    None
}

#[unsafe(no_mangle)]
extern "C" fn hz_release_transfer(transfer: *mut Transfer) {
    unsafe { drop(Box::from_raw(transfer)) };
}

#[cfg(test)]
#[core::prelude::v1::test]
fn promised_file_is_read_before_temporary_folder_is_removed() {
    let (sender, events) = async_channel::unbounded();
    let mut name = std::ptr::null();
    let handle = hz_submit(&sender, 20., 30., &mut name);
    assert!(!handle.is_null());
    let dir = Path::new(OsStr::from_bytes(
        unsafe { CStr::from_ptr(name) }.to_bytes(),
    ))
    .to_owned();
    let file = dir.join("sample.eml");
    std::fs::write(&file, "Subject: A promised message\r\n\r\nExample").unwrap();
    let path = CString::new(file.as_os_str().as_bytes()).unwrap();
    hz_deliver(unsafe { &*handle }, path.as_ptr());
    hz_release_transfer(handle);
    assert!(!dir.exists());
    let (event, receiver) = events.try_recv().unwrap();
    assert!(matches!(event, FileDropEvent::Submit { .. }));
    assert_eq!(
        receiver.unwrap().try_recv().unwrap().unwrap().title,
        "A promised message"
    );
}

#[cfg(all(test, feature = "preview"))]
#[core::prelude::v1::test]
fn async_promise_reaches_drop_target() {
    let root = tempfile::tempdir().unwrap();
    let db = bearing_core::Workspace::open(root.path(), false, chrono::Local::now().date_naive())
        .unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let window = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    let (events, x, y) = app
        .update_window(window.into(), |root, w, cx| {
            w.draw(cx).clear(cx);
            let events = listen(w, cx, root.downcast::<Board>().unwrap().downgrade());
            let size = w.viewport_size();
            (
                events,
                f32::from(size.width) * 0.5,
                f32::from(size.height) * 0.75,
            )
        })
        .unwrap();
    hz_drag(&events, 0, x.into(), y.into());
    let mut path = std::ptr::null();
    let transfer = hz_submit(&events, x.into(), y.into(), &mut path);
    assert!(!transfer.is_null());
    app.run_until_parked();
    let file = unsafe { &*transfer }.dir.path().join("outlook.eml");
    std::fs::write(&file, b"Subject: Dragged message\r\n\r\nMessage body").unwrap();
    let name = CString::new(file.as_os_str().as_bytes()).unwrap();
    hz_deliver(unsafe { &*transfer }, name.as_ptr());
    hz_release_transfer(transfer);
    app.run_until_parked();
    let items = db.load().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Dragged message");
    assert_eq!(items[0].notes, "Message body");
}

#[cfg(test)]
#[core::prelude::v1::test]
fn late_file_is_read_once_it_stops_growing() {
    let (events, received) = async_channel::unbounded();
    let mut name = std::ptr::null();
    let transfer = hz_submit(&events, 20., 30., &mut name);
    let dir = unsafe { &*transfer }.dir.path().to_owned();
    hz_await(transfer);
    let file = dir.join("Hello.eml");
    std::fs::write(&file, "").unwrap();
    thread::sleep(Duration::from_millis(150));
    std::fs::write(&file, "Subject: Late\r\n\r\nFirst").unwrap();
    thread::sleep(Duration::from_millis(150));
    std::fs::write(&file, "Subject: Late\r\n\r\nFirst and last").unwrap();
    let (_, delivery) = received.try_recv().unwrap();
    let mail = delivery.unwrap().recv_blocking().unwrap().unwrap();
    assert_eq!(mail.title, "Late");
    assert_eq!(mail.notes, "First and last");
}

#[cfg(test)]
#[core::prelude::v1::test]
fn an_attachment_does_not_wait_for_an_email() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.pdf");
    std::fs::write(&path, "%PDF").unwrap();
    let (sender, _delivery) = async_channel::bounded(1);
    let found = finished_file(dir.path(), &sender, Duration::ZERO).unwrap();
    assert_eq!(found, path);
    assert!(email::read(&found).is_err());
}

#[cfg(test)]
#[core::prelude::v1::test]
fn waiting_ends_when_the_board_gives_up() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Empty.eml"), "").unwrap();
    let (sender, delivery) = async_channel::bounded(1);
    let closer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        delivery.close();
    });
    assert!(finished_file(dir.path(), &sender, Duration::ZERO).is_none());
    closer.join().unwrap();
}
