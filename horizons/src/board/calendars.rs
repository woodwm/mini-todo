use super::*;
use crate::external;

#[cfg(all(target_os = "macos", feature = "eventkit"))]
use crate::eventkit;

#[cfg(all(target_os = "macos", feature = "eventkit"))]
#[derive(Default)]
pub(super) struct Native {
    pub(super) refresh: bool,
    revision: u64,
    zone_revision: u64,
    monitor: Option<Task<()>>,
    running: Option<(u64, std::time::Instant)>,
    ready: Option<(u64, Result<external::Snapshot, String>)>,
    authorized: bool,
}

#[cfg(all(target_os = "macos", feature = "eventkit"))]
impl Native {
    // A same-date refresh normally keeps the old snapshot visible. Its wall-clock
    // positions are invalid after travel, including any result queued during a drag.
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

#[cfg(all(target_os = "macos", feature = "eventkit"))]
impl Drop for Native {
    fn drop(&mut self) {
        if self.monitor.is_some() {
            eventkit::stop();
        }
    }
}

impl Board {
    pub(super) fn calendars_supported(&self) -> bool {
        self.demo || cfg!(all(target_os = "macos", feature = "eventkit"))
    }

    fn save_calendar_selection(&mut self) {
        let c = &mut self.external;
        c.hidden.retain(|id| c.selected.contains(id));
        c.preference_error = crate::calendar_preferences::save(self.demo, &c.selected).err();
    }

    // Selections are local preferences, independent of a restored database.
    // Invalidate pending reads before allowing another refresh on the same day.
    pub(super) fn reset_calendar_reader(&mut self) {
        self.external.invalidate();
        self.stop_calendar_reader();
    }

    fn stop_calendar_reader(&mut self) {
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        {
            self.calendar_reader = Native::default();
        }
    }

    fn hide_calendars(&mut self, forget: bool) {
        if forget {
            self.external.disconnect();
            self.save_calendar_selection();
        } else {
            self.external.hide()
        }
        self.stop_calendar_reader();
    }

    fn connect_calendars(&mut self, prompt: bool, cx: &mut Context<Self>) {
        self.external.visible = true;
        self.external.expanded = false;
        self.external.sources_only = self.page == Page::Settings;
        self.external.invalidate();
        if !self.demo {
            #[cfg(all(target_os = "macos", feature = "eventkit"))]
            self.start_native(prompt, cx);
            #[cfg(not(all(target_os = "macos", feature = "eventkit")))]
            let _ = prompt;
        }
        cx.notify();
    }

    pub(super) fn sync_calendars(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "macos", feature = "eventkit"))]
        if self.calendar_reader.authorized && !eventkit::authorized() {
            if cx.has_active_drag() {
                cx.stop_active_drag(_window);
            }
            self.hide_calendars(true);
            self.external.error =
                Some("Calendar access was revoked. Reconnect to try again.".into());
            return;
        }
        // Settings needs only the list of sources. Never reuse its empty
        // event snapshot in Day, even when the date has not changed.
        let sources_only = self.page == Page::Settings;
        if sources_only != self.external.sources_only {
            self.external.expanded = false;
            self.external.list_open = false;
            self.external.sources_only = sources_only;
            self.external.invalidate();
        }
        if !matches!(self.page, Page::Day | Page::Settings) {
            if self.external.day.is_some() {
                self.external.invalidate();
            }
            self.external.expanded = false;
            self.external.list_open = false;
            return;
        }
        if !self.external.visible {
            return;
        }
        let day = self.selected;
        if self.external.day != Some(day) && self.external.day.is_some() {
            self.external.invalidate();
        }
        if self.demo {
            if self.external.day.is_none() && !cx.has_active_drag() {
                let ticket = self.external.begin(day);
                self.external.apply(ticket, Ok(external::demo(day)));
            }
        } else {
            #[cfg(all(target_os = "macos", feature = "eventkit"))]
            self.sync_native(cx);
        }
    }

    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    fn sync_native(&mut self, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        self.calendar_reader
            .sync_zone(&mut self.external, eventkit::zone_revision());
        if let Some((ticket, result)) = self.calendar_reader.ready.take() {
            if self.calendar_reader.revision == eventkit::revision() {
                self.external.apply(ticket, result);
            } else {
                self.calendar_reader.refresh = true;
            }
        }
        if self.calendar_reader.running.is_none()
            && (self.external.day.is_none() || self.calendar_reader.refresh)
        {
            self.start_native(false, cx);
        }
    }

    #[cfg(all(target_os = "macos", feature = "eventkit"))]
    fn start_native(&mut self, request: bool, cx: &mut Context<Self>) {
        let day = self.selected;
        let state = &mut self.calendar_reader;
        if state.running.is_some() {
            state.refresh = true;
            return;
        }
        state.revision = eventkit::revision();
        state.sync_zone(&mut self.external, eventkit::zone_revision());
        state.refresh = false;
        let revision = state.revision;
        let ticket = self.external.begin(day);
        state.running = Some((ticket, std::time::Instant::now()));
        if state.monitor.is_none() {
            state.monitor = Some(cx.spawn(async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    if weak
                        .update(cx, |b, cx| {
                            let state = &mut b.calendar_reader;
                            if !b.external.visible {
                                return;
                            }
                            if let Some((ticket, at)) = state.running
                                && at.elapsed().as_secs() >= 65
                            {
                                state.running = None;
                                state.ready = Some((
                                    ticket,
                                    Err("Calendar read timed out. Retry when ready.".into()),
                                ));
                                cx.notify();
                            }
                            if state.authorized && !eventkit::authorized() {
                                cx.notify();
                            } else if matches!(b.page, Page::Day | Page::Settings)
                                && eventkit::revision() != state.revision
                            {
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
        // A system permission dialog or slow provider must never hold up the UI or app exit.
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let data = eventkit::read(day, &selected, request, revision);
            let _ = tx.send_blocking(data);
        });
        cx.spawn(async move |weak, cx| {
            let result = rx
                .recv()
                .await
                .unwrap_or_else(|_| Err("Calendar unavailable.".into()));
            let _ = weak.update(cx, |b, cx| {
                let state = &mut b.calendar_reader;
                if state.running.is_none_or(|(id, _)| id != ticket) {
                    return;
                }
                state.running = None;
                if !b.external.visible {
                    return;
                }
                if result.is_ok() {
                    state.authorized = true;
                }
                if matches!(b.page, Page::Day | Page::Settings)
                    && b.selected == day
                    && revision == eventkit::revision()
                {
                    state.ready = Some((ticket, result));
                } else {
                    state.refresh = true;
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
            .text_xs();
        if let Some(error) = &c.preference_error {
            body = body
                .child(div().text_color(p.accent).child(error.clone()))
                .child(self.action("Retry saving", p, cx, |b, _, cx| {
                    b.save_calendar_selection();
                    cx.notify();
                }));
        }
        if let Some(error) = &c.error {
            body = body.child(div().text_color(p.accent).child(error.clone()));
        }
        let disconnect = self
            .action("Disconnect", p, cx, |b, _, cx| {
                b.hide_calendars(true);
                cx.notify();
            })
            .debug_selector(|| "calendar-disconnect".into());
        if !c.visible {
            if !c.selected.is_empty() {
                body = body.child(format!("{} selected · Hidden", c.selected.len()));
            }
            let text = if self.demo {
                "Preview sample calendars for this session. No personal data is accessed."
            } else {
                "macOS requires full access. Horizons reads availability and keeps titles hidden. Only calendar choices are saved. Revoke access in System Settings."
            };
            return body.child(text).child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        ui::primary(
                            "connect-calendar",
                            if !c.selected.is_empty() {
                                "Resume"
                            } else if self.demo {
                                "Use samples"
                            } else {
                                "Connect"
                            },
                            p,
                        )
                        .debug_selector(|| "calendar-connect".into())
                        .on_click(cx.listener(|b, _, _, cx| b.connect_calendars(true, cx))),
                    )
                    .when(!c.selected.is_empty(), |s| s.child(disconnect)),
            );
        }
        let status = if c.loading {
            "Loading calendars…"
        } else if c.error.is_some() {
            "Calendar access unavailable."
        } else if c.sources().is_empty() {
            "No calendars found."
        } else if self.demo {
            "Choose sample calendars to show in Day for this session."
        } else {
            "Choose calendars for Day. Only your selection is saved. Event titles stay hidden."
        };
        body = body.child(status);
        if c.error.is_some() {
            body =
                body.child(self.action("Retry", p, cx, |b, _, cx| b.connect_calendars(true, cx)));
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
            .items
            .iter()
            .filter(|item| item.scheduled_on(self.selected))
        {
            let Some((a, b)) = item.schedule.block else {
                continue;
            };
            let id = item.id;
            rows.push((
                a,
                div()
                    .id(("calendar-list-task", id as u64))
                    .py_1()
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.accent))
                    .child(format!("{}   {}", hours::range((a, b)), item.title))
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
            rows.push((
                event.start,
                div()
                    .id(("calendar-list-event", n))
                    .py_1()
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .child(format!(
                        "{}   {} · {}",
                        event.time,
                        name,
                        if event.busy { "Busy" } else { "Event" }
                    ))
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
        if !self.calendars_supported() {
            return div();
        }
        let c = &self.external;
        let events = c.events(self.selected);
        let can_filter = c.visible && !c.selected.is_empty();
        let manage = |cx: &mut Context<Self>| {
            self.action("Manage calendars…", p, cx, Self::open_calendar_settings)
                .debug_selector(|| "calendar-manage".into())
                .text_color(p.muted)
        };
        let missing = c.missing_count();
        let retry = c.error.is_some() || missing > 0;
        let status = if !c.visible {
            String::new()
        } else if c.loading {
            "Loading…".into()
        } else if c.error.is_some() || missing > 0 && missing == c.selected.len() {
            "Unavailable".into()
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
        let options = if can_filter {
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
            .debug_selector(|| "calendar-options".into())
            .text_color(p.muted)
        } else {
            manage(cx)
        };
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .child(options)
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
                        .debug_selector(|| "calendar-event-list".into()),
                    )
                })
                .when(!c.loading && (retry || (c.expanded && !self.demo)), |s| {
                    s.child(self.action(
                        if retry { "Retry" } else { "Refresh" },
                        p,
                        cx,
                        |b, _, cx| {
                            #[cfg(all(target_os = "macos", feature = "eventkit"))]
                            {
                                b.calendar_reader.refresh = true;
                            }
                            #[cfg(not(all(target_os = "macos", feature = "eventkit")))]
                            let _ = b;
                            cx.notify();
                        },
                    ))
                })
                .child(
                    self.action("Hide", p, cx, |b, _, cx| {
                        b.hide_calendars(false);
                        cx.notify();
                    })
                    .debug_selector(|| "calendar-hide".into()),
                )
            })
            .when(!c.visible && !c.selected.is_empty(), |s| {
                s.child(
                    self.action("Show", p, cx, |b, _, cx| b.connect_calendars(false, cx))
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
            .text_xs()
            .child(header);
        if let Some(error) = &c.error {
            controls = controls.child(div().text_color(p.accent).child(error.clone()));
        }
        if missing > 0 {
            let message = if missing == 1 {
                "1 selected calendar is unavailable.".into()
            } else {
                format!("{missing} selected calendars are unavailable.")
            };
            controls = controls.child(div().text_color(p.accent).child(message));
        }
        if c.expanded && can_filter {
            let sources = c.sources().iter().filter(|s| c.selected.contains(&s.id));
            return controls.child(
                div()
                    .rounded_md()
                    .bg(p.wash)
                    .px_2()
                    .child(
                        div()
                            .id("calendar-visibility")
                            .max_h(px(96.))
                            .overflow_y_scroll()
                            .children(sources.enumerate().map(|(i, source)| {
                                let id = source.id.clone();
                                div()
                                    .id(("visibility", i))
                                    .debug_selector(move || format!("calendar-visibility-{i}"))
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
                    )
                    .child(manage(cx)),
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
                        if event.busy { "Busy" } else { "Event" },
                        event.time
                    )))
                    .child(self.action("Close", p, cx, |b, _, cx| {
                        b.external.detail = None;
                        cx.notify();
                    })),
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
    let mut reader = Native::default();
    reader.sync_zone(&mut calendar, 0);
    reader.ready = Some((pending, Ok(external::demo(day))));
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
