//! `RegisterHotKey` delivers to the thread that registered, so one thread owns the shortcut
//! and its message loop.
use super::global::{Event, Hotkey, OFF, SHORTCUTS};
use async_channel::Sender;
use std::{ptr::null_mut, sync::mpsc, thread::JoinHandle};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
            VK_SPACE,
        },
        WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
            WM_USER,
        },
    },
};

enum Command {
    Set(usize, bool),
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
    fn set(&self, choice: usize, persist: bool) {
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
    // A registration's identifier is its choice, so a new one can precede the old one's release.
    let mut active = None;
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
            let taken = choice != OFF && active != Some(choice) && !register(choice);
            if !taken && active != Some(choice) {
                release(active);
                active = (choice != OFF).then_some(choice);
            }
            let result = if taken {
                Err("Windows or another application may be using it.".into())
            } else {
                Ok(SHORTCUTS[choice].into())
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

fn register(choice: usize) -> bool {
    let second = if choice == 0 { MOD_ALT } else { MOD_SHIFT };
    let modifiers = MOD_CONTROL | second | MOD_NOREPEAT;
    // A null window posts WM_HOTKEY to this thread.
    unsafe { RegisterHotKey(null_mut(), choice as i32, modifiers, u32::from(VK_SPACE)) != 0 }
}

fn release(choice: Option<usize>) {
    if let Some(choice) = choice {
        unsafe { UnregisterHotKey(null_mut(), choice as i32) };
    }
}
