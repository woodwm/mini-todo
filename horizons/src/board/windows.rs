//! The menus of Windows and Linux, hidden behind a button in the top row.
//!
//! The menu leaves focus on the editor. Moving focus to a popup would commit
//! inline notes on blur and make Undo act on the board instead of the selection.
use super::*;

const POPUP_WIDTH: f32 = 250.;
const SUBMENU_WIDTH: f32 = 158.;
const EDGE: f32 = 6.;
const HEADING_WIDTH: Pixels = px(52.);
pub(super) const BUTTON_WIDTH: Pixels = px(32.);

const HEADINGS: [(&str, &str, &str); 4] = [
    ("File", "f", "windows-file"),
    ("Edit", "e", "windows-edit"),
    ("View", "v", "windows-view"),
    ("Help", "h", "windows-help"),
];

#[derive(Clone, Copy)]
struct MenuColors {
    paper: Rgba,
    ink: Rgba,
    muted: Rgba,
    line: Rgba,
    highlight: Rgba,
    highlighted_text: Rgba,
    disabled: Rgba,
}

impl MenuColors {
    fn new(p: Palette) -> Self {
        #[cfg(target_os = "windows")]
        if let Some(colors) = Self::high_contrast() {
            return colors;
        }
        Self {
            paper: p.paper,
            ink: p.ink,
            muted: p.muted,
            line: p.line,
            highlight: p.wash,
            highlighted_text: p.ink,
            disabled: Rgba { a: 0.45, ..p.ink },
        }
    }

    #[cfg(target_os = "windows")]
    fn high_contrast() -> Option<Self> {
        use windows_sys::Win32::{
            Graphics::Gdi::{
                COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_MENU, COLOR_MENUTEXT,
                GetSysColor,
            },
            UI::{
                Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
                WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
            },
        };
        let mut settings = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SPI_GETHIGHCONTRAST writes one HIGHCONTRASTW of the supplied size.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                settings.cbSize,
                std::ptr::from_mut(&mut settings).cast(),
                0,
            )
        };
        if ok == 0 || settings.dwFlags & HCF_HIGHCONTRASTON == 0 {
            return None;
        }
        // COLORREF packs red into the low byte. GPUI takes 0xRRGGBB.
        let color = |index| rgb(unsafe { GetSysColor(index) }.swap_bytes() >> 8);
        let ink = color(COLOR_MENUTEXT);
        Some(Self {
            paper: color(COLOR_MENU),
            ink,
            muted: ink,
            line: ink,
            highlight: color(COLOR_HIGHLIGHT),
            highlighted_text: color(COLOR_HIGHLIGHTTEXT),
            disabled: color(COLOR_GRAYTEXT),
        })
    }
}

pub(super) struct OpenMenu {
    heading: usize,
    row: Option<usize>,
    child: Option<usize>,
}

fn enabled(item: &MenuItem) -> bool {
    match item {
        MenuItem::Action { disabled, .. } => !disabled,
        MenuItem::Submenu(menu) => !menu.disabled && menu.items.iter().any(enabled),
        _ => false,
    }
}

fn step(menu: &Menu, current: Option<usize>, reverse: bool) -> Option<usize> {
    let len = menu.items.len();
    let start = current.unwrap_or(if reverse { 0 } else { len.saturating_sub(1) });
    (1..=len)
        .map(|i| (start + if reverse { len - i } else { i }) % len)
        .find(|&i| enabled(&menu.items[i]))
}

// Menu hints remain visible when focus disables a command. GPUI's
// keystroke_text_for uses the active context and falls back to action names.
fn shortcut(action: &dyn Action, cx: &App) -> String {
    if action.as_any().is::<crate::Quit>() {
        return "Alt+F4".into();
    }
    // The global shortcut belongs to the platform, so no key binding names it.
    if action.as_any().is::<capture::QuickCapture>() {
        return capture::shortcut_label();
    }
    let keymap = cx.key_bindings();
    let keys = keymap.borrow();
    for binding in keys.bindings_for_action(action) {
        if let [key] = binding.keystrokes() {
            let mods = key.modifiers();
            if mods.control || (cfg!(target_os = "macos") && mods.platform) {
                let shift = if mods.shift { "Shift+" } else { "" };
                return format!("Ctrl+{shift}{}", key.key().to_uppercase());
            }
        }
    }
    String::new()
}

pub(super) fn install(window: &mut Window, cx: &mut Context<Board>) {
    let listener = cx.listener(Board::menu_key);
    let keys = cx.intercept_keystrokes(listener);
    let activation = cx.observe_window_activation(window, |b, w, cx| {
        if !w.is_window_active() {
            b.windows_menu = None;
        }
        cx.notify();
    });
    cx.on_release(move |_, _| drop((keys, activation))).detach();
}

impl Board {
    fn open_heading(&mut self, heading: usize, keyboard: bool, w: &Window, cx: &mut Context<Self>) {
        let row = if keyboard {
            step(&self.windows_menus(w, cx)[heading], None, false)
        } else {
            None
        };
        self.stop_recording(cx);
        self.windows_menu = Some(OpenMenu {
            heading,
            row,
            child: None,
        });
        cx.notify();
    }

    fn menu_key(&mut self, event: &KeystrokeEvent, w: &mut Window, cx: &mut Context<Self>) {
        // Other windows, such as Quick Capture, keep their own keys. So does a shortcut
        // being recorded.
        if w.window_handle() != self.window
            || w.has_active_prompt()
            || self.tools.recorder.is_some()
        {
            return;
        }
        // GPUI synthesizes bare "alt" on release when no other input intervenes.
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let alt = mods.alt && !mods.control && !mods.platform && !mods.shift;
        let plain = mods == Modifiers::default();
        let mnemonic = HEADINGS.iter().position(|(_, k, _)| *k == key);
        if (alt || plain && self.windows_menu.is_some())
            && let Some(ix) = mnemonic
        {
            self.open_heading(ix, true, w, cx);
        } else if plain && matches!(key, "alt" | "f10") {
            if self.windows_menu.take().is_none() {
                self.open_heading(0, true, w, cx);
            }
        } else if let Some(state) = self.windows_menu.as_ref() {
            // Leave Alt+Space, Alt+F4, AltGr and application shortcuts to the system.
            if !plain {
                self.windows_menu = None;
                cx.notify();
                return;
            }
            let ix = state.heading;
            let menus = self.windows_menus(w, cx);
            let menu = &menus[ix];
            let row = state.row.and_then(|i| menu.items.get(i));
            let child = match row {
                Some(MenuItem::Submenu(sub)) if state.child.is_some() => Some(sub),
                _ => None,
            };
            let selected = match child {
                Some(sub) => state.child.and_then(|i| sub.items.get(i)),
                None => row,
            };
            let state = self.windows_menu.as_mut().unwrap();
            match key {
                "escape" | "left" if child.is_some() => state.child = None,
                "escape" | "tab" => self.windows_menu = None,
                "up" | "down" => {
                    if let Some(sub) = child {
                        state.child = step(sub, state.child, key == "up");
                    } else {
                        state.row = step(menu, state.row, key == "up");
                    }
                }
                "right" | "enter" | "space" if matches!(selected, Some(MenuItem::Submenu(_))) => {
                    if let Some(MenuItem::Submenu(sub)) = row {
                        state.child = step(sub, None, false);
                    }
                }
                "left" | "right" => {
                    let offset = if key == "left" { menus.len() - 1 } else { 1 };
                    self.open_heading((ix + offset) % menus.len(), true, w, cx);
                }
                "enter" | "space" => {
                    if let Some(MenuItem::Action {
                        action,
                        disabled: false,
                        ..
                    }) = selected
                    {
                        self.windows_menu = None;
                        w.dispatch_action(action.boxed_clone(), cx);
                    }
                }
                _ => {}
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    /// The button at the start of the top row. While a menu is open, the headings
    /// cover the toolbar beside it.
    pub(super) fn windows_menu_bar(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = MenuColors::new(p);
        let open = self.windows_menu.is_some();
        let button = div()
            .id("windows-menu-button")
            .debug_selector(|| "windows-menu-button".into())
            .group("windows-menu-button")
            .role(Role::Button)
            .aria_label("Menu")
            .aria_expanded(open)
            .tooltip(planning::hint("Menu"))
            .occlude()
            .cursor_pointer()
            .relative()
            .w(BUTTON_WIDTH)
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .hover(|s| s.bg(p.highlight))
            .child(
                icon("menu", p.ink)
                    .group_hover("windows-menu-button", |s| s.text_color(p.highlighted_text)),
            )
            .child(self.record_menu_bounds())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    b.open_heading(0, false, w, cx);
                }),
            );
        div()
            .relative()
            .flex_none()
            .h(TITLE_ROW - px(2.))
            .flex()
            .items_center()
            .child(button)
            .when(open, |s| {
                let strip = self
                    .menu_headings(p, w, cx)
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .pr_1()
                    .bg(p.paper)
                    .border_r_1()
                    .border_color(p.line)
                    .child(self.record_menu_bounds());
                s.child(deferred(strip).with_priority(10))
            })
            .into_any_element()
    }

    // Outside presses and the popup need to know where the menus were painted.
    fn record_menu_bounds(&self) -> impl IntoElement {
        let painted = self.menu_bounds.clone();
        canvas(move |bounds, _, _| painted.set(bounds), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }

    fn menu_headings(&self, p: MenuColors, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let show_keys = self.windows_menu.is_some() || w.modifiers().alt;
        div()
            .id("windows-menus")
            .role(Role::MenuBar)
            .flex()
            .flex_none()
            .items_center()
            .occlude()
            .text_detail()
            .text_color(if w.is_window_active() { p.ink } else { p.muted })
            // The workspace has its own surface for presses outside an open menu.
            .on_mouse_down_out(cx.listener(|b, e: &MouseDownEvent, w, cx| {
                if e.position.y < workspace_top(w) && b.windows_menu.take().is_some() {
                    cx.notify();
                }
            }))
            // A press between headings must not move the window.
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .children(
                HEADINGS
                    .into_iter()
                    .enumerate()
                    .map(|(ix, (title, mnemonic, id))| {
                        let open = self.windows_menu.as_ref().is_some_and(|m| m.heading == ix);
                        div()
                            .id(id)
                            .debug_selector(move || id.into())
                            .role(Role::MenuItem)
                            .aria_label(title)
                            .aria_keyshortcuts(format!("Alt+{}", mnemonic.to_uppercase()))
                            .aria_expanded(open)
                            .occlude()
                            .cursor_pointer()
                            .w(HEADING_WIDTH)
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .hover(|s| s.bg(p.highlight).text_color(p.highlighted_text))
                            .when(open, |s| s.bg(p.highlight).text_color(p.highlighted_text))
                            .child(StyledText::new(title).with_highlights(show_keys.then(|| {
                                (
                                    0..mnemonic.len(),
                                    HighlightStyle {
                                        underline: Some(UnderlineStyle {
                                            thickness: px(1.),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    },
                                )
                            })))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |b, _, w, cx| {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    if open {
                                        b.windows_menu = None;
                                        cx.notify()
                                    } else {
                                        b.open_heading(ix, false, w, cx);
                                    }
                                }),
                            )
                            .on_hover(cx.listener(move |b, over: &bool, w, cx| {
                                if *over && b.windows_menu.as_ref().is_some_and(|m| m.heading != ix)
                                {
                                    b.open_heading(ix, false, w, cx);
                                }
                            }))
                    }),
            )
    }

    /// The open menu, over the whole window below the top row.
    pub(super) fn windows_popup(
        &self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = MenuColors::new(p);
        let state = self.windows_menu.as_ref()?;
        let menus = self.windows_menus(w, cx);
        let menu = &menus[state.heading];
        // Reserve the flyout width before hovering so the parent never moves
        // under the pointer or obscures the submenu arrow at the minimum size.
        let reserve = if menu
            .items
            .iter()
            .any(|item| matches!(item, MenuItem::Submenu(_)))
        {
            SUBMENU_WIDTH
        } else {
            0.
        };
        // The button and the headings it shows start at the same place.
        let left = (self.menu_bounds.get().left() + HEADING_WIDTH * state.heading as f32)
            .min(view_size(w).width - px(POPUP_WIDTH + reserve + EDGE))
            .max(px(0.));
        let popup = self.popup(menu, false, p, cx).left(left).top_0();
        let mut surface = div()
            .absolute()
            .inset_0()
            .top(workspace_top(w))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|b, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    b.windows_menu = None;
                    cx.notify();
                }),
            )
            .child(popup);
        if let Some(i) = state.row
            && state.child.is_some()
            && let Some(MenuItem::Submenu(sub)) = menu.items.get(i)
        {
            let y = menu.items[..i]
                .iter()
                .map(|item| {
                    if matches!(item, MenuItem::Separator) {
                        9.
                    } else {
                        28.
                    }
                })
                .sum::<f32>();
            let top = px(y)
                .min(workspace_size(w).height - px(sub.items.len() as f32 * 28. + 14.))
                .max(px(0.));
            let sub_left = left + px(POPUP_WIDTH);
            surface = surface.child(self.popup(sub, true, p, cx).left(sub_left).top(top));
        }
        Some(deferred(surface).with_priority(10).into_any_element())
    }

    fn popup(
        &self,
        menu: &Menu,
        nested: bool,
        p: MenuColors,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = self.windows_menu.as_ref().unwrap();
        let selected = if nested { state.child } else { state.row };
        let id = if nested {
            "windows-submenu"
        } else {
            "windows-popup"
        };
        div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Menu)
            .aria_label(menu.name.clone())
            .absolute()
            .occlude()
            .flex()
            .flex_col()
            .p_1()
            .bg(p.paper)
            .text_detail()
            .rounded_lg()
            .border_1()
            .border_color(p.line)
            .shadow_lg()
            .w(px(if nested { SUBMENU_WIDTH } else { POPUP_WIDTH }))
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .children(menu.items.iter().enumerate().map(|(i, item)| {
                let (label, checked, hint, action) = match item {
                    MenuItem::Action {
                        name,
                        action,
                        checked,
                        ..
                    } => {
                        let hint = shortcut(action.as_ref(), cx);
                        (name.clone(), *checked, hint, Some(action.boxed_clone()))
                    }
                    MenuItem::Submenu(sub) => (sub.name.clone(), false, "›".to_string(), None),
                    _ => {
                        return div()
                            .h(px(9.))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(div().h(px(1.)).bg(p.line))
                            .into_any_element();
                    }
                };
                let active = selected == Some(i);
                let available = enabled(item);
                let first = match item {
                    MenuItem::Submenu(sub) => step(sub, None, false),
                    _ => None,
                };
                div()
                    .id((id, i))
                    .debug_selector(move || format!("{id}-{i}"))
                    .role(Role::MenuItem)
                    .aria_label(label.clone())
                    .aria_selected(active)
                    .when(!hint.is_empty(), |s| s.aria_keyshortcuts(hint.clone()))
                    .when(!available, |s| s.aria_description("Unavailable"))
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .px_2()
                    .rounded_md()
                    .text_color(if available { p.ink } else { p.disabled })
                    .when(active && available, |s| {
                        s.bg(p.highlight).text_color(p.highlighted_text)
                    })
                    .child(div().w(px(18.)).child(if checked { "✓" } else { "" }))
                    .child(label)
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_caption()
                            .when(available && !active, |s| s.text_color(p.muted))
                            .child(hint),
                    )
                    .on_hover(cx.listener(move |b, over: &bool, _, cx| {
                        if *over && let Some(state) = b.windows_menu.as_mut() {
                            if nested {
                                state.child = Some(i)
                            } else {
                                state.row = Some(i);
                                state.child = first;
                            }
                            cx.notify()
                        }
                    }))
                    .when(available, |s| {
                        // The popup already protects editor focus on mouse-down.
                        // A click requires releasing over the same item.
                        s.cursor_pointer().on_click(cx.listener(move |b, _, w, cx| {
                            cx.stop_propagation();
                            if let Some(action) = &action {
                                b.windows_menu = None;
                                w.dispatch_action(action.boxed_clone(), cx)
                            } else if let Some(state) = b.windows_menu.as_mut() {
                                state.row = Some(i);
                                state.child = first;
                            }
                            cx.notify()
                        }))
                    })
                    .into_any_element()
            }))
    }
}
