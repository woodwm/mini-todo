use super::*;
use store::Step;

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
    columns: Vec<store::Column>,
    dated: bool,
    pub(super) saving_template: bool,
    source: String,
    selected: Option<usize>,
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
        let mut steps = self.draft.steps.clone();
        if !self.draft.dated && !self.draft.saving_template {
            for step in &mut steps {
                step.lane = Horizon::Inbox;
            }
        }
        let board = Project {
            id: mini_todo_core::ids::new_id(),
            name: title,
            style: self.draft.style,
            columns: if self.draft.columns.is_empty() {
                store::workflow(self.draft.style)
            } else {
                self.draft.columns.clone()
            },
            archived: false,
            favourite: false,
            template: if self.draft.saving_template {
                Some(std::mem::take(&mut steps))
            } else {
                None
            },
        };
        self.write(Change::Start(board, steps, today_date()), cx);
    }

    fn copy_board(&mut self, id: i64, template: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.open(Panel::BoardName(None), Horizon::Inbox, self.position, w, cx);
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
        self.draft = Draft {
            style: self.projects.iter().find(|b| b.id == id).unwrap().style,
            source: self.project_name(id).to_owned(),
            columns: self.project(id).columns.clone(),
            selected: None,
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
        self.input
            .update(cx, |field, cx| field.set_value(name, w, cx));
    }

    pub(super) fn board_menu(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Div {
        let b = self.projects.iter().find(|b| b.id == id).unwrap();
        let (fav, archived) = (b.favourite, b.archived);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.action("Rename board", p, cx, move |this, w, cx| {
                this.open(
                    Panel::BoardName(Some(id)),
                    Horizon::Inbox,
                    this.position,
                    w,
                    cx,
                )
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
            .child(self.action("Delete board", p, cx, move |this, w, cx| {
                this.open(
                    Panel::ConfirmBoard(id),
                    Horizon::Inbox,
                    this.position,
                    w,
                    cx,
                )
            }))
    }

    pub(super) fn chooser(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let draft = &self.draft;
        let mut body = div().flex().flex_col().gap_2();
        if !draft.saving_template {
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
            body = body.child(
                div()
                    .id("templates")
                    .max_h(px(156.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(builtins.chain(saved).enumerate().map(
                        |(index, (label, style, id))| {
                            let selected = draft.selected == Some(index)
                                || (index == 0 && draft.source.is_empty());
                            let (icon, color) = STYLES[style % STYLES.len()];
                            div()
                                .id(("template", index))
                                .w(px(138.))
                                .flex()
                                .items_center()
                                .gap_2()
                                .p_2()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(p.wash)
                                .when(selected, |s| s.bg(p.ink).text_color(p.paper))
                                .child(div().text_color(rgb(color)).child(icon))
                                .child(div().truncate().child(label.clone()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.draft = Draft {
                                        style,
                                        source: label.clone(),
                                        columns: id
                                            .map(|id| this.project(id).columns.clone())
                                            .unwrap_or_else(|| store::workflow(style)),
                                        selected: Some(index),
                                        steps: id
                                            .and_then(|id| {
                                                this.projects
                                                    .iter()
                                                    .find(|b| b.id == id)?
                                                    .template
                                                    .clone()
                                            })
                                            .unwrap_or_else(|| starter(style)),
                                        ..Default::default()
                                    };
                                    cx.notify()
                                }))
                        },
                    )),
            );
        }
        if !draft.columns.is_empty() {
            body = body.child(
                div().text_xs().text_color(p.muted).child(
                    draft
                        .columns
                        .iter()
                        .map(|c| c.name.as_str())
                        .collect::<Vec<_>>()
                        .join("  →  "),
                ),
            );
        } else {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(p.muted)
                    .child("Start with one column and add your own."),
            );
        }
        if !draft.steps.is_empty() {
            body = body
                .child(div().text_xs().text_color(p.muted).child(format!(
                    "{} items · {}",
                    draft.steps.len(),
                    draft.source
                )))
                .child(
                    div()
                        .id("steps")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .children(draft.steps.iter().map(|step| {
                            let label = if draft.dated || draft.saving_template {
                                step.lane.title()
                            } else {
                                "Inbox"
                            };
                            div()
                                .flex()
                                .gap_1()
                                .py(px(3.))
                                .text_xs()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .when(
                                            step.parent
                                                .and_then(|i| draft.steps.get(i))
                                                .is_some_and(|parent| parent.parent.is_some()),
                                            |s| s.pl_3(),
                                        )
                                        .truncate()
                                        .child(format!(
                                            "{}{}",
                                            if step.parent.is_some() { "↳ " } else { "" },
                                            step.title
                                        )),
                                )
                                .child(div().text_color(p.muted).child(label))
                        })),
                );
            if !draft.saving_template {
                body = body.child(self.action(
                    if draft.dated {
                        "☑ Use current periods"
                    } else {
                        "☐ Use current periods"
                    },
                    p,
                    cx,
                    |this, _, cx| {
                        this.draft.dated = !this.draft.dated;
                        cx.notify()
                    },
                ));
            }
        }
        body
    }
}

#[core::prelude::v1::test]
fn starters_have_local_parents_and_blank_has_no_tasks() {
    assert!(starter(0).is_empty());
    for style in 1..STYLES.len() {
        let items = starter(style);
        assert_eq!(items.len(), 6);
        let columns = store::workflow(style);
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
        columns: store::workflow(1),
    };
    let save = |change| store::commit(db, change, Schedule::default(), None);
    let result = save(Change::Start(board, starter(1), day))?;
    if let Some((_, ids)) = result.started {
        save(Change::Deadline(ids[0], Some(day + Duration::days(27))))?;
        save(Change::Complete(ids[2], true))?;
    }
    Ok(())
}
