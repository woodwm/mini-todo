use super::*;
use crate::application::document::DocumentSave;

pub(super) type Continuation = Box<dyn FnOnce(&mut Board, &mut Window, &mut Context<Board>)>;

enum Save<T> {
    Document(Arc<DocumentSave>),
    Note(Box<T>, Placement, String),
}

impl Board {
    // A mouse-down outside an input can start a flush before its click
    // identifies the destination. Retain the action until the last write lands.
    pub(super) fn flush_before(
        &mut self,
        cx: &mut Context<Self>,
        resume: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        self.flush_with(cx, (), move |b, w, cx, ()| resume(b, w, cx))
            .is_some()
    }

    pub(super) fn flush_with<T: 'static>(
        &mut self,
        cx: &mut Context<Self>,
        value: T,
        resume: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>, T) + 'static,
    ) -> Option<T> {
        if self.operations.continuation.is_some() {
            self.operations.continuation = Some(Box::new(move |b, w, cx| resume(b, w, cx, value)));
            return None;
        }
        if self.busy() {
            return None;
        }
        let save = match self.take_document_save(cx) {
            Err(()) => return None,
            Ok(Some(save)) => Save::Document(save),
            Ok(None) => {
                let Some((place, field)) = &self.editors.note_editor else {
                    return Some(value);
                };
                let old = self.period_notes.get(place).cloned().unwrap_or_default();
                let new = field.read(cx).value().trim().replace(['\r', '\n'], " ");
                if old == new {
                    self.editors.note_editor = None;
                    cx.notify();
                    return Some(value);
                }
                if let Err(message) = crate::application::document::note_text(&new) {
                    self.error = Some(message.into());
                    cx.notify();
                    return None;
                }
                let command = PreparedCommand::new(
                    Change::PeriodNote(*place, old, new.clone()),
                    &self.items,
                    &self.projects,
                    today_date(),
                );
                Save::Note(Box::new(command), *place, new)
            }
        };
        self.operations.continuation = Some(Box::new(move |b, w, cx| resume(b, w, cx, value)));
        self.operations.start();
        cx.notify();
        let db = self.db.clone();
        let window = self.window;
        let job = cx.background_executor().spawn(async move {
            match save {
                Save::Document(save) => {
                    let _ = db.persist(&save);
                    Save::Document(save)
                }
                Save::Note(command, key, text) => {
                    Save::Note(Box::new(db.execute(*command)), key, text)
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = this.update(cx, |b, cx| {
                    b.operations.finish();
                    let Some(resume) = b.operations.continuation.take() else {
                        return;
                    };
                    cx.notify();
                    match result {
                        Save::Document(save) => {
                            if !b.finish_save(&save, cx) {
                                return;
                            }
                        }
                        Save::Note(result, key, text) => {
                            let saved = match *result {
                                Ok(saved) => saved,
                                Err(e) => {
                                    b.record_problem(
                                        crate::report::Operation::SaveNote,
                                        Some(e.kind()),
                                    );
                                    b.error = Some(format!("Could not save note: {e}"));
                                    return;
                                }
                            };
                            b.commands
                                .apply_at(saved, local_time(), &mut b.items, &mut b.projects);
                            if text.is_empty() {
                                b.period_notes.remove(&key);
                            } else {
                                b.period_notes.insert(key, text);
                            }
                            b.error = None;
                        }
                    }
                    // Input can change while SQLite is busy. Re-read before
                    // closing the editor, even if the user reverted an edit.
                    b.continue_after_edits(w, cx, resume);
                });
            });
        })
        .detach();
        None
    }

    fn continue_after_edits(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        action: Continuation,
    ) {
        if let Some(action) = self.flush_with(cx, action, |b, w, cx, action| action(b, w, cx)) {
            action(self, w, cx);
        }
    }
}
