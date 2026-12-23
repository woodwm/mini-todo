//! X11 key grabs. One thread changes the grab and another waits for presses, so neither a
//! slow nor a missing display server reaches the app thread.
use super::global::{Event, Hotkey, OFF, SHORTCUTS};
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

const SPACE: u32 = 0x20;
const NUM_LOCK: u32 = 0xff7f;

enum Command {
    Set(usize, bool),
    Stop,
}

struct Grabs {
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Hotkey for Grabs {
    fn set(&self, choice: usize, persist: bool) {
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
    space: Keycode,
    num_lock: u16,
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
        let keycode = |symbol| {
            mapping
                .keysyms
                .chunks(per_key)
                .position(|symbols| symbols.first() == Some(&symbol))
                .map(|i| first + i as Keycode)
        };
        let space = keycode(SPACE)?;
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
            space,
            num_lock,
        })
    }

    /// The choice's modifiers, with every combination of Caps Lock and Num Lock.
    fn masks(&self, choice: usize) -> [ModMask; 4] {
        let second = if choice == 0 {
            ModMask::M1
        } else {
            ModMask::SHIFT
        };
        let keys = u16::from(ModMask::CONTROL | second);
        let caps = u16::from(ModMask::LOCK);
        [0, caps, self.num_lock, caps | self.num_lock].map(|locks| ModMask::from(keys | locks))
    }

    fn grab(&self, choice: usize) -> bool {
        let granted = self.masks(choice).into_iter().all(|mask| {
            self.connection
                .grab_key(
                    false,
                    self.root,
                    mask,
                    self.space,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .is_ok_and(|request| request.check().is_ok())
        });
        if !granted {
            self.release(choice);
        }
        granted
    }

    fn release(&self, choice: usize) {
        for mask in self.masks(choice) {
            // Releasing only affects this connection's own grabs.
            let _ = self.connection.ungrab_key(self.space, self.root, mask);
        }
        let _ = self.connection.flush();
    }
}

fn run(display: Option<String>, commands: mpsc::Receiver<Command>, events: Sender<Event>) {
    let keyboard = Keyboard::open(display.as_deref(), events.clone());
    let mut active = None;
    for command in commands {
        let (choice, persist) = match command {
            Command::Set(choice, persist) => (choice, persist),
            Command::Stop => break,
        };
        let failure = match &keyboard {
            _ if choice == OFF || active == Some(choice) => None,
            Some(keyboard) if keyboard.grab(choice) => None,
            Some(_) => Some("Another application may be using it."),
            None => Some("Bearing could not use this X11 display for global shortcuts."),
        };
        if failure.is_none() && active != Some(choice) {
            if let (Some(keyboard), Some(old)) = (&keyboard, active) {
                keyboard.release(old);
            }
            active = (choice != OFF).then_some(choice);
        }
        let result = match failure {
            Some(reason) => Err(reason.into()),
            None => Ok(SHORTCUTS[choice].into()),
        };
        let _ = events.try_send(Event::Report {
            choice,
            persist,
            result,
        });
    }
    if let (Some(keyboard), Some(choice)) = (&keyboard, active) {
        keyboard.release(choice);
        // A reply proves the server has processed the release.
        let _ = keyboard.connection.get_input_focus().map(|r| r.reply());
    }
}

#[cfg(test)]
mod tests;
