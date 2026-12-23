use super::*;

mod content;
mod panel;
use panel::Anchoring;

struct ResizeDetails;
impl Render for ResizeDetails {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Board {
    fn plan_actions(
        &self,
        plan: &editor::Plan,
        label: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        ui::footer(p).child(self.cancel_button(p, cx)).child(
            ui::primary("save-plan", label, p)
                .track_focus(&plan.submit)
                .focus(move |s| s.bg(p.ink))
                .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
        )
    }

    fn cancel_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::secondary("cancel-panel", "Cancel", p)
            .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx)))
    }

    pub(super) fn popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_popover(panel, false, p, window, cx)
    }

    pub(super) fn property_popover(
        &self,
        panel: &Panel,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_popover(panel, true, p, window, cx)
    }

    fn render_popover(
        &self,
        panel: &Panel,
        below_property: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let anchoring = panel.anchoring();
        let details = anchoring == Anchoring::Details;
        let max_width = (f32::from(window.viewport_size().width) - 28.).min(780.);
        let width = panel.width(self.details_width, max_width);
        // Leave the toolbar and a bottom gutter clear even after snapping a tall menu.
        let top = px(52.);
        let content = self.popover_frame(panel, width, top, p, window, cx);
        let mut content = self.popover_content(content, panel, p, window, cx);
        if below_property {
            return below_row(content, width, top);
        }
        let at = if details {
            // Leave the toolbar and footer accessible even with a long note.
            let top = px(60.);
            let bottom = px(48.);
            content = content
                .h((workspace_size(window).height - top - bottom).max(px(1.)))
                .relative()
                .child(self.resize_handle(max_width, p, cx));
            point(
                window.viewport_size().width - px(width + 10.),
                title_height() + top,
            )
        } else {
            self.popover_position(anchoring, width, max_width, top, window)
        };
        let anchor = match anchoring {
            Anchoring::LaneHeader | Anchoring::DateButton => {
                anchored().offset(point(px(0.), px(6.)))
            }
            Anchoring::ToolbarButton => anchored().offset(point(px(0.), px(14.))),
            Anchoring::SearchButton => anchored()
                .anchor(Anchor::TopRight)
                .offset(point(px(0.), px(14.))),
            Anchoring::ToolbarCorner => anchored().anchor(Anchor::TopRight).position(point(
                window.viewport_size().width - px(14.),
                title_height() + top,
            )),
            Anchoring::Center | Anchoring::Opener | Anchoring::Details => anchored().position(at),
        };
        deferred(
            anchor
                .snap_to_window_with_margin(Edges {
                    top: title_height() + top,
                    ..Edges::all(px(10.))
                })
                .child(content),
        )
        .with_priority(if details { 1 } else { 3 })
    }

    // The empty box that the panel's content goes in.
    fn popover_frame(
        &self,
        panel: &Panel,
        width: f32,
        top: Pixels,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let anchoring = panel.anchoring();
        let details = anchoring == Anchoring::Details;
        let underneath = details && self.editors.inspector.is_some();
        let height = workspace_size(window).height;
        let reserve = if anchoring == Anchoring::LaneHeader {
            // Allow for the toolbar, the board banner or lane tabs, and the lane header.
            if visible_lanes(content_width(window, self.sidebar)) < Horizon::BOARD.len() {
                px(200.)
            } else if height < px(610.) {
                px(236.)
            } else {
                px(272.)
            }
        } else {
            top + px(12.)
        };
        div()
            .id(if details { "task-inspector" } else { "popover" })
            .debug_selector(move || {
                if details {
                    "details-panel".into()
                } else {
                    "property-panel".into()
                }
            })
            .max_h((height - reserve).max(px(1.)))
            .w(px(width))
            .flex()
            .flex_col()
            .when(!details, |s| s.overflow_y_scroll().p_4().gap_3())
            .when(panel.has_tight_rows(), |s| s.gap_2())
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                if this.menu_click(event) {
                    return;
                }
                if details && !underneath {
                    this.close_details(w, cx);
                    return;
                }
                if !underneath
                    && !this.busy()
                    && this.flush_before(cx, |b, _, cx| {
                        b.editors.panel = None;
                        cx.notify()
                    })
                {
                    this.editors.panel = None;
                    cx.notify()
                }
            }))
    }

    // Where a panel goes unless it hangs from a fixed control.
    fn popover_position(
        &self,
        anchoring: Anchoring,
        width: f32,
        max_width: f32,
        top: Pixels,
        window: &Window,
    ) -> Point<Pixels> {
        let mut at = if anchoring == Anchoring::Center {
            point(
                window.viewport_size().width / 2. - px(170.),
                title_height() + workspace_size(window).height / 2. - px(60.),
            )
        } else {
            self.position
        };
        if self.editors.inspector.is_some() {
            // Keep the task visible beside the picker. On compact windows
            // the anchored element clamps to the available viewport.
            at.x =
                window.viewport_size().width - px(self.details_width.min(max_width) + width + 20.);
        } else if at.x + px(width + 20.) > window.viewport_size().width {
            at.x -= px(width + 10.);
        } else {
            at.x += px(10.);
        }
        at.y = (at.y - px(20.)).max(title_height() + top);
        at
    }

    // The left edge of the docked details panel drags to resize it.
    fn resize_handle(&self, max_width: f32, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("resize-details")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(9.))
            .cursor(CursorStyle::ResizeLeftRight)
            .hover(move |s| s.bg(p.line))
            .on_drag(ResizeDetails, |_, _, _, cx| cx.new(|_| ResizeDetails))
            .on_drag_move::<ResizeDetails>(cx.listener(
                move |b, event: &DragMoveEvent<ResizeDetails>, window, cx| {
                    b.details_width =
                        (f32::from(window.viewport_size().width - event.event.position.x) - 10.)
                            .clamp(380., max_width.max(380.));
                    cx.notify();
                },
            ))
    }
}

// Places a property panel under its row, or above it where there is more room.
fn below_row(content: Stateful<Div>, width: f32, top: Pixels) -> Deferred {
    deferred(
        canvas(
            move |row, window, cx| {
                let viewport = window.viewport_size();
                let top_limit = title_height() + top;
                let bottom_limit = viewport.height - px(10.);
                let below = (row.bottom() + px(4.)).max(top_limit);
                let above = (row.top() - px(4.)).min(bottom_limit);
                let room_below = bottom_limit - below;
                let room_above = above - top_limit;
                // Prefer a scrollable menu below the row, even in a short window.
                let open_above = room_below < px(72.) && room_above > room_below;
                let height = if open_above { room_above } else { room_below };
                let mut content = content.max_h(height.max(px(1.))).into_any_element();
                let size = content.layout_as_root(
                    size(
                        AvailableSpace::Definite(px(width)),
                        AvailableSpace::MaxContent,
                    ),
                    window,
                    cx,
                );
                let left = (row.right() - size.width).clamp(
                    px(10.),
                    (viewport.width - size.width - px(10.)).max(px(10.)),
                );
                let top = if open_above {
                    above - size.height
                } else {
                    below
                };
                content.prepaint_at(point(left, top), window, cx);
                content
            },
            |_, mut content, window, cx| content.paint(window, cx),
        )
        .absolute()
        .inset_0(),
    )
    .with_priority(3)
}
