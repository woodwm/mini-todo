//! The details of a board's List row, in steady columns beside the title when
//! the page is wide enough.

use super::content::{DeadlineLine, ScheduleLine, Subtasks};
use crate::board::{Palette, *};

/// The narrowest page that leaves a title room beside its three details.
pub(in crate::board) const ALIGNED_WIDTH: f32 = 850.;

pub(super) struct Details {
    pub deadline: Option<DeadlineLine>,
    pub schedule: Option<ScheduleLine>,
    pub period: Option<String>,
    pub subtasks: Option<Subtasks>,
}

impl Details {
    /// Every cell keeps its width when empty, so the columns stay in line.
    pub(super) fn cells(self, id: i64, p: Palette) -> [Div; 3] {
        let cell = |name: &'static str, width: f32| {
            div()
                .debug_selector(move || format!("list-{name}-{id}"))
                .w(px(width))
                .flex_shrink_0()
                .text_detail()
                .text_color(p.muted)
        };
        let plan = cell("plan", 216.)
            .flex()
            .flex_wrap()
            .gap_x_2()
            .when_some(self.period, |s, label| s.child(label))
            .when_some(self.schedule, |s, line| {
                s.child(
                    div()
                        .when(line.emphasized, |s| s.text_color(p.accent))
                        .child(line.text),
                )
            });
        let deadline = cell("deadline", 148.).when_some(self.deadline, |s, line| {
            s.when(line.urgent, |s| s.text_color(p.accent))
                .child(line.text)
        });
        let subtasks =
            cell("subtasks", 112.).when_some(self.subtasks, |s, subtasks| s.child(subtasks.label));
        [plan, deadline, subtasks]
    }
}
