use super::*;

// The document, compact inspector and property panel can coexist. Keep the
// input entities alive while a property panel covers the compact editor.
#[derive(Default)]
pub(super) struct Editors {
    pub(super) panel: Option<Panel>,
    pub(super) confirmation: Option<ConfirmationFocus>,
    pub(super) search_selected: Option<i64>,
    pub(super) search_scroll: ScrollHandle,
    pub(super) inspector: Option<Panel>,
    pub(super) full: Option<(i64, details::Editor)>,
    pub(super) picker: Option<NaiveDate>,
    pub(super) note_editor: Option<(Placement, Entity<InputState>)>,
    pub(super) anchors: super::popover::anchor::Anchors,
    pub(super) dates: super::date_help::Typing,
    pub(super) focus: super::focus::Layers,
    /// Where the When row in task details was last drawn while its picker was open.
    pub(super) when_row: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
}

impl Editors {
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

    pub(super) fn blocks_external_writes(&self) -> bool {
        self.panel
            .as_ref()
            .is_some_and(Panel::blocks_external_writes)
            || self.inspector.is_some()
            || self.full.is_some()
            || self.note_editor.is_some()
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
