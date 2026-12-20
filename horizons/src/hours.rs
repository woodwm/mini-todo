use super::*;
use calendar::Dragged;
use chrono::Timelike;
const HOUR: f32 = 84.;

fn clock(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
pub(super) fn range((a, b): (u16, u16)) -> String {
    format!("{}-{}", clock(a), clock(b))
}
pub(super) fn summary(schedule: Schedule) -> String {
    let mut labels = vec![];
    if let Some(block) = schedule.block {
        labels.push(range(block))
    }
    if schedule.repeat != Repeat::Off {
        labels.push(format!("↻ {}", schedule.repeat.label()))
    }
    labels.join("  ")
}

pub(super) fn parse_range(text: &str) -> Result<Option<(u16, u16)>, ()> {
    if text.is_empty() {
        return Ok(None);
    }
    let parse = |s: &str| -> Result<u16, ()> {
        let (h, m) = s.trim().split_once(':').ok_or(())?;
        if m.len() != 2 || h.len() > 2 {
            return Err(());
        }
        let h = h.parse::<u16>().map_err(|_| ())?;
        let m = m.parse::<u16>().map_err(|_| ())?;
        if h > 24 || m > 59 || h == 24 && m != 0 {
            return Err(());
        }
        Ok(h * 60 + m)
    };
    let (a, b) = text.split_once(['-', '–']).ok_or(())?;
    let (a, b) = (parse(a)?, parse(b)?);
    if a >= b {
        return Err(());
    }
    Ok(Some((a, b)))
}

#[derive(Debug)]
struct Block {
    id: i64,
    start: u16,
    end: u16,
    column: usize,
    width: usize,
}

// Greedy interval partitioning. Each connected group shares the same column widths.
fn layout(mut blocks: Vec<(i64, u16, u16)>) -> Vec<Block> {
    blocks.sort_by_key(|&(_, a, b)| (a, b));
    let mut out: Vec<Block> = Vec::new();
    let mut ends = Vec::<u16>::new();
    let mut first = 0;
    for (id, start, end) in blocks {
        if ends.iter().all(|t| *t <= start) {
            for b in &mut out[first..] {
                b.width = ends.len();
            }
            ends.clear();
            first = out.len();
        }
        let col = ends.iter().position(|t| *t <= start).unwrap_or(ends.len());
        if col == ends.len() {
            ends.push(0)
        }
        ends[col] = end.max(start + 20);
        out.push(Block {
            id,
            start,
            end,
            column: col,
            width: 1,
        });
    }
    for b in &mut out[first..] {
        b.width = ends.len()
    }
    out
}

impl Board {
    pub(super) fn change_schedule(
        &mut self,
        id: i64,
        edit: impl FnOnce(&mut Schedule),
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.flush_document(cx) {
            return;
        }
        let item = self.item(id);
        let mut schedule = item.schedule;
        edit(&mut schedule);
        if schedule == item.schedule {
            self.panel = None;
            cx.notify();
        } else {
            self.write(
                item.edit(item.title.clone(), item.placement(today_date()), schedule),
                cx,
            );
        }
    }

    pub(super) fn repeat_editor(
        &self,
        task: &TaskEditor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(p.muted)
                    .child("Repeat on completion"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(Repeat::ALL.into_iter().map(|value| {
                        div()
                            .id(("repeat", value as usize))
                            .cursor_pointer()
                            .rounded_md()
                            .px_1()
                            .py_1()
                            .text_size(px(11.))
                            .bg(p.wash)
                            .when(task.repeat == value, |s| s.bg(p.ink).text_color(p.paper))
                            .child(value.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Panel::Task(task)) = &mut this.panel {
                                    task.repeat = value;
                                }
                                cx.notify()
                            }))
                    })),
            )
    }

    pub(super) fn reveal_hours(&self) {
        let place = Placement::new(Horizon::Today, self.selected);
        let hour = self
            .items
            .iter()
            .filter(|i| place.matches(i))
            .filter_map(|i| i.schedule.block.map(|b| b.0 as usize / 60))
            .min()
            .unwrap_or(8);
        self.timeline
            .set_offset(point(px(0.), px(-(hour.saturating_sub(1) as f32) * HOUR)));
    }
    fn set_hour(&mut self, id: i64, start: Option<u16>, cx: &mut Context<Self>) {
        let item = self.item(id);
        let mut schedule = item.schedule;
        let length = schedule.block.map_or(60, |(a, b)| b - a);
        if start.is_some_and(|s| s + length > 1440) {
            self.error = Some("This block would end after midnight".into());
            cx.notify();
            return;
        }
        schedule.block = start.map(|s| (s, s + length));
        if schedule != item.schedule {
            self.write(
                Change::Edit(
                    id,
                    item.title.clone(),
                    item.placement(self.selected),
                    schedule,
                ),
                cx,
            )
        }
    }

    fn slot(&self, start: u16, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id(("slot", start as usize))
            .email_drop(Destination::Hour(self.selected, Some(start)), p, cx)
            .h(px(HOUR / 2.))
            .cursor_pointer()
            .border_t_1()
            .border_color(if start.is_multiple_of(60) {
                p.line
            } else {
                p.wash
            })
            .hover(move |s| s.bg(p.today))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(
                cx.listener(move |this, d: &Dragged, _, cx| this.set_hour(d.0, Some(start), cx)),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.open_task(
                    None,
                    Placement::new(Horizon::Today, this.selected),
                    Some((start, (start + 60).min(1440))),
                    e.position(),
                    w,
                    cx,
                )
            }))
    }
    fn block(&self, b: Block, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = b.id;
        let item = self.item(id);
        let size = 1. / b.width as f32;
        let height = HOUR * f32::from((b.end - b.start).max(20)) / 60.;
        div()
            .absolute()
            .left(relative(size * b.column as f32))
            .w(relative(size))
            .top(px(HOUR * f32::from(b.start) / 60.))
            .h(px(height))
            .px_1()
            .child(
                div()
                    .id(("block", id as u64))
                    .size_full()
                    .overflow_hidden()
                    .occlude()
                    .rounded_md()
                    .bg(p.today)
                    .border_l_2()
                    .border_color(p.accent)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.wash))
                    .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
                    .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                        if d.0 != id {
                            this.set_hour(d.0, Some(b.start), cx)
                        }
                    }))
                    .on_drag(Dragged(id, item.title.clone()), |d, _, _, cx| {
                        cx.new(|_| d.clone())
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.open(Panel::Menu(id), e.position, cx)
                        }),
                    )
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        this.open(Panel::Inspect(id, None), e.position(), cx)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(self.tick(item, p, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(item.done, |s| s.line_through().text_color(p.muted))
                                    .child(item.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .text_xs()
                            .text_color(p.accent)
                            .child(summary(item.schedule)),
                    ),
            )
    }

    pub(super) fn hours_page(&self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let day = Placement::new(Horizon::Today, self.selected);
        let items = self.items.iter().filter(|i| day.matches(i));
        let blocks = layout(
            items
                .clone()
                .filter_map(|i| i.schedule.block.map(|(a, b)| (i.id, a, b)))
                .collect(),
        );
        let untimed = items.filter(|i| i.schedule.block.is_none());
        let compact = w.viewport_size().width < px(720.);
        let now = Local::now();
        let list = div()
            .id("untimed")
            .email_drop(Destination::Hour(self.selected, None), p, cx)
            .rounded_md()
            .bg(p.wash)
            .p_2()
            .flex_shrink_0()
            .overflow_y_scroll()
            .when(compact, |s| s.max_h(px(104.)))
            .when(!compact, |s| s.w(px(240.)))
            .drag_over::<Dragged>(move |s, _, _, _| s.bg(p.line))
            .on_drop(cx.listener(|this, d: &Dragged, _, cx| this.set_hour(d.0, None, cx)))
            .child(
                div()
                    .id("add-untimed")
                    .cursor_pointer()
                    .p_2()
                    .text_color(p.accent)
                    .child("Any time  ＋")
                    .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                        this.add_at(day, e.position(), w, cx)
                    })),
            )
            .when(untimed.clone().next().is_none(), |s| {
                s.child(
                    div()
                        .text_xs()
                        .p_2()
                        .text_color(p.muted)
                        .child("Drop a task here to clear its time."),
                )
            })
            .children(untimed.map(|i| self.row(i, p, cx)));
        let grid = div()
            .id("hours")
            .track_scroll(&self.timeline)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .children((0..24u16).map(|h| {
                div()
                    .flex()
                    .h(px(HOUR))
                    .child(
                        div()
                            .w(px(55.))
                            .text_xs()
                            .text_color(p.muted)
                            .child(clock(h * 60)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(self.slot(h * 60, p, cx))
                            .child(self.slot(h * 60 + 30, p, cx)),
                    )
            }))
            .child(
                div()
                    .absolute()
                    .left(px(55.))
                    .right_0()
                    .top_0()
                    .children(blocks.into_iter().map(|b| self.block(b, p, cx))),
            )
            .when(self.selected == now.date_naive(), |s| {
                s.child(
                    div()
                        .absolute()
                        .left(px(50.))
                        .right_0()
                        .top(px(
                            HOUR * now.time().num_seconds_from_midnight() as f32 / 3600.
                        ))
                        .h(px(1.))
                        .bg(p.accent),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .px_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(54.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_size(px(if compact { 20. } else { 25. }))
                            .child(self.selected.format("%a, %-d %B %Y").to_string()),
                    )
                    .child(self.controls(5, p, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .when(compact, |s| s.flex_col())
                    .child(list)
                    .child(grid),
            )
    }
}

#[core::prelude::v1::test]
fn time_and_overlap() {
    assert_eq!(parse_range("23:15–24:00"), Ok(Some((1395, 1440))));
    for bad in ["12:60-13:00", "9:30-8:00", "10:00-10:00", "23:15-24:01"] {
        assert!(parse_range(bad).is_err())
    }
    let blocks = layout(vec![
        (1, 60, 120),
        (2, 90, 150),
        (3, 120, 210),
        (4, 210, 240),
    ]);
    assert_eq!(
        blocks
            .iter()
            .map(|b| (b.column, b.width))
            .collect::<Vec<_>>(),
        [(0, 2), (1, 2), (0, 2), (0, 1)]
    );
}
