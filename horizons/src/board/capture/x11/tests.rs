//! Needs an X server that no person is using, such as Xvfb. CI runs this with `xvfb-run`.
use super::*;
use std::time::Duration;
use x11rb::protocol::{
    xproto::{KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
    xtest::ConnectionExt as _,
};

fn next(events: &async_channel::Receiver<Event>) -> Event {
    for _ in 0..200 {
        if let Ok(event) = events.try_recv() {
            return event;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no event from the X11 backend");
}

fn set(hotkey: &dyn Hotkey, events: &async_channel::Receiver<Event>, choice: usize) -> bool {
    hotkey.set(choice, false);
    loop {
        if let Event::Report { result, .. } = next(events) {
            return result.is_ok();
        }
    }
}

#[::core::prelude::v1::test]
#[ignore = "needs a disposable X server: run under xvfb-run"]
fn grabs_opens_and_releases_the_shortcut() {
    let (sender, events) = async_channel::unbounded();
    let mut first = start_on(None, sender);
    let (sender, other_events) = async_channel::unbounded();
    let mut other = start_on(None, sender);
    assert!(set(&*first, &events, 0));
    assert!(set(&*other, &other_events, 1));
    // The other client owns Ctrl+Shift+Space, so this one keeps Ctrl+Alt+Space.
    assert!(!set(&*first, &events, 1));

    let (display, screen) = RustConnection::connect(None).unwrap();
    let root = display.setup().roots[screen].root;
    let modifiers = display.get_modifier_mapping().unwrap().reply().unwrap();
    let per_modifier = usize::from(modifiers.keycodes_per_modifier());
    // The modifier rows are Shift, Lock, Control and then Mod1.
    let key_of = |row: usize| {
        *modifiers.keycodes[row * per_modifier..][..per_modifier]
            .iter()
            .find(|&&key| key != 0)
            .expect("modifier has no key")
    };
    let space = Keyboard::open(None, async_channel::unbounded().0)
        .unwrap()
        .space;
    let send = |kind, key| {
        display
            .xtest_fake_input(kind, key, 0, root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
    };
    let press = |second: Keycode| {
        let keys = [key_of(2), second, space];
        keys.iter().for_each(|&key| send(KEY_PRESS_EVENT, key));
        keys.iter()
            .rev()
            .for_each(|&key| send(KEY_RELEASE_EVENT, key));
    };
    press(key_of(3));
    assert!(matches!(next(&events), Event::Open));
    press(key_of(0));
    assert!(matches!(next(&other_events), Event::Open));

    // Releasing lets another client take the combination.
    first.stop();
    assert!(set(&*other, &other_events, 0));
    assert!(set(&*other, &other_events, OFF));
    other.stop();
}

#[::core::prelude::v1::test]
fn a_missing_display_reports_unavailable() {
    let (sender, events) = async_channel::unbounded();
    let mut hotkey = start_on(Some("/nonexistent:0".into()), sender);
    assert!(!set(&*hotkey, &events, 0));
    assert!(set(&*hotkey, &events, OFF));
    hotkey.stop();
}
