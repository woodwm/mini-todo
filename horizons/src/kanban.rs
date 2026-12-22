use super::*;
use crate::domain::Column;
use calendar::Dragged;
use std::collections::HashMap;

// Borrow this render's rows. Child links can cross boards, and the first
// two previews must follow the same order as the complete task list.
struct Cards<'a> {
    board: i64,
    columns: HashMap<i64, Vec<&'a Item>>,
    previews: HashMap<i64, Vec<&'a Item>>,
}

impl<'a> Cards<'a> {
    fn new(board: i64, items: &'a [Item]) -> Self {
        let mut cards = Self {
            board,
            columns: HashMap::new(),
            previews: HashMap::new(),
        };
        for item in items {
            if item.project == Some(board)
                && let Some(col) = item.column
            {
                cards.columns.entry(col).or_default().push(item);
            }
            // Exclude board members before taking two, even when their column is hidden.
            if item.project != Some(board)
                && let Some(parent) = item.parent
            {
                let preview = cards
                    .previews
                    .entry(parent)
                    .or_insert_with(|| Vec::with_capacity(2));
                if preview.len() < 2 {
                    preview.push(item);
                }
            }
        }
        cards
    }
    fn preview(&self, id: i64) -> impl Iterator<Item = &'a Item> + '_ {
        self.previews.get(&id).into_iter().flatten().copied()
    }
}

const MIN_WIDTH: f32 = 180.;
const COLUMN_GAP: f32 = 12.;

fn column_width(viewport: f32, count: usize, populated: usize) -> f32 {
    let available = viewport - 32. - COLUMN_GAP * count.saturating_sub(1) as f32;
    ((available - MIN_WIDTH * (count - populated) as f32) / populated.max(1) as f32)
        .clamp(MIN_WIDTH, 290.)
}

const COLORS: [u32; 6] = [0x8492a6, 0xb69a6b, 0x9c8dad, 0x7797a9, 0x769989, 0xb88376];
// Stored alongside palette indices, independent of future palette additions.
const NO_COLOR: usize = 255;

impl Board {
    pub(super) fn project(&self, id: i64) -> &Project {
        self.projects
            .iter()
            .find(|b| b.id == id)
            .expect("visible board")
    }
    pub(super) fn column(&self, board: i64, col: i64) -> &Column {
        self.project(board)
            .columns
            .iter()
            .find(|c| c.id == col)
            .expect("visible column")
    }
    pub(super) fn active_column(&self, id: i64) -> Option<ColumnId> {
        let target = self.drafts.adding_card?;
        let col = target.column?;
        (target.project == ProjectId(id)
            && !self.lists.contains(&id)
            && self
                .project(id)
                .columns
                .iter()
                .any(|c| c.id == col.0 && !c.collapsed))
        .then_some(col)
    }
    pub(super) fn view_switch(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        ui::segments(p)
            .w(px(104.))
            .children(["Board", "List"].into_iter().enumerate().map(|(i, label)| {
                let list = i == 1;
                ui::segment(label, label, self.lists.contains(&id) == list, p)
                    .role(Role::Button)
                    .map(|el| ui::keyboard_control(el, p))
                    .aria_label(label)
                    .aria_selected(self.lists.contains(&id) == list)
                    .px_2()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.busy() {
                            return;
                        }
                        if list {
                            this.lists.insert(id);
                        } else {
                            this.lists.remove(&id);
                        }
                        this.drafts.adding_card = None;
                        this.focus.focus(w, cx);
                        cx.notify()
                    }))
            }))
    }
    pub(super) fn save_column(
        &mut self,
        id: i64,
        col: Option<i64>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let mut cols = self.project(id).columns.clone();
        if cols
            .iter()
            .any(|c| Some(c.id) != col && c.name.to_lowercase() == name.to_lowercase())
        {
            self.error = Some("Choose a different column name".into());
            cx.notify();
            return;
        }
        if let Some(col) = col {
            cols.iter_mut().find(|c| c.id == col).unwrap().name = name;
        } else {
            cols.push(Column {
                id: Workspace::new_id(),
                name,
                color: cols.len() % COLORS.len(),
                collapsed: false,
            });
        }
        self.write(Change::Layout(id, cols, vec![]), cx)
    }
    fn update_column(
        &mut self,
        id: i64,
        col: i64,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vec<Column>, usize),
    ) {
        let mut columns = self.project(id).columns.clone();
        let index = columns.iter().position(|c| c.id == col).unwrap();
        edit(&mut columns, index);
        self.write(Change::Layout(id, columns, vec![]), cx)
    }
    pub(super) fn toggle_deadline_input(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy()
            && let Some(Panel::Field(Field::Deadline(_), field)) = &self.editors.panel
        {
            self.editors.typing_deadline = !self.editors.typing_deadline;
            if self.editors.typing_deadline {
                field.update(cx, |f, cx| f.focus(w, cx));
            } else {
                self.focus.focus(w, cx);
            }
            self.editors.picker = None;
            cx.notify();
        }
    }

    fn deadline_editor(
        &self,
        field: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = field.read(cx).value();
        let body = div().flex().flex_col().gap_1();
        let body = if self.editors.typing_deadline {
            body.child(ui::field(field, self.busy(), p))
        } else {
            let date = planning::parse_date(&value, today_date());
            body.child(
                self.picker(date, p, cx)
                    .debug_selector(|| "deadline-calendar".to_string()),
            )
        };
        let toggle = if self.editors.typing_deadline {
            "Show calendar"
        } else {
            "Type date…"
        };
        let tools = div()
            .flex()
            .items_center()
            .text_xs()
            .when(!value.is_empty(), |s| {
                s.child(
                    self.action("Clear deadline", p, cx, |b, w, cx| {
                        if !b.busy()
                            && let Some(Panel::Field(Field::Deadline(_), field)) = &b.editors.panel
                        {
                            field.update(cx, |f, cx| f.set_value("", w, cx));
                            b.editors.picker = None;
                            b.error = None;
                            cx.notify()
                        }
                    })
                    .debug_selector(|| "clear-deadline".to_string())
                    .text_color(p.accent),
                )
            })
            .child(div().flex_1())
            .child(
                self.action(toggle, p, cx, Self::toggle_deadline_input)
                    .text_color(p.muted),
            );
        body.child(tools)
    }

    pub(super) fn column_panel(&self, panel: &Panel, p: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_2();
        match *panel {
            Panel::Field(target, ref field) => {
                let deadline = matches!(target, Field::Deadline(_));
                let title = match target {
                    Field::ColumnName(_, None) => "New column",
                    Field::Deadline(_) => "Deadline",
                    _ => "Rename column",
                };
                let body = body.child(div().font_weight(FontWeight::SEMIBOLD).child(title));
                let body = if deadline {
                    body.child(self.deadline_editor(field, p, cx))
                } else {
                    body.child(ui::field(field, self.busy(), p))
                };
                let submit =
                    ui::primary("submit-field", if deadline { "Apply" } else { "Save" }, p)
                        .on_click(cx.listener(|b, _, _, cx| b.save(cx)));
                body.when_some(self.error.clone(), |s, e| {
                    s.child(div().text_xs().text_color(p.accent).child(e))
                })
                .child(self.dialog_actions(submit, p, cx))
            }
            Panel::MoveCard(board, item) => {
                body.child("Move to column")
                    .children(self.project(board).columns.iter().map(|col| {
                        let id = col.id;
                        div()
                            .id(("target", id as u64))
                            .role(Role::Button)
                            .map(|el| ui::keyboard_control(el, p))
                            .aria_label(format!("Move to {}", col.name))
                            .p_2()
                            .cursor_pointer()
                            .rounded_md()
                            .hover(move |s| s.bg(p.wash))
                            .child(col.name.clone())
                            .when(self.item(item).column == Some(id), |s| {
                                s.text_color(p.accent).child("  ✓")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.item(item).column != Some(id) {
                                    this.write(Change::Assign(item, Some((board, Some(id)))), cx)
                                } else {
                                    this.editors.panel = None;
                                    cx.notify()
                                }
                            }))
                    }))
            }
            Panel::RemoveColumn(id, col) => {
                let next = self
                    .project(id)
                    .columns
                    .iter()
                    .find(|c| c.id != col)
                    .unwrap();
                let delete = ui::danger("delete-column", "Delete column", p).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.update_column(id, col, cx, |cols, i| {
                            cols.remove(i);
                        })
                    },
                ));
                body.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Delete “{}”?", self.column(id, col).name)),
                )
                .child(div().text_sm().text_color(p.muted).child(format!(
                    "Its cards will move to “{}” and keep their dates.",
                    next.name
                )))
                .child(self.dialog_actions(delete, p, cx))
            }
            Panel::ColumnMenu(id, col) => {
                let columns = &self.project(id).columns;
                let index = columns.iter().position(|c| c.id == col).unwrap();
                body.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(columns[index].name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .p_1()
                        .children(COLORS.into_iter().enumerate().map(|(i, tint)| {
                            div()
                                .id(("tint", i))
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .aria_label(["Blue", "Green", "Gold", "Violet", "Teal", "Coral"][i])
                                .aria_selected(i == columns[index].color)
                                .size(px(26.))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(rgb(tint))
                                .flex()
                                .justify_center()
                                .items_center()
                                .when(i == columns[index].color, |s| {
                                    s.text_color(rgb(0xffffff)).child("✓")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.update_column(id, col, cx, |cols, k| cols[k].color = i)
                                }))
                        })),
                )
                .child(self.action(
                    if columns[index].color == NO_COLOR {
                        "✓ No colour"
                    } else {
                        "No colour"
                    },
                    p,
                    cx,
                    move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, k| cols[k].color = NO_COLOR)
                    },
                ))
                .child(self.action("Rename column", p, cx, move |this, w, cx| {
                    this.edit_field(Field::ColumnName(id, Some(col)), this.position, w, cx)
                }))
                .when(index > 0, |s| {
                    s.child(self.action("Move left", p, cx, move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| cols.swap(i, i - 1))
                    }))
                })
                .when(index + 1 < columns.len(), |s| {
                    s.child(self.action("Move right", p, cx, move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| cols.swap(i, i + 1))
                    }))
                })
                .child(self.action(
                    if columns[index].collapsed {
                        "Expand"
                    } else {
                        "Collapse"
                    },
                    p,
                    cx,
                    move |this, _, cx| {
                        this.update_column(id, col, cx, |cols, i| {
                            cols[i].collapsed = !cols[i].collapsed
                        })
                    },
                ))
                .when(columns.len() > 1, |s| {
                    s.child(self.action("Delete column…", p, cx, move |this, _, cx| {
                        this.open(Panel::RemoveColumn(id, col), this.position, cx)
                    }))
                })
            }
            _ => unreachable!(),
        }
    }
    pub(super) fn preview_card(&self, item: &Item, p: Palette) -> Stateful<Div> {
        self.card_face(
            item,
            // Every step in a template already has a card on this board.
            std::iter::empty(),
            div().p_1().child(
                div()
                    .size(px(17.))
                    .rounded_full()
                    .border_1()
                    .border_color(p.muted),
            ),
            p,
        )
    }

    fn card_face<'a>(
        &self,
        item: &Item,
        preview: impl Iterator<Item = &'a Item>,
        tick: impl IntoElement,
        p: Palette,
    ) -> Stateful<Div> {
        let (id, lane) = (item.id, item.lane);
        let (done, total) = item.progress;
        let mut info = vec![];
        if item.period.is_some() {
            info.push(format!("Plan: {}", planning::item_when(item, today_date())));
        } else if lane == Horizon::Lifetime {
            info.push("Plan: Lifetime".into());
        }
        if item.schedule.extra_days == 0 && item.schedule != Schedule::default() {
            info.push(hours::summary(item.schedule));
        }
        div()
            .id(("card", id as u64))
            .role(Role::ListItem)
            .aria_label(item.title.clone())
            .rounded_lg()
            .p_3()
            .mb_2()
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .child(
                div().flex().items_start().gap_1().child(tick).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pt(px(2.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(ui::task_title(item, p)),
                ),
            )
            .when(!info.is_empty(), |s| {
                s.child(
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(p.muted)
                        .child(info.join(" · ")),
                )
            })
            .when_some(item.deadline, |s, day| {
                s.child(
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(if day < today_date() && !item.done {
                            p.accent
                        } else {
                            p.muted
                        })
                        .child(format!("Due: {}", planning::day_label(day, today_date()))),
                )
            })
            .when(total > 0, |s| {
                s.child(
                    div()
                        .mt_2()
                        .text_xs()
                        .text_color(p.muted)
                        .child(rows::subtask_progress(done, total)),
                )
                .children(preview.map(|child| {
                    div()
                        .id(("step", child.id as u64))
                        .debug_selector(|| "board-card-step".to_owned())
                        .role(Role::Label)
                        .aria_label(format!(
                            "{}: {}",
                            if child.done { "Completed" } else { "Open" },
                            child.title
                        ))
                        .tooltip(planning::hint(child.title.clone()))
                        .mt_1()
                        .text_xs()
                        .line_clamp(2)
                        .text_color(p.muted)
                        .child(format!(
                            "{}  {}",
                            if child.done { "✓" } else { "○" },
                            child.title
                        ))
                }))
            })
    }
    fn card(
        &self,
        item: &Item,
        cards: &Cards<'_>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        self.card_face(item, cards.preview(id), self.tick(item, p, cx), p)
            .tab_index(0)
            .focus_visible(move |s| s.border_color(p.accent).bg(p.today))
            .on_key_down(
                cx.listener(move |b, e: &KeyDownEvent, w, cx| b.task_shortcut(id, e, w, cx)),
            )
            .cursor_pointer()
            .hover(move |s| s.border_color(p.muted))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.open(Panel::Menu(id), e.position, cx)
                }),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.open(Panel::Inspect(id, None), e.position(), cx)
            }))
            .map(|el| self.task_drag_source(el, item, cx))
    }
    pub(super) fn column_label(column: &Column, count: usize, p: Palette) -> Stateful<Div> {
        div()
            .id(("board-column-heading", column.id as u64))
            .role(Role::Heading)
            .aria_label(format!("{} ({count})", column.name))
            .flex()
            .min_w_0()
            .items_center()
            .gap_1()
            .when_some(COLORS.get(column.color).copied(), |s, tint| {
                s.child(
                    div()
                        .size(px(8.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(tint))
                        .mr(px(2.)),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(column.name.clone()),
            )
            .child(
                div()
                    .ml(px(2.))
                    .flex_shrink_0()
                    .text_color(p.muted)
                    .text_xs()
                    .child(count.to_string()),
            )
    }
    fn stack(
        &self,
        cards: &Cards<'_>,
        column: &Column,
        width: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let board = cards.board;
        let col = column.id;
        let items = cards
            .columns
            .get(&col)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let count = items.len();

        let title = div()
            .flex()
            .items_center()
            .gap_1()
            .mb_2()
            .child(
                div()
                    .id(("fold", col as u64))
                    .role(Role::Button)
                    .map(|el| ui::keyboard_control(el, p))
                    .aria_expanded(!column.collapsed)
                    .aria_label(format!(
                        "{} {}",
                        if column.collapsed {
                            "Expand"
                        } else {
                            "Collapse"
                        },
                        column.name
                    ))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .py_1()
                    .child(if column.collapsed { "▸" } else { "▾" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_column(board, col, cx, |cols, i| {
                            cols[i].collapsed = !cols[i].collapsed
                        })
                    })),
            )
            .child(Self::column_label(column, count, p))
            .child(div().flex_1())
            .child(
                div()
                    .id(("options", col as u64))
                    .role(Role::Button)
                    .map(|el| ui::keyboard_control(el, p))
                    .aria_label(format!("{} options", column.name))
                    .cursor_pointer()
                    .p_1()
                    .rounded_md()
                    .hover(move |s| s.bg(p.line))
                    .child("•••")
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        this.open(Panel::ColumnMenu(board, col), e.position(), cx)
                    })),
            );
        let stack = div()
            .id(("stack", col as u64))
            .role(Role::List)
            .aria_label(column.name.clone())
            .email_drop(Destination::Board(board, Some(col)), p, cx)
            .flex()
            .flex_col()
            .w(width)
            .flex_shrink_0()
            .rounded_lg()
            .bg(p.wash)
            .p_2()
            .child(title)
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                let item = this.item(d.0);
                if item.project != Some(board) || item.column != Some(col) {
                    this.write(Change::Assign(d.0, Some((board, Some(col)))), cx)
                }
            }));
        if column.collapsed {
            return stack.h(px(54.));
        }
        let add = if self.active_column(board) == Some(ColumnId(col)) {
            div()
                .mb_2()
                .child(ui::field(&self.capture, self.busy(), p))
                .into_any_element()
        } else {
            div()
                .id(("add-card", col as u64))
                .role(Role::Button)
                .map(|el| ui::keyboard_control(el, p))
                .aria_label(format!("Add card to {}", column.name))
                .p_2()
                .rounded_md()
                .text_color(p.muted)
                .cursor_pointer()
                .hover(move |s| s.bg(p.line).text_color(p.ink))
                .child("+ Add card")
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.busy() {
                        return;
                    }
                    this.drafts.adding_card = Some(Assignment {
                        project: ProjectId(board),
                        column: Some(ColumnId(col)),
                    });
                    this.capture.update(cx, |field, cx| field.focus(w, cx));
                    cx.notify()
                }))
                .into_any_element()
        };
        stack.h_full().child(
            div()
                .id(("cards", col as u64))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(items.iter().map(|item| self.card(item, cards, p, cx)))
                .child(add),
        )
    }

    pub(super) fn kanban(&self, id: i64, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let cards = Cards::new(id, &self.items);
        let project = self.project(id);
        let populated = |col: &Column| !col.collapsed && cards.columns.contains_key(&col.id);
        let count = project.columns.iter().filter(|col| populated(col)).count();
        let viewport = content_width(w, self.sidebar);
        let width = column_width(viewport, project.columns.len(), count);
        let visible = (viewport - 32.).max(1.);
        // Only boards whose columns all reach the minimum width need to scroll.
        let stride = MIN_WIDTH + COLUMN_GAP;
        let total = stride * project.columns.len() as f32 - COLUMN_GAP;
        let overflow = total > visible;
        let stacks = project
            .columns
            .iter()
            .map(|col| {
                let size = if populated(col) { width } else { MIN_WIDTH };
                self.stack(&cards, col, px(size), p, cx)
            })
            .collect::<Vec<_>>();
        let columns = div()
            .id(("kanban", id as u64))
            .track_scroll(&self.selection.scroll)
            .role(Role::List)
            .aria_label(project.name.clone())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .items_start()
            .gap(px(COLUMN_GAP))
            .when(!overflow, |s| s.pb_4())
            .overflow_x_scroll()
            .children(stacks);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(columns)
            .when(overflow, |s| {
                let end = total - visible;
                let offset = (-f32::from(self.selection.scroll.offset().x)).clamp(0., end);
                let arrow =
                    |label: &'static str, icon_name, target: f32, cx: &mut Context<Self>| {
                        let button = div()
                            .id(label)
                            .debug_selector(move || label.into())
                            .p_2()
                            .rounded_md()
                            .child(icon(icon_name, p.muted));
                        if target == offset {
                            return button.opacity(0.35);
                        }
                        ui::keyboard_control(button, p)
                            .role(Role::Button)
                            .aria_label(label)
                            .tooltip(planning::hint(label))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.wash))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                b.selection.scroll.set_offset(point(px(-target), px(0.)));
                                cx.notify();
                            }))
                    };
                let prev = (((offset / stride).ceil() - 1.) * stride).max(0.);
                let next = (((offset / stride).floor() + 1.) * stride).min(end);
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .child(arrow("Previous column", "chevron-left", prev, cx))
                        .child(
                            div()
                                .relative()
                                .h(px(3.))
                                .flex_1()
                                .rounded_full()
                                .bg(p.line)
                                .child(
                                    div()
                                        .absolute()
                                        .debug_selector(|| "board-visible-columns".into())
                                        .left(relative(offset / total))
                                        .w(relative(visible / total))
                                        .h_full()
                                        .rounded_full()
                                        .bg(p.muted),
                                ),
                        )
                        .child(arrow("Next column", "chevron-right", next, cx)),
                )
            })
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn cards_preserve_column_order_and_cross_board_previews() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, "2028-02-29".parse().unwrap()).unwrap();
    db.seed_context_tasks(100).unwrap();
    let mut items = db.load().unwrap();
    for item in &mut items {
        item.project = Some(item.id % 2);
        item.column = Some(item.id % 3);
        item.parent = (item.id % 4 != 1).then_some(item.id - (item.id - 1) % 4);
    }
    for _ in 0..2 {
        let cards = Cards::new(1, &items);
        for col in 0..3 {
            let expected = items
                .iter()
                .filter(|i| i.project == Some(1) && i.column == Some(col));
            assert!(cards.columns[&col].iter().copied().eq(expected));
        }
        for item in &items {
            assert!(
                cards.preview(item.id).eq(items
                    .iter()
                    .filter(|i| i.parent == Some(item.id) && i.project != Some(1))
                    .take(2))
            );
        }
        items.reverse();
        items[0].parent = None;
    }
}

#[::core::prelude::v1::test]
fn board_columns_distribute_remaining_space_to_populated_lists() {
    assert_eq!(column_width(800., 3, 2), 282.);
    assert_eq!(column_width(450., 3, 3), MIN_WIDTH);
    assert_eq!(column_width(1280., 3, 1), 290.);
    assert!(column_width(800., 3, 0).is_finite());
}

#[::core::prelude::v1::test]
fn same_board_children_never_displace_external_steps() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, "2028-02-29".parse().unwrap()).unwrap();
    db.seed_context_tasks(5).unwrap();
    let mut items = db.load().unwrap();
    let parent = items[0].id;
    for (index, item) in items.iter_mut().enumerate() {
        item.project = match index {
            0..=2 => Some(7),
            3 => Some(9),
            _ => None,
        };
        item.parent = (index != 0).then_some(parent);
        item.column = item.project.map(|_| i64::from(index == 2));
        item.done = index == 1;
    }
    items[0].progress = (1, 4);
    let cards = Cards::new(7, &items);
    assert_eq!(cards.columns[&0][0].progress, (1, 4));
    assert_eq!(cards.columns[&0][1].id, items[1].id);
    assert_eq!(cards.columns[&1][0].id, items[2].id);
    assert!(cards.preview(parent).eq(items[3..].iter()));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn board_navigation_tracks_overflow_and_stops_at_last_column() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let id = projects[0].id;
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.page = Page::Project(id);
        b
    });
    cx.simulate_resize(size(px(560.), px(680.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let first = cx.debug_bounds("board-visible-columns").unwrap();
    for (button, target) in [
        ("Next column", 192.),
        ("Next column", 384.),
        ("Next column", 420.),
        ("Next column", 420.),
        ("Previous column", 384.),
    ] {
        let at = cx.debug_bounds(button).unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            assert_eq!(board.read(cx).selection.scroll.offset().x, px(-target));
        });
        assert!(cx.debug_bounds("board-visible-columns").unwrap().left() > first.left());
    }
    cx.simulate_resize(size(px(1180.), px(680.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(cx.debug_bounds("board-visible-columns").is_none());
}
