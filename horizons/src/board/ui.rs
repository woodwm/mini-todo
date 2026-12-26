use super::*;

/// Text that a screen reader can reach. Plain text children have no
/// accessibility node, and a label node is read from its value.
pub(super) fn readable(
    el: Div,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
) -> Stateful<Div> {
    let text = text.into();
    spoken(el, id, text.clone(), text)
}

/// Text that a screen reader hears in other words than it shows.
pub(super) fn spoken(
    el: Div,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    shown: impl IntoElement,
) -> Stateful<Div> {
    let name = name.into();
    el.id(id)
        .role(Role::Label)
        .aria_label(name.clone())
        .aria_value(name)
        .child(shown)
}

/// A heading that a screen reader can jump to.
pub(super) fn heading(
    el: Div,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    level: usize,
) -> Stateful<Div> {
    let text = text.into();
    el.id(id)
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(text.clone())
        .child(text)
}

/// The accessibility node with this name, in a fresh frame.
#[cfg(all(test, debug_assertions, target_os = "macos", feature = "preview"))]
pub(super) fn node(cx: &mut VisualTestContext, name: &str) -> serde_json::Value {
    cx.run_until_parked();
    let json = cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    });
    let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut nodes = tree["nodes"].as_object().unwrap().values();
    let found = nodes.find(|n| n["aria"]["label"] == name);
    found.unwrap_or_else(|| panic!("no node named {name}: {json}"))["aria"].clone()
}

/// Where the keyboard ring is drawn. It never changes fill, text or layout.
#[derive(Clone, Copy)]
pub(super) enum Ring {
    /// Just inside the edge.
    Inside,
    /// Inside a 1px border, which GPUI paints over the outermost pixel.
    Bordered,
    /// Around an opaque control whose fill would hide the accent.
    Outside,
    /// Inside a transparent control that lies on an accent fill.
    OnAccent,
}

/// The focus style shared by every control. Apply it only when `p.ring` is set.
pub(super) fn ring_style(s: StyleRefinement, p: Palette, ring: Ring) -> StyleRefinement {
    let shadow = |color: Rgba, spread, inset| BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset,
    };
    s.shadow(match ring {
        Ring::Inside => vec![shadow(p.accent, 2., true)],
        Ring::Bordered => vec![shadow(p.accent, 3., true)],
        // The paper shadow is painted over the accent one, leaving a gap.
        Ring::Outside => vec![shadow(p.accent, 4., false), shadow(p.paper, 2., false)],
        Ring::OnAccent => vec![shadow(p.paper, 2., true)],
    })
}

/// Replaces any earlier focus style of the control.
pub(super) fn focus_ring(control: Stateful<Div>, p: Palette, ring: Ring) -> Stateful<Div> {
    control.when(p.ring, |s| s.focus(move |s| ring_style(s, p, ring)))
}

pub(super) fn keyboard_control(control: Stateful<Div>, p: Palette) -> Stateful<Div> {
    focus_ring(control.tab_index(0), p, Ring::Inside)
}

fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .flex_shrink_0()
        .px_2()
        .rounded_md()
        .text_body()
        .cursor_pointer()
}

pub(super) fn primary(id: impl Into<ElementId>, label: &'static str, p: Palette) -> Stateful<Div> {
    primary_button(id, p).aria_label(label).child(label)
}

pub(super) fn primary_button(id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    focus_ring(keyboard_control(button(id), p), p, Ring::Outside)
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
    keyboard_control(button(id), p)
        .aria_label(label)
        .child(label)
        .text_color(p.muted)
        .hover(move |s| s.bg(p.wash).text_color(p.ink))
}

pub(super) fn icon_button(
    id: impl Into<ElementId>,
    label: &'static str,
    symbol: Svg,
    p: Palette,
) -> Stateful<Div> {
    keyboard_control(button(id), p)
        .size(px(28.))
        .px_0()
        .aria_label(label)
        .hover(move |s| s.bg(p.wash))
        .tooltip(planning::hint(label))
        .child(symbol)
}

/// The colour of destructive actions and errors.
pub(super) fn red(p: Palette) -> Rgba {
    if p.paper.r > 0.5 {
        rgb(0xb42436)
    } else {
        rgb(0xff939a)
    }
}

pub(super) fn danger(id: impl Into<ElementId>, label: &'static str, p: Palette) -> Stateful<Div> {
    let red = red(p);
    keyboard_control(button(id), p)
        .aria_label(label)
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
        .text_body()
}

#[derive(IntoElement)]
struct FieldView(Entity<InputState>, &'static str, bool, Palette);

impl RenderOnce for FieldView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(input, name, busy, p) = self;
        let focused = input.focus_handle(cx).is_focused(window);
        div()
            .border_1()
            .rounded_md()
            .border_color(if focused { p.accent } else { p.field_border })
            .child(
                Input::new(&input)
                    .appearance(false)
                    .bordered(false)
                    .disabled(busy)
                    .aria_label(name),
            )
    }
}

/// A text field. The name is for screen readers: a placeholder may be only an example.
pub(super) fn named_field(
    input: &Entity<InputState>,
    name: &'static str,
    busy: bool,
    p: Palette,
) -> Div {
    div()
        .min_w_0()
        .child(FieldView(input.clone(), name, busy, p))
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
            .role(Role::Label)
            .aria_label("Priority")
            .aria_value("Priority")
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
    row_with_field(id, label, value, symbol, p, open, None)
}

/// A property row whose value can be replaced by a text field.
pub(super) fn row_with_field(
    id: impl Into<ElementId>,
    label: &'static str,
    value: String,
    symbol: Svg,
    p: Palette,
    open: bool,
    field: Option<Div>,
) -> Stateful<Div> {
    let color = if open { p.accent } else { p.muted };
    let shown = if field.is_some() {
        String::new()
    } else {
        value.clone()
    };
    div()
        .id(id)
        .role(Role::Button)
        .map(|el| keyboard_control(el, p))
        .aria_label(format!("{label}: {value}"))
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
                .text_body()
                .text_color(if open { p.accent } else { p.ink })
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_body()
                .text_color(color)
                .child(shown),
        )
        .children(field)
        .child(icon(if open { "chevron-up" } else { "chevron-down" }, color).size(px(14.)))
}

pub(super) fn segments(p: Palette) -> Div {
    div().flex().bg(p.wash).rounded_md().p(px(3.))
}

pub(super) fn segment(
    id: impl Into<ElementId>,
    label: impl IntoElement,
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
        .text_detail()
        .text_color(p.ink)
        .when(active, |s| {
            s.bg(p.paper)
                .text_color(p.accent)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |s| s.text_color(p.accent))
        .child(label)
}
