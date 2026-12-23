use super::*;
use crate::application::planning::{DateError, read_date};

mod date_options;
mod open_panels;
mod plan;
mod plan_editor;
mod save;
mod schedule_keys;
mod time_picker;
pub(super) use plan::Plan;
use plan::{Endpoint, Section};

#[derive(Clone, Copy)]
pub(super) enum Field {
    BoardName(i64),
    ColumnName(i64, Option<i64>),
    Deadline(i64),
}

pub(super) struct TaskEditor {
    pub(super) from_toolbar: bool,
    pub parent: Option<i64>,
    pub title: Entity<InputState>,
    pub plan: Plan,
}

const TIME_ROW: f32 = 30.;
pub(super) fn deadline_date(value: &str) -> Result<Option<NaiveDate>, DateError> {
    if value.trim().is_empty() {
        Ok(None)
    } else {
        read_date(value, today_date()).map(Some)
    }
}

fn input(
    value: String,
    hint: &'static str,
    w: &mut Window,
    cx: &mut Context<Board>,
) -> Entity<InputState> {
    let field = cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(hint)
            .default_value(value)
    });
    cx.subscribe_in(
        &field,
        w,
        |this, field, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.save(cx),
            InputEvent::Change
                if matches!(
                    this.editors.panel,
                    Some(Panel::Task(_) | Panel::When(..) | Panel::Field(Field::Deadline(_), _))
                ) =>
            {
                // A typed date takes over from a browsed month and a pending end date,
                // and gives a task with no date its day.
                if let Some(plan) = this.plan_mut()
                    && plan.date == *field
                {
                    plan.follow_typing(cx);
                    this.editors.picker = None;
                    this.date_typed(field, cx);
                }
                cx.notify()
            }
            _ => {}
        },
    )
    .detach();
    field
}
