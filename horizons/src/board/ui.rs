use super::*;

fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .flex_shrink_0()
        .px_2()
        .rounded_md()
        .text_sm()
        .cursor_pointer()
}

pub(super) fn primary(id: impl Into<ElementId>, label: &'static str, p: Palette) -> Stateful<Div> {
    primary_button(id, p).child(label)
}

pub(super) fn primary_button(id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    button(id)
        .px_3()
        .bg(p.accent)
        .text_color(p.paper)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.88))
}

pub(super) fn secondary(
    id: impl Into<ElementId>,
    label: &'static str,
    p: Palette,
) -> Stateful<Div> {
    button(id)
        .child(label)
        .text_color(p.muted)
        .hover(move |s| s.bg(p.wash).text_color(p.ink))
}

pub(super) fn danger(id: impl Into<ElementId>, label: &'static str, p: Palette) -> Stateful<Div> {
    let red = if p.paper.r > 0.5 {
        rgb(0xb42436)
    } else {
        rgb(0xff939a)
    };
    button(id)
        .child(label)
        .text_color(red)
        .bg(red.opacity(0.09))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(red).text_color(p.paper))
}

pub(super) fn footer(p: Palette) -> Div {
    div()
        .flex()
        .justify_end()
        .items_center()
        .gap_2()
        .border_t_1()
        .border_color(p.line)
        .pt_3()
        .text_sm()
}

#[derive(IntoElement)]
struct FieldView(Entity<InputState>, bool, Palette);

impl RenderOnce for FieldView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(input, busy, p) = self;
        let focused = input.focus_handle(cx).is_focused(window);
        div()
            .border_1()
            .rounded_md()
            .border_color(if focused { p.accent } else { p.field_border })
            .child(
                Input::new(&input)
                    .appearance(false)
                    .bordered(false)
                    .disabled(busy),
            )
    }
}

pub(super) fn field(input: &Entity<InputState>, busy: bool, p: Palette) -> Div {
    div().min_w_0().child(FieldView(input.clone(), busy, p))
}

pub(super) fn task_title(item: &Item, p: Palette) -> Div {
    let title = div()
        .min_w_0()
        .when(item.done, |s| s.line_through().text_color(p.muted))
        .child(item.title.clone());
    if !item.priority {
        return title;
    }
    let id = item.id;
    div().flex().items_start().gap_1().child(title).child(
        div()
            .id(("priority", id as u64))
            .debug_selector(|| "task-priority".into())
            .flex_shrink_0()
            .pt(px(3.))
            .tooltip(planning::hint("Priority"))
            .child(icon("star-fill", p.accent).size(px(14.))),
    )
}

pub(super) fn row(
    id: impl Into<ElementId>,
    label: &'static str,
    value: String,
    symbol: Svg,
    p: Palette,
) -> Stateful<Div> {
    row_expanded(id, label, value, symbol, p, false)
}

pub(super) fn row_expanded(
    id: impl Into<ElementId>,
    label: &'static str,
    value: String,
    symbol: Svg,
    p: Palette,
    open: bool,
) -> Stateful<Div> {
    let color = if open { p.accent } else { p.muted };
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(32.))
        .px_2()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .when(open, |s| s.bg(p.today))
        .hover(move |s| s.bg(p.wash))
        .child(symbol)
        .child(
            div()
                .text_sm()
                .text_color(if open { p.accent } else { p.ink })
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_sm()
                .text_color(color)
                .child(value),
        )
        .child(icon(if open { "chevron-up" } else { "chevron-down" }, color).size(px(14.)))
}

pub(super) fn segments(p: Palette) -> Div {
    div().flex().bg(p.wash).rounded_md().p(px(3.))
}

pub(super) fn segment(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .text_center()
        .py(px(3.))
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(p.ink)
        .when(active, |s| {
            s.bg(p.paper)
                .text_color(p.accent)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |s| s.text_color(p.accent))
        .child(label)
}
