//! Scrolls a board while a card is dragged near one of its edges.
use super::*;
use std::time::Instant;

const ZONE: Pixels = px(48.);
// The pointer may overshoot an edge by this much and still scroll.
const OVERSHOOT: Pixels = px(24.);
// Pixels a second with the pointer on the edge or past it.
const SPEED: f32 = 900.;
// A stalled frame must not make the board jump.
const LONGEST_STEP: f32 = 0.05;

/// How hard the pointer pulls on a span, from -1 at its start to 1 at its end.
fn pull(pointer: Pixels, start: Pixels, end: Pixels) -> f32 {
    let zone = ZONE.min((end - start) / 4.);
    if zone <= px(0.) || pointer < start - OVERSHOOT || pointer > end + OVERSHOOT {
        0.
    } else if pointer < start + zone {
        -((start + zone - pointer) / zone).min(1.)
    } else if pointer > end - zone {
        ((pointer - (end - zone)) / zone).min(1.)
    } else {
        0.
    }
}

/// Move one scroll area for this frame. True while it has further to go.
fn nudge(scroll: &ScrollHandle, axis: Axis, pointer: Point<Pixels>, seconds: f32) -> bool {
    let view = scroll.bounds();
    let max = scroll.max_offset();
    let mut offset = scroll.offset();
    let (pull, max, along) = match axis {
        Axis::Horizontal
            if pointer.y >= view.top() - OVERSHOOT && pointer.y <= view.bottom() + OVERSHOOT =>
        {
            let pull = pull(pointer.x, view.left(), view.right());
            (pull, max.x, &mut offset.x)
        }
        // No overshoot sideways, so only the column under the pointer moves.
        Axis::Vertical if pointer.x >= view.left() && pointer.x < view.right() => {
            let pull = pull(pointer.y, view.top(), view.bottom());
            (pull, max.y, &mut offset.y)
        }
        _ => return false,
    };
    // Offsets run from zero down to minus the maximum.
    let more = (pull < 0. && *along < px(0.)) || (pull > 0. && *along > -max);
    if more {
        *along = (*along - px(pull * SPEED * seconds)).clamp(-max, px(0.));
        scroll.set_offset(offset);
    }
    more
}

impl Board {
    /// An invisible element that drives the scrolling, frame by frame, so that
    /// it carries on while the pointer rests at an edge.
    pub(super) fn edge_scroll(
        &self,
        columns: Vec<ScrollHandle>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let board = self.selection.scroll.clone();
        let tick = self.selection.edge_tick.clone();
        let dragging = self.dragged_task(cx).is_some();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if !dragging || !cx.has_active_drag() {
                    tick.set(None);
                    return;
                }
                let now: Instant = cx.background_executor().now();
                let seconds = tick.replace(Some(now)).map_or(0., |then| {
                    now.duration_since(then).as_secs_f32().min(LONGEST_STEP)
                });
                let pointer = window.mouse_position();
                let mut more = nudge(&board, Axis::Horizontal, pointer, seconds);
                for column in &columns {
                    more |= nudge(column, Axis::Vertical, pointer, seconds);
                }
                if more {
                    window.request_animation_frame();
                } else {
                    tick.set(None);
                }
            },
        )
        .absolute()
        .size_0()
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn only_the_edges_of_a_span_pull() {
    let at = |x: f32| pull(px(x), px(100.), px(500.));
    assert_eq!(at(300.), 0.);
    assert_eq!(at(148.), 0.);
    assert_eq!(at(452.), 0.);
    assert_eq!(at(124.), -0.5);
    assert_eq!(at(476.), 0.5);
    // Just past an edge pulls fully. Far past it is somewhere else.
    assert_eq!(at(90.), -1.);
    assert_eq!(at(510.), 1.);
    assert_eq!(at(60.), 0.);
    assert_eq!(at(540.), 0.);
    // A short list keeps a still middle.
    assert_eq!(pull(px(50.), px(0.), px(100.)), 0.);
}
