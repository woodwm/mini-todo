use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

const COLUMN_GAP: Pixels = px(12.);
const MIN_COLUMN_WIDTH: Pixels = px(186.);
mod layout;
use crate::domain::{Column, Step, workflow};
use layout::ChooserLayout;

const STYLES: [(&str, u32); 6] = [
    ("▢", 0x888888),
    ("◇", 0x9876cf),
    ("↗", 0xd16b46),
    ("▤", 0x448cca),
    ("✳", 0x499973),
    ("✈", 0xc18a37),
];

#[derive(Default)]
pub(super) struct Draft {
    style: usize,
    steps: Vec<Step>,
    columns: Vec<Column>,
    dated: bool,
    saving_template: bool,
    source: String,
    selected: Option<usize>,
    preview_scroll: ScrollHandle,
}

fn starter(style: usize) -> Vec<Step> {
    use Horizon::*;
    let titles = match style {
        1 => [
            "Submit manuscript",
            "Complete experiments",
            "Finalise methodology",
            "Collect data",
            "Analyse results",
            "Draft introduction",
        ],
        2 => [
            "Launch project",
            "Prepare release",
            "Define scope",
            "Build prototype",
            "Test with users",
            "Publish release notes",
        ],
        3 => [
            "Complete course",
            "Finish first module",
            "Choose study sessions",
            "Read first chapter",
            "Practise exercises",
            "Review progress",
        ],
        4 => [
            "Reach a personal goal",
            "Define a milestone",
            "Choose a habit",
            "Set a weekly target",
            "Review progress",
            "Plan next milestone",
        ],
        5 => [
            "Take a trip",
            "Arrange travel",
            "Check travel documents",
            "Book transport",
            "Plan itinerary",
            "Make a packing list",
        ],
        _ => return Vec::new(),
    };
    titles
        .into_iter()
        .zip([
            (Year, None),
            (Month, Some(0)),
            (Week, Some(1)),
            (Inbox, Some(1)),
            (Inbox, Some(0)),
            (Inbox, Some(0)),
        ])
        .enumerate()
        .map(|(i, (title, (lane, parent)))| Step {
            column: match style {
                1 => [0, 1, 0, 1, 1, 2][i],
                2 => [0, 0, 1, 1, 2, 0][i],
                3 => [0, 1, 0, 1, 2, 2][i],
                4 => [0, 1, 1, 2, 2, 0][i],
                5 => [0, 1, 1, 1, 0, 0][i],
                _ => 0,
            },
            title: title.into(),
            lane,
            parent,
        })
        .collect()
}

impl Draft {
    fn selected_template(&self) -> Option<usize> {
        // A fresh draft defaults to Blank. A copied board has a source but no selection.
        if self.saving_template {
            None
        } else {
            self.selected
                .or_else(|| self.source.is_empty().then_some(0))
        }
    }

    fn layout(&self) -> Vec<Column> {
        if self.columns.is_empty() {
            workflow(self.style)
        } else {
            self.columns.clone()
        }
    }
    fn planned_steps(&self) -> Vec<Step> {
        let mut steps = self.steps.clone();
        if !self.dated && !self.saving_template {
            for step in &mut steps {
                step.lane = Horizon::Inbox;
            }
        }
        steps
    }
    // Preview IDs are local to the read-only board. Step links use the same indices as creation.
    fn preview(&self, day: NaiveDate) -> Vec<Item> {
        let steps = self.planned_steps();
        let mut totals = vec![0; steps.len()];
        for parent in steps.iter().filter_map(|step| step.parent) {
            totals[parent] += 1;
        }
        steps
            .into_iter()
            .enumerate()
            .map(|(index, step)| Item {
                priority: false,
                completed_on: None,
                notes: String::new(),
                tags: String::new(),
                id: index as i64,
                title: step.title,
                lane: step.lane,
                period: step.lane.start(day),
                column: Some(step.column),
                parent: step.parent.map(|i| i as i64),
                progress: (0, totals[index]),
                project: None,
                deadline: None,
                done: false,
                schedule: Schedule::default(),
            })
            .collect()
    }
}

impl Board {
    pub(super) fn badge(&self, id: i64) -> Div {
        let style = self.planner.project(id).map_or(0, |b| b.style);
        let (icon, color) = STYLES[style % STYLES.len()];
        div().text_color(rgb(color)).child(icon)
    }

    pub(super) fn start_board(&mut self, title: String, cx: &mut Context<Self>) {
        let Some(Panel::NewBoard(_, draft)) = &self.editors.panel else {
            return;
        };
        let mut steps = draft.planned_steps();
        let board = Project {
            id: Workspace::new_id(),
            name: title,
            style: draft.style,
            columns: draft.layout(),
            archived: false,
            favourite: false,
            template: if draft.saving_template {
                Some(std::mem::take(&mut steps))
            } else {
                None
            },
        };
        self.write(Change::Start(board, steps, today_date()), cx);
    }

    fn copy_board(&mut self, id: i64, template: bool, w: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter(|i| i.project == Some(id))
            .collect();
        let indices: std::collections::HashMap<_, _> = items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.id, i))
            .collect();
        let draft = Draft {
            style: self.planner.project(id).unwrap().style,
            source: self.project_name(id).to_owned(),
            columns: self.project(id).columns.clone(),
            selected: None,
            preview_scroll: ScrollHandle::default(),
            saving_template: template,
            dated: false,
            steps: items
                .iter()
                .map(|i| Step {
                    title: i.title.clone(),
                    column: i.column.unwrap_or(0),
                    lane: i.lane,
                    parent: i.parent.and_then(|pid| indices.get(&pid).copied()),
                })
                .collect(),
        };
        let name = format!(
            "{} {}",
            self.project_name(id),
            if template { "template" } else { "copy" }
        );
        self.new_board(name, draft, self.position, w, cx);
    }

    pub(super) fn board_menu(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        let b = self.planner.project(id).unwrap();
        let (fav, archived) = (b.favourite, b.archived);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.action(
                if self.horizon_lists.contains(&id) {
                    "Group list by column"
                } else {
                    "Group list by horizon"
                },
                p,
                cx,
                move |this, w, cx| {
                    if this.busy() {
                        return;
                    }
                    if !this.horizon_lists.remove(&id) {
                        this.horizon_lists.insert(id);
                    }
                    this.lists.insert(id);
                    this.drafts.adding_card = None;
                    this.editors.panel = None;
                    this.focus.focus(w, cx);
                    cx.notify();
                },
            ))
            .child(self.action("Rename board", p, cx, move |this, w, cx| {
                this.edit_field(Field::BoardName(id), this.position, w, cx)
            }))
            .child(self.action(
                if fav { "Remove favourite" } else { "Favourite" },
                p,
                cx,
                move |this, _, cx| this.write(Change::Organise(id, !fav, archived), cx),
            ))
            .child(self.action("Duplicate board", p, cx, move |this, w, cx| {
                this.copy_board(id, false, w, cx)
            }))
            .when(
                self.planner.items().iter().any(|i| i.project == Some(id)),
                |s| {
                    s.child(self.action("Save as template…", p, cx, move |this, w, cx| {
                        this.copy_board(id, true, w, cx)
                    }))
                },
            )
            .child(self.action(
                if archived {
                    "Restore board"
                } else {
                    "Archive board"
                },
                p,
                cx,
                move |this, _, cx| this.write(Change::Organise(id, fav, !archived), cx),
            ))
            .child(self.action("Delete board", p, cx, move |this, _, cx| {
                this.open(Panel::ConfirmBoard(id), this.position, cx)
            }))
    }

    fn template_options(&self, draft: &Draft, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let builtins = [
            "Blank", "Research", "Launch", "Learning", "Personal", "Travel",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, label)| (label.to_string(), i, None));
        let saved = self
            .planner
            .projects()
            .iter()
            .filter(|b| b.template.is_some())
            .map(|b| (b.name.clone(), b.style, Some(b.id)));
        ui::segments(p)
            .id("templates")
            .flex_wrap()
            .max_h(px(62.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .children(
                builtins
                    .chain(saved)
                    .enumerate()
                    .map(|(index, (label, style, id))| {
                        let selected = draft.selected_template() == Some(index);
                        let (icon, color) = STYLES[style % STYLES.len()];
                        div()
                            .id(("template", index))
                            .role(Role::Button)
                            .map(|el| ui::keyboard_control(el, p))
                            .aria_label(format!("Template · {label}"))
                            .aria_toggled(if selected {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .debug_selector(move || format!("template-{index}"))
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_3()
                            .h(px(28.))
                            .text_body()
                            .max_w(px(220.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.text_color(p.accent))
                            .when(selected, |s| s.bg(p.paper).text_color(p.accent))
                            .child(div().text_color(rgb(color)).child(icon))
                            .child(div().min_w_0().truncate().child(label.clone()))
                            // A click leaves focus in the name field.
                            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.busy() {
                                    return;
                                }
                                let saved = id.map(|id| this.project(id));
                                let chosen = Draft {
                                    style,
                                    source: label.clone(),
                                    selected: Some(index),
                                    columns: saved
                                        .map(|b| b.columns.clone())
                                        .unwrap_or_else(|| workflow(style)),
                                    steps: saved
                                        .and_then(|b| b.template.clone())
                                        .unwrap_or_else(|| starter(style)),

                                    ..Default::default()
                                };
                                if let Some(Panel::NewBoard(_, draft)) = &mut this.editors.panel {
                                    *draft = Draft {
                                        dated: draft.dated,
                                        ..chosen
                                    };
                                }
                                cx.notify()
                            }))
                    }),
            )
    }

    fn board_preview(&self, draft: &Draft, columns: &[Column], width: Pixels, p: Palette) -> Div {
        let items = draft.preview(today_date());
        // Give the hint its own slot beside the real column in a blank preview.
        let blank = draft.selected_template() == Some(0);
        let slots = if blank { 2 } else { columns.len().max(1) } as f32;
        let gaps = COLUMN_GAP * (slots - 1.);
        let card_width = ((width - gaps) / slots).clamp(MIN_COLUMN_WIDTH, px(290.));
        let overflow = width < MIN_COLUMN_WIDTH * slots + gaps;
        let grid = div()
            .id(("preview", draft.selected.unwrap_or(usize::MAX)))
            .debug_selector(|| "board-preview".into())
            .size_full()
            .flex()
            .when(blank && !overflow, |s| s.justify_center())
            .gap(COLUMN_GAP)
            .track_scroll(&draft.preview_scroll)
            .when(overflow, |s| s.pb_3())
            .overflow_x_scroll()
            .children(columns.iter().map(|column| {
                let cards = items.iter().filter(|i| i.column == Some(column.id));
                let count = cards.clone().count();
                let stack = div()
                    .flex()
                    .flex_col()
                    .w(card_width)
                    .flex_shrink_0()
                    .bg(p.wash)
                    .rounded_lg()
                    .p_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .py_1()
                            .mb_2()
                            .child(div().text_color(p.muted).child(if column.collapsed {
                                "▸"
                            } else {
                                "▾"
                            }))
                            .child(Self::column_label(column, count, p)),
                    );
                if column.collapsed {
                    return stack.h(px(54.));
                }
                stack.h_full().child(
                    div()
                        .id(("preview-cards", column.id as u64))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(cards.map(|item| self.preview_card(item, p))),
                )
            }))
            .when(blank, |s| {
                let roomy = width >= px(640.);
                let hint = div()
                    .id("blank-board-hint")
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_body()
                    .text_color(p.muted)
                    .role(Role::Label)
                    .map(|s| {
                        let body = if roomy {
                            "After creating the board, you can rename this column, add more columns and create tasks."
                        } else {
                            "You can rename this column and add more after creating the board."
                        };
                        let name = if roomy {
                            format!("Start with a blank board. {body}")
                        } else {
                            body.to_owned()
                        };
                        s.aria_label(name.clone())
                            .aria_value(name)
                            .when(roomy, |s| {
                                s.child(
                                    div()
                                        .mb_2()
                                        .text_color(p.ink)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Start with a blank board"),
                                )
                            })
                            .child(body)
                    });
                s.child(
                    div()
                        .w(card_width)
                        .flex_shrink_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .px_2()
                        .child(hint),
                )
            });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(grid)
            .when(overflow, |s| {
                s.child(
                    div().absolute().inset_0().child(
                        Scrollbar::horizontal(&draft.preview_scroll)
                            .id("board-preview-scroll")
                            .mode(ScrollbarMode::Always)
                            .viewport_from_layout(),
                    ),
                )
            })
    }

    pub(super) fn chooser(
        &self,
        field: &Entity<InputState>,
        draft: &Draft,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let columns = draft.layout();
        let saving = draft.saving_template;
        let layout = ChooserLayout::new(workspace_size(w), saving);
        let width = layout.width;
        let heading = if saving {
            "Save as template"
        } else {
            "New board"
        };
        let total = draft.steps.len();
        let caption = format!(
            "{}  ·  {} column{}  ·  {} card{}",
            if draft.source.is_empty() {
                "Blank"
            } else {
                &draft.source
            },
            columns.len(),
            if columns.len() == 1 { "" } else { "s" },
            total,
            if total == 1 { "" } else { "s" }
        );
        let undated = !saving && total > 0 && !draft.dated;
        let summary = format!(
            "Preview: {caption}{}",
            if undated { ". No dates yet" } else { "" }
        );
        let stacked = layout.compact && !layout.short;
        let header = div()
            .flex()
            .flex_shrink_0()
            .when(stacked, |s| s.flex_col().gap_1())
            .when(!stacked, |s| s.items_center().gap_3())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(!stacked, |s| s.flex_1())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
                    .when(saving, |s| {
                        s.child(
                            div()
                                .text_detail()
                                .text_color(p.muted)
                                .child("Template name"),
                        )
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .when(stacked, |s| s.w_full())
                    .when(!stacked, |s| {
                        let fraction = if saving && layout.short { 0.4 } else { 0.55 };
                        s.w((width * fraction).min(px(380.)))
                    })
                    .child(ui::named_field(
                        field,
                        if saving {
                            "Template name"
                        } else {
                            "Board name"
                        },
                        self.busy(),
                        p,
                    )),
            );
        let footer = ui::footer(p)
            .flex_shrink_0()
            .when(layout.short, |s| s.pt_1())
            .when(
                !saving && draft.steps.iter().any(|step| !step.lane.undated()),
                |s| {
                    s.child(
                        self.action(
                            if draft.dated {
                                "☑ Use current periods"
                            } else {
                                "☐ Use current periods"
                            },
                            p,
                            cx,
                            |this, _, cx| {
                                if !this.busy() {
                                    if let Some(Panel::NewBoard(_, draft)) = &mut this.editors.panel
                                    {
                                        draft.dated = !draft.dated;
                                    }
                                    cx.notify()
                                }
                            },
                        )
                        .role(Role::CheckBox)
                        .aria_label("Use current periods")
                        .aria_toggled(if draft.dated {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .flex()
                        .items_center()
                        .h(px(28.))
                        .text_detail(),
                    )
                },
            )
            .child(div().flex_1())
            .child(
                ui::secondary("cancel-board", "Cancel", p)
                    .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx))),
            )
            .child(
                ui::primary(
                    "create-board",
                    if saving {
                        "Save template"
                    } else {
                        "Create board"
                    },
                    p,
                )
                .debug_selector(|| "create-board".into())
                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .when(!layout.compact, |s| s.bg(rgba(0x17192266)))
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .id("board-chooser")
                    .role(Role::Dialog)
                    .aria_label(heading)
                    .track_focus(&self.editors.focus.popover(cx))
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .w(width)
                    .h(layout.height)
                    .debug_selector(|| "board-chooser".into())
                    .bg(p.paper)
                    .when(!layout.compact, |s| s.rounded_xl().shadow_lg())
                    .p(layout.padding)
                    .flex()
                    .flex_col()
                    .gap(if layout.short { px(6.) } else { px(12.) })
                    .child(header)
                    .when(!saving, |s| s.child(self.template_options(draft, p, cx)))
                    .child(
                        div()
                            .id("board-preview-summary")
                            .role(Role::Label)
                            .aria_label(summary.clone())
                            .aria_value(summary)
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_detail()
                            .text_color(p.muted)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Preview"))
                            .child(div().min_w_0().truncate().child(caption))
                            .when(undated, |s| {
                                s.child(div().flex_1())
                                    .child(div().flex_shrink_0().child("No dates yet"))
                            }),
                    )
                    .child(self.board_preview(draft, &columns, width - layout.padding * 2., p))
                    .when_some(self.error.clone(), |s, e| {
                        s.child(
                            div()
                                .id("board-chooser-error")
                                .role(Role::Label)
                                .aria_label(e.clone())
                                .aria_value(e.clone())
                                .max_h(px(40.))
                                .overflow_y_scroll()
                                .text_color(p.accent)
                                .text_detail()
                                .child(e),
                        )
                    })
                    .child(footer),
            )
    }
}

#[core::prelude::v1::test]
fn only_the_builtin_blank_template_gets_blank_guidance() {
    let mut draft = Draft::default();
    assert_eq!(draft.selected_template(), Some(0));

    draft.columns = workflow(0);
    draft.source = "Blank".into();
    draft.selected = Some(0);
    assert_eq!(draft.selected_template(), Some(0));

    // Even a saved template named Blank can have one empty column.
    draft.selected = Some(STYLES.len());
    assert_eq!(draft.selected_template(), Some(STYLES.len()));
    draft.selected = None;
    assert_eq!(draft.selected_template(), None);
    draft.saving_template = true;
    assert_eq!(draft.selected_template(), None);
}

#[core::prelude::v1::test]
fn starters_have_local_parents_and_blank_has_no_tasks() {
    assert!(starter(0).is_empty());
    for style in 1..STYLES.len() {
        let items = starter(style);
        assert_eq!(items.len(), 6);
        let columns = workflow(style);
        assert!(
            items
                .iter()
                .all(|item| columns.iter().any(|c| c.id == item.column))
        );
        assert!(items[0].parent.is_none());
        for (index, step) in items.iter().enumerate().skip(1) {
            assert!(step.parent.is_some_and(|i| i < index));
        }
    }
}

pub(crate) fn seed_board_demo(
    db: &Workspace,
    day: NaiveDate,
) -> Result<(), bearing_core::WorkspaceError> {
    let board = Project {
        id: Workspace::new_id(),
        name: "Manuscript".into(),
        style: 1,
        favourite: false,
        archived: false,
        template: None,
        columns: workflow(1),
    };
    let save = |change| db.commit(change);
    let result = save(Change::Start(board, starter(1), day))?;
    if let Some((_, ids)) = result.started.first() {
        save(Change::Deadline(ids[0], Some(day + Duration::days(27))))?;
        save(Change::Complete(ids[2], true))?;
    }
    Ok(())
}

#[core::prelude::v1::test]
fn preview_matches_created_boards() {
    let day: NaiveDate = "2027-01-03".parse().unwrap();
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    for style in 0..STYLES.len() {
        for dated in [false, true] {
            let draft = Draft {
                style,
                dated,
                steps: starter(style),
                ..Default::default()
            };
            let expected = draft.preview(day);
            let board = Project {
                id: Workspace::new_id(),
                name: format!("{style}-{dated}"),
                style,
                columns: draft.layout(),
                archived: false,
                favourite: false,
                template: None,
            };
            let id = board.id;
            let result = db
                .commit(Change::Start(board, draft.planned_steps(), day))
                .unwrap();
            let cards: Vec<_> = result
                .items
                .iter()
                .filter(|i| i.project == Some(id))
                .collect();
            assert_eq!(expected.len(), cards.len());
            for (preview, card) in expected.iter().zip(&cards) {
                assert_eq!(preview.title, card.title);
                assert_eq!(preview.column, card.column);
                assert_eq!(preview.lane, card.lane);
                assert_eq!(preview.period, card.period);
                assert_eq!(preview.progress, card.progress);
                assert_eq!(
                    preview.parent.map(|idx| cards[idx as usize].id),
                    card.parent
                );
            }
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn switching_templates_keeps_chooser_and_actions_in_place() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let custom = Project {
        id: 99,
        name: "Custom".into(),
        style: 1,
        favourite: false,
        archived: false,
        template: Some(starter(1)),
        columns: (1..=10)
            .map(|id| Column {
                id,
                name: format!("Column {id}"),
                color: 0,
                collapsed: false,
            })
            .collect(),
    };
    let (board, cx) =
        app.add_window_view(|w, cx| Board::new(db, vec![], vec![custom], true, w, cx));
    board.update_in(cx, |b, w, cx| {
        b.new_board("Draft name".into(), Draft::default(), b.position, w, cx)
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    let bounds = |cx: &mut VisualTestContext| {
        ["board-chooser", "board-preview", "create-board"]
            .map(|name| cx.debug_bounds(name).unwrap())
    };
    for (width, height) in [
        (1440., 900.),
        (800., 600.),
        (799., 600.),
        (480., 440.),
        (1280., 480.),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let initial = bounds(cx);
        let view = size(px(width), px(height) - title_height());
        let layout = ChooserLayout::new(view, false);
        assert_eq!(initial[0].size, size(layout.width, layout.height));
        assert!(initial[1].size.height >= px(100.));
        assert!(initial[2].bottom() <= px(height) && initial[2].right() <= px(width));
        for index in [1, 2, 3, 4, 5, 6, 0] {
            let at = cx
                .debug_bounds(
                    [
                        "template-0",
                        "template-1",
                        "template-2",
                        "template-3",
                        "template-4",
                        "template-5",
                        "template-6",
                    ][index],
                )
                .unwrap()
                .center();
            cx.simulate_click(at, Modifiers::default());
            draw(cx);
            cx.update(|_, cx| {
                let Some(Panel::NewBoard(field, draft)) = &board.read(cx).editors.panel else {
                    panic!()
                };
                assert_eq!(draft.selected, Some(index));
                assert_eq!(field.read(cx).value().as_ref(), "Draft name");
            });
            assert_eq!(bounds(cx), initial, "template {index} at {width}x{height}");
            // A template has only on-board children. Their own cards are sufficient.
            assert!(cx.debug_bounds("board-card-step").is_none());
        }
    }

    board.update_in(cx, |b, w, cx| {
        let draft = Draft {
            saving_template: true,
            ..Default::default()
        };
        b.new_board("Template".into(), draft, b.position, w, cx);
    });
    for (width, height) in [(480., 440.), (1440., 900.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let [dialog, _, save] = bounds(cx);
        assert!(save.bottom() <= dialog.bottom() && save.right() <= dialog.right());
        assert_eq!(
            dialog.size.height,
            if width == 480. {
                px(height) - title_height()
            } else {
                px(560.)
            }
        );
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn template_choices_have_names_and_say_which_is_chosen() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_accessibility_activation();
    board.update_in(cx, |b, w, cx| {
        b.new_board("Draft name".into(), Draft::default(), b.position, w, cx)
    });
    let blank = ui::node(cx, "Template · Blank");
    assert_eq!(blank["role"], "Button");
    assert_eq!(blank["toggled"], "True");
    assert_eq!(ui::node(cx, "Template · Research")["toggled"], "False");
}
