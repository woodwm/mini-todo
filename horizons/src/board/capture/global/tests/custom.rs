//! Recording a custom shortcut in Settings, with simulated keys and a backend that
//! registers nothing.
use super::*;
use std::path::Path;

/// Keys for each platform: two allowed shortcuts and their text.
struct Keys {
    first: (&'static str, &'static str),
    second: (&'static str, &'static str),
}

const PLATFORMS: [(Platform, Keys); 2] = [
    (
        Platform::Mac,
        Keys {
            first: ("ctrl-cmd-k", "⌃⌘K"),
            second: ("ctrl-alt-shift-7", "⌃⌥⇧7"),
        },
    ),
    (
        Platform::Windows,
        Keys {
            first: ("ctrl-alt-k", "Ctrl+Alt+K"),
            second: ("ctrl-alt-shift-f9", "Ctrl+Alt+Shift+F9"),
        },
    ),
];

impl Harness {
    fn settings(platform: Platform) -> Self {
        let mut h = harness_on(platform);
        h.app
            .simulate_window_resize(h.main, size(px(900.), px(1400.)));
        h.go(Page::Settings);
        h
    }

    fn go(&mut self, page: Page) {
        let board = self.board.clone();
        self.main
            .update(&mut self.app, |_, w, cx| {
                board.update(cx, |b, cx| b.navigate_to(page, w, cx))
            })
            .unwrap();
        self.draw(self.main);
    }

    fn visual(&self) -> VisualTestContext {
        VisualTestContext::from_window(self.main, &self.app)
    }

    fn click(&mut self, selector: &'static str) {
        let mut cx = self.visual();
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), Modifiers::default());
        self.draw(self.main);
    }

    fn shows(&self, selector: &'static str) -> bool {
        self.visual().debug_bounds(selector).is_some()
    }

    fn press(&mut self, keys: &str) {
        self.keys(self.main, keys)
    }

    fn recording(&self) -> bool {
        self.board
            .read_with(&self.app, |b, _| b.tools.recorder.is_some())
    }

    fn panel_open(&self) -> bool {
        self.board
            .read_with(&self.app, |b, _| b.editors.panel().is_some())
    }

    /// Presses the global shortcut, and reports whether Quick Capture opened.
    fn global_shortcut_opens(&mut self) -> bool {
        self.events.try_send(Event::Open).unwrap();
        self.app.run_until_parked();
        let open = self.windows() > 1;
        if open {
            let (handle, _) = self.app.update(|cx| window::current(cx)).unwrap();
            self.draw(handle);
            self.keys(handle, "escape");
        }
        open
    }
}

fn saved() -> Choice {
    saved_preference().0
}

fn custom(keys: &'static str, platform: Platform) -> Choice {
    let (mods, key) =
        super::super::super::shortcut::from_keystroke(&Keystroke::parse(keys).unwrap());
    Choice::of(Shortcut::check(mods, key, platform).unwrap(), platform)
}

#[::core::prelude::v1::test]
fn records_changes_and_keeps_a_custom_shortcut() {
    for (platform, keys) in PLATFORMS {
        let _ = std::fs::remove_file(preference_file("capture-shortcut"));
        let _ = std::fs::remove_file(preference_file("capture-custom-shortcut"));
        let mut h = Harness::settings(platform);
        assert!(!h.shows("capture-recorder"));
        h.click("Custom");
        assert!(h.recording() && h.shows("capture-record-cancel"));
        h.press(keys.first.0);
        assert!(!h.recording(), "{platform:?}");
        assert_eq!(active_choice(), Some(custom(keys.first.0, platform)));
        assert_eq!(saved(), custom(keys.first.0, platform));
        assert_eq!(shortcut_label(), keys.first.1);
        assert!(hint().starts_with("Saved. Try "), "{}", hint());
        assert!(h.shows("capture-change"));
        // The start guide and menus read the same label.
        h.click("capture-change");
        assert!(h.recording());
        h.press(keys.second.0);
        assert_eq!(shortcut_label(), keys.second.1);
        assert_eq!(saved(), custom(keys.second.0, platform));

        // Another choice keeps the custom one for later.
        h.click("Off");
        assert_eq!(saved(), Choice::Off);
        assert!(!h.shows("capture-recorder"));
        h.click("Custom");
        assert!(!h.recording());
        assert_eq!(shortcut_label(), keys.second.1);

        // So does a restart, from another choice.
        h.click("Off");
        let mut again = Harness::settings(platform);
        assert_eq!(active_choice(), Some(Choice::Off));
        again.click("Custom");
        assert_eq!(shortcut_label(), keys.second.1);
        let mut third = Harness::settings(platform);
        assert_eq!(active_choice(), Some(custom(keys.second.0, platform)));
        assert_eq!(shortcut_label(), keys.second.1);
        assert!(third.global_shortcut_opens());
    }
}

fn preference_file(name: &str) -> std::path::PathBuf {
    directory().unwrap().join(Path::new(name))
}

#[::core::prelude::v1::test]
fn a_damaged_saved_value_falls_back_to_the_first_shortcut() {
    write_preference(3, Some("control+k")).unwrap();
    let _h = harness();
    assert_eq!(active_choice(), Some(Choice::Preset(0)));
    assert_eq!(saved_custom(), None);
    std::fs::write(preference_file("capture-shortcut"), [0xff, 0xfe]).unwrap();
    let _h = harness();
    assert_eq!(active_choice(), Some(Choice::Preset(0)));
}

#[::core::prelude::v1::test]
fn typing_a_fixed_shortcut_selects_it() {
    let mut h = Harness::settings(Platform::Windows);
    h.click("Off");
    h.click("Custom");
    h.press("ctrl-shift-space");
    assert_eq!(active_choice(), Some(Choice::Preset(1)));
    assert_eq!(saved(), Choice::Preset(1));
    assert_eq!(saved_custom(), None);
    assert!(!h.recording() && !h.shows("capture-recorder"));
}

#[::core::prelude::v1::test]
fn every_way_out_leaves_the_shortcut_alone() {
    type Exit = (&'static str, fn(&mut Harness));
    let exits: [Exit; 8] = [
        ("Escape", |h| h.press("escape")),
        ("Cancel", |h| h.click("capture-record-cancel")),
        ("another choice", |h| h.click("Ctrl+Alt+Space")),
        ("focus", |h| {
            let board = h.board.clone();
            h.main
                .update(&mut h.app, |_, w, cx| {
                    board.read(cx).focus.clone().focus(w, cx)
                })
                .unwrap();
            h.draw(h.main);
        }),
        ("window", |h| {
            h.visual().deactivate_window();
            h.draw(h.main);
        }),
        ("another page", |h| {
            h.go(Page::Day);
            h.go(Page::Settings);
        }),
        ("Tab", |h| h.press("tab tab")),
        ("Shift+Tab", |h| h.press("shift-tab")),
    ];
    for (name, exit) in exits {
        let mut h = Harness::settings(Platform::Windows);
        h.main
            .update(&mut h.app, |_, w, _| w.activate_window())
            .unwrap();
        h.draw(h.main);
        h.click("Custom");
        assert!(h.recording(), "{name}");
        assert!(!h.global_shortcut_opens(), "{name}");
        assert!(h.recording(), "{name}");
        exit(&mut h);
        assert!(!h.recording(), "{name}");
        assert_eq!(active_choice(), Some(Choice::Preset(0)), "{name}");
        assert_eq!(saved_custom(), None, "{name}");
        assert!(h.global_shortcut_opens(), "{name}");
    }
}

#[::core::prelude::v1::test]
fn bearing_shortcuts_wait_while_recording() {
    let mut h = Harness::settings(Platform::Mac);
    // Bearing's own bindings follow the system it runs on, whatever is pretended.
    let own = |key: &str| {
        let main = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        format!("{main}-{key}")
    };
    let quits = Rc::new(Cell::new(0));
    h.app.update(|cx| {
        let quits = quits.clone();
        cx.bind_keys([KeyBinding::new("cmd-q", crate::Quit, None)]);
        cx.on_action(move |_: &crate::Quit, _| quits.set(quits.get() + 1));
    });
    h.click("Custom");
    let keys = [
        own("n"),
        "cmd-q".into(),
        own("f"),
        own("1"),
        own(","),
        "?".into(),
        "escape".into(),
    ];
    for keys in keys {
        h.press(&keys);
        assert!(!h.panel_open(), "{keys}");
        assert_eq!(h.recording(), keys != "escape", "{keys}");
        h.board.read_with(&h.app, |b, _| {
            assert!(b.page == Page::Settings && !b.selection.help, "{keys}");
        });
    }
    assert_eq!(quits.get(), 0);
    // They work again afterwards.
    h.press("cmd-q");
    assert_eq!(quits.get(), 1);
    h.press(&own("n"));
    assert!(h.panel_open());
}

#[::core::prelude::v1::test]
fn refusals_keep_recording_and_the_old_shortcut() {
    let mut h = Harness::settings(Platform::Mac);
    h.click("Custom");
    h.press("cmd-c");
    assert!(h.recording() && h.shows("capture-refusal"));
    assert_eq!(active_choice(), Some(Choice::Preset(0)));
    let message = |h: &Harness| {
        h.board.read_with(&h.app, |b, _| {
            b.tools.recorder.as_ref().unwrap().message.clone().unwrap()
        })
    };
    assert!(
        message(&h).starts_with("⌘C would stop Copy"),
        "{}",
        message(&h)
    );
    // Accepted keys that the system refuses.
    h.taken.set(Some(custom("ctrl-cmd-k", Platform::Mac)));
    h.press("ctrl-cmd-k");
    assert!(h.recording());
    assert_eq!(
        message(&h),
        "⌃⌘K is unavailable. Another application may be using it."
    );
    assert_eq!(active_choice(), Some(Choice::Preset(0)));
    assert_eq!(saved(), Choice::Preset(0));
    assert_eq!(saved_custom(), None);
    // The shortcut in use reaches Bearing as itself, not as keys.
    assert!(!h.global_shortcut_opens());
    assert!(message(&h).starts_with("⌥Space is already your shortcut."));
    h.press("ctrl-cmd-j");
    assert!(!h.recording());
    assert_eq!(shortcut_label(), "⌃⌘J");
}

#[::core::prelude::v1::test]
fn a_refused_saved_shortcut_can_still_be_changed() {
    write_preference(3, Some("control+alt+k")).unwrap();
    let mut h = Harness::settings(Platform::Windows);
    h.click("Off");
    h.taken.set(Some(custom("ctrl-alt-k", Platform::Windows)));
    h.click("Custom");
    assert_eq!(active_choice(), Some(Choice::Off));
    assert!(hint().starts_with("Ctrl+Alt+K is unavailable."));
    // AltGr keyboards are warned about, once such keys are in use.
    h.taken.set(None);
    h.click("Custom");
    assert!(hint().contains("special character"), "{}", hint());
    h.click("Off");
    h.taken.set(Some(custom("ctrl-alt-k", Platform::Windows)));
    h.click("Custom");
    h.click("capture-change");
    assert!(h.recording());
    h.press("ctrl-alt-j");
    assert_eq!(shortcut_label(), "Ctrl+Alt+J");
}

#[::core::prelude::v1::test]
fn keyboard_alone_records_and_cancels() {
    let mut h = Harness::settings(Platform::Windows);
    let activate = |h: &mut Harness, key: &'static str| {
        h.press(key);
        let keystroke = Keystroke::parse(key).unwrap();
        h.main
            .update(&mut h.app, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .unwrap();
        h.draw(h.main);
    };
    let board = h.board.clone();
    h.main
        .update(&mut h.app, |_, w, cx| {
            let segment = board.read(cx).tools.capture_focus.custom.get().cloned();
            segment.unwrap().focus(w, cx);
        })
        .unwrap();
    h.draw(h.main);
    activate(&mut h, "space");
    assert!(h.recording());
    // Tab reaches Cancel without ending the recording, and Enter presses it.
    h.press("tab");
    assert!(h.recording());
    activate(&mut h, "enter");
    assert!(!h.recording());
    assert_eq!(active_choice(), Some(Choice::Preset(0)));
    // Focus is back on Custom.
    activate(&mut h, "enter");
    assert!(h.recording());
    h.press("ctrl-alt-k");
    assert_eq!(shortcut_label(), "Ctrl+Alt+K");
}

#[::core::prelude::v1::test]
fn held_modifiers_show_and_the_layout_fits_the_smallest_window() {
    for platform in [Platform::Mac, Platform::Windows] {
        let mut h = harness_on(platform);
        h.app
            .simulate_window_resize(h.main, size(px(480.), px(440.)));
        h.go(Page::Settings);
        let board = h.board.clone();
        h.main
            .update(&mut h.app, |_, w, cx| {
                let segment = board.read(cx).tools.capture_focus.custom.get().cloned();
                segment.unwrap().focus(w, cx);
            })
            .unwrap();
        h.draw(h.main);
        h.press("space");
        let keystroke = Keystroke::parse("space").unwrap();
        h.main
            .update(&mut h.app, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .unwrap();
        h.draw(h.main);
        h.press("cmd-c");
        let mut cx = h.visual();
        cx.simulate_modifiers_change(Modifiers {
            control: true,
            alt: true,
            ..Modifiers::default()
        });
        h.draw(h.main);
        h.board.read_with(&h.app, |b, _| {
            let held = b.tools.recorder.as_ref().unwrap().held;
            assert!(held.control && held.alt && !held.command);
        });
        let off = cx.debug_bounds("Off").unwrap();
        for selector in [
            "Custom",
            "Off",
            "capture-recorder",
            "capture-record-cancel",
            "capture-refusal",
            "capture-hint",
        ] {
            let bounds = cx.debug_bounds(selector).expect(selector);
            assert!(
                bounds.left() >= px(0.) && bounds.right() <= px(480.),
                "{selector} {bounds:?}"
            );
        }
        // One line of text in every segment.
        assert!(off.size.height < px(30.), "{platform:?} {off:?}");
        let first = if platform == Platform::Mac {
            "⌥Space"
        } else {
            "Ctrl+Alt+Space"
        };
        assert_eq!(cx.debug_bounds(first).unwrap().size.height, off.size.height);
    }
}

#[cfg(windows_menu)]
#[::core::prelude::v1::test]
fn windows_menu_keys_wait_and_opening_the_menu_ends_recording() {
    let mut h = Harness::settings(Platform::Windows);
    h.click("Custom");
    for keys in ["alt-f", "f10"] {
        h.press(keys);
        h.board
            .read_with(&h.app, |b, _| assert!(b.windows_menu.is_none(), "{keys}"));
        assert!(h.recording(), "{keys}");
    }
    h.click("windows-menu-button");
    assert!(!h.recording());
    h.board
        .read_with(&h.app, |b, _| assert!(b.windows_menu.is_some()));
}
