//! The window's measurements. One row at the top holds the window buttons and the
//! toolbar. The workspace fills the rest.
use super::*;
use gpui_kit::component::window_paddings;

/// The height of the top row, with its bottom border.
pub(super) const TITLE_ROW: Pixels = px(44.);

/// What surrounds Bearing's own drawing. On Linux that is a transparent margin for
/// the window's shadow and a 1 px border; elsewhere it is nothing.
pub(super) fn margins(w: &Window) -> Edges<Pixels> {
    let side = |shadow: Pixels| {
        if shadow > px(0.) {
            shadow + px(1.)
        } else {
            shadow
        }
    };
    let shadow = window_paddings(w);
    Edges {
        top: side(shadow.top),
        right: side(shadow.right),
        bottom: side(shadow.bottom),
        left: side(shadow.left),
    }
}

/// The part of the window that Bearing draws in, without its [`margins`].
pub(super) fn view_size(w: &Window) -> Size<Pixels> {
    let margin = margins(w);
    let size = w.viewport_size();
    gpui_kit::size(
        size.width - margin.left - margin.right,
        size.height - margin.top - margin.bottom,
    )
}

/// The right edge of what is visible, in window coordinates like those of the mouse.
pub(super) fn right_edge(w: &Window) -> Pixels {
    margins(w).left + view_size(w).width
}

/// The size of the area below the top row.
pub(super) fn workspace_size(w: &Window) -> Size<Pixels> {
    let mut size = view_size(w);
    size.height -= TITLE_ROW;
    size
}

/// Where the workspace begins, in window coordinates like those of the mouse.
pub(super) fn workspace_top(w: &Window) -> Pixels {
    margins(w).top + TITLE_ROW
}
