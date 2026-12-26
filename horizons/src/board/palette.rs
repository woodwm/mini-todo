use super::*;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) paper: Rgba,
    pub(super) field_hover: Rgba,
    pub(super) field_active: Rgba,
    pub(super) field_border: Rgba,
    pub(super) ink: Rgba,
    pub(super) muted: Rgba,
    pub(super) line: Rgba,
    pub(super) wash: Rgba,
    pub(super) accent: Rgba,
    pub(super) today: Rgba,
    /// Whether the focused control draws the keyboard ring: a key was pressed
    /// since the last mouse press.
    pub(super) ring: bool,
}

impl Palette {
    pub(super) fn new(dark: bool) -> Self {
        let color = |light, night| rgb(if dark { night } else { light });
        Self {
            paper: color(0xfffefa, 0x1e2024),
            field_hover: color(0xfaf9f6, 0x242529),
            field_active: color(0xf8f7f4, 0x2b2b2d),
            field_border: color(0xd8d3ca, 0x787a83),
            ink: color(0x292c36, 0xf1eee6),
            muted: color(0x696d78, 0xbbbcc6),
            line: color(0xe8e6e0, 0x363940),
            wash: color(0xf4f2ee, 0x2b2e35),
            accent: color(0xb14426, 0xffa07c),
            today: color(0xfff8f2, 0x282425),
            ring: false,
        }
    }

    pub(super) fn with_ring(self, ring: bool) -> Self {
        Self { ring, ..self }
    }
}

// Rasterize once at Retina resolution. GPUI caches the image across frames.
pub(super) fn landscape() -> Arc<RenderImage> {
    let tree = resvg::usvg::Tree::from_data(
        include_bytes!("../../assets/landscape.svg"),
        &Default::default(),
    )
    .expect("valid landscape");
    let mut pixels = resvg::tiny_skia::Pixmap::new(3000, 330).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(3., 3.),
        &mut pixels.as_mut(),
    );
    // GPUI expects BGRA. Pass the pixels directly to avoid encoding and
    // asynchronously decoding a PNG during the first frame.
    let mut bytes = pixels.take();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(3000, 330, bytes).expect("landscape dimensions");
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}
