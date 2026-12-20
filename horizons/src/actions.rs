use super::*;

#[path = "actions/filters.rs"]
mod filters;
#[path = "actions/projects.rs"]
mod projects;
#[path = "actions/search.rs"]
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
            .cursor_pointer()
            .rounded_md()
            .px_2()
            .py_1()
            .hover(move |s| s.bg(p.wash))
            .when(label.starts_with("Delete"), |s| s.text_color(p.accent))
            .child(label)
            .on_click(cx.listener(move |this, _, w, cx| run(this, w, cx)))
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
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Rename board"))
                .child(Input::new(field).disabled(self.busy))
                .when_some(self.error.clone(), |s, e| {
                    s.child(div().text_color(p.accent).child(e))
                })
                .child(
                    self.action("Save", p, cx, |this, _, cx| this.save(cx))
                        .bg(p.wash)
                        .text_color(p.accent)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
            Panel::ConfirmMove(id, place) => body
                .child(format!(
                    "Move “{}” to {}?",
                    self.item(id).title,
                    place.lane.subtitle(place.date)
                ))
                .child("This clears the time block and repeat rule.")
                .child(self.action("Move", p, cx, move |this, _, cx| {
                    this.write(this.item(id).move_to(place), cx)
                }))
                .child(self.cancel_action(p, cx)),
            Panel::ConfirmBoard(id) => body
                .child(format!("Remove “{}”?", self.project_name(id)))
                .child("All tasks will keep their dates. Undo can restore the board during this session.")
                .child(self.action("Delete board", p, cx, move |this, _, cx| {
                    this.write(Change::Project(id, None), cx)
                }))
                .child(self.cancel_action(p, cx)),
            Panel::ConfirmDelete(id) => body
                .child(format!("Delete “{}”?", self.item(id).title))
                .child("Linked steps will keep their dates and become independent.")
                .child(self.action("Delete item", p, cx, move |this, _, cx| {
                    this.write(Change::Delete(id), cx)
                }))
                .child(self.cancel_action(p, cx)),
            Panel::Menu(id) => self.task_menu(id, p, cx),
            _ => unreachable!(),
        }
    }

    fn cancel_action(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        self.action("Cancel", p, cx, |this, _, cx| {
            this.panel = None;
            cx.notify()
        })
    }

    fn task_menu(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_1();
        let item = self.item(id);
        let lane = item.lane;
        let done = item.done;
        body.child(
            div()
                .text_xs()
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
        .child(self.action(
            if item.priority {
                "Remove priority"
            } else {
                "Mark priority"
            },
            p,
            cx,
            move |this, _, cx| this.write(Change::Priority(id, !this.item(id).priority), cx),
        ))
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
        .child(self.action("Delete…", p, cx, move |this, _, cx| {
            this.open(Panel::ConfirmDelete(id), this.position, cx)
        }))
    }
}
