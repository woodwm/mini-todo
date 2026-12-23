//! Wayland has no key grabs. The desktop's GlobalShortcuts portal owns the keys: it may ask
//! the user, and it may assign keys other than the ones Bearing prefers.
use super::global::{Event, Hotkey};
use super::{Choice, Platform, Shortcut};
use ashpd::{
    AppID,
    desktop::{
        CreateSessionOptions, Session,
        global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
    },
    zbus,
};
use async_channel::{Receiver, Sender};
use futures_util::StreamExt;
use gpui_kit::{App, BackgroundExecutor};

const PREFIX: &str = "quick-capture-";

struct Portal(Sender<(Choice, bool)>);

impl Hotkey for Portal {
    fn set(&self, choice: Choice, persist: bool) {
        let _ = self.0.try_send((choice, persist));
    }

    fn stop(&mut self) {
        // The portal closes the session when the connection goes, as the process exits.
        self.0.close();
    }
}

pub(super) fn start(events: Sender<Event>, cx: &mut App) -> Box<dyn Hotkey> {
    let (commands, received) = async_channel::unbounded();
    let executor = cx.background_executor().clone();
    cx.background_executor()
        .spawn(run(received, events, executor))
        .detach();
    Box::new(Portal(commands))
}

struct Bound {
    choice: Choice,
    label: String,
    session: Session<GlobalShortcuts>,
}

async fn connect(
    events: &Sender<Event>,
    executor: &BackgroundExecutor,
) -> ashpd::Result<GlobalShortcuts> {
    let connection = zbus::Connection::session().await?;
    // Tells the portal which app this is. Older portals lack the registry.
    if let Ok(id) = AppID::try_from("com.woodwm.horizons") {
        let _ = ashpd::register_host_app_with_connection(connection.clone(), id).await;
    }
    let portal = GlobalShortcuts::with_connection(connection).await?;
    let mut activated = Box::pin(portal.receive_activated().await?);
    let events = events.clone();
    executor
        .spawn(async move {
            while let Some(shortcut) = activated.next().await {
                if shortcut.shortcut_id().starts_with(PREFIX)
                    && events.try_send(Event::Open).is_err()
                {
                    break;
                }
            }
        })
        .detach();
    Ok(portal)
}

/// Binds one choice in a session of its own, so a refusal leaves the previous one working.
async fn bind(
    portal: &GlobalShortcuts,
    choice: Choice,
    keys: Shortcut,
) -> ashpd::Result<Option<Bound>> {
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    // The desktop remembers keys by identifier, so different keys need different ones.
    // The fixed choices keep the identifiers they have always had.
    let id = match choice {
        Choice::Custom(_) => format!("{PREFIX}custom-{}", keys.save().replace('+', "-")),
        _ => format!("{PREFIX}{}", choice.number()),
    };
    let shortcut = NewShortcut::new(id.clone(), "Open Quick Capture")
        .preferred_trigger(keys.portal_trigger().as_str());
    let response = match portal
        .bind_shortcuts(&session, &[shortcut], None, BindShortcutsOptions::default())
        .await
        .and_then(|request| request.response())
    {
        Ok(response) => response,
        Err(error) => {
            let _ = session.close().await;
            return Err(error);
        }
    };
    let Some(granted) = response.shortcuts().iter().find(|s| s.id() == id) else {
        let _ = session.close().await;
        return Ok(None);
    };
    let label = match granted.trigger_description() {
        "" => "set in system settings".to_owned(),
        keys => keys.to_owned(),
    };
    Ok(Some(Bound {
        choice,
        label,
        session,
    }))
}

async fn run(
    commands: Receiver<(Choice, bool)>,
    events: Sender<Event>,
    executor: BackgroundExecutor,
) {
    let mut portal = None;
    let mut bound: Option<Bound> = None;
    while let Ok((choice, persist)) = commands.recv().await {
        let result = if let Some(keys) = choice.shortcut(Platform::Linux) {
            if let Some(current) = bound.as_ref().filter(|b| b.choice == choice) {
                Ok(current.label.clone())
            } else {
                if portal.is_none() {
                    portal = connect(&events, &executor).await.ok();
                }
                let outcome = match &portal {
                    Some(portal) => bind(portal, choice, keys).await.ok(),
                    None => None,
                };
                match outcome {
                Some(Some(new)) => {
                    let label = new.label.clone();
                    if let Some(old) = bound.replace(new) {
                        let _ = old.session.close().await;
                    }
                    Ok(label)
                }
                Some(None) => Err("The desktop did not grant it.".to_owned()),
                    None => Err(
                        "This Wayland desktop did not provide it through its GlobalShortcuts portal."
                            .to_owned(),
                    ),
                }
            }
        } else {
            if let Some(old) = bound.take() {
                let _ = old.session.close().await;
            }
            Ok("Off".to_owned())
        };
        let _ = events.try_send(Event::Report {
            choice,
            persist,
            result,
        });
    }
}
