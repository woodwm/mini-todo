use super::*;

mod filters;
mod projects;
mod search;

impl Board {
    pub(super) fn action(
        &self,
        label: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Board, &mut Window, &mut Context<Board>) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(label)
            .debug_selector(move || format!("action-{label}"))
            .role(Role::Button)
            .map(|el| ui::keyboard_control(el, p))
            .aria_label(label)
            .cursor_pointer()
            .rounded_md()
            .px_2()
            .py_1()
            .hover(move |s| s.bg(p.wash))
            .when(
                matches!(
                    self.editors.panel,
                    Some(Panel::Menu(_) | Panel::BoardMenu(_) | Panel::ColumnMenu(..))
                ),
                // A menu takes focus as it opens, so the ring must not move it.
                |s| {
                    s.focus_visible(move |s| {
                        s.bg(p.accent)
                            .text_color(p.paper)
                            .border_1()
                            .border_color(p.ink)
                            .px(rems(0.4375))
                            .py(rems(0.1875))
                    })
                },
            )
            .when(label.starts_with("Delete"), |s| s.text_color(p.accent))
            .child(label)
            .on_click(cx.listener(move |this, _, w, cx| {
                // Actions can disappear or change their label as soon as they run.
                // Keep Escape routed to the board unless the action opens an input.
                if this.editors.panel.is_some()
                    && let Some(frame) = this.layer_frame(cx)
                {
                    frame.focus(w, cx);
                }
                run(this, w, cx)
            }))
    }

    pub(super) fn actions_panel(&self, panel: &Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_1();
        match *panel {
            Panel::MoveCard(..)
            | Panel::ColumnMenu(..)
            | Panel::Field(Field::ColumnName(..) | Field::Deadline(_), _)
            | Panel::RemoveColumn(..) => self.column_panel(panel, p, cx),
            Panel::BoardMenu(id) => self.board_menu(id, p, cx),
            Panel::Pages => body
                .child(self.primary_links(p, cx))
                .child(self.action("Boards…", p, cx, |this, _, cx| {
                    this.open(Panel::Boards(None), this.position, cx)
                }))
                .child(self.utilities(p, cx)),
            Panel::Search(child, ref query) => self.search_list(query, child, p, cx),
            Panel::Boards(task) => self.boards_panel(task, p, cx),
            Panel::Field(_, ref field) => body
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Rename board"),
                )
                .child(ui::named_field(field, "Board name", self.busy(), p))
                .when_some(self.error.clone(), |s, e| {
                    let line = div().text_detail().text_color(p.accent);
                    s.child(ui::readable(line, "rename-error", e))
                })
                .child(
                    self.dialog_actions(
                        ui::primary("rename-board", "Save", p)
                            .on_click(cx.listener(|b, _, _, cx| b.save(cx))),
                        p,
                        cx,
                    ),
                ),
            Panel::ConfirmMove(id, place) => self.confirm_action(
                format!(
                    "Move “{}” to {}?",
                    self.item(id).title,
                    place.lane.subtitle(place.date)
                ),
                "This clears any end date, time or repeat rule.",
                ui::primary("confirm-move", "Move", p).on_click(
                    cx.listener(move |b, _, _, cx| b.write(b.item(id).move_to(place), cx)),
                ),
                p,
                cx,
            ),
            Panel::ConfirmBoard(id) => self.confirm_action(
                format!("Remove “{}”?", self.project_name(id)),
                "Tasks keep their dates. You can undo this during the current session.",
                ui::danger("delete-board", "Delete board", p).on_click(
                    cx.listener(move |b, _, _, cx| b.write(Change::Project(id, None), cx)),
                ),
                p,
                cx,
            ),
            Panel::ConfirmDelete(id) => self.confirm_action(
                format!("Delete “{}”?", self.item(id).title),
                "Linked steps will keep their dates and become independent.",
                ui::danger("delete-item", "Delete item", p)
                    .debug_selector(|| "confirm-delete-task".into())
                    .on_click(cx.listener(move |b, _, _, cx| b.write(Change::Delete(id), cx))),
                p,
                cx,
            ),
            Panel::InspectMenu(id, ref focus) => body.child(
                self.delete_task_action(id, p, cx)
                    .track_focus(focus)
                    .debug_selector(|| "details-delete-menu-item".into()),
            ),
            Panel::Menu(id) => self.task_menu(id, p, cx),
            _ => unreachable!(),
        }
    }

    pub(super) fn dialog_actions(
        &self,
        action: Stateful<Div>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let cancel = ui::secondary("cancel-dialog", "Cancel", p)
            .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx)));
        let (cancel, action) = if let Some(focus) = &self.editors.confirmation {
            (
                cancel
                    .track_focus(&focus.cancel)
                    .focus(move |s| s.bg(p.accent).text_color(p.paper)),
                action
                    .track_focus(&focus.submit)
                    .focus(move |s| s.border_1().border_color(p.ink)),
            )
        } else {
            (cancel, action)
        };
        ui::footer(p).child(cancel).child(action)
    }

    fn confirm_action(
        &self,
        title: String,
        detail: &'static str,
        action: Stateful<Div>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(ui::readable(
                div().font_weight(FontWeight::SEMIBOLD),
                "confirm-title",
                title,
            ))
            .child(ui::readable(
                div().text_body().text_color(p.muted),
                "confirm-detail",
                detail,
            ))
            .child(self.dialog_actions(action, p, cx))
    }

    pub(super) fn priority_action(
        &self,
        item: &Item,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        self.action(
            if item.priority {
                "Remove priority"
            } else {
                "Mark priority"
            },
            p,
            cx,
            move |b, _, cx| b.write(Change::Priority(id, !b.item(id).priority), cx),
        )
        .debug_selector(|| "toggle-priority".into())
    }

    fn task_menu(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_1();
        let item = self.item(id);
        let lane = item.lane;
        let done = item.done;
        body.child(
            // Lines up with the text of the commands.
            div()
                .debug_selector(|| "menu-heading".into())
                .px_2()
                .text_detail()
                .text_color(p.muted)
                .truncate()
                .child(item.title.clone()),
        )
        .child(self.action(
            if matches!(lane, Horizon::Today | Horizon::Week | Horizon::Inbox) {
                "Add subtask"
            } else {
                "Add subgoal"
            },
            p,
            cx,
            move |this, w, cx| this.add_child(id, w, cx),
        ))
        .child(self.priority_action(item, p, cx))
        .child(self.action("When…", p, cx, move |this, w, cx| {
            this.open_when(id, this.position, w, cx)
        }))
        .child(self.action(
            if done { "Reopen" } else { "Complete" },
            p,
            cx,
            move |this, _, cx| this.write(Change::Complete(id, !done), cx),
        ))
        .child(self.action(
            if item.parent.is_some() {
                "Change parent…"
            } else {
                "Link to parent…"
            },
            p,
            cx,
            move |this, w, cx| this.search(Some(id), this.position, w, cx),
        ))
        .when(item.parent.is_some(), |s| {
            s.child(self.action("Unlink parent", p, cx, move |this, _, cx| {
                this.write(Change::Link(id, None), cx)
            }))
        })
        .when_some(
            item.project
                .filter(|id| self.projects.iter().any(|b| b.id == *id)),
            |s, board| {
                s.child(self.action("Move to column…", p, cx, move |this, _, cx| {
                    this.open(Panel::MoveCard(board, id), this.position, cx)
                }))
            },
        )
        .child(self.action("Move to board…", p, cx, move |this, _, cx| {
            this.open(Panel::Boards(Some(id)), this.position, cx)
        }))
        .child(self.delete_task_action(id, p, cx))
    }

    fn delete_task_action(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        self.action("Delete…", p, cx, move |this, _, cx| {
            this.open(Panel::ConfirmDelete(id), this.position, cx)
        })
    }
}
