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
        let p = Palette::new(theme::is_dark(w, cx)).with_ring(w.last_input_was_keyboard());
        let actions = div().flex().items_center().gap_1();
        let snooze = |action, label, name| self.action(action, label, p).aria_label(name);
        let actions = if self.alert.key.is_empty() {
            actions.child(
                self.action("dismiss", "Dismiss", p)
                    .aria_label("Dismiss reminder"),
            )
        } else if self.choosing {
            actions
                .child(
                    ui::secondary("back", "Back", p)
                        .aria_label("Back to reminder actions")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choosing = false;
                            cx.notify()
                        })),
                )
                .child(snooze("5", "5 min", "Snooze for 5 minutes"))
                .child(snooze("10", "10 min", "Snooze for 10 minutes"))
                .child(snooze("30", "30 min", "Snooze for 30 minutes"))
                .child(snooze("60", "1 hour", "Snooze for 1 hour"))
        } else {
            actions
                .child(
                    self.action("complete", "Complete", p)
                        .aria_label("Complete task"),
                )
                .child(
                    ui::secondary("snooze", "Snooze…", p)
                        .aria_label("Snooze reminder…")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.choosing = true;
                            cx.notify()
                        })),
                )
                .child(self.action("open", "Open", p).aria_label("Open task"))
        };
        let when = chrono::DateTime::from_timestamp(self.alert.at, 0)
            .filter(|_| self.alert.at > 0)
            .map(|at| at.with_timezone(&Local).format("%-d %b at %H:%M"));
        div()
            .id("reminder-card")
            .role(Role::Group)
            .aria_label(format!("Bearing reminder: {}", self.alert.title))
            .when_some(when, |s, when| {
                s.aria_description(format!("Reminder time {when}"))
            })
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
            .child(ui::readable(
                div().truncate().font_weight(FontWeight::SEMIBOLD),
                "reminder-title",
                self.alert.title.clone(),
            ))
            .child(ui::readable(
                div().truncate().text_body().text_color(p.muted),
                "reminder-body",
                self.alert.body.clone(),
            ))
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn a_reminder_card_reads_its_task_time_and_buttons() {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (_, cx) = app.add_window_view(|_, _| Card {
        alert: Alert {
            key: "1_due".into(),
            id: 1,
            title: "Review the plan".into(),
            body: "Due 2027-01-04".into(),
            at: 0,
        },
        actions: Actions::default(),
        choosing: false,
    });
    cx.simulate_accessibility_activation();
    let card = ui::node(cx, "Bearing reminder: Review the plan");
    assert_eq!(card["role"], "Group");
    assert_eq!(ui::node(cx, "Due 2027-01-04")["value"], "Due 2027-01-04");
    assert_eq!(ui::node(cx, "Complete task")["role"], "Button");
    assert_eq!(ui::node(cx, "Dismiss reminder")["role"], "Button");
}
