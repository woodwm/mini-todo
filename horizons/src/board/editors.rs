use super::*;

// The document, compact inspector and property panel can coexist. Keep the
// input entities alive while a property panel covers the compact editor.
#[derive(Default)]
pub(super) struct Editors {
    /// The open panel. Private, like `inspector`, so that other files change it
    /// only through the operations below.
    panel: Option<Panel>,
    pub(super) confirmation: Option<ConfirmationFocus>,
    pub(super) search_selected: Option<i64>,
    pub(super) search_scroll: ScrollHandle,
    /// The docked task details that the panel was opened from.
    inspector: Option<Panel>,
    pub(super) full: Option<(i64, details::Editor)>,
    pub(super) picker: Option<NaiveDate>,
    pub(super) note_editor: Option<(Placement, Entity<InputState>)>,
    pub(super) anchors: super::popover::anchor::Anchors,
    pub(super) dates: super::date_help::Typing,
    pub(super) focus: super::focus::Layers,
    /// Where the When row in task details was last drawn while its picker was open.
    pub(super) when_row: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
}

/// Which panel is open
impl Editors {
    pub(super) fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref()
    }

    pub(super) fn inspector(&self) -> Option<&Panel> {
        self.inspector.as_ref()
    }

    /// Open a panel from a control or key. Use `Board::open`, which saves text first.
    pub(super) fn open(&mut self, panel: Panel) {
        if let Some((_, d)) = &mut self.full {
            d.refresh_title = true;
        }
        // Docked details are a page to open panels from, not a panel that led to one.
        // A context menu stays at the pointer, even when opened over another panel.
        let follows = !matches!(panel, Panel::Menu(_))
            && !matches!(self.panel, None | Some(Panel::Inspect(..)));
        self.anchors.opened(follows);
        if let Some(Panel::Inspect(id, Some(_))) = &self.panel
            && panel.keeps_details_of() == Some(*id)
        {
            self.inspector = self.panel.take();
        }
        self.picker = None;
        if matches!(panel, Panel::Search(..)) {
            self.search_selected = None;
            self.search_scroll = ScrollHandle::new();
        }
        self.panel = Some(panel);
    }

    /// Put a panel where the open one was, if any. Unlike `open`, this keeps the
    /// control it hangs from and does not dock task details.
    pub(super) fn replace(&mut self, panel: Panel) {
        self.panel = Some(panel);
    }

    /// Close the panel. Docked details come back when the window is next drawn.
    pub(super) fn close_panel(&mut self) {
        self.panel = None;
    }

    pub(super) fn panel_kind(&self) -> Option<PanelKind> {
        self.panel.as_ref().map(Panel::kind)
    }

    pub(super) fn restore_inspector(&mut self) -> bool {
        if let Some(Panel::Inspect(id, _)) = &self.inspector
            && (self.panel.is_none()
                || matches!(&self.panel, Some(Panel::Inspect(next, None)) if next == id))
        {
            self.panel = self.inspector.take();
            return true;
        }
        false
    }

    pub(super) fn close_tasks(&mut self) {
        self.full = None;
        self.inspector = None;
        self.panel = None;
    }

    /// Close the full document and docked details of tasks that are gone.
    pub(super) fn close_missing_tasks(&mut self, exists: impl Fn(i64) -> bool) {
        if self.full.as_ref().is_some_and(|(id, _)| !exists(*id)) {
            self.full = None;
        }
        if let Some(Panel::Inspect(id, _)) = &self.inspector
            && !exists(*id)
        {
            self.inspector = None;
        }
    }

    pub(super) fn blocks_external_writes(&self) -> bool {
        self.panel
            .as_ref()
            .is_some_and(Panel::blocks_external_writes)
            || self.inspector.is_some()
            || self.full.is_some()
            || self.note_editor.is_some()
    }
}

/// Editing what the open panel holds, but not which panel it is
impl Editors {
    pub(super) fn plan_mut(&mut self) -> Option<&mut editor::Plan> {
        match &mut self.panel {
            Some(Panel::When(_, plan) | Panel::Task(TaskEditor { plan, .. })) => Some(plan),
            _ => None,
        }
    }

    pub(super) fn choose_mut(&mut self) -> Option<&mut backlog::Choose> {
        match &mut self.panel {
            Some(Panel::Choose(list)) => Some(list),
            _ => None,
        }
    }

    pub(super) fn board_draft_mut(&mut self) -> Option<&mut templates::Draft> {
        match &mut self.panel {
            Some(Panel::NewBoard(_, draft)) => Some(draft),
            _ => None,
        }
    }

    /// The full document, or else the open task details.
    pub(super) fn details_mut(&mut self) -> Option<&mut details::Editor> {
        match (&mut self.full, &mut self.panel) {
            (Some((_, d)), _) => Some(d),
            (_, Some(Panel::Inspect(_, Some(d)))) => Some(d),
            _ => None,
        }
    }

    /// The editor of this task, wherever it is open.
    pub(super) fn details_of_mut(&mut self, id: i64) -> Option<&mut details::Editor> {
        match (&mut self.full, &mut self.panel, &mut self.inspector) {
            (Some((task, d)), _, _) if *task == id => Some(d),
            (_, Some(Panel::Inspect(task, Some(d))), _)
            | (_, _, Some(Panel::Inspect(task, Some(d))))
                if *task == id =>
            {
                Some(d)
            }
            _ => None,
        }
    }

    /// Close the panel and keep its details editor, to show it as a full document.
    pub(super) fn take_details(&mut self) -> Option<(i64, Box<details::Editor>)> {
        match self.panel.take() {
            Some(Panel::Inspect(id, Some(d))) => Some((id, d)),
            _ => None,
        }
    }
}

pub(super) struct ConfirmationFocus {
    pub(super) cancel: FocusHandle,
    pub(super) submit: FocusHandle,
}

impl Board {
    pub(super) fn sync_confirmation_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.editors.panel_kind() == Some(PanelKind::Confirmation) {
            let focus = self
                .editors
                .confirmation
                .get_or_insert_with(|| ConfirmationFocus {
                    cancel: cx.focus_handle(),
                    submit: cx.focus_handle(),
                });
            if !focus.cancel.is_focused(w) && !focus.submit.is_focused(w) {
                focus.cancel.focus(w, cx);
            }
        } else {
            self.editors.confirmation = None;
        }
    }

    pub(super) fn confirmation_keys(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(focus) = self.editors.confirmation.as_ref() else {
            return;
        };
        match e.keystroke.key.as_str() {
            "tab" if !e.keystroke.modifiers.platform && !e.keystroke.modifiers.control => {
                // With two stops, Tab and Shift+Tab always move to the other button.
                if focus.cancel.is_focused(w) {
                    focus.submit.focus(w, cx);
                } else {
                    focus.cancel.focus(w, cx);
                }
            }
            "escape" => self.cancel_plan(w, cx),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}
