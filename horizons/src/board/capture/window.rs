//! The Windows and Linux capture window. It holds its own draft, so the board window keeps
//! its fields and popovers.
use super::*;
use gpui_kit::base::input::{Escape, MoveDown, MoveUp};

pub(super) const CONTEXT: &str = "QuickCapture";
const WIDTH: f32 = 480.;
const ROW: f32 = 28.;
const MAX_ROWS: usize = 5;

#[derive(Default)]
enum Slot {
    #[default]
    Closed,
    Opening(#[allow(dead_code, reason = "dropping the task cancels the window")] Task<()>),
    Open(AnyWindowHandle, Entity<CaptureWindow>),
}

#[derive(Default)]
struct Current(Slot);
impl Global for Current {}

pub(super) struct CaptureWindow {
    board: WeakEntity<Board>,
    pub(super) field: Entity<InputState>,
    boards: Vec<(i64, SharedString)>,
    /// Zero is "No board". Board `n` is `boards[n - 1]`.
    pub(super) selected: usize,
    pub(super) saving: bool,
    pub(super) error: Option<SharedString>,
    scroll: ScrollHandle,
    _submit: Subscription,
}

#[cfg(all(test, any(windows_menu, all(target_os = "macos", feature = "preview"))))]
pub(super) fn current(cx: &App) -> Option<(AnyWindowHandle, Entity<CaptureWindow>)> {
    match &cx.try_global::<Current>()?.0 {
        Slot::Open(handle, view) => Some((*handle, view.clone())),
        _ => None,
    }
}

/// Opens the capture window, or brings back the open one with its text.
pub(super) fn open(board: &WeakEntity<Board>, cx: &mut App) {
    let Some(entity) = board.upgrade() else {
        return;
    };
    if entity.read(cx).operations.recovery().is_some() {
        return;
    }
    match std::mem::take(&mut cx.default_global::<Current>().0) {
        Slot::Opening(task) => {
            cx.global_mut::<Current>().0 = Slot::Opening(task);
            return;
        }
        Slot::Open(handle, view) => {
            let shown = handle.update(cx, |_, w, cx| {
                w.activate_window();
                view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.focus(w, cx)));
            });
            if shown.is_ok() {
                cx.global_mut::<Current>().0 = Slot::Open(handle, view);
                return;
            }
        }
        Slot::Closed => {}
    }
    let state = entity.read(cx);
    let title = if state.demo {
        "Quick Capture — Bearing Demo"
    } else {
        "Quick Capture — Bearing"
    };
    let boards: Vec<(i64, SharedString)> = state
        .capture_boards()
        .map(|p| (p.id, p.name.clone().into()))
        .collect();
    let rows = (boards.len() + 1).min(MAX_ROWS);
    let bounds = Bounds::centered(None, size(px(WIDTH), px(202. + ROW * rows as f32)), cx);
    let options = WindowOptions {
        app_id: Some("com.woodwm.horizons".into()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..Default::default()
        }),
        // Windows keeps a pop-up above other apps. An X11 pop-up would bypass the window
        // manager and never receive the keyboard, so Linux uses an ordinary window.
        kind: if cfg!(target_os = "windows") {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let board = board.clone();
    let request = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| CaptureWindow::new(board, boards, window, cx));
        let guard = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            !guard.upgrade().is_some_and(|v| v.read(cx).saving)
        });
        view
    });
    let opening = cx.spawn(async move |cx| {
        let result = request.await;
        cx.update(|cx| {
            cx.global_mut::<Current>().0 = match result {
                Ok((handle, view)) => {
                    let _ = handle.update(cx, |_, w, cx| {
                        w.activate_window();
                        view.update(cx, |v, cx| v.field.update(cx, |f, cx| f.focus(w, cx)));
                    });
                    Slot::Open(handle, view)
                }
                Err(error) => {
                    entity.update(cx, |b, cx| {
                        b.error = Some(format!("Could not open Quick Capture: {error}"));
                        cx.notify();
                    });
                    Slot::Closed
                }
            };
        });
    });
    cx.global_mut::<Current>().0 = Slot::Opening(opening);
}

impl CaptureWindow {
    fn new(
        board: WeakEntity<Board>,
        boards: Vec<(i64, SharedString)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Task title or #tag"));
        let submit = cx.subscribe_in(&field, window, |this, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.submit(w, cx);
            }
        });
        Self {
            board,
            field,
            boards,
            selected: 0,
            saving: false,
            error: None,
            scroll: ScrollHandle::new(),
            _submit: submit,
        }
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let title = self.field.read(cx).value().trim().to_owned();
        if title.is_empty() {
            self.field.update(cx, |f, cx| f.focus(window, cx));
            return;
        }
        let project = self
            .selected
            .checked_sub(1)
            .and_then(|i| self.boards.get(i))
            .map(|(id, _)| *id);
        let view = cx.weak_entity();
        let handle = window.window_handle();
        let finish: Finish = Box::new(move |error, cx| {
            let error = error.map(|e| SharedString::from(e.to_owned()));
            // The window is gone if Bearing quit meanwhile.
            let _ = handle.update(cx, |_, w, cx| {
                let _ = view.update(cx, |v, cx| v.finish(error, w, cx));
            });
        });
        self.saving = true;
        self.error = None;
        let saved = self
            .board
            .update(cx, |b, cx| b.quick_capture(title, project, finish, cx));
        match saved {
            Ok(Ok(())) => cx.notify(),
            Ok(Err(error)) => self.finish(Some(error.into()), window, cx),
            Err(_) => self.finish(Some("Bearing is closing.".into()), window, cx),
        }
    }

    fn finish(&mut self, error: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.saving = false;
        if error.is_none() {
            window.remove_window();
        } else {
            self.error = error;
            self.field.update(cx, |f, cx| f.focus(window, cx));
            cx.notify();
        }
    }

    fn cancel(&mut self, window: &mut Window) {
        if !self.saving {
            window.remove_window();
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.saving {
            self.selected = index.min(self.boards.len());
            self.scroll.scroll_to_item(self.selected);
            cx.notify();
        }
    }

    fn board_list(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let names = std::iter::once(SharedString::from("No board"))
            .chain(self.boards.iter().map(|(_, name)| name.clone()));
        div()
            .id("capture-boards")
            .role(Role::RadioGroup)
            .aria_label("Board")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(names.enumerate().map(|(i, name)| {
                let active = i == self.selected;
                div()
                    .id(("capture-board", i))
                    .debug_selector(move || format!("capture-board-{i}"))
                    .role(Role::RadioButton)
                    .aria_label(name.clone())
                    .aria_toggled(if active {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .h(px(ROW))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.wash))
                    .when(active, |s| {
                        s.bg(p.wash)
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(
                        div()
                            .w(px(16.))
                            .when(active, |s| s.child(icon("check", p.accent))),
                    )
                    .child(div().min_w_0().truncate().child(name))
                    // Keep typing in the title field.
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .on_click(cx.listener(move |v, _, _, cx| v.select(i, cx)))
            }))
    }
}

impl Render for CaptureWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(theme::is_dark(window, cx));
        let (status, color) = match &self.error {
            Some(error) => (error.clone(), ui::red(p)),
            None if self.saving => ("Saving…".into(), p.muted),
            None => (
                "No board saves to Backlog · ↑↓ choose a board · Enter to add · Esc to cancel"
                    .into(),
                p.muted,
            ),
        };
        div()
            .key_context(CONTEXT)
            .capture_action(cx.listener(|v, _: &Escape, w, cx| {
                cx.stop_propagation();
                v.cancel(w);
            }))
            .capture_action(
                cx.listener(|v, _: &MoveUp, _, cx| v.select(v.selected.saturating_sub(1), cx)),
            )
            .capture_action(cx.listener(|v, _: &MoveDown, _, cx| v.select(v.selected + 1, cx)))
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .bg(p.paper)
            .text_color(p.ink)
            .text_body()
            .child(
                ui::field(&self.field, self.saving, p)
                    .id("capture-title")
                    .role(Role::Group)
                    .aria_label("Task title"),
            )
            .child(div().text_detail().text_color(p.muted).child("Board"))
            .child(self.board_list(p, cx))
            .child(
                div()
                    .id("capture-status")
                    .debug_selector(|| "capture-status".into())
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .h(px(36.))
                    .flex_shrink_0()
                    .text_detail()
                    .text_color(color)
                    .line_clamp(2)
                    .child(status),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(self.saving, |s| s.opacity(0.45))
                    .child(
                        ui::secondary("capture-cancel", "Cancel", p)
                            .debug_selector(|| "capture-cancel".into())
                            .on_click(cx.listener(|v, _, w, _| v.cancel(w))),
                    )
                    .child(
                        ui::primary("capture-add", "Add", p)
                            .aria_label("Add task")
                            .debug_selector(|| "capture-add".into())
                            .on_click(cx.listener(|v, _, w, cx| v.submit(w, cx))),
                    ),
            )
    }
}
