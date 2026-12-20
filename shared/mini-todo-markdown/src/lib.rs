//! Common Markdown parsing, source escaping and GPUI rendering for both desktop apps.
#[cfg(feature = "gui")]
use gpui_kit::{ElementId, SharedString, base::TextView};

pub fn parse(text: &str) -> Option<markdown::mdast::Node> {
    markdown::to_mdast(text, &markdown::ParseOptions::gfm()).ok()
}

#[cfg(feature = "gui")]
/// Callers provide link handling and image policies for their own storage.
pub fn view(id: impl Into<ElementId>, text: impl Into<SharedString>) -> TextView {
    TextView::markdown(id, text)
        .selectable(true)
        .scrollable(false)
}

pub fn escape_text(text: &str, out: &mut String) {
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
}

pub fn link_destination(url: &str) -> String {
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '<' | '>'))
    {
        let inner: String = url
            .chars()
            .map(|c| match c {
                '<' => "%3C".to_string(),
                '>' => "%3E".to_string(),
                '\n' | '\r' => "%0A".to_string(),
                c => c.to_string(),
            })
            .collect();
        format!("<{inner}>")
    } else {
        url.to_string()
    }
}

pub fn link_title(title: &Option<String>) -> String {
    match title {
        Some(t) if !t.is_empty() => {
            format!(" \"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
        }
        _ => String::new(),
    }
}

pub fn code_span(value: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in value.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    let pad = value.starts_with('`')
        || value.ends_with('`')
        || (value.starts_with(' ') && value.ends_with(' ') && !value.trim().is_empty());
    if pad {
        format!("{fence} {value} {fence}")
    } else {
        format!("{fence}{value}{fence}")
    }
}
