//! Opt-in macOS availability reader. No task or persistence handles cross this boundary.
use crate::external::{Event, Snapshot, Source};
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;

unsafe extern "C" {
    fn hz_calendar_authorized() -> bool;
    fn hz_calendar_zone_revision() -> u64;
    fn hz_calendar_revision() -> u64;
    fn hz_calendar_stop();
    fn hz_calendar_read(
        year: i32,
        month: i32,
        day: i32,
        days: i32,
        titles: bool,
        selected: *const c_char,
        request: bool,
        revision: u64,
    ) -> *mut c_char;
    fn hz_calendar_free(data: *mut c_char);
}

pub(crate) fn authorized() -> bool {
    unsafe { hz_calendar_authorized() }
}

// Poll from the UI thread only while visibility is enabled.
pub(crate) fn revision() -> u64 {
    unsafe { hz_calendar_revision() }
}

pub(crate) fn zone_revision() -> u64 {
    unsafe { hz_calendar_zone_revision() }
}

pub(crate) fn stop() {
    unsafe { hz_calendar_stop() }
}

const UNAVAILABLE: &str = "Calendar data unavailable. Try refreshing.";

pub(crate) fn read(
    day: NaiveDate,
    last: NaiveDate,
    titles: bool,
    selected: &[String],
    request: bool,
    revision: u64,
) -> Result<Snapshot, String> {
    static WORKER: Mutex<()> = Mutex::new(());
    let _guard = WORKER
        .try_lock()
        .map_err(|_| "Calendar read in progress. Retry shortly.")?;
    let ids = CString::new(serde_json::to_vec(selected).map_err(|_| UNAVAILABLE)?)
        .map_err(|_| UNAVAILABLE)?;
    // SAFETY: ids lives through the synchronous call. The native buffer is a
    // NUL-terminated copy, not a pointer into the autorelease pool.
    let raw = unsafe {
        hz_calendar_read(
            day.year(),
            day.month() as i32,
            day.day() as i32,
            (last - day).num_days() as i32 + 1,
            titles,
            ids.as_ptr(),
            request,
            revision,
        )
    };
    if raw.is_null() {
        return Err(UNAVAILABLE.into());
    }
    let bytes = unsafe { CStr::from_ptr(raw).to_bytes().to_owned() };
    unsafe { hz_calendar_free(raw) };
    match bytes.as_slice() {
        b"cancelled" => Err("Calendar read cancelled.".into()),
        b"bundle"=>Err("Open the calendar-enabled Bearing.app to connect.".into()),
        b"permission" => Err(
            "Allow full calendar access for Bearing in System Settings → Privacy & Security → Calendars.".into()
        ),
        b"unsupported"=>Err("Connecting calendars requires macOS 14 or later.".into()),
        _=>decode(&bytes,day).ok_or_else(||UNAVAILABLE.into()),
    }
}

fn decode(data: &[u8], first: NaiveDate) -> Option<Snapshot> {
    let payload: Value = serde_json::from_slice(data).ok()?;
    let mut sources = Vec::new();
    for s in payload["sources"].as_array()? {
        sources.push(Source {
            id: s["id"].as_str()?.into(),
            name: s["name"].as_str()?.into(),
            color: s["color"].as_u64()?.try_into().ok()?,
        });
    }
    let mut events = Vec::new();
    for e in payload["events"].as_array()? {
        let start = e["start"].as_u64()?;
        let end = e["end"].as_u64()?;
        if end > 1440 || start >= end {
            return None;
        }
        events.push(Event {
            day: first.checked_add_days(chrono::Days::new(e["offset"].as_u64()?))?,
            title: e["title"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            id: e["id"].as_str()?.into(),
            source: e["source"].as_str()?.into(),
            start: start as u16,
            end: end as u16,
            all_day: e["all_day"].as_bool()?,
            busy: e["busy"].as_bool()?,
            time: e["time"].as_str()?.into(),
        });
    }
    Some(Snapshot { sources, events })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_worker_stops_before_bundle_or_permission_checks() {
        let day = "2028-02-29".parse().unwrap();
        assert_eq!(
            read(day, day, false, &[], false, u64::MAX).err().as_deref(),
            Some("Calendar read cancelled.")
        );
    }

    #[test]
    fn decode_calendar_rejects_bad_snapshot() {
        let mut sample = serde_json::json!({"sources":[{"id":"c","name":"Sample","color":123}],"events":[{"offset":0,"id":"e","source":"c","start":60,"end":1440,"time":"1am – midnight","all_day":false,"busy":true}]});
        let data = decode(sample.to_string().as_bytes(), NaiveDate::default()).unwrap();
        assert_eq!(data.events[0].end, 1440);
        sample["events"][0]["end"] = 60.into();
        assert!(decode(sample.to_string().as_bytes(), NaiveDate::default()).is_none());
    }
}
