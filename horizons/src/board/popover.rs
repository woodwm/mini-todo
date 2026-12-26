use super::*;

pub(in crate::board) mod anchor;
mod content;
mod panel;
pub(in crate::board) mod raised;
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
        let cancel = self.cancel_button(p, cx).track_focus(&plan.cancel);
        ui::footer(p).child(cancel).child(
            ui::primary("save-plan", label, p)
                .debug_selector(|| "save-plan".into())
                .track_focus(&plan.submit)
                // Shown after a mouse press too, as Enter applies the plan.
                .map(|s| ui::focus_ring(s, p.with_ring(true), ui::Ring::Outside))
                .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
        )
    }

    fn cancel_button(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::secondary("cancel-panel", "Cancel", p)
            .debug_selector(|| "cancel-panel".into())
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
        // A confirmation always shows which button Enter would press.
        let p = p.with_ring(p.ring || self.editors.confirmation.is_some());
        let anchoring = panel.anchoring();
        let details = anchoring == Anchoring::Details;
        let max_width = (f32::from(view_size(window).width) - 28.).min(780.);
        // The right edge of what is visible, in window coordinates.
        let right = margins(window).left + view_size(window).width;
        let width = panel.width(self.details_width, max_width);
        // Leave a gap below the top row and at the bottom, even after snapping a tall menu.
        let top = px(8.);
        // A panel with a typed date keeps clear of the date help below it.
        let typing = match panel {
            Panel::When(..) => true,
            Panel::Task(task) => task.plan.date_open(),
            _ => false,
        };
        let bottom = px(if typing { 40. } else { 10. });
        let content = self.popover_frame(panel, width, top, p, window, cx);
        let mut content = self.popover_content(content, panel, p, window, cx);
        if below_property {
            return anchor::hang(content, width, top, bottom, anchor::From::Row);
        }
        if anchoring == Anchoring::Opener && self.editors.anchors.is_anchored() {
            // Keep the task visible beside the panel.
            let docked = self
                .editors
                .inspector
                .is_some()
                .then(|| right - px(self.details_width.min(max_width) + width + 20.));
            let anchors = self.editors.anchors.clone();
            let from = anchor::From::Pressed { anchors, docked };
            return anchor::hang(content, width, top, bottom, from);
        }
        let at = if details {
            // Leave the page header and footer accessible even with a long note.
            let top = px(16.);
            let bottom = px(48.);
            content = content
                .h((workspace_size(window).height - top - bottom).max(px(1.)))
                .relative()
                .child(self.resize_handle(max_width, p, cx));
            point(right - px(width + 10.), workspace_top(window) + top)
        } else {
            self.popover_position(anchoring, width, max_width, top, window)
        };
        let anchor = match anchoring {
            Anchoring::LaneHeader | Anchoring::DateButton => {
                anchored().offset(point(px(0.), px(6.)))
            }
            // Far enough below a button to clear the top row.
            Anchoring::ToolbarButton => anchored().offset(point(px(0.), px(16.))),
            Anchoring::SearchButton => anchored()
                .anchor(Anchor::TopRight)
                .offset(point(px(0.), px(16.))),
            Anchoring::ToolbarCorner => anchored()
                .anchor(Anchor::TopRight)
                .position(point(right - px(14.), workspace_top(window) + top)),
            Anchoring::Center | Anchoring::Opener | Anchoring::Details => anchored().position(at),
        };
        deferred(
            anchor
                // GPUI adds the Linux shadow margin to these itself.
                .snap_to_window_with_margin(Edges {
                    top: TITLE_ROW + top,
                    bottom,
                    ..Edges::all(px(10.))
                })
                .child(content),
        )
        .with_priority(if details { 1 } else { 3 })
    }

    /// What a screen reader calls the panel.
    fn panel_name(&self, panel: &Panel) -> String {
        let task = |id: i64| self.planner.item(id).map_or("", |i| i.title.as_str());
        let column = |board: i64, id: i64| {
            self.planner
                .project(board)
                .and_then(|p| p.columns.iter().find(|c| c.id == id))
                .map_or("", |c| c.name.as_str())
        };
        match *panel {
            Panel::UndoHistory(_) => "Undo history".into(),
            Panel::BatchSchedule => "Choose a day for selected tasks".into(),
            Panel::BatchTag(_) => "Add tags to selected tasks".into(),
            Panel::BatchDelete => format!("Move {} tasks to Trash?", self.selection.ids.len()),
            Panel::RestoreBackup(_) => "Restore backup".into(),
            Panel::When(id, _) => format!("Schedule “{}”", task(id)),
            Panel::Browse(lane) => format!("Choose a period for {}", calendar::name(lane)),
            Panel::DatePicker => "Choose a date".into(),
            Panel::GoToDate => "Go to date".into(),
            Panel::Menu(id) => format!("Actions for “{}”", task(id)),
            Panel::BoardMenu(id) => format!("Options for board “{}”", self.project_name(id)),
            Panel::MoveCard(_, id) => format!("Move “{}” to a column", task(id)),
            Panel::ColumnMenu(board, id) => {
                format!("Options for column “{}”", column(board, id))
            }
            Panel::Field(Field::BoardName(id), _) => {
                format!("Rename board “{}”", self.project_name(id))
            }
            Panel::Field(Field::ColumnName(_, None), _) => "New column".into(),
            Panel::Field(Field::ColumnName(board, Some(id)), _) => {
                format!("Rename column “{}”", column(board, id))
            }
            Panel::Field(Field::Deadline(id), _) => format!("Deadline for “{}”", task(id)),
            Panel::RemoveColumn(board, id) => format!("Delete column “{}”?", column(board, id)),
            Panel::Search(None, _) => "Search".into(),
            Panel::Search(Some(id), _) => format!("Choose a parent for “{}”", task(id)),
            Panel::Boards(None) => "Project boards".into(),
            Panel::Boards(Some(id)) => format!("Choose a board for “{}”", task(id)),
            Panel::NewBoard(..) => "New board".into(),
            Panel::ConfirmDelete(id) => format!("Delete “{}”?", task(id)),
            Panel::ConfirmBoard(id) => format!("Remove board “{}”?", self.project_name(id)),
            Panel::ConfirmMove(id, _) => format!("Move “{}”?", task(id)),
            Panel::Pages => "Pages".into(),
            Panel::Earlier(_) => "Earlier unfinished items".into(),
            Panel::Choose(_) => "Choose from Backlog".into(),
            Panel::List(place) => place.lane.subtitle(place.date),
            Panel::Inspect(id, _) => format!("Details of “{}”", task(id)),
            Panel::InspectMenu(id, _) => format!("More actions for “{}”", task(id)),
            Panel::Task(ref t) => match t.parent {
                Some(id) => format!("New subtask of “{}”", task(id)),
                None => "New task".into(),
            },
        }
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
            // Allow for the board banner or lane tabs, and the lane header.
            if visible_lanes(content_width(window, self.sidebar)) < Horizon::BOARD.len() {
                px(156.)
            } else if height < px(566.) {
                px(192.)
            } else {
                px(228.)
            }
        } else {
            top + px(12.)
        };
        let alert = matches!(
            panel,
            Panel::ConfirmMove(..)
                | Panel::ConfirmBoard(_)
                | Panel::ConfirmDelete(_)
                | Panel::RemoveColumn(..)
                | Panel::BatchDelete
                | Panel::RestoreBackup(_)
        );
        let focus = if details {
            self.editors.focus.details(cx)
        } else {
            self.editors.focus.popover(cx)
        };
        div()
            .id(if details { "task-inspector" } else { "popover" })
            .role(if alert {
                Role::AlertDialog
            } else {
                Role::Dialog
            })
            .aria_label(self.panel_name(panel))
            .track_focus(&focus)
            // A press on a blank part leaves focus where it is.
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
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
            .when(panel.has_narrow_margin(), |s| s.p_2())
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                // A press on the When row belongs to the picker that hangs from it.
                if this.when_row_outside(w) && this.editors.when_row.get().contains(&event.position)
                {
                    return;
                }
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

    // Where a panel goes if no control is known to have opened it.
    fn popover_position(
        &self,
        anchoring: Anchoring,
        width: f32,
        max_width: f32,
        top: Pixels,
        window: &Window,
    ) -> Point<Pixels> {
        let left = margins(window).left;
        let right = left + view_size(window).width;
        let mut at = if anchoring == Anchoring::Center {
            point(
                left + view_size(window).width / 2. - px(170.),
                workspace_top(window) + workspace_size(window).height / 2. - px(60.),
            )
        } else {
            self.position
        };
        if self.editors.inspector.is_some() {
            // Keep the task visible beside the picker. On compact windows
            // the anchored element clamps to the available viewport.
            at.x = right - px(self.details_width.min(max_width) + width + 20.);
        } else if at.x + px(width + 20.) > right {
            at.x -= px(width + 10.);
        } else {
            at.x += px(10.);
        }
        at.y = (at.y - px(20.)).max(workspace_top(window) + top);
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
                    let right = margins(window).left + view_size(window).width;
                    b.details_width = (f32::from(right - event.event.position.x) - 10.)
                        .clamp(380., max_width.max(380.));
                    cx.notify();
                },
            ))
    }
}
