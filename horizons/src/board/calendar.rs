use super::popover::anchor::{AnchorSource, Hang};
use super::*;

mod availability;

mod compact;
#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
mod compact_tests;
mod day_list;

pub(super) fn name(lane: Horizon) -> &'static str {
    ["Day", "Week", "Month", "Year", "Lifetime", "Backlog"][lane as usize]
}

pub(super) fn shift(date: NaiveDate, lane: Horizon, n: i32) -> NaiveDate {
    match lane {
        Horizon::Today => date + Duration::days(n.into()),
        Horizon::Week => date + Duration::weeks(n.into()),
        Horizon::Month | Horizon::Year => {
            let count = Months::new(n.unsigned_abs() * if lane == Horizon::Year { 12 } else { 1 });
            if n < 0 { date - count } else { date + count }
        }
        Horizon::Lifetime | Horizon::Inbox => date,
    }
}

fn period_label(lane: Horizon, date: NaiveDate, today: NaiveDate) -> String {
    planning::when_label(lane, Some(date), today)
}

fn calendar_heading(date: NaiveDate) -> String {
    date.format("%b %Y").to_string()
}

const CELL_MIN: f32 = 76.;
const ENTRY_HEIGHT: f32 = 25.;
/// A narrower day gives its whole width to task titles and leaves out their times.
const TIMED_WIDTH: f32 = 150.;

/// How many of a cell's tasks it lists. The month goals run along one row.
fn entry_limit(extent: f32, horizontal: bool, count: usize) -> usize {
    if horizontal {
        (((extent - 300.) / 200.) as usize).max(1)
    } else {
        cell_limit(extent, count)
    }
}

fn cell_limit(height: f32, count: usize) -> usize {
    // 22 px date header, two borders and 4 px padding. Reserve the 'more'
    // link only when the full list cannot fit.
    let available = height.max(CELL_MIN) - 28.;
    if count as f32 * ENTRY_HEIGHT <= available {
        count
    } else {
        ((available - 20.) / ENTRY_HEIGHT) as usize
    }
}

#[core::prelude::v1::test]
fn grid_reserves_overflow_only_when_needed() {
    assert_eq!(cell_limit(40., 7), 1);
    assert_eq!(cell_limit(77., 2), 1);
    assert_eq!(cell_limit(78., 2), 2);
    assert_eq!(cell_limit(78., 3), 1);
    assert_eq!(cell_limit(248., 10), 8);
    assert_eq!(cell_limit(248., 0), 0);
}

pub(super) fn relative_title(lane: Horizon, date: NaiveDate, today: NaiveDate) -> &'static str {
    let period = lane.start(date);
    if period == lane.start(today) {
        return lane.title();
    }
    if period == lane.start(shift(today, lane, 1)) {
        return ["Tomorrow", "Next week", "Next month", "Next year"][lane as usize];
    }
    if period == lane.start(shift(today, lane, -1)) {
        return ["Yesterday", "Last week", "Last month", "Last year"][lane as usize];
    }
    name(lane)
}

pub(super) fn weeks(date: NaiveDate) -> Vec<NaiveDate> {
    let first = date.with_day(1).unwrap();
    let start = Horizon::Week.start(first).unwrap();
    (0..6)
        .map(|n| start + Duration::weeks(n))
        .take_while(|d| *d < first + Months::new(1))
        .collect()
}

#[derive(Clone)]
pub(super) struct Dragged(
    pub(super) i64,
    String,
    Duration,
    Option<planning::TaskRowPreview>,
);
impl Render for Dragged {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.3 {
            Some(row) => row.view(window, cx).into_any_element(),
            None => drag_preview(window, cx, self.1.replace(['\r', '\n'], " ")).into_any_element(),
        }
    }
}

impl Dragged {
    pub(super) fn row_preview(&self) -> Option<&planning::TaskRowPreview> {
        self.3.as_ref()
    }
}

pub(super) fn drag_preview(window: &Window, cx: &App, label: String) -> impl IntoElement + use<> {
    let p = Palette::new(theme::is_dark(window, cx));
    // Keep the preview beside the pointer even when dragging from a wide or tall task.
    anchored()
        .position(window.mouse_position())
        .offset(point(px(10.), px(12.)))
        .child(
            div()
                .flex_shrink_0()
                .debug_selector(|| "task-drag-preview".into())
                .h(px(26.))
                .max_w(px(180.))
                .px(px(8.))
                .rounded_md()
                .border_1()
                .border_color(p.field_border)
                .bg(p.paper)
                .shadow_sm()
                .opacity(0.94)
                .text_color(p.ink)
                .text_detail()
                .line_height(px(24.))
                .truncate()
                .child(label),
        )
}

pub(super) fn period_arrow(id: impl Into<ElementId>, step: i32, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .map(|el| ui::keyboard_control(el, p))
        .aria_label(if step < 0 {
            "Previous period"
        } else {
            "Next period"
        })
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_md()
        .cursor_pointer()
        .hover(move |s| s.bg(p.wash))
        .child(
            icon(
                if step < 0 {
                    "chevron-left"
                } else {
                    "chevron-right"
                },
                p.muted,
            )
            .size(px(14.)),
        )
}

impl Board {
    pub(super) fn select_period(
        &mut self,
        date: NaiveDate,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A week selection keeps its exact day for subsequent navigation.
        self.open_planner(self.page, date, w, cx)
    }

    pub(super) fn period_controls(&self, lane: Horizon, p: Palette, cx: &mut Context<Self>) -> Div {
        let index = lane as usize;
        let date = self.periods[index];
        let label = period_label(lane, date, today_date());
        let arrow = |step: i32| {
            period_arrow(("lane-step", index * 2 + usize::from(step > 0)), step, p)
                .w(px(20.))
                .on_click(cx.listener(move |b, _, _, cx| {
                    let next = shift(date, lane, step);
                    if (1..=9999).contains(&next.year()) {
                        b.periods[index] = next;
                        cx.notify()
                    }
                }))
        };
        div()
            .flex()
            .items_center()
            .h(px(28.))
            .text_detail()
            .text_color(p.muted)
            .child(arrow(-1))
            .child(
                div()
                    .id(("browse", index))
                    .role(Role::Button)
                    .map(|s| ui::keyboard_control(s, p))
                    .aria_label(format!("Change {}, {label}", name(lane).to_lowercase()))
                    .aria_expanded(
                        matches!(self.editors.panel(), Some(Panel::Browse(active)) if *active == lane),
                    )
                    .debug_selector(|| format!("lane-browse-{}", name(lane)))
                    .tooltip(planning::hint(label.clone()))
                    .cursor_pointer()
                    .rounded_md()
                    .h_full()
                    .hover(move |s| s.bg(p.wash).text_color(p.accent))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .child(div().min_w_0().truncate().child(label))
                    .child(icon("chevron-down", p.muted).size(px(12.)))
                    .on_click(cx.listener(move |b, _: &ClickEvent, _, cx| {
                        b.open(Panel::Browse(lane), Point::default(), cx)
                    })),
            )
            .child(arrow(1))
    }

    pub(super) fn task_drag_source(
        &self,
        el: Stateful<Div>,
        item: &Item,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.task_drag_at(el, item, Duration::zero(), cx)
    }

    pub(super) fn task_drag_at(
        &self,
        el: Stateful<Div>,
        item: &Item,
        offset: Duration,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.drag_task(el, item, offset, None, cx)
    }

    pub(super) fn task_row_drag(
        &self,
        el: Stateful<Div>,
        item: &Item,
        p: Palette,
        layout: &planning::RowDragLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let offset = if self.page == Page::CalendarGrid {
            item.day_range()
                .map_or(Duration::zero(), |(start, _)| self.selected - start)
        } else {
            Duration::zero()
        };
        self.drag_task(el, item, offset, Some((p, layout.clone(), false)), cx)
    }

    pub(super) fn task_card_drag(
        &self,
        el: Stateful<Div>,
        item: &Item,
        p: Palette,
        layout: &planning::RowDragLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let row = Some((p, layout.clone(), true));
        self.drag_task(el, item, Duration::zero(), row, cx)
    }

    /// The task being dragged by its body, while that drag lasts.
    pub(super) fn dragged_task(&self, cx: &App) -> Option<i64> {
        // The preview owns the drag lifetime, including Escape and drops outside the window.
        let drag = self.task_drag.as_ref().and_then(WeakEntity::upgrade)?;
        cx.has_active_drag().then(|| drag.read(cx).0)
    }

    fn drag_task(
        &self,
        el: Stateful<Div>,
        item: &Item,
        offset: Duration,
        row: Option<(Palette, planning::RowDragLayout, bool)>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let dim = self.dragged_task(cx) == Some(item.id);
        let board = cx.weak_entity();
        el.when(dim, |s| s.opacity(0.55)).on_drag(
            Dragged(item.id, item.title.clone(), offset, None),
            move |drag, _, _, cx| {
                let mut drag = drag.clone();
                drag.3 = row.as_ref().map(|(p, layout, card)| {
                    planning::TaskRowPreview::new(drag.0, board.clone(), *p, layout, *card)
                });
                let preview = cx.new(|_| drag);
                let _ = board.update(cx, |b, cx| {
                    b.task_drag = Some(preview.downgrade());
                    cx.notify();
                });
                preview
            },
        )
    }

    pub(super) fn move_task(&mut self, id: i64, place: Placement, cx: &mut Context<Self>) {
        let item = self.item(id);
        if place.lane != Horizon::Today && item.schedule != Schedule::default() {
            self.editors.replace(Panel::ConfirmMove(id, place));
            cx.notify();
        } else if !place.matches(item) {
            self.write(item.move_to(place), cx)
        }
    }

    fn cell(
        &self,
        place: Placement,
        extent: f32,
        horizontal: bool,
        timed: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let date = place.date;
        let lane = place.lane;
        let daily = lane == Horizon::Today;
        let current = lane.start(date) == lane.start(today_date());
        let selected = daily && date == self.selected;
        let outside = daily && date.month() != self.selected.month();
        let availability = if daily {
            self.availability(date, p, cx)
        } else {
            None
        };
        let has_events = availability.is_some();
        let label = match lane {
            Horizon::Today if outside && !current && !has_events => {
                date.format("%-d %b").to_string()
            }
            Horizon::Today => date.day().to_string(),
            Horizon::Week => format!("W{}", date.iso_week().week()),
            _ => "Month goals".into(),
        };
        let items: Vec<_> = self
            .planner
            .items()
            .iter()
            .filter(|i| place.shows(i))
            .collect();
        let count = items.len();
        let limit = entry_limit(extent, horizontal, count);
        // The selected day's Add is where focus goes when the grid is emptied.
        let add =
            (daily && date == self.selected).then(|| self.row_handle(focus::PAGE, focus::ADD, cx));
        let name = period_label(lane, date, today_date());
        let key = date.num_days_from_ce().cast_unsigned() as usize * 5 + lane as usize;
        div()
            .id(("cell", key))
            // Its date link, "+ Add" and "+N more" open beside this cell too.
            .anchor_source(&self.editors.anchors, ("cell", key), Hang::Area)
            .group("calendar-cell")
            .role(if horizontal {
                Role::Group
            } else {
                Role::GridCell
            })
            .aria_label(name.clone())
            .debug_selector(|| format!("calendar-{lane:?}-{date}"))
            .email_drop(Destination::At(place), p, cx)
            .flex()
            .when(!horizontal, |s| s.flex_col())
            .when(horizontal, |s| s.items_center().gap_2())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            // Each grid cell owns its bottom and right edge. The grid supplies the other two.
            .when(horizontal, |s| s.border_1())
            .when(!horizontal, |s| s.border_b_1().border_r_1())
            .border_color(p.line)
            .px_1()
            .py(px(2.))
            .when(!daily || outside, |s| s.bg(p.wash))
            .when(selected, |s| s.bg(p.today))
            .when(!selected, |s| s.hover(move |s| s.bg(p.field_hover)))
            .drag_over::<Dragged>(move |s, _, _, _| {
                s.bg(p.accent.opacity(0.16)).border_color(p.accent)
            })
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                // Each visible day of a range is a grip on the same task.
                let target = if daily {
                    Placement::new(lane, date - d.2)
                } else {
                    place
                };
                this.move_task(d.0, target, cx)
            }))
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                if daily {
                    this.selected = date
                }
                this.add_at(place, e.position(), w, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .h(px(22.))
                    .flex_shrink_0()
                    .px_1()
                    .child(
                        div()
                            .id(("date", key))
                            .map(|el| ui::keyboard_control(el, p))
                            .role(Role::Button)
                            .aria_label(format!("Open {name}"))
                            .cursor_pointer()
                            .text_detail()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if current {
                                p.accent
                            } else if daily && !outside {
                                p.ink
                            } else {
                                p.muted
                            })
                            .when(outside && !current, |s| s.min_w_0().truncate())
                            .when(daily && current && !selected, |s| {
                                s.debug_selector(|| "calendar-today-label".into())
                            })
                            .when(selected, |s| {
                                s.debug_selector(|| "calendar-selected-badge".into())
                                    .size(px(22.))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(p.accent)
                                    .text_color(p.paper)
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                if daily {
                                    this.selected = date
                                }
                                if lane == Horizon::Week {
                                    this.open_planner(
                                        Page::Week,
                                        super::weeks::week_anchor(this.selected, date),
                                        w,
                                        cx,
                                    )
                                } else {
                                    this.open(Panel::List(place), e.position(), cx)
                                }
                            })),
                    )
                    .children(availability)
                    .child(
                        div()
                            .id(("calendar-add", key))
                            .role(Role::Button)
                            .aria_label(format!("Add task for {name}"))
                            .tab_index(0)
                            .when_some(add, |s, add| s.track_focus(&add))
                            .text_detail()
                            .text_color(p.accent)
                            .cursor_pointer()
                            .opacity(0.)
                            .group_hover("calendar-cell", |s| s.opacity(1.))
                            .when(p.ring, |s| {
                                s.focus(move |s| ui::ring_style(s, p, ui::Ring::Inside).opacity(1.))
                            })
                            .child(if has_events { "+" } else { "+ Add" })
                            .debug_selector(move || format!("calendar-add-{lane:?}-{date}"))
                            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                if daily {
                                    this.selected = date;
                                }
                                this.add_at(place, e.position(), w, cx);
                            })),
                    ),
            )
            .children(items.into_iter().take(limit).map(|item| {
                let id = item.id;
                let first = self.selection.placed.borrow_mut().insert(id);
                let tracked = first.then(|| self.row_handle(id, focus::TASK, cx));
                let range = item.day_range().filter(|(a, b)| a != b);
                let title = if let Some((a, b)) = range {
                    let marker = if date == a {
                        "→"
                    } else if date == b {
                        "←"
                    } else {
                        "↔"
                    };
                    format!("{marker} {}", item.title)
                } else {
                    item.title.clone()
                };
                let time = item
                    .schedule
                    .block
                    .filter(|_| range.is_none())
                    .map(|(start, _)| format!("{:02}:{:02}", start / 60, start % 60));
                let hint = match &time {
                    Some(time) if !timed => format!("{} · {time}", item.title),
                    _ => item.title.clone(),
                };
                div()
                    .flex()
                    .items_center()
                    .when(horizontal, |s| s.flex_1().min_w_0())
                    .h(px(ENTRY_HEIGHT))
                    .flex_shrink_0()
                    .child(self.tick(item, p, cx))
                    .child(
                        div()
                            .id(("entry", id as u64))
                            .map(|el| self.task_control(el, item, p, cx))
                            .when_some(tracked, |s, handle| s.track_focus(&handle))
                            .debug_selector(|| {
                                if item.schedule.extra_days > 0 {
                                    format!("calendar-range-{date}")
                                } else {
                                    "calendar-entry".into()
                                }
                            })
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_detail()
                            .cursor_pointer()
                            .tooltip(planning::hint(hint))
                            .when(item.done, |s| s.text_color(p.muted))
                            .hover(move |s| s.text_color(p.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(item.done, |s| s.line_through())
                                    .child(title),
                            )
                            .when_some(time.filter(|_| timed), |s, time| {
                                s.child(
                                    div()
                                        .debug_selector(|| "calendar-time".into())
                                        .flex_shrink_0()
                                        .text_caption()
                                        .text_color(p.muted)
                                        .when(item.done, |s| s.line_through())
                                        .child(time),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                    this.open(Panel::Menu(id), e.position, cx)
                                }),
                            )
                            .map(|el| {
                                let offset =
                                    item.day_range().map_or(Duration::zero(), |(a, _)| date - a);
                                self.task_drag_at(el, item, offset, cx)
                            })
                            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.open(Panel::Inspect(id, None), e.position(), cx)
                            })),
                    )
            }))
            .when(count > limit, |s| {
                s.child(
                    div()
                        .id(("more", key))
                        .map(|el| ui::keyboard_control(el, p))
                        .role(Role::Button)
                        .aria_label(format!("Show {} more tasks for {name}", count - limit))
                        .px_1()
                        .cursor_pointer()
                        .text_detail()
                        .text_color(p.accent)
                        .child(format!("+{} more", count - limit))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.open(Panel::List(place), e.position(), cx)
                        })),
                )
            })
    }

    /// Whether the window is too narrow for tasks in the month grid.
    pub(super) fn compact_calendar(&self, w: &Window) -> bool {
        content_width(w, self.sidebar) < 900.
    }

    /// The height of each week's row in the month grid.
    fn week_height(&self, rows: usize, w: &Window) -> f32 {
        // Month navigation, goal strip, weekday headings and a gap below.
        let mut reserved = 48. + 42. + 28. + 4.;
        if !self.selection.ids.is_empty() && self.editors.panel().is_none() {
            reserved += 40.;
        }
        if self.guide {
            reserved += 56.;
        }
        ((f32::from(workspace_size(w).height) - reserved) / rows as f32).floor()
    }

    /// The Calendar page's tasks, in the order first drawn.
    pub(super) fn grid_ids(&self, w: &Window) -> Vec<i64> {
        if self.compact_calendar(w) {
            return self.day_list_items().iter().map(|i| i.id).collect();
        }
        let rows = weeks(self.selected);
        let height = self.week_height(rows.len(), w);
        let month = Placement::new(Horizon::Month, self.selected);
        let mut cells = vec![(month, content_width(w, self.sidebar), true)];
        for monday in rows {
            for day in 0..7 {
                let date = monday + Duration::days(day);
                cells.push((Placement::new(Horizon::Today, date), height, false));
            }
            cells.push((Placement::new(Horizon::Week, monday), height, false));
        }
        let mut seen = std::collections::HashSet::new();
        let mut ids = vec![];
        for (place, extent, horizontal) in cells {
            let items = self.planner.items().iter().filter(|i| place.shows(i));
            let limit = entry_limit(extent, horizontal, items.clone().count());
            let shown = items.take(limit).map(|i| i.id);
            ids.extend(shown.filter(|&id| seen.insert(id)));
        }
        ids
    }

    pub(super) fn calendar_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let width = content_width(w, self.sidebar);
        let compact = self.compact_calendar(w);
        let calendar = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(if compact { 40. } else { 48. }))
                    .flex_shrink_0()
                    .child(self.period_heading(
                        calendar_heading(self.selected),
                        if compact { HEADING } else { DISPLAY },
                        p,
                        w,
                        cx,
                    ))
                    .children(self.availability_status(p, cx)),
            );
        if compact {
            // Share one summary row so even six-week months leave room for tasks.
            return calendar
                .child(div().flex().gap_2().flex_shrink_0().children(
                    [Horizon::Month, Horizon::Week].map(|lane| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.compact_goals(lane, p, cx))
                    }),
                ))
                .child(
                    div()
                        .id("compact-calendar-body")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.compact_grid(p, w, cx))
                        .child(
                            self.compact_day_list(p, cx)
                                .min_h(px(82.))
                                .border_t_1()
                                .border_color(p.line),
                        ),
                );
        }
        let rows = weeks(self.selected);
        // Seven days and the week goals share the width inside the page padding.
        let timed = (width - 24.) / 8. >= TIMED_WIDTH;
        let height = self.week_height(rows.len(), w);
        self.selection.placed.borrow_mut().clear();
        calendar
            .child(div().flex().h(px(42.)).flex_shrink_0().child(self.cell(
                Placement::new(Horizon::Month, self.selected),
                width,
                true,
                false,
                p,
                cx,
            )))
            .child(
                div()
                    .flex()
                    .py_1()
                    .text_caption()
                    .text_color(p.muted)
                    .children(
                        [
                            "Mon",
                            "Tue",
                            "Wed",
                            "Thu",
                            "Fri",
                            "Sat",
                            "Sun",
                            "Week goals",
                        ]
                        .into_iter()
                        .map(|label| div().flex_1().px_2().child(label)),
                    ),
            )
            .child(
                div()
                    .id("calendar-grid")
                    .border_t_1()
                    .border_l_1()
                    .border_color(p.line)
                    .role(Role::Grid)
                    .aria_label(calendar_heading(self.selected))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows.into_iter().map(|monday| {
                        let week = Placement::new(Horizon::Week, monday);
                        div()
                            .id((
                                "calendar-week",
                                monday.num_days_from_ce().cast_unsigned() as usize,
                            ))
                            .role(Role::Row)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(CELL_MIN))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .children((0..7).map(|day| {
                                        self.cell(
                                            Placement::new(
                                                Horizon::Today,
                                                monday + Duration::days(day),
                                            ),
                                            height,
                                            false,
                                            timed,
                                            p,
                                            cx,
                                        )
                                    }))
                                    .child(self.cell(week, height, false, timed, p, cx)),
                            )
                    })),
            )
    }
}

#[core::prelude::v1::test]
fn calendar_boundaries() {
    let end = "2026-12-31".parse().unwrap();
    let start = "2027-01-01".parse().unwrap();
    assert_eq!(relative_title(Horizon::Today, start, end), "Tomorrow");
    assert_eq!(relative_title(Horizon::Week, start, end), "This week");
    assert_eq!(relative_title(Horizon::Month, start, end), "Next month");
    assert_eq!(relative_title(Horizon::Year, end, start), "Last year");
    let leap = "2028-02-29".parse().unwrap();
    assert_eq!(shift(leap, Horizon::Year, 1).to_string(), "2029-02-28");
    assert_eq!(shift(leap, Horizon::Month, -2).to_string(), "2027-12-29");
    assert_eq!(weeks("2021-02-01".parse().unwrap()).len(), 4);
    let dec = weeks("2026-12-01".parse().unwrap());
    assert_eq!(dec.len(), 5);
    assert_eq!(dec[4].iso_week().week(), 53);
    assert_eq!(dec[4], weeks("2027-01-01".parse().unwrap())[0]);
    assert_eq!(weeks("2028-02-29".parse().unwrap()).len(), 5);
    assert_eq!(weeks("2026-03-01".parse().unwrap()).len(), 6);
}

#[core::prelude::v1::test]
fn period_labels_keep_years_unambiguous() {
    let today = "2026-12-31".parse().unwrap();
    let jan = "2027-01-01".parse().unwrap();
    assert_eq!(period_label(Horizon::Today, today, today), "Thu 31 Dec");
    assert_eq!(period_label(Horizon::Today, jan, today), "Fri 1 Jan 2027");
    assert_eq!(
        period_label(Horizon::Week, jan, today),
        "28 Dec 2026 – 3 Jan 2027"
    );
    assert_eq!(
        period_label(Horizon::Week, "2027-01-04".parse().unwrap(), today),
        "4–10 Jan 2027"
    );
    assert_eq!(
        period_label(Horizon::Week, "2025-03-31".parse().unwrap(), today),
        "31 Mar – 6 Apr 2025"
    );
    assert_eq!(
        period_label(Horizon::Week, "2026-12-14".parse().unwrap(), today),
        "14–20 Dec"
    );
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn calendar_drag_keeps_long_titles_compact() {
    let root = tempfile::tempdir().unwrap();
    let day = "2027-03-03".parse().unwrap();
    let db = Workspace::open(root.path(), false, day).unwrap();
    let title = "Revise the manuscript and incorporate reviewer feedback ".repeat(4);
    db.commit(Change::Create {
        title: title.clone(),
        place: Placement::new(Horizon::Today, day),
        parent: None,
        schedule: Schedule::default(),
        project: None,
    })
    .unwrap();
    let items = db.load().unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut board = Board::new(db.clone(), items, vec![], false, w, cx);
        board.page = Page::CalendarGrid;
        board.selected = day;
        board
    });
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_resize(size(px(1180.), px(680.)));
    draw(cx);
    // Start a whole number of pixels from the entry's fractional origin.
    let entry = cx.debug_bounds("calendar-entry").unwrap();
    let start = entry.origin + point(px(32.), px(10.));
    let pointer = start + point(px(12.), px(6.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    let preview = cx.debug_bounds("task-drag-preview").unwrap();
    assert_eq!(preview.size.height, px(26.));
    assert!(
        preview.size.width > px(60.) && preview.size.width <= px(180.),
        "{preview:?}"
    );
    let pointer = point(px(120.), px(160.));
    cx.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    let preview = cx.debug_bounds("task-drag-preview").unwrap();
    assert_eq!(preview.origin, pointer + point(px(10.), px(12.)));
    let is_dragging = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            board
                .read(cx)
                .task_drag
                .as_ref()
                .and_then(WeakEntity::upgrade)
                .is_some()
        })
    };
    assert!(is_dragging(cx));
    let viewport = cx.update(|w, _| w.viewport_size());
    let pointer = point(viewport.width - px(2.), viewport.height - px(2.));
    cx.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    let preview = cx.debug_bounds("task-drag-preview").unwrap();
    assert!(preview.right() <= viewport.width && preview.bottom() <= viewport.height);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(pointer, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("task-drag-preview").is_none());
    assert!(!is_dragging(cx));
    let saved = db.load().unwrap();
    assert_eq!(saved[0].title, title);
    assert_eq!(saved[0].period, Some(day));

    let target = cx
        .debug_bounds("calendar-Today-2027-03-04")
        .unwrap()
        .center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        start + point(px(12.), px(6.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    draw(cx);
    cx.simulate_mouse_move(target, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert!(is_dragging(cx));
    cx.simulate_mouse_up(target, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    draw(cx);
    assert!(!is_dragging(cx));
    assert!(cx.debug_bounds("task-drag-preview").is_none());
    assert_eq!(db.load().unwrap()[0].period, day.succ_opt());
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn selection_badge_follows_the_date_and_today_opens_the_day_list() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let other = today
        .with_day(if today.day() == 1 { 2 } else { 1 })
        .unwrap();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| {
        let mut board = Board::new(db, vec![], vec![], false, w, cx);
        board.page = Page::CalendarGrid;
        board.guide = false;
        board.selected = other;
        board
    });
    // Allow all six rows to be visible even at minimum window width.
    for width in [480., 1180.] {
        cx.simulate_resize(size(px(width), px(1000.)));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let badge = cx.debug_bounds("calendar-selected-badge").unwrap();
        assert_eq!(badge.size, size(px(22.), px(22.)));
        let other_center = badge.center();
        assert!(badge.left() >= px(0.) && badge.right() <= px(width));
        let at = cx.debug_bounds("calendar-today-label").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("calendar-today-label").is_none());
        let badge = cx.debug_bounds("calendar-selected-badge").unwrap();
        assert!(badge.contains(&at));
        if width < 900. {
            cx.simulate_click(other_center, Modifiers::default());
            cx.run_until_parked();
        }
    }
    cx.update(|_, cx| {
        let b = board.read(cx);
        assert_eq!(b.selected, today);
        assert!(matches!(b.editors.panel(), Some(Panel::List(place)) if place.date == today));
    });
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn compact_period_headings_preserve_the_day_selected_in_a_cross_year_week() {
    let root = tempfile::tempdir().unwrap();
    let date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    let db = Workspace::open(root.path(), false, today_date()).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], true, w, cx));
    cx.simulate_resize(size(px(480.), px(440.)));
    board.update_in(cx, |b, w, cx| {
        b.navigate_to(Page::Week, w, cx);
        b.open(Panel::DatePicker, Point::default(), cx);
        b.select_period(date, w, cx);
        assert!(b.page == Page::Week && b.editors.panel().is_none());
    });
    for page in [
        Page::Week,
        Page::Day,
        Page::Month,
        Page::Year,
        Page::CalendarGrid,
    ] {
        board.update_in(cx, |b, w, cx| {
            b.navigate_to(page, w, cx);
            assert_eq!(b.selected, date);
        });
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let heading = cx.debug_bounds("period-heading").unwrap();
        assert!(
            heading.left() >= px(0.) && heading.right() <= px(480.) && heading.size.width > px(0.),
            "{} {heading:?}",
            page.title()
        );
        if page == Page::Week {
            let pencil = cx.debug_bounds("note-pencil-Week-2026-12-28").unwrap();
            assert!(pencil.left() >= heading.right() && pencil.right() <= px(480.));
        }
        if page == Page::Day
            && let Some(manage) = cx.debug_bounds("calendar-manage")
        {
            assert!(manage.left() >= heading.right() && manage.right() <= px(480.));
        }
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn lane_picker_stays_below_the_header_without_resizing_the_lane() {
    let root = tempfile::tempdir().unwrap();
    let today = today_date();
    let db = Workspace::open(root.path(), false, today).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, vec![], vec![], false, w, cx));
    let draw = |cx: &mut VisualTestContext| cx.update(|w, cx| w.draw(cx).clear(cx));

    for width in [480., 1180.] {
        cx.simulate_resize(size(px(width), px(440.)));
        draw(cx);
        board.update(cx, |b, cx| {
            b.guide = false;
            b.reveal_lane(Horizon::Week);
            cx.notify();
        });
        draw(cx);

        let trigger = cx.debug_bounds("lane-browse-Week").unwrap();
        let header = cx.debug_bounds("lane-header-Week").unwrap();
        let neighbour = cx.debug_bounds("lane-header-Month").unwrap();
        assert_eq!(header.bottom(), neighbour.bottom());

        cx.simulate_click(
            point(trigger.left() + px(4.), trigger.center().y),
            Modifiers::default(),
        );
        draw(cx);
        let picker = cx.debug_bounds("property-panel").unwrap();
        assert!(
            picker.top() > header.bottom() && picker.bottom() <= px(440.),
            "{width}: {header:?} {picker:?}"
        );
        assert!(picker.left() >= px(0.) && picker.right() <= px(width));
        cx.simulate_keystrokes("escape");
        draw(cx);

        let right = point(trigger.right() - px(4.), trigger.center().y);
        cx.simulate_click(right, Modifiers::default());
        draw(cx);
        assert_eq!(cx.debug_bounds("property-panel").unwrap(), picker);
        let next = cx.debug_bounds("date-shortcut-Next week").unwrap();
        cx.simulate_click(next.center(), Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("property-panel").is_none());
        assert_eq!(cx.debug_bounds("lane-header-Week").unwrap(), header);
        board.update(cx, |b, _| {
            assert_eq!(
                b.periods[Horizon::Week as usize],
                today + Duration::weeks(1)
            );
        });

        cx.simulate_click(right, Modifiers::default());
        draw(cx);
        assert_eq!(cx.debug_bounds("property-panel").unwrap(), picker);
        let current = cx.debug_bounds("date-shortcut-This week").unwrap();
        cx.simulate_click(current.center(), Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("property-panel").is_none());
        assert_eq!(cx.debug_bounds("lane-header-Week").unwrap(), header);
        board.update(cx, |b, _| {
            assert_eq!(b.periods[Horizon::Week as usize], today)
        });
    }
}

#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
#[::core::prelude::v1::test]
fn narrow_days_leave_out_task_times() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let (items, projects) = db.read_snapshot(true).unwrap();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (board, cx) = app.add_window_view(|w, cx| Board::new(db, items, projects, true, w, cx));
    board.update(cx, |b, _| b.page = Page::CalendarGrid);
    // Seven days, the week goals, the page padding and the sidebar.
    let enough = TIMED_WIDTH * 8. + 24. + SIDEBAR_WIDTH;
    for (width, timed) in [(1180., false), (enough - 1., false), (enough, true)] {
        cx.simulate_resize(size(px(width), px(900.)));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("calendar-entry").is_some());
        let time = cx.debug_bounds("calendar-time");
        assert_eq!(time.is_some(), timed, "{width}");
    }
}
