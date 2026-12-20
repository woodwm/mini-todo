use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Selection {
    pub page: Option<Page>,
    pub ids: Vec<i64>,
    pub help: bool,
    pub scroll: ScrollHandle,
    pub reveal: Rc<Cell<Option<i64>>>,
}
impl Selection {
    pub fn marker(&self) -> impl IntoElement + use<> {
        let scroll = self.scroll.clone();
        let reveal = self.reveal.clone();
        canvas(
            move |bounds, _, _| bounds,
            move |_, bounds, w, _| {
                if reveal.take().is_none() {
                    return;
                }
                let view = scroll.bounds();
                let dy = if bounds.top() < view.top() {
                    view.top() - bounds.top()
                } else {
                    (view.bottom() - bounds.bottom()).min(px(0.))
                };
                if dy != px(0.) {
                    let mut offset = scroll.offset();
                    offset.y += dy;
                    scroll.set_offset(offset);
                    w.refresh();
                }
            },
        )
        .absolute()
        .inset_0()
    }
}
impl Board {
    fn list_ids(&self) -> Vec<i64> {
        let today = today_date();
        match self.page {
            Page::Inbox => {
                let mut rows: Vec<_> = self
                    .items
                    .iter()
                    .rev()
                    .filter(|i| i.lane == Horizon::Inbox && (!i.done || self.show_completed))
                    .collect();
                rows.sort_by_key(|i| i.done);
                rows.into_iter().map(|i| i.id).collect()
            }
            Page::Upcoming | Page::Today | Page::Completed => {
                let mut ids: Vec<_> = self
                    .groups(today)
                    .into_values()
                    .flatten()
                    .map(|i| i.id)
                    .collect();
                if self.page == Page::Today && self.show_completed {
                    ids.extend(
                        self.items
                            .iter()
                            .filter(|i| i.done && agenda::counts_today(i, today))
                            .map(|i| i.id),
                    );
                }
                ids
            }
            _ => vec![],
        }
    }
    pub(super) fn list_keys(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        if key == "?" {
            self.selection.help = !self.selection.help;
            cx.notify();
            return true;
        }
        if !matches!(key, "down" | "up" | "enter" | "space" | "p" | "s") {
            return false;
        }
        let ids = self.list_ids();
        if ids.is_empty() {
            return false;
        }
        let current = self
            .selection
            .ids
            .last()
            .and_then(|id| ids.iter().position(|i| i == id));
        if matches!(key, "down" | "up") {
            let last = ids.len() - 1;
            let index = if key == "up" {
                current.map_or(last, |n| n.saturating_sub(1))
            } else {
                current.map_or(0, |n| (n + 1).min(last))
            };
            self.selection.ids = vec![ids[index]];
            self.selection.reveal.set(Some(ids[index]));
            cx.notify();
            return true;
        }
        let Some(index) = current else { return false };
        let id = ids[index];
        let item = self.item(id);
        let at = point(px(100.), px(90.));
        match key {
            "enter" => self.open(Panel::Inspect(id, None), at, cx),
            "space" => self.write(Change::Complete(id, !item.done), cx),
            "p" => self.write(Change::Priority(id, !item.priority), cx),
            "s" => self.open(Panel::Schedule(id), at, cx),
            _ => return false,
        }
        true
    }
    pub(super) fn shortcut_help(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div().bg(p.today).px_4().py_2().text_sm()
          .child(div().flex().items_center().justify_between().child("Keyboard shortcuts").child(self.action("Hide shortcuts",p,cx,|b,_,cx|{b.selection.help=false;cx.notify()})))
          .child("⌘N  New task    ·    ⌘⇧I  Inbox task    ·    ⌘F  Search    ·    ⌘Z  Undo")
          .child(div().text_color(p.muted).child("In task lists, press Esc to leave typing. Use ↑ ↓ to select, Return to open, Space to toggle completion, P for priority and S to schedule."))
    }
}
