//! Check and download releases. The user decides when to open a verified package.
mod download;
pub(crate) mod github;
mod preferences;
mod verify;

use crate::{board::Board, report::Operation};
use gpui_kit::Context;
use preferences::Preferences;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(crate) fn signed() -> bool {
    verify::signed()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Default)]
pub(crate) struct Updates {
    pub prefs: Preferences,
    pub download: Download,
    pub checking: bool,
    pub message: Option<String>,
}

impl Updates {
    fn load_preferences(&mut self, mut prefs: Preferences) {
        if self.download.busy() {
            // A different profile can refresh the shared cache during a transfer.
            prefs.release = self.prefs.release.take();
        } else if self.prefs.release != prefs.release {
            self.download = Download::Idle;
        }
        self.prefs = prefs;
    }

    pub fn snoozed(&self) -> bool {
        self.prefs.snoozed(now())
    }

    fn change(&mut self, edit: impl FnOnce(&mut Preferences)) {
        let mut prefs = Preferences::load();
        edit(&mut prefs);
        self.message = prefs.save().err();
        if self.message.is_none() {
            self.load_preferences(prefs);
        }
    }

    fn finish(&mut self, result: Result<Option<github::Release>, String>, manual: bool) {
        self.checking = false;
        match result {
            Ok(release) => {
                // The user may have changed preferences while GitHub was responding.
                let mut prefs = Preferences::load();
                prefs.last_checked = Some(now());
                prefs.release = release;
                self.load_preferences(prefs);
                let error = self.prefs.save().err();
                if manual {
                    self.message = error.or_else(|| {
                        self.prefs
                            .release
                            .is_none()
                            .then(|| "Bearing is up to date.".into())
                    });
                }
            }
            Err(error) if manual => self.message = Some(error),
            Err(_) => {}
        }
    }
}

impl Board {
    pub(crate) fn start_updates(&mut self, cx: &mut Context<Self>) {
        self.run_update_check(false, cx);
    }

    pub(crate) fn toggle_updates(&mut self, cx: &mut Context<Self>) {
        let automatic = !self.updates.prefs.automatic;
        self.updates.change(|prefs| prefs.automatic = automatic);
        cx.notify();
    }

    pub(crate) fn snooze_update(&mut self, cx: &mut Context<Self>) {
        self.updates.change(|prefs| prefs.snooze(now()));
        cx.notify();
    }

    pub(crate) fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.run_update_check(true, cx);
    }

    fn run_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.updates.checking || self.updates.download.busy() {
            return;
        }
        self.updates.load_preferences(Preferences::load());
        let started = now();
        if !manual && !self.updates.prefs.due(started) {
            return;
        }
        self.updates.prefs.record_attempt(started);
        // Avoid repeating background requests if we cannot persist the throttle.
        if self.updates.prefs.save().is_err() && !manual {
            return;
        }
        self.updates.checking = true;
        self.updates.message = None;
        let task = cx.background_executor().spawn(async { github::check() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                if result.is_err() {
                    board.record_problem(Operation::UpdateCheck, None);
                }
                board.updates.finish(result, manual);
                cx.notify();
            });
        })
        .detach();
        if manual {
            cx.notify();
        }
    }
}

#[derive(Default)]
pub(crate) enum Download {
    #[default]
    Idle,
    Running {
        received: u64,
        total: Option<u64>,
        cancel: Arc<AtomicBool>,
    },
    Cancelling,
    Failed(String),
    Ready(verify::Package),
    Opening,
}

impl Download {
    pub(crate) fn busy(&self) -> bool {
        matches!(
            self,
            Self::Running { .. } | Self::Cancelling | Self::Opening
        )
    }

    fn cancel(&mut self) {
        if let Self::Running { cancel, .. } = self {
            cancel.store(true, Ordering::Relaxed);
            *self = Self::Cancelling;
        }
    }

    fn finish(&mut self, result: Result<verify::Package, String>) {
        *self = match result {
            _ if matches!(self, Self::Cancelling) => Self::Idle,
            Ok(package) => Self::Ready(package),
            Err(message) => Self::Failed(message),
        };
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        self.download.cancel();
    }
}

impl Board {
    pub(crate) fn download_update(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.updates.checking || self.updates.download.busy() {
            return;
        }
        let Some((_, url)) = self
            .updates
            .prefs
            .release
            .as_ref()
            .filter(|release| release.valid())
            .and_then(|release| release.downloads.get(index))
        else {
            return;
        };
        let url = url.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.updates.download = Download::Running {
            received: 0,
            total: None,
            cancel: cancel.clone(),
        };
        self.updates.message = None;
        cx.notify();
        let (tx, rx) = async_channel::bounded(1);
        let task = cx.background_executor().spawn(async move {
            download::run(&url, &cancel, move |received, total| {
                let _ = tx.try_send((received, total));
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok((received, total)) = rx.recv().await {
                if this
                    .update(cx, |board, cx| {
                        if let Download::Running {
                            received: count,
                            total: size,
                            ..
                        } = &mut board.updates.download
                        {
                            *count = received;
                            *size = total;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                // Cancelling is not a fault.
                if result.is_err() && !matches!(board.updates.download, Download::Cancelling) {
                    board.record_problem(Operation::UpdateDownload, None);
                }
                board.updates.download.finish(result);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_download(&mut self, cx: &mut Context<Self>) {
        self.updates.download.cancel();
        cx.notify();
    }

    pub(crate) fn reveal_download(&self, cx: &mut Context<Self>) {
        if let Download::Ready(package) = &self.updates.download {
            cx.reveal_path(&package.path);
        }
    }

    pub(crate) fn open_download(&mut self, cx: &mut Context<Self>) {
        let Download::Ready(package) = &self.updates.download else {
            return;
        };
        if self.updates.checking {
            return;
        }
        let package = package.clone();
        self.updates.download = Download::Opening;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { package.recheck().map(|()| package) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |board, cx| {
                if let Ok(package) = &result {
                    cx.open_with_system(&package.path);
                }
                board.updates.download.finish(result);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_keeps_the_release_visible_until_the_worker_returns() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut state = Updates::default();
        state.prefs.release = Some(github::Release {
            version: "1.0.0".into(),
            notes: String::new(),
            downloads: vec![],
        });
        state.download = Download::Running {
            received: 0,
            total: None,
            cancel: cancel.clone(),
        };
        state.download.cancel();
        state.load_preferences(Preferences::default());
        assert!(state.prefs.release.is_some());
        assert!(cancel.load(Ordering::Relaxed));
        assert!(state.download.busy());
        state.download.finish(Err("Cancelled".into()));
        assert!(matches!(state.download, Download::Idle));
    }

    #[test]
    fn only_manual_failures_are_visible() {
        let mut state = Updates::default();
        state.checking = true;
        state.finish(Err("Offline".into()), false);
        assert!(!state.checking);
        assert!(state.message.is_none());
        state.finish(Err("Offline".into()), true);
        assert_eq!(state.message.as_deref(), Some("Offline"));
        state.change(|prefs| prefs.automatic = false);
        state.finish(Ok(None), true);
        assert!(!Preferences::load().automatic);
        assert!(Preferences::load().last_checked.is_some());
        assert_eq!(state.message.as_deref(), Some("Bearing is up to date."));
    }
}
