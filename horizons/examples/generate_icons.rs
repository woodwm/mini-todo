//! Run on macOS with `cargo run --locked --example generate_icons`.
use image::codecs::ico::{IcoEncoder, IcoFrame};
use resvg::{tiny_skia, usvg};
use std::{error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
    let tree = usvg::Tree::from_data(&fs::read(dir.join("dawn.svg"))?, &usvg::Options::default())?;
    let render = |size: u32, inset: u32| {
        let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
        let scale = (size - 2 * inset) as f32 / tree.size().width();
        let transform = tiny_skia::Transform::from_scale(scale, scale)
            .post_translate(inset as f32, inset as f32);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap.encode_png()
    };
    fs::write(dir.join("dawn.png"), render(1024, 0)?)?;

    let linux = dir.join("linux");
    fs::create_dir_all(&linux)?;
    for size in [16, 32, 48, 64, 128, 256, 512] {
        fs::write(linux.join(format!("{size}x{size}.png")), render(size, 0)?)?;
    }

    let mut frames = Vec::new();
    for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        frames.push(IcoFrame::with_encoded(
            render(size, 0)?,
            size,
            size,
            image::ExtendedColorType::Rgba8,
        )?);
    }
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames)?;
    fs::write(dir.join("Bearing.ico"), ico)?;

    // Match the macOS Dock grid (824 pt artwork on a 1024 pt canvas).
    let tmp = tempfile::tempdir()?;
    let set = tmp.path().join("Bearing.iconset");
    fs::create_dir(&set)?;
    for points in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let size = points * scale;
            let inset = (size * 100 + 512) / 1024;
            let file = format!("icon_{points}x{points}{suffix}.png");
            fs::write(set.join(file), render(size, inset)?)?;
        }
    }
    let status = std::process::Command::new("iconutil")
        .args(["-c", "icns", "-o"])
        .arg(dir.join("Bearing.icns"))
        .arg(set)
        .status()?;
    if !status.success() {
        return Err("iconutil failed".into());
    }
    Ok(())
}
