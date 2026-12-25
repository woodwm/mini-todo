//! Where keyboard focus goes: into a panel when it opens, back when it closes,
//! and on to the next task when the focused one leaves its list.

use super::*;
use std::{
    cell::OnceCell,
    mem::{Discriminant, discriminant},
};

/// Controls that keep their own focus handle. The first ones belong to a task.
pub(super) const TASK: u8 = 0;
pub(super) const TICK: u8 = 1;
pub(super) const WHEN: u8 = 2;
pub(super) const TODAY: u8 = 3;
pub(super) const TOMORROW: u8 = 4;
/// A column's options button, which belongs to the column.
pub(super) const OPTIONS: u8 = 5;
/// The Add button of a column or lane, where focus goes when it is emptied.
pub(super) const ADD: u8 = 6;

/// The key of the Add button of a page, which has no column or lane.
pub(super) const PAGE: i64 = -1;

/// Where a focused control was last drawn.
#[derive(Clone, Copy)]
pub(super) struct Anchor {
    id: i64,
    control: u8,
    /// The column, lane or group around it, that group's place on the page,
    /// and the control's place in the group.
    group: i64,
    order: usize,
    at: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Help,
    Panel(Discriminant<Panel>, i64),
}

struct Layer {
    key: Key,
    /// The control that opened it. `None` is the board itself.
    back: Option<WeakFocusHandle>,
}

#[derive(Default)]
pub(super) struct Layers {
    popover: OnceCell<FocusHandle>,
    details: OnceCell<FocusHandle>,
    help: OnceCell<FocusHandle>,
    new_task: OnceCell<FocusHandle>,
    history_cancel: OnceCell<FocusHandle>,
    shown: Option<Key>,
    /// The open panel, over the docked details it was opened from.
    stack: Vec<Layer>,
    /// What had focus when last drawn, unless it was the board itself.
    last: Option<WeakFocusHandle>,
}

impl Layers {
    pub(super) fn popover(&self, cx: &App) -> FocusHandle {
        self.popover.get_or_init(|| cx.focus_handle()).clone()
    }

    pub(super) fn details(&self, cx: &App) -> FocusHandle {
        self.details.get_or_init(|| cx.focus_handle()).clone()
    }

    pub(super) fn help(&self, cx: &App) -> FocusHandle {
        self.help.get_or_init(|| cx.focus_handle()).clone()
    }

    pub(super) fn new_task(&self, cx: &App) -> FocusHandle {
        let new = || cx.focus_handle().tab_stop(true);
        self.new_task.get_or_init(new).clone()
    }

    pub(super) fn history_cancel(&self, cx: &App) -> FocusHandle {
        let new = || cx.focus_handle().tab_stop(true);
        self.history_cancel.get_or_init(new).clone()
    }
}

impl Board {
    fn layer_key(&self) -> Option<Key> {
        let Some(panel) = &self.editors.panel else {
            return self.selection.help.then_some(Key::Help);
        };
        let id = match *panel {
            Panel::When(id, _)
            | Panel::Menu(id)
            | Panel::BoardMenu(id)
            | Panel::ConfirmDelete(id)
            | Panel::ConfirmBoard(id)
            | Panel::ConfirmMove(id, _)
            | Panel::MoveCard(_, id)
            | Panel::ColumnMenu(_, id)
            | Panel::RemoveColumn(_, id)
            | Panel::Inspect(id, _)
            | Panel::InspectMenu(id, _) => id,
            _ => 0,
        };
        Some(Key::Panel(discriminant(panel), id))
    }

    /// The focus handle around the open panel or shortcut help.
    pub(super) fn layer_frame(&self, cx: &App) -> Option<FocusHandle> {
        match &self.editors.panel {
            Some(Panel::Inspect(..)) => Some(self.editors.focus.details(cx)),
            Some(_) => Some(self.editors.focus.popover(cx)),
            None => self.selection.help.then(|| self.editors.focus.help(cx)),
        }
    }

    pub(super) fn list_page(&self) -> bool {
        matches!(self.page, Page::Inbox | Page::Agenda | Page::Completed)
    }

    pub(super) fn row_handle(&self, id: i64, control: u8, cx: &App) -> FocusHandle {
        self.selection
            .handles
            .borrow_mut()
            .entry((id, control))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// The task or column that a focused control belongs to.
    fn row_of(&self, handle: &FocusHandle) -> Option<(i64, u8)> {
        let handles = self.selection.handles.borrow();
        let found = handles.iter().find(|(_, h)| *h == handle);
        found.map(|(k, _)| *k).filter(|k| k.1 != ADD)
    }

    /// What can hold focus on this page, in the order drawn: tasks by column,
    /// lane or group, or for a column's button the columns. Each group has a key.
    fn focus_groups(&self, control: u8, w: &Window) -> Vec<(i64, Vec<i64>)> {
        // A calendar page is one group, keyed by what it shows, so that
        // going to another date takes no focus along.
        let key = |date: Option<NaiveDate>| date.map_or(0, |d| i64::from(d.num_days_from_ce()));
        let start = |unit: Horizon| key(unit.start(self.selected));
        match self.page {
            _ if self.list_page() => vec![(0, self.list_ids())],
            Page::Horizons => Horizon::BOARD
                .into_iter()
                .map(|lane| {
                    let ids = self.lane_items(lane).iter().map(|i| i.id).collect();
                    (lane as i64, ids)
                })
                .collect(),
            Page::Project(board) if control == OPTIONS => {
                let columns = &self.project(board).columns;
                vec![(0, columns.iter().map(|c| c.id).collect())]
            }
            Page::Project(board) if self.lists.contains(&board) => self.list_view_groups(board),
            Page::Project(board) => self.card_groups(board),
            Page::Day => vec![(key(Some(self.selected)), self.day_ids(w))],
            Page::Week => vec![(start(Horizon::Week), self.planner_ids(w))],
            Page::Month => vec![(start(Horizon::Month), self.planner_ids(w))],
            Page::Year => vec![(start(Horizon::Year), self.planner.year_ids(self.selected))],
            Page::CalendarGrid => {
                // A narrow window lists one day's tasks under the month.
                let shown = if self.compact_calendar(w) {
                    key(Some(self.selected))
                } else {
                    start(Horizon::Month)
                };
                vec![(shown, self.grid_ids(w))]
            }
            _ => vec![],
        }
    }

    fn calendar_view(&self) -> bool {
        matches!(self.page, Page::Day | Page::CalendarGrid) || self.page.is_planner()
    }

    /// Whether what had focus is still where it was.
    fn in_place(&self, (id, control): (i64, u8), w: &Window) -> bool {
        let at = self.selection.anchor.filter(|a| a.id == id);
        self.focus_groups(control, w)
            .iter()
            .any(|(key, ids)| at.is_none_or(|a| a.group == *key) && ids.contains(&id))
    }

    /// The control to use when a column or lane has no task left.
    fn group_fallback(&self, group: i64, cx: &App) -> FocusHandle {
        match self.page {
            Page::Horizons => self.row_handle(group, ADD, cx),
            Page::Project(board) if !self.lists.contains(&board) => {
                let columns = &self.project(board).columns;
                match columns.iter().find(|c| c.id == group) {
                    Some(column) if column.collapsed => self.row_handle(group, OPTIONS, cx),
                    Some(_) => self.row_handle(group, ADD, cx),
                    None => self.editors.focus.new_task(cx),
                }
            }
            // A board's List, once all its groups are empty.
            Page::Project(_) => self.row_handle(PAGE, ADD, cx),
            // The page's own Add button.
            _ if self.calendar_view() => self.row_handle(PAGE, ADD, cx),
            _ => self.editors.focus.new_task(cx),
        }
    }

    pub(super) fn focused_row(&self, w: &Window, cx: &App) -> Option<(i64, u8)> {
        w.focused(cx).and_then(|h| self.row_of(&h))
    }

    /// Focuses a row's control, scrolling to it if it is out of sight.
    pub(super) fn focus_row(
        &mut self,
        id: i64,
        control: u8,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = self.row_handle(id, control, cx);
        handle.focus(w, cx);
        // It may not have been drawn yet.
        self.selection.revealing = Some(handle);
        self.selection.reveal.set(Some(id));
        // The mouse does not scroll boards or Horizons this way.
        if w.last_input_was_keyboard() {
            self.show_row(id, control, w, cx);
        }
    }

    /// Scrolls a board or Horizons to a row or column button. Backlog, Agenda
    /// and Completed need only `selection.reveal`.
    fn show_row(&mut self, id: i64, control: u8, w: &mut Window, cx: &mut Context<Self>) {
        let groups = self.focus_groups(control, w);
        let found = groups.iter().enumerate().find_map(|(order, (key, ids))| {
            Some((order, *key, ids.iter().position(|i| *i == id)?))
        });
        let Some((order, key, at)) = found else {
            return;
        };
        match self.page {
            Page::Horizons => {
                let lane = Horizon::BOARD[order];
                self.lanes.scroll.scroll_to_item(order);
                // The link to earlier tasks sits above the rows.
                let above = usize::from(self.earlier_waiting(lane) > 0);
                self.selection.lanes[lane as usize].scroll_to_item(above + at);
            }
            // The row's own marker scrolls, being nested in its group.
            Page::Project(board) if self.lists.contains(&board) => {
                self.selection.show.set(Some(id))
            }
            Page::Project(_) if control == OPTIONS => self.selection.scroll.scroll_to_item(at),
            Page::Project(_) => {
                self.selection.scroll.scroll_to_item(order);
                let mut columns = self.selection.columns.borrow_mut();
                columns.entry(key).or_default().scroll_to_item(at);
            }
            _ => return,
        }
        // The scroll bar and lane underline were drawn from the old offset.
        cx.defer_in(w, |_, _, cx| cx.notify());
    }

    /// Called before each draw.
    pub(super) fn sync_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let now = self.layer_key();
        let shown = std::mem::replace(&mut self.editors.focus.shown, now);
        if now != shown {
            self.change_layer(now, w, cx);
        }
        if now.is_none() {
            self.keep_row(w, cx);
        }
        self.editors.focus.last = w
            .focused(cx)
            .filter(|h| *h != self.focus)
            .map(|h| h.downgrade());
    }

    /// Takes focus off the board root, or off a control that is no longer drawn.
    pub(super) fn recover_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let revealing = self.selection.revealing.take();
        if self.focus.contains_focused(w, cx)
            || self.capture.read(cx).focus_handle(cx).is_focused(w)
        {
            return;
        }
        let focused = w.focused(cx);
        if focused.is_some() && focused == revealing {
            return;
        }
        let last = self.editors.focus.last.as_ref().and_then(|h| h.upgrade());
        if focused.is_some() && focused == last && w.last_input_was_keyboard() {
            self.editors.focus.new_task(cx).focus(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
    }

    fn change_layer(&mut self, now: Option<Key>, w: &mut Window, cx: &mut Context<Self>) {
        let lost = self.focus_lost(w, cx);
        let docked = self.editors.inspector.is_some();
        let back = self.editors.focus.last.clone();
        let stack = &mut self.editors.focus.stack;
        let Some(key) = now else {
            let first = stack.drain(..).next();
            if let Some(layer) = first
                && lost
            {
                self.restore_focus(layer.back, w, cx);
            }
            return;
        };
        if let Some(at) = stack.iter().position(|l| l.key == key) {
            // A panel over the docked details closed.
            let closed = stack.drain(at + 1..).next();
            if let Some(layer) = closed
                && lost
            {
                self.restore_focus(layer.back, w, cx);
            }
        } else if stack.is_empty() || docked && stack.len() == 1 {
            stack.push(Layer { key, back });
        } else if let Some(top) = stack.last_mut() {
            // One panel led to another, so keep where the first came from.
            top.key = key;
        }
        cx.defer_in(w, move |b, w, cx| b.enter_layer(key, w, cx));
    }

    /// Whether focus is nowhere useful now that a panel has changed.
    fn focus_lost(&self, w: &Window, cx: &App) -> bool {
        if self.capture.read(cx).focus_handle(cx).is_focused(w) {
            return false;
        }
        let focus = &self.editors.focus;
        self.focus.is_focused(w)
            || !self.focus.contains_focused(w, cx)
            || [focus.popover(cx), focus.help(cx)]
                .iter()
                .any(|frame| frame.contains_focused(w, cx))
            || !matches!(self.editors.panel, Some(Panel::Inspect(..)))
                && focus.details(cx).contains_focused(w, cx)
    }

    fn restore_focus(
        &mut self,
        back: Option<WeakFocusHandle>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(back) = back else {
            match self.selection.ids.as_slice() {
                &[id] if self.list_page() && self.list_ids().contains(&id) => {
                    self.focus_row(id, TASK, w, cx)
                }
                _ => self.focus.focus(w, cx),
            }
            return;
        };
        let handle = back.upgrade();
        match handle.as_ref().and_then(|h| self.row_of(h)) {
            Some(row) if self.in_place(row, w) => self.focus_row(row.0, row.1, w, cx),
            // `keep_row` goes on to the next one.
            Some((id, _)) if self.selection.anchor.is_some_and(|a| a.id == id) => {
                self.focus.focus(w, cx)
            }
            _ => match handle {
                Some(handle) => self.return_to(handle, w, cx),
                None => self.editors.focus.new_task(cx).focus(w, cx),
            },
        }
    }

    /// Focuses the opener, or the New task button if the opener is not drawn again.
    fn return_to(&mut self, handle: FocusHandle, w: &mut Window, cx: &mut Context<Self>) {
        handle.focus(w, cx);
        self.selection.revealing = Some(handle.clone());
        cx.defer_in(w, move |b, w, cx| {
            if handle.is_focused(w) && !b.focus.contains_focused(w, cx) {
                b.editors.focus.new_task(cx).focus(w, cx);
            }
        });
    }

    /// Remembers the focused task, and moves on when it leaves its place.
    fn keep_row(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let focused = w.focused(cx);
        let row = focused.as_ref().and_then(|h| self.row_of(h));
        let on_board = focused.is_none_or(|h| h == self.focus);
        let anchor = self.selection.anchor.take();
        let (id, control) = match (row, anchor) {
            (Some(row), _) => row,
            (None, Some(a)) if on_board => (a.id, a.control),
            _ => return,
        };
        let groups = self.focus_groups(control, w);
        let was = anchor.filter(|a| (a.id, a.control) == (id, control));
        let found = groups
            .iter()
            .enumerate()
            .filter(|(_, (key, _))| was.is_none_or(|a| a.group == *key))
            .find_map(|(order, (key, ids))| {
                Some((order, *key, ids.iter().position(|i| *i == id)?))
            });
        if let Some((order, group, at)) = found {
            // Focus back on the board means the user left it.
            self.selection.anchor = row.map(|_| Anchor {
                id,
                control,
                group,
                order,
                at,
            });
            // Follow a row that the keyboard has reordered.
            if row.is_some() && was.is_some_and(|a| a.at != at) && w.last_input_was_keyboard() {
                self.show_row(id, control, w, cx);
            }
            return;
        }
        let Some(was) = was else { return };
        let ids = groups.iter().find(|(key, _)| *key == was.group);
        // Another date is on show, so there is nothing here to go on from.
        if ids.is_none() && self.calendar_view() {
            return;
        }
        let ids = ids.map_or(&[][..], |(_, ids)| ids);
        let at = was.at.min(ids.len().saturating_sub(1));
        let listed = matches!(self.page, Page::Project(b) if self.lists.contains(&b));
        let next = match ids.get(at) {
            Some(&next) => Some((was.order, was.group, at, next)),
            // A board's List goes on to the nearest group, the later one first.
            None if listed => groups
                .iter()
                .enumerate()
                .filter_map(|(order, (key, ids))| Some((order, *key, 0, *ids.first()?)))
                .min_by_key(|g| (g.0.abs_diff(was.order), g.0 < was.order)),
            None => None,
        };
        let Some((order, group, at, next)) = next else {
            let fallback = self.group_fallback(was.group, cx);
            self.return_to(fallback, w, cx);
            return;
        };
        let control = if control == OPTIONS { OPTIONS } else { TASK };
        // Only the lists have a selection that follows.
        if self.list_page() && w.last_input_was_keyboard() {
            self.selection.ids = vec![next];
        }
        self.focus_row(next, control, w, cx);
        self.selection.anchor = Some(Anchor {
            id: next,
            control,
            group,
            order,
            at,
        });
    }

    /// Moves focus into a panel once it has been drawn.
    fn enter_layer(&mut self, key: Key, w: &mut Window, cx: &mut Context<Self>) {
        if self.layer_key() != Some(key) {
            return;
        }
        let Some(frame) = self.layer_frame(cx) else {
            return;
        };
        if frame.contains_focused(w, cx) && !frame.is_focused(w) {
            return;
        }
        // The When picker's field can sit in task details, outside its frame.
        if let Some(Panel::When(_, plan)) = &self.editors.panel
            && plan.date.focus_handle(cx).is_focused(w)
        {
            return;
        }
        frame.focus(w, cx);
        // Mouse users get no highlighted field or row, and the Undo history
        // and shortcut help take keys as a whole.
        match &self.editors.panel {
            Some(Panel::Inspect(..) | Panel::When(..)) if !w.last_input_was_keyboard() => {}
            Some(Panel::When(_, plan)) => plan.focus_date_row(w, cx),
            Some(Panel::UndoHistory(_)) | None => {}
            Some(_) => {
                w.focus_next(cx);
                if !frame.contains_focused(w, cx) {
                    frame.focus(w, cx);
                }
            }
        }
        cx.notify()
    }

    /// Moves to the next or previous control, staying inside an open panel.
    pub(super) fn step_focus(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if back {
            w.focus_prev(cx)
        } else {
            w.focus_next(cx)
        }
        let Some(frame) = self.layer_frame(cx) else {
            return;
        };
        if frame.contains_focused(w, cx) && !frame.is_focused(w) {
            return;
        }
        frame.focus(w, cx);
        w.focus_next(cx);
        if !frame.contains_focused(w, cx) {
            frame.focus(w, cx);
        } else if back {
            // Walk forward to the last control.
            let first = w.focused(cx);
            let mut last = first.clone();
            loop {
                w.focus_next(cx);
                let at = w.focused(cx);
                if at == first || !frame.contains_focused(w, cx) {
                    break;
                }
                last = at;
            }
            if let Some(last) = last {
                last.focus(w, cx);
            }
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;
