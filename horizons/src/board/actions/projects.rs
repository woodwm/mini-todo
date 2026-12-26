use super::super::navigation::sidebar::{Item as SidebarItem, Stops};
use super::super::popover::anchor::{AnchorSource, Hang};
use super::*;

fn list_groups<'a>(
    board: &Project,
    tasks: impl Iterator<Item = &'a Item>,
    by_horizon: bool,
) -> Vec<(String, Vec<&'a Item>)> {
    let mut groups: std::collections::BTreeMap<Option<i64>, Vec<&Item>> = Default::default();
    for task in tasks {
        let key = if by_horizon {
            Some(task.lane as i64)
        } else {
            task.column
        };
        groups.entry(key).or_default().push(task);
    }
    if by_horizon {
        return Horizon::ALL
            .into_iter()
            .filter_map(|lane| {
                let mut group = groups.remove(&Some(lane as i64))?;
                group.sort_by_key(|item| (item.done, item.period, item.schedule.block));
                // Undated cards stay on the board; they are not in Backlog.
                let label = if lane == Horizon::Inbox {
                    "No date"
                } else {
                    calendar::name(lane)
                };
                Some((label.to_owned(), group))
            })
            .collect();
    }
    // Preserve the board's visual column order and the stored card order. Every
    // column has a group, in `board.columns` order, even when it holds no cards.
    let mut ordered: Vec<_> = board
        .columns
        .iter()
        .map(|column| {
            let rows = groups.remove(&Some(column.id)).unwrap_or_default();
            (column.name.clone(), rows)
        })
        .collect();
    if !groups.is_empty() {
        ordered.push((
            "No column".to_owned(),
            groups.into_values().flatten().collect(),
        ));
    }
    ordered
}

#[cfg(test)]
mod tests;

impl Board {
    pub(in crate::board) fn project_name(&self, id: i64) -> &str {
        self.planner
            .project(id)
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
                        "Choose a board"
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
                s.children(
                    self.planner
                        .projects()
                        .iter()
                        .filter(|b| b.archived)
                        .map(|b| {
                            let id = b.id;
                            let fav = b.favourite;
                            div()
                                .id(("restore", id as u64))
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .aria_label(format!("Restore {}", b.name))
                                .cursor_pointer()
                                .p_2()
                                .text_color(p.accent)
                                .child(format!("Restore {}", b.name))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.write(Change::Organise(id, fav, false), cx)
                                }))
                        }),
                )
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
                task.is_some() && self.planner.open_boards().next().is_none(),
                |s| s.child("Create a board from Boards first."),
            )
    }

    pub(in crate::board) fn project_links(
        &self,
        task: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        self.project_links_with(task, None, p, cx)
    }

    /// `stops` is given by the sidebar, where the links share one Tab stop.
    pub(in crate::board) fn project_links_with(
        &self,
        task: Option<i64>,
        stops: Option<&Stops>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div().children(
            self.planner
                .projects()
                .iter()
                .filter(|b| b.template.is_none() && !b.archived)
                .map(|project| {
                    let id = project.id;
                    let selected = task
                        .map(|t| self.item(t).project == Some(id))
                        .unwrap_or(self.page == Page::Project(id));
                    div()
                        .id(("project", id as u64))
                        .role(Role::Button)
                        .map(|el| ui::keyboard_control(el, p))
                        .map(|el| Stops::attach(stops, SidebarItem::Page(Page::Project(id)), el))
                        .aria_label(project.name.clone())
                        .aria_selected(selected)
                        .email_drop(Destination::Board(id, None), p, cx)
                        .px_2()
                        .h(px(32.))
                        .text_body()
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
                                    this.editors.close_panel();
                                    cx.notify()
                                } else {
                                    this.write(Change::Assign(task, Some((id, None))), cx)
                                }
                            } else {
                                if this.busy() {
                                    return;
                                }
                                this.editors.close_panel();
                                this.page = Page::Project(id);
                                this.focus.focus(w, cx);
                                cx.notify()
                            }
                        }))
                }),
        )
    }

    /// The tasks of each group in a board's List, in the order drawn.
    pub(in crate::board) fn list_view_groups(&self, id: i64) -> Vec<(i64, Vec<i64>)> {
        let items = self
            .planner
            .items()
            .iter()
            .filter(|i| i.project == Some(id));
        let by_horizon = self.horizon_lists.contains(&id);
        let project = self.project(id);
        list_groups(project, items, by_horizon)
            .into_iter()
            .enumerate()
            .map(|(at, (_, rows))| {
                // The column or horizon, so that a key outlives an emptied group.
                let key = if by_horizon {
                    rows.first().map_or(-1, |i| i.lane as i64)
                } else {
                    project.columns.get(at).map_or(-1, |c| c.id)
                };
                (key, rows.iter().map(|i| i.id).collect())
            })
            .collect()
    }

    pub(in crate::board) fn project_page(
        &self,
        id: i64,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = self
            .planner
            .items()
            .iter()
            .filter(|i| i.project == Some(id));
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
                    .serif()
                    .text_display()
                    .child(self.project_name(id).to_string()),
            )
            .when(!self.lists.contains(&id), |s| {
                s.child(
                    self.action("＋ Column", p, cx, move |this, w, cx| {
                        this.edit_field(
                            Field::ColumnName(id, None),
                            point(
                                margins(w).left + view_size(w).width - px(280.),
                                workspace_top(w) + px(51.),
                            ),
                            w,
                            cx,
                        )
                    })
                    .aria_label("Add column")
                    .anchor_source(&self.editors.anchors, "add-column", Hang::Control)
                    .text_color(p.accent),
                )
            })
            .child(self.view_switch(id, p, cx))
            .child(
                self.action(
                    if view_size(w).width < px(670.) {
                        "•••"
                    } else {
                        "Board options ▾"
                    },
                    p,
                    cx,
                    move |this, w, cx| {
                        this.open(
                            Panel::BoardMenu(id),
                            point(
                                margins(w).left + view_size(w).width - px(90.),
                                workspace_top(w) + px(51.),
                            ),
                            cx,
                        )
                    },
                )
                .role(Role::Button)
                .map(|el| ui::keyboard_control(el, p))
                .aria_label("Board options")
                .debug_selector(|| "board-options".into())
                .anchor_source(
                    &self.editors.anchors,
                    "board-options",
                    Hang::Control,
                ),
            );
        let total = items.clone().count();
        let done = items.clone().filter(|i| i.done).count();
        let progress = div()
            .flex()
            .gap_2()
            .items_center()
            .mb_3()
            .text_detail()
            .text_color(p.muted)
            .child(self.badge(id))
            .child(format!("{done} of {total} done"));
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px_4()
            .child(header)
            .child(progress);
        let listed = self.lists.contains(&id);
        self.list_aligned
            .set(listed && content_width(w, self.sidebar) >= rows::ALIGNED_WIDTH);
        if !listed {
            return page.child(self.kanban(id, p, w, cx));
        }
        let capture = self.capture_bar(p, cx);
        let by_horizon = self.horizon_lists.contains(&id);
        let project = self.project(id);
        let groups = list_groups(project, items, by_horizon);
        let aligned = self.list_aligned.get();
        let list = div()
            .id("project-items")
            .role(Role::List)
            .aria_label(self.project_name(id).to_owned())
            .email_drop(Destination::Board(id, None), p, cx)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.selection.list)
            .when(total == 0, |s| {
                s.child(div().py_3().text_color(p.muted).child(
                    "Add your first task above. It stays on this board until you schedule it.",
                ))
            })
            .children(
                groups
                    .into_iter()
                    .enumerate()
                    .map(|(index, (label, rows))| {
                        // Headings match Board view. Collapsing only saves width
                        // there, so List keeps every card in view.
                        let column = (!by_horizon).then(|| project.columns.get(index)).flatten();
                        let heading = match column {
                            Some(column) => {
                                let col = column.id;
                                div()
                                    .debug_selector(move || format!("list-column-{col}"))
                                    .py_1()
                                    .child(Self::column_label(column, rows.len(), p))
                                    .into_any_element()
                            }
                            None => div()
                                .id(("board-group-name", index))
                                .role(Role::Heading)
                                .aria_label(label.clone())
                                .text_color(p.accent)
                                .child(label.clone())
                                .into_any_element(),
                        };
                        div()
                            .id(("board-group", index))
                            .role(Role::List)
                            .aria_label(label)
                            .py_2()
                            .border_t_1()
                            .border_color(p.line)
                            .child(heading)
                            .children(rows.into_iter().enumerate().map(|(at, i)| {
                                // The rule sits outside the row, clear of its drop line.
                                div()
                                    .when(aligned && at > 0, |s| {
                                        s.border_t_1().border_color(p.wash)
                                    })
                                    .child(
                                        self.tracked_row(i, p, cx)
                                            .when(self.selection.show.get() == Some(i.id), |s| {
                                                s.child(self.selection.list_marker())
                                            }),
                                    )
                            }))
                    }),
            );
        page.child(capture).child(list)
    }
}

#[::core::prelude::v1::test]
fn board_list_groups_match_board_order_or_planning_horizons() {
    let root = tempfile::tempdir().unwrap();
    let day = "2028-02-29".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    seed_board_demo(&db, day).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let board = &projects[0];
    let groups = list_groups(board, items.iter(), false);
    let expected: Vec<_> = board
        .columns
        .iter()
        .flat_map(|column| {
            items
                .iter()
                .filter(move |task| task.column == Some(column.id))
        })
        .collect();
    assert!(
        groups
            .iter()
            .flat_map(|(_, rows)| rows.iter().copied())
            .eq(expected)
    );
    let horizons = list_groups(board, items.iter(), true);
    assert_eq!(
        horizons.iter().map(|(_, rows)| rows.len()).sum::<usize>(),
        items.len()
    );
    for (label, rows) in horizons {
        assert!(rows.iter().all(|task| {
            calendar::name(task.lane) == label || task.lane == Horizon::Inbox && label == "No date"
        }));
    }
}
