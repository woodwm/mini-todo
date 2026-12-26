use super::*;
#[cfg(target_os = "macos")]
use crate::notifications;
use crate::report::Operation;
use bearing_core::reminders::{Alert, Reminders};

#[derive(Default)]
pub(super) struct State {
    pub(super) rules: Reminders,
    pub(super) message: Option<String>,
    pub(super) controls: reminder_ui::Controls,
    cards: reminder_cards::Cards,
    status: &'static str,
    pub(super) next: i64,
    active: bool,
    timer: Option<Task<()>>,
    #[cfg(not(target_os = "macos"))]
    sending: std::collections::HashSet<String>,
}

impl Board {
    pub(super) fn notification_status(&self) -> &'static str {
        if self.demo {
            return "Unavailable";
        }
        #[cfg(target_os = "macos")]
        {
            notifications::status()
        }
        #[cfg(not(target_os = "macos"))]
        {
            "While Bearing is running"
        }
    }

    pub(super) fn request_notifications(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if !self.demo {
            notifications::request();
        }
        cx.notify();
    }

    pub(super) fn notification_settings(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os="macos")]
        cx.open_url("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=com.woodwm.horizons");
        cx.notify();
    }

    fn using_system(&self) -> bool {
        self.reminders.rules.system
            && !self.demo
            && self.notification_status() != "Denied"
            && self.notification_status() != "Unavailable"
    }

    pub(super) fn test_notification(&mut self, cx: &mut Context<Self>) {
        self.reminders.message = None;
        let alert = Alert {
            key: String::new(),
            id: 0,
            title: "Bearing".into(),
            body: "Your test reminder is ready.".into(),
            at: Local::now().timestamp(),
        };
        if self.using_system() {
            #[cfg(target_os = "macos")]
            if self.notification_status() == "Allowed" {
                notifications::test(self.reminders.rules.sound);
            } else {
                self.reminders.message = Some("Allow notifications first, then try again.".into());
            }
            #[cfg(not(target_os = "macos"))]
            self.send_desktop(alert, cx);
        } else if !self.show_card(alert, cx) {
            self.reminders.message =
                Some("Could not show a reminder. Close another card and retry.".into());
        }
        cx.notify();
    }

    pub(super) fn edit_reminders(
        &mut self,
        edit: impl FnOnce(&mut Reminders),
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let mut rules = self.reminders.rules.clone();
        edit(&mut rules);
        let activating = rules.enabled && !self.reminders.rules.enabled;
        if activating && let Err(error) = rules.inherit(&self.db) {
            self.record_problem(Operation::Reminders, None);
            self.error = Some(error);
            cx.notify();
            return;
        }
        if let Err(error) = rules.save(&self.db) {
            self.record_problem(Operation::Reminders, None);
            self.error = Some(format!("Could not save reminders: {error}"));
        } else {
            let switching = rules.system && !self.reminders.rules.system;
            self.reminders.rules = rules;
            self.reminders.message = None;
            if self.reminders.rules.enabled
                && self.reminders.rules.system
                && (activating || switching)
                && self.notification_status() == "Not requested"
            {
                self.request_notifications(cx);
            }
            self.sync_reminders(cx);
        }
        cx.notify();
    }

    pub(crate) fn start_reminders(&mut self, cx: &mut Context<Self>) {
        self.reminders.active = true;
        self.reload_reminders(cx);
        cx.on_release(|b, cx| b.reminders.cards.retain(cx, |_| false))
            .detach();
    }

    fn reminder_timer(&mut self, cx: &mut Context<Self>) {
        if !self.reminders.rules.enabled {
            self.reminders.timer = None;
            return;
        }
        if self.reminders.timer.is_some() {
            return;
        }
        self.reminders.timer = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                if weak
                    .update(cx, |board, cx| board.poll_reminders(cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    pub(super) fn reload_reminders(&mut self, cx: &mut Context<Self>) {
        self.reminders.rules = Reminders::load(&self.db);
        self.reminders.controls = Default::default();
        self.reminders.cards.retain(cx, |_| false);
        self.sync_reminders(cx);
    }

    pub(super) fn reminder_items_changed(&mut self, cx: &mut Context<Self>) {
        if !self.reminders.active || !self.reminders.rules.enabled {
            return;
        }
        match self.reminders.rules.inherit(&self.db) {
            Ok(true) => self.persist_receipts(),
            Err(e) => {
                self.record_problem(Operation::Reminders, None);
                self.error = Some(format!("Could not refresh reminders: {e}"));
            }
            _ => {}
        }
        self.sync_reminders(cx);
    }

    fn persist_receipts(&mut self) {
        if let Err(e) = self.reminders.rules.save(&self.db) {
            self.record_problem(Operation::Reminders, None);
            self.error = Some(format!("Could not save reminders: {e}"));
        }
    }

    /// True once a card is requested. Callers may mark the alert delivered
    /// straight away: a window that fails to open makes it due again.
    fn show_card(&mut self, alert: Alert, cx: &mut Context<Self>) -> bool {
        let board = cx.weak_entity();
        let retry = alert.clone();
        self.reminders.cards.show(alert, cx, move |opened, cx| {
            let _ = board.update(cx, |b, cx| b.card_opened(opened, &retry, cx));
        })
    }

    fn card_opened(&mut self, opened: bool, alert: &Alert, cx: &mut Context<Self>) {
        if opened {
            #[cfg(target_os = "macos")]
            if self.reminders.rules.sound {
                notifications::play_sound();
            }
            return;
        }
        if alert.key.is_empty() {
            self.reminders.message = Some("Could not show a reminder. Try again.".into());
        } else {
            self.reminders.rules.snooze(&alert.key, alert.at);
            self.persist_receipts();
            self.reminders.next = Local::now().timestamp() + 3;
        }
        cx.notify();
    }

    fn sync_reminders(&mut self, cx: &mut Context<Self>) {
        if !self.reminders.active {
            return;
        }
        self.reminder_timer(cx);
        let now = Local::now().timestamp();
        let rules = &self.reminders.rules;
        self.reminders.cards.retain(cx, |key| {
            rules.enabled && (key.is_empty() || rules.matches(self.planner.items(), key).is_some())
        });
        let alerts = rules.plan(self.planner.items(), now);
        self.reminders.next = alerts
            .iter()
            .find(|a| a.at > now)
            .map_or(now + 60, |a| a.at.min(now + 60));
        self.reminders.status = self.notification_status();
        #[cfg(target_os = "macos")]
        if !self.demo {
            if rules.enabled && self.using_system() {
                if self.reminders.status == "Allowed" {
                    notifications::retain_tasks(
                        &self
                            .planner
                            .items()
                            .iter()
                            .filter(|item| !item.done)
                            .map(|item| item.id)
                            .collect::<Vec<_>>(),
                    );
                    notifications::sync(&alerts, rules.sound);
                    return;
                }
                if self.reminders.status == "Checking" {
                    return;
                }
            }
            notifications::sync(&[], false);
            notifications::retain_tasks(&[]);
        }
        let mut changed = false;
        for alert in alerts.into_iter().take_while(|a| a.at <= now).take(4) {
            #[cfg(not(target_os = "macos"))]
            if self.using_system() {
                self.send_desktop(alert, cx);
                continue;
            }
            if !self.show_card(alert.clone(), cx) {
                self.reminders.next = now + 3;
                break;
            }
            self.reminders.rules.mark(self.planner.items(), &alert);
            changed = true;
        }
        if changed {
            self.persist_receipts();
            self.reminders.next = now + 1;
        }
    }

    fn poll_reminders(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.drafts.review.is_some() || self.document_saving() {
            return;
        }
        let now = Local::now().timestamp();
        if let Some((action, key)) = self.reminders.cards.pop() {
            self.reminder_action(&action, &key, cx);
            self.reminders.next = 0;
            return;
        }
        #[cfg(target_os = "macos")]
        if !self.demo {
            if let Some((action, key)) = notifications::poll() {
                self.reminder_action(&action, &key, cx);
                return;
            }
            if self.reminders.status != self.notification_status() {
                self.reminders.next = 0;
                cx.notify();
            }
            if now >= self.reminders.next {
                notifications::refresh();
            }
        }
        if now >= self.reminders.next || now + 60 < self.reminders.next {
            self.sync_reminders(cx);
        }
    }

    fn reminder_action(&mut self, action: &str, key: &str, cx: &mut Context<Self>) {
        let now = Local::now().timestamp();
        if action == "failed" && key.is_empty() {
            self.reminders.message = Some("Could not send test notification.".into());
            cx.notify();
            return;
        }
        let Some(id) = self.reminders.rules.matches(self.planner.items(), key) else {
            return;
        };
        match action {
            "complete" => self.write(Change::Complete(id, true), cx),
            "open" => {
                // A task/property creation form holds uncommitted input. Never
                // replace that form with an inspector on a notification click.
                if self.editors.blocks_external_writes()
                    && !matches!(self.editors.panel(), None | Some(Panel::Inspect(..)))
                {
                    self.error = Some(format!(
                        "Reminder for {}. Finish editing before opening it.",
                        self.item(id).title
                    ));
                    cx.notify();
                    return;
                }
                let window = self.window;
                cx.defer(move |cx| {
                    cx.activate(true);
                    let _ = window.update(cx, |_, w, _| w.activate_window());
                });
                self.open(Panel::Inspect(id, None), point(px(80.), px(90.)), cx);
            }
            "snooze" | "5" | "10" | "30" | "60" => {
                let minutes = action.parse::<i64>().unwrap_or(10);
                self.edit_reminders(|r| r.snooze(key, now + minutes * 60), cx);
            }
            "delivered" | "failed" => {
                let due = self
                    .reminders
                    .rules
                    .plan(self.planner.items(), now)
                    .into_iter()
                    .find(|a| a.key == key && a.at <= now);
                if let Some(alert) = due
                    && (action == "delivered" || self.show_card(alert.clone(), cx))
                {
                    self.reminders.rules.mark(self.planner.items(), &alert);
                    self.persist_receipts();
                }
            }
            _ => {}
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn send_desktop(&mut self, alert: Alert, cx: &mut Context<Self>) {
        if !self.reminders.sending.insert(alert.key.clone()) {
            return;
        }
        let sound = self.reminders.rules.sound;
        let task = cx.background_executor().spawn(async move {
            let mut notification = notify_rust::Notification::new();
            notification.summary(&alert.title).body(&alert.body);
            #[cfg(target_os = "windows")]
            {
                notification.app_id("com.woodwm.horizons");
                if sound {
                    notification.sound_name("Reminder");
                }
            }
            #[cfg(not(target_os = "windows"))]
            notification
                .appname("Bearing")
                .hint(notify_rust::Hint::SuppressSound(!sound));
            (notification.show().is_ok(), alert)
        });
        cx.spawn(async move |weak, cx| {
            let (ok, alert) = task.await;
            let _ = weak.update(cx, |b, cx| {
                b.reminders.sending.remove(&alert.key);
                // Drain bursts in small batches without waiting a full minute.
                if ok {
                    b.reminders.next = 0;
                }
                if alert.key.is_empty() {
                    if !ok {
                        b.show_card(alert, cx);
                    }
                } else {
                    b.reminder_action(if ok { "delivered" } else { "failed" }, &alert.key, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn reminder_delivery_snooze_and_completion_use_the_same_task() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    let id = db
        .commit(Change::Create {
            title: "Review the plan".into(),
            parent: None,
            project: None,
            place: Placement::new(Horizon::Inbox, today_date()),
            schedule: Schedule::default(),
        })
        .unwrap()
        .created
        .unwrap();
    let now = Local::now().timestamp();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win =
        app.add_window(|w, cx| Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx));
    win.update(&mut app, |b, _, cx| {
        b.reminders.active = true;
        b.edit_reminders(
            |r| {
                r.enabled = true;
                r.sound = false;
                r.set_custom(id, Some(now));
            },
            cx,
        );
        // A second pass while the window is still opening must not request another.
        b.sync_reminders(cx);
    })
    .unwrap();
    app.run_until_parked();
    let key = win
        .update(&mut app, |b, _, cx| {
            // The card appears once, stays open and records delivery in the profile.
            assert_eq!(cx.windows().len(), 2);
            b.sync_reminders(cx);
            assert_eq!(cx.windows().len(), 2);
            assert!(Reminders::load(&db).plan(b.planner.items(), now).is_empty());
            let mut saved = Reminders::default();
            saved.enabled = true;
            saved.set_custom(id, Some(now));
            let alert = saved.plan(b.planner.items(), now)[0].clone();
            // A card that fails to open is due again.
            b.card_opened(false, &alert, cx);
            assert_eq!(Reminders::load(&db).plan(b.planner.items(), now).len(), 1);
            let key = alert.key;
            b.reminder_action("snooze", &key, cx);
            b.reminder_action("delivered", &key, cx);
            assert!(Reminders::load(&db).plan(b.planner.items(), now)[0].at >= now + 600);
            b.reminder_action("open", &key, cx);
            assert!(matches!(b.editors.panel(), Some(Panel::Inspect(task,_)) if *task==id));
            key
        })
        .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| b.reminder_action("complete", &key, cx))
        .unwrap();
    app.run_until_parked();
    let items = db.load().unwrap();
    assert!(items.iter().any(|i| i.id == id && i.done));
    assert!(Reminders::load(&db).plan(&items, now).is_empty());
    win.update(&mut app, |b, _, cx| {
        assert_eq!(cx.windows().len(), 1);
        b.reminder_action("complete", &key, cx);
        assert!(!b.busy());
    })
    .unwrap();
}
