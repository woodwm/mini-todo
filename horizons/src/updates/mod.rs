//! The desktop app only checks for releases. Downloads go through the browser.
pub(crate) mod github;
mod preferences;

use crate::board::Board;
use gpui_kit::Context;
use preferences::Preferences;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Default)]
pub(crate) struct Updates {
    pub prefs: Preferences,
    pub checking: bool,
    pub message: Option<String>,
}

impl Updates {
    pub fn snoozed(&self) -> bool {
        self.prefs.snoozed(now())
    }

    fn change(&mut self, edit: impl FnOnce(&mut Preferences)) {
        let mut prefs = Preferences::load();
        edit(&mut prefs);
        self.message = prefs.save().err();
        if self.message.is_none() {
            self.prefs = prefs;
        }
    }

    fn finish(&mut self, result: Result<Option<github::Release>, String>, manual: bool) {
        self.checking = false;
        match result {
            Ok(release) => {
                // The user may have changed preferences while GitHub was responding.
                self.prefs = Preferences::load();
                self.prefs.last_checked = Some(now());
                self.prefs.release = release;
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
        if self.updates.checking {
            return;
        }
        self.updates.prefs = Preferences::load();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_manual_failures_are_visible() {
        let mut state = Updates {
            checking: true,
            ..Updates::default()
        };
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
