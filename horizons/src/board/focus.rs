//! Where keyboard focus goes: into a panel when it opens, back when it closes,
//! and on to the next task when the focused one leaves its list.

use super::*;
use std::{
    cell::OnceCell,
    mem::{Discriminant, discriminant},
};

/// The controls of a list row that keep their own focus handle.
pub(super) const TASK: u8 = 0;
pub(super) const TICK: u8 = 1;
pub(super) const WHEN: u8 = 2;
pub(super) const TODAY: u8 = 3;
pub(super) const TOMORROW: u8 = 4;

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

    fn row_of(&self, handle: &FocusHandle) -> Option<(i64, u8)> {
        let handles = self.selection.handles.borrow();
        handles.iter().find(|(_, h)| *h == handle).map(|(k, _)| *k)
    }

    pub(super) fn focused_row(&self, w: &Window, cx: &App) -> Option<(i64, u8)> {
        w.focused(cx).and_then(|h| self.row_of(&h))
    }

    /// Focuses a row's control, scrolling to it if it is out of sight.
    pub(super) fn focus_row(&mut self, id: i64, control: u8, w: &mut Window, cx: &mut App) {
        let handle = self.row_handle(id, control, cx);
        handle.focus(w, cx);
        // It may not have been drawn yet.
        self.selection.revealing = Some(handle);
        self.selection.reveal.set(Some(id));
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
            Some((id, control)) if self.list_ids().contains(&id) => {
                self.focus_row(id, control, w, cx)
            }
            // `keep_row` goes on to the next task.
            Some((id, _)) if self.selection.anchor.is_some_and(|a| a.0 == id) => {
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

    /// Remembers the focused row, and moves on when its task leaves the list.
    fn keep_row(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.list_page() {
            self.selection.anchor = None;
            return;
        }
        let focused = w.focused(cx);
        let row = focused.as_ref().and_then(|h| self.row_of(h));
        let on_board = focused.is_none_or(|h| h == self.focus);
        let (id, control) = match (row, self.selection.anchor) {
            (Some(row), _) => row,
            (None, Some((id, control, _))) if on_board => (id, control),
            _ => {
                self.selection.anchor = None;
                return;
            }
        };
        let ids = self.list_ids();
        match ids.iter().position(|row| *row == id) {
            Some(at) => self.selection.anchor = row.map(|_| (id, control, at)),
            None => {
                let at = self.selection.anchor.take().map_or(0, |a| a.2);
                let Some(&next) = ids.get(at).or_else(|| ids.last()) else {
                    self.editors.focus.new_task(cx).focus(w, cx);
                    return;
                };
                if w.last_input_was_keyboard() {
                    self.selection.ids = vec![next];
                }
                self.focus_row(next, TASK, w, cx);
                let at = at.min(ids.len() - 1);
                self.selection.anchor = Some((next, TASK, at));
            }
        }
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
