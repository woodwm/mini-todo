use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

const COLUMN_GAP: Pixels = px(12.);
const MIN_COLUMN_WIDTH: Pixels = px(186.);
const DIALOG_INSET: Pixels = px(32.);

fn chooser_width(viewport: Pixels, columns: usize) -> Pixels {
    let preferred =
        px(198.) * columns as f32 + COLUMN_GAP * columns.saturating_sub(1) as f32 + DIALOG_INSET;
    (viewport - DIALOG_INSET).min(preferred.max(px(860.)))
}
use crate::domain::{Column, Step, workflow};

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
        let style = self
            .projects
            .iter()
            .find(|b| b.id == id)
            .map_or(0, |b| b.style);
        let (icon, color) = STYLES[style % STYLES.len()];
        div().text_color(rgb(color)).child(icon)
    }

    pub(super) fn start_board(&mut self, title: String, cx: &mut Context<Self>) {
        let Some(Panel::NewBoard(_, draft)) = &self.panel else {
            return;
        };
        let mut steps = draft.planned_steps();
        let board = Project {
            id: mini_todo_core::ids::new_id(),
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
            .items
            .iter()
            .filter(|i| i.project == Some(id))
            .collect();
        let indices: std::collections::HashMap<_, _> = items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.id, i))
            .collect();
        let draft = Draft {
            style: self.projects.iter().find(|b| b.id == id).unwrap().style,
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
        let b = self.projects.iter().find(|b| b.id == id).unwrap();
        let (fav, archived) = (b.favourite, b.archived);
        div()
            .flex()
            .flex_col()
            .gap_1()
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
            .when(self.items.iter().any(|i| i.project == Some(id)), |s| {
                s.child(self.action("Save as template…", p, cx, move |this, w, cx| {
                    this.copy_board(id, true, w, cx)
                }))
            })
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
            .projects
            .iter()
            .filter(|b| b.template.is_some())
            .map(|b| (b.name.clone(), b.style, Some(b.id)));
        ui::segments(p)
            .id("templates")
            .flex_wrap()
            .max_h(px(72.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .children(
                builtins
                    .chain(saved)
                    .enumerate()
                    .map(|(index, (label, style, id))| {
                        let selected = draft.selected == Some(index)
                            || (index == 0 && draft.source.is_empty());
                        let (icon, color) = STYLES[style % STYLES.len()];
                        div()
                            .id(("template", index))
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_3()
                            .h(px(28.))
                            .text_sm()
                            .max_w(px(220.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.text_color(p.accent))
                            .when(selected, |s| {
                                s.bg(p.paper)
                                    .text_color(p.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(div().text_color(rgb(color)).child(icon))
                            .child(div().min_w_0().truncate().child(label.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.busy {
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
                                if let Some(Panel::NewBoard(_, draft)) = &mut this.panel {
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
        let count = columns.len().max(1) as f32;
        let gaps = COLUMN_GAP * (count - 1.);
        let card_width = ((width - gaps) / count).clamp(MIN_COLUMN_WIDTH, px(290.));
        let overflow = width < MIN_COLUMN_WIDTH * count + gaps;
        let empty_hint = div()
            .flex_1()
            .min_w(px(125.))
            .p_3()
            .text_color(p.muted)
            .child("Start with one empty column. You can rename it and add more after creation.");
        let grid = div()
            .id(("preview", draft.selected.unwrap_or(usize::MAX)))
            .size_full()
            .flex()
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
                        .children(cards.map(|item| self.preview_card(item, &items, p))),
                )
            }))
            .when(items.is_empty() && columns.len() == 1, |s| {
                s.child(empty_hint)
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
        let view = w.viewport_size();
        let columns = draft.layout();
        let width = chooser_width(view.width, columns.len());
        let height = (view.height - px(32.)).min(px(476.));

        let saving = draft.saving_template;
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
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .flex_shrink_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
            .child(div().flex_1())
            .when(saving, |s| {
                s.child(div().text_xs().text_color(p.muted).child("Template name"))
            })
            .child(
                div()
                    .w((width * 0.55).min(px(380.)))
                    .child(ui::field(field, self.busy, p)),
            );
        let footer = ui::footer(p)
            .flex_shrink_0()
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
                                if !this.busy {
                                    if let Some(Panel::NewBoard(_, draft)) = &mut this.panel {
                                        draft.dated = !draft.dated;
                                    }
                                    cx.notify()
                                }
                            },
                        )
                        .text_xs(),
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
                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x17192266))
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .id("board-chooser")
                    .w(width)
                    .h(height)
                    .bg(p.paper)
                    .rounded_xl()
                    .shadow_lg()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(header)
                    .when(!saving, |s| s.child(self.template_options(draft, p, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(p.muted)
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Preview"))
                            .child(div().min_w_0().truncate().child(caption))
                            .when(!saving && total > 0 && !draft.dated, |s| {
                                s.child(div().flex_1()).child("Unscheduled in Inbox")
                            }),
                    )
                    .child(self.board_preview(draft, &columns, width - DIALOG_INSET, p))
                    .when_some(self.error.clone(), |s, e| {
                        s.child(div().text_color(p.accent).text_xs().child(e))
                    })
                    .child(footer),
            )
    }
}

#[core::prelude::v1::test]
fn chooser_fits_research_columns_when_space_allows() {
    let count = workflow(1).len();
    let required = MIN_COLUMN_WIDTH * count as f32 + COLUMN_GAP * (count - 1) as f32;
    assert!(chooser_width(px(1180.), count) - DIALOG_INSET >= required);
    assert_eq!(chooser_width(px(560.), count), px(528.));
    assert_eq!(chooser_width(px(1180.), 1), px(860.));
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

pub(crate) fn seed_board_demo(db: &Database, day: NaiveDate) -> rusqlite::Result<()> {
    let board = Project {
        id: mini_todo_core::ids::new_id(),
        name: "Manuscript".into(),
        style: 1,
        favourite: false,
        archived: false,
        template: None,
        columns: workflow(1),
    };
    let save = |change| store::commit(db, change);
    let result = save(Change::Start(board, starter(1), day))?;
    if let Some((_, ids)) = result.started {
        save(Change::Deadline(ids[0], Some(day + Duration::days(27))))?;
        save(Change::Complete(ids[2], true))?;
    }
    Ok(())
}

#[core::prelude::v1::test]
fn preview_matches_created_boards() {
    let day: NaiveDate = "2027-01-03".parse().unwrap();
    let root = std::env::temp_dir().join(format!("preview-{}", mini_todo_core::ids::new_id()));
    let db = store::open(&root, false, day).unwrap();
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
                id: mini_todo_core::ids::new_id(),
                name: format!("{style}-{dated}"),
                style,
                columns: draft.layout(),
                archived: false,
                favourite: false,
                template: None,
            };
            let id = board.id;
            let result =
                store::commit(&db, Change::Start(board, draft.planned_steps(), day)).unwrap();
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
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}
