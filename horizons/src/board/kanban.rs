use super::popover::anchor::{AnchorSource, Hang};
use super::*;
use crate::domain::Column;
use calendar::Dragged;
use std::collections::HashMap;

mod scrollbar;
pub(super) use scrollbar::Pointer;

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

// The column's new order once `id` has been dropped on `target`, or at the end.
fn placed(mut ids: Vec<i64>, id: i64, target: Option<i64>) -> Vec<i64> {
    let at = ids.iter().position(|&other| Some(other) == target);
    ids.retain(|&other| other != id);
    let at = at.unwrap_or(ids.len()).min(ids.len());
    ids.insert(at, id);
    ids
}

#[::core::prelude::v1::test]
fn dropped_cards_land_where_the_line_showed() {
    // Down takes the target's place and lands after it, up lands before it.
    assert_eq!(placed(vec![1, 2, 3], 1, Some(2)), [2, 1, 3]);
    assert_eq!(placed(vec![1, 2, 3], 3, Some(1)), [3, 1, 2]);
    assert_eq!(placed(vec![1, 2, 3], 1, None), [2, 3, 1]);
    // From another column the card goes before the target.
    assert_eq!(placed(vec![1, 2], 9, Some(2)), [1, 9, 2]);
    assert_eq!(placed(vec![], 9, None), [9]);
}

const COLORS: [u32; 6] = [0x8492a6, 0xb69a6b, 0x9c8dad, 0x7797a9, 0x769989, 0xb88376];
// The names of COLORS, in the same order. boardform.js uses them too.
const COLOR_NAMES: [&str; 6] = ["Slate", "Gold", "Violet", "Blue", "Green", "Coral"];
// Stored alongside palette indices, independent of future palette additions.
const NO_COLOR: usize = 255;

impl Board {
    pub(super) fn project(&self, id: i64) -> &Project {
        self.planner.project(id).expect("visible board")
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
            // Say it again if it was already showing.
            self.announcer.error = None;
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
    fn deadline_editor(
        &self,
        field: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = field.read(cx).value();
        let date = planning::parse_date(&value, today_date());
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                self.picker(date, p, cx)
                    .debug_selector(|| "deadline-calendar".into()),
            )
            .when(!value.is_empty(), |s| {
                s.child(
                    self.action("Clear deadline", p, cx, |b, w, cx| {
                        if !b.busy()
                            && let Some(Panel::Field(Field::Deadline(_), field)) = b.editors.panel()
                        {
                            field.update(cx, |f, cx| f.set_value("", w, cx));
                            b.editors.picker = None;
                            b.error = None;
                            cx.notify()
                        }
                    })
                    .debug_selector(|| "clear-deadline".into())
                    .text_detail()
                    .text_color(p.accent),
                )
            })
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
                let submit =
                    ui::primary("submit-field", if deadline { "Apply" } else { "Save" }, p)
                        .when(deadline, |s| s.track_focus(&self.deadline_apply))
                        .on_click(cx.listener(|b, _, _, cx| b.save(cx)));
                let body = if deadline {
                    body.child(self.deadline_editor(field, p, cx))
                } else {
                    body.child(ui::named_field(field, "Column name", self.busy(), p))
                }
                .when_some(self.error.clone(), |s, e| {
                    let line = div().text_detail().text_color(p.accent);
                    s.child(ui::readable(line, "field-error", e))
                })
                .child(self.dialog_actions(submit, p, cx));
                if deadline {
                    div().child(
                        body.id("deadline-picker")
                            .track_focus(&field.focus_handle(cx))
                            .tab_group()
                            .tab_stop(false),
                    )
                } else {
                    body
                }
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
                                    this.editors.close_panel();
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
                body.child(ui::readable(
                    div().font_weight(FontWeight::SEMIBOLD),
                    "confirm-title",
                    format!("Delete “{}”?", self.column(id, col).name),
                ))
                .child(ui::readable(
                    div().text_body().text_color(p.muted),
                    "confirm-detail",
                    format!(
                        "Its cards will move to “{}” and keep their dates.",
                        next.name
                    ),
                ))
                .child(self.dialog_actions(delete, p, cx))
            }
            Panel::ColumnMenu(id, col) => {
                let columns = &self.project(id).columns;
                let index = columns.iter().position(|c| c.id == col).unwrap();
                body.child(
                    div()
                        .debug_selector(|| "menu-heading".into())
                        .px_2()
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
                                .debug_selector(move || format!("tint-{i}"))
                                .role(Role::Button)
                                .map(|el| ui::keyboard_control(el, p))
                                .aria_label(COLOR_NAMES[i])
                                .aria_selected(i == columns[index].color)
                                .size(px(26.))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(rgb(tint))
                                .map(|el| ui::focus_ring(el, p, ui::Ring::Outside))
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
                .child(
                    self.action(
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
                    )
                    .aria_label("No colour")
                    .aria_selected(columns[index].color == NO_COLOR),
                )
                .child(self.action("Rename column", p, cx, move |this, w, cx| {
                    this.edit_field(Field::ColumnName(id, Some(col)), this.position, w, cx)
                }))
                .when(index > 0, |s| {
                    s.child(self.action("Move left", p, cx, move |this, _, cx| {
                        this.announcer.moving = Some(col);
                        this.update_column(id, col, cx, |cols, i| cols.swap(i, i - 1))
                    }))
                })
                .when(index + 1 < columns.len(), |s| {
                    s.child(self.action("Move right", p, cx, move |this, _, cx| {
                        this.announcer.moving = Some(col);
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
        .mb_2()
    }

    pub(super) fn drag_preview_card(&self, item: &Item, p: Palette) -> Stateful<Div> {
        self.card_face(item, std::iter::empty(), Self::tick_view(item.done, p), p)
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
            .aria_description(self.description(item))
            .rounded_lg()
            .p_3()
            .bg(p.paper)
            .border_1()
            .border_color(p.line)
            .child(
                div().flex().items_start().gap_1().child(tick).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pt(px(2.))
                        .child(ui::task_title(item, p)),
                ),
            )
            .when(!info.is_empty(), |s| {
                s.child(
                    div()
                        .mt_1()
                        .text_detail()
                        .text_color(p.muted)
                        .child(info.join(" · ")),
                )
            })
            .when_some(item.deadline, |s, day| {
                s.child(
                    div()
                        .mt_1()
                        .text_detail()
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
                        .text_detail()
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
                        .aria_value(format!(
                            "{}: {}",
                            if child.done { "Completed" } else { "Open" },
                            child.title
                        ))
                        .tooltip(planning::hint(child.title.clone()))
                        .mt_1()
                        .text_detail()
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
        let layout = planning::RowDragLayout::default();
        let tick = self
            .tick(item, p, cx)
            .track_focus(&self.row_handle(id, focus::TICK, cx));
        self.card_face(item, cards.preview(id), tick, p)
            .when_some(self.task_keys(item), |s, keys| s.aria_keyshortcuts(keys))
            .relative()
            .child(Self::measure_drag_row(id, &layout, false, cx))
            .tab_index(0)
            .track_focus(&self.row_handle(id, focus::TASK, cx))
            .map(|el| ui::focus_ring(el, p, ui::Ring::Bordered))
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
            .map(|el| self.task_card_drag(el, item, p, &layout, cx))
    }

    /// Put a card into a column, before `target` or else at the end. Within its
    /// own column it takes the target's place, as the List view's handle does.
    fn place_card(
        &mut self,
        id: i64,
        board: i64,
        col: i64,
        target: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let item = self.item(id);
        let moved = item.project != Some(board) || item.column != Some(col);
        let ids = self
            .planner
            .items()
            .iter()
            .filter(|i| i.project == Some(board) && i.column == Some(col))
            .map(|i| i.id)
            .collect();
        let order = Change::Order(placed(ids, id, target));
        self.announcer.moving = Some(id);
        self.write(
            if moved {
                Change::Batch(vec![Change::Assign(id, Some((board, Some(col)))), order])
            } else {
                order
            },
            cx,
        )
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
                    .text_detail()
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
                    // Room for the keyboard ring; the arrow stays put.
                    .p_1()
                    .mx(px(-4.))
                    .rounded_md()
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
                    .track_focus(&self.row_handle(col, focus::OPTIONS, cx))
                    .aria_label(format!("{} options", column.name))
                    .cursor_pointer()
                    .p_1()
                    .rounded_md()
                    .hover(move |s| s.bg(p.line))
                    .child("•••")
                    .debug_selector(move || format!("column-options-{col}"))
                    .anchor_source(
                        &self.editors.anchors,
                        ("options", col as u64),
                        Hang::Control,
                    )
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
            // The cards and the space below them say where a card lands. A drop
            // elsewhere only changes its column.
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                let item = this.item(d.0);
                if item.project != Some(board) || item.column != Some(col) {
                    this.place_card(d.0, board, col, None, cx)
                }
            }));
        if column.collapsed {
            return stack.h(px(54.));
        }
        let add = if self.active_column(board) == Some(ColumnId(col)) {
            div()
                .mb_2()
                .child(ui::named_field(&self.capture, "Task title", self.busy(), p))
                .into_any_element()
        } else {
            div()
                .id(("add-card", col as u64))
                .role(Role::Button)
                .map(|el| ui::keyboard_control(el, p))
                .track_focus(&self.row_handle(col, focus::ADD, cx))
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
        let dragged = self.dragged_task(cx).filter(|_| !self.busy());
        let dragged_at = items.iter().position(|item| Some(item.id) == dragged);
        let slots = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let target = item.id;
                let after = dragged_at.is_some_and(|from| from < index);
                div()
                    .id(("card-slot", target as u64))
                    .debug_selector(move || format!("card-slot-{target}"))
                    .flex_shrink_0()
                    .py(px(4.))
                    .when(dragged.is_some_and(|id| id != target), |s| {
                        s.drag_over::<Dragged>(move |s, _, _, _| {
                            // The line takes its room from the padding, so nothing shifts.
                            let s = s.border_color(p.accent);
                            if after {
                                s.pb(px(2.)).border_b_2()
                            } else {
                                s.pt(px(2.)).border_t_2()
                            }
                        })
                        .on_drop(cx.listener(
                            move |b, d: &Dragged, _, cx| {
                                b.place_card(d.0, board, col, Some(target), cx)
                            },
                        ))
                    })
                    .child(self.card(item, cards, p, cx))
            })
            .collect::<Vec<_>>();
        let last = dragged_at.is_some_and(|at| at + 1 == items.len());
        let tail = div()
            .id(("column-end", col as u64))
            .debug_selector(move || format!("column-end-{col}"))
            .flex_1()
            .flex_shrink_0()
            .border_t_2()
            .border_color(transparent_black())
            .when(dragged.is_some() && !last, |s| {
                s.drag_over::<Dragged>(move |s, _, _, _| s.border_color(p.accent))
                    .on_drop(cx.listener(move |b, d: &Dragged, _, cx| {
                        b.place_card(d.0, board, col, None, cx)
                    }))
            })
            .child(add);
        let scroll = self
            .selection
            .columns
            .borrow_mut()
            .entry(col)
            .or_default()
            .clone();
        stack.h_full().child(
            div()
                .id(("cards", col as u64))
                .track_scroll(&scroll)
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(slots)
                .child(tail),
        )
    }

    /// The cards of each column, in the order drawn.
    pub(super) fn card_groups(&self, board: i64) -> Vec<(i64, Vec<i64>)> {
        let cards = Cards::new(board, self.planner.items());
        let columns = &self.project(board).columns;
        columns
            .iter()
            .map(|column| {
                let shown = cards.columns.get(&column.id).filter(|_| !column.collapsed);
                let ids = shown.into_iter().flatten().map(|i| i.id).collect();
                (column.id, ids)
            })
            .collect()
    }

    pub(super) fn kanban(&self, id: i64, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let cards = Cards::new(id, self.planner.items());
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
        if !overflow {
            self.selection.bar.forget();
        }
        let stacks = project
            .columns
            .iter()
            .map(|col| {
                let size = if populated(col) { width } else { MIN_WIDTH };
                self.stack(&cards, col, px(size), p, cx)
            })
            .collect::<Vec<_>>();
        let lists = project
            .columns
            .iter()
            .filter(|col| !col.collapsed)
            .filter_map(|col| self.selection.columns.borrow().get(&col.id).cloned())
            .collect();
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
            .child(self.edge_scroll(lists, cx))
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
                        .child(self.board_scrollbar(id, total, visible, p))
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

#[::core::prelude::v1::test]
fn column_colours_and_names_match_the_web_page() {
    let list = |name: &str, values: Vec<String>| {
        let values = values
            .iter()
            .map(|v| format!("\"{v}\""))
            .collect::<Vec<_>>();
        format!("const {name} = [{}];", values.join(", "))
    };
    let colors = COLORS.map(|c| format!("#{c:06x}")).to_vec();
    let names = COLOR_NAMES.map(String::from).to_vec();
    let boards = include_str!("../../crates/bearing-server/web/boards.js");
    let form = include_str!("../../crates/bearing-server/web/boardform.js");
    assert!(boards.contains(&list("COLORS", colors)));
    assert!(form.contains(&list("NAMES", names)));
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn column_colour_buttons_have_the_names_of_their_colours() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let (project, column) = (projects[0].id, projects[0].columns[0].id);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.page = Page::Project(project);
        b
    });
    cx.simulate_accessibility_activation();
    board.update(cx, |b, cx| {
        b.open(
            Panel::ColumnMenu(project, column),
            point(px(100.), px(100.)),
            cx,
        )
    });
    let tree = cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    });
    let found = COLOR_NAMES.map(|name| tree.find(&format!("\"{name}\"")).expect(name));
    assert!(found.is_sorted(), "{found:?}");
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

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn dragging_cards_reorders_and_moves_them_with_one_undo() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    let [from, to, spare] = [0, 1, 2].map(|i| projects[0].columns[i].id);
    // Three cards in one column, one in the next and the rest out of the way.
    for (index, item) in items.iter().enumerate() {
        let column = match index {
            0..3 => from,
            3 => to,
            _ => spare,
        };
        db.commit(Change::Assign(item.id, Some((project, Some(column)))))
            .unwrap();
    }
    let (items, projects) = db.read_snapshot(true).unwrap();
    let cards = |col: i64| {
        db.load()
            .unwrap()
            .into_iter()
            .filter(|i| i.column == Some(col))
            .map(|i| i.id)
            .collect::<Vec<_>>()
    };
    let (first, second) = (cards(from), cards(to));
    let [a, b, c] = [first[0], first[1], first[2]];
    let other = second[0];

    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), items, projects, false, w, cx);
        b.page = Page::Project(project);
        b
    });
    cx.simulate_resize(size(px(1180.), px(900.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let bounds = |cx: &mut VisualTestContext, name: String| cx.debug_bounds(name.leak()).unwrap();
    let slot = |id: i64| format!("card-slot-{id}");
    let drag = |cx: &mut VisualTestContext, id: i64, onto: String| {
        draw(cx);
        let source = bounds(cx, slot(id));
        let target = bounds(cx, onto.clone()).center();
        cx.simulate_mouse_down(source.center(), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
        draw(cx);
        // The preview is the card itself, not a title chip.
        let preview = cx.debug_bounds("task-card-drag-preview").unwrap();
        assert_eq!(preview.size.width, source.size.width - px(2.));
        assert!(cx.debug_bounds("task-drag-preview").is_none());
        cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
        draw(cx);
    };

    drag(cx, a, slot(c));
    assert_eq!(cards(from), [b, c, a]);
    drag(cx, a, slot(b));
    assert_eq!(cards(from), [a, b, c]);
    drag(cx, a, format!("column-end-{from}"));
    assert_eq!(cards(from), [b, c, a]);

    drag(cx, c, slot(other));
    assert_eq!(cards(from), [b, a]);
    assert_eq!(cards(to), [c, other]);
    board.update(cx, |b, cx| b.undo_last(cx));
    draw(cx);
    assert_eq!(cards(from), [b, c, a]);
    assert_eq!(cards(to), [other]);

    drag(cx, b, format!("column-end-{to}"));
    assert_eq!(cards(from), [c, a]);
    assert_eq!(cards(to), [other, b]);
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn a_card_held_at_an_edge_scrolls_the_board_and_its_column() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    seed_board_demo(&db, today).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let project = projects[0].id;
    let column = projects[0].columns[0].id;
    // One column too long for the window, on a board too wide for it.
    for item in &items {
        db.commit(Change::Assign(item.id, Some((project, Some(column)))))
            .unwrap();
    }
    let (items, projects) = db.read_snapshot(true).unwrap();
    let first = items[0].id;

    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), items, projects, false, w, cx);
        b.page = Page::Project(project);
        b
    });
    cx.simulate_resize(size(px(640.), px(480.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    // Frames arrive with nothing else happening, as when the pointer rests.
    let run = |cx: &mut VisualTestContext| {
        for _ in 0..200 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.update(|w, cx| w.simulate_next_frame(cx));
            draw(cx);
        }
    };
    let offsets = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let selection = &board.read(cx).selection;
            let list = selection.columns.borrow()[&column].clone();
            (
                selection.scroll.offset().x,
                selection.scroll.max_offset().x,
                list.offset().y,
                list.max_offset().y,
                list.bounds(),
                selection.scroll.bounds(),
            )
        })
    };
    draw(cx);
    let (x, max_x, y, max_y, list, view) = offsets(cx);
    assert_eq!((x, y), (px(0.), px(0.)));
    assert!(max_x > px(0.) && max_y > px(0.));

    let slot = cx
        .debug_bounds(format!("card-slot-{first}").leak())
        .unwrap();
    cx.simulate_mouse_down(slot.center(), MouseButton::Left, Modifiers::default());
    let hold = |cx: &mut VisualTestContext, at: Point<Pixels>| {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        draw(cx);
        run(cx);
    };

    hold(cx, point(list.center().x, list.bottom() - px(4.)));
    let (x, _, y, ..) = offsets(cx);
    assert_eq!((x, y), (px(0.), -max_y));

    hold(cx, point(list.center().x, list.top() + px(4.)));
    assert_eq!(offsets(cx).2, px(0.));

    hold(cx, point(view.right() - px(4.), view.center().y));
    assert_eq!(offsets(cx).0, -max_x);

    hold(cx, point(view.left() + px(4.), view.center().y));
    assert_eq!(offsets(cx).0, px(0.));

    // Away from the edges nothing moves, and nothing does after the drop.
    hold(cx, view.center());
    assert_eq!(offsets(cx).0, px(0.));
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(view.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(view.right() - px(4.), view.center().y),
        None,
        Modifiers::default(),
    );
    draw(cx);
    run(cx);
    assert_eq!(offsets(cx).0, px(0.));
}
