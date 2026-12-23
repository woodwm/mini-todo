//! `RegisterHotKey` delivers to the thread that registered, so one thread owns the shortcut
//! and its message loop.
use super::global::{Event, Hotkey};
use super::{Choice, Key, Mods, Platform, Shortcut};
use async_channel::Sender;
use std::{ptr::null_mut, sync::mpsc, thread::JoinHandle};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
            UnregisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
            WM_USER,
        },
    },
};

enum Command {
    Set(Choice, bool),
    Stop,
}

struct Thread {
    commands: mpsc::Sender<Command>,
    id: u32,
    handle: Option<JoinHandle<()>>,
}

impl Thread {
    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            // The message only wakes the loop, which then reads the channel.
            unsafe { PostThreadMessageW(self.id, WM_APP, 0, 0) };
        }
    }
}

impl Hotkey for Thread {
    fn set(&self, choice: Choice, persist: bool) {
        self.send(Command::Set(choice, persist));
    }

    fn stop(&mut self) {
        self.send(Command::Stop);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(super) fn start(events: Sender<Event>) -> Box<dyn Hotkey> {
    let (commands, received) = mpsc::channel();
    let (ready, id) = mpsc::channel();
    let handle = std::thread::spawn(move || run(received, ready, events));
    Box::new(Thread {
        commands,
        id: id.recv().unwrap_or_default(),
        handle: Some(handle),
    })
}

fn run(commands: mpsc::Receiver<Command>, ready: mpsc::Sender<u32>, events: Sender<Event>) {
    let mut message = MSG::default();
    // Create this thread's message queue before anyone posts to it.
    unsafe { PeekMessageW(&mut message, null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
    if ready.send(unsafe { GetCurrentThreadId() }).is_err() {
        return;
    }
    // Identifiers alternate, so a new registration can precede the old one's release.
    let mut active: Option<(Shortcut, i32)> = None;
    while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
        if message.message == WM_HOTKEY {
            let _ = events.try_send(Event::Open);
        }
        if message.message != WM_APP {
            continue;
        }
        for command in commands.try_iter() {
            let (choice, persist) = match command {
                Command::Set(choice, persist) => (choice, persist),
                Command::Stop => {
                    release(active);
                    return;
                }
            };
            let wanted = choice.shortcut(Platform::Windows);
            let mut taken = false;
            if wanted != active.map(|(shortcut, _)| shortcut) {
                let identifier = if active.is_some_and(|(_, id)| id == 1) {
                    2
                } else {
                    1
                };
                match wanted {
                    Some(shortcut) if !register(shortcut, identifier) => taken = true,
                    _ => {
                        release(active);
                        active = wanted.map(|shortcut| (shortcut, identifier));
                    }
                }
            }
            let result = if taken {
                Err("Windows or another application may be using it.".into())
            } else {
                Ok(choice.label(Platform::Windows))
            };
            let _ = events.try_send(Event::Report {
                choice,
                persist,
                result,
            });
        }
    }
    release(active);
}

fn register(shortcut: Shortcut, identifier: i32) -> bool {
    let Mods {
        control,
        alt,
        shift,
        ..
    } = shortcut.mods;
    let modifiers = [(control, MOD_CONTROL), (alt, MOD_ALT), (shift, MOD_SHIFT)]
        .into_iter()
        .filter(|(held, _)| *held)
        .fold(MOD_NOREPEAT, |all, (_, bit)| all | bit);
    // A null window posts WM_HOTKEY to this thread.
    unsafe {
        RegisterHotKey(
            null_mut(),
            identifier,
            modifiers,
            shortcut.key.virtual_key(),
        ) != 0
    }
}

fn release(active: Option<(Shortcut, i32)>) {
    if let Some((_, identifier)) = active {
        unsafe { UnregisterHotKey(null_mut(), identifier) };
    }
}

/// The letter or digit being pressed, read from the keys that are down. GPUI reports the
/// character, which Shift and non-Latin layouts change.
#[cfg_attr(test, allow(dead_code, reason = "tests simulate characters only"))]
pub(super) fn pressed_key() -> Option<(Mods, Option<Key>)> {
    let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    let key = (b'A'..=b'Z')
        .chain(b'0'..=b'9')
        .find(|&key| down(u16::from(key)))?;
    let mods = Mods {
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        command: down(VK_LWIN) || down(VK_RWIN),
    };
    let c = char::from(key);
    Some((mods, Key::letter(c).or_else(|| Key::digit(c))))
}
