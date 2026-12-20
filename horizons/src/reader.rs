// Convert once at import time. No raw HTML, remote images or executable links
// are needed by either of the two notes views.
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use mini_todo_markdown::{code_span, link_destination};

pub fn web_link(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn literal(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        if r"\`*_[]<>~|".contains(c) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

fn convert(node: &Handle, depth: usize) -> Option<String> {
    if depth > 64 {
        return None;
    }
    let (tag, href) = match &node.data {
        NodeData::Text { contents } => {
            let text = contents.borrow();
            let mut out = String::new();
            for ch in text.chars() {
                if ch.is_ascii_whitespace() {
                    if !out.ends_with(' ') {
                        out.push(' ')
                    }
                } else {
                    out.push(ch)
                }
            }
            return Some(literal(&out));
        }
        NodeData::Document => ("", None),
        NodeData::Element { name, attrs, .. } => {
            let tag = name.local.as_ref();
            if matches!(
                tag,
                "script"
                    | "style"
                    | "head"
                    | "iframe"
                    | "object"
                    | "svg"
                    | "template"
                    | "noscript"
                    | "form"
                    | "video"
                    | "audio"
                    | "img"
            ) {
                return Some(String::new());
            }
            let link = attrs
                .borrow()
                .iter()
                .find(|a| tag == "a" && a.name.local.as_ref() == "href" && web_link(&a.value))
                .map(|a| link_destination(a.value.trim()));
            (tag, link)
        }
        _ => return Some(String::new()),
    };
    let mut body = String::new();
    let mut n = 0;
    for child in node.children.borrow().iter() {
        let s = convert(child, depth + 1)?;
        if matches!(tag, "ul" | "ol") && !s.trim().is_empty() {
            n += 1;
            let marker = if tag == "ol" {
                format!("{n}. ")
            } else {
                "- ".to_owned()
            };
            body.push_str(&marker);
            body.push_str(
                &s.trim()
                    .replace('\n', &format!("\n{}", " ".repeat(marker.len()))),
            );
            body.push('\n');
        } else if !matches!(tag, "ul" | "ol") {
            body.push_str(&s)
        }
        if body.len() > 512 * 1024 {
            return None;
        }
    }
    let t = body.trim();
    if t.is_empty() && tag != "br" && tag != "hr" {
        return Some(body);
    }
    let wrap = |prefix: &str, suffix: &str| {
        format!(
            "{}{}{}{}{}",
            if body.starts_with(' ') { " " } else { "" },
            prefix,
            t,
            suffix,
            if body.ends_with(' ') { " " } else { "" }
        )
    };
    Some(match tag {
        "br" => "  \n".into(),
        "hr" => "\n\n---\n\n".into(),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => format!(
            "\n\n{} {t}\n\n",
            "#".repeat(usize::from(tag.as_bytes()[1] - b'0'))
        ),
        "p" | "div" | "ul" | "ol" | "tr" | "section" | "article" => format!("\n\n{t}\n\n"),
        "td" | "th" => format!("{t}  "),
        "strong" | "b" => wrap("**", "**"),
        "em" | "i" => wrap("*", "*"),
        "s" | "del" => wrap("~~", "~~"),
        "code" => code_span(t),
        "blockquote" => format!("\n\n> {}\n\n", t.replace('\n', "\n> ")),
        "a" if href.is_some() => wrap("[", &format!("]({})", href.unwrap())),
        _ => body,
    })
}

fn formatted(html: &str) -> Option<String> {
    if html.len() > 1024 * 1024 {
        return None;
    }
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    let text = convert(&dom.document, 0)?;
    let mut out = String::new();
    for line in text.trim().lines() {
        if line.trim().is_empty() {
            if !out.ends_with("\n\n") {
                out.push('\n')
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    (!out.trim().is_empty()).then(|| out.trim().to_owned())
}

pub fn message(
    sender: Option<&str>,
    date: Option<String>,
    html: Option<&str>,
    text: &str,
) -> String {
    let mut notes = String::new();
    if let Some(sender) = sender {
        notes.push_str(&format!("From: {}\n\n", literal(sender)))
    }
    if let Some(date) = date {
        notes.push_str(&format!("Sent: {date}\n\n"))
    }
    notes.push_str(
        &html
            .and_then(formatted)
            .unwrap_or_else(|| text.trim().replace("\r\n", "\n")),
    );
    notes.trim_end().to_owned()
}

// Version 7 kept a separate read-only copy. If the two texts differ,
// retain the editable notes verbatim and put the message beneath them.
pub fn migrate(notes: &str, html: &str) -> String {
    let plain = mail_parser::decoders::html::html_to_text(html);
    let md = formatted(html).unwrap_or_else(|| plain.trim().to_owned());
    if md.is_empty() {
        return notes.to_owned();
    }
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let normalized = words(notes);
    if normalized.is_empty() || normalized == words(&plain) || normalized == words(&md) {
        return md;
    }
    // The old plain-text copy omitted the Sent line and used "From:".
    let mut body = html;
    let mut original = String::new();
    if let Some(rest) = body.strip_prefix("<p><strong>From</strong> ")
        && let Some((from, remaining)) = rest.split_once("</p>")
    {
        original = format!(
            "From: {}\n\n",
            mail_parser::decoders::html::html_to_text(from)
        );
        body = remaining;
    }
    if body.starts_with("<p><strong>Sent</strong> ")
        && let Some((_, remaining)) = body.split_once("</p>")
    {
        body = remaining
    }
    original.push_str(mail_parser::decoders::html::html_to_text(body).trim());
    if normalized == words(&original) {
        return md;
    }
    if !original.is_empty()
        && let Some((before, after)) = notes.split_once(&original)
    {
        return format!("{before}{md}{after}");
    }
    format!("{notes}\n\n---\n\n### Original email\n\n{md}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formatting_and_links() {
        let md=formatted(r#"<style>bad</style><p onclick="bad">Hello <b>world</b></p><ol><li>One</li><li>Two</li></ol><a href="https://example.org/test">Read</a><img src="https://tracker"><a href="file:///secret">x</a><script>bad()</script>"#).unwrap();
        assert!(md.contains("Hello **world**"));
        assert!(md.contains("1. One\n2. Two"));
        assert!(md.contains("[Read](https://example.org/test)"));
        for s in ["bad", "tracker", "file:", "onclick"] {
            assert!(!md.contains(s))
        }
    }
    #[test]
    fn migrate_preserves_edits() {
        let html = "<p><strong>From</strong> alex@example.com</p><p><strong>Sent</strong> Monday</p><p>Read <b>draft</b></p>";
        let notes = "From: alex@example.com\n\nRead draft";
        let md = migrate(notes, html);
        assert_eq!(md.matches("draft").count(), 1);
        assert!(md.contains("**draft**"));
        assert!(migrate("Keep my changes", html).starts_with("Keep my changes"));
        assert_eq!(migrate("keep", ""), "keep");
    }
}
