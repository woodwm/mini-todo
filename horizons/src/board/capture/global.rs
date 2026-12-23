//! The global shortcut. A platform backend registers the keys and reports back. Windows and
//! Linux do that off the app thread, so a missing display server or portal never holds up
//! startup. macOS registers on the app thread and reports the same way.
use super::*;
use async_channel::Sender;
use std::cell::RefCell;
#[cfg(any(not(target_os = "macos"), test))]
use std::path::PathBuf;

#[cfg(any(not(target_os = "macos"), test))]
const FILE: &str = "capture-shortcut";
#[cfg(any(not(target_os = "macos"), test))]
const CUSTOM_FILE: &str = "capture-custom-shortcut";

/// A platform's way of owning one global shortcut at a time.
pub(super) trait Hotkey {
    /// Registers `choice`'s keys and answers with an [`Event::Report`] that echoes
    /// `persist`. A failure leaves the previous shortcut registered.
    fn set(&self, choice: Choice, persist: bool);
    /// Releases the shortcut.
    fn stop(&mut self);
}

pub(super) enum Event {
    Open,
    /// The keyboard layout changed, so a letter may now be on another key.
    #[cfg(target_os = "macos")]
    Relayout,
    Report {
        choice: Choice,
        persist: bool,
        /// The keys the platform assigned, or why it refused.
        result: Result<String, String>,
    },
}

#[derive(Default)]
struct Status {
    active: Option<(Choice, String)>,
    /// The custom shortcut to keep for later, whether or not it is in use.
    custom: Option<Shortcut>,
    failure: Option<(Choice, String)>,
    /// A custom shortcut was saved this session, and is worth trying.
    saved: bool,
}

thread_local! {
    static STATUS: RefCell<Status> = RefCell::default();
}

struct Service(Box<dyn Hotkey>);
impl Global for Service {}

pub(in crate::board) fn active_choice() -> Option<Choice> {
    STATUS.with_borrow(|s| s.active.as_ref().map(|(choice, _)| *choice))
}

pub(super) fn saved_custom() -> Option<Shortcut> {
    STATUS.with_borrow(|s| s.custom)
}

/// Whether the last request for the saved custom shortcut was refused.
pub(super) fn custom_refused() -> bool {
    STATUS.with_borrow(|s| matches!(s.failure, Some((Choice::Custom(_), _))))
}

pub(super) fn clear_failure() {
    STATUS.with_borrow_mut(|s| s.failure = None);
}

pub(in crate::board) fn shortcut_label() -> String {
    STATUS.with_borrow(|s| {
        s.active
            .as_ref()
            .map_or_else(|| "Unavailable".into(), |(_, label)| label.clone())
    })
}

pub(super) fn hint() -> String {
    let platform = Platform::current();
    STATUS.with_borrow(|s| {
        let current = match &s.active {
            Some((Choice::Off, _)) => "The global shortcut is off.".into(),
            Some((choice, label)) if *label != choice.label(platform) => {
                format!("Your desktop controls the keys for this shortcut: {label}.")
            }
            Some((Choice::Custom(shortcut), label)) => {
                let mut hint = if s.saved {
                    format!("Saved. Try {label} in another app now to check that it opens.")
                } else {
                    format!("Press {label} in any app while Bearing is running.")
                };
                if let Some(warning) = shortcut.warning(platform) {
                    hint = format!("{hint} {warning}");
                }
                hint
            }
            Some((_, label)) => format!("Press {label} in any app while Bearing is running."),
            None => "No global shortcut is active. Quick Capture still opens from Bearing.".into(),
        };
        match &s.failure {
            Some((_, failure)) => format!("{failure} {current}"),
            None => current,
        }
    })
}

pub(super) fn set_choice(choice: Choice, cx: &mut App) {
    if cx.has_global::<Service>() {
        cx.global::<Service>().0.set(choice, true);
    }
}

#[cfg(any(not(target_os = "macos"), test))]
fn directory() -> Option<PathBuf> {
    #[cfg(test)]
    {
        thread_local! {
            static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
        }
        ROOT.with(|root| Some(root.path().to_owned()))
    }
    // One choice for all profiles, like the macOS setting.
    #[cfg(not(test))]
    dirs::data_local_dir().map(|base| base.join("Bearing"))
}

/// The saved number and custom shortcut, unchecked. They are separate files, so the first
/// still reads as it always has.
#[cfg(any(not(target_os = "macos"), test))]
fn read_preference() -> (Option<u8>, Option<String>) {
    let read = |name| directory().and_then(|dir| std::fs::read_to_string(dir.join(name)).ok());
    (
        read(FILE).and_then(|text| text.trim().parse().ok()),
        read(CUSTOM_FILE),
    )
}

#[cfg(any(not(target_os = "macos"), test))]
fn write_preference(number: u8, custom: Option<&str>) -> std::io::Result<()> {
    let dir = directory().ok_or_else(|| std::io::Error::other("Missing data directory"))?;
    std::fs::create_dir_all(&dir)?;
    if let Some(custom) = custom {
        std::fs::write(dir.join(CUSTOM_FILE), custom)?;
    }
    std::fs::write(dir.join(FILE), number.to_string())
}

// The same user defaults that have always held the number. Tests never reach them.
#[cfg(all(target_os = "macos", not(test)))]
use super::native::{read_preference, write_preference};

fn saved_preference() -> (Choice, Option<Shortcut>) {
    let (number, custom) = read_preference();
    let platform = Platform::current();
    let custom = custom.and_then(|saved| Shortcut::load(&saved, platform));
    (Choice::load(number, custom), custom)
}

fn report(choice: Choice, persist: bool, result: Result<String, String>) {
    let platform = Platform::current();
    STATUS.with_borrow_mut(|status| match result {
        Ok(label) => {
            status.active = Some((choice, label));
            status.failure = None;
            status.saved = persist && matches!(choice, Choice::Custom(_));
            if persist {
                let custom = match choice {
                    Choice::Custom(shortcut) => Some(shortcut),
                    _ => None,
                };
                status.custom = custom.or(status.custom);
                let custom = custom.map(Shortcut::save);
                if write_preference(choice.number(), custom.as_deref()).is_err() {
                    status.saved = false;
                    status.failure = Some((choice, "Could not save this shortcut choice.".into()));
                }
            }
        }
        Err(reason) => {
            status.saved = false;
            status.failure = Some((
                choice,
                format!("{} is unavailable. {reason}", choice.label(platform)),
            ));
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

/// Installs the shortcut with the capture window that Windows and Linux open.
#[cfg(any(not(target_os = "macos"), all(test, feature = "preview")))]
pub(super) fn install_with(
    cx: &mut App,
    board: WeakEntity<Board>,
    start: impl FnOnce(Sender<Event>, &mut App) -> Box<dyn Hotkey>,
) {
    serve(cx, board.clone(), start, window::open);
    // Ctrl+W and Super+W close the capture window rather than quitting Bearing.
    let context = Some(window::CONTEXT);
    cx.bind_keys(
        ["escape", "ctrl-w", "cmd-w"]
            .map(|keys| KeyBinding::new(keys, gpui_kit::base::input::Escape, context)),
    );
    cx.on_action(move |_: &QuickCapture, cx| {
        // The action can come from the capture window itself, which is busy until it returns.
        let target = board.clone();
        cx.defer(move |cx| window::open(&target, cx));
    });
}

/// Registers the saved shortcut and calls `open` when it is pressed.
pub(super) fn serve(
    cx: &mut App,
    board: WeakEntity<Board>,
    start: impl FnOnce(Sender<Event>, &mut App) -> Box<dyn Hotkey>,
    open: fn(&WeakEntity<Board>, &mut App),
) {
    let (events, received) = async_channel::unbounded();
    let hotkey = start(events.clone(), cx);
    let (choice, custom) = saved_preference();
    STATUS.with_borrow_mut(|s| s.custom = custom);
    hotkey.set(choice, false);
    cx.set_global(Service(hotkey));
    cx.on_app_quit(move |cx| {
        events.close();
        cx.global_mut::<Service>().0.stop();
        std::future::ready(())
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = received.recv().await {
            if received.is_closed() {
                break;
            }
            cx.update(|cx| match event {
                // While new keys are being recorded, the old ones must not open anything.
                Event::Open => {
                    let recording =
                        board.update(cx, |b, cx| b.shortcut_pressed_while_recording(cx));
                    if !recording.unwrap_or(false) {
                        open(&board, cx)
                    }
                }
                #[cfg(target_os = "macos")]
                Event::Relayout => {
                    if let Some(choice) = active_choice() {
                        cx.global::<Service>().0.set(choice, false);
                    }
                }
                Event::Report {
                    choice,
                    persist,
                    result,
                } => {
                    report(choice, persist, result);
                    let _ = board.update(cx, |b, cx| {
                        b.shortcut_reported(choice, cx);
                        cx.notify()
                    });
                }
            });
        }
    })
    .detach();
}

/// The reason the last request was refused, if it was for `choice`.
pub(super) fn refusal(choice: Choice) -> Option<String> {
    STATUS.with_borrow(|s| {
        s.failure
            .as_ref()
            .filter(|(refused, _)| *refused == choice)
            .map(|(_, reason)| reason.clone())
    })
}

#[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
mod tests;
