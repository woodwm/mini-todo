//! Bearing's text styles. Views choose a style by purpose, so one role reads the same on every
//! page. Sizes are logical pixels.
//!
//! Regular is the normal weight and semibold marks emphasis. Georgia is for the names of pages
//! and periods; everything else uses the system font.

use gpui_kit::{Styled, px};

const SERIF: &str = "Georgia";

pub(super) trait TypeScale: Styled + Sized {
    fn style_text(self, size: f32, line: f32) -> Self {
        self.text_size(px(size)).line_height(px(line))
    }

    /// Short supplements in dense grids: hour labels, weekday names, key hints. The smallest
    /// size Bearing draws.
    fn text_caption(self) -> Self {
        self.style_text(12., 16.)
    }

    /// Information beside a title that must be read: times, deadlines, counts, errors.
    fn text_detail(self) -> Self {
        self.style_text(13., 18.)
    }

    /// Task titles, buttons, fields, menus and navigation.
    fn text_body(self) -> Self {
        self.style_text(14., 20.)
    }

    /// Writing and reading a note on its own page.
    fn text_reading(self) -> Self {
        self.style_text(16., 26.)
    }

    /// The toolbar title and compact period headings.
    fn text_title(self) -> Self {
        self.style_text(18., 24.)
    }

    /// Sections of a page and the periods inside a planner.
    fn text_heading(self) -> Self {
        self.style_text(22., 28.)
    }

    /// The name of a page or of a Horizons column.
    fn text_display(self) -> Self {
        self.style_text(26., 34.)
    }

    fn serif(self) -> Self {
        self.font_family(SERIF)
    }
}

impl<T: Styled> TypeScale for T {}

pub(super) const HEADING: f32 = 22.;
pub(super) const DISPLAY: f32 = 26.;

// A new size belongs above, not in a view. A view that really needs its own says why on the
// line before, in a comment that starts with "Own size:".
#[cfg(test)]
#[test]
fn views_use_the_shared_text_styles() {
    fn visit(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.ends_with("type_scale.rs")
            {
                let source = std::fs::read_to_string(&path).unwrap();
                let lines: Vec<_> = source.lines().collect();
                for (n, line) in lines.iter().enumerate() {
                    let raw = [
                        ".text_xs(",
                        ".text_sm(",
                        ".text_base(",
                        ".text_lg(",
                        ".text_xl(",
                        ".text_2xl(",
                        ".text_3xl(",
                        ".text_size(",
                        "\"Georgia\"",
                    ]
                    .iter()
                    .any(|raw| line.contains(raw));
                    let explained = n > 0 && lines[n - 1].trim().starts_with("// Own size:");
                    if raw && !explained {
                        found.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                    }
                }
            }
        }
    }
    let mut found = Vec::new();
    visit(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert!(
        found.is_empty(),
        "use a style from type_scale.rs:\n{}",
        found.join("\n")
    );
}
