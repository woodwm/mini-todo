use super::*;
#[path = "live.rs"]
mod live;
use gpui_kit::base::input::EditorState;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use live::Live;

// The debounce worker and an immediate navigation/quit flush may meet
// at the same snapshot. Only one of them can write it.
struct DocumentSave {
    id: i64,
    title: String,
    notes: String,
    tags: String,
    result: std::sync::OnceLock<Result<(), String>>,
}

impl DocumentSave {
    fn persist(&self, db: &Database) -> &Result<(), String> {
        self.result.get_or_init(|| {
            store::autosave(db, self.id, &self.title, &self.notes, &self.tags)
                .map_err(|e| format!("Save failed: {e}"))
        })
    }
}

pub(super) struct Editor {
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    editing_tags: bool,
    pub(super) refresh_title: bool,
    editing: bool,
    live: Option<Live>,
    sidebar: Option<bool>,
    timer: Option<Task<()>>,
    saving: Option<Arc<DocumentSave>>,
    undo_slot: Option<usize>,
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

pub(super) fn normalize_tags(value: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    value
        .split(',')
        .map(|tag| tag.trim().trim_start_matches(['#', ' ', '\t']))
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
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
        if let Some(Panel::Inspect(id, _)) = &self.inspector
            && (self.panel.is_none()
                || matches!(&self.panel, Some(Panel::Inspect(next, None)) if next == id))
        {
            self.panel = self.inspector.take();
            self.focus.focus(w, cx);
        }
        if matches!((&self.full,&self.panel),(Some((current,_)),Some(Panel::Inspect(id,None))) if current==id)
        {
            self.panel = None;
            self.focus.focus(w, cx);
        }
        // Secondary panels (planning, deadline, board) can change the title.
        if let Some((id, d)) = &self.full
            && !self.busy
            && self.panel.is_none()
            && d.refresh_title
        {
            let title = self.item(*id).title.clone();
            if d.title.read(cx).value().as_ref() != title {
                d.title
                    .update(cx, |field, cx| field.set_value(title, w, cx));
            }
            self.full.as_mut().unwrap().1.refresh_title = false;
        }
        let Some(Panel::Inspect(id, None)) = self.panel else {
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
                    InputEvent::PressEnter { .. } if this.full.is_some() => {
                        if heading {
                            this.start_live(w, cx);
                        } else {
                            this.flush_document(cx);
                        }
                    }
                    InputEvent::PressEnter { .. } => this.save_details(cx),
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
        let mut editor = Editor {
            title,
            notes,
            tags,
            editing_tags: false,
            editing,
            live: None,
            sidebar: None,
            timer: None,
            saving: None,
            undo_slot: None,
            origin: self.position,
            refresh_title: false,
        };
        if self.full.is_some() {
            self.panel = None;
            editor.prepare_document(w, cx);
            self.full = Some((id, editor));
            self.focus.focus(w, cx);
            cx.notify();
        } else {
            self.panel = Some(Panel::Inspect(id, Some(Box::new(editor))));
        }
    }

    pub(super) fn details_changed(&self, cx: &Context<Self>) -> bool {
        let Some(Panel::Inspect(id, Some(d))) = &self.panel else {
            return false;
        };
        let item = self.item(*id);
        d.title.read(cx).value().trim() != item.title
            || d.notes.read(cx).value().as_ref() != item.notes
            || normalize_tags(&d.tags.read(cx).value()) != item.tags
    }

    fn save_details(&mut self, cx: &mut Context<Self>) {
        if !self.busy && self.flush_document(cx) {
            self.panel = None;
            cx.notify();
        }
    }

    fn edit_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.active_editor() {
            d.editing_tags = true;
            d.tags.update(cx, |field, cx| field.focus(window, cx));
            cx.notify();
        }
    }

    fn tag_controls(&self, d: &Editor, p: Palette, cx: &mut Context<Self>) -> Div {
        if d.editing_tags {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(p.muted)
                        .child("Tags · separate with commas")
                        .child(self.action("Hide", p, cx, |this, w, cx| {
                            if let Some(d) = this.active_editor() {
                                d.editing_tags = false;
                                this.focus.focus(w, cx);
                                cx.notify();
                            }
                        })),
                )
                .child(Input::new(&d.tags).disabled(self.busy));
        }
        let tags = display_tags(&d.tags.read(cx).value());
        let row = div().flex().flex_wrap().items_center().gap_1().text_xs();
        if tags.is_empty() {
            return row.child(
                self.action("＋ Add tags", p, cx, Self::edit_tags)
                    .text_color(p.muted),
            );
        }
        row.children(tags.split(", ").enumerate().map(|(index, tag)| {
            div()
                .id(("detail-tag", index))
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
        }))
    }

    fn active_editor(&mut self) -> Option<&mut Editor> {
        if let Some((_, d)) = &mut self.full {
            return Some(d);
        }
        match &mut self.panel {
            Some(Panel::Inspect(_, Some(d))) => Some(d),
            _ => None,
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
        if self.active_editor().is_some_and(|d| d.saving.is_some()) {
            // A newer edit arrived during a slow write. Retry with the latest text.
            self.queue_save(cx);
            return;
        }
        let Ok(Some(snapshot)) = self.document_snapshot(cx) else {
            return;
        };
        let save = Arc::new(snapshot);
        self.active_editor().unwrap().saving = Some(save.clone());
        let db = self.db.clone();
        let job = cx.background_executor().spawn(async move {
            let _ = save.persist(&db);
            save
        });
        cx.spawn(async move |this, cx| {
            let save = job.await;
            let _ = this.update(cx, |board, cx| {
                // An explicit flush may already have consumed this exact write.
                if board
                    .active_editor()
                    .and_then(|d| d.saving.as_ref())
                    .is_some_and(|current| Arc::ptr_eq(current, &save))
                {
                    board.active_editor().unwrap().saving = None;
                    board.finish_save(&save, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn flush_document(&mut self, cx: &mut Context<Self>) -> bool {
        // Finish any earlier snapshot before reading the newest fields, even
        // when the user reverted to the original text during the write.
        if let Some(save) = self.active_editor().and_then(|d| d.saving.take())
            && !self.finish_save(&save, cx)
        {
            return false;
        }
        match self.document_snapshot(cx) {
            Ok(Some(save)) => self.finish_save(&save, cx),
            Ok(None) => true,
            Err(()) => false,
        }
    }

    fn document_snapshot(&mut self, cx: &mut Context<Self>) -> Result<Option<DocumentSave>, ()> {
        let (id, d) = match (&self.full, &self.panel) {
            (Some((id, d)), _) => (*id, d),
            (_, Some(Panel::Inspect(id, Some(d)))) => (*id, d.as_ref()),
            _ => return Ok(None),
        };
        if d.refresh_title {
            return Ok(None);
        }
        let title = d.title.read(cx).value().trim().to_owned();
        if title.is_empty() {
            self.error = Some("Enter a title to save".into());
            cx.notify();
            return Err(());
        }
        let notes = d.notes.read(cx).value().to_string();
        let tags = normalize_tags(&d.tags.read(cx).value());
        let item = self.item(id);
        if item.title == title && item.notes == notes && item.tags == tags {
            return Ok(None);
        }
        Ok(Some(DocumentSave {
            id,
            title,
            notes,
            tags,
            result: Default::default(),
        }))
    }

    fn finish_save(&mut self, save: &DocumentSave, cx: &mut Context<Self>) -> bool {
        cx.notify();
        if let Err(err) = save.persist(&self.db) {
            self.error = Some(err.clone());
            return false;
        }
        let history_len = self.undo.len();
        let d = self.active_editor().unwrap();
        let push = d.undo_slot != Some(history_len);
        if push {
            d.undo_slot = Some(history_len + 1);
        }
        let item = self.items.iter_mut().find(|i| i.id == save.id).unwrap();
        if push {
            self.undo.push(Change::Details(
                save.id,
                item.title.clone(),
                item.notes.clone(),
                item.tags.clone(),
            ));
        }
        item.title.clone_from(&save.title);
        item.notes.clone_from(&save.notes);
        item.tags.clone_from(&save.tags);
        self.error = None;
        true
    }

    fn expand_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(Panel::Inspect(id, Some(mut d))) = self.panel.take() {
            d.prepare_document(w, cx);
            self.full = Some((id, *d));
            self.focus.focus(w, cx);
            cx.notify();
            self.queue_save(cx);
        }
    }

    pub(super) fn leave_document(&mut self, compact: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.flush_document(cx) {
            return;
        }
        if let Some((id, mut d)) = self.full.take() {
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
                self.panel = Some(Panel::Inspect(id, Some(Box::new(d))));
            }
            self.focus.focus(w, cx);
            cx.notify()
        }
    }

    fn start_live(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((_, d)) = &mut self.full else { return };
        let Some(live) = &mut d.live else { return };
        if !d.editing {
            d.editing = true;
            live.begin_edit(&d.notes, w, cx);
        }
        live.field.update(cx, |v, cx| v.focus(w, cx));
        cx.notify();
    }

    fn live_changed(&mut self, field: Entity<EditorState>, w: &mut Window, cx: &mut Context<Self>) {
        let Some((_, d)) = &mut self.full else { return };
        let Some(live) = &mut d.live else { return };
        if live.field != field {
            return;
        }
        if !d.editing {
            if !field.read(cx).focus_handle(cx).is_focused(w) || self.panel.is_some() {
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
        let Some((_, d)) = &mut self.full else { return };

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
        if let Some((_, d)) = &mut self.full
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
        if self.panel.is_some() {
            return;
        }
        let Some((_, d)) = &mut self.full else { return };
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
        if let Some((_, d)) = &mut self.full {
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
        if self.full.is_some() {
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

    fn notes_view(
        &self,
        id: i64,
        d: &Editor,
        full: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .text_sm()
            .when(full && d.editing, |s| {
                s.children(
                    [
                        ("B", "**", "**", "bold"),
                        ("I", "*", "*", "italic"),
                        ("H2", "## ", "", "Heading"),
                        ("• List", "- ", "", "Item"),
                        ("☐", "- [ ] ", "", "Task"),
                        ("Quote", "> ", "", "Quote"),
                        ("Link", "[", "](https://)", "Link text"),
                        ("Code", "`", "`", "code"),
                    ]
                    .map(|(label, prefix, suffix, hint)| {
                        self.action(label, p, cx, move |b, w, cx| {
                            b.format_notes(prefix, suffix, hint, w, cx)
                        })
                        .px(px(5.))
                        .when(label == "B", |s| s.font_weight(FontWeight::BOLD))
                        .when(label == "I", |s| s.italic())
                    }),
                )
            })
            .when(!d.editing || !full, |s| {
                s.child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Notes"),
                )
            })
            .child(div().flex_1())
            .child(
                self.action(
                    if full {
                        if d.editing { "Done" } else { "Edit" }
                    } else if d.editing {
                        "Preview"
                    } else {
                        "Edit Markdown"
                    },
                    p,
                    cx,
                    Self::toggle_source,
                )
                .text_color(p.accent),
            );
        let mut container = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(toolbar)
            .flex_1()
            .when(full, |s| s.min_h_0())
            .when(!full, |s| s.min_h(px(172.)));
        if full && let Some(live) = &d.live {
            container = container
                .capture_action(cx.listener(|b, _: &gpui_kit::base::input::Undo, w, cx| {
                    b.live_history(false, w, cx)
                }))
                .capture_action(cx.listener(|b, _: &gpui_kit::base::input::Redo, w, cx| {
                    b.live_history(true, w, cx)
                }))
                .on_mouse_down_out(cx.listener(|b, _, w, cx| {
                    if let Some((_, d)) = &mut b.full
                        && d.editing
                    {
                        d.read_document(w, cx);
                        if d.live
                            .as_ref()
                            .is_some_and(|live| live.field.read(cx).focus_handle(cx).is_focused(w))
                        {
                            b.focus.focus(w, cx);
                        }
                        cx.notify();
                    }
                }))
                .child(
                    document_field("document-notes", d.editing, p)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|b, e: &MouseDownEvent, _, cx| {
                                if let Some((_, d)) = &mut b.full
                                    && let Some(live) = &mut d.live
                                {
                                    live.pending_link =
                                        if !d.editing && e.click_count == 1 && !e.modifiers.shift {
                                            live.link_at_cursor(cx)
                                        } else {
                                            None
                                        };
                                }
                            }),
                        )
                        .on_click(cx.listener(|b, _, w, cx| {
                            if let Some((_, d)) = &mut b.full
                                && let Some(live) = &mut d.live
                                && let Some(url) = live.pending_link.take()
                                && live.field.read(cx).selected_range().is_empty()
                            {
                                d.read_document(w, cx);
                                b.focus.focus(w, cx);
                                confirm_link(&url, w, cx);
                                cx.notify();
                            }
                        }))
                        .flex_1()
                        .min_h_0()
                        .pl(px(1.))
                        .child(
                            gpui_kit::component::input::Editor::new(&live.field)
                                .disabled(self.busy)
                                .bordered(false)
                                .appearance(false)
                                .font_family(".SystemUIFont")
                                .h(relative(1.))
                                .text_size(px(16.))
                                .line_height(px(26.)),
                        ),
                );
        } else if d.editing {
            container = container.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Textarea::new(&d.notes).disabled(self.busy).h(relative(1.))),
            );
        } else {
            let view =
                mini_todo_markdown::view(("notes-preview", id as u64), d.notes.read(cx).value())
                    .style(
                        gpui_kit::base::TextViewStyle::default()
                            .with_foreground(p.ink.into())
                            .with_link(p.accent.into())
                            .with_muted_foreground(p.muted.into())
                            .with_border(p.line.into())
                            .with_code_background(p.wash.into()),
                    )
                    .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
                    .on_link_click(|url, evt, w, cx| {
                        cx.stop_propagation();
                        if evt.standard_click() {
                            confirm_link(url, w, cx);
                        }
                    });
            container = container.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(p.line)
                    .rounded_md()
                    .child(
                        div()
                            .id(("notes-scroll", id as u64))
                            .size_full()
                            .p_2()
                            .child(view)
                            .overflow_y_scrollbar(),
                    ),
            );
        }
        container
    }

    fn task_properties(&self, item: &Item, p: Palette, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let when = planning::when_label(item.lane, item.period, today_date());
        let deadline = item
            .deadline
            .map(|day| day.format("%a, %-d %b %Y").to_string())
            .unwrap_or_else(|| "Add deadline".into());
        let has_boards = self
            .projects
            .iter()
            .any(|board| !board.archived && board.template.is_none());
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(editor::property_row("When", when, p).on_click(
                cx.listener(move |b, e: &ClickEvent, w, cx| b.open_when(id, e.position(), w, cx)),
            ))
            .when(item.schedule != Schedule::default(), |s| {
                s.child(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(p.muted)
                        .child(hours::summary(item.schedule)),
                )
            })
            .child(
                editor::property_row("Deadline", deadline, p).on_click(cx.listener(
                    move |b, e: &ClickEvent, w, cx| {
                        b.edit_field(Field::Deadline(id), e.position(), w, cx)
                    },
                )),
            )
            .when(has_boards || item.project.is_some(), |s| {
                let board = item
                    .project
                    .map(|id| self.project_name(id))
                    .filter(|name| !name.is_empty())
                    .unwrap_or("No board");
                s.child(
                    editor::property_row("Board", board.to_owned(), p).on_click(cx.listener(
                        move |b, e: &ClickEvent, _, cx| {
                            b.open(Panel::Boards(Some(id)), e.position(), cx)
                        },
                    )),
                )
            })
    }

    pub(super) fn detail_fields(
        &self,
        d: &Editor,
        item: &Item,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_grow(1.)
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(p.muted)
                    .child("Task details")
                    .child(
                        self.action("Expand ↗", p, cx, Self::expand_document)
                            .text_color(p.accent),
                    ),
            )
            .child(Input::new(&d.title).disabled(self.busy))
            .child(self.task_properties(item, p, cx))
            .child(self.notes_view(item.id, d, false, p, cx))
            .child(self.tag_controls(d, p, cx))
            .when_some(self.error.clone(), |s, message| {
                s.child(div().text_xs().text_color(p.accent).child(message))
                    .when(self.details_changed(cx) && d.saving.is_none(), |s| {
                        s.child(
                            self.action("Discard unsaved changes", p, cx, |b, w, cx| {
                                if !b.busy {
                                    b.panel = None;
                                    b.error = None;
                                    b.focus.focus(w, cx);
                                    cx.notify()
                                }
                            })
                            .text_xs(),
                        )
                    })
            })
    }

    fn inspector(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = item.id;
        let label = |name: &'static str| {
            div()
                .text_color(p.muted)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name)
        };
        let row = |key: &'static str, value: String| {
            div()
                .id(key)
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_md()
                .p_2()
                .hover(move |s| s.bg(p.line))
                .child(label(key))
                .child(value)
        };
        let status = item.project.zip(item.column).and_then(|(id, col)| {
            self.projects
                .iter()
                .find(|b| b.id == id)?
                .columns
                .iter()
                .find(|c| c.id == col)
                .map(|c| (id, c.name.clone()))
        });
        let section = div()
            .id("document-inspector")
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(self.task_properties(item, p, cx))
            .when_some(status, |s, (board, name)| {
                s.child(row("Column", name).on_click(cx.listener(
                    move |b, e: &ClickEvent, _, cx| {
                        b.open(Panel::MoveCard(board, id), e.position(), cx)
                    },
                )))
            })
            .child(
                div()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(label("Tags"))
                    .child(self.tag_controls(d, p, cx)),
            )
            .child(div().mx_2().h(px(1.)).bg(p.line))
            .when_some(item.parent, |s, parent| {
                s.child(
                    row("Parent goal", self.item(parent).title.clone()).on_click(cx.listener(
                        move |b, e: &ClickEvent, _, cx| {
                            b.open(Panel::Inspect(parent, None), e.position(), cx)
                        },
                    )),
                )
            })
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("Subtasks"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.muted)
                            .child(format!("{} / {}", item.progress.0, item.progress.1)),
                    ),
            )
            .when(item.progress.1 > 0, |s| {
                s.child(
                    div().mx_2().h(px(4.)).rounded_full().bg(p.line).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(p.accent)
                            .w(relative(item.progress.0 as f32 / item.progress.1 as f32)),
                    ),
                )
            })
            .children(
                self.items
                    .iter()
                    .filter(|child| child.parent == Some(id))
                    .map(|child| {
                        let cid = child.id;
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(self.tick(child, p, cx))
                            .child(
                                div()
                                    .id(("open-child", cid as u64))
                                    .flex_1()
                                    .min_w_0()
                                    .cursor_pointer()
                                    .when(child.done, |s| s.line_through().text_color(p.muted))
                                    .hover(move |s| s.text_color(p.accent))
                                    .child(child.title.clone())
                                    .on_click(cx.listener(move |b, e: &ClickEvent, _, cx| {
                                        b.open(Panel::Inspect(cid, None), e.position(), cx)
                                    })),
                            )
                    }),
            )
            .child(
                self.action("＋ Add subtask", p, cx, move |b, w, cx| {
                    b.position = w.mouse_position();
                    b.add_child(id, w, cx)
                })
                .text_color(p.accent),
            );
        section.overflow_y_scrollbar()
    }

    pub(super) fn document(
        &self,
        item: &Item,
        d: &Editor,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let narrow = w.viewport_size().width < px(800.);
        let show = d.sidebar.unwrap_or(!narrow);
        let id = item.id;
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(p.line)
            .px_3()
            .py_3()
            .text_sm()
            .child(self.action("← Back", p, cx, |b, w, cx| b.leave_document(false, w, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(p.muted)
                    .child(if narrow {
                        String::new()
                    } else {
                        format!("{}   /   {}", self.page.title(), item.title)
                    }),
            )
            .when_some(self.error.clone(), |s, message| {
                s.child(div().text_xs().text_color(p.accent).child(message))
            })
            .child(self.action(
                if show { "Hide details" } else { "Details" },
                p,
                cx,
                move |b, _, cx| {
                    if let Some((_, d)) = &mut b.full {
                        d.sidebar = Some(!show);
                        cx.notify()
                    }
                },
            ))
            .child(self.action("Compact", p, cx, |b, w, cx| b.leave_document(true, w, cx)))
            .child(self.action("•••", p, cx, move |b, w, cx| {
                b.open(Panel::Menu(id), w.mouse_position(), cx)
            }));
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(920.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px(if narrow { px(18.) } else { px(40.) })
                    .pt(if narrow { px(20.) } else { px(35.) })
                    .pb_5()
                    .child(
                        document_field(
                            "document-title",
                            d.title.read(cx).focus_handle(cx).is_focused(w),
                            p,
                        )
                        .flex()
                        .items_center()
                        .pl(px(5.))
                        .gap_1()
                        .child(self.tick(item, p, cx))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&d.title)
                                    .disabled(self.busy)
                                    .bordered(false)
                                    .appearance(false)
                                    .text_size(px(if narrow { 20. } else { 26. }))
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                        ),
                    )
                    .child(self.notes_view(id, d, true, p, cx)),
            );
        div()
            .id("document")
            .capture_key_down(cx.listener(Self::document_keys))
            .capture_action(
                cx.listener(|b, _: &gpui_kit::base::input::Escape, w, cx| b.finish_edit(w, cx)),
            )
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.paper)
            .child(bar)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(main)
                    .when(show, |s| {
                        s.child(
                            div()
                                .w(px(286.))
                                .h_full()
                                .flex_shrink_0()
                                .bg(p.wash)
                                .border_l_1()
                                .border_color(p.line)
                                .when(narrow, |s| {
                                    s.absolute().right_0().top_0().occlude().shadow_lg()
                                })
                                .child(self.inspector(item, d, p, cx)),
                        )
                    }),
            )
    }
}
#[::core::prelude::v1::test]
fn tags_keep_first_spelling_and_order() {
    assert_eq!(normalize_tags(" , , "), "");
    assert_eq!(
        normalize_tags(" Home, ,work, home,WORK, next week, "),
        "Home, work, next week"
    );
}

#[core::prelude::v1::test]
fn hashtags_round_trip_with_one_prefix() {
    let tags = "work, #Work, ##home, #, C#, next week";
    let shown = display_tags(tags);
    assert_eq!(shown, "#work, #home, #C#, #next week");
    assert_eq!(normalize_tags(&shown), "work, home, C#, next week");
    assert_eq!(display_tags(" #, , ##"), "");
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn full_editor_autosaves_and_returns_to_original_view() {
    let root = tempfile::tempdir().unwrap();
    let day = today_date();
    let db = Arc::new(store::open(root.path(), true, day).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let title = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.page = Page::Calendar;
        b.open(Panel::Inspect(id, None), point(px(60.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.expand_document(w, cx);
        let d = &b.full.as_ref().unwrap().1;
        d.title.update(cx, |v, cx| v.set_value("New draft", w, cx));
        d.notes.update(cx, |v, cx| {
            v.set_value("Draft", w, cx);
            v.select_all(w, cx);
        });
        b.format_notes("**", "**", "bold", w, cx);
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    app.run_until_parked();
    app.executor()
        .advance_clock(std::time::Duration::from_millis(650));
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap()[0].notes, "**Draft**");
    win.update(&mut app, |b, w, cx| {
        b.toggle_source(w, cx);
        assert!(!b.full.as_ref().unwrap().1.editing);
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, w, cx| {
        b.toggle_source(w, cx);
        b.full
            .as_ref()
            .unwrap()
            .1
            .notes
            .update(cx, |v, cx| v.set_value("Final draft", w, cx));
        b.full.as_ref().unwrap().1.title.update(cx, |field, cx| {
            field.set_value("Title before schedule", w, cx)
        });
        b.open_when(id, point(px(20.), px(20.)), w, cx);
        assert!(matches!(b.panel, Some(Panel::When(..))));
        assert_eq!(b.item(id).title, "Title before schedule");
        b.panel = None;
        b.prepare_details(w, cx);
        b.leave_document(true, w, cx);
        assert!(matches!(b.panel, Some(Panel::Inspect(_, Some(_)))));
        assert_eq!(b.item(id).notes, "Final draft");
        assert_eq!(b.undo.len(), 1);
        b.expand_document(w, cx);
        b.leave_document(false, w, cx);
        assert!(b.full.is_none() && b.page == Page::Calendar);
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    let saved = store::load(&db).unwrap();
    assert_eq!(saved[0].title, title);
    assert_eq!(saved[0].notes, "");
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn live_shortcuts_preserve_markdown() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(root.path(), true, today_date()).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(55.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.expand_document(w, cx);
        let d = &b.full.as_ref().unwrap().1;
        d.notes.update(cx, |v, cx| {
            v.set_value("Go **bold** [here](https://example.org)", w, cx);
            v.set_selected_range(0..2, cx);
        });
        d.title.update(cx, |v, cx| v.focus(w, cx));
    })
    .unwrap();
    let keys = |app: &mut TestAppContext, keys: &str| {
        app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        app.simulate_keystrokes(win.into(), keys);
        app.run_until_parked();
    };
    keys(&mut app, "enter");
    win.update(&mut app, |b, _, cx| {
        let d = &b.full.as_ref().unwrap().1;
        assert!(d.editing);
        let f = &d.live.as_ref().unwrap().field;
        assert_eq!(f.read(cx).value().as_ref(), "Go bold here");
    })
    .unwrap();
    keys(&mut app, "cmd-b");
    win.update(&mut app, |b, _, cx| {
        let d = &b.full.as_ref().unwrap().1;
        assert_eq!(
            d.notes.read(cx).value().as_ref(),
            "**Go** **bold** [here](https://example.org)"
        );
    })
    .unwrap();
    keys(&mut app, "cmd-z");
    keys(&mut app, "cmd-i");
    let check = |app: &mut TestAppContext, prefix: &str| {
        win.update(app, |b, _, cx| {
            let d = &b.full.as_ref().unwrap().1;
            assert_eq!(
                d.notes.read(cx).value().as_ref(),
                format!("{prefix} **bold** [here](https://example.org)")
            );
        })
        .unwrap()
    };
    check(&mut app, "*Go*");
    keys(&mut app, "cmd-z");
    check(&mut app, "Go");
    keys(&mut app, "cmd-shift-z");
    check(&mut app, "*Go*");
    win.update(&mut app, |b, _, cx| {
        let f = &b.full.as_ref().unwrap().1.live.as_ref().unwrap().field;
        f.update(cx, |v, cx| {
            let at = v.value().find("bold").unwrap() + 2;
            v.set_selected_range(at..at, cx);
        });
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, _, cx| {
        let f = &b.full.as_ref().unwrap().1.live.as_ref().unwrap().field;
        assert_eq!(f.read(cx).value().as_ref(), "Go **bold** here");
    })
    .unwrap();
    keys(&mut app, "x");
    win.update(&mut app, |b, _, cx| {
        let d = &b.full.as_ref().unwrap().1;
        assert_eq!(
            d.notes.read(cx).value().as_ref(),
            "*Go* **boxld** [here](https://example.org)"
        );
    })
    .unwrap();
    keys(&mut app, "cmd-z");
    check(&mut app, "*Go*");
    keys(&mut app, "escape");
    win.update(&mut app, |b, _, _| {
        assert!(!b.full.as_ref().unwrap().1.editing)
    })
    .unwrap();
    keys(&mut app, "escape");
    win.update(&mut app, |b, _, _| assert!(b.full.is_none()))
        .unwrap();
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn long_email_click_and_scroll_survive_editing() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("long.eml");
    let mut message="Subject: Review\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>See <a href='https://example.org/'>manuscript</a> here.</p>".to_owned();
    for i in 0..700 {
        message.push_str(&format!(
            "<p>Section {i} — <strong>review</strong> the latest changes in this paragraph.</p>\r\n"
        ));
    }
    std::fs::write(&path, message).unwrap();
    let email = crate::email::read(&path).unwrap();
    let db = Arc::new(store::open(root.path(), true, today_date()).unwrap());
    let mut items = store::load(&db).unwrap();
    let id = items[0].id;
    items[0].notes = email.notes.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), items, vec![], false, w, cx));
    let field = cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.open(Panel::Inspect(id, None), point(px(55.), px(90.)), cx);
            b.prepare_details(w, cx);
            b.expand_document(w, cx);
            b.full
                .as_ref()
                .unwrap()
                .1
                .live
                .as_ref()
                .unwrap()
                .field
                .clone()
        })
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| w.draw(cx).clear(cx));
        cx.run_until_parked();
    };
    draw(cx);
    let location = |needle: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let f = field.read(cx);
            let at = f.value().find(needle).unwrap() + 3;
            let bounds = f.range_to_bounds(&(at..at)).expect("target on screen");
            bounds.center()
        })
    };
    let link = location("manuscript", cx);
    cx.simulate_click(link, Modifiers::default());
    assert!(cx.has_pending_prompt(), "link at {link:?}");
    cx.simulate_prompt_answer("Cancel");
    cx.update(|_, cx| {
        field.update(cx, |v, cx| {
            v.set_scroll_offset(point(px(0.), px(-16000.)), cx)
        })
    });
    draw(cx);
    draw(cx);
    let before = cx.update(|_, cx| field.read(cx).scroll_offset());
    assert!(before.y < px(-10000.));
    cx.update(|w, cx| board.update(cx, |b, cx| b.toggle_source(w, cx)));
    draw(cx);
    cx.update(|_, cx| {
        let f = field.read(cx);
        assert!(
            f.visible_row_range()
                .unwrap()
                .contains(&(f.cursor_position().line as usize))
        );
        assert_eq!(f.scroll_offset(), before);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    let section = "Section 310";
    let here = location(section, cx);
    cx.simulate_click(here, Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let d = &board.read(cx).full.as_ref().unwrap().1;
        assert!(d.editing);
        assert_eq!(
            d.notes.read(cx).cursor(),
            email.notes.find(section).unwrap() + 3
        );
    });
    assert_eq!(location(section, cx), here);
    cx.simulate_keystrokes("x");
    draw(cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let d = &board.read(cx).full.as_ref().unwrap().1;
        assert!(!d.editing);
        assert_eq!(field.read(cx).scroll_offset(), before);
        assert!(d.notes.read(cx).value().as_ref() == email.notes.replace(section, "Secxtion 310"));
    });
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn compact_editor_autosaves_and_guards_empty_titles() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(dir.path(), true, today_date()).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let original = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(20.), px(80.)), cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.replace_all("Updated", w, cx));
    })
    .unwrap();
    app.run_until_parked();
    app.executor()
        .advance_clock(std::time::Duration::from_millis(650));
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap()[0].title, "Updated");
    win.update(&mut app, |b, w, cx| {
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.set_value("", w, cx));
        b.save_details(cx);
        assert!(b.panel.is_some());
        assert!(b.error.is_some());
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |field, cx| field.set_value("Finished", w, cx));
        b.save_details(cx);
        assert!(b.panel.is_none());
    })
    .unwrap();
    assert_eq!(store::load(&db).unwrap()[0].title, "Finished");
    win.update(&mut app, |b, _, cx| b.undo_last(cx)).unwrap();
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap()[0].title, original);
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn task_without_board_keeps_edits_and_independent_deadline() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Arc::new(store::open(root.path(), false, today).unwrap());
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    let at = point(px(20.), px(40.));
    let inbox = Placement::new(Horizon::Inbox, today);
    win.update(&mut app, |b, w, cx| {
        b.add_at(inbox, at, w, cx);
        let Some(Panel::Task(task)) = &b.panel else {
            panic!()
        };
        task.title.update(cx, |f, cx| f.set_value("Draft", w, cx));
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        let id = b.items[0].id;
        assert_eq!(b.item(id).project, None);
        b.open(Panel::Inspect(id, None), at, cx);
        b.prepare_details(w, cx);
        b.active_editor()
            .unwrap()
            .title
            .update(cx, |f, cx| f.set_value("Final title", w, cx));
        b.edit_field(Field::Deadline(id), at, w, cx);
        let Some(Panel::Field(_, input)) = &b.panel else {
            panic!()
        };
        input.update(cx, |f, cx| f.set_value(today.to_string(), w, cx));
        b.save(cx);
    })
    .unwrap();
    app.run_until_parked();
    win.update(&mut app, |b, w, cx| {
        b.prepare_details(w, cx);
        let id = b.items[0].id;
        let title = b.active_editor().unwrap().title.clone();
        b.open_when(id, at, w, cx);
        assert!(b.inspector.is_some());
        assert_eq!(title.read(cx).value().as_ref(), "Final title");
    })
    .unwrap();
    app.update_window(win.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    win.update(&mut app, |b, w, cx| {
        b.panel = None;
        b.prepare_details(w, cx);
        assert!(matches!(b.panel, Some(Panel::Inspect(_, Some(_)))));
        assert!(b.inspector.is_none());
    })
    .unwrap();
    let saved = store::load(&db).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].title, "Final title");
    assert_eq!(saved[0].deadline, Some(today));
    assert_eq!(saved[0].project, None);
    assert!(inbox.matches(&saved[0]));
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn closing_during_autosave_keeps_latest_text_and_one_undo() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(store::open(dir.path(), true, today_date()).unwrap());
    let items = store::load(&db).unwrap();
    let id = items[0].id;
    let original = items[0].title.clone();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db.clone(), items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(10.), px(10.)), cx);
        b.prepare_details(w, cx);
        let title = b.active_editor().unwrap().title.clone();
        title.update(cx, |f, cx| f.set_value("In flight", w, cx));
        b.start_autosave(cx);
        title.update(cx, |f, cx| f.set_value("Latest", w, cx));
        b.save_details(cx);
        assert!(b.panel.is_none());
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap()[0].title, "Latest");
    win.update(&mut app, |b, _, cx| {
        assert_eq!(b.undo.len(), 1);
        b.undo_last(cx);
    })
    .unwrap();
    app.run_until_parked();
    assert_eq!(store::load(&db).unwrap()[0].title, original);
}
