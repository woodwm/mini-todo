//! Keys that reach the board. `Board::keys` offers each one to the modes below,
//! and their order there decides which mode owns it.

use crate::board::{Board, Page, Panel, calendar, content_width, drafts, editor::Field, months};
use crate::domain::{Horizon, Placement};
use chrono::Duration;
use gpui_kit::*;

fn command_held(e: &KeyDownEvent) -> bool {
    e.keystroke.modifiers.platform || e.keystroke.modifiers.control
}

impl Board {
    pub(in crate::board) fn keys(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = e.keystroke.key.as_str();
        // Highest priority first. A handler returns true when the key is its
        // own, whether or not it did anything with it, and redraws if it must.
        if self.tab_order_key(e, w, cx)
            || self.focused_button_key(key, w, cx)
            || self.draft_review_key(e, cx)
            || self.undo_history_key(key, w, cx)
            || self.day_overlay_key(key, cx)
            || self.note_editor_key(key, w, cx)
            || self.full_document_key(key, w, cx)
            || self.escape_key(key, w, cx)
            // An open popover keeps every other key from the page.
            || self.editors.panel.is_some()
            || self.shortcut_help_key(e, w, cx)
            || self.command_key(e, w, cx)
            // The capture field keeps the rest of what is typed into it.
            || self.capture_focused(w, cx)
            || self.task_key(e, w, cx)
            || self.date_key(key, w, cx)
        {
            return;
        }
        // Pages without date navigation redraw for a key nothing else took.
        cx.notify()
    }

    fn capture_focused(&self, w: &Window, cx: &App) -> bool {
        self.capture.read(cx).focus_handle(cx).is_focused(w)
    }

    /// Tab and Shift+Tab move between controls, and stay inside an open panel,
    /// where menus also take Up and Down. The scheduling editor has its own tab
    /// order, and text editing keeps its keys in the active input.
    fn tab_order_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = e.keystroke.key.as_str();
        let menu_arrow = matches!(key, "up" | "down")
            && !e.keystroke.modifiers.modified()
            && matches!(
                self.editors.panel,
                Some(
                    Panel::Menu(_)
                        | Panel::BoardMenu(_)
                        | Panel::ColumnMenu(..)
                        | Panel::InspectMenu(..)
                )
            );
        if key != "tab" && !menu_arrow
            || command_held(e)
            || self.editors.full.is_some() && self.editors.panel.is_none()
            || self.editors.note_editor.is_some()
            || matches!(
                self.editors.panel,
                Some(Panel::When(..) | Panel::Task(_) | Panel::Field(Field::Deadline(_), _))
            )
        {
            return false;
        }
        self.step_focus(key == "up" || e.keystroke.modifiers.shift, w, cx);
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    /// A focused button synthesizes its own click on key-up.
    fn focused_button_key(&self, key: &str, w: &Window, cx: &App) -> bool {
        matches!(key, "enter" | "space")
            && !self.focus.is_focused(w)
            && self.editors.panel.is_none()
            && !self.editors.focus.help(cx).is_focused(w)
    }

    /// Command+Shift+D, or Ctrl+Shift+D, reviews unsaved drafts.
    fn draft_review_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if !(e.keystroke.modifiers.shift
            && command_held(e)
            && e.keystroke.key == "d"
            && self.editors.panel.is_none()
            && self.editors.full.is_none()
            && self.draft_count(cx) > 0)
        {
            return false;
        }
        self.review_drafts(drafts::Review::Browse, cx);
        cx.stop_propagation();
        true
    }

    /// The Undo history panel takes every key. Arrows choose how far back to go.
    fn undo_history_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Panel::UndoHistory(count)) = self.editors.panel else {
            return false;
        };
        if self.busy() {
            return true;
        }
        match key {
            "escape" => self.cancel_plan(w, cx),
            // Return on Cancel is that button's.
            "enter" if !self.editors.focus.history_cancel(cx).is_focused(w) => {
                self.confirm_history(cx)
            }
            "up" | "down" => {
                let next = if key == "up" {
                    count.saturating_sub(1).max(1)
                } else {
                    (count + 1).min(self.commands.labels().len())
                };
                self.editors.panel = Some(Panel::UndoHistory(next));
                self.history_scroll.scroll_to_item(next - 1);
                cx.notify();
            }
            _ => return true,
        }
        cx.stop_propagation();
        true
    }

    /// The external calendar's detail and lists over the Day view.
    fn day_overlay_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.page != Page::Day
            || self.editors.panel.is_some()
            || self.editors.full.is_some()
            || cx.has_active_drag()
        {
            return false;
        }
        if key == "escape"
            && (self.external.detail.is_some() || self.external.expanded || self.external.list_open)
        {
            self.external.detail = None;
            self.external.expanded = false;
            self.external.list_open = false;
            cx.notify();
            return true;
        }
        // An open event detail keeps these from the tasks behind it.
        if self.external.detail.is_some()
            && matches!(key, "enter" | "space" | "backspace" | "delete")
        {
            cx.stop_propagation();
            return true;
        }
        false
    }

    /// The period note editor takes every key. Escape discards the edit.
    fn note_editor_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editors.note_editor.is_none() {
            return false;
        }
        if key == "escape" {
            self.editors.note_editor = None;
            self.focus.focus(w, cx);
            cx.notify();
        }
        true
    }

    /// The full document takes every key unless a popover is open over it.
    /// Escape leaves it.
    fn full_document_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editors.full.is_none() || self.editors.panel.is_some() {
            return false;
        }
        if key == "escape" {
            self.leave_document(false, w, cx);
        }
        true
    }

    /// Escape closes the popover and inline inputs. With no popover open it
    /// also clears the selection.
    fn escape_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if key != "escape" {
            return false;
        }
        if matches!(self.editors.panel, Some(Panel::Inspect(..))) {
            self.close_details(w, cx);
            return true;
        }
        if matches!(self.editors.panel, Some(Panel::When(..) | Panel::Task(_))) {
            self.cancel_plan(w, cx);
            return true;
        }
        if self.editors.panel.is_none() {
            self.selection.ids.clear();
        }
        // A focused row stays focused.
        let keep = self.editors.panel.is_none() && self.focused_row(w, cx).is_some();
        cx.stop_active_drag(w);
        if !self.busy()
            && self.flush_before(cx, move |b, w, cx| {
                b.editors.panel = None;
                b.drafts.close_inputs();
                if !keep {
                    b.focus.focus(w, cx);
                }
                cx.notify()
            })
        {
            self.editors.panel = None;
            self.drafts.close_inputs();
            if !keep {
                self.focus.focus(w, cx);
            }
            cx.notify()
        }
        true
    }

    /// `?` toggles the shortcut help. While it is open, any other key outside
    /// text entry, or any command, closes it and then does its usual job.
    fn shortcut_help_key(&mut self, e: &KeyDownEvent, w: &Window, cx: &mut Context<Self>) -> bool {
        let key = e.keystroke.key.as_str();
        let typing = self.capture_focused(w, cx);
        let command = command_held(e);
        if !command && !typing && (key == "?" || (key == "/" && e.keystroke.modifiers.shift)) {
            self.selection.help = !self.selection.help;
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        if self.selection.help && (command || !typing) {
            self.dismiss_shortcuts(cx);
        }
        false
    }

    /// Takes every Command or Ctrl combination that gets this far.
    fn command_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !command_held(e) {
            return false;
        }
        // The menu owns Command on macOS and Ctrl on Windows, even when
        // an action is disabled. Keep the raw fallback for other platforms.
        if cfg!(target_os = "windows")
            || (cfg!(target_os = "macos") && e.keystroke.modifiers.platform)
        {
            return true;
        }
        match e.keystroke.key.as_str() {
            "n" => self.start_task(w, cx),
            "i" if e.keystroke.modifiers.shift => self.start_inbox_task(w, cx),
            "f" => self.start_search(w, cx),
            "b" => {
                self.sidebar = !self.sidebar;
                cx.notify()
            }
            "z" if !self.capture_focused(w, cx) && !e.keystroke.modifiers.shift => {
                self.undo_last(cx);
                cx.notify()
            }
            _ => {}
        }
        true
    }

    /// Selection and task shortcuts in the task lists.
    fn task_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = e.keystroke.key.as_str();
        if self.focus.is_focused(w)
            && let [id] = self.selection.ids.as_slice()
            && (key == "c" || (e.keystroke.modifiers.alt && matches!(key, "up" | "down")))
            && self.list_ids().contains(id)
        {
            self.task_shortcut(*id, e, w, cx);
        } else if self.list_keys(key, w, cx) {
            cx.stop_propagation();
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// Arrows and Enter on the Day, Week, Month, Year and Calendar pages. Those
    /// pages take every key that gets this far and redraw only if it moved the
    /// date.
    fn date_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.page {
            Page::Day => {
                match key {
                    "left" => self.selected -= Duration::days(1),
                    "right" => self.selected += Duration::days(1),
                    _ => return true,
                }
                self.reveal_hours()
            }
            Page::Year => {
                let stride = months::columns(content_width(w, self.sidebar)) as i32;
                let step = match key {
                    "left" => -1,
                    "right" => 1,
                    "up" => -stride,
                    "down" => stride,
                    "enter" => {
                        self.open_planner(Page::Month, self.selected, w, cx);
                        return true;
                    }
                    _ => return true,
                };
                self.selected = calendar::shift(self.selected, Horizon::Month, step);
                self.reveal_month(w);
            }
            Page::Month => {
                match key {
                    "left" | "up" => self.selected -= Duration::weeks(1),
                    "right" | "down" => self.selected += Duration::weeks(1),
                    "enter" => {
                        self.open_planner(Page::Week, self.selected, w, cx);
                        return true;
                    }
                    _ => return true,
                }
                self.reveal_period();
            }
            Page::CalendarGrid | Page::Week => {
                let days = match key {
                    "left" => -1,
                    "right" => 1,
                    "up" => -7,
                    "down" => 7,
                    "enter" => {
                        self.open(
                            Panel::List(Placement::new(Horizon::Today, self.selected)),
                            point(px(100.), px(100.)),
                            cx,
                        );
                        return true;
                    }
                    _ => return true,
                };
                self.selected += Duration::days(days);
                if self.page == Page::Week {
                    self.reveal_period()
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;
