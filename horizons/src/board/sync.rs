//! Experimental sync with a personal server, for demo profiles only.
//!
//! The network runs on a worker thread. A change from another device waits here
//! until nobody is editing, like a write from the command line.
use super::*;
use crate::report::Operation;
use crate::sync_client::{self, Connection, Failure, Offer};
use bearing_core::{
    ErrorKind,
    sync::{Error, Message, Restore},
};
use bearing_ipc::Refusal;
use std::time::{Duration as Wait, Instant};

mod settings;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod tests;

/// How often to look for local edits, which are then sent at once.
const LOOK: Wait = Wait::from_secs(3);
/// How often to ask the server for changes from other devices.
const ASK: Wait = Wait::from_secs(30);

#[derive(Default)]
pub(super) struct State {
    /// The profile folder. Unset where sync is not available.
    dir: Option<std::path::PathBuf>,
    connection: Option<Connection>,
    status: Status,
    form: Option<Form>,
    /// A sync or a connection attempt is using the network.
    working: bool,
    asked: Option<Instant>,
    /// Changes from other devices that wait for an edit to finish.
    waiting: Option<Message>,
    /// Ignore the result of work that started for an earlier connection.
    epoch: u64,
}

impl State {
    /// Why the settings form could not connect.
    pub(super) fn form_error(&self) -> Option<String> {
        self.form.as_ref().and_then(|f| f.error.clone())
    }
}

#[derive(Default)]
enum Status {
    #[default]
    New,
    Synced(chrono::NaiveDateTime),
    Waiting,
    Offline,
    Failed(String),
    /// The server's planner would replace this one.
    Confirm(Connection, Box<Offer>),
    Restored,
    /// The restored backup has no record of sync.
    Unknown,
}

struct Form {
    address: Entity<InputState>,
    key: Entity<InputState>,
    error: Option<String>,
}

impl Board {
    pub(crate) fn start_sync(
        &mut self,
        dir: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.demo {
            return;
        }
        self.sync.dir = Some(dir.to_owned());
        self.sync.connection = Connection::load(dir);
        cx.observe_window_activation(window, |b, w, cx| {
            if w.is_window_active() {
                b.sync_now(cx);
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |b, cx| b.sync_tick(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
    }

    fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.sync.asked = None;
        self.sync_tick(cx);
    }

    fn sync_tick(&mut self, cx: &mut Context<Self>) {
        if self.sync.working || self.operations.recovery().is_some() {
            return;
        }
        if let Some(message) = self.sync.waiting.take() {
            self.receive_sync(message, cx);
            return;
        }
        let Some(connection) = self.sync.connection.clone() else {
            return;
        };
        // These wait for a decision in Settings.
        if matches!(
            self.sync.status,
            Status::Restored | Status::Unknown | Status::Confirm(..)
        ) {
            return;
        }
        let due = self.sync.asked.is_none_or(|at| at.elapsed() >= ASK);
        // While the server is away, asking twice a minute is enough.
        let away = matches!(self.sync.status, Status::Offline | Status::Failed(_));
        if away && !due {
            return;
        }
        let db = self.db.clone();
        self.sync_work(
            cx,
            move || {
                if !due && !db.sync_pending()? {
                    return Ok(None);
                }
                sync_client::round(&db, &connection).map(Some)
            },
            |b, result, cx| match result {
                Ok(None) => {}
                Ok(Some(changes)) => {
                    b.sync.asked = Some(Instant::now());
                    match changes {
                        Some(message) => b.receive_sync(message, cx),
                        None => b.sync.status = Status::Synced(local_time()),
                    }
                }
                Err(failure) => {
                    b.sync.asked = Some(Instant::now());
                    b.sync_failed(failure);
                }
            },
        );
    }

    /// Run a blocking job, and drop its result if the connection changed.
    fn sync_work<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T, Failure>, &mut Context<Self>) + 'static,
    ) {
        self.sync.working = true;
        let epoch = self.sync.epoch;
        let job = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |b, cx| {
                b.sync.working = false;
                if b.sync.epoch == epoch {
                    done(b, result, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sync_failed(&mut self, failure: Failure) {
        self.sync.status = match failure {
            Failure::Offline => Status::Offline,
            Failure::Key => Status::Failed("The server did not accept the key.".into()),
            Failure::Version => Status::Failed(
                "The server runs a different version of sync. Update Bearing and the server."
                    .into(),
            ),
            Failure::Refused => {
                Status::Failed("The server could not complete the sync. Check its log.".into())
            }
            Failure::OtherServer => Status::Failed(
                "This address now leads to a different server. Turn off sync, then set it up again."
                    .into(),
            ),
            Failure::Profile(Error::Restored) => Status::Restored,
            Failure::Profile(Error::NotEnabled) => Status::Unknown,
            Failure::Profile(error) => {
                self.record_problem(Operation::Sync, Some(ErrorKind::Storage));
                Status::Failed(error.to_string())
            }
        };
    }

    /// Show changes from other devices, or keep them until editing ends.
    fn receive_sync(&mut self, message: Message, cx: &mut Context<Self>) {
        if self.begin_ipc(true, cx).is_err() {
            self.sync.waiting = Some(message);
            self.sync.status = Status::Waiting;
            cx.notify();
            return;
        }
        let db = self.db.clone();
        let job = cx.background_executor().spawn(async move {
            let received = db.sync_receive(&message)?;
            Ok::<_, Error>((received, db.refreshed()))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |b, cx| {
                match result {
                    Ok((received, planner)) => {
                        b.commands.forget(&received);
                        b.sync.status = Status::Synced(local_time());
                        // Joining two edits can make a change of its own.
                        b.sync.asked = None;
                        b.show_planner(planner, cx);
                    }
                    Err(error) => b.sync_failed(error.into()),
                }
                b.operations.finish();
                cx.notify();
            });
        })
        .detach();
    }

    fn show_planner(
        &mut self,
        planner: Result<bearing_core::workspace::Refreshed, bearing_core::WorkspaceError>,
        cx: &mut Context<Self>,
    ) {
        match planner {
            Ok(planner) => {
                self.period_notes = planner.period_notes;
                self.adopt(planner.items, planner.projects, cx);
            }
            // The commit is durable. Block edits against the old view.
            Err(e) => {
                self.record_problem(Operation::Reload, Some(e.kind()));
                self.require_reload(super::settings::Recovery::External)
            }
        }
    }

    fn connect_sync(&mut self, connection: Connection, cx: &mut Context<Self>) {
        if self.sync.working {
            return;
        }
        let target = connection.clone();
        let db = self.db.clone();
        self.sync_work(
            cx,
            move || {
                let offer = sync_client::offer(&target)?;
                let member = db.sync_server()?.as_ref() == Some(&offer.server);
                // An empty server takes this planner, and a known one goes on.
                let replaces = !member && offer.planner.is_some();
                if !member && !replaces {
                    db.sync_offer(&offer.server)?;
                }
                let content = replaces && db.has_content()?;
                Ok((offer, replaces, content))
            },
            |b, result, cx| match result {
                Ok((offer, true, true)) => {
                    b.sync.form = None;
                    b.sync.status = Status::Confirm(connection, Box::new(offer));
                }
                Ok((offer, true, false)) => b.replace_from_sync(connection, offer, cx),
                Ok(_) => b.sync_joined(connection, cx),
                Err(failure) => {
                    b.sync_failed(failure);
                    if let Some(form) = &mut b.sync.form {
                        let error = match std::mem::take(&mut b.sync.status) {
                            Status::Failed(error) => error,
                            _ => {
                                "Cannot reach the server. Check the address and that it is running."
                                    .into()
                            }
                        };
                        form.error = Some(error);
                    }
                }
            },
        );
        cx.notify();
    }

    fn sync_joined(&mut self, connection: Connection, cx: &mut Context<Self>) {
        self.sync.form = None;
        self.sync.waiting = None;
        self.sync.status = Status::New;
        let saved = self.sync.dir.as_ref().map(|dir| connection.save(dir));
        self.sync.connection = Some(connection);
        if let Some(Err(_)) = saved {
            self.record_problem(Operation::Sync, None);
            self.error = Some("Sync is on, but it has to be set up again after a restart.".into());
        }
        self.sync_now(cx);
    }

    /// Use the server's planner here. Undo cannot reach across this, but the
    /// safety copy can.
    fn replace_from_sync(&mut self, connection: Connection, offer: Offer, cx: &mut Context<Self>) {
        if let Err(reason) = self.begin_ipc(true, cx) {
            self.error = Some(
                match reason {
                    Refusal::Editing => "Finish or discard your open edits, then try again.",
                    _ => "Wait for the current operation to finish, then try again.",
                }
                .into(),
            );
            self.sync.status = Status::Confirm(connection, Box::new(offer));
            cx.notify();
            return;
        }
        let db = self.db.clone();
        let job = cx.background_executor().spawn(async move {
            if let Some(planner) = &offer.planner {
                db.sync_replace(&offer.server, planner)?;
            }
            Ok::<_, Error>(db.refreshed())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |b, cx| {
                match result {
                    Ok(planner) => {
                        b.commands.clear_history();
                        b.show_planner(planner, cx);
                        b.sync_joined(connection, cx);
                    }
                    Err(error) => b.sync_failed(error.into()),
                }
                b.operations.finish();
                cx.notify();
            });
        })
        .detach();
    }

    fn rejoin_sync(&mut self, choice: Restore, cx: &mut Context<Self>) {
        self.sync.waiting = None;
        match self.db.sync_rejoin(choice) {
            Ok(()) => {
                self.sync.status = Status::New;
                self.sync_now(cx);
            }
            Err(error) => self.sync_failed(error.into()),
        }
        cx.notify();
    }

    /// Stop using the network. The record of sync stays, so that setting it up
    /// again with the same server carries on from here.
    fn turn_off_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = &self.sync.dir
            && Connection::forget(dir).is_err()
        {
            self.record_problem(Operation::Sync, None);
            self.error = Some("Could not remove the saved server. Try again.".into());
            cx.notify();
            return;
        }
        self.sync = State {
            dir: self.sync.dir.take(),
            working: self.sync.working,
            epoch: self.sync.epoch + 1,
            ..State::default()
        };
        cx.notify();
    }
}
