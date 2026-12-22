//! UI-thread bridge. UserNotifications completion blocks never access GPUI or SQLite.
use bearing_core::reminders::Alert;
use serde_json::json;
use std::ffi::{CStr, CString, c_char};

unsafe extern "C" {
    fn hz_notifications_install();
    fn hz_notifications_request();
    fn hz_notifications_refresh();
    fn hz_notifications_status() -> i32;
    fn hz_notifications_sync(json: *const c_char, sound: bool);
    fn hz_notifications_retain(json: *const c_char);
    fn hz_notifications_test(sound: bool);
    fn hz_notifications_sound();
    fn hz_notifications_poll() -> *mut c_char;
    fn hz_notifications_free(ptr: *mut c_char);
}

pub fn install() {
    if !cfg!(test) {
        unsafe { hz_notifications_install() }
    }
}

pub fn request() {
    unsafe { hz_notifications_request() }
}

pub fn refresh() {
    unsafe { hz_notifications_refresh() }
}

pub fn status() -> &'static str {
    match unsafe { hz_notifications_status() } {
        1 => "Checking",
        2 => "Not requested",
        3 => "Denied",
        4 => "Allowed",
        _ => "Unavailable",
    }
}

pub fn test(sound: bool) {
    unsafe { hz_notifications_test(sound) }
}

pub fn play_sound() {
    unsafe { hz_notifications_sound() }
}

pub fn sync(alerts: &[Alert], sound: bool) {
    // Leave headroom for tests. The caller sorts by fire date and refills the queue.
    let entries: Vec<_> = alerts
        .iter()
        .take(60)
        .map(|alert| {
            json!({
                "key":alert.key,"task":alert.id,"at":alert.at,
                "title":alert.title,"body":alert.body
            })
        })
        .collect();
    if let Ok(json) = CString::new(json!(entries).to_string()) {
        unsafe { hz_notifications_sync(json.as_ptr(), sound) }
    }
}

pub fn retain_tasks(ids: &[i64]) {
    if let Ok(json) = CString::new(json!(ids).to_string()) {
        unsafe { hz_notifications_retain(json.as_ptr()) }
    }
}

pub fn poll() -> Option<(String, String)> {
    let ptr = unsafe { hz_notifications_poll() };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Native code returns an owned, NUL-terminated copy on success.
    let event = unsafe { serde_json::from_slice(CStr::from_ptr(ptr).to_bytes()) }.ok();
    unsafe { hz_notifications_free(ptr) };
    event
}
