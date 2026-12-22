use super::*;
use std::path::PathBuf;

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
}
#[derive(Clone, Copy)]
pub(super) enum Recovery {
    Restore,
    External,
}

enum Job {
    Retry(Recovery),
    Backup,
    Export,
    Restore(PathBuf),
}
// Focus can move independently of the saved preference.
fn setting_choice(
    group: &'static str,
    label: &'static str,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    ui::segment(label, label, active, p)
        .role(Role::Button)
        .aria_label(format!("{group} · {label}"))
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        })
        .debug_selector(move || label.into())
        .tab_index(0)
        .border_1()
        .border_color(if active { p.paper } else { p.wash })
        .focus_visible(move |s| s.border_color(p.ink))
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
        .focus_visible(move |s| s.border_color(p.ink))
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
            Page::Today => "Star a task to focus on it. Click the circle when you finish.",
            Page::Horizons => {
                "Add goals by day, week or month. Use Inbox for ideas without a date."
            }
            _ => "Capture ideas in Inbox, then expand Today in Horizons to review your day.",
        };
        #[cfg(target_os = "macos")]
        let keys = format!(
            "⌘N  New task    ·    ⌘F  Search    ·    Quick Capture  {}",
            capture::shortcut_label()
        );
        #[cfg(not(target_os = "macos"))]
        let keys = "Ctrl+N  New task    ·    Ctrl+F  Search";
        div()
            .bg(p.today)
            .border_y_1()
            .border_color(p.line)
            .px_4()
            .py_2()
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Getting started"),
                    )
                    .child(
                        self.action("Dismiss", p, cx, |b, _, cx| {
                            match b.db.set("guide", "seen") {
                                Ok(()) => b.guide = false,
                                Err(e) => b.error = Some(e.to_string()),
                            }
                            cx.notify()
                        })
                        .text_color(p.muted),
                    ),
            )
            .child(tip)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .text_color(p.accent)
                    .child(self.action("Add to Inbox", p, cx, Self::open_inbox))
                    .child(self.action("Expand Today", p, cx, Self::view_today))
                    .child(self.action("Explore Horizons", p, cx, |b, w, cx| {
                        b.page = Page::Horizons;
                        b.drafts.inline = None;
                        b.focus.focus(w, cx);
                        cx.notify()
                    })),
            )
            .child(div().text_xs().text_color(p.muted).child(keys))
    }

    pub(super) fn daily_backup(&mut self, cx: &mut Context<Self>) {
        let day = today_date();
        if self.operations.backing_up || self.tools.backup_day == Some(day) || self.busy() {
            return;
        }
        self.operations.backing_up = true;
        let db = self.db.clone();
        let task = cx.background_executor().spawn(async move { db.daily() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                board.operations.backing_up = false;
                if let Err(e) = result {
                    board.error = Some(format!("Backup failed: {e}"));
                } else {
                    board.tools.backup_day = Some(day);
                    if board
                        .error
                        .as_deref()
                        .is_some_and(|e| e.starts_with("Backup failed:"))
                    {
                        board.error = None;
                    }
                }
                if board.page == Page::Settings {
                    board.refresh_tools(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn can_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy() && self.operations.recovery().is_none() {
            self.error = Some("Please wait for saving to finish, then quit again.".into());
            cx.notify();
            return false;
        }
        if self.operations.recovery().is_none()
            && !self.flush_before(cx, |b, _, cx| {
                if b.can_quit(cx) {
                    cx.quit();
                }
            })
        {
            return false;
        }
        if self.operations.recovery().is_none() && self.draft_count(cx) > 0 {
            self.review_drafts(drafts::Review::Quit, cx);
            return false;
        }
        // Do not start a queued write after the window has agreed to quit.
        self.ipc_listener = None;
        true
    }
    pub(super) fn load_profile_preferences(&mut self) {
        self.editors.note_editor = None;
        self.period_notes.clear();
        match self.db.load_period_notes() {
            Ok(notes) => self.period_notes = notes,
            Err(e) => self.error = Some(format!("Could not load period notes: {e}")),
        }
        self.calendar_expanded = self.db.preference("calendar_expanded").as_deref() != Some("off");
        self.guide = self.items.is_empty()
            && self.projects.is_empty()
            && self.db.preference("guide").is_none();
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
                    b.tools.scroll.scroll_to_bottom();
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
        self.error = self.db.set(key, value).err().map(|e| e.to_string());
        self.refresh_tools(cx);
        if key == "daily" && value != "off" && self.error.is_none() {
            self.tools.backup_day = None;
            self.daily_backup(cx);
        }
        cx.notify()
    }

    pub(super) fn ensure_valid_page(&mut self) {
        if let Page::Project(id) = self.page
            && !self
                .projects
                .iter()
                .any(|p| p.id == id && !p.archived && p.template.is_none())
        {
            self.page = Page::Horizons;
        }
    }

    // Never apply a callback from a pre-replacement settings read to this profile.
    pub(super) fn require_reload(&mut self, reason: Recovery) {
        self.reset_calendar_reader();
        self.operations.require_reload(reason);
        self.commands.clear_history();
        self.items.clear();
        self.projects.clear();
        self.period_notes.clear();
        self.saved_searches.clear();
        self.selection = Default::default();
        self.lists.clear();
        self.drafts = Default::default();
        self.tools = Default::default();
        self.editors = Default::default();
        self.task_drag = None;
        self.pending_timeline = None;
        self.any_time = Default::default();
        self.move_notice = None;
        #[cfg(windows_menu)]
        {
            self.windows_menu = None;
        }
    }

    pub(super) fn recovery_page(
        &mut self,
        reason: Recovery,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let message = match reason {
            Recovery::Restore => "Backup restored. Your previous data is in a safety backup.",
            Recovery::External => "External changes were saved.",
        };
        let actions =
            div()
                .flex()
                .gap_2()
                .when(self.operations.can_retry(), |row| {
                    row.child(ui::primary("retry-reload", "Retry reload", p).on_click(
                        cx.listener(move |b, _, _, cx| b.run_job(Job::Retry(reason), cx)),
                    ))
                })
                .child(
                    ui::secondary("quit-reload", "Quit", p).on_click(cx.listener(|b, _, _, cx| {
                        if b.can_quit(cx) {
                            cx.quit();
                        }
                    })),
                );
        div()
            .size_full()
            .bg(p.paper)
            .text_color(p.ink)
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .child(message)
            .child("Bearing couldn’t reload the saved profile. Retry or quit and reopen Bearing.")
            .child(actions)
            .child(self.tools.note.clone())
    }

    fn run_job(&mut self, job: Job, cx: &mut Context<Self>) {
        if matches!(job, Job::Retry(_)) {
            if !self.operations.can_retry() {
                return;
            }
        } else if self.busy() {
            return;
        }
        let job = if matches!(job, Job::Restore(_)) {
            if self.operations.backing_up || cx.has_active_drag() {
                self.error =
                    Some("Wait for the current operation to finish, then restore again.".into());
                cx.notify();
                return;
            }
            #[cfg(target_os = "macos")]
            if self.promised_email.is_some() {
                self.error = Some("Finish dropping the email before restoring.".into());
                cx.notify();
                return;
            }
            let Some(job) = self.flush_with(cx, job, |b, _, cx, job| b.run_job(job, cx)) else {
                return;
            };
            job
        } else {
            job
        };
        self.operations.start();
        self.editors.panel = None;
        self.error = None;
        self.tools.export_status = matches!(job, Job::Export);
        self.tools.note = "Working…".into();
        if self.tools.export_status {
            self.tools.scroll.scroll_to_bottom();
        }
        let db = self.db.clone();
        #[cfg(test)]
        let fail_reload = std::mem::take(&mut self.tools.fail_reload);
        let task = cx.background_executor().spawn(async move {
            let reason = match job {
                Job::Backup => {
                    return db
                        .snapshot("manual")
                        .map(|_| ("Backup created.".to_string(), None));
                }
                Job::Export => {
                    return db
                        .export()
                        .map(|dir| (format!("Exported to {}", dir.display()), None));
                }
                Job::Restore(file) => {
                    db.restore(&file)?;
                    Recovery::Restore
                }
                Job::Retry(reason) => reason,
            };
            // Past this point the change is durable, even if reading it fails.
            let reload = || {
                #[cfg(test)]
                if fail_reload {
                    return Err(bearing_core::WorkspaceError::recovery(
                        "Injected reload failure",
                    ));
                }
                db.reload()
            };
            let message = match reason {
                Recovery::Restore => "Restored. Your previous data is in a safety backup.",
                Recovery::External => "Changes reloaded.",
            };
            Ok((message.to_owned(), Some((reason, reload()))))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |b, cx| {
                b.operations.finish();
                match result {
                    Ok((message, reload)) => {
                        if let Some((reason, result)) = reload {
                            b.require_reload(reason);
                            match result {
                                Ok(profile) => {
                                    b.items = profile.items;
                                    b.projects = profile.projects;
                                    b.period_notes = profile.period_notes;
                                    b.calendar_expanded = profile.calendar_expanded;
                                    b.guide = profile.guide;
                                    b.tools.startup = profile.startup;
                                    b.tools.daily = profile.daily;
                                    b.ensure_valid_page();
                                    b.operations.reloaded();
                                    b.reload_reminders(cx);
                                }
                                Err(error) => {
                                    b.tools.note = error.to_string();
                                    cx.notify();
                                    return;
                                }
                            }
                        }
                        b.tools.note = message;
                    }
                    Err(e) => b.tools.note = format!("Could not complete operation. {e}"),
                }
                b.refresh_tools(cx);
                if b.tools.export_status && b.page == Page::Settings {
                    b.tools.scroll.scroll_to_bottom();
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn restore_after_review(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.run_job(Job::Restore(path), cx);
    }

    fn request_restore(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.draft_count(cx) > 0 {
            self.editors.panel = None;
            self.review_drafts(drafts::Review::Restore(path), cx);
        } else {
            self.run_job(Job::Restore(path), cx);
        }
    }

    pub(super) fn confirm_restore(
        &self,
        file: &std::path::Path,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = file.to_owned();
        let warning = "Replaces tasks, boards, Trash and settings in this profile. Undo history will be cleared. A safety copy is made first.";
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Restore this backup?"),
            )
            .child(backup_label(&path))
            .child(div().text_sm().text_color(p.muted).child(warning))
            .child(
                self.dialog_actions(
                    ui::danger("restore-backup", "Restore backup", p).on_click(
                        cx.listener(move |b, _, _, cx| b.request_restore(path.clone(), cx)),
                    ),
                    p,
                    cx,
                ),
            )
    }
    pub(super) fn open_calendar_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || !self.calendars_supported() {
            return;
        }
        self.tools.scroll.set_offset(Default::default());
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
                .on_click(cx.listener(|b, _, _, cx| b.toggle_updates(cx))),
            )
            .when(updates.checking, |row| {
                row.child(div().text_color(p.muted).child("Checking…"))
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
            .child(format!("Bearing {} · {last_check}", env!("CARGO_PKG_VERSION")))
            .child(controls)
            .child(div().text_color(p.muted).child(
                "Checks GitHub on startup at most once a day. This setting applies to all profiles.",
            ))
            .when_some(updates.message.clone(), |s, message| s.child(message));
        let Some(release) = &updates.prefs.release else {
            return section;
        };
        let url = format!(
            "https://github.com/woodwm/mini-todo/releases/tag/v{}",
            release.version
        );
        let mut actions = div().flex().flex_wrap().gap_2().items_center();
        let mut section = section
            .child(
                div()
                    .mt_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Bearing {} is available", release.version)),
            )
            .when(!release.notes.is_empty(), |s| {
                s.child(div().line_clamp(4).child(release.notes.clone()))
            });
        match &updates.download {
            Download::Idle | Download::Failed(_) => {
                let verb = if let Download::Failed(error) = &updates.download {
                    section = section.child(error.clone());
                    "Retry"
                } else {
                    "Download"
                };
                if !updates.checking {
                    for (index, (label, _)) in release.downloads.iter().enumerate() {
                        let label = format!("{verb} {label}");
                        actions = actions.child(
                            ui::primary_button(("download-update", index), p)
                                .aria_label(label.clone())
                                .child(label)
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
            Download::Cancelling => section = section.child("Cancelling download…"),
            Download::Opening => section = section.child("Checking package before opening…"),
            Download::Ready(_) => {
                section = section.child(if crate::updates::signed() {
                    "Download complete · Signature and SHA-256 checksum verified"
                } else {
                    "Download complete · SHA-256 checksum verified"
                });
                if !updates.checking {
                    actions = actions
                        .child(
                            ui::primary("open-download", "Open package", p)
                                .on_click(cx.listener(|b, _, _, cx| b.open_download(cx))),
                        )
                        .child(
                            ui::secondary("reveal-download", "Show in folder", p)
                                .on_click(cx.listener(|b, _, _, cx| b.reveal_download(cx))),
                        );
                }
            }
        }
        let actions = actions
            .child(
                ui::secondary("release-notes", "Release notes ↗", p)
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .when_else(
                updates.snoozed(),
                |row| {
                    row.child(
                        div()
                            .text_color(p.muted)
                            .child("Reminder paused for 24 hours"),
                    )
                },
                |row| {
                    row.child(
                        ui::secondary("snooze-update", "Remind me later", p)
                            .debug_selector(|| "snooze-update".into())
                            .on_click(cx.listener(|b, _, _, cx| b.snooze_update(cx))),
                    )
                },
            );
        section.child(actions)
    }

    pub(super) fn tools_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |text: &'static str| {
            div()
                .font_family("Georgia")
                .text_size(px(23.))
                .mt_4()
                .mb_2()
                .child(text)
        };
        let body = div().w_full().max_w(px(720.)).pb_6().text_sm();
        let body = if self.page == Page::Trash {
            body.child(
                self.action("← Settings", p, cx, |b, _, cx| {
                    b.page = Page::Settings;
                    b.refresh_tools(cx);
                    cx.notify()
                })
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
                    .child("Trash is empty.")
            } else {
                div()
                    .debug_selector(|| "trash-instructions".into())
                    .text_color(p.muted)
                    .mb_3()
                    .child("Restore a task to its previous period. Tasks stay here until restored.")
            })
            .children(self.tools.trash.iter().map(|(id, title)| {
                let id = *id;
                div()
                    .flex()
                    .items_center()
                    .py_2()
                    .border_b_1()
                    .border_color(p.line)
                    .child(div().flex_1().child(title.clone()))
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
            let body = body.when(self.calendars_supported(), |s| {
                s.child(heading("Calendars"))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .child(self.calendar_management(p, cx)),
                    )
                    .child(div().mt_4().border_t_1().border_color(p.line))
            });
            let daily = self.tools.daily;
            let startup = ui::segments(p).w_full().max_w(px(320.)).children(
                ["Horizons", "Today", "Inbox"].into_iter().map(|name| {
                    let label = if name == "Today" { "Today focus" } else { name };
                    setting_choice("Startup", label, self.tools.startup == name, p)
                        .on_click(cx.listener(move |b, _, _, cx| b.preference("startup", name, cx)))
                }),
            );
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
                    ui::secondary("backup-folder", "Open folder", p).on_click(cx.listener(
                        |b, _, _, cx| {
                            if let Ok(dir) = b.db.directory()
                                && let Ok(url) = url::Url::from_directory_path(dir)
                            {
                                cx.open_url(url.as_str())
                            }
                        },
                    )),
                );
            let backup_summary = "Bearing keeps the latest seven daily backups and all manual and safety copies on this device.";
            let backups = self
                .tools
                .files
                .iter()
                .enumerate()
                .map(|(idx, file)| {
                    let path = file.clone();
                    div()
                        .flex()
                        .items_center()
                        .py_1()
                        .border_b_1()
                        .border_color(p.line)
                        .child(div().flex_1().child(backup_label(&path)))
                        .child(
                            ui::secondary(("restore-copy", idx), "Restore…", p)
                                .text_color(p.accent)
                                .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                    b.open(Panel::RestoreBackup(path.clone()), e.position(), cx)
                                })),
                        )
                })
                .collect::<Vec<_>>();
            body.child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(heading("Startup"))
                    .child(
                        ui::secondary("getting-started", "Getting started", p)
                            .text_color(p.accent)
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.guide = true;
                                cx.notify()
                            })),
                    ),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .mb_2()
                    .child("Choose the view that opens when you launch Bearing."),
            )
            .child(startup)
            .map(|body| {
                #[cfg(target_os = "macos")]
                let body = {
                    let active = capture::shortcut_label();
                    let hint = if active == "Unavailable" {
                        "Shortcut unavailable. Choose another combination or try again."
                    } else {
                        "Open Quick Capture from any app while Bearing is running."
                    };
                    let shortcuts = ui::segments(p).w_full().max_w(px(320.)).children(
                        capture::SHORTCUTS
                            .into_iter()
                            .enumerate()
                            .map(|(i, label)| {
                                setting_choice("Quick Capture", label, active == label, p).on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        capture::set_shortcut(i as i32);
                                        cx.notify();
                                    },
                                ))
                            }),
                    );
                    use crate::cli_install::Status;
                    let cli = match &self.tools.cli {
                        Some(Status::Installed) => div()
                            .child(div().text_color(p.accent).child("✓ Installed at ~/.local/bin/bearing"))
                            .child(div().mt_1().text_color(p.muted).child(
                                "Try bearing --version in Terminal. If the command is missing, add this line to ~/.zshrc and open a new terminal."
                            ))
                            .child(div().mt_1().child(r#"export PATH="$HOME/.local/bin:$PATH""#)),
                        Some(Status::Unavailable(message)) => div().text_color(p.muted).child(message.clone()),
                        _ => div()
                            .child(div().text_color(p.muted).mb_2().child(
                                "Use Bearing in Terminal and automation tools. Creates a link at ~/.local/bin/bearing for your account."
                            ))
                            .child(ui::secondary("install-cli", "Install Command Line Tool", p)
                                .text_color(p.accent).bg(p.wash)
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.tools.cli = Some(Status::check(true));
                                    cx.notify();
                                }))),
                    };
                    body.child(div().mt_4().border_t_1().border_color(p.line))
                        .child(heading("Quick Capture"))
                        .child(div().text_color(p.muted).mb_2().child(hint))
                        .child(shortcuts)
                        .child(div().mt_4().border_t_1().border_color(p.line))
                        .child(heading("Command Line Tool"))
                        .child(cli)
                };
                body
            })
            .child(div().mt_4().border_t_1().border_color(p.line))
            .child(heading("Notifications"))
            .child(self.reminder_preferences(p, cx))
            .child(div().mt_4().border_t_1().border_color(p.line))
            .child(heading("Backups and recovery"))
            .child(div().text_color(p.muted).mb_2().child(backup_summary))
            .child(backup_actions)
            .when(
                !self.tools.export_status && !self.tools.note.is_empty(),
                |s| {
                    s.child(
                        div()
                            .my_2()
                            .text_color(p.accent)
                            .child(self.tools.note.clone()),
                    )
                },
            )
            .child(
                div()
                    .mt_4()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Available backups"),
            )
            .when(self.tools.files.is_empty(), |s| s.child("No backups yet."))
            .children(backups)
            .child(div().mt_4().border_t_1().border_color(p.line))
            .child(heading("About & Updates"))
            .child(self.update_settings(p, cx))
            .child(div().mt_4().border_t_1().border_color(p.line))
            .child(heading("Your data"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        ui::secondary("export", "Export Markdown, CSV and JSON", p)
                            .text_color(p.accent)
                            .on_click(cx.listener(|b, _, _, cx| b.run_job(Job::Export, cx))),
                    )
                    .child(
                        ui::secondary("trash", "Open Trash →", p)
                            .text_color(p.accent)
                            .on_click(cx.listener(|b, _, _, cx| {
                                b.page = Page::Trash;
                                b.refresh_tools(cx);
                                cx.notify()
                            })),
                    ),
            )
            .when(self.tools.export_status, |s| {
                s.child(
                    div()
                        .debug_selector(|| "export-status".into())
                        .my_2()
                        .text_color(p.accent)
                        .child(self.tools.note.clone()),
                )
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

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn backup_retries_even_after_render_advanced_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], true, w, cx));
    let path = dir.path().join("Snapshots");
    std::fs::write(&path, "unavailable").unwrap();
    // Render has already advanced the visible date when the timer fires.
    win.update(&mut app, |b, _, _| {
        b.tools.backup_day = Some(day - Duration::days(1));
    })
    .unwrap();
    app.run_until_parked();
    let tick = |app: &mut TestAppContext| {
        app.executor()
            .advance_clock(std::time::Duration::from_secs(60));
        app.run_until_parked();
    };
    tick(&mut app);
    win.update(&mut app, |b, _, _| assert!(b.error.is_some()))
        .unwrap();
    std::fs::remove_file(path).unwrap();
    tick(&mut app);
    win.update(&mut app, |b, _, _| assert!(b.error.is_none()))
        .unwrap();
    assert_eq!(db.snapshots().unwrap().len(), 1);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn restore_reloads_live_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    db.set("calendar_expanded", "off").unwrap();
    let backup = db.snapshot("manual").unwrap();
    db.set("calendar_expanded", "on").unwrap();
    db.set("guide", "seen").unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |b, _, cx| {
        assert!(b.calendar_expanded && !b.guide);
        b.page = Page::Settings;
        b.run_job(Job::Restore(backup), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, _| assert!(!b.calendar_expanded && b.guide))
        .unwrap();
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
fn calendar_settings_return_to_top_on_narrow_windows() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(420.)));
    cx.update(|w, cx| {
        board.update(cx, |b, cx| b.navigate_to(Page::Settings, w, cx));
        w.draw(cx).clear(cx);
        board.read(cx).tools.scroll.scroll_to_bottom();
        w.draw(cx).clear(cx);
        assert!(board.read(cx).tools.scroll.offset().y < px(0.));
        board.update(cx, |b, cx| b.navigate_to(Page::Day, w, cx));
        w.draw(cx).clear(cx);
        board.update(cx, |b, cx| b.open_calendar_settings(w, cx));
        w.draw(cx).clear(cx);
        let b = board.read(cx);
        assert!(b.page == Page::Settings);
        assert!(!b.external.visible);
    });
    let connect = cx.debug_bounds("calendar-connect").unwrap();
    let viewport = cx.update(|_, cx| board.read(cx).tools.scroll.bounds());
    assert!(
        connect.top() >= viewport.top() && connect.bottom() <= viewport.bottom(),
        "{connect:?} outside {viewport:?}"
    );
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn failed_reload_after_restore_blocks_stale_edits() {
    let dir = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(dir.path(), false, today).unwrap();
    db.set("daily", "off").unwrap();
    let backup = db.snapshot("manual").unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    win.update(&mut app, |b, _, cx| {
        b.create_task(
            "Pre-restore".into(),
            Placement::new(Horizon::Inbox, today),
            None,
            Schedule::default(),
            cx,
        );
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        assert_eq!(b.items.len(), 1);
        assert!(b.commands.can_undo());
        b.open_inbox(w, cx);
        b.capture
            .update(cx, |input, cx| input.set_value("Keep on failure", w, cx));
        b.page = Page::Settings;
        b.sync_capture(today, w, cx);
        b.request_restore(dir.path().join("missing.db"), cx);
        assert!(matches!(b.drafts.review, Some(drafts::Review::Restore(_))));
        b.confirm_discard(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(b.commands.can_undo() && !b.busy());
        assert_eq!(b.items.len(), 1);
        assert_eq!(b.db.snapshots().unwrap(), std::slice::from_ref(&backup));
        assert_eq!(b.draft_count(cx), 1);
        b.tools.fail_reload = true;
        b.request_restore(backup, cx);
        b.confirm_discard(cx);
    })
    .unwrap();
    app.run_until_parked();
    let generation = |b: &Board| b.db.generation().unwrap();
    let (token, copies) = win
        .update(&mut app, |b, _, cx| {
            assert!(b.db.load().unwrap().is_empty());
            assert_eq!(b.draft_count(cx), 0);
            let copies = b.db.snapshots().unwrap();
            assert_eq!(copies.len(), 2);
            assert!(
                b.busy() && b.operations.recovery().is_some(),
                "{}",
                b.tools.note
            );
            assert!(b.items.is_empty() && !b.commands.can_undo());
            b.tools.fail_reload = true;
            b.run_job(Job::Retry(Recovery::Restore), cx);
            (generation(b), copies)
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(b.busy() && b.operations.recovery().is_some());
        b.run_job(Job::Retry(Recovery::Restore), cx);
        b.run_job(Job::Retry(Recovery::Restore), cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        assert!(!b.busy() && b.operations.recovery().is_none());
        assert!(b.items.is_empty() && !b.commands.can_undo());
        assert_eq!(generation(b), token);
        assert_eq!(b.db.snapshots().unwrap(), copies);
        assert!(b.can_quit(cx));
    })
    .unwrap();
    drop(app);
    let db = Workspace::open(dir.path(), false, today).unwrap();
    assert!(db.load().unwrap().is_empty());
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn replacement_rejects_pending_calendar_results_without_forgetting_sources() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    win.update(&mut app, |b, _, _| {
        b.external.visible = true;
        b.external.selected = vec!["sample-work".into()];
        let ticket = b.external.begin(day);
        b.external.apply(ticket, Ok(crate::external::demo(day)));
        assert!(!b.external.events(day).is_empty());
        let pending = b.external.begin(day);
        b.require_reload(Recovery::Restore);
        b.external.apply(pending, Ok(crate::external::demo(day)));
        assert!(b.external.events(day).is_empty());
        assert!(!b.external.loading);
        assert_eq!(b.external.selected, ["sample-work"]);
    })
    .unwrap();
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn settings_choices_require_activation_and_backups_toggle() {
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    fn activate(cx: &mut VisualTestContext, key: &str) {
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
    cx.simulate_resize(size(px(480.), px(1100.)));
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
