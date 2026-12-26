use super::*;
use crate::report::Operation;
use std::{cell::Cell, path::PathBuf, rc::Rc};

mod daily_backup;
mod jobs;
mod profile;
mod quit;
mod recovery;
mod restore;

pub(super) use jobs::Job;
pub(super) use recovery::Recovery;

#[derive(Default)]
pub(super) struct Tools {
    #[cfg(target_os = "macos")]
    cli: Option<crate::cli_install::Status>,
    trash: Vec<(i64, String)>,
    files: Vec<PathBuf>,
    startup: String,
    daily: bool,
    backup_day: Option<NaiveDate>,
    note: String,
    export_status: bool,
    #[cfg(test)]
    fail_reload: bool,
    scroll: ScrollHandle,
    reveal: Rc<Cell<Option<Reveal>>>,
    /// Set while Settings records a Quick Capture shortcut.
    pub(super) recorder: Option<capture::Recorder>,
    pub(super) capture_focus: capture::Focus,
}

// A section to scroll to, once the page has laid it out.
#[derive(Clone, Copy, PartialEq)]
enum Reveal {
    Calendars,
    Export,
}

const UPDATE_HINT: &str =
    "Checks GitHub on startup at most once a day. This setting applies to all profiles.";

// Focus can move independently of the saved preference.
pub(super) fn setting_choice(
    group: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    let label = label.into();
    ui::segment(label.clone(), label.clone(), active, p)
        .role(Role::Button)
        .aria_label(format!("{group} · {label}"))
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .debug_selector(move || label.to_string())
        .tab_index(0)
        .border_1()
        .border_color(if active { p.paper } else { p.wash })
        .map(|s| ui::focus_ring(s, p, ui::Ring::Bordered))
}

pub(super) fn setting_switch(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if enabled {
            Toggled::True
        } else {
            Toggled::False
        })
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_2()
        .h(px(32.))
        .px_1()
        .rounded_md()
        .border_1()
        .border_color(p.paper)
        .map(|s| ui::focus_ring(s, p, ui::Ring::Bordered))
        .hover(move |s| s.bg(p.wash))
        .child(label)
        .child(
            div()
                .flex()
                .items_center()
                .when(enabled, |s| s.justify_end())
                .w(px(38.))
                .h(px(22.))
                .p(px(2.))
                .rounded_full()
                .bg(if enabled { p.accent } else { p.muted })
                .child(div().size(px(18.)).rounded_full().bg(p.paper)),
        )
}

fn backup_label(path: &std::path::Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((date, kind)) = name.get(..26).zip(name.get(27..))
        && let Ok(stamp) = chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H-%M-%S%.f")
    {
        return format!("{} · {kind}", stamp.format("%-d %b %Y, %H:%M:%S"));
    }
    name.into_owned()
}

impl Board {
    pub(super) fn start_guide(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let tip = match self.page {
            Page::Inbox => {
                "Type a task and press Return. Choose Today when you’re ready to work on it."
            }
            Page::Day => "Drag a task onto the timeline to schedule it.",
            Page::Horizons => {
                "Add goals by day, week or month. Use Backlog for ideas without a date."
            }
            _ => "Capture ideas in Backlog, then expand Today in Horizons to review your day.",
        };
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        let keys = format!(
            "{modifier}N  New task    ·    {modifier}F  Search    ·    Quick Capture  {}",
            capture::shortcut_label()
        );
        div()
            .bg(p.today)
            .border_y_1()
            .border_color(p.line)
            .px_4()
            .py_2()
            .text_body()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::heading(
                        div().font_weight(FontWeight::SEMIBOLD),
                        "guide-heading",
                        "Getting started",
                        2,
                    ))
                    .child(
                        self.action("Dismiss", p, cx, |b, _, cx| {
                            match b.noted(Operation::Preference, b.db.set("guide", "seen")) {
                                Ok(()) => b.guide = false,
                                Err(e) => b.error = Some(e.to_string()),
                            }
                            cx.notify()
                        })
                        .aria_label("Dismiss Getting started")
                        .text_color(p.muted),
                    ),
            )
            .child(ui::readable(div(), "guide-tip", tip))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .text_color(p.accent)
                    .child(self.action("Add to Backlog", p, cx, Self::open_inbox))
                    .child(self.action("Expand Today", p, cx, Self::view_today))
                    .child(self.action("Explore Horizons", p, cx, |b, w, cx| {
                        b.page = Page::Horizons;
                        b.drafts.inline = None;
                        b.focus.focus(w, cx);
                        cx.notify()
                    })),
            )
            .child(ui::readable(
                div().text_detail().text_color(p.muted),
                "guide-keys",
                keys,
            ))
    }

    pub(super) fn refresh_tools(&mut self, cx: &mut Context<Self>) {
        // Fixed captures cannot race the second frame or display a real backup timestamp.
        #[cfg(all(target_os = "macos", feature = "preview"))]
        if let Some(now) = launch::CLOCK.get() {
            self.tools.trash = self.db.trash().expect("read preview trash");
            self.tools.files = vec![PathBuf::from(
                now.format("%Y-%m-%d %H-%M-%S%.6f daily.db").to_string(),
            )];
            self.tools.startup = self
                .db
                .preference("startup")
                .unwrap_or_else(|| "Horizons".into());
            self.tools.daily = self.db.preference("daily").as_deref() != Some("off");
            return;
        }
        #[cfg(target_os = "macos")]
        {
            self.tools.cli = Some(crate::cli_install::Status::check(false));
        }
        let epoch = self.operations.start_refresh();
        let db = self.db.clone();
        let read = cx.background_executor().spawn(async move {
            let trash = db.trash();
            let files = db.snapshots();
            let startup = db
                .preference("startup")
                .unwrap_or_else(|| "Horizons".into());
            let daily = db.preference("daily").as_deref() != Some("off");
            (trash, files, startup, daily)
        });
        cx.spawn(async move |this, cx| {
            let (trash, files, startup, daily) = read.await;
            let _ = this.update(cx, |b, cx| {
                if !b.operations.current_refresh(epoch) {
                    return;
                }
                let mut warnings = Vec::new();
                let trash = b.noted(Operation::LoadData, trash);
                let files = b.noted(Operation::LoadData, files);
                b.tools.trash = trash.unwrap_or_else(|e| {
                    warnings.push(format!("Could not load Trash: {e}"));
                    vec![]
                });
                b.tools.files = files.unwrap_or_else(|e| {
                    warnings.push(format!("Could not list backups: {e}"));
                    vec![]
                });
                if !warnings.is_empty() {
                    b.error = Some(warnings.join(" "));
                }
                b.tools.startup = startup;
                b.tools.daily = daily;
                if b.tools.export_status && b.page == Page::Settings {
                    b.tools.reveal.set(Some(Reveal::Export));
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn preference(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let saved = self.noted(Operation::Preference, self.db.set(key, value));
        self.error = saved.err().map(|e| e.to_string());
        self.refresh_tools(cx);
        if key == "daily" && value != "off" && self.error.is_none() {
            self.tools.backup_day = None;
            self.daily_backup(cx);
        }
        cx.notify()
    }

    fn choose_theme(&mut self, choice: theme::Choice, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.preference(theme::Choice::PREFERENCE, choice.name(), cx);
        if self.error.is_none() {
            choice.apply(cx);
        }
    }

    pub(super) fn open_calendar_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.tools.reveal.set(Some(Reveal::Calendars));
        self.navigate_to(Page::Settings, w, cx);
    }

    fn update_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        use crate::updates::Download;

        let updates = &self.updates;
        let busy = updates.download.busy();
        let last_check = updates
            .prefs
            .last_checked
            .and_then(|timestamp| chrono::DateTime::from_timestamp(timestamp, 0))
            .map(|date| {
                format!(
                    "Last checked {}",
                    date.with_timezone(&Local).format("%b %-d, %Y at %H:%M")
                )
            })
            .unwrap_or_else(|| "No checks yet".to_owned());
        let controls = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(
                setting_switch(
                    "automatic-updates",
                    "Automatically check for updates",
                    updates.prefs.automatic,
                    p,
                )
                .aria_description(UPDATE_HINT)
                .on_click(cx.listener(|b, _, _, cx| b.toggle_updates(cx))),
            )
            .when(updates.checking, |row| {
                let line = div().text_color(p.muted);
                row.child(ui::readable(line, "update-checking", "Checking…").role(Role::Status))
            })
            .when(!updates.checking && !busy, |row| {
                row.child(
                    ui::secondary("check-updates", "Check for updates", p)
                        .bg(p.wash)
                        .on_click(cx.listener(|b, _, _, cx| b.check_updates(cx))),
                )
            });
        let section = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(ui::readable(
                div(),
                "update-version",
                format!("Bearing {} · {last_check}", env!("CARGO_PKG_VERSION")),
            ))
            .child(controls)
            .child(div().text_color(p.muted).child(UPDATE_HINT))
            .when_some(updates.message.clone(), |s, message| {
                s.child(ui::readable(div(), "update-message", message).role(Role::Status))
            });
        let Some(release) = &updates.prefs.release else {
            return section;
        };
        let url = format!(
            "https://github.com/woodwm/mini-todo/releases/tag/v{}",
            release.version
        );
        let mut actions = div().flex().flex_wrap().gap_2().items_center();
        let mut section = section
            .child(ui::heading(
                div().mt_1().font_weight(FontWeight::SEMIBOLD),
                "update-available",
                format!("Bearing {} is available", release.version),
                3,
            ))
            .when(!release.notes.is_empty(), |s| {
                let notes = release.notes.clone();
                s.child(ui::readable(div().line_clamp(4), "update-notes", notes))
            });
        match &updates.download {
            Download::Idle | Download::Failed(_) => {
                let verb = if let Download::Failed(error) = &updates.download {
                    section = section.child(ui::readable(div(), "update-error", error.clone()));
                    "Retry"
                } else {
                    "Download"
                };
                if !updates.checking {
                    for (index, (label, _)) in release.downloads.iter().enumerate() {
                        let shown = format!("{verb} {label}");
                        let name = if verb == "Retry" {
                            format!("Retry download {label}")
                        } else {
                            shown.clone()
                        };
                        actions = actions.child(
                            ui::primary_button(("download-update", index), p)
                                .aria_label(name)
                                .child(shown)
                                .on_click(
                                    cx.listener(move |b, _, _, cx| b.download_update(index, cx)),
                                ),
                        );
                    }
                }
            }
            Download::Running {
                received, total, ..
            } => {
                let mb = |bytes: u64| bytes as f64 / 1_000_000.;
                let total = total.filter(|&n| n > 0);
                let fraction = total.map(|n| (*received as f32 / n as f32).min(1.));
                let status = match (total, fraction) {
                    (Some(n), _) if *received >= n => "Verifying download…".to_owned(),
                    (Some(n), Some(f)) => format!(
                        "Downloading {:.0}% · {:.1} of {:.1} MB",
                        (100. * f).floor(),
                        mb(*received),
                        mb(n)
                    ),
                    _ if *received == 0 => "Preparing download…".to_owned(),
                    _ => format!("Downloading · {:.1} MB", mb(*received)),
                };
                section = section.child(
                    div()
                        .id("download-progress")
                        .role(Role::ProgressIndicator)
                        .aria_label("Bearing update")
                        .aria_value(status.clone())
                        .child(status)
                        .when_some(fraction, |s, f| {
                            s.child(
                                div()
                                    .mt_1()
                                    .w_full()
                                    .h(px(5.))
                                    .rounded_full()
                                    .bg(p.line)
                                    .child(
                                        div().h_full().w(relative(f)).rounded_full().bg(p.accent),
                                    ),
                            )
                        }),
                );
                actions = actions.child(
                    ui::secondary("cancel-update", "Cancel", p)
                        .aria_label("Cancel download")
                        .debug_selector(|| "cancel-update".into())
                        .on_click(cx.listener(|b, _, _, cx| b.cancel_download(cx))),
                );
            }
            Download::Cancelling => {
                let text = "Cancelling download…";
                section =
                    section.child(ui::readable(div(), "update-state", text).role(Role::Status));
            }
            Download::Opening => {
                let text = "Checking package before opening…";
                section =
                    section.child(ui::readable(div(), "update-state", text).role(Role::Status));
            }
            Download::Ready(_) => {
                let text = if crate::updates::signed() {
                    "Download complete · Signature and SHA-256 checksum verified"
                } else {
                    "Download complete · SHA-256 checksum verified"
                };
                section =
                    section.child(ui::readable(div(), "update-state", text).role(Role::Status));
                if !updates.checking {
                    actions = actions
                        .child(
                            ui::primary("open-download", "Open package", p)
                                .aria_label("Open downloaded update package")
                                .on_click(cx.listener(|b, _, _, cx| b.open_download(cx))),
                        )
                        .child(
                            ui::secondary("reveal-download", "Show in folder", p)
                                .aria_label("Show downloaded update in folder")
                                .on_click(cx.listener(|b, _, _, cx| b.reveal_download(cx))),
                        );
                }
            }
        }
        let actions = actions
            .child(
                ui::secondary("release-notes", "Release notes ↗", p)
                    .aria_label("Release notes, opens in browser")
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .when_else(
                updates.snoozed(),
                |row| {
                    row.child(ui::readable(
                        div().text_color(p.muted),
                        "update-paused",
                        "Reminder paused for 24 hours",
                    ))
                },
                |row| {
                    row.child(
                        ui::secondary("snooze-update", "Remind me later", p)
                            .aria_label("Remind me about this update later")
                            .debug_selector(|| "snooze-update".into())
                            .on_click(cx.listener(|b, _, _, cx| b.snooze_update(cx))),
                    )
                },
            );
        section.child(actions)
    }

    // Fills its section and moves the page to it. Scrolling from here, rather than
    // from the caller, also works on the first frame, before the page has any size.
    fn revealer(&self, target: Reveal) -> impl IntoElement {
        let scroll = self.tools.scroll.clone();
        let pending = self.tools.reveal.clone();
        canvas(
            move |section, _, cx| {
                if pending.get() != Some(target) {
                    return;
                }
                pending.set(None);
                let view = scroll.bounds();
                // Calendars goes to the top. Export feedback only has to come into view.
                let shift = if target == Reveal::Calendars || section.top() < view.top() {
                    view.top() - section.top()
                } else {
                    (view.bottom() - section.bottom()).min(px(0.))
                };
                let offset = scroll.offset();
                scroll.set_offset(point(offset.x, offset.y + shift));
                // The new offset shows on the next frame.
                cx.defer(|cx| cx.refresh_windows());
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn tools_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |text: &'static str| {
            let id = SharedString::from(format!("heading-{text}"));
            ui::heading(div().serif().text_heading().mt_4().mb_2(), id, text, 2)
        };
        let description =
            |text: SharedString| ui::readable(div().text_color(p.muted).mb_2(), text.clone(), text);
        let section = |id: &'static str| div().debug_selector(move || id.into()).relative();
        let divided =
            |id: &'static str| section(id).child(div().mt_4().border_t_1().border_color(p.line));
        let body = div().w_full().max_w(px(720.)).pb_6().text_body();
        let body = if self.page == Page::Trash {
            body.child(
                self.action("← Settings", p, cx, |b, _, cx| {
                    b.page = Page::Settings;
                    b.refresh_tools(cx);
                    cx.notify()
                })
                .aria_label("Back to Settings")
                .text_color(p.accent),
            )
            .child(heading("Deleted tasks"))
            .child(if self.tools.trash.is_empty() {
                div()
                    .debug_selector(|| "trash-empty".into())
                    .rounded_lg()
                    .bg(p.wash)
                    .p_4()
                    .mt_3()
                    .text_color(p.muted)
                    .child(ui::readable(div(), "trash-empty-text", "Trash is empty."))
            } else {
                div()
                    .debug_selector(|| "trash-instructions".into())
                    .text_color(p.muted)
                    .mb_3()
                    .child(ui::readable(
                        div(),
                        "trash-help",
                        "Restore a task to its previous period. Tasks stay here until restored.",
                    ))
            })
            .children(self.tools.trash.iter().map(|(id, title)| {
                let id = *id;
                div()
                    .flex()
                    .items_center()
                    .py_2()
                    .border_b_1()
                    .border_color(p.line)
                    .child(ui::readable(
                        div().flex_1(),
                        ("trash-title", id as u64),
                        title.clone(),
                    ))
                    .child(
                        ui::secondary(("recover", id as u64), "Restore", p)
                            .aria_label(format!("Restore {title}"))
                            .debug_selector(|| "trash-restore".into())
                            .text_color(p.accent)
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.write(Change::Restore(id, vec![]), cx)
                            })),
                    )
            }))
        } else {
            let daily = self.tools.daily;
            let startup = ui::segments(p).w_full().max_w(px(320.)).children(
                ["Horizons", "Today", "Inbox"].into_iter().map(|name| {
                    let label = match name {
                        "Today" => "Day",
                        "Inbox" => "Backlog",
                        other => other,
                    };
                    setting_choice("Startup", label, self.tools.startup == name, p)
                        .on_click(cx.listener(move |b, _, _, cx| b.preference("startup", name, cx)))
                }),
            );
            let current = theme::Choice::current(cx);
            let themes = ui::segments(p)
                .w_full()
                .max_w(px(320.))
                .children(theme::Choice::ALL.map(|choice| {
                    setting_choice("Theme", choice.name(), choice == current, p)
                        .on_click(cx.listener(move |b, _, _, cx| b.choose_theme(choice, cx)))
                }));
            let backup_actions = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(
                    setting_switch("daily-backups", "Daily backups", daily, p).on_click(
                        cx.listener(move |b, _, _, cx| {
                            b.preference("daily", if daily { "off" } else { "on" }, cx)
                        }),
                    ),
                )
                .child(
                    ui::secondary("backup-now", "Back up now", p)
                        .bg(p.wash)
                        .on_click(cx.listener(|b, _, _, cx| b.run_job(Job::Backup, cx))),
                )
                .child(
                    ui::secondary("backup-folder", "Open folder", p)
                        .aria_label("Open backups folder")
                        .on_click(cx.listener(|b, _, _, cx| {
                            if let Ok(dir) = b.db.directory()
                                && let Ok(url) = url::Url::from_directory_path(dir)
                            {
                                cx.open_url(url.as_str())
                            }
                        })),
                );
            let backup_summary = "Bearing keeps the latest seven daily backups and all manual and safety copies on this device.";
            let backups = self
                .tools
                .files
                .iter()
                .enumerate()
                .map(|(idx, file)| {
                    let path = file.clone();
                    let label = backup_label(&path);
                    div()
                        .flex()
                        .items_center()
                        .py_1()
                        .border_b_1()
                        .border_color(p.line)
                        .child(ui::readable(div().flex_1(), ("backup", idx), label.clone()))
                        .child(
                            ui::secondary(("restore-copy", idx), "Restore…", p)
                                .aria_label(format!("Restore backup {label}"))
                                .text_color(p.accent)
                                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                    b.open(Panel::RestoreBackup(path.clone()), e.position(), cx)
                                })),
                        )
                })
                .collect::<Vec<_>>();
            // Everyday options lead. The terminal tool is for few people, so it stays last.
            let body = body
                .child(
                    section("settings-startup")
                        .child(heading("Startup"))
                        .child(description(
                            "Choose the view that opens when you launch Bearing.".into(),
                        ))
                        .child(startup),
                )
                .child(
                    divided("settings-theme")
                        .child(heading("Theme"))
                        .child(description(
                            "Choose System to match your computer’s light or dark appearance."
                                .into(),
                        ))
                        .child(themes),
                )
                .child(
                    divided("settings-notifications")
                        .child(heading("Notifications"))
                        .child(self.reminder_preferences(p, cx)),
                );
            let body = body.child(
                divided("settings-quick-capture")
                    .child(heading("Quick Capture"))
                    .child(self.quick_capture_settings(p, cx)),
            );
            body
                .when(self.sync_available(), |body| {
                    body.child(
                        divided("settings-sync")
                            .child(heading("Sync"))
                            .child(self.sync_settings(p, cx)),
                    )
                })
                .child(
                    divided("settings-calendars")
                        .child(heading("Calendars"))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .child(self.calendar_management(p, cx)),
                        )
                        .child(self.revealer(Reveal::Calendars)),
                )
                .child(
                    divided("settings-backups")
                        .child(heading("Backups and recovery"))
                        .child(description(backup_summary.into()))
                        .child(backup_actions)
                        .when(
                            !self.tools.export_status && !self.tools.note.is_empty(),
                            |s| {
                                let line = div().my_2().text_color(p.accent);
                                let note = self.tools.note.clone();
                                s.child(
                                    ui::readable(line, "backup-status", note).role(Role::Status),
                                )
                            },
                        )
                        .child(ui::heading(
                            div().mt_4().font_weight(FontWeight::SEMIBOLD),
                            "available-backups",
                            "Available backups",
                            3,
                        ))
                        .when(self.tools.files.is_empty(), |s| {
                            s.child(ui::readable(div(), "no-backups", "No backups yet."))
                        })
                        .children(backups),
                )
                .child(
                    divided("settings-your-data")
                        .child(heading("Your data"))
                        .child(description("Export readable copies of your tasks, or recover deleted ones.".into()))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    ui::secondary("export", "Export Markdown, CSV and JSON", p)
                                        .text_color(p.accent)
                                        .on_click(
                                            cx.listener(|b, _, _, cx| b.run_job(Job::Export, cx)),
                                        ),
                                )
                                .child(
                                    ui::secondary("trash", "Open Trash →", p)
                                        .aria_label("Open Trash")
                                        .text_color(p.accent)
                                        .on_click(cx.listener(|b, _, _, cx| {
                                            b.page = Page::Trash;
                                            b.refresh_tools(cx);
                                            cx.notify()
                                        })),
                                ),
                        )
                        .when(self.tools.export_status, |s| {
                            let line = div()
                                .debug_selector(|| "export-status".into())
                                .my_2()
                                .text_color(p.accent);
                            let note = self.tools.note.clone();
                            s.child(
                                ui::readable(line, "export-status-text", note).role(Role::Status),
                            )
                        })
                        .child(self.revealer(Reveal::Export)),
                )
                .child(
                    divided("settings-about")
                        .child(heading("About & Updates"))
                        .child(self.update_settings(p, cx))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .mt_2()
                                .child(
                                    ui::secondary("getting-started", "Getting started", p)
                                        .debug_selector(|| "getting-started".into())
                                        .text_color(p.accent)
                                        .on_click(cx.listener(|b, _, _, cx| {
                                            b.guide = true;
                                            cx.notify()
                                        })),
                                )
                                .child(self.problem_report_button(p, cx)),
                        ),
                )
                .map(|body| {
                    #[cfg(target_os = "macos")]
                    let body = body.child({
                        use crate::cli_install::Status;
                        let cli = match &self.tools.cli {
                            Some(Status::Installed) => div()
                                .child(ui::spoken(
                                    div().text_color(p.accent),
                                    "cli-installed",
                                    "Installed at ~/.local/bin/bearing",
                                    "✓ Installed at ~/.local/bin/bearing",
                                ))
                                .child(ui::readable(
                                    div().mt_1().text_color(p.muted),
                                    "cli-help",
                                    "Try bearing --version in Terminal. If the command is missing, add this line to ~/.zshrc and open a new terminal.",
                                ))
                                .child(ui::readable(
                                    div().mt_1(),
                                    "cli-path",
                                    r#"export PATH="$HOME/.local/bin:$PATH""#,
                                )),
                            Some(Status::Unavailable(message)) => div()
                                .text_color(p.muted)
                                .child(ui::readable(div(), "cli-unavailable", message.clone())),
                            _ => {
                                let hint = "Use Bearing in Terminal and automation tools. Creates a link at ~/.local/bin/bearing for your account.";
                                div()
                                    .child(div().text_color(p.muted).mb_2().child(hint))
                                    .child(div().flex().child(
                                        ui::secondary("install-cli", "Install Command Line Tool", p)
                                            .aria_description(hint)
                                            .text_color(p.accent)
                                            .bg(p.wash)
                                            .on_click(cx.listener(|b, _, _, cx| {
                                                b.tools.cli = Some(Status::check(true));
                                                cx.notify();
                                            })),
                                    ))
                            }
                        };
                        divided("settings-cli")
                            .child(heading("Command Line Tool"))
                            .child(cli)
                    });
                    body
                })
        };
        div()
            .id("profile-tools")
            .when(self.page == Page::Settings, |s| {
                s.track_scroll(&self.tools.scroll)
            })
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .child(div().flex().flex_col().items_center().p_5().child(body))
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn export_feedback_stays_visible_after_long_backup_list() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    for _ in 0..15 {
        db.snapshot("manual").unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(560.), px(520.)));
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::Settings;
            b.refresh_tools(cx);

            b.run_job(Job::Export, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let b = board.read(cx);
        assert!(b.tools.files.len() >= 15);
        assert!(b.tools.note.starts_with("Exported to "), "{}", b.tools.note);
    });
    let status = cx.debug_bounds("export-status").unwrap();
    let viewport = cx.update(|_, cx| board.read(cx).tools.scroll.bounds());
    assert!(
        status.top() >= viewport.top() && status.bottom() <= viewport.bottom(),
        "{status:?} outside {viewport:?}"
    );
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn calendar_settings_link_shows_calendars_on_narrow_windows() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(420.)));
    let assert_at_calendars = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let section = cx.debug_bounds("settings-calendars").unwrap();
        let connect = cx.debug_bounds("calendar-connect").unwrap();
        let viewport = cx.update(|_, cx| board.read(cx).tools.scroll.bounds());
        assert!(
            (section.top() - viewport.top()).abs() < px(1.),
            "{section:?} not at the top of {viewport:?}"
        );
        assert!(
            connect.bottom() <= viewport.bottom(),
            "{connect:?} outside {viewport:?}"
        );
    };
    // The first visit has no earlier layout to scroll from.
    cx.update(|w, cx| board.update(cx, |b, cx| b.open_calendar_settings(w, cx)));
    assert_at_calendars(cx);
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        board.read(cx).tools.scroll.scroll_to_bottom();
        w.draw(cx).clear(cx);
        assert!(board.read(cx).tools.scroll.offset().y < px(0.));
        board.update(cx, |b, cx| b.navigate_to(Page::Day, w, cx));
        w.draw(cx).clear(cx);
        board.update(cx, |b, cx| b.open_calendar_settings(w, cx));
        let b = board.read(cx);
        assert!(b.page == Page::Settings);
        assert!(!b.external.visible);
    });
    assert_at_calendars(cx);
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn settings_sections_lead_with_everyday_options() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(900.), px(3000.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx));
        w.draw(cx).clear(cx);
    });
    let tops = [
        "settings-startup",
        "settings-theme",
        "settings-notifications",
        "settings-quick-capture",
        "settings-calendars",
        "settings-backups",
        "settings-your-data",
        "settings-about",
        "settings-cli",
    ]
    .map(|section| cx.debug_bounds(section).expect(section).top());
    assert!(tops.is_sorted_by(|a, b| a < b), "{tops:?}");
    let help = cx.debug_bounds("getting-started").unwrap();
    assert!(help.top() > tops[7] && help.bottom() < tops[8], "{help:?}");
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn settings_choices_require_activation_and_backups_toggle() {
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    fn activate(cx: &mut VisualTestContext, key: &'static str) {
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::KeyUp(KeyUpEvent {
                    keystroke: Keystroke::parse(key).unwrap(),
                }),
                cx,
            );
        });
        draw(cx);
    }
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(1400.)));
    cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx)));
    draw(cx);
    let start = cx.debug_bounds("Horizons").unwrap().center();
    cx.simulate_click(start, Modifiers::default());
    draw(cx);
    cx.simulate_keystrokes("tab");
    draw(cx);
    assert_eq!(db.preference("startup").as_deref(), Some("Horizons"));
    activate(cx, "space");
    assert_eq!(db.preference("startup").as_deref(), Some("Today"));
    let switch = cx.debug_bounds("daily-backups").unwrap().center();
    cx.simulate_click(switch, Modifiers::default());
    draw(cx);
    assert_eq!(db.preference("daily").as_deref(), Some("off"));
    activate(cx, "enter");
    assert_eq!(db.preference("daily").as_deref(), Some("on"));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn restoring_last_task_replaces_trash_instructions_with_empty_state() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let id = db
        .commit(Change::Create {
            title: "Review draft".into(),
            place: Placement::new(Horizon::Today, today),
            parent: None,
            project: None,
            schedule: Schedule::default(),
        })
        .unwrap()
        .created
        .unwrap();
    db.commit(Change::Delete(id)).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    board.update(cx, |b, cx| {
        b.guide = false;
        b.page = Page::Trash;
        b.refresh_tools(cx);
    });
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(cx.debug_bounds("trash-instructions").is_some());
    assert!(cx.debug_bounds("trash-empty").is_none());
    let button = cx.debug_bounds("trash-restore").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(cx.debug_bounds("trash-empty").is_some());
    assert!(cx.debug_bounds("trash-instructions").is_none());
    assert!(cx.debug_bounds("trash-restore").is_none());
    assert_eq!(db.load().unwrap()[0].period, Some(today));
}

#[cfg(all(
    test,
    debug_assertions,
    target_os = "macos",
    target_arch = "aarch64",
    feature = "preview"
))]
#[::core::prelude::v1::test]
fn update_controls_on_narrow_windows() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(850.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.navigate_to(Page::Settings, w, cx);
            b.updates.prefs.release = Some(crate::updates::github::Release {
                version: "99.0.0".into(),
                notes: "Release notes. ".repeat(40),
                downloads: vec![("DMG".into(), "https://github.com/woodwm/mini-todo/releases/download/v99.0.0/Bearing-99.0.0.dmg".into())],
            });
            b.updates.prefs.save().unwrap();
        });
        w.draw(cx).clear(cx);
        board.read(cx).tools.scroll.scroll_to_bottom();
        w.draw(cx).clear(cx);
    });
    for control in ["automatic-updates", "snooze-update"] {
        let bounds = cx.debug_bounds(control).unwrap();
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(480.),
            "{bounds:?}"
        );
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    cx.update(|w, cx| {
        board.update(cx, |b, _| {
            assert!(!b.updates.prefs.automatic);
            assert!(b.updates.snoozed());
            b.updates.download = crate::updates::Download::Running {
                received: 24_600_000,
                total: Some(41_000_000),
                cancel: cancel.clone(),
            };
        });
        w.draw(cx).clear(cx);
        board.read(cx).tools.scroll.scroll_to_bottom();
        w.draw(cx).clear(cx);
    });
    let bounds = cx.debug_bounds("cancel-update").unwrap();
    assert!(
        bounds.left() >= px(0.) && bounds.right() <= px(480.),
        "{bounds:?}"
    );
    cx.simulate_click(bounds.center(), Modifiers::default());
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn settings_text_and_switch_descriptions_can_be_read() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(900.), px(3000.)));
    cx.simulate_accessibility_activation();
    cx.update(|w, cx| board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx)));
    let heading = ui::node(cx, "Backups and recovery");
    assert_eq!(heading["role"], "Heading");
    let hint = "Choose the view that opens when you launch Bearing.";
    assert_eq!(ui::node(cx, hint)["value"], hint);
    let updates = ui::node(cx, "Automatically check for updates");
    assert_eq!(updates["description"], UPDATE_HINT);
}
