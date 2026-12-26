//! Help for the typed date fields. The status bar, or the foot of the full editor, says what
//! to type, what was read or why it was not, and the field's border marks text that cannot
//! be read or has not been applied.

use super::*;
use crate::application::planning::read_date;
use std::time::Duration;

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;

const HINT: &str = "Type a date: tomorrow, fri, 15 jan";
/// How long typing rests before unreadable text is called out.
pub(super) const PAUSE: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(super) struct Typing {
    /// A field and the text in it that has had its pause, or Return.
    judged: Option<(EntityId, SharedString)>,
    timer: Option<Task<()>>,
    /// A field to put the cursor in at the next frame.
    pub(super) focus: Option<Entity<InputState>>,
}

#[derive(Debug, PartialEq)]
pub(super) struct DateHelp {
    pub(super) text: SharedString,
    pub(super) error: bool,
}

/// The message for text in a date field whose saved value is `saved`. `judged` is false while
/// the text may still be half typed.
fn help(value: &str, saved: &str, judged: bool) -> DateHelp {
    let hint = DateHelp {
        text: HINT.into(),
        error: false,
    };
    if value.trim().is_empty() || value == saved {
        return hint;
    }
    match read_date(value, today_date()) {
        Ok(day) => DateHelp {
            text: day.format("%a %-d %b %Y").to_string().into(),
            error: false,
        },
        Err(reason) if judged => DateHelp {
            text: reason.to_string().into(),
            error: true,
        },
        Err(_) => hint,
    }
}

impl Board {
    pub(super) fn date_typed(&mut self, field: &Entity<InputState>, cx: &mut Context<Self>) {
        let typed = (field.entity_id(), field.read(cx).value());

        // The input can report a change after Return without the text having changed.
        if self.editors.dates.judged.as_ref() == Some(&typed) {
            return;
        }
        let pause = cx.background_executor().timer(PAUSE);
        self.editors.dates.judged = None;
        // Replacing the timer cancels the one for the earlier text.
        self.editors.dates.timer = Some(cx.spawn(async move |this, cx| {
            pause.await;
            let _ = this.update(cx, |b, cx| {
                b.editors.dates.judged = Some(typed);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Return or Apply was pressed: says at once what is wrong, with the cursor in the field.
    pub(super) fn date_refused(&mut self, field: &Entity<InputState>, cx: &mut Context<Self>) {
        self.editors.dates.timer = None;
        self.editors.dates.judged = Some((field.entity_id(), field.read(cx).value()));
        self.editors.dates.focus = Some(field.clone());
        cx.notify();
    }

    pub(super) fn focus_refused_date(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy()
            && let Some(field) = self.editors.dates.focus.take()
        {
            field.update(cx, |field, cx| field.focus(w, cx));
        }
    }

    fn date_judged(&self, field: &Entity<InputState>, cx: &App) -> bool {
        self.editors
            .dates
            .judged
            .as_ref()
            .is_some_and(|(id, value)| *id == field.entity_id() && *value == field.read(cx).value())
    }

    /// What to say about the date field that has the cursor, if one does.
    pub(super) fn date_help(&self, w: &Window, cx: &App) -> Option<DateHelp> {
        let planned = match self.editors.panel() {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => {
                Some((plan.date.clone(), String::new()))
            }
            _ => None,
        };
        let (field, saved) = planned
            .into_iter()
            .chain(self.deadline_fields())
            .find(|(field, _)| field.focus_handle(cx).is_focused(w))?;
        let value = field.read(cx).value();
        Some(help(&value, &saved, self.date_judged(&field, cx)))
    }

    /// A date field, marked when its text cannot be read or has not been applied.
    pub(super) fn date_field(
        &self,
        field: &Entity<InputState>,
        saved: String,
        inline: bool,
        p: Palette,
        cx: &App,
    ) -> Div {
        div().min_w_0().child(DateField {
            field: field.clone(),
            saved,
            judged: self.date_judged(field, cx),
            inline,
            busy: self.busy(),
            p,
        })
    }
}

/// The line that shows the help. It stays on one line and gives way to the controls beside it.
pub(super) fn help_line(help: DateHelp, p: Palette) -> Stateful<Div> {
    let error = help.error;
    div()
        .id("date-help")
        .role(Role::Status)
        .aria_label(help.text.clone())
        .flex()
        .flex_1()
        .min_w_0()
        .text_body()
        .text_color(if error { p.accent } else { p.ink })
        .child(
            div()
                .min_w_0()
                .truncate()
                .debug_selector(move || {
                    if error {
                        "date-error".into()
                    } else {
                        "date-help".into()
                    }
                })
                .child(help.text),
        )
}

#[derive(IntoElement)]
struct DateField {
    field: Entity<InputState>,
    saved: String,
    judged: bool,
    inline: bool,
    busy: bool,
    p: Palette,
}

impl RenderOnce for DateField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        let focused = self.field.focus_handle(cx).is_focused(window);
        let value = self.field.read(cx).value();
        let message = help(&value, &self.saved, self.judged || !focused);
        // The placeholders are examples or the chosen day, not names. Only the
        // When field is inline.
        let name = if self.inline { "Date" } else { "Deadline" };
        let label: SharedString = if message.error {
            format!("{name}: {}", message.text).into()
        } else {
            name.into()
        };
        let unapplied = !focused && value.as_ref() != self.saved;
        let red = if p.paper.r > 0.5 {
            rgb(0xb42436)
        } else {
            rgb(0xff939a)
        };
        div()
            .border_1()
            .rounded_md()
            .border_color(if message.error {
                red
            } else if focused || unapplied {
                p.accent
            } else {
                p.field_border
            })
            // A second line round the border, so that the mark is more than a change of hue.
            // The shadow is a filled shape, so the field needs its own background over it.
            .when(message.error, |s| {
                s.bg(p.paper)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(0.), red.into()).spread_radius(px(1.)),
                    ])
                    .debug_selector(|| "date-invalid".into())
            })
            .when(self.inline, |s| s.bg(p.paper))
            .child(
                Input::new(&self.field)
                    .appearance(false)
                    .bordered(false)
                    .disabled(self.busy)
                    .aria_label(label)
                    .when(self.inline, |s| s.h(px(24.)).text_body().text_right()),
            )
    }
}
