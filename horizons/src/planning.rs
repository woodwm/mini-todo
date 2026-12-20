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

struct Hint(SharedString);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(0x292c36))
            .text_color(rgb(0xffffff))
            .text_xs()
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
        (Horizon::Inbox, _) => "Inbox · Unscheduled".into(),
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

    // Keyboard moves use the same validation and undo entry as a drop.
    pub(super) fn move_in_group(&mut self, id: i64, down: bool, cx: &mut Context<Self>) {
        let task = self.item(id);
        let mut group = self
            .items
            .iter()
            .filter(|item| self.reorder_group(item, task));
        let next = if down != (self.page == Page::Inbox) {
            group.find(|i| i.id == id).and_then(|_| group.next())
        } else {
            group.rev().skip_while(|i| i.id != id).nth(1)
        };
        if let Some(target) = next {
            self.reorder(id, target.id, cx);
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

    pub(super) fn reorder_handle(id: i64, p: Palette) -> Stateful<Div> {
        div()
            .id(("sort", id as u64))
            .debug_selector(|| "reorder-task".into())
            .tooltip(hint("Drag to reorder within this group"))
            .cursor(CursorStyle::OpenHand)
            .flex_shrink_0()
            .w(px(16.))
            .h(px(25.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(p.muted)
            .opacity(0.)
            .group_hover("task-row", |s| s.opacity(1.))
            .child("⠿")
            .on_drag(Reorder(id), |d, _, _, cx| cx.new(|_| d.clone()))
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
