//! Quick Capture's settings: the segments, and the box that records a custom shortcut.
//!
//! The shortcut in use stays registered while recording; its presses are ignored. Recording
//! is one `Option` in the board's settings state. Dropping it drops the key interceptor and
//! the focus and window observers with it, so no path can leave one of them behind.
use super::super::settings::setting_choice;
use super::*;
use std::cell::OnceCell;

pub(in crate::board) struct Recorder {
    pub(super) held: Mods,
    /// Why the last keys were refused.
    pub(super) message: Option<SharedString>,
    /// Accepted keys that the platform has not answered for yet.
    pending: Option<Choice>,
    _subscriptions: [Subscription; 3],
}

/// Focus handles that outlive one recording.
#[derive(Default)]
pub(in crate::board) struct Focus {
    /// The box, with the buttons in it.
    pub(super) area: OnceCell<FocusHandle>,
    /// The Custom segment, where focus returns.
    pub(super) custom: OnceCell<FocusHandle>,
}

impl Board {
    fn shortcut_area(&self, cx: &App) -> FocusHandle {
        let focus = &self.tools.capture_focus;
        focus.area.get_or_init(|| cx.focus_handle()).clone()
    }

    fn record_shortcut(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let area = self.shortcut_area(cx);
        let listener = cx.listener(Self::record_key);
        let subscriptions = [
            cx.intercept_keystrokes(listener),
            cx.on_focus_out(&area, w, |b, _, _, cx| b.stop_recording(cx)),
            cx.observe_window_activation(w, |b, w, cx| {
                if !w.is_window_active() {
                    b.stop_recording(cx)
                }
            }),
        ];
        self.tools.recorder = Some(Recorder {
            held: Mods::default(),
            message: None,
            pending: None,
            _subscriptions: subscriptions,
        });
        global::clear_failure();
        area.focus(w, cx);
        cx.notify()
    }

    /// Leaves the shortcut as it is.
    pub(in crate::board) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.tools.recorder.take().is_some() {
            cx.notify()
        }
    }

    fn cancel_recording(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        match self.tools.capture_focus.custom.get() {
            Some(segment) => segment.focus(w, cx),
            None => self.focus.focus(w, cx),
        }
    }

    /// Takes every key while recording, ahead of menus, key bindings and the page.
    fn record_key(&mut self, event: &KeystrokeEvent, w: &mut Window, cx: &mut Context<Self>) {
        if w.window_handle() != self.window || w.has_active_prompt() {
            return;
        }
        let area = self.shortcut_area(cx);
        let inside = area.is_focused(w) || area.contains_focused(w, cx);
        if !inside || self.page != Page::Settings {
            self.stop_recording(cx);
            return;
        }
        let key = event.keystroke.key.as_str();
        let held = event.keystroke.modifiers;
        let plain = !held.control && !held.alt && !held.platform;
        // Tab leaves the box, and Enter or Space presses Cancel once it has focus.
        if plain && (key == "tab" || matches!(key, "enter" | "space") && !area.is_focused(w)) {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        // GPUI reports a modifier tapped on its own as a key.
        if matches!(key, "shift" | "control" | "alt" | "platform" | "function") {
            return;
        }
        if plain && !held.shift && key == "escape" {
            self.cancel_recording(w, cx);
            return;
        }
        let Some(recorder) = &mut self.tools.recorder else {
            return;
        };
        if recorder.pending.is_some() {
            return;
        }
        let platform = Platform::current();
        let (mods, key) =
            physical_key().unwrap_or_else(|| super::shortcut::from_keystroke(&event.keystroke));
        match Shortcut::check(mods, key, platform) {
            Ok(shortcut) => {
                let choice = Choice::of(shortcut, platform);
                recorder.pending = Some(choice);
                recorder.message = None;
                global::set_choice(choice, cx);
            }
            Err(message) => recorder.message = Some(message.into()),
        }
        cx.notify()
    }

    /// Answers whether recording is under way. The keys in use reach the app as this
    /// rather than as a key press.
    pub(super) fn shortcut_pressed_while_recording(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(recorder) = &mut self.tools.recorder else {
            return false;
        };
        let keys = global::shortcut_label();
        recorder.message =
            Some(format!("{keys} is already your shortcut. Press another, or Escape.").into());
        cx.notify();
        true
    }

    /// Ends recording once the platform accepts the keys, or shows why it did not.
    pub(super) fn shortcut_reported(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let Some(recorder) = &mut self.tools.recorder else {
            return;
        };
        if recorder.pending != Some(choice) {
            return;
        }
        recorder.pending = None;
        // An accepted choice is the active one, even if saving it failed.
        if global::active_choice() == Some(choice) {
            self.tools.recorder = None;
            // The box keeps focus, unless a fixed shortcut was typed and it goes away.
            if matches!(choice, Choice::Preset(_)) {
                let window = self.window;
                let area = self.shortcut_area(cx);
                if let Some(segment) = self.tools.capture_focus.custom.get().cloned() {
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| {
                            if area.is_focused(w) {
                                segment.focus(w, cx)
                            }
                        });
                    });
                }
            }
        } else {
            recorder.message = global::refusal(choice).map(Into::into);
            global::clear_failure();
        }
        cx.notify()
    }

    fn choose_shortcut(&mut self, choice: Choice, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        global::set_choice(choice, cx);
        cx.notify()
    }

    fn choose_custom(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tools.recorder.is_some() {
            return;
        }
        match global::saved_custom() {
            None => self.record_shortcut(w, cx),
            Some(custom) => {
                let choice = Choice::Custom(custom);
                if global::active_choice() != Some(choice) {
                    self.choose_shortcut(choice, cx)
                }
            }
        }
    }

    pub(in crate::board) fn quick_capture_settings(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let platform = Platform::current();
        let active = global::active_choice();
        let recording = self.tools.recorder.is_some();
        let on_custom = matches!(active, Some(Choice::Custom(_)));
        // "Ctrl+Shift+Space" needs more room than the Mac symbols.
        let width = if platform == Platform::Mac {
            320.
        } else {
            420.
        };
        let segment = |label: String, selected: bool| {
            setting_choice("Quick Capture", label, selected, p)
                .flex_auto()
                .px_1()
        };
        let preset = |n: u8, cx: &mut Context<Self>| {
            let choice = Choice::Preset(n);
            segment(choice.label(platform), !recording && active == Some(choice))
                .on_click(cx.listener(move |b, _, _, cx| b.choose_shortcut(choice, cx)))
        };
        let custom_focus = self
            .tools
            .capture_focus
            .custom
            .get_or_init(|| cx.focus_handle().tab_stop(true))
            .clone();
        let segments = ui::segments(p)
            .w_full()
            .max_w(px(width))
            .child(preset(0, cx))
            .child(preset(1, cx))
            .child(
                segment("Custom".into(), recording || on_custom)
                    .track_focus(&custom_focus)
                    .on_click(cx.listener(|b, _, w, cx| b.choose_custom(w, cx))),
            )
            .child(
                segment("Off".into(), !recording && active == Some(Choice::Off))
                    .on_click(cx.listener(|b, _, _, cx| b.choose_shortcut(Choice::Off, cx))),
            );
        let hint = global::hint();
        div()
            .child(
                div()
                    .id("capture-hint")
                    .debug_selector(|| "capture-hint".into())
                    .role(Role::Status)
                    .aria_label(hint.clone())
                    .max_w(px(720.))
                    .text_color(p.muted)
                    .mb_2()
                    .child(hint),
            )
            .child(segments)
            .when(recording || on_custom || global::custom_refused(), |s| {
                s.child(self.shortcut_box(width, p, cx))
            })
    }

    fn shortcut_box(&self, width: f32, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let platform = Platform::current();
        let recorder = self.tools.recorder.as_ref();
        let recording = recorder.is_some();
        let area = self.shortcut_area(cx).tab_stop(recording);
        let keys: SharedString = match recorder {
            Some(Recorder {
                pending: Some(choice),
                ..
            }) => format!("Setting {}…", choice.label(platform)).into(),
            Some(r) if r.held != Mods::default() => format!("{}…", r.held.text(platform)).into(),
            Some(_) => "Press the new shortcut…".into(),
            None => match (global::active_choice(), global::saved_custom()) {
                // The desktop may have assigned other keys than the ones asked for.
                (Some(Choice::Custom(_)), _) => global::shortcut_label().into(),
                (_, Some(custom)) => custom.text(platform).into(),
                _ => "No custom shortcut".into(),
            },
        };
        let button = if recording {
            ui::secondary("capture-record-cancel", "Cancel", p)
                .aria_label("Cancel recording")
                .debug_selector(|| "capture-record-cancel".into())
                .on_click(cx.listener(|b, _, w, cx| b.cancel_recording(w, cx)))
        } else {
            ui::secondary("capture-change", "Change…", p)
                .aria_label("Change custom shortcut")
                .debug_selector(|| "capture-change".into())
                .on_click(cx.listener(|b, _, w, cx| b.record_shortcut(w, cx)))
        };
        let row = div()
            .id("capture-recorder")
            .debug_selector(|| "capture-recorder".into())
            .track_focus(&area)
            .role(Role::Group)
            .aria_label(if recording {
                "Recording a Quick Capture shortcut. Press the new keys, or Escape to cancel."
                    .to_owned()
            } else {
                format!("Custom Quick Capture shortcut {keys}")
            })
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .max_w(px(width))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(if recording { p.accent } else { p.line })
            .when(recording, |s| s.bg(p.today))
            .on_modifiers_changed(cx.listener(|b, e: &ModifiersChangedEvent, _, cx| {
                if let Some(recorder) = &mut b.tools.recorder {
                    recorder.held = Mods {
                        control: e.modifiers.control,
                        alt: e.modifiers.alt,
                        shift: e.modifiers.shift,
                        command: e.modifiers.platform,
                    };
                    cx.notify()
                }
            }))
            .child(
                div()
                    .id("capture-keys")
                    .role(Role::Label)
                    .aria_label(keys.clone())
                    .aria_value(keys.clone())
                    .flex_1()
                    .min_w_0()
                    .when(!recording, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .child(keys),
            )
            .child(button.bg(p.wash));
        let message = recorder.and_then(|r| r.message.clone());
        div().mt_2().child(row).when_some(message, |s, message| {
            s.child(
                div()
                    .id("capture-refusal")
                    .debug_selector(|| "capture-refusal".into())
                    .role(Role::Status)
                    .aria_label(message.clone())
                    .max_w(px(width))
                    .mt_1()
                    .text_detail()
                    .text_color(ui::red(p))
                    .child(message),
            )
        })
    }
}

/// The key being pressed as the system knows it, which is surer than the character GPUI
/// reports. Tests simulate characters only.
fn physical_key() -> Option<(Mods, Option<Key>)> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        super::native::pressed_key()
    }
    #[cfg(all(target_os = "windows", not(test)))]
    {
        super::win32::pressed_key()
    }
    #[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
    {
        None
    }
}
