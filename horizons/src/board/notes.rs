use super::*;

impl Board {
    /// Show the saved text of a period. Empty text removes the note.
    pub(super) fn show_period_note(&mut self, period: Placement, text: String) {
        if text.is_empty() {
            self.period_notes.remove(&period);
        } else {
            self.period_notes.insert(period, text);
        }
    }

    fn editing_note(&self, place: Placement) -> Option<&Entity<InputState>> {
        self.editors
            .note_editor
            .as_ref()
            .filter(|(key, _)| *key == place.period_start())
            .map(|(_, field)| field)
    }

    pub(super) fn has_note(&self, place: Placement) -> bool {
        self.editing_note(place).is_some() || self.period_notes.contains_key(&place.period_start())
    }

    fn edit_note(&mut self, place: Placement, w: &mut Window, cx: &mut Context<Self>) {
        if !self.flush_before(cx, move |b, w, cx| b.edit_note(place, w, cx)) {
            return;
        }
        let place = place.period_start();
        let text = self.period_notes.get(&place).cloned().unwrap_or_default();
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(text)
                .placeholder(if place.lane == Horizon::Week {
                    "Week note"
                } else {
                    "Month note"
                })
        });
        cx.subscribe_in(&field, w, |b, field, event: &InputEvent, w, cx| {
            if b.editors
                .note_editor
                .as_ref()
                .is_none_or(|(_, active)| active != field)
            {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => {
                    if b.flush_before(cx, |b, w, cx| b.focus.focus(w, cx)) {
                        b.focus.focus(w, cx);
                    }
                }
                InputEvent::Blur if !b.busy() => {
                    b.flush_before(cx, |_, _, _| {});
                }
                _ => {}
            }
        })
        .detach();
        field.update(cx, |input, cx| input.focus(w, cx));
        self.editors.note_editor = Some((place, field));
        cx.notify();
    }

    pub(super) fn note_pencil(&self, place: Placement, p: Palette, cx: &mut Context<Self>) -> Div {
        let label = match (place.lane, self.has_note(place)) {
            (Horizon::Week, false) => "Add week note",
            (Horizon::Month, false) => "Add month note",
            _ => "Edit note",
        };
        div().flex_shrink_0().child(
            div()
                .id(SharedString::from(format!(
                    "note-pencil-{:?}-{}",
                    place.lane, place.date
                )))
                .debug_selector(|| format!("note-pencil-{:?}-{}", place.lane, place.date))
                .role(Role::Button)
                .aria_label(format!("{label}, {}", place.lane.subtitle(place.date)))
                .tab_index(0)
                // Shown when focused, as it is under the pointer.
                .focus_visible(move |s| s.opacity(1.).bg(p.wash).text_color(p.accent))
                .size(px(20.))
                .text_center()
                .line_height(px(20.))
                // Own size: a glyph used as an icon.
                .text_size(px(15.))
                .text_color(p.muted)
                .opacity(0.)
                .group_hover("period-header", |s| s.opacity(1.))
                .hover(move |s| s.text_color(p.accent))
                .cursor_pointer()
                .tooltip(planning::hint(label))
                .child("✎")
                .on_click(cx.listener(move |b, _, w, cx| {
                    cx.stop_propagation();
                    b.edit_note(place, w, cx);
                })),
        )
    }

    pub(super) fn note_line(&self, place: Placement, p: Palette, cx: &mut Context<Self>) -> Div {
        let place = place.period_start();
        let line = div()
            .min_w_0()
            .text_detail()
            .line_height(px(20.))
            .text_color(p.ink);
        if let Some(field) = self.editing_note(place) {
            return line.child(
                div()
                    .id(SharedString::from(format!(
                        "note-input-{:?}-{}",
                        place.lane, place.date
                    )))
                    .debug_selector(|| format!("note-input-{:?}-{}", place.lane, place.date))
                    .cursor_text()
                    .border_b_1()
                    .border_color(p.accent)
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_mouse_down_out(cx.listener(move |b, event: &MouseDownEvent, _, cx| {
                        if b.menu_click(event) {
                            return;
                        }
                        if b.editing_note(place).is_some() && !b.busy() {
                            b.flush_before(cx, |_, _, _| {});
                        }
                    }))
                    .child(
                        Input::new(field)
                            .appearance(false)
                            .bordered(false)
                            .h(px(20.))
                            .text_detail(),
                    ),
            );
        }
        let Some(text) = self.period_notes.get(&place) else {
            return line;
        };
        line.child(
            div()
                .id(SharedString::from(format!(
                    "note-text-{:?}-{}",
                    place.lane, place.date
                )))
                .debug_selector(|| format!("note-text-{:?}-{}", place.lane, place.date))
                // Readable only: the pencil beside it edits the note.
                .role(Role::Label)
                .aria_label(text.clone())
                .aria_value(text.clone())
                .truncate()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .hover(move |s| s.text_color(p.accent))
                .child(text.clone())
                .on_click(cx.listener(move |b, _, w, cx| {
                    cx.stop_propagation();
                    b.edit_note(place, w, cx);
                })),
        )
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn inline_note_preserves_navigation_and_undo() {
    let root = tempfile::tempdir().unwrap();
    let day = "2026-02-23".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db.clone(), vec![], vec![], false, w, cx));
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.guide = false;
            b.selected = day;
            b.page = Page::Month;
            cx.notify();
        })
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    };
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let at = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    };
    draw(cx);
    click("note-pencil-Week-2026-02-23", cx);
    assert!(cx.debug_bounds("note-input-Week-2026-02-23").is_some());
    let type_text = |text: &'static str, cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            let input = board
                .read(cx)
                .editors
                .note_editor
                .as_ref()
                .unwrap()
                .1
                .clone();
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |field, cx| field.set_value(text, w, cx));
        });
        draw(cx);
    };
    cx.simulate_keystrokes("w 1");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        assert!(
            board.read(cx).editors.note_editor.is_none(),
            "editor still open {:?}",
            board.read(cx).error
        )
    });
    draw(cx);
    let key = Placement::new(Horizon::Week, day);
    assert_eq!(db.load_period_notes().unwrap()[&key], "w1");
    cx.update(|_, cx| assert!(board.read(cx).page == Page::Month));
    click("note-text-Week-2026-02-23", cx);
    type_text("", cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(db.load_period_notes().unwrap().is_empty());
    cx.simulate_keystrokes("cmd-z");
    draw(cx);
    assert_eq!(db.load_period_notes().unwrap()[&key], "w1");
    click("note-text-Week-2026-02-23", cx);
    type_text("Teaching Week 1", cx);
    click("note-pencil-Month-2026-02-23", cx);
    assert_eq!(db.load_period_notes().unwrap()[&key], "Teaching Week 1");
    type_text("Semester starts", cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    let month = Placement::new(Horizon::Month, day).period_start();
    assert_eq!(db.load_period_notes().unwrap()[&month], "Semester starts");
    click("note-text-Month-2026-02-01", cx);
    type_text("Discard this", cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(db.load_period_notes().unwrap()[&month], "Semester starts");
    assert!(db.load().unwrap().is_empty());
}
