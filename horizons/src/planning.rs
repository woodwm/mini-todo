use super::*;
pub(super) use crate::application::planning::parse_date;
use crate::application::planning::reordered;

#[path = "planning/picker.rs"]
mod picker;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[path = "planning/tests.rs"]
mod tests;

#[derive(Clone)]
pub(super) struct Reorder(pub i64);
impl Render for Reorder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .rounded_md()
            .p_2()
            .child("Move here")
    }
}

struct Hint(&'static str);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .text_xs()
            .rounded_md()
            .px_2()
            .py_1()
            .child(self.0)
    }
}
pub(super) fn hint(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| Hint(text)).into()
}

pub(super) fn range_label(start: NaiveDate, end: NaiveDate) -> String {
    let first = if start.year() != end.year() {
        "%-d %b %Y"
    } else if start.month() != end.month() {
        "%-d %b"
    } else {
        "%-d"
    };
    format!("{}–{}", start.format(first), end.format("%-d %b %Y"))
}

pub(super) fn item_when(item: &Item, today: NaiveDate) -> String {
    match item.day_range() {
        Some((start, end)) if start != end => range_label(start, end),
        _ => when_label(item.lane, item.period, today),
    }
}

pub(super) fn when_label(lane: Horizon, date: Option<NaiveDate>, today: NaiveDate) -> String {
    match lane {
        Horizon::Inbox => "Inbox · Unscheduled".into(),
        Horizon::Lifetime => "Lifetime · Anytime".into(),
        lane => match date {
            None => "Choose a date".into(),
            Some(d) => match lane {
                Horizon::Today if d == today => format!("Today, {}", d.format("%-d %b")),
                Horizon::Today if d == today + Duration::days(1) => {
                    format!("Tomorrow, {}", d.format("%-d %b"))
                }
                Horizon::Today => d.format("%a, %-d %b %Y").to_string(),
                Horizon::Week => lane
                    .start(d)
                    .unwrap()
                    .format("Week of %-d %b %Y")
                    .to_string(),
                _ => lane.subtitle(d),
            },
        },
    }
}

impl Board {
    fn reorder_group(&self, i: &Item, target: &Item) -> bool {
        if i.done || target.done {
            return false;
        }
        match self.page {
            Page::Project(id) => {
                i.project == Some(id) && target.project == Some(id) && i.column == target.column
            }
            Page::Today | Page::Agenda => agenda::same_group(i, target, self.page),
            _ => i.lane == target.lane && i.period == target.period,
        }
    }

    fn reorder(&mut self, from: i64, to: i64, cx: &mut Context<Self>) {
        if from == to || self.busy() {
            return;
        }
        let target = self.item(to);
        let ids = self
            .items
            .iter()
            .filter(|i| self.reorder_group(i, target))
            .map(|i| i.id)
            .collect();
        let Some(ids) = reordered(ids, from, to) else {
            self.error = Some(
                match self.page {
                    Page::Today => "Reorder within the same section and start time.",
                    Page::Agenda => "Reorder within a date. Use When to change dates.",
                    Page::Project(_) => "Reorder within the same column.",
                    _ => "Reorder open tasks within the same period.",
                }
                .into(),
            );
            cx.notify();
            return;
        };
        self.write(Change::Order(ids), cx);
    }

    pub(super) fn row_tools(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let flag = item.priority;
        // Keep narrow horizons aligned. Their star doubles as the drag handle.
        if self.page == Page::Horizons {
            return div().flex_shrink_0().child(
                div()
                    .id(("compact-priority", id as u64))
                    .tooltip(hint("Click to toggle priority · Drag to reorder"))
                    .cursor(CursorStyle::OpenHand)
                    .w(px(16.))
                    .h(px(25.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if flag { p.accent } else { p.muted })
                    .hover(move |s| s.text_color(p.accent))
                    .child(
                        icon(
                            if flag { "star-fill" } else { "star" },
                            if flag { p.accent } else { p.muted },
                        )
                        .size(px(14.)),
                    )
                    .on_drag(Reorder(id), |d, _, _, cx| cx.new(|_| d.clone()))
                    .on_click(
                        cx.listener(move |b, _, _, cx| b.write(Change::Priority(id, !flag), cx)),
                    ),
            );
        }
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(!self.selection.review, |s| {
                s.child(
                    div()
                        .id(("sort", id as u64))
                        .tooltip(hint("Drag to reorder within this group"))
                        .cursor(CursorStyle::OpenHand)
                        .text_color(p.muted)
                        .px_1()
                        .py_1()
                        .child("⠿")
                        .on_drag(Reorder(id), |d, _, _, cx| cx.new(|_| d.clone())),
                )
            })
            .child(
                div()
                    .id(("priority", id as u64))
                    .tooltip(hint(if flag {
                        "Remove priority"
                    } else {
                        "Mark as priority"
                    }))
                    .cursor_pointer()
                    .px_1()
                    .py_1()
                    .rounded_sm()
                    .text_color(if flag { p.accent } else { p.muted })
                    .hover(move |s| s.bg(p.line))
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .child(
                        icon(
                            if flag { "star-fill" } else { "star" },
                            if flag { p.accent } else { p.muted },
                        )
                        .size(px(14.)),
                    )
                    .on_click(
                        cx.listener(move |b, _, _, cx| b.write(Change::Priority(id, !flag), cx)),
                    ),
            )
    }
    pub(super) fn sort_target(
        &self,
        el: Stateful<Div>,
        id: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let board = cx.weak_entity();
        el.drag_over::<Reorder>(move |s, d, _, cx| {
            let Some(entity) = board.upgrade() else {
                return s;
            };
            let board = entity.read(cx);
            if d.0 == id || board.busy() {
                return s;
            }
            let Some((from, source)) = board.items.iter().enumerate().find(|(_, i)| i.id == d.0)
            else {
                return s;
            };
            let Some((to, target)) = board.items.iter().enumerate().find(|(_, i)| i.id == id)
            else {
                return s;
            };
            if !board.reorder_group(source, target) {
                return s;
            }
            let s = s.bg(p.wash).border_color(p.accent);
            if (from < to) != (board.page == Page::Inbox) {
                s.border_b_1()
            } else {
                s.border_t_1()
            }
        })
        .on_drop(cx.listener(move |b, d: &Reorder, _, cx| b.reorder(d.0, id, cx)))
    }
}
