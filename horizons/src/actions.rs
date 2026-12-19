use super::*;
use std::collections::{HashMap, HashSet};

fn excluded(items: &[Item], root: i64) -> HashSet<i64> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for item in items {
        if let Some(parent) = item.parent {
            children.entry(parent).or_default().push(item.id);
        }
    }
    let mut stack = vec![root];
    let mut seen = HashSet::new();
    while let Some(id) = stack.pop() {
        if seen.insert(id) {
            stack.extend(children.remove(&id).unwrap_or_default())
        }
    }
    seen
}

impl Board {
    pub(super) fn project_name(&self, id: i64) -> &str {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
            .unwrap_or("")
    }

    pub(super) fn item_details(&self, item: &Item) -> String {
        let mut labels = vec![calendar::name(item.lane).to_string()];
        if let Some(date) = item.period {
            labels.push(date.format("%-d %b %Y").to_string());
        }
        if item.schedule != Schedule::default() {
            labels.push(hours::summary(item.schedule));
        }
        if let Some(id) = item.project
            && !self.project_name(id).is_empty()
        {
            labels.push(self.project_name(id).to_string());
        }
        if let Some(day) = item.deadline {
            labels.push(format!("Due {day}"));
        }
        labels.join(" · ")
    }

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
    fn search_list(&self, child: Option<i64>, p: Palette, cx: &mut Context<Self>) -> Div {
        let filter = self.query.read(cx).value().to_lowercase();
        let banned = child
            .map(|id| excluded(&self.items, id))
            .unwrap_or_default();
        let mut results: Vec<_> = self
            .items
            .iter()
            .filter(|item| {
                !banned.contains(&item.id) && item.title.to_lowercase().contains(filter.trim())
            })
            .collect();
        results.sort_by_key(|i| i.done);
        let count = results.len();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(if child.is_some() {
                "Choose parent"
            } else {
                "Search all tasks"
            })
            .child(Input::new(&self.query))
            .child(div().text_xs().text_color(p.muted).child(if count > 100 {
                format!("Showing 100 of {count} · refine your search")
            } else {
                format!("{count} matches")
            }))
            .child(
                div()
                    .id("matches")
                    .max_h(px(250.))
                    .overflow_y_scroll()
                    .children(results.into_iter().take(100).map(|item| {
                        let (id, lane) = (item.id, item.lane);
                        let when = self.item_details(item);
                        div()
                            .id(("result", id as u64))
                            .cursor_pointer()
                            .rounded_md()
                            .p_2()
                            .hover(move |s| s.bg(p.wash))
                            .child(
                                div()
                                    .when(item.done, |s| s.line_through().text_color(p.muted))
                                    .child(item.title.clone()),
                            )
                            .child(div().text_color(p.muted).text_xs().child(when))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(child) = child {
                                    this.write(Change::Link(child, Some(id)), cx)
                                } else {
                                    this.open(Panel::Inspect(id), lane, this.position, w, cx)
                                }
                            }))
                    })),
            )
    }

    pub(super) fn project_links(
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
                        .p_2()
                        .cursor_pointer()
                        .truncate()
                        .rounded_md()
                        .hover(move |s| s.bg(p.line))
                        .when(selected, |s| {
                            s.text_color(p.accent).font_weight(FontWeight::SEMIBOLD)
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
                                    this.panel = None;
                                    cx.notify()
                                } else {
                                    this.write(Change::Assign(task, Some((id, None))), cx)
                                }
                            } else {
                                if this.busy {
                                    return;
                                }
                                this.panel = None;
                                this.page = Page::Project(id);
                                this.focus.focus(w, cx);
                                cx.notify()
                            }
                        }))
                }),
        )
    }

    pub(super) fn actions_panel(&self, panel: Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_1();
        match panel {
            Panel::MoveCard(..)|Panel::ColumnMenu(..)|Panel::ColumnName(..)|Panel::RemoveColumn(..)|Panel::Deadline(_)=>self.column_panel(panel,p,cx),
            Panel::BoardMenu(id)=>self.board_menu(id,p,cx),
            Panel::Pages => body
                .children(
                    Page::ALL
                        .into_iter()
                        .map(|page| self.page_button(page, true, p, cx)),
                )
                .child(self.action("Boards…", p, cx, |this, w, cx| {
                    this.open(Panel::Boards(None), Horizon::Inbox, this.position, w, cx)
                })),
            Panel::Search(child) => self.search_list(child, p, cx),
            Panel::Boards(task) => body
                .child(if task.is_some() {
                    "Move to board"
                } else {
                    "Project boards"
                })
                .child(
                    div()
                        .id("boards-list")
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .child(self.project_links(task, p, cx)),
                )
                .when_some(task.filter(|id|self.item(*id).project.is_some()), |s, id| {
                    s.child(self.action("Remove from board", p, cx, move |this, _, cx| {
                        this.write(Change::Assign(id, None), cx)
                    }))
                })
                .when(task.is_none(), |s| {
                    s.child(self.action("＋ New board", p, cx, |this, w, cx| {
                        this.open(Panel::BoardName(None), Horizon::Inbox, this.position, w, cx)
                    }))
                })
                .when(task.is_none(),|s|s.children(self.projects.iter().filter(|b|b.archived).map(|b|{
                    let id=b.id;let fav=b.favourite;
                    div().id(("restore",id as u64)).cursor_pointer().p_2().text_color(p.accent).child(format!("Restore {}",b.name)).on_click(cx.listener(move|this,_,_,cx|this.write(Change::Organise(id,fav,false),cx)))
                })))
                .when(task.is_some() && !self.projects.iter().any(|b|!b.archived&&b.template.is_none()), |s| {
                    s.child("Create a board from Boards first.")
                }),
            Panel::BoardName(_) | Panel::Rename(_) => body
                .child(div().font_weight(FontWeight::SEMIBOLD).child(match panel {
                    Panel::Rename(_) => "Rename item",
                    Panel::BoardName(Some(_)) => "Rename board",
                    _ if self.draft.saving_template => "Save as template",
                    _ => "New board",
                }))
                .when(matches!(panel,Panel::BoardName(_)),|s|s.child(div().text_xs().text_color(p.muted).child(if matches!(panel,Panel::BoardName(None))&&self.draft.saving_template {"Template name"}else{"Board name"})))
                .child(Input::new(&self.input))
                .when(matches!(panel,Panel::BoardName(None)),|s|s.child(self.chooser(p,cx)))
                .when_some(self.error.clone(), |s, e| {
                    s.child(div().text_color(p.accent).child(e))
                })
                .child(self.action(if matches!(panel,Panel::BoardName(None))&&!self.draft.saving_template {"Create board"}else{"Save"}, p, cx, |this, _, cx| this.save(cx)).bg(p.wash).text_color(p.accent).font_weight(FontWeight::SEMIBOLD)),
            Panel::ConfirmMove(id,place)=>body
                .child(format!("Move “{}” to {}?",self.item(id).title,place.lane.subtitle(place.date)))
                .child("This clears the time block and repeat rule.")
                .child(self.action("Move",p,cx,move|this,_,cx|this.write(Change::Edit(id,this.item(id).title.clone(),place),cx)))
                .child(self.action("Cancel",p,cx,|this,_,cx|{this.panel=None;cx.notify()})),
            Panel::ConfirmBoard(id)=>body.child(format!("Remove “{}”?",self.project_name(id)))
                .child("All tasks will keep their dates. Undo can restore the board during this session.")
                .child(self.action("Delete board",p,cx,move|this,_,cx|this.write(Change::Project(id,None),cx)))
                .child(self.action("Cancel",p,cx,|this,_,cx|{this.panel=None;cx.notify()})),
            Panel::ConfirmDelete(id) => body
                .child(format!("Delete “{}”?", self.item(id).title))
                .child("Linked steps will keep their dates and become independent.")
                .child(self.action("Delete item", p, cx, move |this, _, cx| {
                    this.write(Change::Delete(id), cx)
                }))
                .child(self.action("Cancel", p, cx, |this, _, cx| {
                    this.panel = None;
                    cx.notify()
                })),
            Panel::Menu(id) => {
                let item = self.item(id);
                let lane = item.lane;
                let done = item.done;
                let next = move |panel| {
                    move |this: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                        this.open(panel, lane, this.position, w, cx)
                    }
                };
                body.child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .truncate()
                        .child(item.title.clone()),
                )
                .child(self.action("Rename", p, cx, next(Panel::Rename(id))))
                .child(self.action(
                    if matches!(lane, Horizon::Today | Horizon::Week | Horizon::Inbox) {
                        "Add subtask"
                    } else {
                        "Add subgoal"
                    },
                    p,
                    cx,
                    move |this, w, cx| {
                        let child = if lane == Horizon::Inbox {
                            lane
                        } else {
                            Horizon::BOARD[(lane as usize).saturating_sub(1)]
                        };
                        this.open(Panel::New(Some(id)), child, this.position, w, cx)
                    },
                ))
                .child(self.action("Edit and schedule…", p, cx, next(Panel::Edit(id))))
                .child(self.action("Deadline…",p,cx,next(Panel::Deadline(id))))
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
                    next(Panel::Search(Some(id))),
                ))
                .when(item.parent.is_some(), |s| {
                    s.child(self.action("Unlink parent", p, cx, move |this, _, cx| {
                        this.write(Change::Link(id, None), cx)
                    }))
                })
                .when_some(item.project.filter(|id|self.projects.iter().any(|b|b.id==*id)),|s,board|s.child(self.action("Move to column…",p,cx,next(Panel::MoveCard(board,id)))))
                .child(self.action("Move to board…", p, cx, next(Panel::Boards(Some(id)))))
                .child(self.action(
                    "Delete…",
                    p,
                    cx,
                    next(Panel::ConfirmDelete(id)),
                ))
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn project_page(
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
                        this.open(
                            Panel::ColumnName(id, None),
                            Horizon::Inbox,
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
                        Horizon::Inbox,
                        point(w.viewport_size().width - px(90.), px(95.)),
                        w,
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
            .child(div().id("project-items").flex_1().min_h_0().overflow_y_scroll()
                .when(items.clone().next().is_none(),|s|s.child(div().py_3().text_color(p.muted).child("Add your first task above. It will appear here and in Inbox until you schedule it.")))
                .children(groups))
    }
}
