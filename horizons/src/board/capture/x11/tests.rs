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

fn set(hotkey: &dyn Hotkey, events: &async_channel::Receiver<Event>, choice: Choice) -> bool {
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
    let (alt_space, shift_space) = (Choice::Preset(0), Choice::Preset(1));
    assert!(set(&*first, &events, alt_space));
    assert!(set(&*other, &other_events, shift_space));
    // The other client owns Ctrl+Shift+Space, so this one keeps Ctrl+Alt+Space.
    assert!(!set(&*first, &events, shift_space));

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
    let keyboard = Keyboard::open(None, async_channel::unbounded().0).unwrap();
    let letter = Choice::Custom(Shortcut::load("control+alt+k", Platform::Linux).unwrap());
    let key_for = |choice: Choice| {
        keyboard
            .locate(choice.shortcut(Platform::Linux).unwrap())
            .unwrap()
            .key
    };
    let (space, k) = (key_for(alt_space), key_for(letter));
    let send = |kind, key| {
        display
            .xtest_fake_input(kind, key, 0, root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
    };
    let press = |second: Keycode, last: Keycode| {
        let keys = [key_of(2), second, last];
        keys.iter().for_each(|&key| send(KEY_PRESS_EVENT, key));
        keys.iter()
            .rev()
            .for_each(|&key| send(KEY_RELEASE_EVENT, key));
    };
    press(key_of(3), space);
    assert!(matches!(next(&events), Event::Open));
    press(key_of(0), space);
    assert!(matches!(next(&other_events), Event::Open));

    // A letter replaces the fixed shortcut, and opens with Num Lock or Caps Lock on.
    assert!(set(&*first, &events, letter));
    press(key_of(3), k);
    assert!(matches!(next(&events), Event::Open));
    send(KEY_PRESS_EVENT, key_of(1));
    send(KEY_RELEASE_EVENT, key_of(1));
    press(key_of(3), k);
    assert!(matches!(next(&events), Event::Open));
    send(KEY_PRESS_EVENT, key_of(1));
    send(KEY_RELEASE_EVENT, key_of(1));
    assert!(!set(&*other, &other_events, letter));

    // Releasing lets another client take the combination.
    first.stop();
    assert!(set(&*other, &other_events, letter));
    assert!(set(&*other, &other_events, alt_space));
    assert!(set(&*other, &other_events, Choice::Off));
    other.stop();
}

#[::core::prelude::v1::test]
fn a_missing_display_reports_unavailable() {
    let (sender, events) = async_channel::unbounded();
    let mut hotkey = start_on(Some("/nonexistent:0".into()), sender);
    assert!(!set(&*hotkey, &events, Choice::Preset(0)));
    assert!(set(&*hotkey, &events, Choice::Off));
    hotkey.stop();
}
