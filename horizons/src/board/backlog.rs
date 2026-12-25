//! Backlog: open work with no current plan. One page tidies it, and a list
//! opened from a date picks from it without leaving the calendar.
use super::popover::anchor::{AnchorSource, Hang};
use super::*;
use editor::TaskEditor;

/// Overdue rows shown on the page before "Show more", so No date stays near.
const PREVIEW: usize = 5;

/// What the page remembers between draws.
pub(super) struct State {
    pub(super) expanded: bool,
    // Room for a third row action without squeezing titles.
    pub(super) wide: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            expanded: false,
            wide: true,
        }
    }
}

/// The list opened from a date. It keeps the rows it opened with, so a chosen
/// task stays where it was and reads "Added".
pub(super) struct Choose {
    pub(super) date: NaiveDate,
    query: Entity<InputState>,
    rows: Vec<(i64, bool)>,
    undated: bool,
    selected: Option<i64>,
    scroll: ScrollHandle,
}

enum Heading {
    Overdue(usize),
    Fold(usize),
    Undated(usize),
    Empty,
    Completed(usize),
}

/// Positions in `items`, plus `None` where a heading goes.
struct PageRows {
    rows: Vec<Option<usize>>,
    headings: Vec<(usize, Heading)>,
}

impl PageRows {
    fn heading(&mut self, heading: Heading) {
        self.headings.push((self.rows.len(), heading));
        self.rows.push(None);
    }
}

fn date_name(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        "Today".into()
    } else {
        planning::day_label(date, today)
    }
}

// Why a task is waiting, and whether that is a missed deadline. A deadline
// still ahead stays in view beside the day that passed.
pub(super) fn waiting_since(item: &Item, today: NaiveDate) -> (String, bool) {
    if let Some(day) = item.deadline {
        let missed = day < today;
        if missed || item.lane == Horizon::Inbox {
            return (format!("due {}", planning::day_label(day, today)), missed);
        }
    }
    let Some((_, end)) = item.day_range() else {
        return (String::new(), false);
    };
    let was = format!("was {}", planning::day_label(end, today));
    match item.deadline {
        Some(day) => (
            format!("{was} · due {}", planning::day_label(day, today)),
            false,
        ),
        None => (was, false),
    }
}

impl Board {
    pub(super) fn backlog_count(&self) -> usize {
        let today = today_date();
        self.planner
            .items()
            .iter()
            .filter(|i| i.in_backlog(today))
            .count()
    }

    /// Positions of the overdue and the undated tasks, in display order.
    pub(super) fn backlog(&self) -> (Vec<usize>, Vec<usize>) {
        let today = today_date();
        let (mut overdue, mut undated): (Vec<_>, Vec<_>) = (0..self.planner.items().len())
            .filter(|&i| self.planner.items()[i].in_backlog(today))
            .partition(|&i| self.planner.items()[i].overdue(today));
        undated.reverse();
        // Missed deadlines lead, oldest first; then the most recently slipped.
        overdue.sort_by_key(|&i| {
            let item = &self.planner.items()[i];
            match item.deadline.filter(|day| *day < today) {
                Some(day) => (0, day.num_days_from_ce()),
                None => (
                    1,
                    -item
                        .day_range()
                        .map_or(0, |(_, end)| end.num_days_from_ce()),
                ),
            }
        });
        (overdue, undated)
    }

    fn done_without_date(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.planner.items().len()).rev().filter(|&i| {
            let item = &self.planner.items()[i];
            item.lane == Horizon::Inbox && item.done
        })
    }

    fn page_rows(&self) -> PageRows {
        let (overdue, undated) = self.backlog();
        let mut page = PageRows {
            rows: vec![],
            headings: vec![],
        };
        if !overdue.is_empty() {
            page.heading(Heading::Overdue(overdue.len()));
            let folded = overdue.len() > PREVIEW + 1;
            let shown = if folded && !self.backlog.expanded {
                PREVIEW
            } else {
                overdue.len()
            };
            page.rows
                .extend(overdue.iter().take(shown).map(|&i| Some(i)));
            if folded {
                page.heading(Heading::Fold(overdue.len() - PREVIEW));
            }
        }
        if !undated.is_empty() {
            page.heading(Heading::Undated(undated.len()));
            page.rows.extend(undated.iter().map(|&i| Some(i)));
        }
        if overdue.is_empty() && undated.is_empty() {
            page.heading(Heading::Empty);
        }
        let completed = self.done_without_date().count();
        if completed > 0 {
            page.heading(Heading::Completed(completed));
            if self.show_completed {
                page.rows.extend(self.done_without_date().map(Some));
            }
        }
        page
    }

    /// The tasks on the page, in the order the keyboard walks them.
    pub(super) fn backlog_ids(&self) -> Vec<i64> {
        self.page_rows()
            .rows
            .into_iter()
            .flatten()
            .map(|i| self.planner.items()[i].id)
            .collect()
    }

    fn page_heading(&self, heading: &Heading, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let section = |name: &'static str, count: usize, color: Rgba| {
            div()
                .id(name)
                .role(Role::Heading)
                .aria_label(format!("{name} ({count})"))
                .flex()
                .gap_2()
                .pt_4()
                .pb_1()
                .text_body()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(name),
                )
                .child(div().text_color(p.muted).child(count.to_string()))
                .into_any_element()
        };
        match *heading {
            Heading::Overdue(count) => section("Overdue", count, p.accent),
            Heading::Undated(count) => section("No date", count, p.ink),
            Heading::Fold(hidden) => {
                let label = if self.backlog.expanded {
                    "Show fewer".into()
                } else {
                    format!("Show {hidden} more")
                };
                ui::keyboard_control(div().id("backlog-fold"), p)
                    .debug_selector(|| "backlog-fold".into())
                    .role(Role::Button)
                    .aria_expanded(self.backlog.expanded)
                    .cursor_pointer()
                    .py_2()
                    .text_body()
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .child(label)
                    .on_click(cx.listener(|b, _, _, cx| {
                        b.selection.ids.clear();
                        b.backlog.expanded = !b.backlog.expanded;
                        cx.notify()
                    }))
                    .into_any_element()
            }
            Heading::Empty => ui::readable(
                div()
                    .rounded_lg()
                    .bg(p.wash)
                    .p_4()
                    .mt_3()
                    .text_color(p.muted),
                "backlog-empty",
                "Nothing is waiting. Type above or drop an email here to add a task.",
            )
            .into_any_element(),
            Heading::Completed(count) => self
                .completed_toggle("completed", count, p, cx)
                .into_any_element(),
        }
    }

    pub(super) fn backlog_page(
        &mut self,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.backlog.wide = content_width(w, self.sidebar) >= 640.;
        let PageRows { rows, headings } = self.page_rows();
        let capture = self.capture_bar(p, cx);
        let list = self
            .task_rows(rows, p, cx, move |board, index, cx| {
                headings.iter().find(|(at, _)| *at == index).map_or_else(
                    || div().into_any_element(),
                    |(_, heading)| board.page_heading(heading, p, cx),
                )
            })
            .pb_4();
        div()
            .id("email-inbox")
            .email_drop(Destination::Inbox, p, cx)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_center()
            .px_5()
            .child(
                div()
                    .w_full()
                    .max_w(px(740.))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pt(if workspace_size(w).height > px(550.) {
                        px(24.)
                    } else {
                        px(12.)
                    })
                    .child(div().mb_1().serif().text_display().child("Backlog"))
                    .child(
                        div()
                            .text_body()
                            .text_color(p.muted)
                            .mb_4()
                            .child("Tasks with no date, and tasks whose day has passed."),
                    )
                    .child(capture)
                    .child(list)
                    .child(div().py_3().text_detail().text_color(p.muted).child(
                        if cfg!(target_os = "macos") {
                            "Add to Backlog from any view   ⌘⇧I"
                        } else {
                            "Add to Backlog from any view   Ctrl+Shift+I"
                        },
                    )),
            )
    }

    /// Plan a waiting task on a day. The time it had belonged to the old plan.
    pub(super) fn plan_from_backlog(&mut self, id: i64, date: NaiveDate, cx: &mut Context<Self>) {
        let item = self.item(id);
        let mut schedule = item.schedule;
        schedule.block = None;
        let change = item.edit(
            item.title.clone(),
            Placement::new(Horizon::Today, date),
            schedule,
        );
        self.write(change, cx)
    }

    pub(super) fn choose_link(
        &self,
        date: NaiveDate,
        label: String,
        at: Option<Point<Pixels>>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = date.num_days_from_ce().cast_unsigned() as usize;
        ui::keyboard_control(div().id(("choose", key)), p)
            .debug_selector(|| "choose-backlog".into())
            .role(Role::Button)
            .aria_label(format!("{label} for {}", date_name(date, today_date())))
            .cursor_pointer()
            .rounded_md()
            .p_2()
            .text_detail()
            .text_color(p.accent)
            .hover(move |s| s.bg(p.wash))
            .child(label)
            // A link inside an open form keeps the form's place.
            .when(at.is_none(), |s| {
                s.anchor_source(&self.editors.anchors, ("choose", key), Hang::Control)
            })
            .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
                // By default, open the list under the link that asked for it.
                let at = at.unwrap_or_else(|| e.position() + point(px(-30.), px(34.)));
                b.open_choose(date, at, w, cx)
            }))
    }

    // A day still ahead, with something waiting.
    fn can_choose(&self, place: Placement) -> bool {
        place.lane == Horizon::Today && place.date >= today_date() && self.backlog_count() > 0
    }

    // Under an open Add field. Today's column already has its own line.
    pub(super) fn choose_under(&self, place: Placement) -> Option<NaiveDate> {
        (self.can_choose(place) && !(self.page == Page::Horizons && place.date == today_date()))
            .then_some(place.date)
    }

    // In the panel a calendar day opens, until a title is being written.
    pub(super) fn choose_instead(&self, task: &TaskEditor, cx: &App) -> Option<NaiveDate> {
        if task.parent.is_some() || task.from_toolbar || !task.title.read(cx).value().is_empty() {
            return None;
        }
        let (place, schedule) = task.plan.read(cx).ok()?;
        (schedule == Schedule::default() && self.can_choose(place)).then_some(place.date)
    }

    pub(super) fn open_choose(
        &mut self,
        date: NaiveDate,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let (overdue, undated) = self.backlog();
        let show_undated = overdue.is_empty();
        let rows = overdue
            .into_iter()
            .map(|i| (self.planner.items()[i].id, false))
            .chain(
                undated
                    .into_iter()
                    .map(|i| (self.planner.items()[i].id, true)),
            )
            .collect();
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("Search Backlog"));
        cx.subscribe_in(&query, w, |b, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Panel::Choose(list)) = &mut b.editors.panel
            {
                list.selected = None;
                list.scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        let focus = query.clone();
        self.open(
            Panel::Choose(Choose {
                date,
                query,
                rows,
                undated: show_undated,
                selected: None,
                scroll: ScrollHandle::new(),
            }),
            at,
            cx,
        );
        focus.update(cx, |field, cx| field.focus(w, cx));
    }

    // Rows to show: position in `items`, and whether it was chosen here. A
    // search looks through both groups.
    fn choose_rows(&self, list: &Choose, cx: &App) -> Vec<(usize, bool)> {
        let today = today_date();
        let query = list.query.read(cx).value().trim().to_lowercase();
        let positions: std::collections::HashMap<i64, usize> = self
            .planner
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id, index))
            .collect();
        list.rows
            .iter()
            .filter_map(|&(id, undated)| {
                let index = *positions.get(&id)?;
                let item = &self.planner.items()[index];
                if query.is_empty() {
                    if undated != list.undated {
                        return None;
                    }
                } else if !item.title.to_lowercase().contains(&query) {
                    return None;
                }
                if item.in_backlog(today) {
                    Some((index, false))
                } else if item.scheduled_on(list.date) {
                    Some((index, true))
                } else {
                    None
                }
            })
            .collect()
    }

    // Enter takes the highlighted row, or the first match while searching.
    fn choose_target(&self, list: &Choose, rows: &[(usize, bool)], cx: &App) -> Option<i64> {
        let open = |id: i64| {
            rows.iter()
                .any(|&(i, added)| !added && self.planner.items()[i].id == id)
        };
        list.selected.filter(|&id| open(id)).or_else(|| {
            if list.query.read(cx).value().trim().is_empty() {
                None
            } else {
                rows.iter()
                    .find(|(_, added)| !added)
                    .map(|&(i, _)| self.planner.items()[i].id)
            }
        })
    }

    fn choose(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(Panel::Choose(list)) = &self.editors.panel else {
            return;
        };
        if self.busy() {
            return;
        }
        let date = list.date;
        let rows = self.choose_rows(list, cx);
        let waiting: Vec<i64> = rows
            .iter()
            .filter(|(_, added)| !added)
            .map(|&(i, _)| self.planner.items()[i].id)
            .collect();
        // An outside change may have removed it since the list was drawn.
        let Some(at) = waiting.iter().position(|&other| other == id) else {
            return;
        };
        let next = waiting.get(at + 1).copied();
        if let Some(Panel::Choose(list)) = &mut self.editors.panel {
            list.selected = next;
        }
        self.plan_from_backlog(id, date, cx);
    }

    // Clicks inside the list leave typing and the arrow keys in its search.
    fn keep_searching(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(Panel::Choose(list)) = &self.editors.panel {
            list.query
                .clone()
                .update(cx, |field, cx| field.focus(w, cx));
        }
    }

    fn choose_keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "enter") {
            return;
        }
        let Some(Panel::Choose(list)) = &self.editors.panel else {
            return;
        };
        let rows = self.choose_rows(list, cx);
        let target = self.choose_target(list, &rows, cx);
        w.prevent_default();
        cx.stop_propagation();
        if key == "enter" {
            if let Some(id) = target {
                self.choose(id, cx);
            }
            return;
        }
        let waiting: Vec<(usize, i64)> = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, added))| !added)
            .map(|(row, &(i, _))| (row, self.planner.items()[i].id))
            .collect();
        if waiting.is_empty() {
            return;
        }
        let current = waiting.iter().position(|&(_, id)| Some(id) == target);
        let last = waiting.len() - 1;
        let next = if key == "down" {
            current.map_or(0, |i| (i + 1).min(last))
        } else {
            current.map_or(last, |i| i.saturating_sub(1))
        };
        let (row, id) = waiting[next];
        if let Some(Panel::Choose(list)) = &mut self.editors.panel {
            list.selected = Some(id);
            list.scroll.scroll_to_item(row);
        }
        cx.notify()
    }

    pub(super) fn choose_list(&self, list: &Choose, p: Palette, cx: &mut Context<Self>) -> Div {
        let today = today_date();
        let rows = self.choose_rows(list, cx);
        let target = self.choose_target(list, &rows, cx);
        let searching = !list.query.read(cx).value().trim().is_empty();
        let (overdue, undated) = self.backlog();
        let offered: std::collections::HashSet<i64> = list.rows.iter().map(|row| row.0).collect();
        let added = self
            .planner
            .items()
            .iter()
            .filter(|i| offered.contains(&i.id) && i.scheduled_on(list.date))
            .count();
        let name = date_name(list.date, today);
        let tab = |id: &'static str, label: String, show_undated: bool| {
            ui::keyboard_control(
                ui::segment(
                    id,
                    label.clone(),
                    !searching && list.undated == show_undated,
                    p,
                ),
                p,
            )
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(move || id.into())
        };
        let empty = if searching {
            "No matching tasks."
        } else if list.undated {
            "No undated tasks."
        } else {
            "Nothing overdue."
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Choose for {name}")),
                    )
                    .child(
                        ui::secondary("choose-done", "Done", p)
                            .debug_selector(|| "choose-done".into())
                            .on_click(cx.listener(|b, _, w, cx| b.cancel_plan(w, cx))),
                    ),
            )
            .child(
                ui::named_field(&list.query, "Search Backlog", false, p)
                    .capture_key_down(cx.listener(Self::choose_keys)),
            )
            .child(
                ui::segments(p)
                    .child(
                        tab(
                            "choose-overdue",
                            format!("Overdue  {}", overdue.len()),
                            false,
                        )
                        .on_click(cx.listener(|b, _, w, cx| b.choose_tab(false, w, cx))),
                    )
                    .child(
                        tab(
                            "choose-undated",
                            format!("No date  {}", undated.len()),
                            true,
                        )
                        .on_click(cx.listener(|b, _, w, cx| b.choose_tab(true, w, cx))),
                    ),
            )
            .child(
                div()
                    .id("choose-rows")
                    .track_scroll(&list.scroll)
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .when(rows.is_empty(), |s| {
                        let line = div().p_2().text_body().text_color(p.muted);
                        s.child(ui::readable(line, "choose-empty", empty))
                    })
                    .children(rows.into_iter().map(|(index, added)| {
                        let item = &self.planner.items()[index];
                        let id = item.id;
                        let (when, missed) = waiting_since(item, today);
                        let note = if added { "Added".into() } else { when };
                        let selected = target == Some(id);
                        div()
                            .id(("choose-row", id as u64))
                            .debug_selector(move || format!("choose-row-{id}"))
                            .role(Role::Button)
                            .aria_label(format!("{} · {note}", item.title))
                            .aria_selected(selected)
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py(px(6.))
                            .rounded_md()
                            .text_body()
                            .when(selected, |s| s.bg(p.wash))
                            .when(added, |s| s.text_color(p.muted))
                            .when(!added, |s| {
                                s.cursor_pointer()
                                    .tab_index(0)
                                    .focus_visible(move |s| s.bg(p.wash).text_color(p.accent))
                                    .hover(move |s| s.bg(p.wash))
                                    .on_click(cx.listener(move |b, _, w, cx| {
                                        b.choose(id, cx);
                                        b.keep_searching(w, cx)
                                    }))
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(item.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_detail()
                                    .text_color(if missed && !added { p.accent } else { p.muted })
                                    .child(note),
                            )
                    })),
            )
            .when(added > 0, |s| {
                s.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_t_1()
                        .border_color(p.line)
                        .pt_2()
                        .text_detail()
                        .text_color(p.muted)
                        .child(format!("{added} added to {name}"))
                        .child(
                            ui::secondary("choose-undo", "Undo", p)
                                .debug_selector(|| "choose-undo".into())
                                .text_color(p.accent)
                                .on_click(cx.listener(|b, _, w, cx| {
                                    b.undo_last(cx);
                                    b.keep_searching(w, cx)
                                })),
                        ),
                )
            })
    }

    // Clicking a tab also ends a search, which spans both groups.
    fn choose_tab(&mut self, undated: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Panel::Choose(list)) = &mut self.editors.panel else {
            return;
        };
        list.undated = undated;
        list.selected = None;
        list.scroll.set_offset(Default::default());
        let query = list.query.clone();
        if !query.read(cx).value().is_empty() {
            query.update(cx, |field, cx| field.set_value("", w, cx));
        }
        self.keep_searching(w, cx);
        cx.notify()
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn choosing_from_backlog_keeps_the_list_open_and_can_be_undone() {
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let target = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(target.center(), Modifiers::default());
        draw(cx);
    }
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let create = |title: &str, lane, date, block| {
        db.commit(Change::Create {
            title: title.into(),
            place: Placement::new(lane, date),
            parent: None,
            project: None,
            schedule: Schedule {
                block,
                ..Default::default()
            },
        })
        .unwrap()
        .created
        .unwrap()
    };
    let yesterday = today - Duration::days(1);
    let late = create("Late", Horizon::Today, yesterday, Some((540, 600)));
    let later = create("Also late", Horizon::Today, yesterday, None);
    let idea = create("Idea", Horizon::Inbox, today, None);
    create("Planned", Horizon::Today, today, None);
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut b = Board::new(db.clone(), db.load().unwrap(), vec![], false, w, cx);
        b.guide = false;
        b.page = Page::Horizons;
        b
    });
    cx.simulate_resize(size(px(1200.), px(760.)));
    draw(cx);
    cx.update(|_, cx| assert_eq!(board.read(cx).backlog_count(), 3));
    click(cx, "choose-backlog");
    let row: &'static str = format!("choose-row-{late}").leak();
    click(cx, row);
    cx.update(|_, cx| {
        let b = board.read(cx);
        let item = b.item(late);
        assert!(item.scheduled_on(today) && item.schedule.block.is_none());
        assert_eq!(b.backlog_count(), 2);
        let Some(Panel::Choose(list)) = &b.editors.panel else {
            panic!("the list closed")
        };
        let rows: Vec<_> = b
            .choose_rows(list, cx)
            .into_iter()
            .map(|(i, added)| (b.planner.items()[i].id, added))
            .collect();
        assert!(rows.contains(&(late, true)) && rows.contains(&(later, false)));
    });
    click(cx, "choose-undo");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.item(late).scheduled_on(yesterday));
        assert_eq!(b.item(late).schedule.block, Some((540, 600)));
        assert!(matches!(b.editors.panel, Some(Panel::Choose(_))));
    });
    // Typing searches both groups, and Return takes the first match.
    cx.simulate_keystrokes("i d e a");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| assert!(board.read(cx).item(idea).scheduled_on(today)));
    click(cx, "choose-done");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.editors.panel.is_none() && b.move_notice.is_none());
    });
    // The page's own buttons appear on hover.
    cx.update(|_, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::Inbox;
            b.move_notice = None;
            cx.notify()
        })
    });
    draw(cx);
    let button: &'static str = format!("backlog-tomorrow-{later}").leak();
    let target = cx.debug_bounds(button).unwrap().center();
    cx.simulate_mouse_move(target, None, Modifiers::default());
    draw(cx);
    click(cx, button);
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert!(b.item(later).scheduled_on(today + Duration::days(1)));
        assert_eq!(b.backlog_count(), 1);
    });
    // The panel a calendar day opens offers the list until a title is typed.
    let day = today + Duration::days(2);
    cx.update(|w, cx| {
        board.update(cx, |b, cx| {
            b.page = Page::CalendarGrid;
            b.add_at(
                Placement::new(Horizon::Today, day),
                point(px(300.), px(120.)),
                w,
                cx,
            )
        })
    });
    draw(cx);
    click(cx, "choose-backlog");
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(b.position, point(px(300.), px(120.)), "stays by the form");
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|w, cx| {
        assert!(board.read(cx).editors.panel.is_none(), "Escape closes it");
        board.update(cx, |b, cx| {
            // An open Add field on a day in Week offers it too.
            b.page = Page::Week;
            b.periods[Horizon::Today as usize] = day;
            b.reveal_period();
            b.drafts.inline = Some((b.page, Placement::new(Horizon::Today, day)));
            b.capture.update(cx, |field, cx| field.focus(w, cx));
        })
    });
    draw(cx);
    click(cx, "choose-backlog");
    cx.update(|_, cx| {
        assert!(
            matches!(&board.read(cx).editors.panel, Some(Panel::Choose(list)) if list.date == day)
        );
    });
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn a_slipped_task_keeps_its_coming_deadline_in_view() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
    let mut item = Item {
        priority: false,
        notes: String::new(),
        tags: String::new(),
        id: 1,
        title: "Task".into(),
        lane: Horizon::Today,
        done: false,
        completed_on: None,
        period: Some(today - Duration::days(2)),
        parent: None,
        progress: (0, 0),
        schedule: Schedule::default(),
        project: None,
        column: None,
        deadline: Some(today + Duration::days(1)),
    };
    assert_eq!(
        waiting_since(&item, today),
        ("was Mon 21 Dec · due Thu 24 Dec".into(), false)
    );
    item.deadline = Some(today - Duration::days(1));
    assert_eq!(waiting_since(&item, today), ("due Tue 22 Dec".into(), true));
}
