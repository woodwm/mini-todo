//! The wide window's sidebar is a single Tab stop, and Up and Down move between
//! its items. The compact view switcher and the board chooser draw some of the
//! same links, where every item stays a Tab stop.

use super::*;

/// A focusable control in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::board) enum Item {
    /// A page link, including a listed board.
    Page(Page),
    CalendarViews,
    CreateBoard,
    Archives,
    QuickCapture,
}

impl Item {
    /// Whether the item is in the part of the sidebar that scrolls.
    fn scrolls(self) -> bool {
        match self {
            Self::QuickCapture => false,
            Self::Page(page) => !Page::UTILITIES.contains(&page),
            _ => true,
        }
    }
}

#[derive(Default)]
pub(in crate::board) struct State {
    /// One handle for each visible item, in visual order.
    handles: Vec<(Item, FocusHandle)>,
    /// The item that had focus when the sidebar was last drawn.
    focused: Option<Item>,
    scroll: ScrollHandle,
}

impl State {
    fn focused_item(&self, w: &Window) -> Option<Item> {
        self.handles
            .iter()
            .find(|(_, handle)| handle.is_focused(w))
            .map(|(item, _)| *item)
    }

    fn handle(&self, item: Item) -> Option<&FocusHandle> {
        self.handles
            .iter()
            .find(|(other, _)| *other == item)
            .map(|(_, handle)| handle)
    }
}

/// What the links need to draw themselves as sidebar items.
pub(in crate::board) struct Stops {
    handles: Vec<(Item, FocusHandle)>,
    /// An item that just took keyboard focus and may be scrolled out of view.
    reveal: Option<Item>,
    pub(super) scroll: ScrollHandle,
}

impl Stops {
    /// Gives `control` the focus handle of `item`. Without `stops`, the control
    /// is outside the sidebar and is left as it was.
    pub(in crate::board) fn attach(
        stops: Option<&Self>,
        item: Item,
        control: Stateful<Div>,
    ) -> Stateful<Div> {
        let Some(stops) = stops else {
            return control;
        };
        let Some((_, handle)) = stops.handles.iter().find(|(other, _)| *other == item) else {
            return control;
        };
        let scroll = stops.scroll.clone();
        control
            .track_focus(handle)
            .when(stops.reveal == Some(item) && item.scrolls(), |s| {
                s.relative().child(
                    canvas(
                        move |bounds, w, _| reveal(&scroll, bounds, w),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}

/// Scrolls no further than it takes to show `bounds`.
fn reveal(scroll: &ScrollHandle, bounds: Bounds<Pixels>, w: &mut Window) {
    let view = scroll.bounds();
    let shift = if bounds.top() < view.top() {
        view.top() - bounds.top()
    } else if bounds.bottom() > view.bottom() {
        view.bottom() - bounds.bottom()
    } else {
        return;
    };
    let mut offset = scroll.offset();
    offset.y += shift;
    scroll.set_offset(offset);
    // This frame has already placed the item.
    w.on_next_frame(|w, _| w.refresh());
}

/// Draws the sidebar once a window is at hand to say which item has focus.
#[derive(IntoElement)]
pub(super) struct SidebarView {
    pub(super) board: Entity<Board>,
    pub(super) palette: Palette,
}

impl RenderOnce for SidebarView {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        self.board.update(cx, |board, cx| {
            let stops = board.sidebar_stops(w, cx);
            board.sidebar_content(&stops, self.palette, cx)
        })
    }
}

impl Board {
    /// The sidebar's items in visual order. Rendering and the arrow keys both
    /// follow this list.
    pub(super) fn sidebar_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        for page in Page::PRIMARY {
            items.push(Item::Page(page));
            if page == Page::CalendarGrid {
                items.push(Item::CalendarViews);
            }
        }
        if self.calendar_expanded {
            items.extend(Page::CALENDAR.map(Item::Page));
        }
        items.push(Item::CreateBoard);
        items.extend(
            self.planner
                .projects()
                .iter()
                .filter(|b| b.template.is_none() && !b.archived)
                .map(|b| Item::Page(Page::Project(b.id))),
        );
        if self.planner.projects().iter().any(|b| b.archived) {
            items.push(Item::Archives);
        }
        if cfg!(any(windows_menu, not(target_os = "macos"))) {
            items.push(Item::QuickCapture);
        }
        items.extend(Page::UTILITIES.map(Item::Page));
        items
    }

    /// Brings the handles up to date and picks the one Tab stop: the focused
    /// item, or else the current page's item, its parent's or the first.
    fn sidebar_stops(&mut self, w: &Window, cx: &mut Context<Self>) -> Stops {
        let items = self.sidebar_items();
        let state = &mut self.sidebar_nav;
        let handles: Vec<_> = items
            .iter()
            .map(|&item| {
                let handle = state.handle(item).cloned();
                (item, handle.unwrap_or_else(|| cx.focus_handle()))
            })
            .collect();
        state.handles = handles;
        let focused = state.focused_item(w);
        let reveal = focused.filter(|_| focused != state.focused && w.last_input_was_keyboard());
        state.focused = focused;
        let stop = focused.or_else(|| {
            [self.page, self.page.parent()]
                .into_iter()
                .map(Item::Page)
                .find(|item| items.contains(item))
                .or_else(|| items.first().copied())
        });
        for (item, handle) in &mut state.handles {
            *handle = handle.clone().tab_stop(Some(*item) == stop);
        }
        Stops {
            handles: state.handles.clone(),
            reveal,
            scroll: state.scroll.clone(),
        }
    }

    /// Plain Up and Down on a sidebar item move to its neighbour, stopping at
    /// the ends. The page's date and list keys do not see them.
    pub(super) fn sidebar_keys(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = e.keystroke.modifiers;
        let down = match e.keystroke.key.as_str() {
            "up" => false,
            "down" => true,
            _ => return,
        };
        if held.shift || held.alt || held.control || held.platform || self.editors.panel().is_some()
        {
            return;
        }
        let Some(focused) = self.sidebar_nav.focused_item(w) else {
            return;
        };
        let items = self.sidebar_items();
        let Some(at) = items.iter().position(|item| *item == focused) else {
            return;
        };
        let next = if down {
            (at + 1).min(items.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        if let Some(handle) = self.sidebar_nav.handle(items[next]) {
            handle.clone().focus(w, cx);
        }
        if self.selection.help {
            self.dismiss_shortcuts(cx);
        }
        cx.stop_propagation();
        w.prevent_default();
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod tests;
