//! X11 key grabs. One thread changes the grab and another waits for presses, so neither a
//! slow nor a missing display server reaches the app thread.
use super::global::{Event, Hotkey};
use super::{Choice, Platform, Shortcut};
use async_channel::Sender;
use std::{
    sync::{Arc, mpsc},
    thread::JoinHandle,
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event as XEvent,
        xproto::{ConnectionExt, GrabMode, Keycode, ModMask, Window},
    },
    rust_connection::RustConnection,
};

const NUM_LOCK: u32 = 0xff7f;

enum Command {
    Set(Choice, bool),
    Stop,
}

struct Grabs {
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Hotkey for Grabs {
    fn set(&self, choice: Choice, persist: bool) {
        let _ = self.commands.send(Command::Set(choice, persist));
    }

    fn stop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        // Wait for the release to reach the server before the process exits.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(super) fn start(events: Sender<Event>) -> Box<dyn Hotkey> {
    start_on(None, events)
}

fn start_on(display: Option<String>, events: Sender<Event>) -> Box<dyn Hotkey> {
    let (commands, received) = mpsc::channel();
    let thread = std::thread::spawn(move || run(display, received, events));
    Box::new(Grabs {
        commands,
        thread: Some(thread),
    })
}

struct Keyboard {
    connection: Arc<RustConnection>,
    root: Window,
    first: Keycode,
    per_key: usize,
    keysyms: Vec<u32>,
    num_lock: u16,
}

/// One key with its modifiers, as the server is asked for it.
#[derive(Clone, Copy, PartialEq)]
struct Grab {
    key: Keycode,
    modifiers: u16,
}

impl Keyboard {
    fn open(display: Option<&str>, events: Sender<Event>) -> Option<Self> {
        let (connection, screen) = RustConnection::connect(display).ok()?;
        let connection = Arc::new(connection);
        let setup = connection.setup();
        let root = setup.roots.get(screen)?.root;
        let first = setup.min_keycode;
        let mapping = connection
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)
            .ok()?
            .reply()
            .ok()?;
        let per_key = usize::from(mapping.keysyms_per_keycode).max(1);
        let keycode = |symbol| find(&mapping.keysyms, per_key, first, symbol);
        // Num Lock can be any of the eight modifiers, and it must not block the shortcut.
        let modifiers = connection.get_modifier_mapping().ok()?.reply().ok()?;
        let per_modifier = usize::from(modifiers.keycodes_per_modifier()).max(1);
        let num_lock = keycode(NUM_LOCK)
            .and_then(|key| {
                modifiers
                    .keycodes
                    .chunks(per_modifier)
                    .position(|keys| keys.contains(&key))
            })
            .map_or(0, |bit| 1 << bit);
        let waiting = connection.clone();
        std::thread::spawn(move || {
            // Grabbed keys are the only presses this connection asks for.
            while let Ok(event) = waiting.wait_for_event() {
                if matches!(event, XEvent::KeyPress(_)) && events.try_send(Event::Open).is_err() {
                    break;
                }
            }
        });
        Some(Self {
            connection,
            root,
            first,
            per_key,
            keysyms: mapping.keysyms,
            num_lock,
        })
    }

    /// Where this shortcut is on the keyboard, if the layout has its key.
    fn locate(&self, shortcut: Shortcut) -> Option<Grab> {
        let key = find(
            &self.keysyms,
            self.per_key,
            self.first,
            shortcut.key.keysym(),
        )?;
        let mods = shortcut.mods;
        let modifiers = [
            (mods.control, ModMask::CONTROL),
            (mods.alt, ModMask::M1),
            (mods.shift, ModMask::SHIFT),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .fold(0, |all, (_, mask)| all | u16::from(mask));
        Some(Grab { key, modifiers })
    }

    /// The grab's modifiers, with every combination of Caps Lock and Num Lock.
    fn masks(&self, grab: Grab) -> [ModMask; 4] {
        let caps = u16::from(ModMask::LOCK);
        [0, caps, self.num_lock, caps | self.num_lock]
            .map(|locks| ModMask::from(grab.modifiers | locks))
    }

    fn grab(&self, grab: Grab) -> bool {
        let granted = self.masks(grab).into_iter().all(|mask| {
            self.connection
                .grab_key(
                    false,
                    self.root,
                    mask,
                    grab.key,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .is_ok_and(|request| request.check().is_ok())
        });
        if !granted {
            self.release(grab);
        }
        granted
    }

    fn release(&self, grab: Grab) {
        for mask in self.masks(grab) {
            // Releasing only affects this connection's own grabs.
            let _ = self.connection.ungrab_key(grab.key, self.root, mask);
        }
        let _ = self.connection.flush();
    }
}

/// The first key that types `symbol` unshifted, or else with Shift, as digits do on some
/// layouts.
fn find(keysyms: &[u32], per_key: usize, first: Keycode, symbol: u32) -> Option<Keycode> {
    (0..per_key.min(2)).find_map(|level| {
        keysyms
            .chunks(per_key)
            .position(|symbols| symbols.get(level) == Some(&symbol))
            .map(|i| first + i as Keycode)
    })
}

fn run(display: Option<String>, commands: mpsc::Receiver<Command>, events: Sender<Event>) {
    let keyboard = Keyboard::open(display.as_deref(), events.clone());
    let mut active: Option<Grab> = None;
    for command in commands {
        let (choice, persist) = match command {
            Command::Set(choice, persist) => (choice, persist),
            Command::Stop => break,
        };
        let failure = match (choice.shortcut(Platform::Linux), &keyboard) {
            (None, keyboard) => {
                if let (Some(keyboard), Some(old)) = (keyboard, active.take()) {
                    keyboard.release(old);
                }
                None
            }
            (Some(_), None) => Some("Bearing could not use this X11 display for global shortcuts."),
            (Some(shortcut), Some(keyboard)) => match keyboard.locate(shortcut) {
                None => Some("Your keyboard layout has no key for it."),
                Some(grab) if active == Some(grab) => None,
                Some(grab) if keyboard.grab(grab) => {
                    if let Some(old) = active.replace(grab) {
                        keyboard.release(old);
                    }
                    None
                }
                Some(_) => Some("Another application may be using it."),
            },
        };
        let result = match failure {
            Some(reason) => Err(reason.into()),
            None => Ok(choice.label(Platform::Linux)),
        };
        let _ = events.try_send(Event::Report {
            choice,
            persist,
            result,
        });
    }
    if let (Some(keyboard), Some(grab)) = (&keyboard, active) {
        keyboard.release(grab);
        // A reply proves the server has processed the release.
        let _ = keyboard.connection.get_input_focus().map(|r| r.reply());
    }
}

#[cfg(test)]
mod tests;
