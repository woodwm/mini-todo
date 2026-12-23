//! Small independent popup windows never take focus from the current editor.
use super::*;
use bearing_core::reminders::Alert;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

type Actions = Rc<RefCell<VecDeque<(String, String)>>>;

struct Card {
    alert: Alert,
    actions: Actions,
    choosing: bool,
}

impl Card {
    fn action(&self, action: &'static str, label: &'static str, p: Palette) -> Stateful<Div> {
        let key = self.alert.key.clone();
        let events = self.actions.clone();
        let button = if action == "complete" {
            ui::primary(action, label, p)
        } else {
            ui::secondary(action, label, p)
        };
        button.on_click(move |_, w, _| {
            if !key.is_empty() {
                events.borrow_mut().push_back((action.into(), key.clone()));
            }
            w.remove_window();
        })
    }
}

impl Render for Card {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(matches!(
            w.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let actions = div().flex().items_center().gap_1();
        let actions = if self.alert.key.is_empty() {
            actions.child(self.action("dismiss", "Dismiss", p))
        } else if self.choosing {
            actions
                .child(
                    ui::secondary("back", "Back", p).on_click(cx.listener(|this, _, _, cx| {
                        this.choosing = false;
                        cx.notify()
                    })),
                )
                .child(self.action("5", "5 min", p))
                .child(self.action("10", "10 min", p))
                .child(self.action("30", "30 min", p))
                .child(self.action("60", "1 hour", p))
        } else {
            actions
                .child(self.action("complete", "Complete", p))
                .child(ui::secondary("snooze", "Snooze…", p).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.choosing = true;
                        cx.notify()
                    },
                )))
                .child(self.action("open", "Open", p))
        };
        div()
            .size_full()
            .bg(p.paper)
            .text_color(p.ink)
            .border_l_4()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .justify_between()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_detail()
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Bearing  ·  Reminder"),
                    )
                    .child(self.action("close", "×", p).aria_label("Dismiss reminder")),
            )
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.alert.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_body()
                    .text_color(p.muted)
                    .child(self.alert.body.clone()),
            )
            .child(actions)
    }
}

#[derive(Clone, Copy)]
enum State {
    Opening,
    Open(AnyWindowHandle),
    Failed,
}

struct Slot {
    index: usize,
    key: String,
    state: Rc<Cell<State>>,
    // Dropping a pending request cancels it, so a removed card never appears.
    _opening: Task<()>,
}

#[derive(Default)]
pub(super) struct Cards {
    windows: Vec<Slot>,
    actions: Actions,
}

impl Cards {
    pub(super) fn pop(&self) -> Option<(String, String)> {
        self.actions.borrow_mut().pop_front()
    }

    pub(super) fn retain(&mut self, cx: &mut App, keep: impl Fn(&str) -> bool) {
        let open = cx.windows();
        self.windows.retain(|slot| match slot.state.get() {
            State::Opening => keep(&slot.key),
            State::Open(handle) if open.contains(&handle) => {
                if keep(&slot.key) {
                    return true;
                }
                let _ = handle.update(cx, |_, w, _| w.remove_window());
                false
            }
            State::Open(_) | State::Failed => false,
        });
    }

    /// Requests a card. Returns false if there is no room for one. The window
    /// opens later, and `done` reports whether it did.
    pub(super) fn show(
        &mut self,
        alert: Alert,
        cx: &mut App,
        done: impl FnOnce(bool, &mut App) + 'static,
    ) -> bool {
        self.windows
            .retain(|slot| !matches!(slot.state.get(), State::Failed));
        let Some(display) = cx.primary_display() else {
            return false;
        };
        let area = display.visible_bounds();
        let Some(slot) = (0..4).find(|i| {
            !self.windows.iter().any(|slot| slot.index == *i)
                && px((*i + 1) as f32 * 154.) < area.size.height
        }) else {
            return false;
        };
        let bounds = Bounds::new(
            point(
                area.right() - px(380.),
                area.bottom() - px(154. * (slot + 1) as f32),
            ),
            size(px(364.), px(140.)),
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: Some(display.id()),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let key = alert.key.clone();
        let actions = self.actions.clone();
        let request = gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|_| Card {
                alert,
                actions,
                choosing: false,
            })
        });
        let state = Rc::new(Cell::new(State::Opening));
        let opened = state.clone();
        let opening = cx.spawn(async move |cx| {
            let result = request.await;
            let ok = result.is_ok();
            opened.set(result.map_or(State::Failed, |(handle, _)| State::Open(handle)));
            cx.update(|cx| done(ok, cx));
        });
        self.windows.push(Slot {
            index: slot,
            key,
            state,
            _opening: opening,
        });
        true
    }
}
