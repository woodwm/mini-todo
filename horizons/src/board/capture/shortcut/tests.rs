use super::Platform::{Linux, Mac, Windows};
use super::*;
use gpui_kit::Keystroke;

/// Judges a key press written the way GPUI writes it.
fn press(keys: &'static str, platform: Platform) -> Result<String, String> {
    let (mods, key) = from_keystroke(&Keystroke::parse(keys).unwrap());
    Shortcut::check(mods, key, platform).map(|s| s.text(platform))
}

#[::core::prelude::v1::test]
fn space_and_function_keys_need_one_real_modifier() {
    for platform in [Mac, Windows, Linux] {
        for keys in ["ctrl-space", "alt-space", "ctrl-f1", "alt-shift-f12"] {
            assert!(press(keys, platform).is_ok(), "{keys} on {platform:?}");
        }
        for keys in ["space", "shift-space", "f5", "shift-f5"] {
            assert!(press(keys, platform).is_err(), "{keys} on {platform:?}");
        }
    }
    assert_eq!(press("cmd-space", Mac).unwrap(), "⌘Space");
    assert_eq!(press("cmd-f4", Mac).unwrap(), "⌘F4");
    assert_eq!(
        press("space", Mac).unwrap_err(),
        "Space alone would stop you typing spaces. Add a modifier, such as ⌃⌥Space."
    );
    assert_eq!(
        press("f5", Windows).unwrap_err(),
        "F5 alone is needed by other apps. Add a modifier, such as Ctrl+F5."
    );
}

#[::core::prelude::v1::test]
fn letters_and_digits_need_control_or_command_and_another_modifier() {
    for platform in [Mac, Windows, Linux] {
        for keys in [
            "ctrl-alt-k",
            "ctrl-shift-k",
            "ctrl-alt-7",
            "ctrl-alt-shift-a",
        ] {
            assert!(press(keys, platform).is_ok(), "{keys} on {platform:?}");
        }
        for keys in [
            "k",
            "7",
            "shift-k",
            "alt-k",
            "alt-shift-k",
            "ctrl-k",
            "ctrl-7",
        ] {
            assert!(press(keys, platform).is_err(), "{keys} on {platform:?}");
        }
    }
    for keys in ["cmd-ctrl-k", "cmd-alt-k", "cmd-shift-3"] {
        assert!(press(keys, Mac).is_ok(), "{keys}");
    }
    assert_eq!(
        press("cmd-c", Mac).unwrap_err(),
        "⌘C would stop Copy working in other apps. Add another key, such as ⌃⌘C."
    );
    assert_eq!(
        press("ctrl-v", Linux).unwrap_err(),
        "Ctrl+V would stop Paste working in other apps. Add another key, such as Ctrl+Alt+V."
    );
    // No claim is made about an effect nobody knows.
    assert_eq!(
        press("cmd-k", Mac).unwrap_err(),
        "⌘K is likely to clash with other apps. Add another key, such as ⌃⌘K."
    );
    assert!(
        press("ctrl-c", Mac)
            .unwrap_err()
            .contains("likely to clash")
    );
    assert_eq!(
        press("alt-k", Mac).unwrap_err(),
        "Add Control or Command, such as ⌃⌥K."
    );
    assert_eq!(
        press("k", Windows).unwrap_err(),
        "K alone would stop you typing it. Add more keys, such as Ctrl+Alt+K."
    );
}

#[::core::prelude::v1::test]
fn other_keys_and_the_windows_key_are_refused() {
    for keys in [
        "ctrl-alt-enter",
        "ctrl-alt-tab",
        "ctrl-alt-left",
        "ctrl-alt-,",
        "ctrl-alt-f13",
        "ctrl-alt-backspace",
        "ctrl-alt-é",
    ] {
        for platform in [Mac, Windows, Linux] {
            assert!(
                press(keys, platform).unwrap_err().contains("can’t be used"),
                "{keys} on {platform:?}"
            );
        }
    }
    assert!(
        press("cmd-ctrl-k", Windows)
            .unwrap_err()
            .starts_with("The Windows key")
    );
    assert!(
        press("cmd-alt-space", Linux)
            .unwrap_err()
            .starts_with("The Super key")
    );
}

#[::core::prelude::v1::test]
fn shifted_digits_are_read_back_as_digits() {
    let (mods, key) = from_keystroke(&Keystroke::parse("ctrl-&").unwrap());
    assert!(mods.control && mods.shift);
    assert_eq!(key, Some(Key::Digit(b'7')));
}

#[::core::prelude::v1::test]
fn text_follows_each_platform() {
    let all = Shortcut {
        mods: Mods {
            control: true,
            alt: true,
            shift: true,
            command: true,
        },
        key: Key::Letter(b'K'),
    };
    assert_eq!(all.text(Mac), "⌃⌥⇧⌘K");
    assert_eq!(
        press("ctrl-alt-shift-f9", Windows).unwrap(),
        "Ctrl+Alt+Shift+F9"
    );
    assert_eq!(press("ctrl-alt-space", Linux).unwrap(), "Ctrl+Alt+Space");
    assert_eq!(Choice::Preset(0).label(Mac), "⌥Space");
    assert_eq!(Choice::Preset(1).label(Mac), "⌃⌥Space");
    assert_eq!(Choice::Preset(0).label(Windows), "Ctrl+Alt+Space");
    assert_eq!(Choice::Preset(1).label(Linux), "Ctrl+Shift+Space");
    assert_eq!(Choice::Off.label(Mac), "Off");
}

#[::core::prelude::v1::test]
fn a_fixed_shortcut_typed_again_is_that_choice() {
    for platform in [Mac, Windows, Linux] {
        for n in 0..2 {
            let preset = Choice::preset(n, platform);
            assert_eq!(Choice::of(preset, platform), Choice::Preset(n));
        }
    }
    let other = Shortcut::load("control+alt+k", Mac).unwrap();
    assert_eq!(Choice::of(other, Mac), Choice::Custom(other));
}

#[::core::prelude::v1::test]
fn saved_shortcuts_load_again() {
    for saved in [
        "control+command+k",
        "control+alt+shift+command+7",
        "alt+space",
        "control+f12",
    ] {
        let shortcut = Shortcut::load(saved, Mac).expect(saved);
        assert_eq!(shortcut.save(), saved);
        assert_eq!(Shortcut::load(&format!("{saved}\n"), Mac), Some(shortcut));
    }
}

#[::core::prelude::v1::test]
fn damaged_and_disallowed_values_are_ignored() {
    for saved in [
        "",
        "+",
        "k",
        "control+",
        "control+k",
        "control+control+k",
        "hyper+control+k",
        "control+alt+f0",
        "control+alt+f05",
        "control+alt+f13",
        "control+alt+kk",
        "control+alt+é",
        "Control+Alt+K",
        "3",
        "\0",
    ] {
        assert_eq!(Shortcut::load(saved, Windows), None, "{saved:?}");
    }
    // The Windows key is only allowed on a Mac, as Command.
    assert_eq!(Shortcut::load("control+command+k", Linux), None);
}

#[::core::prelude::v1::test]
fn old_saved_numbers_keep_their_meaning() {
    let custom = Shortcut::load("control+alt+k", Mac);
    assert_eq!(Choice::load(Some(0), custom), Choice::Preset(0));
    assert_eq!(Choice::load(Some(1), None), Choice::Preset(1));
    assert_eq!(Choice::load(Some(2), custom), Choice::Off);
    assert_eq!(
        Choice::load(Some(3), custom),
        Choice::Custom(custom.unwrap())
    );
    for number in [None, Some(3), Some(9)] {
        assert_eq!(Choice::load(number, None), Choice::Preset(0));
    }
    assert_eq!(Choice::Off.number(), 2);
    assert_eq!(Choice::Custom(custom.unwrap()).number(), 3);
}

#[::core::prelude::v1::test]
fn each_backend_has_its_own_spelling() {
    let load = |saved| Shortcut::load(saved, Linux).unwrap();
    assert_eq!(load("control+alt+k").portal_trigger(), "CTRL+ALT+k");
    assert_eq!(
        load("control+shift+space").portal_trigger(),
        "CTRL+SHIFT+space"
    );
    assert_eq!(load("alt+f5").portal_trigger(), "ALT+F5");
    assert_eq!(load("control+alt+k").key.keysym(), 0x6b);
    assert_eq!(load("control+alt+7").key.keysym(), 0x37);
    assert_eq!(load("control+f12").key.keysym(), 0xffc9);
    assert_eq!(load("control+alt+k").key.virtual_key(), 0x4b);
    assert_eq!(load("control+f1").key.virtual_key(), 0x70);
}

#[::core::prelude::v1::test]
fn windows_warns_about_alt_gr() {
    let load = |saved| Shortcut::load(saved, Windows).unwrap();
    assert!(load("control+alt+e").warning(Windows).is_some());
    assert!(load("control+alt+4").warning(Windows).is_some());
    assert!(load("control+alt+space").warning(Windows).is_none());
    assert!(load("control+shift+e").warning(Windows).is_none());
    assert!(load("control+alt+e").warning(Linux).is_none());
}
