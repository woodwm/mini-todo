// Read-only calendar adapters. No provider payloads or URLs in error messages.
use crate::cloud_auth::{Account, Provider};
use crate::external::{Event, Snapshot, Source};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, Timelike};
use reqwest::blocking::Client;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::{
    io::{BufReader, Read},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use url::Url;

const GRAPH: &str = "https://graph.microsoft.com/v1.0/me/calendars";
const GOOGLE: &str = "https://www.googleapis.com/calendar/v3";
const INVALID: &str = "Unexpected calendar response. Try refreshing.";
const FAILED: &str = "Could not reach the calendar service. Try refreshing.";
const LIMIT: &str = "Calendar request too large or slow. Try fewer calendars.";

fn hash(id: &str) -> String {
    hex::encode(digest(&SHA256, id.as_bytes()))
}

fn required(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| INVALID.into())
}

fn mailbox(provider: Provider, rows: &[Value]) -> Result<(String, String), String> {
    let (prefix, primary) = match provider {
        Provider::Google => ("google", "primary"),
        Provider::Microsoft => ("microsoft", "isDefaultCalendar"),
    };
    let main = rows.iter().find(|r| r[primary] == true).ok_or(INVALID)?;
    let account = required(&main["id"])?;
    let key = hash(account);
    let label = match provider {
        Provider::Google => account,
        Provider::Microsoft => main["owner"]["address"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&key[..8]),
    };
    Ok((format!("{prefix}:{key}:"), label.to_owned()))
}

fn sources(provider: Provider, rows: &[Value]) -> Result<Vec<Source>, String> {
    let (prefix, label) = mailbox(provider, rows)?;
    let color = match provider {
        Provider::Google => "backgroundColor",
        Provider::Microsoft => "hexColor",
    };
    rows.iter()
        .map(|r| {
            let name = ["summaryOverride", "summary", "name"]
                .iter()
                .find_map(|k| r[*k].as_str().filter(|s| !s.is_empty()))
                .unwrap_or("Calendar");
            let color = r[color]
                .as_str()
                .map(|c| c.trim_start_matches('#'))
                .filter(|c| c.len() == 6)
                .and_then(|c| u32::from_str_radix(c, 16).ok())
                .unwrap_or(0x4783ac);
            Ok(Source {
                id: format!("{prefix}{}", hash(required(&r["id"])?)),
                name: format!("{name} · {} · {label}", provider.label()),
                color,
            })
        })
        .collect()
}

fn list_url(provider: Provider) -> Url {
    match provider {
        Provider::Google => Url::parse(&format!("{GOOGLE}/users/me/calendarList?maxResults=250&minAccessRole=reader&fields=nextPageToken,items(id,primary,summary,summaryOverride,backgroundColor)")).unwrap(),
        Provider::Microsoft => Url::parse(&format!("{GRAPH}?$select=id,name,owner,hexColor,isDefaultCalendar&$top=100")).unwrap(),
    }
}

#[derive(Clone, Copy)]
struct Range {
    first: NaiveDate,
    last: NaiveDate,
    titles: bool,
}

impl Range {
    fn events_url(self, provider: Provider, id: &str) -> Result<Url, String> {
        // Buffer the UTC window for date-only events and extreme UTC offsets.
        // Exact clipping happens after conversion to local wall time.
        let lo = format!("{}T00:00:00Z", self.first.pred_opt().ok_or(INVALID)?);
        let hi = format!(
            "{}T00:00:00Z",
            self.last
                .checked_add_days(chrono::Days::new(2))
                .ok_or(INVALID)?
        );
        let mut url = match provider {
            Provider::Google => Url::parse(&format!("{GOOGLE}/calendars")).unwrap(),
            Provider::Microsoft => Url::parse(GRAPH).unwrap(),
        };
        match provider {
            Provider::Google => {
                url.path_segments_mut().unwrap().extend([id, "events"]);
                let title = if self.titles { ",summary" } else { "" };
                let fields = format!(
                    "nextPageToken,items(id,start,end,status,transparency,attendees(self,responseStatus){title})"
                );
                url.query_pairs_mut().extend_pairs([
                    ("singleEvents", "true"),
                    ("timeMin", &lo),
                    ("timeMax", &hi),
                    ("timeZone", "UTC"),
                    ("maxResults", "1000"),
                    ("maxAttendees", "1"),
                    ("fields", &fields),
                ]);
            }
            Provider::Microsoft => {
                url.path_segments_mut()
                    .unwrap()
                    .extend([id, "calendarView"]);
                let title = if self.titles { ",subject" } else { "" };
                url.query_pairs_mut().extend_pairs([
                    ("startDateTime", lo.as_str()),
                    ("endDateTime", hi.as_str()),
                    ("$top", "500"),
                    (
                        "$select",
                        &format!("id,start,end,isAllDay,isCancelled,showAs,responseStatus{title}"),
                    ),
                ]);
            }
        }
        Ok(url)
    }
}

fn next_page(provider: Provider, base: &Url, page: &Value) -> Result<Option<Url>, String> {
    match provider {
        Provider::Google => {
            let Some(token) = page.get("nextPageToken") else {
                return Ok(None);
            };
            let mut next = base.clone();
            next.query_pairs_mut()
                .append_pair("pageToken", required(token)?);
            Ok(Some(next))
        }
        Provider::Microsoft => {
            let Some(link) = page.get("@odata.nextLink") else {
                return Ok(None);
            };
            let next = Url::parse(required(link)?).map_err(|_| INVALID)?;
            // Never send a bearer token to an origin supplied by a response.
            if next.origin() != base.origin()
                || !next.username().is_empty()
                || next.password().is_some()
            {
                return Err(INVALID.into());
            }
            Ok(Some(next))
        }
    }
}

struct Reader<'a> {
    account: &'a Account,
    client: Client,
    deadline: Instant,
    cancelled: &'a AtomicBool,
}
impl<'a> Reader<'a> {
    fn new(account: &'a Account, cancelled: &'a AtomicBool) -> Result<Self, String> {
        Ok(Self {
            cancelled,
            account,
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .https_only(true)
                .build()
                .map_err(|_| FAILED)?,
            deadline: Instant::now() + Duration::from_secs(45),
        })
    }

    fn pages(&self, base: Url) -> Result<Vec<Value>, String> {
        let provider = self.account.provider;
        let field = match provider {
            Provider::Google => "items",
            Provider::Microsoft => "value",
        };
        let mut url = base.clone();
        let mut rows = Vec::new();
        for _ in 0..100 {
            if self.cancelled.load(Ordering::Acquire) {
                return Err("Calendar read cancelled.".into());
            }
            let token = self.account.token()?;
            let remaining = self
                .deadline
                .checked_duration_since(Instant::now())
                .ok_or(LIMIT)?;
            let response = self
                .client
                .get(url)
                .bearer_auth(token)
                .timeout(remaining.min(Duration::from_secs(15)))
                .send()
                .map_err(|_| FAILED)?;
            if !response.status().is_success() {
                return Err(match response.status().as_u16() {
                    401 => "Sign in again to refresh calendar access.",
                    403 => {
                        "Calendar access denied. Check permissions or contact your administrator."
                    }
                    429 => "Calendar rate limit reached. Try again later.",
                    _ => FAILED,
                }
                .into());
            }
            let mut page: Value =
                serde_json::from_reader(BufReader::new(response.take(8 * 1024 * 1024)))
                    .map_err(|_| INVALID)?;
            rows.append(
                page.get_mut(field)
                    .and_then(Value::as_array_mut)
                    .ok_or(INVALID)?,
            );
            if rows.len() > 25_000 {
                return Err(LIMIT.into());
            }
            match next_page(provider, &base, &page)? {
                Some(next) => url = next,
                None => return Ok(rows),
            }
        }
        Err(LIMIT.into())
    }
}

#[derive(Clone)]
pub struct Connection {
    pub account: Account,
    pub prefix: String,
    pub label: String,
}

// Discover the account before adding it. A second login to the same mailbox
// replaces the previous grant without duplicating calendars or requests.
pub fn identify(account: Account, cancelled: &AtomicBool) -> Result<Connection, String> {
    let rows = Reader::new(&account, cancelled)?.pages(list_url(account.provider))?;
    let (prefix, label) = mailbox(account.provider, &rows)?;
    Ok(Connection {
        account,
        prefix,
        label,
    })
}

pub fn read(
    account: &Account,
    first: NaiveDate,
    last: NaiveDate,
    selected: &[String],
    titles: bool,
    cancelled: &AtomicBool,
) -> Result<Snapshot, String> {
    let reader = Reader::new(account, cancelled)?;
    let provider = account.provider;
    let range = Range {
        first,
        last,
        titles,
    };
    let rows = reader.pages(list_url(provider))?;
    let sources = sources(provider, &rows)?;
    let mut events = Vec::new();
    for (row, source) in rows.iter().zip(&sources) {
        if selected.contains(&source.id) {
            let url = range.events_url(provider, required(&row["id"])?)?;
            for item in reader.pages(url)? {
                range.append(&source.id, &item, &mut events)?;
            }
        }
    }
    Ok(Snapshot { sources, events })
}

fn instant(v: &Value) -> Result<DateTime<Local>, String> {
    let s = required(&v["dateTime"])?;
    if let Ok(time) = DateTime::parse_from_rfc3339(s) {
        return Ok(time.with_timezone(&Local));
    }
    // Graph without a Prefer header returns UTC without an offset.
    if v["timeZone"] != "UTC" {
        return Err(INVALID.into());
    }
    let time: NaiveDateTime = s.parse().map_err(|_| INVALID)?;
    Ok(time.and_utc().with_timezone(&Local))
}

fn date(v: &Value) -> Result<NaiveDate, String> {
    required(v.get("date").unwrap_or(&v["dateTime"]))?
        .get(..10)
        .ok_or(INVALID)?
        .parse()
        .map_err(|_| INVALID.into())
}

fn minute(t: DateTime<Local>) -> u16 {
    (t.num_seconds_from_midnight() / 60) as u16
}

impl Range {
    fn append(self, source: &str, v: &Value, out: &mut Vec<Event>) -> Result<(), String> {
        let response = v["attendees"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["self"] == true))
            .map(|r| &r["responseStatus"])
            .unwrap_or(&v["responseStatus"]["response"]);
        if v["status"] == "cancelled" || v["isCancelled"] == true || response == "declined" {
            return Ok(());
        }
        let free = v["transparency"] == "transparent" || v["showAs"] == "free";
        let tentative = v["status"] == "tentative"
            || v["showAs"] == "tentative"
            || response == "tentative"
            || response == "tentativelyAccepted";
        let all_day = v["isAllDay"] == true || v["start"]["date"].is_string();
        let mut times = None;
        let (start_date, end_date) = if all_day {
            (date(&v["start"])?, date(&v["end"])?)
        } else {
            let a = instant(&v["start"])?;
            let b = instant(&v["end"])?;
            if b <= a {
                return Ok(());
            }
            times = Some((a, b));
            (a.date_naive(), b.date_naive())
        };
        let title = if self.titles {
            v.get("summary")
                .unwrap_or(&v["subject"])
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(256).collect::<String>())
        } else {
            None
        };
        let key = hash(required(&v["id"])?);
        for day in start_date
            .max(self.first)
            .iter_days()
            .take_while(|d| *d <= self.last.min(end_date))
        {
            let (start, end, mut time) = if let Some((a, b)) = times {
                if day == end_date && b.time() == chrono::NaiveTime::MIN {
                    break;
                }
                let start = if day > start_date { 0 } else { minute(a) };
                let end = if day < end_date { 1440 } else { minute(b) };
                // A repeated local hour can run backwards on the wall-clock grid.
                let end = if end <= start {
                    (start + (b - a).num_minutes().clamp(1, 1440) as u16).min(1440)
                } else {
                    end
                };
                let fmt = if a.offset() != b.offset() {
                    "%d %b %H:%M %z"
                } else if start_date != end_date {
                    "%d %b %H:%M"
                } else {
                    "%H:%M"
                };
                (start, end, format!("{} – {}", a.format(fmt), b.format(fmt)))
            } else {
                if day == end_date {
                    break;
                }
                (0, 1440, "All day".to_owned())
            };
            if free {
                time.push_str(" · Free")
            } else if tentative {
                time.push_str(" · Tentative")
            }
            out.push(Event {
                id: format!("{source}:{key}:{day}"),
                source: source.into(),
                day,
                start,
                end,
                all_day,
                busy: !free
                    && !tentative
                    && v["showAs"] != "unknown"
                    && v["showAs"] != "workingElsewhere",
                time,
                title: title.clone(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn window() -> Range {
        Range {
            first: "2028-02-28".parse().unwrap(),
            last: "2028-03-01".parse().unwrap(),
            titles: false,
        }
    }

    #[test]
    fn shared_calendars_have_opaque_account_specific_ids() {
        let make = |id: &str| {
            sources(
                Provider::Google,
                &[
                    json!({"id":id,"primary":true}),
                    json!({"id":"shared","summary":"Project","backgroundColor":"#ffaabb"}),
                ],
            )
            .unwrap()
            .remove(1)
        };
        let a = make("user1@example.org");
        assert!(a.name.contains("user1@example.org"));
        assert_eq!(a.color, 0xffaabb);
        assert!(a.id.starts_with("google:"));
        assert!(!a.id.contains("user1") && !a.id.contains("shared"));
        assert_eq!(a.id, make("user1@example.org").id);
        assert_ne!(a.id, make("user2@example.org").id);
        let graph = sources(
            Provider::Microsoft,
            &[json!({
                "id":"xyz","isDefaultCalendar":true,"name":"Calendar","hexColor":"112233",
                "owner":{"address":"test@example.org"}
            })],
        )
        .unwrap();
        assert!(graph[0].name.contains("test@example.org"));
        assert_eq!(graph[0].color, 0x112233);
    }

    #[test]
    fn urls_limit_fields_and_keep_pagination_same_origin() {
        for (provider, title) in [
            (Provider::Google, "summary"),
            (Provider::Microsoft, "subject"),
        ] {
            let mut range = window();
            let url = range.events_url(provider, "a/b?foo").unwrap();
            assert!(url.path().contains("a%2Fb%3Ffoo"));
            assert!(!url.as_str().contains(title));
            range.titles = true;
            assert!(
                range
                    .events_url(provider, "a")
                    .unwrap()
                    .as_str()
                    .contains(title)
            );
        }
        let base = list_url(Provider::Google);
        let next = next_page(Provider::Google, &base, &json!({"nextPageToken":"a&b"}))
            .unwrap()
            .unwrap();
        assert_eq!(next.query_pairs().last().unwrap().1, "a&b");
        let base = list_url(Provider::Microsoft);
        for link in [
            "http://graph.microsoft.com/",
            "https://graph.microsoft.com.example.org/",
        ] {
            assert!(
                next_page(Provider::Microsoft, &base, &json!({"@odata.nextLink":link})).is_err()
            );
        }
        assert_eq!(
            next_page(
                Provider::Microsoft,
                &base,
                &json!({"@odata.nextLink":base.as_str()})
            )
            .unwrap()
            .unwrap(),
            base
        );
    }

    #[test]
    fn date_only_events_clip_exclusive_end_and_skip_declined() {
        let mut out = vec![];
        let mut v = json!({"id":"g","start":{"date":"2028-02-20"},"end":{"date":"2028-03-01"},"summary":"Private"});
        window().append("src", &v, &mut out).unwrap();
        assert_eq!(out.len(), 2);
        assert_ne!(out[0].id, out[1].id);
        assert!(out.iter().all(|e| e.all_day && e.busy && e.title.is_none()));
        v["attendees"] = json!([{"self":true,"responseStatus":"declined"}]);
        window().append("src", &v, &mut out).unwrap();
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn all_day_out_of_office_is_busy_but_free_and_tentative_are_not() {
        let mut out = vec![];
        for show_as in ["oof", "free", "tentative"] {
            let item = json!({
                "id":show_as, "isAllDay":true, "showAs":show_as,
                "start":{"dateTime":"2028-02-28T00:00:00"},
                "end":{"dateTime":"2028-02-29T00:00:00"}
            });
            window().append("src", &item, &mut out).unwrap();
        }
        assert_eq!(out.len(), 3);
        assert!(out[0].busy && !out[1].busy && !out[2].busy);
    }

    #[test]
    fn graph_utc_and_google_offsets_agree_across_midnight() {
        let a = Local.with_ymd_and_hms(2028, 2, 28, 23, 30, 0).unwrap();
        let b = Local.with_ymd_and_hms(2028, 2, 29, 1, 0, 0).unwrap();
        let graph = |d: DateTime<Local>| json!({"dateTime":d.naive_utc().format("%Y-%m-%dT%H:%M:%S.0000000").to_string(),"timeZone":"UTC"});
        let mut out = vec![];
        for item in [
            json!({"id":"1","start":graph(a),"end":graph(b),"showAs":"free","subject":"Flight"}),
            json!({"id":"2","start":{"dateTime":a.to_rfc3339()},"end":{"dateTime":b.to_rfc3339()},"transparency":"transparent","summary":"Flight"}),
        ] {
            out.clear();
            Range {
                titles: true,
                ..window()
            }
            .append("source", &item, &mut out)
            .unwrap();
            assert_eq!(out.len(), 2);
            assert_eq!((out[0].start, out[0].end), (1410, 1440));
            assert_eq!((out[1].start, out[1].end), (0, 60));
            assert!(
                out.iter()
                    .all(|e| !e.busy && e.title.as_deref() == Some("Flight"))
            );
        }
    }
}
