//! The native macOS panel in `capture.m` can open over other apps. The same file owns the
//! Carbon hot key, reads the keyboard layout and keeps the saved choice.
// Tests register nothing and keep the choice in temporary files.
#![cfg_attr(test, allow(dead_code))]
use super::global::{self, Event as Shortcuts, Hotkey};
use super::*;
use async_channel::Sender;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;

// Carbon's modifier bits.
const COMMAND: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

const SPACE: u16 = 49;
const FUNCTION_KEYS: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];

/// The registered hot key. Carbon is only used on the app thread, which is where every
/// call to this backend comes from.
struct Carbon {
    events: Sender<Shortcuts>,
    active: std::cell::RefCell<Option<Registered>>,
    identifier: std::cell::Cell<u32>,
}

struct Registered {
    code: u16,
    modifiers: u32,
    reference: *mut c_void,
}

impl Carbon {
    /// Registers the new keys before releasing the old ones.
    fn register(&self, choice: Choice) -> Result<String, String> {
        let Some(shortcut) = choice.shortcut(Platform::Mac) else {
            self.release();
            return Ok("Off".into());
        };
        let code =
            key_code(shortcut).ok_or("Your keyboard layout has no key for it. Choose another.")?;
        let modifiers = carbon_modifiers(shortcut.mods);
        let unchanged = self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|r| r.code == code && r.modifiers == modifiers);
        if !unchanged {
            // The fixed choices stay available whatever the system is set to.
            if matches!(choice, Choice::Custom(_)) && unsafe { hz_system_shortcut(code, modifiers) }
            {
                return Err("macOS already uses it for a system shortcut. Choose another.".into());
            }
            let identifier = self.identifier.get().wrapping_add(1);
            self.identifier.set(identifier);
            let reference = unsafe { hz_hotkey_register(code, modifiers, identifier) };
            if reference.is_null() {
                return Err("Another application may be using it.".into());
            }
            self.release();
            self.active.replace(Some(Registered {
                code,
                modifiers,
                reference,
            }));
        }
        Ok(shortcut.text(Platform::Mac))
    }

    fn release(&self) {
        if let Some(old) = self.active.take() {
            unsafe { hz_hotkey_unregister(old.reference) };
        }
    }
}

impl Hotkey for Carbon {
    fn set(&self, choice: Choice, persist: bool) {
        let result = self.register(choice);
        let _ = self.events.try_send(Shortcuts::Report {
            choice,
            persist,
            result,
        });
    }

    fn stop(&mut self) {
        self.release();
        unsafe { hz_hotkey_stop() };
    }
}

fn carbon_modifiers(mods: Mods) -> u32 {
    [
        (mods.command, COMMAND),
        (mods.shift, SHIFT),
        (mods.alt, OPTION),
        (mods.control, CONTROL),
    ]
    .into_iter()
    .filter_map(|(held, bit)| held.then_some(bit))
    .sum()
}

/// The virtual key that types this shortcut's key on the current keyboard layout.
fn key_code(shortcut: Shortcut) -> Option<u16> {
    match shortcut.key {
        Key::Space => Some(SPACE),
        Key::Function(n) => FUNCTION_KEYS.get(usize::from(n).checked_sub(1)?).copied(),
        Key::Letter(c) | Key::Digit(c) => {
            let wanted = c.to_ascii_lowercase() as c_char;
            u16::try_from(unsafe { hz_key_code(wanted, shortcut.mods.command) }).ok()
        }
    }
}

/// The key press AppKit is delivering, read from its virtual key.
pub(super) fn pressed_key() -> Option<(Mods, Option<Key>)> {
    let (mut code, mut modifiers) = (0, 0);
    if !unsafe { hz_pressed_key(&mut code, &mut modifiers) } {
        return None;
    }
    let mods = Mods {
        control: modifiers & CONTROL != 0,
        alt: modifiers & OPTION != 0,
        shift: modifiers & SHIFT != 0,
        command: modifiers & COMMAND != 0,
    };
    let function = FUNCTION_KEYS.iter().position(|&key| key == code);
    let key = match function {
        Some(n) => Some(Key::Function(n as u8 + 1)),
        None if code == SPACE => Some(Key::Space),
        None => {
            let c = char::from(unsafe { hz_key_char(code, mods.command) } as u8);
            Key::letter(c).or_else(|| Key::digit(c))
        }
    };
    Some((mods, key))
}

pub(super) fn read_preference() -> (Option<u8>, Option<String>) {
    let mut custom = [0 as c_char; 64];
    let number = unsafe { hz_saved_shortcut(custom.as_mut_ptr(), custom.len()) };
    // AppKit wrote a terminated string, or left the buffer empty.
    let custom = unsafe { CStr::from_ptr(custom.as_ptr()) }.to_string_lossy();
    (
        u8::try_from(number).ok(),
        (!custom.is_empty()).then(|| custom.into_owned()),
    )
}

pub(super) fn write_preference(number: u8, custom: Option<&str>) -> std::io::Result<()> {
    let custom = custom.map(|s| CString::new(s).unwrap_or_default());
    // AppKit copies the string before returning.
    unsafe {
        hz_save_shortcut(
            i32::from(number),
            custom.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
        )
    };
    Ok(())
}

static HOTKEY_EVENTS: OnceLock<Sender<Shortcuts>> = OnceLock::new();

#[unsafe(no_mangle)]
extern "C" fn hz_hotkey_pressed() {
    if let Some(events) = HOTKEY_EVENTS.get() {
        let _ = events.try_send(Shortcuts::Open);
    }
}

#[unsafe(no_mangle)]
extern "C" fn hz_layout_changed() {
    if let Some(events) = HOTKEY_EVENTS.get() {
        let _ = events.try_send(Shortcuts::Relayout);
    }
}

enum Event {
    Open,
    Save(String, Option<i64>),
}

static EVENTS: OnceLock<async_channel::Sender<Event>> = OnceLock::new();

unsafe extern "C" {
    fn hz_hotkey_register(code: u16, modifiers: u32, identifier: u32) -> *mut c_void;
    fn hz_hotkey_unregister(reference: *mut c_void);
    fn hz_hotkey_stop();
    fn hz_watch_layout();
    fn hz_key_code(wanted: c_char, command: bool) -> i32;
    fn hz_key_char(code: u16, command: bool) -> c_char;
    fn hz_pressed_key(code: *mut u16, modifiers: *mut u32) -> bool;
    fn hz_system_shortcut(code: u16, modifiers: u32) -> bool;
    fn hz_saved_shortcut(custom: *mut c_char, size: usize) -> i64;
    fn hz_save_shortcut(number: i32, custom: *const c_char);
    fn hz_capture_begin(demo: bool);
    fn hz_capture_stop();
    fn hz_capture_board(id: i64, name: *const c_char);
    fn hz_capture_show();
    fn hz_capture_finish(error: *const c_char);
}

#[unsafe(no_mangle)]
extern "C" fn hz_request_capture() {
    if let Some(events) = EVENTS.get() {
        let _ = events.try_send(Event::Open);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn hz_capture_save(title: *const c_char, board: i64) {
    // AppKit owns this UTF-8 buffer for the duration of the callback.
    let title = unsafe { CStr::from_ptr(title) }
        .to_string_lossy()
        .trim()
        .to_owned();
    if let Some(events) = EVENTS.get() {
        let _ = events.try_send(Event::Save(title, (board != 0).then_some(board)));
    }
}

pub(crate) fn install(cx: &mut App, board: WeakEntity<Board>) {
    let (tx, rx) = async_channel::unbounded();
    EVENTS.set(tx).expect("one Bearing window");
    global::serve(
        cx,
        board.clone(),
        |events, _| {
            let _ = HOTKEY_EVENTS.set(events.clone());
            unsafe { hz_watch_layout() };
            Box::new(Carbon {
                events,
                active: Default::default(),
                identifier: Default::default(),
            })
        },
        |_, _| hz_request_capture(),
    );
    cx.on_app_quit(|_| {
        if let Some(events) = EVENTS.get() {
            events.close();
        }
        // GPUI invokes the observer on the app thread before awaiting the future.
        unsafe { hz_capture_stop() };
        std::future::ready(())
    })
    .detach();
    cx.on_action(|_: &QuickCapture, _| hz_request_capture());
    cx.spawn(async move |cx| {
        while let Ok(event) = rx.recv().await {
            if rx.is_closed() {
                break;
            }
            if board
                .update(cx, |board, cx| match event {
                    Event::Open if board.operations.recovery().is_some() => {}
                    Event::Open => {
                        // AppKit copies each name before returning.
                        unsafe {
                            hz_capture_begin(board.demo);
                            for project in board.planner.open_boards() {
                                if let Ok(name) = CString::new(project.name.as_str()) {
                                    hz_capture_board(project.id, name.as_ptr());
                                }
                            }
                            hz_capture_show();
                        }
                    }
                    Event::Save(title, project) => {
                        let done: Finish = Box::new(|error, _| finish(error));
                        if let Err(error) = board.quick_capture(title, project, done, cx) {
                            finish(Some(error));
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

fn finish(error: Option<&str>) {
    let message = error.map(|s| CString::new(s).unwrap_or_default());
    // The panel copies the error before dispatching its UI update.
    unsafe { hz_capture_finish(message.as_ref().map_or(std::ptr::null(), |s| s.as_ptr())) };
}
