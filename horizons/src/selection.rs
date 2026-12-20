use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Selection {
    pub page: Option<Page>,
    pub ids: Vec<i64>,
    pub review: bool,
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
                if self.page == Page::Today && !self.selection.review && self.show_completed {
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
    pub(super) fn list_keys(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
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
        if self.selection.ids.len() > 1 {
            return false;
        }
        let Some(index) = current else { return false };
        let id = ids[index];
        let item = self.item(id);
        let at = point(px(100.), px(90.));
        match key {
            "enter" => self.open(Panel::Inspect(id, None), at, cx),
            "space" => self.write(Change::Complete(id, !item.done), cx),
            "p" => self.write(Change::Priority(id, !item.priority), cx),
            "s" => self.open_when(id, at, w, cx),
            _ => return false,
        }
        true
    }
    pub(super) fn shortcut_help(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        div().bg(p.today).px_4().py_2().text_sm()
          .child(div().flex().items_center().justify_between().child("Keyboard shortcuts").child(self.action("Hide shortcuts",p,cx,|b,_,cx|{b.selection.help=false;cx.notify()})))
          .child("⌘N  New task    ·    ⌘⇧I  Inbox task    ·    ⌘F  Search    ·    ⌘Z  Undo")
          .child(div().text_color(p.muted).child("In task lists, press Esc to leave typing. Use ↑ ↓ to select, Return to open, Space to toggle completion, P for priority and S to open When. ⌘-click titles to select several, or Shift-click for a range."))
    }
}

impl Board {
    pub(super) fn select_row(
        &mut self,
        id: i64,
        range: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let rows = self.list_ids();
        let Some(index) = rows.iter().position(|n| *n == id) else {
            return false;
        };
        if self.busy {
            return true;
        }
        let selected = &mut self.selection.ids;
        if range
            && let Some(start) = selected
                .first()
                .and_then(|anchor| rows.iter().position(|n| n == anchor))
        {
            *selected = rows[start.min(index)..=start.max(index)].to_vec();
            if start > index {
                selected.reverse();
            }
        } else if selected.contains(&id) {
            selected.retain(|n| *n != id);
        } else {
            selected.push(id);
        }
        self.focus.focus(w, cx);
        cx.notify();
        true
    }
    pub(super) fn batch(
        &mut self,
        mut change: impl FnMut(&Item) -> Option<Change>,
        cx: &mut Context<Self>,
    ) {
        let visible: std::collections::HashSet<_> = self.list_ids().into_iter().collect();
        let ids = &self.selection.ids;
        if ids.iter().any(|id| !visible.contains(id)) {
            self.selection.ids.clear();
            self.panel = None;
            self.error = Some("The list changed. Select tasks again.".into());
            cx.notify();
            return;
        }
        let changes: Vec<_> = ids.iter().filter_map(|id| change(self.item(*id))).collect();
        if !changes.is_empty() {
            self.write(Change::Batch(changes), cx)
        } else {
            self.panel = None;
            self.selection.ids.clear();
            cx.notify()
        }
    }
    pub(super) fn apply_tags(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::BatchTag(input)) = &self.panel else {
            return;
        };
        let tags = details::normalize_tags(&input.read(cx).value());
        if tags.is_empty() {
            return;
        }
        self.batch(
            |i| {
                let new = details::normalize_tags(&format!("{}, {}", i.tags, tags));
                (new != i.tags)
                    .then(|| Change::Details(i.id, i.title.clone(), i.notes.clone(), new))
            },
            cx,
        )
    }
    pub(super) fn batch_bar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let at = point(px(100.), px(104.));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .bg(p.today)
            .px_3()
            .py_1()
            .text_sm()
            .text_color(p.accent)
            .child(
                div()
                    .text_color(p.ink)
                    .mr_2()
                    .child(format!("{} selected", self.selection.ids.len())),
            )
            .child(self.action("Choose date…", p, cx, move |b, _, cx| {
                b.open(Panel::BatchSchedule, at, cx)
            }))
            .when(
                self.selection.ids.iter().any(|id| !self.item(*id).done),
                |s| {
                    s.child(self.action("Complete", p, cx, |b, _, cx| {
                        b.batch(|i| (!i.done).then_some(Change::Complete(i.id, true)), cx)
                    }))
                },
            )
            .child(self.action("Tag…", p, cx, move |b, w, cx| {
                let field =
                    cx.new(|cx| InputState::new(w, cx).placeholder("Tags, separated by commas"));
                field.update(cx, |f, cx| f.focus(w, cx));
                b.open(Panel::BatchTag(field), at, cx)
            }))
            .child(self.action("Delete…", p, cx, move |b, _, cx| {
                b.open(Panel::BatchDelete, at, cx)
            }))
            .child(self.action("Clear", p, cx, |b, _, cx| {
                b.selection.ids.clear();
                cx.notify()
            }))
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn range_completion_and_undo_include_generated_occurrences() {
    let dir = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(dir.path(), true, day).unwrap());
    let items = store::load(&db).unwrap();
    let ids: Vec<_> = items
        .iter()
        .filter(|i| i.lane == Horizon::Today && !i.done)
        .map(|i| i.id)
        .collect();
    for i in items.iter().filter(|i| ids.contains(&i.id)) {
        store::commit(
            &db,
            Change::Edit(
                i.id,
                i.title.clone(),
                i.placement(day),
                Schedule {
                    repeat: Repeat::Weekly,
                    ..Default::default()
                },
            ),
        )
        .unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app
        .add_window(|w, cx| Board::new(db.clone(), store::load(&db).unwrap(), vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.page = Page::Today;
        b.list_keys("down", w, cx);
        b.select_row(ids[1], true, w, cx);
        assert_eq!(b.selection.ids, ids[..2]);
        b.batch(|i| Some(Change::Complete(i.id, true)), cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap().len(), items.len() + 2);
    win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
    app.run_until_parked();
    let after = store::load(&db).unwrap();
    assert_eq!(after.len(), items.len());
    assert!(
        after
            .iter()
            .filter(|i| ids.contains(&i.id))
            .all(|i| !i.done)
    );
}
