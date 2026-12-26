use super::*;
pub(super) use crate::application::planning::parse_date;
use crate::application::planning::reordered;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod picker;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod tests;

struct Reorder(i64);

#[derive(Clone, Copy)]
pub(super) struct ReorderDestination {
    bounds: Bounds<Pixels>,
    insert_after: bool,
}

impl ReorderDestination {
    fn preview_position(
        self,
        pointer: Point<Pixels>,
        preview: Size<Pixels>,
        area: Bounds<Pixels>,
    ) -> (Point<Pixels>, Pixels) {
        let gap = px(8.);
        let left = area.left() + gap;
        let top = area.top() + gap;
        let right = area.right() - gap - preview.width;
        let bottom = area.bottom() - gap;
        let y = (pointer.y + px(12.)).clamp(top, bottom - preview.height);
        let to_right = self.bounds.right() + gap;
        let to_left = self.bounds.left() - gap - preview.width;
        if to_right <= right {
            return (point(to_right, y), preview.height);
        }
        if to_left >= left {
            return (point(to_left, y), preview.height);
        }

        let x = (pointer.x + px(10.)).clamp(left, right);
        let mut above = self.bounds.top() - gap;
        let mut below = self.bounds.bottom() + gap;
        if preview.height > above - top && preview.height > bottom - below {
            // With a tall row in a short window, protect the insertion line itself.
            let edge = if self.insert_after {
                self.bounds.bottom()
            } else {
                self.bounds.top()
            };
            above = edge - gap;
            below = edge + gap;
        }
        if bottom - below >= preview.height || bottom - below >= above - top {
            (
                point(x, below),
                preview.height.min((bottom - below).max(px(1.))),
            )
        } else {
            let height = preview.height.min((above - top).max(px(1.)));
            (point(x, above - height), height)
        }
    }
}

pub(super) type RowDragLayout = Rc<RefCell<Option<(Size<Pixels>, TextStyle)>>>;

#[derive(Clone)]
pub(super) struct TaskRowPreview {
    task: i64,
    board: WeakEntity<Board>,
    palette: Palette,
    row_style: Option<(Size<Pixels>, TextStyle)>,
    // A board card is previewed as a card, a list row as a row.
    card: bool,
    // The row under the pointer that would accept a reorder, if any.
    destination: Cell<Option<ReorderDestination>>,
}

impl TaskRowPreview {
    pub(super) fn new(
        task: i64,
        board: WeakEntity<Board>,
        palette: Palette,
        layout: &RowDragLayout,
        card: bool,
    ) -> Self {
        Self {
            task,
            board,
            palette,
            row_style: layout.borrow().clone(),
            card,
            destination: Cell::new(None),
        }
    }

    pub(super) fn view(&self, window: &Window, cx: &App) -> Anchored {
        let pointer = window.mouse_position();
        let mut preview = anchored().position(pointer).offset(point(px(10.), px(12.)));
        if let Some((row, text)) = &self.row_style
            && let Some(board) = self.board.upgrade()
        {
            let board = board.read(cx);
            if let Some(item) = board.planner.item(self.task) {
                let p = self.palette;
                let viewport = view_size(window);
                let preview_size = size(
                    row.width.min((viewport.width - px(16.)).max(px(1.))),
                    row.height.min((viewport.height - px(16.)).max(px(1.))),
                );
                let mut height = (viewport.height - px(16.)).max(px(1.));
                if let Some(destination) = self.destination.take() {
                    let margin = margins(window);
                    let area = Bounds::new(point(margin.left, margin.top), viewport);
                    let (origin, available) =
                        destination.preview_position(pointer, preview_size, area);
                    preview = anchored().position(origin);
                    height = available;
                }
                let card = self.card;
                preview = preview.child(
                    div()
                        .debug_selector(move || {
                            if card {
                                "task-card-drag-preview".into()
                            } else {
                                "task-row-drag-preview".into()
                            }
                        })
                        .w(preview_size.width)
                        .max_h(height)
                        .overflow_hidden()
                        .font(text.font())
                        // Own size: the drag preview copies the row it was lifted from.
                        .text_size(text.font_size)
                        .line_height(text.line_height)
                        .text_color(text.color)
                        .when(card, |s| s.rounded_lg())
                        .when(!card, |s| s.rounded_md().bg(p.wash))
                        .shadow(vec![
                            BoxShadow::new(px(0.), px(0.), p.field_border.into())
                                .spread_radius(px(1.)),
                            BoxShadow::new(px(0.), px(3.), hsla(0., 0., 0., 0.15))
                                .blur_radius(px(8.)),
                        ])
                        .child(if card {
                            board.drag_preview_card(item, p).into_any_element()
                        } else {
                            board.drag_preview_row(item, p).into_any_element()
                        }),
                );
            }
        }
        preview
    }
}

pub(super) struct ReorderPreview {
    row: TaskRowPreview,
}

impl Render for ReorderPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.row.view(window, cx)
    }
}

struct Hint(SharedString);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .text_detail()
            .max_w(px(320.))
            .rounded_md()
            .px_2()
            .py_1()
            .child(self.0.clone())
    }
}
pub(super) fn hint(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Hint(text.clone())).into()
}

pub(super) fn day_label(date: NaiveDate, today: NaiveDate) -> String {
    date.format(if date.year() == today.year() {
        "%a %-d %b"
    } else {
        "%a %-d %b %Y"
    })
    .to_string()
}

pub(super) fn month_label(date: NaiveDate, today: NaiveDate) -> String {
    date.format(if date.year() == today.year() {
        "%b"
    } else {
        "%b %Y"
    })
    .to_string()
}

fn range_at(start: NaiveDate, end: NaiveDate, today: NaiveDate) -> String {
    let cross_year = start.year() != end.year();
    let same_month = !cross_year && start.month() == end.month();
    let first = if cross_year {
        "%-d %b %Y"
    } else if same_month {
        "%-d"
    } else {
        "%-d %b"
    };
    let last = if cross_year || end.year() != today.year() {
        "%-d %b %Y"
    } else {
        "%-d %b"
    };
    let dash = if same_month { "–" } else { " – " };
    format!("{}{dash}{}", start.format(first), end.format(last))
}

pub(super) fn range_label(start: NaiveDate, end: NaiveDate) -> String {
    range_at(start, end, today_date())
}

pub(super) fn item_when(item: &Item, today: NaiveDate) -> String {
    match item.day_range() {
        Some((start, end)) if start != end => range_at(start, end, today),
        _ => when_label(item.lane, item.period, today),
    }
}

pub(super) fn when_label(lane: Horizon, date: Option<NaiveDate>, today: NaiveDate) -> String {
    match (lane, date) {
        (Horizon::Inbox, _) => "No date".into(),
        (Horizon::Lifetime, _) => "Lifetime · Anytime".into(),
        (_, None) => "Choose a date".into(),
        (Horizon::Today, Some(d)) => day_label(d, today),
        (Horizon::Week, Some(d)) => {
            let monday = lane.start(d).unwrap();
            range_at(monday, monday + Duration::days(6), today)
        }
        (Horizon::Month, Some(d)) => month_label(d, today),
        (Horizon::Year, Some(d)) => d.year().to_string(),
    }
}

#[::core::prelude::v1::test]
fn period_formats() {
    let date = |s: &str| s.parse::<NaiveDate>().unwrap();
    let today = date("2026-12-20");
    assert_eq!(day_label(today, today), "Sun 20 Dec");
    assert_eq!(month_label(date("2027-01-01"), today), "Jan 2027");
    for (a, b, label) in [
        ("2026-12-14", "2026-12-20", "14–20 Dec"),
        ("2025-12-14", "2025-12-20", "14–20 Dec 2025"),
        ("2026-11-30", "2026-12-06", "30 Nov – 6 Dec"),
        ("2026-12-28", "2027-01-03", "28 Dec 2026 – 3 Jan 2027"),
    ] {
        assert_eq!(range_at(date(a), date(b), today), label);
    }
    assert_eq!(
        when_label(Horizon::Week, Some(date("2027-01-01")), today),
        "28 Dec 2026 – 3 Jan 2027"
    );
}

impl Board {
    pub(super) fn reorder_group(&self, i: &Item, target: &Item) -> bool {
        if i.done || target.done {
            return false;
        }
        match self.page {
            Page::Project(id) => {
                i.project == Some(id) && target.project == Some(id) && i.column == target.column
            }
            Page::Agenda => agenda::next_date(i) == agenda::next_date(target),
            Page::Inbox => {
                let today = today_date();
                [i, target].iter().all(|item| {
                    item.lane == Horizon::Inbox && item.in_backlog(today) && !item.overdue(today)
                })
            }
            // Horizons lists timed tasks by the clock, so only the others move.
            Page::Horizons => {
                i.lane == target.lane
                    && i.period == target.period
                    && i.schedule.block.is_none()
                    && target.schedule.block.is_none()
            }
            _ => i.lane == target.lane && i.period == target.period,
        }
    }

    // Keyboard moves use the same validation and undo entry as a drop.
    pub(super) fn move_in_group(&mut self, id: i64, down: bool, cx: &mut Context<Self>) {
        let task = self.item(id);
        let mut group = self
            .planner
            .items()
            .iter()
            .filter(|item| self.reorder_group(item, task));
        let next = if down != (self.page == Page::Inbox) {
            group.find(|i| i.id == id).and_then(|_| group.next())
        } else {
            group.rev().skip_while(|i| i.id != id).nth(1)
        };
        if let Some(target) = next {
            self.reorder(id, target.id, cx);
        } else if !self.busy() && self.reorder_group(task, task) {
            // A card can have completed ones beyond it, which do not change places.
            let (at, of) = self.place_in_group(id).unwrap_or((1, 1));
            self.announce(
                match (down, at == if down { of } else { 1 }) {
                    (true, true) => "Already last",
                    (false, true) => "Already first",
                    (true, false) => "Can’t move down from here",
                    (false, false) => "Can’t move up from here",
                },
                cx,
            );
        }
    }

    fn reorder(&mut self, from: i64, to: i64, cx: &mut Context<Self>) {
        if from == to || self.busy() {
            return;
        }
        let target = self.item(to);
        let ids = self
            .planner
            .items()
            .iter()
            .filter(|i| self.reorder_group(i, target))
            .map(|i| i.id)
            .collect();
        let Some(ids) = reordered(ids, from, to) else {
            self.error = Some(
                match self.page {
                    Page::Agenda => "Reorder within a date. Use When to change dates.",
                    Page::Project(_) => "Reorder within the same column.",
                    _ => "Reorder open tasks within the same period.",
                }
                .into(),
            );
            cx.notify();
            return;
        };
        self.announcer.moving = Some(from);
        self.write(Change::Order(ids), cx);
    }

    pub(super) fn reorder_grip(p: Palette) -> Div {
        div()
            .absolute()
            .left_0()
            .top_1()
            .w(px(16.))
            .h(px(25.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.muted)
            .child("⠿")
    }

    pub(super) fn measure_drag_row(
        id: i64,
        layout: &RowDragLayout,
        sortable: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let layout = layout.clone();
        let board = cx.weak_entity();
        canvas(
            move |bounds, window, cx| {
                *layout.borrow_mut() = Some((bounds.size, window.text_style()));
                let pointer = window.mouse_position();
                if sortable
                    && cx.has_active_drag()
                    && bounds.contains(&pointer)
                    && window.content_mask().bounds.contains(&pointer)
                    && let Some(board) = board.upgrade()
                {
                    board.read(cx).record_reorder_destination(id, bounds, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn reorder_row(
        &self,
        row: Div,
        id: i64,
        p: Palette,
        layout: &RowDragLayout,
        cx: &Context<Self>,
    ) -> Div {
        let layout = layout.clone();
        let board = cx.weak_entity();
        self.sort_target(row, id, p, cx).child(
            Self::reorder_grip(p)
                .id(("sort", id as u64))
                .debug_selector(|| "reorder-task".into())
                .tooltip(hint("Drag to reorder within this group"))
                .cursor(CursorStyle::OpenHand)
                .opacity(0.)
                .group_hover("task-row", |s| s.opacity(1.))
                .on_drag(Reorder(id), move |drag, _, _, cx| {
                    let preview = cx.new(|_| ReorderPreview {
                        row: TaskRowPreview::new(drag.0, board.clone(), p, &layout, false),
                    });
                    let _ = board.update(cx, |b, _| {
                        b.reorder_drag = Some(preview.downgrade());
                    });
                    preview
                }),
        )
    }

    fn record_reorder_destination(&self, id: i64, bounds: Bounds<Pixels>, cx: &App) {
        let record = |row: &TaskRowPreview| {
            if let Some(insert_after) = self.reorder_insertion(row.task, id) {
                row.destination.set(Some(ReorderDestination {
                    bounds,
                    insert_after,
                }));
            }
        };
        // Both the handle and the row itself can carry the task.
        if let Some(preview) = self.reorder_drag.as_ref().and_then(WeakEntity::upgrade) {
            record(&preview.read(cx).row);
        }
        if let Some(drag) = self.task_drag.as_ref().and_then(WeakEntity::upgrade)
            && let Some(row) = drag.read(cx).row_preview()
        {
            record(row);
        }
    }

    fn reorder_insertion(&self, source: i64, target: i64) -> Option<bool> {
        if source == target || self.busy() {
            return None;
        }
        let (from, source) = self
            .planner
            .items()
            .iter()
            .enumerate()
            .find(|(_, item)| item.id == source)?;
        let (to, target) = self
            .planner
            .items()
            .iter()
            .enumerate()
            .find(|(_, item)| item.id == target)?;
        self.reorder_group(source, target)
            .then_some((from < to) != (self.page == Page::Inbox))
    }

    fn sort_target(&self, el: Div, id: i64, p: Palette, cx: &Context<Self>) -> Div {
        let board = cx.weak_entity();
        let marked = move |s: StyleRefinement, insert_after: bool| {
            let s = s.bg(p.accent.opacity(0.08)).border_color(p.accent);
            if insert_after {
                s.border_b_2()
            } else {
                s.border_t_2()
            }
        };
        // Accept the row itself only where it reorders, so that any other drop
        // still reaches the column underneath and moves the task there.
        let body = self
            .dragged_task(cx)
            .and_then(|from| self.reorder_insertion(from, id));
        el.debug_selector(move || format!("reorder-row-{id}"))
            .drag_over::<Reorder>(move |s, d, _, cx| {
                match board
                    .upgrade()
                    .and_then(|b| b.read(cx).reorder_insertion(d.0, id))
                {
                    Some(insert_after) => marked(s, insert_after),
                    None => s,
                }
            })
            .on_drop(cx.listener(move |b, d: &Reorder, _, cx| b.reorder(d.0, id, cx)))
            .when_some(body, |el, insert_after| {
                el.drag_over::<calendar::Dragged>(move |s, _, _, _| marked(s, insert_after))
                    .on_drop(
                        cx.listener(move |b, d: &calendar::Dragged, _, cx| b.reorder(d.0, id, cx)),
                    )
            })
    }
}
