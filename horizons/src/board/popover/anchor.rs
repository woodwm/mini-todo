//! Panels hang from the control that opened them, not from the mouse.
//!
//! A control marked with [`AnchorSource::anchor_source`] records where it is painted, and
//! says so when it is pressed. The panel opened by that press follows the control's
//! bounds. A panel opened from inside another keeps the same control. Anything else,
//! such as a context menu, stays at the point that opened it.

use super::super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The space a panel needs on one side of its control before it will scroll there.
const ROOM: Pixels = px(240.);

/// How a panel hangs from its control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::board) enum Hang {
    /// A button, link or chip: below it, or above where there is too little room.
    Control,
    /// A calendar day or time slot: also beside it, so that it stays visible.
    Area,
}

#[derive(Clone, Copy)]
enum Side {
    Below,
    Above,
    Beside,
    /// The window has no room clear of the control.
    Over,
}

#[derive(Clone)]
struct Source {
    key: ElementId,
    hang: Hang,
    /// Kept while the window keeps its size, so a growing form does not jump.
    side: Option<(Size<Pixels>, Side)>,
}

#[derive(Default)]
struct State {
    painted: HashMap<ElementId, Bounds<Pixels>>,
    pressed: Option<Source>,
    current: Option<Source>,
}

#[derive(Clone, Default)]
pub(in crate::board) struct Anchors(Rc<RefCell<State>>);

impl Anchors {
    /// Called for every new press, before the control under it hears of it.
    pub(in crate::board) fn forget_press(&self) {
        self.0.borrow_mut().pressed = None;
    }

    /// A panel opened. `follows` says that another panel opened it.
    pub(in crate::board) fn opened(&self, follows: bool) {
        let mut state = self.0.borrow_mut();
        match state.pressed.take() {
            Some(source) => state.current = Some(source),
            None if !follows => state.current = None,
            None => {}
        }
    }

    pub(super) fn is_anchored(&self) -> bool {
        self.0.borrow().current.is_some()
    }

    fn press(&self, key: &ElementId, hang: Hang) {
        self.0.borrow_mut().pressed = Some(Source {
            key: key.clone(),
            hang,
            side: None,
        });
    }
}

pub(in crate::board) trait AnchorSource {
    /// Marks a control that opens a panel. `key` must be the same from frame to frame.
    fn anchor_source(self, anchors: &Anchors, key: impl Into<ElementId>, hang: Hang) -> Self;
}

impl AnchorSource for Stateful<Div> {
    fn anchor_source(self, anchors: &Anchors, key: impl Into<ElementId>, hang: Hang) -> Self {
        let key = key.into();
        let (painted, mouse, keyboard) = (anchors.clone(), anchors.clone(), anchors.clone());
        let (painted_key, mouse_key) = (key.clone(), key.clone());
        self.capture_any_mouse_down(move |event, _, _| {
            if event.button == MouseButton::Left {
                mouse.press(&mouse_key, hang);
            }
        })
        .capture_key_down(move |event, _, _| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                keyboard.press(&key, hang);
            }
        })
        .child(
            canvas(
                move |bounds, _, _| {
                    painted.0.borrow_mut().painted.insert(painted_key, bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
}

/// What a panel is placed against.
pub(super) enum From {
    /// The property row that draws the panel.
    Row,
    /// The marked control that was pressed. `docked` is the left edge to use instead
    /// while task details are docked, so that the panel does not hide the task.
    Pressed {
        anchors: Anchors,
        docked: Option<Pixels>,
    },
}

/// Lays the panel out against its control, scrolling it where the window is too small.
pub(super) fn hang(
    content: Stateful<Div>,
    width: f32,
    top: Pixels,
    bottom: Pixels,
    from: From,
) -> Deferred {
    deferred(
        canvas(
            move |row, window, cx| {
                let viewport = view_size(window);
                let margin = margins(window);
                let left_limit = margin.left + px(10.);
                let top_limit = workspace_top(window) + top;
                let bottom_limit = margin.top + viewport.height - bottom;
                let right_limit = margin.left + viewport.width - px(10.);
                let full = bottom_limit - top_limit;

                // This runs after the page is laid out, so the bounds are this frame's.
                let (target, source, docked) = match &from {
                    From::Row => (row, None, None),
                    From::Pressed { anchors, docked } => {
                        let state = anchors.0.borrow();
                        let source = state.current.clone().expect("an anchored panel");
                        let target = state.painted.get(&source.key).copied();
                        (target.unwrap_or_default(), Some(source), *docked)
                    }
                };
                let gap = if source.is_some() { px(6.) } else { px(4.) };
                let below = (target.bottom() + gap).max(top_limit);
                let above = (target.top() - gap).min(bottom_limit);
                let room_below = bottom_limit - below;
                let room_above = above - top_limit;
                let area = source.as_ref().is_some_and(|s| s.hang == Hang::Area);
                let beside = docked.map(|x| x.max(left_limit)).or_else(|| {
                    let after = target.right() + gap;
                    let before = target.left() - gap - px(width);
                    (area && after + px(width) <= right_limit)
                        .then_some(after)
                        .or_else(|| (area && before >= left_limit).then_some(before))
                });

                let kept = source
                    .as_ref()
                    .and_then(|s| s.side)
                    .and_then(|(size, side)| {
                        let fits = match side {
                            Side::Below => room_below >= ROOM,
                            Side::Above => room_above >= ROOM,
                            Side::Beside => beside.is_some(),
                            Side::Over => true,
                        };
                        (size == viewport && fits).then_some(side)
                    });
                let side = if docked.is_some() {
                    Some(Side::Beside)
                } else if source.is_none() {
                    // Prefer a scrollable menu below the row, even in a short window.
                    Some(if room_below < px(72.) && room_above > room_below {
                        Side::Above
                    } else {
                        Side::Below
                    })
                } else {
                    kept
                };
                let room = match side {
                    Some(Side::Below) => room_below,
                    Some(Side::Above) => room_above,
                    Some(Side::Beside | Side::Over) => full,
                    None if area => {
                        let most = room_below.max(room_above);
                        if beside.is_some() || most < ROOM {
                            full
                        } else {
                            most
                        }
                    }
                    None if room_below >= ROOM || room_below >= room_above => room_below,
                    None => room_above,
                };
                let mut content = content.max_h(room.max(px(1.))).into_any_element();
                let size = content.layout_as_root(
                    size(
                        AvailableSpace::Definite(px(width)),
                        AvailableSpace::MaxContent,
                    ),
                    window,
                    cx,
                );
                let side = side.unwrap_or_else(|| {
                    if size.height <= room_below {
                        Side::Below
                    } else if !area || size.height <= room_above {
                        Side::Above
                    } else if beside.is_some() {
                        Side::Beside
                    } else {
                        Side::Over
                    }
                });
                if let From::Pressed { anchors, .. } = &from
                    && let Some(current) = &mut anchors.0.borrow_mut().current
                {
                    current.side = Some((viewport, side));
                }

                let clamp_left = |left: Pixels| {
                    left.clamp(left_limit, (right_limit - size.width).max(left_limit))
                };
                // Controls align left, or right where that would pass the window's edge.
                let flip = target.left() + size.width > right_limit
                    && target.right() - size.width >= left_limit;
                let aligned = if source.is_none() || flip {
                    target.right() - size.width
                } else {
                    target.left()
                };
                // Level with the control, but never past the bottom of the window.
                let level = target.top().min(bottom_limit - size.height).max(top_limit);
                let origin = match side {
                    Side::Below => point(clamp_left(aligned), below),
                    Side::Above => point(clamp_left(aligned), above - size.height),
                    Side::Beside => point(clamp_left(beside.unwrap_or(aligned)), level),
                    Side::Over => point(clamp_left(aligned), level),
                };
                content.prepaint_at(origin, window, cx);
                content
            },
            |_, mut content, window, cx| content.paint(window, cx),
        )
        .absolute()
        .inset_0(),
    )
    .with_priority(3)
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;
