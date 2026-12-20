use super::*;

impl Board {
    pub(in crate::board) fn project_name(&self, id: i64) -> &str {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
            .unwrap_or("")
    }

    pub(super) fn boards_panel(
        &self,
        task: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if task.is_some() {
                        "Move to board"
                    } else {
                        "Project boards"
                    }),
            )
            .child(
                div()
                    .id("boards-list")
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .child(self.project_links(task, p, cx)),
            )
            .when_some(
                task.filter(|id| self.item(*id).project.is_some()),
                |s, id| {
                    s.child(ui::footer(p).child(
                        ui::secondary("remove-board", "Remove from board", p).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.write(Change::Assign(id, None), cx)
                            }),
                        ),
                    ))
                },
            )
            .when(task.is_none(), |s| {
                s.children(self.projects.iter().filter(|b| b.archived).map(|b| {
                    let id = b.id;
                    let fav = b.favourite;
                    div()
                        .id(("restore", id as u64))
                        .cursor_pointer()
                        .p_2()
                        .text_color(p.accent)
                        .child(format!("Restore {}", b.name))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.write(Change::Organise(id, fav, false), cx)
                        }))
                }))
            })
            .when(task.is_none(), |s| {
                s.child(
                    ui::footer(p).child(ui::primary("new-board", "New board", p).on_click(
                        cx.listener(|this, _, w, cx| {
                            this.new_board(String::new(), Default::default(), this.position, w, cx)
                        }),
                    )),
                )
            })
            .when(
                task.is_some()
                    && !self
                        .projects
                        .iter()
                        .any(|b| !b.archived && b.template.is_none()),
                |s| s.child("Create a board from Boards first."),
            )
    }

    pub(in crate::board) fn project_links(
        &self,
        task: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div().children(
            self.projects
                .iter()
                .filter(|b| b.template.is_none() && !b.archived)
                .map(|project| {
                    let id = project.id;
                    let selected = task
                        .map(|t| self.item(t).project == Some(id))
                        .unwrap_or(self.page == Page::Project(id));
                    div()
                        .id(("project", id as u64))
                        .email_drop(Destination::Board(id, None), p, cx)
                        .px_2()
                        .h(px(32.))
                        .text_sm()
                        .cursor_pointer()
                        .truncate()
                        .rounded_md()
                        .hover(move |s| s.bg(p.line))
                        .when(selected, |s| {
                            s.bg(p.today)
                                .text_color(p.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(self.badge(id))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(project.name.clone()),
                        )
                        .when(project.favourite, |s| s.child("★"))
                        .when(selected && task.is_some(), |s| s.child("✓"))
                        .drag_over::<calendar::Dragged>(move |s, _, _, _| {
                            s.bg(p.line).text_color(p.accent)
                        })
                        .on_drop(cx.listener(move |this, d: &calendar::Dragged, _, cx| {
                            if this.item(d.0).project != Some(id) {
                                this.write(Change::Assign(d.0, Some((id, None))), cx)
                            }
                        }))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(task) = task {
                                if this.item(task).project == Some(id) {
                                    this.editors.panel = None;
                                    cx.notify()
                                } else {
                                    this.write(Change::Assign(task, Some((id, None))), cx)
                                }
                            } else {
                                if this.busy() {
                                    return;
                                }
                                this.editors.panel = None;
                                this.page = Page::Project(id);
                                this.focus.focus(w, cx);
                                cx.notify()
                            }
                        }))
                }),
        )
    }

    pub(in crate::board) fn project_page(
        &self,
        id: i64,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self.items.iter().filter(|i| i.project == Some(id));
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .py_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family("Georgia")
                    .text_size(px(25.))
                    .line_height(px(34.))
                    .child(self.project_name(id).to_string()),
            )
            .when(!self.lists.contains(&id), |s| {
                s.child(
                    self.action("＋ Column", p, cx, move |this, w, cx| {
                        this.edit_field(
                            Field::ColumnName(id, None),
                            point(w.viewport_size().width - px(280.), px(95.)),
                            w,
                            cx,
                        )
                    })
                    .text_color(p.accent),
                )
            })
            .child(self.view_switch(id, p, cx))
            .child(self.action(
                if w.viewport_size().width < px(670.) {
                    "•••"
                } else {
                    "Board options ▾"
                },
                p,
                cx,
                move |this, w, cx| {
                    this.open(
                        Panel::BoardMenu(id),
                        point(w.viewport_size().width - px(90.), px(95.)),
                        cx,
                    )
                },
            ));
        let total = items.clone().count();
        let done = items.clone().filter(|i| i.done).count();
        let progress = div()
            .flex()
            .gap_2()
            .items_center()
            .mb_3()
            .text_xs()
            .text_color(p.muted)
            .child(self.badge(id))
            .child(format!("{done} of {total} done"))
            .child(
                div().flex_1().rounded_md().bg(p.line).h(px(4.)).child(
                    div()
                        .rounded_md()
                        .bg(p.accent)
                        .h_full()
                        .w(relative(done as f32 / total.max(1) as f32)),
                ),
            );
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px_4()
            .child(header)
            .child(progress);
        if !self.lists.contains(&id) {
            return page.child(self.kanban(id, p, w, cx));
        }
        let capture = self.capture_bar(p, cx);
        let list = div()
            .id("project-items")
            .email_drop(Destination::Board(id, None), p, cx);
        let groups = Horizon::ALL.into_iter().filter_map(|lane| {
            let mut group: Vec<_> = items.clone().filter(|i| i.lane == lane).collect();
            if group.is_empty() {
                return None;
            }
            group.sort_by_key(|item| (item.done, item.period, item.schedule.block));
            Some(
                div()
                    .py_2()
                    .border_t_1()
                    .border_color(p.line)
                    .child(div().text_color(p.accent).child(calendar::name(lane)))
                    .children(group.into_iter().map(|i| self.row(i, p, cx))),
            )
        });
        page.child(capture)
            .child(list.flex_1().min_h_0().overflow_y_scroll()
                .when(items.clone().next().is_none(),|s|s.child(div().py_3().text_color(p.muted).child("Add your first task above. It will appear here and in Inbox until you schedule it.")))
                .children(groups))
    }
}
