use super::popover::anchor::{AnchorSource, Hang};
use super::*;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Instant,
};

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
thread_local! {
    pub(super) static DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Default)]
pub(super) struct Selection {
    pub page: Option<Page>,
    pub ids: Vec<i64>,
    pub help: bool,
    pub scroll: ScrollHandle,
    /// The task list of each Horizons column.
    pub lanes: [ScrollHandle; 5],
    /// The card list of each board column.
    pub columns: RefCell<HashMap<i64, ScrollHandle>>,
    /// When a drag last scrolled the board, while it is still scrolling.
    pub edge_tick: Rc<Cell<Option<Instant>>>,
    /// The pointer over a board's scroll bar, or holding it.
    pub bar: Rc<kanban::Pointer>,
    pub rows: Option<TaskRows>,
    /// Focus handles of task rows, cards and column buttons.
    pub handles: RefCell<HashMap<(i64, u8), FocusHandle>>,
    /// The focused one's place, to move on from when it leaves.
    pub anchor: Option<focus::Anchor>,
    /// A row control that was focused before being drawn.
    pub revealing: Option<FocusHandle>,
    pub reveal: Rc<Cell<Option<i64>>>,
    /// The task list of a board's List, and the row to scroll to there.
    pub list: ScrollHandle,
    pub show: Rc<Cell<Option<i64>>>,
    /// Tasks the month grid has drawn so far. Only a task's first day keeps
    /// its focus handle, as no two elements may share one.
    pub placed: RefCell<HashSet<i64>>,
}
// Retain identities and layout only. Renderers borrow current tasks by
// position, without keeping notes, editors or stale task copies alive.
pub(super) struct TaskRows {
    pub state: ListState,
    ids: Vec<Option<i64>>,
}

impl TaskRows {
    fn sync(&mut self, ids: Vec<Option<i64>>, reveal: Option<i64>) {
        if self.ids != ids {
            let mut top = self.state.logical_scroll_top();
            let anchor = self.ids.get(top.item_ix).copied().flatten();
            self.state.reset(ids.len());
            // Keep the top task in place across insertion, reorder and undo.
            if top.item_ix != 0 {
                top.item_ix = anchor
                    .and_then(|id| ids.iter().position(|&key| key == Some(id)))
                    .unwrap_or_else(|| top.item_ix.min(ids.len().saturating_sub(1)));
                self.state.scroll_to(top);
            }
            self.ids = ids;
        }
        if let Some(id) = reveal
            && let Some(index) = self.ids.iter().position(|&key| key == Some(id))
        {
            if self.state.bounds_for_item(index).is_some() {
                self.state.scroll_to_reveal_item(index);
            } else {
                self.state.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
        }
    }
}

/// An invisible cover for a row that scrolls it into sight, once.
fn scroll_into(scroll: ScrollHandle, wanted: Rc<Cell<Option<i64>>>) -> impl IntoElement {
    canvas(
        move |bounds, _, _| bounds,
        move |_, bounds, w, _| {
            if wanted.take().is_none() {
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
                // `refresh` does nothing while drawing.
                w.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Selection {
    pub fn marker(&self) -> impl IntoElement + use<> {
        scroll_into(self.scroll.clone(), self.reveal.clone())
    }

    pub fn list_marker(&self) -> impl IntoElement + use<> {
        scroll_into(self.list.clone(), self.show.clone())
    }
}
impl Board {
    // None is a section heading. The list measures variable-height rows
    // as they enter the viewport, plus a small margin for scrolling.
    pub(super) fn task_rows(
        &mut self,
        rows: Vec<Option<usize>>,
        p: Palette,
        cx: &mut Context<Self>,
        heading: impl Fn(&Self, usize, &mut Context<Self>) -> AnyElement + 'static,
    ) -> List {
        let ids = rows
            .iter()
            .map(|row| row.map(|i| self.planner.items()[i].id))
            .collect();
        let cache = self.selection.rows.get_or_insert_with(|| TaskRows {
            state: ListState::new(0, ListAlignment::Top, px(160.)),
            ids: Vec::new(),
        });
        cache.sync(ids, self.selection.reveal.take());
        list(
            cache.state.clone(),
            cx.processor(move |board, index: usize, _, cx| {
                #[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
                DRAWN.set(DRAWN.get() + 1);
                match rows[index] {
                    Some(i) => board
                        .agenda_row(&board.planner.items()[i], p, cx)
                        .w_full()
                        .into_any_element(),
                    None => heading(board, index, cx),
                }
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0()
    }

    pub(super) fn list_ids(&self) -> Vec<i64> {
        let today = today_date();
        match self.page {
            Page::Inbox => self.backlog_ids(),
            Page::Agenda | Page::Completed => self
                .groups(today)
                .into_values()
                .flatten()
                .map(|i| i.id)
                .collect(),
            _ => vec![],
        }
    }
    pub(super) fn task_shortcut(
        &mut self,
        id: i64,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() || self.editors.panel().is_some() {
            return;
        }
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        if mods.alt
            && !mods.control
            && !mods.platform
            && !mods.shift
            && matches!(key, "up" | "down")
        {
            self.move_in_group(id, key == "down", cx);
            cx.stop_propagation();
            return;
        }
        if mods.modified() {
            return;
        }
        let at = point(px(100.), px(90.));
        match key {
            "c" => {
                let Some(project) = self.item(id).project else {
                    return;
                };
                if self.planner.project(project).is_some() {
                    self.open(Panel::MoveCard(project, id), at, cx);
                }
            }
            "m" => self.open(Panel::Menu(id), at, cx),
            "s" => self.open_when(id, at, w, cx),
            "p" => self.write(Change::Priority(id, !self.item(id).priority), cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn list_keys(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy() {
            return false;
        }
        if !matches!(key, "down" | "up" | "enter" | "space" | "p" | "s" | "m") {
            return false;
        }
        let ids = self.list_ids();
        if ids.is_empty() {
            return false;
        }
        let focused = matches!(key, "down" | "up")
            .then(|| self.focused_row(w, cx))
            .flatten()
            .map(|(id, _)| id);
        let current = focused
            .as_ref()
            .or(self.selection.ids.last())
            .and_then(|id| ids.iter().position(|i| i == id));
        if matches!(key, "down" | "up") {
            let last = ids.len() - 1;
            let index = if key == "up" {
                current.map_or(last, |n| n.saturating_sub(1))
            } else {
                current.map_or(0, |n| (n + 1).min(last))
            };
            self.selection.ids = vec![ids[index]];
            self.focus_row(ids[index], focus::TASK, w, cx);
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
            "m" => self.open(Panel::Menu(id), at, cx),
            _ => return false,
        }
        true
    }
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
        if self.busy() {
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
            self.editors.close_panel();
            self.error = Some("The list changed. Select tasks again.".into());
            cx.notify();
            return;
        }
        let changes: Vec<_> = ids.iter().filter_map(|id| change(self.item(*id))).collect();
        if !changes.is_empty() {
            self.write(Change::Batch(changes), cx)
        } else {
            self.editors.close_panel();
            self.selection.ids.clear();
            cx.notify()
        }
    }
    pub(super) fn apply_tags(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::BatchTag(input)) = self.editors.panel() else {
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
            .text_body()
            .text_color(p.accent)
            .child(
                div()
                    .text_color(p.ink)
                    .mr_2()
                    .child(format!("{} selected", self.selection.ids.len())),
            )
            .child(
                self.action("Choose date…", p, cx, move |b, _, cx| {
                    b.open(Panel::BatchSchedule, at, cx)
                })
                .debug_selector(|| "batch-date".into())
                .anchor_source(&self.editors.anchors, "batch-date", Hang::Control),
            )
            .when(
                self.selection.ids.iter().any(|id| !self.item(*id).done),
                |s| {
                    s.child(self.action("Complete", p, cx, |b, _, cx| {
                        b.batch(|i| (!i.done).then_some(Change::Complete(i.id, true)), cx)
                    }))
                },
            )
            .child(
                self.action("Tag…", p, cx, move |b, w, cx| {
                    let field = cx
                        .new(|cx| InputState::new(w, cx).placeholder("Tags, separated by commas"));
                    field.update(cx, |f, cx| f.focus(w, cx));
                    b.open(Panel::BatchTag(field), at, cx)
                })
                .debug_selector(|| "batch-tag".into())
                .anchor_source(&self.editors.anchors, "batch-tag", Hang::Control),
            )
            .child(
                self.action("Delete…", p, cx, move |b, _, cx| {
                    b.open(Panel::BatchDelete, at, cx)
                })
                .debug_selector(|| "batch-delete".into())
                .anchor_source(
                    &self.editors.anchors,
                    "batch-delete",
                    Hang::Control,
                ),
            )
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
    let db = Workspace::open(dir.path(), true, day).unwrap();
    let items = db.load().unwrap();
    let ids: Vec<_> = items
        .iter()
        .filter(|i| i.lane == Horizon::Today && !i.done)
        .map(|i| i.id)
        .collect();
    for i in items.iter().filter(|i| ids.contains(&i.id)) {
        db.commit(Change::Deadline(i.id, Some(day - Duration::days(1))))
            .unwrap();
        db.commit(Change::Edit(
            i.id,
            i.title.clone(),
            Placement::new(Horizon::Today, day - Duration::days(1)),
            Schedule {
                repeat: Repeat::Weekly,
                ..Default::default()
            },
        ))
        .unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win =
        app.add_window(|w, cx| Board::new(db.clone(), db.load().unwrap(), vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.page = Page::Inbox;
        b.list_keys("down", w, cx);
        b.select_row(ids[1], true, w, cx);
        assert_eq!(b.selection.ids, ids[..2]);
        b.batch(|i| Some(Change::Complete(i.id, true)), cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(db.load().unwrap().len(), items.len() + 2);
    win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
    app.run_until_parked();
    let after = db.load().unwrap();
    assert_eq!(after.len(), items.len());
    assert!(
        after
            .iter()
            .filter(|i| ids.contains(&i.id))
            .all(|i| !i.done)
    );
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn virtual_lists_reveal_ranges_and_preserve_the_top_task() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), false, today_date()).unwrap();
    db.seed_context_tasks(250).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b.page = Page::Inbox;
        b.planner.items_mut()[149].title = "A long title with several lines of text. ".repeat(8);
        b
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    cx.simulate_resize(size(px(560.), px(680.)));
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let rows = b.selection.rows.as_ref().unwrap();
            assert_eq!(rows.ids.len(), 251);
            assert!(rows.state.bounds_for_item(0).unwrap().size.height > px(0.));
            assert!(rows.state.bounds_for_item(101).is_none());
            b.selection.ids = vec![151];
            assert!(b.list_keys("down", w, cx));
            assert_eq!(b.selection.ids, [150]);
        })
    });
    draw(cx);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            let rows = b.selection.rows.as_ref().unwrap();
            assert_eq!(rows.state.logical_scroll_top().item_ix, 101);
            assert!(
                rows.state.bounds_for_item(101).unwrap().size.height
                    > rows.state.bounds_for_item(102).unwrap().size.height
            );
            assert!(b.select_row(145, true, w, cx));
            assert_eq!(b.selection.ids, [150, 149, 148, 147, 146, 145]);
            b.planner.items_mut()[249].done = true;
            b.show_completed = false;
            cx.notify();
        })
    });
    cx.simulate_resize(size(px(900.), px(680.)));
    draw(cx);
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            let rows = b.selection.rows.as_ref().unwrap();
            assert_eq!(rows.ids[rows.state.logical_scroll_top().item_ix], Some(150));
            b.page = Page::Completed;
            cx.notify();
        })
    });
    draw(cx);
    cx.update(|_, cx| {
        let rows = board.read(cx).selection.rows.as_ref().unwrap();
        assert_eq!(rows.ids, [None, Some(250)]);
        assert!(rows.state.bounds_for_item(1).is_some());
    });
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn keyboard_task_menu_and_tab_focus_survive_render() {
    let dir = tempfile::tempdir().unwrap();
    let db = Workspace::open(dir.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db, items, projects, true, w, cx);
        b.page = Page::Inbox;
        b
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    draw(cx);
    cx.simulate_keystrokes("down");
    draw(cx);
    let before = cx.update(|_, cx| board.read(cx).list_ids());
    cx.simulate_keystrokes("alt-down");
    cx.run_until_parked();
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).list_ids()[1], before[0]));
    cx.update(|_, cx| board.update(cx, |b, cx| b.undo_last(cx)));
    cx.run_until_parked();
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).list_ids(), before));
    cx.update(|_, cx| assert_eq!(board.read(cx).selection.ids, vec![before[0]]));
    cx.simulate_keystrokes("m");
    draw(cx);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(matches!(b.editors.panel(),Some(Panel::Menu(id)) if b.selection.ids==[*id]));
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.simulate_keystrokes("tab");
    draw(cx);
    cx.update(|w, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel().is_none());
        assert!(!b.focus.is_focused(w));
        assert!(b.focus.contains_focused(w, cx));
    });
}
