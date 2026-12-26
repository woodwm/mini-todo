//! The window's top row: the window buttons and the toolbar in one.
use super::*;
use gpui_kit::component::TitleBar;

/// Whether the toolbar uses smaller text and spacing.
pub(super) fn is_narrow(w: &Window) -> bool {
    view_size(w).width < px(580.)
}

/// The padding at both ends of the row.
fn edge(w: &Window) -> Pixels {
    if is_narrow(w) { px(8.) } else { px(20.) }
}

/// What comes before the first control. macOS keeps room for the traffic lights,
/// which full screen hides.
fn start_padding(w: &Window) -> Pixels {
    if !cfg!(target_os = "macos") {
        px(8.)
    } else if w.is_fullscreen() && !cfg!(feature = "windows-preview") {
        edge(w)
    } else {
        px(80.)
    }
}

/// The toolbar's width from which Search and Undo have labels, and Go to date.
const LABELS_FROM: Pixels = px(730.);
pub(super) const DATE_LABEL_FROM: Pixels = px(620.);

/// The width left for the toolbar, which decides what keeps its label.
pub(super) fn room(w: &Window) -> Pixels {
    // Three window buttons of `TitleBar`'s own width.
    let buttons = if cfg!(target_os = "windows")
        || cfg!(target_os = "linux") && matches!(w.window_decorations(), Decorations::Client { .. })
    {
        px(102.)
    } else {
        px(0.)
    };
    #[cfg(windows_menu)]
    let menu = windows::BUTTON_WIDTH;
    #[cfg(not(windows_menu))]
    let menu = px(0.);
    view_size(w).width - start_padding(w) - buttons - menu
}

fn bar(p: Palette, w: &Window) -> TitleBar {
    TitleBar::new()
        .h(TITLE_ROW)
        .pl(start_padding(w))
        .bg(p.paper)
        .border_color(p.line)
        .text_color(p.ink)
        .text_body()
        // Linux's Close button would otherwise remove the window without asking
        // about unsaved work.
        .on_close_window(|_, w, cx| w.dispatch_action(Box::new(crate::Quit), cx))
}

/// Keeps a press on these controls from moving or zooming the window. `blocked`
/// keeps it from the controls too.
fn controls(group: Div, blocked: bool) -> Div {
    group
        .relative()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(blocked, |s| s.child(div().absolute().inset_0().occlude()))
}

impl Board {
    pub(super) fn title_row(
        &self,
        sidebar_visible: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = div()
            .debug_selector(|| "title-row".into())
            .flex()
            .items_center()
            .gap_2()
            // Out of the flow, so that long names shrink instead of widening the row.
            .absolute()
            .inset_0()
            .pr(edge(window));
        #[cfg(windows_menu)]
        let row = row.child(self.windows_menu_bar(p, window, cx));
        let blocked = self.holds_presses(cx) || self.editors.inspector().is_some();
        let row = match &self.editors.full {
            Some((id, d)) => {
                let (back, name, buttons) = self.document_bar(self.item(*id), d, p, window, cx);
                row.child(controls(div().flex_shrink_0().child(back), blocked))
                    .child(
                        name.debug_selector(|| "title-space".into())
                            .flex_1()
                            .min_w(px(24.)),
                    )
                    .child(controls(buttons.flex_shrink_0(), blocked))
            }
            None => self.toolbar(row, blocked, sidebar_visible, p, window, cx),
        };
        bar(p, window).child(row).into_any_element()
    }

    fn toolbar(
        &self,
        row: Div,
        blocked: bool,
        sidebar_visible: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let room = room(window);
        let pages = self
            .navigation(p, window, cx)
            .relative()
            .map(|s| match self.editors.panel() {
                Some(panel @ Panel::Pages) => s.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(relative(1.))
                        .child(self.popover(panel, p, window, cx)),
                ),
                _ => s,
            });
        let search = div()
            .relative()
            .child(self.search_button(room < LABELS_FROM, p, cx))
            .map(|s| match self.editors.panel() {
                Some(panel @ Panel::Search(None, _)) => s.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(relative(1.))
                        .child(self.popover(panel, p, window, cx)),
                ),
                _ => s,
            });
        // The name of the page shortens before any button does.
        let pages = div()
            .flex()
            .min_w_0()
            .when(sidebar_visible, |s| s.flex_shrink_0())
            .child(pages);
        row.child(controls(pages, blocked))
            .when(sidebar_visible, |s| {
                s.child(
                    div()
                        .id("page-title")
                        .debug_selector(|| "page-title".into())
                        .role(Role::Heading)
                        .aria_label(self.page_label())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_title()
                        .min_w_0()
                        .truncate()
                        .child(self.page_label()),
                )
            })
            .when(!matches!(self.page, Page::Settings | Page::Trash), |s| {
                let button = self.go_to_date_button(p, window, cx);
                s.child(controls(div().flex_shrink_0().child(button), blocked))
            })
            .when(self.demo, |s| {
                s.child(
                    div()
                        .debug_selector(|| "header-demo".into())
                        .flex_shrink_0()
                        .text_caption()
                        .text_color(p.muted)
                        .bg(p.wash)
                        .px_2()
                        .rounded_md()
                        .child("Demo"),
                )
            })
            .child(
                div()
                    .debug_selector(|| "title-space".into())
                    .flex_1()
                    .min_w(px(24.))
                    .h_full(),
            )
            .child(controls(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(search)
                    .child(self.undo_button(p, window, cx))
                    .child(self.new_button(room < px(440.), p, cx)),
                blocked,
            ))
    }

    /// The top row of a page without the toolbar: the window's title, and the
    /// menu button where `menus`.
    pub(super) fn window_row(
        &self,
        menus: bool,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            // Out of the flow, so that long names shrink instead of widening the row.
            .absolute()
            .inset_0()
            .pr(edge(window));
        #[cfg(windows_menu)]
        let row = row.when(menus, |s| s.child(self.windows_menu_bar(p, window, cx)));
        #[cfg(not(windows_menu))]
        let _ = (menus, cx);
        let title = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(p.muted)
            .child(if self.demo {
                launch::Profile::Demo.window_title()
            } else {
                launch::Profile::Personal.window_title()
            });
        bar(p, window).child(row.child(title)).into_any_element()
    }

    fn undo_button(&self, p: Palette, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("undo")
            .map(|el| {
                if self.planner.can_undo() {
                    ui::keyboard_control(el, p)
                        .role(Role::Button)
                        .aria_label("Undo history")
                        .tooltip(planning::hint(shortcuts::UNDO_HINT))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.wash))
                        .on_click(cx.listener(|this, _, w, cx| this.show_history(w, cx)))
                } else {
                    el.role(Role::Label)
                        .aria_label("Undo unavailable")
                        .aria_value("Undo unavailable")
                        .tooltip(planning::hint("Nothing to undo"))
                        .opacity(0.45)
                }
            })
            .py_1()
            .rounded_md()
            .text_color(p.muted)
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .child(icon("undo-2", p.muted))
            .when(room(window) >= LABELS_FROM, |s| {
                s.child("Undo").when(self.planner.can_undo(), |s| {
                    s.child(icon("chevron-down", p.muted).size(px(12.)))
                })
            })
            .debug_selector(|| "undo-history".into())
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn title_row_controls_fit_at_every_width() {
    for demo in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let db = Workspace::open(root.path(), demo, today_date()).unwrap();
        let (items, mut projects) = db.read_snapshot(true).unwrap();
        // The longest toolbar has a board's long name.
        let long = projects.first_mut().map(|project| {
            project.name = "Quarterly planning and review of the research programme".into();
            project.id
        });
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut board = Board::new(db, items, projects, demo, w, cx);
            if let Some(id) = long {
                board.page = Page::Project(id);
            }
            board
        });
        for width in [
            480., 560., 620., 700., 719., 720., 800., 840., 899., 900., 1000., 1180.,
        ] {
            cx.simulate_resize(size(px(width), px(680.)));
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let mut shown = [
                "header-toggle",
                "header-pages",
                "page-title",
                "go-to-date",
                "header-demo",
                "title-space",
                "header-search",
                "undo-history",
                "header-new-task",
            ]
            .into_iter()
            .filter_map(|name| cx.debug_bounds(name).map(|b| (name, b)))
            .collect::<Vec<_>>();
            assert!(cx.debug_bounds("header-demo").is_some() == demo);
            shown.sort_by(|a, b| a.1.left().partial_cmp(&b.1.left()).unwrap());
            assert!(shown[0].1.left() >= px(80.), "{width}: {shown:?}");
            for pair in shown.windows(2) {
                assert!(pair[0].1.right() <= pair[1].1.left(), "{width}: {pair:?}");
            }
            for (name, bounds) in &shown {
                assert!(
                    bounds.top() >= px(0.)
                        && bounds.bottom() <= TITLE_ROW
                        && bounds.right() <= px(width),
                    "{name} at {width}: {bounds:?}"
                );
            }
            let space = cx.debug_bounds("title-space").unwrap();
            assert!(space.size.width >= px(24.), "{width}: {space:?}");
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn full_editor_takes_the_toolbars_place_in_the_title_row() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let id = items[0].id;
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(1180.), px(680.)));
    draw(cx);
    let row = cx.debug_bounds("title-row").unwrap();
    board.update(cx, |b, cx| {
        b.open(Panel::Inspect(id, None), point(px(12.), px(60.)), cx)
    });
    draw(cx);
    draw(cx);
    let expand = cx.debug_bounds("expand-document").unwrap();
    cx.simulate_click(expand.center(), Modifiers::default());
    for width in [1180., 480.] {
        cx.simulate_resize(size(px(width), px(680.)));
        draw(cx);
        assert!(cx.debug_bounds("header-new-task").is_none());
        let bar = cx.debug_bounds("title-row").unwrap();
        assert_eq!((bar.top(), bar.size.height), (row.top(), row.size.height));
        let back = cx.debug_bounds("document-back").unwrap();
        let more = cx.debug_bounds("document-more").unwrap();
        assert!(back.left() >= px(80.) && back.bottom() <= TITLE_ROW);
        assert!(more.right() <= px(width) && more.bottom() <= TITLE_ROW);
        assert!(cx.debug_bounds("title-space").unwrap().size.width >= px(24.));
        assert!(cx.debug_bounds("document-title-area").unwrap().top() >= TITLE_ROW);
    }
    let back = cx.debug_bounds("document-back").unwrap();
    cx.simulate_click(back.center(), Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("header-new-task").is_some());
}
