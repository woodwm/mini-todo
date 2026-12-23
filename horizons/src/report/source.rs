//! A source file named without the folders it was built in, which can name the user.

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SourcePath(String);

impl SourcePath {
    /// Keeps the part of a compiler path that belongs to a crate or to Rust itself.
    pub fn trim(path: &str) -> Option<Self> {
        let path = path.replace('\\', "/");
        let after = |marker: &str| path.split_once(marker).map(|(_, rest)| rest);
        let kept = if path.starts_with("src/") || path.starts_with("crates/") {
            path.clone()
        } else if let Some(rest) = after("/registry/src/") {
            // The first folder names the registry.
            rest.split_once('/')?.1.to_owned()
        } else if path.starts_with("/rustc/") {
            format!("library/{}", after("/library/")?)
        } else if let Some(rest) = after("pc-gpui/crates/core/") {
            format!("mini-todo-core/{rest}")
        } else if let Some(rest) = after("shared/mini-todo-markdown/") {
            format!("mini-todo-markdown/{rest}")
        } else {
            format!("src/{}", path.rsplit_once("/src/")?.1)
        };
        let plain = |c: char| c.is_ascii_alphanumeric() || "._-+/".contains(c);
        let valid = kept.len() <= 160
            && kept.ends_with(".rs")
            && kept.chars().all(plain)
            && kept.split('/').all(|part| !part.is_empty() && part != "..");
        valid.then_some(Self(kept))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_outside_a_crate_are_dropped() {
        for (path, kept) in [
            ("src/board.rs", "src/board.rs"),
            (r"src\board\view.rs", "src/board/view.rs"),
            (
                "crates/bearing-core/src/lib.rs",
                "crates/bearing-core/src/lib.rs",
            ),
            (
                "/Users/ada/.cargo/registry/src/index.crates.io-1949/gpui-0.3.0/src/app.rs",
                "gpui-0.3.0/src/app.rs",
            ),
            (
                r"C:\Users\Ada Smith\.cargo\registry\src\index-1\url-2.5.0\src\lib.rs",
                "url-2.5.0/src/lib.rs",
            ),
            (
                "/rustc/abc123/library/core/src/option.rs",
                "library/core/src/option.rs",
            ),
            (
                "/home/ada/code/pc-gpui/crates/core/src/db.rs",
                "mini-todo-core/src/db.rs",
            ),
            ("/home/ada/private/src/main.rs", "src/main.rs"),
        ] {
            assert_eq!(SourcePath::trim(path).unwrap().as_str(), kept, "{path}");
        }
        for path in [
            "/home/ada/notes.rs",
            "src/My secret.rs",
            "src/../ada.rs",
            "src/notes.txt",
            "",
        ] {
            assert_eq!(SourcePath::trim(path), None, "{path}");
        }
    }
}
