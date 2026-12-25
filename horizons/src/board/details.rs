use super::popover::anchor::{AnchorSource, Hang};
use super::*;
pub(super) use crate::application::document::normalize_tags;
use crate::application::document::{DocumentSave, DocumentSession};
mod live;
#[cfg(all(test, target_os = "macos", feature = "preview"))]
mod mutation_tests;
#[cfg(test)]
mod tests;
mod view;
use gpui_kit::base::input::EditorState;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use live::Live;

#[derive(Clone, Copy)]
enum DeadlineExit {
    Inspector,
    Document,
    RelatedTask(i64, Point<Pixels>),
}

pub(super) struct Editor {
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    deadline: Entity<InputState>,
    // None requests a refresh after Apply, even when the saved date stayed the same.
    synced_deadline: Option<Option<NaiveDate>>,
    deadline_prompt_open: bool,
    editing_tags: bool,
    pub(super) compact_scroll: ScrollHandle,
    pub(super) refresh_title: bool,
    editing: bool,
    live: Option<Live>,
    sidebar: Option<bool>,
    timer: Option<Task<()>>,
    session: DocumentSession,
    origin: Point<Pixels>,
}

// Reserve the border in every state so focusing a field never reflows the text.
fn document_field(id: &'static str, active: bool, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .rounded(px(8.))
        .border_1()
        .border_color(transparent_black())
        .when(active, |s| {
            s.bg(p.field_active).border_color(p.field_border)
        })
        .when(!active, |s| s.hover(move |s| s.bg(p.field_hover)))
}

impl Editor {
    #[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
    pub(super) fn title_field(&self) -> Entity<InputState> {
        self.title.clone()
    }

    #[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
    pub(super) fn show_sidebar(&mut self) {
        self.sidebar = Some(true);
    }

    fn active<'a>(
        full: &'a mut Option<(i64, Editor)>,
        panel: &'a mut Option<Panel>,
    ) -> Option<&'a mut Self> {
        match (full, panel) {
            (Some((_, d)), _) => Some(d),
            (_, Some(Panel::Inspect(_, Some(d)))) => Some(d.as_mut()),
            _ => None,
        }
    }

    fn prepare_document(&mut self, w: &mut Window, cx: &mut Context<Board>) {
        let mut live = Live::new(w, cx);
        live.read_note(&self.notes, true, w, cx);
        self.live = Some(live);
        self.editing = false;
    }

    fn read_document(&mut self, w: &mut Window, cx: &mut Context<Board>) {
        if self.editing
            && let Some(live) = &mut self.live
        {
            self.editing = false;
            live.read_note(&self.notes, false, w, cx);
        }
    }
}

impl Board {
    /// Note styles hold their colours, so a new theme has to build them again.
    pub(super) fn recolor_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = Editor::active(&mut self.editors.full, &mut self.editors.panel) else {
            return;
        };
        if let Some(live) = &mut d.live {
            if d.editing {
                let notes = d.notes.read(cx);
                live.refresh(&notes.value(), notes.selected_range(), true, w, cx);
            } else {
                live.read_note(&d.notes, true, w, cx);
            }
        }
    }
}

fn confirm_link(url: &str, w: &mut Window, cx: &mut App) {
    if !crate::reader::web_link(url) {
        return;
    }
    let link = url.to_owned();
    let answer = w.prompt(
        PromptLevel::Info,
        "Open this link?",
        Some(url),
        &["Open in browser", "Cancel"],
        cx,
    );
    w.spawn(cx, async move |cx| {
        if let Ok(0) = answer.await {
            let _ = cx.update(|_, cx| cx.open_url(&link));
        }
    })
    .detach();
}

pub(super) fn child_label(lane: Horizon) -> &'static str {
    match lane {
        Horizon::Today | Horizon::Week | Horizon::Inbox => "Add subtask",
        _ => "Add subgoal",
    }
}

fn deadline_text(deadline: Option<NaiveDate>) -> String {
    deadline.map(|day| day.to_string()).unwrap_or_default()
}

pub(super) fn display_tags(value: &str) -> String {
    normalize_tags(value)
        .split(", ")
        .filter(|tag| !tag.is_empty())
        .map(|tag| format!("#{tag}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Board {
    pub(super) fn prepare_details(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.editors.restore_inspector() {
            self.focus.focus(w, cx);
        }
        if matches!((&self.editors.full,&self.editors.panel),(Some((current,_)),Some(Panel::Inspect(id,None))) if current==id)
        {
            self.editors.panel = None;
            self.focus.focus(w, cx);
        }
        // Secondary panels (planning, deadline, board) can change the title.
        if let Some((id, d)) = &self.editors.full
            && !self.busy()
            && self.editors.panel.is_none()
            && d.refresh_title
        {
            let title = self.item(*id).title.clone();
            if d.title.read(cx).value().as_ref() != title {
                d.title
                    .update(cx, |field, cx| field.set_value(title, w, cx));
            }
            self.editors.full.as_mut().unwrap().1.refresh_title = false;
        }
        let deadline_id = match (&self.editors.full, &self.editors.panel) {
            (Some((id, _)), _) | (_, Some(Panel::Inspect(id, Some(_)))) => Some(*id),
            _ => None,
        };
        if let Some(id) = deadline_id {
            let saved = self.item(id).deadline;
            let editor = self.active_editor().unwrap();
            if editor.synced_deadline != Some(saved) {
                editor.synced_deadline = Some(saved);
                let value = deadline_text(saved);
                if editor.deadline.read(cx).value().as_ref() != value {
                    editor
                        .deadline
                        .update(cx, |field, cx| field.set_value(value, w, cx));
                }
            }
        }
        let Some(Panel::Inspect(id, None)) = self.editors.panel else {
            return;
        };
        let item = self.item(id);
        let editing = item.notes.is_empty();
        let title = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Task title")
                .default_value(item.title.clone())
        });
        let notes = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(4)
                .placeholder("Add context, links or next steps…")
                .default_value(item.notes.clone())
        });
        let tags = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("#work, #calls, #errands")
                .default_value(display_tags(&item.tags))
        });
        for field in [&title, &tags] {
            let heading = field == &title;
            cx.subscribe_in(field, w, move |this, _, event: &InputEvent, w, cx| {
                match event {
                    InputEvent::Change => this.queue_save(cx),
                    InputEvent::PressEnter { .. } if this.editors.full.is_some() => {
                        if heading {
                            this.start_live(w, cx);
                        } else {
                            this.flush_before(cx, |_, _, _| {});
                        }
                    }
                    InputEvent::PressEnter { .. } => this.close_details(w, cx),
                    _ => {}
                }
                cx.notify()
            })
            .detach();
        }
        cx.subscribe_in(&notes, w, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.queue_save(cx)
            }
            cx.notify()
        })
        .detach();
        let saved_deadline = self.item(id).deadline;
        let deadline = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("e.g. 15 jan")
                .default_value(deadline_text(saved_deadline))
        });
        cx.subscribe_in(
            &deadline,
            w,
            move |b, field, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    if b.active_editor().is_some_and(|d| d.deadline == *field) {
                        b.date_typed(field, cx);
                    }
                }
                InputEvent::PressEnter { .. } => b.apply_inline_deadline(id, cx),
                _ => {}
            },
        )
        .detach();
        let mut editor = Editor {
            title,
            notes,
            tags,
            deadline,
            synced_deadline: Some(saved_deadline),
            deadline_prompt_open: false,
            editing_tags: false,
            compact_scroll: ScrollHandle::new(),
            editing,
            live: None,
            sidebar: None,
            timer: None,
            session: DocumentSession::default(),
            origin: self.position,
            refresh_title: false,
        };
        if self.editors.full.is_some() {
            self.editors.panel = None;
            editor.prepare_document(w, cx);
            self.editors.full = Some((id, editor));
            self.focus.focus(w, cx);
            cx.notify();
        } else {
            self.editors.panel = Some(Panel::Inspect(id, Some(Box::new(editor))));
        }
    }

    pub(super) fn details_changed(&self, cx: &Context<Self>) -> bool {
        let Some(Panel::Inspect(id, Some(d))) = &self.editors.panel else {
            return false;
        };
        let item = self.item(*id);
        d.title.read(cx).value().trim() != item.title.trim()
            || d.notes.read(cx).value().as_ref() != item.notes
            || crate::application::document::tags_changed(&item.tags, &d.tags.read(cx).value())
    }

    pub(super) fn close_details(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        // A property picker has its own unsubmitted draft. Restore the underlying
        // editor before looking for text that still needs to be flushed.
        if self.editors.inspector.is_some() {
            self.cancel_plan(w, cx);
            self.editors.restore_inspector();
        }
        if !matches!(self.editors.panel, Some(Panel::Inspect(..))) {
            return;
        }
        if self.error.is_some() && self.details_changed(cx) && !self.document_saving() {
            cx.notify();
            return;
        }
        if self.confirm_deadline_exit(DeadlineExit::Inspector, w, cx) {
            return;
        }
        self.focus.focus(w, cx);
        self.save_details(cx);
    }

    fn dismiss_details(&mut self, cx: &mut Context<Self>) {
        if let Some(Panel::Inspect(id, _)) = self.editors.panel
            && self.list_ids().contains(&id)
        {
            self.selection.ids = vec![id];
            self.selection.reveal.set(Some(id));
        }
        self.editors.panel = None;
        self.error = None;
        cx.notify();
    }

    fn save_details(&mut self, cx: &mut Context<Self>) {
        if self.flush_before(cx, |b, _, cx| b.dismiss_details(cx)) {
            self.dismiss_details(cx);
        }
    }

    fn edit_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let compact = self.editors.full.is_none();
        if let Some(d) = self.active_editor() {
            d.editing_tags = true;
            if compact {
                d.compact_scroll.scroll_to_bottom();
            }
            d.tags.update(cx, |field, cx| field.focus(window, cx));
            cx.notify();
        }
    }

    pub(super) fn add_child_button(
        &self,
        item: &Item,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        ui::icon_button(
            "child",
            child_label(item.lane),
            icon("list-plus", p.muted),
            p,
        )
        .debug_selector(|| "add-child-button".into())
        .anchor_source(&self.editors.anchors, "add-child", Hang::Control)
        .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
            b.position = e.position();
            b.add_child(id, w, cx)
        }))
    }

    fn tag_button(&self, d: &Editor, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = if display_tags(&d.tags.read(cx).value()).is_empty() {
            "Add tag"
        } else {
            "Edit tags"
        };
        ui::icon_button("add-tags", label, icon("tag", p.muted), p)
            .debug_selector(|| "tag-editor-button".into())
            .on_click(cx.listener(|b, _, w, cx| b.edit_tags(w, cx)))
    }

    pub(super) fn compact_task_actions(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_4()
            .py_1()
            .border_t_1()
            .border_color(p.line)
            .child(self.tag_button(d, p, cx).aria_expanded(d.editing_tags))
            .child(self.add_child_button(item, p, cx))
    }

    fn tag_controls(
        &self,
        d: &Editor,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if d.editing_tags {
            // `ui::field` with a name: the placeholder is only an example.
            let focused = d.tags.focus_handle(cx).is_focused(window);
            let field = div()
                .border_1()
                .rounded_md()
                .border_color(if focused { p.accent } else { p.field_border })
                .child(
                    Input::new(&d.tags)
                        .aria_label("Tags")
                        .appearance(false)
                        .bordered(false)
                        .disabled(self.busy()),
                );
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_detail()
                            .text_color(p.muted)
                            .child("Tags · separate with commas")
                            .child(
                                self.action("Hide", p, cx, |this, w, cx| {
                                    if let Some(d) = this.active_editor() {
                                        d.editing_tags = false;
                                        this.focus.focus(w, cx);
                                        cx.notify();
                                    }
                                })
                                .aria_label("Hide tags"),
                            ),
                    )
                    .child(div().min_w_0().child(field)),
            );
        }
        let tags = display_tags(&d.tags.read(cx).value());
        if tags.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .text_detail()
                .children(tags.split(", ").enumerate().map(|(index, tag)| {
                    div()
                        .id(("detail-tag", index))
                        // Readable only: the tag button beside these edits them.
                        .role(Role::Label)
                        .aria_label(format!("Tag {tag}"))
                        .aria_value(format!("Tag {tag}"))
                        .cursor_pointer()
                        .max_w_full()
                        .truncate()
                        .rounded_full()
                        .px_2()
                        .py_1()
                        .bg(p.wash)
                        .text_color(p.accent)
                        .hover(move |s| s.bg(p.line))
                        .child(tag.to_owned())
                        .on_click(cx.listener(|this, _, w, cx| this.edit_tags(w, cx)))
                })),
        )
    }

    pub(super) fn document_saving(&mut self) -> bool {
        self.active_editor().is_some_and(|d| d.session.is_saving())
    }

    fn active_editor(&mut self) -> Option<&mut Editor> {
        Editor::active(&mut self.editors.full, &mut self.editors.panel)
    }

    pub(super) fn open_related_task(
        &mut self,
        id: i64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy() && !self.confirm_deadline_exit(DeadlineExit::RelatedTask(id, at), w, cx) {
            self.open(Panel::Inspect(id, None), at, cx);
        }
    }

    fn inline_deadline_editor(&self) -> Option<(i64, &Editor)> {
        match (&self.editors.full, &self.editors.panel) {
            (Some((id, d)), _) => Some((*id, d)),
            (_, Some(Panel::Inspect(id, Some(d)))) => Some((*id, d)),
            _ => None,
        }
    }

    /// The deadline fields of the open task details, each with its saved value.
    pub(super) fn deadline_fields(&self) -> impl Iterator<Item = (Entity<InputState>, String)> {
        let docked = [&self.editors.panel, &self.editors.inspector]
            .into_iter()
            .filter_map(|panel| match panel {
                Some(Panel::Inspect(id, Some(d))) => Some((*id, d.as_ref())),
                _ => None,
            });
        let full = self.editors.full.iter().map(|(id, d)| (*id, d));
        docked
            .chain(full)
            .map(|(id, d)| (d.deadline.clone(), deadline_text(self.item(id).deadline)))
    }

    pub(super) fn has_deadline_draft(&self, cx: &App) -> bool {
        self.inline_deadline_editor().is_some_and(|(id, d)| {
            d.deadline.read(cx).value().as_ref() != deadline_text(self.item(id).deadline)
        })
    }

    fn confirm_deadline_exit(
        &mut self,
        exit: DeadlineExit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.has_deadline_draft(cx) {
            return false;
        }
        let (id, editor) = self.inline_deadline_editor().unwrap();
        if editor.deadline_prompt_open || w.has_active_prompt() {
            return true;
        }
        let field = editor.deadline.clone();
        let date = editor::deadline_date(&field.read(cx).value());
        let apply = if matches!(exit, DeadlineExit::RelatedTask(..)) {
            "Apply and continue"
        } else {
            "Apply and close"
        };
        let (message, buttons): (&str, &[_]) = if date.is_ok() {
            (
                "The typed deadline has not been applied.",
                &[
                    PromptButton::ok(apply),
                    PromptButton::new("Discard deadline"),
                    PromptButton::cancel("Keep editing"),
                ],
            )
        } else {
            (
                "Enter a valid deadline to apply it.",
                &[
                    PromptButton::cancel("Keep editing"),
                    PromptButton::new("Discard deadline"),
                ],
            )
        };
        self.active_editor().unwrap().deadline_prompt_open = true;
        let answer = w.prompt(
            PromptLevel::Warning,
            "Unapplied deadline",
            Some(message),
            buttons,
            cx,
        );
        let board = cx.weak_entity();
        w.spawn(cx, async move |cx| {
            let choice = answer.await.ok();
            let _ = cx.update(|w, cx| {
                let _ = board.update(cx, |b, cx| {
                    let Some(editor) = b.active_editor().filter(|d| d.deadline == field) else {
                        return;
                    };
                    editor.deadline_prompt_open = false;
                    if b.busy() {
                        return;
                    }
                    if choice == Some(1) {
                        b.finish_deadline_exit(exit, &field, w, cx);
                    } else if let (Some(0), Ok(date)) = (choice, date) {
                        if date == b.item(id).deadline {
                            b.finish_deadline_exit(exit, &field, w, cx);
                        } else {
                            b.write_then(
                                Change::Deadline(id, date),
                                Box::new(move |b, w, cx| {
                                    b.finish_deadline_exit(exit, &field, w, cx)
                                }),
                                cx,
                            );
                        }
                    } else {
                        if let Some((_, editor)) = &mut b.editors.full {
                            editor.sidebar = Some(true);
                        }
                        field.update(cx, |field, cx| field.focus(w, cx));
                        cx.notify();
                    }
                });
            });
        })
        .detach();
        true
    }

    fn finish_deadline_exit(
        &mut self,
        exit: DeadlineExit,
        field: &Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((id, editor)) = self.inline_deadline_editor() else {
            return;
        };
        if &editor.deadline != field {
            return;
        }
        field.update(cx, |field, cx| {
            field.set_value(deadline_text(self.item(id).deadline), w, cx)
        });
        match exit {
            DeadlineExit::Inspector => self.close_details(w, cx),
            DeadlineExit::Document => self.leave_document(false, w, cx),
            DeadlineExit::RelatedTask(id, at) => self.open_related_task(id, at, w, cx),
        }
    }

    fn apply_inline_deadline(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(editor) = self.active_editor() else {
            return;
        };
        let field = editor.deadline.clone();
        let Ok(date) = editor::deadline_date(&field.read(cx).value()) else {
            self.date_refused(&field, cx);
            return;
        };
        if date == self.item(id).deadline {
            self.refresh_deadline(id);
            cx.notify();
        } else {
            self.write(Change::Deadline(id, date), cx);
        }
    }

    pub(super) fn refresh_deadline(&mut self, id: i64) {
        match (
            &mut self.editors.full,
            &mut self.editors.panel,
            &mut self.editors.inspector,
        ) {
            (Some((task, d)), _, _) if *task == id => d.synced_deadline = None,
            (_, Some(Panel::Inspect(task, Some(d))), _)
            | (_, _, Some(Panel::Inspect(task, Some(d))))
                if *task == id =>
            {
                d.synced_deadline = None
            }
            _ => {}
        }
    }

    fn queue_save(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let wait = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(550));
        let timer = cx.spawn(async move |this, cx| {
            wait.await;
            let _ = this.update(cx, |b, cx| {
                b.start_autosave(cx);
            });
        });
        if let Some(editor) = self.active_editor() {
            editor.timer = Some(timer);
        }
    }

    fn start_autosave(&mut self, cx: &mut Context<Self>) {
        if self.operations.continuation.is_some() {
            return;
        }
        if self.document_saving() {
            // A newer edit arrived during a slow write. Retry with the latest text.
            self.queue_save(cx);
            return;
        }
        let Ok(Some(snapshot)) = self.document_snapshot(cx) else {
            return;
        };
        let save = self.active_editor().unwrap().session.start(snapshot);
        let db = self.db.clone();
        let job = cx.background_executor().spawn(async move {
            let _ = db.persist(&save);
            save
        });
        cx.spawn(async move |this, cx| {
            let save = job.await;
            let _ = this.update(cx, |board, cx| {
                // An explicit flush may already have consumed this exact write.
                if board
                    .active_editor()
                    .is_some_and(|d| d.session.consume(&save))
                {
                    board.finish_save(&save, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn take_document_save(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<Option<Arc<DocumentSave>>, ()> {
        if let Some(editor) = self.active_editor() {
            editor.timer = None;
            if let Some(save) = editor.session.take_pending() {
                return Ok(Some(save));
            }
        }
        self.document_snapshot(cx).map(|save| save.map(Arc::new))
    }

    fn document_snapshot(&mut self, cx: &mut Context<Self>) -> Result<Option<DocumentSave>, ()> {
        let (id, d) = match (&self.editors.full, &self.editors.panel) {
            (Some((id, d)), _) => (*id, d),
            (_, Some(Panel::Inspect(id, Some(d)))) => (*id, d.as_ref()),
            _ => return Ok(None),
        };
        if d.refresh_title {
            return Ok(None);
        }
        DocumentSave::snapshot(
            self.item(id),
            &d.title.read(cx).value(),
            &d.notes.read(cx).value(),
            &d.tags.read(cx).value(),
        )
        .map_err(|message| {
            self.error = Some(message.into());
            cx.notify();
        })
    }

    pub(super) fn finish_save(&mut self, save: &DocumentSave, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let editor =
            Editor::active(&mut self.editors.full, &mut self.editors.panel).expect("active editor");
        let saved = self.db.finish_document(
            &mut editor.session,
            save,
            &mut self.commands,
            &mut self.items,
            local_time(),
        );
        let saved = self.noted(crate::report::Operation::Save, saved);
        self.error = saved.err().map(|e| e.to_string());
        self.reminders.next = 0;
        self.error.is_none()
    }

    fn expand_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if let Some(Panel::Inspect(id, Some(mut d))) = self.editors.panel.take() {
            d.prepare_document(w, cx);
            self.editors.full = Some((id, *d));
            self.focus.focus(w, cx);
            cx.notify();
            self.queue_save(cx);
        }
    }

    pub(super) fn leave_document(&mut self, compact: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !compact && !self.busy() && self.confirm_deadline_exit(DeadlineExit::Document, w, cx) {
            return;
        }
        if !self.flush_before(cx, move |b, w, cx| b.leave_document(compact, w, cx)) {
            return;
        }
        if let Some((id, mut d)) = self.editors.full.take() {
            d.timer = None;
            self.position = d.origin;
            if compact {
                d.live = None;
                d.editing = d.notes.read(cx).value().is_empty();
                d.tags.update(cx, |field, cx| {
                    field.set_value(display_tags(&self.item(id).tags), w, cx)
                });
                d.title.update(cx, |field, cx| {
                    field.set_value(self.item(id).title.clone(), w, cx)
                });
                self.editors.panel = Some(Panel::Inspect(id, Some(Box::new(d))));
            }
            self.focus.focus(w, cx);
            cx.notify()
        }
    }

    fn start_live(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some((_, d)) = &mut self.editors.full else {
            return;
        };
        let Some(live) = &mut d.live else { return };
        if !d.editing {
            d.editing = true;
            live.begin_edit(&d.notes, w, cx);
        }
        live.field.update(cx, |v, cx| v.focus(w, cx));
        cx.notify();
    }

    fn live_changed(&mut self, field: Entity<EditorState>, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, d)) = &mut self.editors.full else {
            return;
        };
        let Some(live) = &mut d.live else { return };
        if live.field != field {
            return;
        }
        if !d.editing {
            if !field.read(cx).focus_handle(cx).is_focused(w) || self.editors.panel.is_some() {
                return;
            }
            d.editing = true;
            cx.notify();
        }
        if live.sync(&d.notes, w, cx) {
            self.queue_save(cx);
            cx.notify();
        }
    }

    fn finish_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, d)) = &mut self.editors.full else {
            return;
        };

        if d.editing
            || d.title.read(cx).focus_handle(cx).is_focused(w)
            || d.tags.read(cx).focus_handle(cx).is_focused(w)
        {
            d.read_document(w, cx);
            self.focus.focus(w, cx);
            cx.notify();
        } else {
            self.leave_document(false, w, cx);
        }

        cx.stop_propagation();
    }

    fn live_history(&mut self, redo: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, d)) = &mut self.editors.full
            && d.editing
            && let Some(live) = &mut d.live
        {
            live.history(&d.notes, redo, w, cx);
            self.queue_save(cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn document_keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.editors.panel.is_some() {
            return;
        }
        let Some((_, d)) = &mut self.editors.full else {
            return;
        };
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        if key == "escape" {
            self.finish_edit(w, cx);
        } else if (mods.platform || mods.control)
            && d.editing
            && let Some(live) = &mut d.live
            && live.field.read(cx).focus_handle(cx).is_focused(w)
        {
            match key {
                "b" => self.format_notes("**", "**", "bold", w, cx),
                "i" => self.format_notes("*", "*", "italic", w, cx),
                "z" => self.live_history(mods.shift, w, cx),
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
    }
    fn toggle_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, d)) = &mut self.editors.full {
            if d.editing {
                d.read_document(w, cx);
                self.focus.focus(w, cx);
                cx.notify();
            } else {
                self.start_live(w, cx);
            }
            return;
        }
        let Some(d) = self.active_editor() else {
            return;
        };
        d.editing = !d.editing;
        if d.editing {
            d.notes.update(cx, |field, cx| field.focus(w, cx))
        } else {
            self.focus.focus(w, cx)
        }
        cx.notify()
    }

    fn format_notes(
        &mut self,
        prefix: &str,
        suffix: &str,
        hint: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editors.full.is_some() {
            self.start_live(w, cx);
        }
        let Some(d) = self.active_editor() else {
            return;
        };
        d.editing = true;
        d.notes.update(cx, |input, cx| {
            let selection = input.selected_range();
            let text = input.selected_value();
            let value = if text.is_empty() { hint } else { text.as_ref() };
            let line = suffix.is_empty();
            let lead =
                if line && selection.start > 0 && !input.value()[..selection.start].ends_with('\n')
                {
                    "\n"
                } else {
                    ""
                };
            let content = if line {
                value.replace('\n', &format!("\n{prefix}"))
            } else {
                value.to_owned()
            };
            let start = selection.start + prefix.len() + lead.len();
            let replacement = format!("{lead}{prefix}{content}{suffix}");
            if let Some(live) = &mut d.live {
                live.record(
                    &input.value(),
                    selection,
                    replacement.clone(),
                    start..start + content.len(),
                );
            }
            input.replace(replacement, w, cx);
            input.set_selected_range(start..start + content.len(), cx);
            if d.live.is_none() {
                input.focus(w, cx);
            }
        });
        if let Some(live) = &mut d.live {
            let notes = d.notes.read(cx);
            live.refresh(&notes.value(), notes.selected_range(), true, w, cx);
        }
        self.queue_save(cx);
        cx.notify()
    }
}
