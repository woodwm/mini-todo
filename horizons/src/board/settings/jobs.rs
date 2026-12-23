use super::*;
use crate::report::Operation;

pub(in crate::board) enum Job {
    Retry(Recovery),
    Backup,
    Export,
    Restore(PathBuf),
}

impl Board {
    pub(in crate::board) fn run_job(&mut self, job: Job, cx: &mut Context<Self>) {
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
            self.tools.reveal.set(Some(Reveal::Export));
        }
        let operation = match job {
            Job::Retry(_) => Operation::Reload,
            Job::Backup => Operation::Backup,
            Job::Export => Operation::Export,
            Job::Restore(_) => Operation::Restore,
        };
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
                                    theme::Choice::parse(profile.theme.as_deref()).apply(cx);
                                    b.ensure_valid_page();
                                    b.operations.reloaded();
                                    b.reload_reminders(cx);
                                }
                                Err(error) => {
                                    b.record_problem(Operation::Reload, Some(error.kind()));
                                    b.tools.note = error.to_string();
                                    cx.notify();
                                    return;
                                }
                            }
                        }
                        b.tools.note = message;
                    }
                    Err(e) => {
                        b.record_problem(operation, Some(e.kind()));
                        b.tools.note = format!("Could not complete operation. {e}");
                    }
                }
                b.refresh_tools(cx);
                if b.tools.export_status && b.page == Page::Settings {
                    b.tools.reveal.set(Some(Reveal::Export));
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
