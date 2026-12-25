use super::*;
#[cfg(all(target_os = "macos", feature = "eventkit"))]
use crate::eventkit;
use crate::{
    cloud_auth::{self, Provider},
    cloud_calendar, external,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

pub(super) fn supported_page(page: Page) -> bool {
    matches!(
        page,
        Page::Day | Page::Week | Page::Month | Page::CalendarGrid | Page::Settings
    )
}

fn period(page: Page, day: NaiveDate) -> (NaiveDate, NaiveDate) {
    match page {
        Page::Week => {
            let start = Horizon::Week.start(day).unwrap();
            (start, start + Duration::days(6))
        }
        Page::Month | Page::CalendarGrid => {
            let weeks = calendar::weeks(day);
            (weeks[0], *weeks.last().unwrap() + Duration::days(6))
        }
        _ => (day, day),
    }
}

fn cloud_id(id: &str) -> bool {
    id.starts_with("google:") || id.starts_with("microsoft:")
}

#[derive(Default)]
struct Response {
    data: external::Snapshot,
    errors: Vec<String>,
    apple_authorized: bool,
}
impl Response {
    fn merge(&mut self, provider: &str, result: Result<external::Snapshot, String>) {
        match result {
            Ok(snapshot) => {
                self.data.sources.extend(snapshot.sources);
                self.data.events.extend(snapshot.events);
            }
            Err(message) => self.errors.push(format!("{provider} · {message}")),
        }
    }
}

#[derive(Default)]
pub(super) struct Reader {
    pub(super) refresh: bool,
    range: Option<(NaiveDate, NaiveDate)>,
    monitor: Option<Task<()>>,
    running: Option<(u64, Instant)>,
    ready: Option<(u64, Response)>,
    accounts: Vec<cloud_calendar::Connection>,
    cancelled: Arc<AtomicBool>,
    login: Option<Arc<AtomicBool>>,
    login_error: Option<String>,
    titles: bool,
    apple: bool,
    authorized: bool,
    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    revision: u64,
    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    zone_revision: u64,
}

impl Reader {
    fn cancel_login(&mut self) {
        if let Some(flag) = self.login.take() {
            flag.store(true, Ordering::Release);
        }
    }
    fn stop(&mut self) {
        self.cancel_login();
        self.cancelled.store(true, Ordering::Release);
        self.running = None;
        self.ready = None;
        self.authorized = false;
        self.monitor = None;
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if self.apple {
            eventkit::stop();
        }
    }

    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    fn sync_zone(&mut self, calendar: &mut external::Calendar, zone_revision: u64) {
        if self.zone_revision != zone_revision {
            self.zone_revision = zone_revision;
            self.ready = None;
            calendar.invalidate();
            calendar.loading = self.running.is_some();
            self.refresh = true;
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Board {
    fn save_calendar_selection(&mut self) {
        let c = &mut self.external;
        c.hidden.retain(|id| c.selected.contains(id));
        c.preference_error = crate::calendar_preferences::save(self.demo, &c.selected).err();
    }

    pub(super) fn reset_calendar_reader(&mut self) {
        self.external.hide();
        self.calendar_reader = Reader::default();
    }

    fn hide_calendars(&mut self, forget: bool) {
        if forget {
            self.reset_calendar_reader();
            self.external.disconnect();
            self.save_calendar_selection();
        } else {
            self.external.hide();
            self.calendar_reader.stop();
        }
    }

    fn sign_in(&mut self, provider: Provider, cx: &mut Context<Self>) {
        if self.demo || self.calendar_reader.login.is_some() {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.calendar_reader.login = Some(cancelled.clone());
        self.calendar_reader.login_error = None;
        let (url_tx, url_rx) = async_channel::bounded(1);
        let (tx, rx) = async_channel::bounded(1);
        let flag = cancelled.clone();
        std::thread::spawn(move || {
            let result = cloud_auth::login(
                provider,
                move |url| {
                    let _ = url_tx.send_blocking(url);
                },
                &flag,
            )
            .and_then(|account| cloud_calendar::identify(account, &flag));
            let _ = tx.send_blocking(result);
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(url) = url_rx.recv().await
                && !cancelled.load(Ordering::Acquire)
            {
                let _ = weak.update(cx, |_, cx| cx.open_url(&url));
            }
            let result = rx
                .recv()
                .await
                .unwrap_or_else(|_| Err("Sign-in unavailable.".into()));
            let _ = weak.update(cx, |b, cx| {
                if cancelled.load(Ordering::Acquire) {
                    return;
                }
                b.calendar_reader.login = None;
                match result {
                    Ok(account) => {
                        b.calendar_reader
                            .accounts
                            .retain(|c| c.prefix != account.prefix);
                        b.calendar_reader.accounts.push(account);
                        b.connect_calendars(false, cx);
                    }
                    Err(e) => {
                        b.record_problem(crate::report::Operation::CalendarSignIn, None);
                        b.calendar_reader.login_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn connect_calendars(&mut self, prompt: bool, cx: &mut Context<Self>) {
        self.external.visible = true;
        self.external.expanded = false;
        self.external.sources_only = self.page == Page::Settings;
        self.external.invalidate();
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if !self.demo && (prompt || self.external.selected.iter().any(|id| !cloud_id(id))) {
            self.calendar_reader.apple = true;
            if prompt {
                self.calendar_reader.login_error = None;
            }
        }
        if !self.demo && supported_page(self.page) {
            self.start_read(prompt, cx);
        }
        cx.notify();
    }

    pub(super) fn sync_calendars(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.external.visible {
            return;
        }
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if self.calendar_reader.authorized && !eventkit::authorized() {
            if cx.has_active_drag() {
                cx.stop_active_drag(_window);
            }
            self.calendar_reader.stop();
            self.calendar_reader.apple = false;
            self.external.hide();
            self.external.visible = true;
            self.calendar_reader.login_error =
                Some("Apple Calendar access revoked. Reconnect in System Settings.".into());
        }
        let sources_only = self.page == Page::Settings;
        let range = period(self.page, self.selected);
        let previous = self
            .calendar_reader
            .range
            .replace(range)
            .or_else(|| self.external.day.map(|day| (day, day)));
        if sources_only != self.external.sources_only
            || previous != Some(range)
            || !supported_page(self.page)
        {
            self.external.expanded = false;
            self.external.list_open = false;
            self.external.sources_only = sources_only;
            self.calendar_reader
                .cancelled
                .store(true, Ordering::Release);
            if self.external.day.is_some() {
                self.external.invalidate();
            }
        }
        if !supported_page(self.page) || cx.has_active_drag() {
            return;
        }
        if self.demo {
            if self.external.day.is_none() {
                let ticket = self.external.begin(self.selected);
                let mut data = external::demo(range.0);
                for n in 1..=(range.1 - range.0).num_days() {
                    data.events
                        .extend(external::demo(range.0 + Duration::days(n)).events);
                }
                self.external.apply(ticket, Ok(data));
            }
            return;
        }
        let state = &mut self.calendar_reader;
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if state.apple {
            state.sync_zone(&mut self.external, eventkit::zone_revision());
            if state.revision != eventkit::revision() {
                state.ready = None;
                state.refresh = true;
            }
        }
        if let Some((ticket, response)) = state.ready.take()
            && self.external.loading
            && self.external.current(ticket)
        {
            state.authorized |= response.apple_authorized;
            self.external.apply(ticket, Ok(response.data));
            if !response.errors.is_empty() {
                self.problem_report
                    .record(crate::report::Operation::Calendar, None);
                self.external.error = Some(response.errors.join(" · "));
            }
        }
        if state.running.is_none() && (self.external.day.is_none() || state.refresh) {
            self.start_read(false, cx);
        }
    }

    fn start_read(&mut self, request: bool, cx: &mut Context<Self>) {
        let day = self.selected;
        let (first, last) = period(self.page, day);
        let state = &mut self.calendar_reader;
        if state.running.is_some() && !request {
            state.refresh = true;
            return;
        }
        state.range = Some((first, last));
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        let revision = if state.apple {
            state.revision = eventkit::revision();
            state.sync_zone(&mut self.external, eventkit::zone_revision());
            Some(state.revision)
        } else {
            None
        };
        state.refresh = false;
        let ticket = self.external.begin(day);
        state.running = Some((ticket, Instant::now()));
        if state.monitor.is_none() {
            state.monitor = Some(cx.spawn(async move |weak, cx| {
                let mut refreshed = Instant::now();
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    if weak
                        .update(cx, |b, cx| {
                            let state = &mut b.calendar_reader;
                            if let Some((ticket, at)) = state.running
                                && at.elapsed().as_secs() >= 90
                            {
                                state.running = None;
                                state.ready = Some((
                                    ticket,
                                    Response {
                                        errors: vec![
                                            "Calendar read timed out. Retry when ready.".into(),
                                        ],
                                        ..Default::default()
                                    },
                                ));
                                cx.notify();
                            }
                            #[cfg(all(target_os = "macos", feature = "eventkit"))]
                            if state.apple
                                && ((state.authorized && !eventkit::authorized())
                                    || (supported_page(b.page)
                                        && eventkit::revision() != state.revision))
                            {
                                cx.notify();
                            }
                            if !state.accounts.is_empty()
                                && supported_page(b.page)
                                && refreshed.elapsed().as_secs() >= 300
                            {
                                refreshed = Instant::now();
                                state.refresh = true;
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        let selected = self.external.requested_sources();
        state.cancelled.store(true, Ordering::Release);
        state.cancelled = Arc::default();
        let cancelled = state.cancelled.clone();
        let accounts = state.accounts.clone();
        let titles = state.titles;
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let mut response = Response::default();
            #[cfg(all(target_os = "macos", feature = "eventkit"))]
            if let Some(revision) = revision {
                let ids = selected
                    .iter()
                    .filter(|id| !cloud_id(id))
                    .cloned()
                    .collect::<Vec<_>>();
                let result = eventkit::read(first, last, titles, &ids, request, revision);
                response.apple_authorized = result.is_ok();
                response.merge("Apple Calendar", result);
            }
            if selected
                .iter()
                .any(|id| cloud_id(id) && !accounts.iter().any(|c| id.starts_with(&c.prefix)))
            {
                response
                    .errors
                    .push("Sign in again under Settings → Calendars.".into());
            }
            for connection in accounts {
                if cancelled.load(Ordering::Acquire) {
                    return;
                }
                let account = connection.account;
                response.merge(
                    account.provider.label(),
                    cloud_calendar::read(&account, first, last, &selected, titles, &cancelled),
                );
            }
            let _ = tx.send_blocking(response);
        });
        cx.spawn(async move |weak, cx| {
            let result = rx.recv().await.unwrap_or_else(|_| Response {
                errors: vec!["Calendar unavailable.".into()],
                ..Default::default()
            });
            let _ = weak.update(cx, |b, cx| {
                let state = &mut b.calendar_reader;
                if state.running.is_none_or(|(id, _)| id != ticket) {
                    return;
                }
                state.running = None;
                if b.external.visible && b.external.current(ticket) {
                    state.ready = Some((ticket, result));
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn inspect_event(&mut self, id: String, cx: &mut Context<Self>) {
        if self.editors.panel.is_none()
            && self.editors.full.is_none()
            && self
                .external
                .events(self.selected)
                .iter()
                .any(|e| e.id == id)
        {
            self.external.detail = Some(id);
            self.external.expanded = false;
            self.external.list_open = false;
            cx.notify();
        }
    }

    fn toggle_calendar_source(&mut self, id: String, cx: &mut Context<Self>) {
        let selected = &mut self.external.selected;
        if selected.contains(&id) {
            selected.retain(|v| v != &id);
        } else {
            selected.push(id);
        }
        self.save_calendar_selection();
        cx.notify();
    }

    pub(super) fn calendar_management(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.external;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(p.wash)
            .text_detail();
        if let Some(error) = &c.preference_error {
            let line = div().text_color(p.accent);
            body = body
                .child(ui::readable(line, "preference-error", error.clone()))
                .child(self.action("Retry saving", p, cx, |b, _, cx| {
                    b.save_calendar_selection();
                    cx.notify();
                }));
        }
        if let Some(error) = &c.error {
            let line = div().text_color(p.accent);
            body = body.child(ui::readable(line, "calendar-error", error.clone()));
        }
        let disconnect = self
            .action("Disconnect", p, cx, |b, _, cx| {
                b.hide_calendars(true);
                cx.notify();
            })
            .debug_selector(|| "calendar-disconnect".into());
        let state = &self.calendar_reader;
        if !self.demo {
            body = body.child(
                "Connect a read-only calendar. Cloud sign-ins last until you quit or disconnect.",
            );
            if state.login.is_some() {
                body = body.child("Continue in your browser…").child(self.action(
                    "Cancel sign-in",
                    p,
                    cx,
                    |b, _, cx| {
                        b.calendar_reader.cancel_login();
                        cx.notify();
                    },
                ));
            } else {
                let mut buttons = div().flex().flex_wrap().gap_1();
                #[cfg(all(target_os = "macos", feature = "eventkit"))]
                if !state.apple {
                    buttons = buttons.child(
                        self.action("Apple Calendar", p, cx, |b, _, cx| {
                            b.connect_calendars(true, cx)
                        })
                        .debug_selector(|| "calendar-connect".into()),
                    );
                }
                for provider in [Provider::Google, Provider::Microsoft] {
                    buttons = buttons.child(
                        self.action(provider.label(), p, cx, move |b, _, cx| {
                            b.sign_in(provider, cx)
                        })
                        .bg(p.wash),
                    );
                }
                body = body.child(buttons);
            }
            #[cfg(all(target_os = "macos", feature = "eventkit"))]
            {
                body = body.child(
                    "Apple Calendar requires full macOS permission. Bearing only reads events.",
                );
            }
            if let Some(error) = &state.login_error {
                let line = div().text_color(p.accent);
                body = body.child(ui::readable(line, "login-error", error.clone()));
            }
            for (i, connection) in state.accounts.iter().enumerate() {
                let prefix = connection.prefix.clone();
                let name = format!(
                    "{} · {}",
                    connection.account.provider.label(),
                    connection.label
                );
                body = body.child(
                    div()
                        .id(("calendar-account", i))
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .child(self.action("Sign out", p, cx, move |b, _, cx| {
                            b.calendar_reader.accounts.retain(|c| c.prefix != prefix);
                            b.calendar_reader.cancelled.store(true, Ordering::Release);
                            b.external.selected.retain(|id| !id.starts_with(&prefix));
                            b.save_calendar_selection();
                            let visible = b.external.visible;
                            b.external.hide();
                            b.external.visible = visible
                                && (b.calendar_reader.apple
                                    || !b.calendar_reader.accounts.is_empty());
                            if !b.external.visible {
                                b.calendar_reader.stop();
                            }
                            cx.notify();
                        })),
                );
            }
            body = body.child(self.action(
                if state.titles {
                    "✓ Show event titles"
                } else {
                    "○ Show event titles"
                },
                p,
                cx,
                |b, _, cx| {
                    b.calendar_reader.titles = !b.calendar_reader.titles;
                    b.external.invalidate();
                    cx.notify();
                },
            ));
        }
        if !c.visible {
            if self.demo {
                body = body.child(
                    "Preview sample calendars for this session. No personal data is accessed.",
                );
            }
            if !c.selected.is_empty() {
                body = body.child(format!("{} selected · Hidden", c.selected.len()));
            }
            if self.demo || !c.selected.is_empty() || !state.accounts.is_empty() || state.apple {
                body = body.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            ui::primary(
                                "connect-calendar",
                                if self.demo && c.selected.is_empty() {
                                    "Use samples"
                                } else {
                                    "Resume"
                                },
                                p,
                            )
                            .debug_selector(|| "calendar-connect".into())
                            .on_click(cx.listener(|b, _, _, cx| b.connect_calendars(false, cx))),
                        )
                        .when(
                            !c.selected.is_empty() || !state.accounts.is_empty() || state.apple,
                            |s| s.child(disconnect),
                        ),
                );
            }
            return body;
        }
        let status = if c.loading {
            "Loading calendars…"
        } else if c.error.is_some() {
            if c.sources().is_empty() {
                "Calendar access unavailable."
            } else {
                "Some calendars are unavailable."
            }
        } else if c.sources().is_empty() {
            "No calendars found."
        } else if self.demo {
            "Choose sample calendars for this session."
        } else {
            "Choose calendars to display. Only your selection is saved."
        };
        body = body.child(ui::readable(div(), "calendar-status", status));
        if c.error.is_some() {
            body = body.child(self.action("Retry", p, cx, |b, _, cx| {
                b.connect_calendars(b.calendar_reader.apple, cx)
            }));
        }
        body =
            body.child(
                div()
                    .id("calendar-sources")
                    .max_h(px(112.))
                    .overflow_y_scroll()
                    .children(c.sources().iter().enumerate().map(|(i, s)| {
                        let id = s.id.clone();
                        div()
                            .id(("source", i))
                            .debug_selector(|| format!("calendar-source-{i}"))
                            .role(Role::CheckBox)
                            .aria_label(s.name.clone())
                            .aria_toggled(if c.selected.contains(&id) {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .map(|el| crate::board::date_picker::quiet_focus(el, p))
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .cursor_pointer()
                            .hover(move |s| s.text_color(p.accent))
                            .child(if c.selected.contains(&id) {
                                "✓"
                            } else {
                                "○"
                            })
                            .child(div().size(px(9.)).rounded_full().bg(rgb(s.color)))
                            .child(div().flex_1().min_w_0().truncate().child(s.name.clone()))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.toggle_calendar_source(id.clone(), cx)
                            }))
                    })),
            );
        if c.missing_count() > 0 {
            body = body
                .child(format!("Unavailable calendars: {}", c.missing_count()))
                .child(
                    self.action("Forget unavailable calendars", p, cx, |b, _, cx| {
                        b.external.forget_missing();
                        b.save_calendar_selection();
                        cx.notify();
                    }),
                );
        }
        body.child(
            div()
                .flex()
                .gap_2()
                .when(!c.selected.is_empty(), |s| {
                    s.child(self.action("Clear selection", p, cx, |b, _, cx| {
                        b.external.selected.clear();
                        b.save_calendar_selection();
                        cx.notify();
                    }))
                })
                .child(disconnect),
        )
    }

    fn daily_entries(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut rows = Vec::new();
        for item in self
            .planner
            .items()
            .iter()
            .filter(|item| item.scheduled_on(self.selected))
        {
            let Some((a, b)) = item.schedule.block else {
                continue;
            };
            let id = item.id;
            let text = format!("{}   {}", hours::range((a, b)), item.title);
            rows.push((
                a,
                div()
                    .id(("calendar-list-task", id as u64))
                    .role(Role::Button)
                    .aria_label(text.clone())
                    .map(|el| crate::board::date_picker::quiet_focus(el, p))
                    .py_1()
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.accent))
                    .child(text)
                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                        b.open(Panel::Inspect(id, None), e.position(), cx)
                    })),
            ));
        }
        for (n, event) in self.external.events(self.selected).iter().enumerate() {
            let id = event.id.clone();
            let name = self
                .external
                .source(&event.source)
                .map_or("Calendar", |s| s.name.as_str());
            let text = format!(
                "{}   {} · {}",
                event.time,
                name,
                event
                    .title
                    .as_deref()
                    .unwrap_or(if event.busy { "Busy" } else { "Event" })
            );
            rows.push((
                event.start,
                div()
                    .id(("calendar-list-event", n))
                    .role(Role::Button)
                    .aria_label(text.clone())
                    .map(|el| crate::board::date_picker::quiet_focus(el, p))
                    .py_1()
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .child(text)
                    .on_click(cx.listener(move |b, _, _, cx| b.inspect_event(id.clone(), cx))),
            ));
        }
        rows.sort_by_key(|r| r.0);
        div()
            .id("calendar-list")
            .max_h(px(144.))
            .overflow_y_scroll()
            .bg(p.wash)
            .px_2()
            .children(rows.into_iter().map(|(_, row)| row))
    }

    pub(super) fn calendar_controls(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.external;
        let events = c.events(self.selected);
        let can_filter = c.visible && !c.selected.is_empty();
        if !c.visible && c.selected.is_empty() && c.error.is_none() {
            return div();
        }
        let missing = c.missing_count();
        let retry = c.error.is_some() || missing > 0;
        let status = if !c.visible {
            String::new()
        } else if c.loading {
            "Loading…".into()
        } else if c.error.is_some() || missing > 0 && missing == c.selected.len() {
            if events.is_empty() {
                "Unavailable".into()
            } else {
                "Partial results".into()
            }
        } else if missing > 0 {
            "Partial results".into()
        } else if c.sources().is_empty() {
            "No calendars".into()
        } else if c.selected.is_empty() {
            "No selection".into()
        } else if c.selected.iter().all(|id| c.hidden.contains(id)) {
            "All hidden".into()
        } else {
            match events.len() {
                0 => "No events".into(),
                1 => "1 event".into(),
                n => format!("{n} events"),
            }
        };
        let options = can_filter.then(|| {
            self.action(
                if c.expanded {
                    "Calendars ▴"
                } else {
                    "Calendars ▾"
                },
                p,
                cx,
                |b, _, cx| {
                    b.external.expanded = !b.external.expanded;
                    b.external.detail = None;
                    b.external.list_open = false;
                    cx.notify();
                },
            )
            .aria_label("Calendars")
            .aria_expanded(c.expanded)
            .debug_selector(|| "calendar-options".into())
            .text_color(p.muted)
        });
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .text_detail()
            .children(options)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(p.muted)
                    .child(status),
            )
            .when(can_filter, |s| {
                s.when(!events.is_empty(), |s| {
                    s.child(
                        self.action(
                            if c.list_open { "Close list" } else { "List" },
                            p,
                            cx,
                            |b, _, cx| {
                                b.external.list_open = !b.external.list_open;
                                b.external.expanded = false;
                                b.external.detail = None;
                                cx.notify();
                            },
                        )
                        .aria_label(if c.list_open {
                            "Close event list"
                        } else {
                            "List events"
                        })
                        .debug_selector(|| "calendar-event-list".into()),
                    )
                })
                .when(!c.loading && (retry || (c.expanded && !self.demo)), |s| {
                    s.child(self.action(
                        if retry { "Retry" } else { "Refresh" },
                        p,
                        cx,
                        |b, _, cx| {
                            b.calendar_reader.refresh = true;
                            cx.notify();
                        },
                    ))
                })
                .child(
                    self.action("Hide", p, cx, |b, _, cx| {
                        b.hide_calendars(false);
                        cx.notify();
                    })
                    .aria_label("Hide calendars")
                    .debug_selector(|| "calendar-hide".into()),
                )
            })
            .when(!c.visible && !c.selected.is_empty(), |s| {
                s.child(
                    self.action("Show", p, cx, |b, _, cx| b.connect_calendars(false, cx))
                        .aria_label("Show calendars")
                        .debug_selector(|| "calendar-show".into()),
                )
            });
        let mut controls = div()
            .when(self.editors.panel.is_some(), |s| {
                s.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
            })
            .flex()
            .flex_col()
            .flex_shrink_0()
            .mb_1()
            .text_detail()
            .child(header);
        if let Some(error) = &c.error {
            let line = div().text_color(p.accent);
            controls = controls.child(ui::readable(line, "agenda-calendar-error", error.clone()));
        }
        if missing > 0 {
            let message = if missing == 1 {
                "1 selected calendar is unavailable.".into()
            } else {
                format!("{missing} selected calendars are unavailable.")
            };
            let line = div().text_color(p.accent);
            controls = controls.child(ui::readable(line, "calendars-missing", message));
        }
        if c.expanded && can_filter {
            let sources = c.sources().iter().filter(|s| c.selected.contains(&s.id));
            return controls.child(
                div().rounded_md().bg(p.wash).px_2().child(
                    div()
                        .id("calendar-visibility")
                        .max_h(px(96.))
                        .overflow_y_scroll()
                        .children(sources.enumerate().map(|(i, source)| {
                            let id = source.id.clone();
                            div()
                                .id(("visibility", i))
                                .debug_selector(move || format!("calendar-visibility-{i}"))
                                .role(Role::CheckBox)
                                .aria_label(format!("Show {}", source.name))
                                .aria_toggled(if c.hidden.contains(&id) {
                                    Toggled::False
                                } else {
                                    Toggled::True
                                })
                                .map(|el| crate::board::date_picker::quiet_focus(el, p))
                                .flex()
                                .items_center()
                                .gap_2()
                                .py_1()
                                .cursor_pointer()
                                .hover(move |s| s.text_color(p.accent))
                                .child(if c.hidden.contains(&id) { "○" } else { "✓" })
                                .child(div().size(px(9.)).rounded_full().bg(rgb(source.color)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(source.name.clone()),
                                )
                                .on_click(cx.listener(move |b, _, _, cx| {
                                    b.external.toggle_hidden(&id);
                                    cx.notify();
                                }))
                        })),
                ),
            );
        }
        if let Some(event) = events.iter().find(|e| Some(&e.id) == c.detail.as_ref()) {
            let name = c
                .source(&event.source)
                .map_or("Calendar", |s| s.name.as_str());
            return controls.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(p.wash)
                    .px_2()
                    .rounded_md()
                    .child(div().flex_1().min_w_0().child(format!(
                        "{} · {} · {}",
                        name,
                        event.title.as_deref().unwrap_or(if event.busy { "Busy" } else { "Event" }),
                        event.time
                    )))
                    .child(
                        self.action("Close", p, cx, |b, _, cx| {
                            b.external.detail = None;
                            cx.notify();
                        })
                        .aria_label("Close event details"),
                    ),
            );
        }
        if c.list_open {
            controls = controls.child(self.daily_entries(p, cx));
        }
        controls
    }
}

#[cfg(all(test, target_os = "macos", feature = "eventkit"))]
#[::core::prelude::v1::test]
fn zone_change_evicts_same_day_events_and_pending_details() {
    let day = "2028-02-29".parse().unwrap();
    let mut calendar = external::Calendar::default();
    calendar.visible = true;
    calendar.selected.push("sample-work".into());
    let initial = calendar.begin(day);
    calendar.apply(initial, Ok(external::demo(day)));
    calendar.detail = Some(calendar.events(day)[0].id.clone());
    let pending = calendar.begin(day);
    let mut reader = Reader::default();
    reader.sync_zone(&mut calendar, 0);
    reader.ready = Some((
        pending,
        Response {
            data: external::demo(day),
            ..Default::default()
        },
    ));
    assert!(!calendar.events(day).is_empty());
    reader.sync_zone(&mut calendar, 1);
    assert!(reader.ready.is_none() && reader.refresh);
    assert!(calendar.detail.is_none() && calendar.events(day).is_empty());
    calendar.apply(pending, Ok(external::demo(day)));
    assert!(calendar.events(day).is_empty());
    let next = calendar.begin(day);
    calendar.apply(next, Ok(external::demo(day)));
    assert_eq!(calendar.events(day).len(), 4);
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn calendar_windows_include_partial_weeks_and_cross_year_dates() {
    let date = |s: &str| s.parse::<NaiveDate>().unwrap();
    let day = date("2026-12-31");
    assert_eq!(period(Page::Day, day), (day, day));
    assert_eq!(
        period(Page::Week, day),
        (date("2026-12-28"), date("2027-01-03"))
    );
    for page in [Page::Month, Page::CalendarGrid] {
        assert_eq!(period(page, day), (date("2026-11-30"), date("2027-01-03")));
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn failed_provider_does_not_remove_other_calendars_or_duplicate_multi_day_events() {
    let day: NaiveDate = "2028-02-29".parse().unwrap();
    let next = day.succ_opt().unwrap();
    let mut response = Response::default();
    let mut data = external::demo(day);
    let mut second = data.events[0].clone();
    second.day = next;
    data.events.push(second);
    response.merge("sample", Ok(data));
    response.merge("offline", Err("unavailable".into()));
    response.merge("sample", Ok(external::demo(day)));
    assert_eq!(response.errors, ["offline · unavailable"]);
    let mut calendar = external::Calendar::with_selection(vec!["sample-work".into()]);
    calendar.visible = true;
    let ticket = calendar.begin(day);
    calendar.apply(ticket, Ok(response.data));
    assert_eq!(calendar.sources().len(), 2);
    assert_eq!(calendar.events(day).len(), 4);
    assert_eq!(calendar.events(next).len(), 1);
    calendar.hide();
    assert!(calendar.events(next).is_empty());
}
