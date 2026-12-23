use super::*;

pub(super) struct ChooserLayout {
    pub(super) width: Pixels,
    pub(super) height: Pixels,
    pub(super) padding: Pixels,
    pub(super) compact: bool,
    pub(super) short: bool,
}

impl ChooserLayout {
    // Only the preview should change size when switching templates.
    pub(super) fn new(view: Size<Pixels>, saving: bool) -> Self {
        let short = view.height < px(500.);
        let compact = short || view.width < px(800.);
        let margin = px(16.);
        let max_height = if saving { px(560.) } else { px(640.) };
        Self {
            width: if compact {
                view.width
            } else {
                (view.width - margin * 2.).min(px(1120.))
            },
            height: if compact {
                view.height
            } else {
                (view.height - margin * 2.).min(max_height)
            },
            padding: if compact { px(16.) } else { px(20.) },
            compact,
            short,
        }
    }
}

#[core::prelude::v1::test]
fn compact_chooser_fills_narrow_or_short_workspaces() {
    for (width, height, short) in [(480., 440., true), (799., 900., false), (1280., 499., true)] {
        for saving in [false, true] {
            let view = size(px(width), px(height));
            let layout = ChooserLayout::new(view, saving);
            assert!(layout.compact);
            assert_eq!(layout.short, short);
            assert_eq!((layout.width, layout.height), (view.width, view.height));
            assert_eq!(layout.padding, px(16.));
        }
    }
}

#[core::prelude::v1::test]
fn desktop_chooser_respects_margins_and_caps() {
    for (width, height, expected_width, expected_height) in [
        (800., 500., 768., 468.),
        (1024., 768., 992., 640.),
        (1152., 672., 1120., 640.),
        (1920., 1080., 1120., 640.),
    ] {
        let view = size(px(width), px(height));
        for saving in [false, true] {
            let layout = ChooserLayout::new(view, saving);
            assert!(!layout.compact && !layout.short);
            assert_eq!(layout.padding, px(20.));
            assert_eq!(layout.width, px(expected_width));
            let cap = if saving { px(560.) } else { px(640.) };
            assert_eq!(layout.height, px(expected_height).min(cap));
        }
    }
}

#[core::prelude::v1::test]
fn large_chooser_fits_research_columns_without_scrolling() {
    let layout = ChooserLayout::new(size(px(1152.), px(800.)), false);
    let count = workflow(1).len() as f32;
    let required = MIN_COLUMN_WIDTH * count + COLUMN_GAP * (count - 1.);
    assert!(layout.width - layout.padding * 2. >= required);
}
