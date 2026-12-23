//! The global shortcut on Windows and Linux. A platform backend registers the keys off the
//! app thread and reports back, so a missing display server or portal never holds up startup.
use super::*;
use async_channel::Sender;
use std::{cell::RefCell, path::PathBuf};

pub(in crate::board) const SHORTCUTS: [&str; 3] = ["Ctrl+Alt+Space", "Ctrl+Shift+Space", "Off"];
pub(super) const OFF: usize = 2;
const FILE: &str = "capture-shortcut";

/// A platform's way of owning one global shortcut at a time.
pub(super) trait Hotkey {
    /// Registers `SHORTCUTS[choice]` and answers with an [`Event::Report`] that echoes
    /// `persist`. A failure leaves the previous shortcut registered.
    fn set(&self, choice: usize, persist: bool);
    /// Releases the shortcut.
    fn stop(&mut self);
}

pub(super) enum Event {
    Open,
    Report {
        choice: usize,
        persist: bool,
        /// The keys the platform assigned, or why it refused.
        result: Result<String, String>,
    },
}

#[derive(Default)]
struct Status {
    active: Option<(usize, String)>,
    failure: Option<String>,
}

thread_local! {
    static STATUS: RefCell<Status> = RefCell::default();
}

struct Service(Box<dyn Hotkey>);
impl Global for Service {}

pub(in crate::board) fn active_choice() -> Option<usize> {
    STATUS.with_borrow(|s| s.active.as_ref().map(|(choice, _)| *choice))
}

pub(in crate::board) fn shortcut_label() -> String {
    STATUS.with_borrow(|s| {
        s.active
            .as_ref()
            .map_or_else(|| "Unavailable".into(), |(_, label)| label.clone())
    })
}

pub(in crate::board) fn hint() -> String {
    STATUS.with_borrow(|s| {
        let current = match &s.active {
            Some((OFF, _)) => "The global shortcut is off.".into(),
            Some((choice, label)) if label != SHORTCUTS[*choice] => {
                format!("Your desktop controls the keys for this shortcut: {label}.")
            }
            Some((_, label)) => format!("Press {label} in any app while Bearing is running."),
            None => "No global shortcut is active. Quick Capture still opens from Bearing.".into(),
        };
        match &s.failure {
            Some(failure) => format!("{failure} {current}"),
            None => current,
        }
    })
}

pub(in crate::board) fn set_shortcut(choice: usize, cx: &mut App) {
    if cx.has_global::<Service>() {
        cx.global::<Service>().0.set(choice, true);
    }
}

#[cfg(not(test))]
fn preference() -> Option<PathBuf> {
    // One choice for all profiles, like the macOS setting.
    dirs::data_local_dir().map(|base| base.join("Bearing").join(FILE))
}

#[cfg(test)]
fn preference() -> Option<PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    ROOT.with(|root| Some(root.path().join(FILE)))
}

fn saved_choice() -> usize {
    preference()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        .filter(|&choice| choice < SHORTCUTS.len())
        .unwrap_or(0)
}

fn save_choice(choice: usize) -> std::io::Result<()> {
    let path = preference().ok_or_else(|| std::io::Error::other("Missing data directory"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, choice.to_string())
}

fn report(choice: usize, persist: bool, result: Result<String, String>) {
    STATUS.with_borrow_mut(|status| match result {
        Ok(label) => {
            status.active = Some((choice, label));
            status.failure = (persist && save_choice(choice).is_err())
                .then(|| "Could not save this shortcut choice.".into());
        }
        Err(reason) => {
            status.failure = Some(format!("{} is unavailable. {reason}", SHORTCUTS[choice]));
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install(cx: &mut App, board: WeakEntity<Board>) {
    install_with(cx, board, platform);
}

#[cfg(target_os = "windows")]
fn platform(events: Sender<Event>, _: &mut App) -> Box<dyn Hotkey> {
    super::win32::start(events)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn platform(events: Sender<Event>, cx: &mut App) -> Box<dyn Hotkey> {
    // GPUI prefers Wayland when both are present. XWayland grabs would miss native apps.
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        super::wayland::start(events, cx)
    } else {
        super::x11::start(events)
    }
}

pub(super) fn install_with(
    cx: &mut App,
    board: WeakEntity<Board>,
    start: impl FnOnce(Sender<Event>, &mut App) -> Box<dyn Hotkey>,
) {
    let (events, received) = async_channel::unbounded();
    let hotkey = start(events.clone(), cx);
    hotkey.set(saved_choice(), false);
    cx.set_global(Service(hotkey));
    cx.on_app_quit(move |cx| {
        events.close();
        cx.global_mut::<Service>().0.stop();
        std::future::ready(())
    })
    .detach();
    // Ctrl+W and Super+W close the capture window rather than quitting Bearing.
    let context = Some(window::CONTEXT);
    cx.bind_keys(
        ["escape", "ctrl-w", "cmd-w"]
            .map(|keys| KeyBinding::new(keys, gpui_kit::base::input::Escape, context)),
    );
    let target = board.clone();
    cx.on_action(move |_: &QuickCapture, cx| {
        // The action can come from the capture window itself, which is busy until it returns.
        let target = target.clone();
        cx.defer(move |cx| window::open(&target, cx));
    });
    cx.spawn(async move |cx| {
        while let Ok(event) = received.recv().await {
            if received.is_closed() {
                break;
            }
            cx.update(|cx| match event {
                Event::Open => window::open(&board, cx),
                Event::Report {
                    choice,
                    persist,
                    result,
                } => {
                    report(choice, persist, result);
                    let _ = board.update(cx, |_, cx| cx.notify());
                }
            });
        }
    })
    .detach();
}

#[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
mod tests;
