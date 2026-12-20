use super::*;
use gpui_kit::component::input::{Textarea, TextareaState};

pub(super) struct Editor {
    title: Entity<InputState>,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    editing_tags: bool,
}

fn normalize_tags(value: &str) -> String {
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
        let Some(Panel::Inspect(id, None)) = self.panel else {
            return;
        };
        let item = self.item(id);
        let title = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Task title")
                .default_value(item.title.clone())
        });
        let notes = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(4, 8)
                .placeholder("Add context, links or next steps…")
                .default_value(item.notes.clone())
        });
        let tags = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("#work, #calls, #errands")
                .default_value(display_tags(&item.tags))
        });
        for field in [&title, &tags] {
            cx.subscribe_in(field, w, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_details(cx)
                }
                cx.notify()
            })
            .detach();
        }
        cx.subscribe_in(&notes, w, |_, _, _: &InputEvent, _, cx| cx.notify())
            .detach();
        self.panel = Some(Panel::Inspect(
            id,
            Some(Editor {
                title,
                notes,
                tags,
                editing_tags: false,
            }),
        ));
    }

    pub(super) fn details_changed(&self, cx: &Context<Self>) -> bool {
        let Some(Panel::Inspect(id, Some(d))) = &self.panel else {
            return false;
        };
        let item = self.item(*id);
        d.title.read(cx).value().as_ref() != item.title
            || d.notes.read(cx).value().as_ref() != item.notes
            || d.tags.read(cx).value().as_ref() != display_tags(&item.tags)
    }

    fn save_details(&mut self, cx: &mut Context<Self>) {
        let Some(Panel::Inspect(id, Some(d))) = &self.panel else {
            return;
        };
        let title = d.title.read(cx).value().trim().to_owned();
        if title.is_empty() || !self.details_changed(cx) {
            return;
        }
        self.write(
            Change::Details(
                *id,
                title,
                d.notes.read(cx).value().to_string(),
                normalize_tags(&d.tags.read(cx).value()),
            ),
            cx,
        )
    }

    fn edit_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Panel::Inspect(_, Some(d))) = &mut self.panel {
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
                            if let Some(Panel::Inspect(_, Some(d))) = &mut this.panel {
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

    pub(super) fn detail_fields(
        &self,
        d: &Editor,
        item: &Item,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = |text: &'static str| {
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.muted)
                .child(text)
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label("Title"))
            .child(Input::new(&d.title).disabled(self.busy))
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted)
                    .child(self.item_details(item)),
            )
            .child(label("Notes"))
            .child(Textarea::new(&d.notes).disabled(self.busy))
            .child(self.tag_controls(d, p, cx))
            .when(self.details_changed(cx), |s| {
                let invalid = d.title.read(cx).value().trim().is_empty();
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(self.action("Cancel", p, cx, |this, w, cx| {
                            if !this.busy {
                                this.panel = None;
                                this.focus.focus(w, cx);
                                cx.notify()
                            }
                        }))
                        .when(invalid, |s| {
                            s.child(div().text_sm().text_color(p.accent).child("Enter a title"))
                        })
                        .when(!invalid, |s| {
                            s.child(
                                self.action("Save changes", p, cx, |this, _, cx| {
                                    this.save_details(cx)
                                })
                                .bg(p.ink)
                                .text_color(p.paper)
                                .hover(move |s| s.bg(p.accent)),
                            )
                        }),
                )
            })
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
