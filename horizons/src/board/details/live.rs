// The editor displays a projection. The task and its undo history always use
// source byte offsets, including Markdown hidden from the current line of sight.
use super::*;
use gpui_kit::base::input::{EditorState, RopeExt, TextDecoration, TextDecorationCollection};
#[cfg(all(test, target_os = "macos", feature = "preview"))]
thread_local! {
    pub(super) static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
use markdown::mdast::Node;
use std::ops::Range;

type Span = Range<usize>;

struct Mark {
    outer: Span,
    inner: Span,
    style: HighlightStyle,
    symbol: Option<char>,
    url: Option<String>,
}

impl Mark {
    fn active(&self, cursor: usize) -> bool {
        cursor > self.outer.start
            && (cursor < self.outer.end || (self.symbol.is_some() && cursor == self.outer.end))
    }
}

type Definitions<'a> = std::collections::HashMap<&'a str, &'a str>;

fn collect(node: &Node, source: &str, marks: &mut Vec<Mark>, p: Palette) {
    fn definitions<'a>(node: &'a Node, urls: &mut Definitions<'a>) {
        if let Node::Definition(def) = node {
            urls.entry(&def.identifier).or_insert(&def.url);
        }
        for child in node.children().into_iter().flatten() {
            definitions(child, urls)
        }
    }
    let mut urls = Definitions::new();
    definitions(node, &mut urls);
    collect_marks(node, source, marks, p, &urls);
}

fn collect_marks(
    node: &Node,
    source: &str,
    marks: &mut Vec<Mark>,
    p: Palette,
    urls: &Definitions<'_>,
) {
    let Some(pos) = node.position() else { return };
    let outer = pos.start.offset..pos.end.offset;
    let text = &source[outer.clone()];
    let mut style = HighlightStyle::default();
    let mut inner = outer.clone();
    let children = node.children();
    let mut add = true;
    match node {
        Node::Strong(_) | Node::Heading(_) => style.font_weight = Some(FontWeight::BOLD),
        Node::Emphasis(_) => style.font_style = Some(FontStyle::Italic),
        Node::Delete(_) => style.strikethrough = Some(Default::default()),
        Node::InlineCode(_) => {
            let ticks = text.bytes().take_while(|b| *b == b'`').count();
            inner = outer.start + ticks..outer.end - ticks;
            style.background_color = Some(p.line.into());
        }
        Node::Link(_) | Node::LinkReference(_) => {
            style.color = Some(p.accent.into());
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            });
        }
        Node::ListItem(_) | Node::Blockquote(_) => {
            let (width, symbol) = match text.as_bytes() {
                [b'-' | b'*' | b'+', b' ', b'[', b' ', b']', b' ', ..] => (5, '☐'),
                [b'-' | b'*' | b'+', b' ', b'[', b'x' | b'X', b']', b' ', ..] => (5, '☑'),
                [b'>', ..] => (1, '│'),
                [b'-' | b'+' | b'*', ..] => (1, '•'),
                _ => (0, ' '),
            };
            if width > 0 {
                let end = outer.start + text.find('\n').unwrap_or(text.len());
                marks.push(Mark {
                    outer: outer.start..end,
                    inner: outer.start + width..end,
                    style: Default::default(),
                    symbol: Some(symbol),
                    url: None,
                });
            }
            add = matches!(node, Node::Blockquote(_));
            style.color = Some(p.muted.into());
        }
        Node::Code(_) => style.background_color = Some(p.line.into()),
        Node::Text(_) => {
            // Imported email escapes punctuation, including dots in addresses.
            let mut chars = text.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                if c == '\\' && chars.next_if(|(_, c)| c.is_ascii_punctuation()).is_some() {
                    let start = outer.start + i;
                    marks.push(Mark {
                        outer: start..start + 2,
                        inner: start + 1..start + 2,
                        style: Default::default(),
                        symbol: None,
                        url: None,
                    });
                }
            }
            add = false;
        }
        _ => add = false,
    }
    if add {
        if !matches!(node, Node::Blockquote(_))
            && let Some(children) = children
            && let Some(first) = children.first().and_then(Node::position)
            && let Some(last) = children.last().and_then(Node::position)
        {
            inner = first.start.offset..last.end.offset;
        }
        if inner.start < inner.end && inner.start >= outer.start && inner.end <= outer.end {
            marks.push(Mark {
                outer,
                inner,
                style,
                symbol: None,
                url: match node {
                    Node::Link(link) => Some(link.url.clone()),
                    Node::LinkReference(link) => urls
                        .get(link.identifier.as_str())
                        .map(|url| url.to_string()),
                    _ => None,
                },
            });
        }
    }
    for child in children.into_iter().flatten() {
        collect_marks(child, source, marks, p, urls);
    }
}

#[derive(Default)]
struct Projection {
    text: String,
    // A delimiter disappears entirely or becomes a single list/quote symbol.
    hidden: Vec<(Span, Span)>,
}

impl Projection {
    fn new(source: &str, marks: &[Mark], cursor: usize) -> Self {
        let mut hidden = vec![];
        for mark in marks {
            if mark.active(cursor) {
                continue;
            }
            for span in [
                mark.outer.start..mark.inner.start,
                mark.inner.end..mark.outer.end,
            ] {
                if !span.is_empty() {
                    hidden.push((span, mark.symbol))
                }
            }
        }
        hidden.sort_unstable_by_key(|(s, _)| s.start);
        let mut out = Self::default();
        let mut from = 0;
        for (span, symbol) in hidden {
            if span.start < from {
                continue;
            }
            out.text.push_str(&source[from..span.start]);
            let at = out.text.len();
            if let Some(c) = symbol {
                out.text.push(c);
            }
            from = span.end;
            out.hidden.push((at..out.text.len(), span));
        }
        out.text.push_str(&source[from..]);
        out
    }

    fn display(&self, offset: usize) -> usize {
        let n = self.hidden.partition_point(|(_, s)| s.start < offset);
        if n == 0 {
            return offset;
        }
        let (at, s) = &self.hidden[n - 1];
        at.end + offset.saturating_sub(s.end)
    }

    fn source(&self, offset: usize, right: bool) -> usize {
        let n = self.hidden.partition_point(|(at, _)| {
            at.end < offset || ((right || !at.is_empty()) && at.end == offset)
        });
        if n == 0 {
            return offset;
        }
        let (at, s) = &self.hidden[n - 1];
        s.end + (offset - at.end)
    }

    // Anchor repeated characters to the actual caret, e.g. deleting the
    // second of two identical words must preserve the first one's link.
    fn edit(&self, next: &str, old: &Span, caret: usize) -> (Span, Span) {
        let mut start = self
            .text
            .bytes()
            .zip(next.bytes())
            .take_while(|(a, b)| a == b)
            .count()
            .min(old.start)
            .min(caret);
        while !next.is_char_boundary(start) {
            start -= 1
        }
        let mut tail = self
            .text
            .bytes()
            .rev()
            .zip(next.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(self.text.len() - old.end)
            .min(next.len() - caret);
        while !next.is_char_boundary(next.len() - tail) {
            tail -= 1
        }
        (start..self.text.len() - tail, start..next.len() - tail)
    }
}

struct ChangeSet {
    start: usize,
    removed: String,
    added: String,
    before: Span,
    after: Span,
}

pub(super) struct Live {
    pub field: Entity<EditorState>,
    decorations: TextDecorationCollection,
    projection: Projection,
    pub pending_link: Option<String>,
    marks: Vec<Mark>,
    revealed_at: usize,
    selected: Span,
    raw: Span,
    undo: Vec<ChangeSet>,
    redo: Vec<ChangeSet>,
}

impl Live {
    pub fn new(w: &mut Window, cx: &mut Context<Board>) -> Self {
        let field = cx.new(|cx| {
            EditorState::new(w, cx)
                .line_number(false)
                .folding(false)
                .auto_close(false)
                .searchable(false)
                .soft_wrap(true)
                .placeholder("Add context, links or next steps…")
        });
        let decorations = field.update(cx, |v, cx| v.create_decorations_collection(vec![], cx));
        cx.subscribe_in(&field, w, |b, f, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Focus) {
                b.live_changed(f.clone(), w, cx);
            }
        })
        .detach();
        cx.observe_in(&field, w, |b, f, w, cx| b.live_changed(f, w, cx))
            .detach();
        Self {
            field,
            decorations,
            projection: Default::default(),
            pending_link: None,
            marks: vec![],
            revealed_at: 0,
            selected: 0..0,
            raw: 0..0,
            undo: vec![],
            redo: vec![],
        }
    }

    // Edit and Return have no pointer position. Keep a visible selection,
    // otherwise start on the first full line in the part the user is reading.
    pub fn begin_edit(
        &mut self,
        notes: &Entity<TextareaState>,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        let field = self.field.read(cx);
        if let Some(rows) = field.visible_row_range()
            && !rows.contains(&(field.cursor_position().line as usize))
            && let Some(line) = (rows.start + 1..rows.end)
                .find(|i| *i < field.text().lines_len() && field.text().line_len(*i) > 0)
        {
            let raw = self
                .projection
                .source(field.text().line_start_offset(line), false);
            notes.update(cx, |v, cx| v.set_selected_range(raw..raw, cx));
        }
        let source = notes.read(cx);
        self.refresh(&source.value(), source.selected_range(), true, w, cx);
    }

    pub fn link_at_cursor(&self, cx: &App) -> Option<String> {
        let field = self.field.read(cx);
        let offset = field.cursor();
        self.marks.iter().find_map(|m| {
            let url = m.url.as_ref()?;
            let label =
                self.projection.display(m.inner.start)..self.projection.display(m.inner.end);
            (label.contains(&offset) && crate::reader::web_link(url)).then(|| url.clone())
        })
    }

    pub fn refresh(
        &mut self,
        source: &str,
        range: Span,
        parse: bool,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        self.project(source, range, parse, true, w, cx)
    }

    pub fn read_note(
        &mut self,
        notes: &Entity<TextareaState>,
        parse: bool,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        let field = notes.read(cx);
        self.project(&field.value(), field.selected_range(), parse, false, w, cx);
    }

    fn project(
        &mut self,
        source: &str,
        range: Span,
        parse: bool,
        editing: bool,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        let p = Palette::new(theme::is_dark(w, cx));
        if parse {
            self.marks.clear();
            #[cfg(all(test, target_os = "macos", feature = "preview"))]
            PARSES.set(PARSES.get() + 1);
            if let Some(root) = mini_todo_markdown::parse(source) {
                collect(&root, source, &mut self.marks, p)
            }
        }
        self.raw = range;
        let cursor = if editing { self.raw.end } else { 0 };
        // Ordinary caret motion should not rebuild every decoration in a long email.
        if !parse
            && self
                .marks
                .iter()
                .all(|m| m.active(cursor) == m.active(self.revealed_at))
        {
            self.selected =
                self.projection.display(self.raw.start)..self.projection.display(self.raw.end);
            self.revealed_at = cursor;
            return;
        }
        self.revealed_at = cursor;
        let view = Projection::new(source, &self.marks, cursor);
        self.selected = view.display(self.raw.start)..view.display(self.raw.end);
        let mut styles = vec![];
        for mark in &self.marks {
            let span = view.display(mark.inner.start)..view.display(mark.inner.end);
            styles.push(TextDecoration::new(span, mark.style));
            for part in [
                mark.outer.start..mark.inner.start,
                mark.inner.end..mark.outer.end,
            ] {
                let display = view.display(part.start)..view.display(part.end);
                if !display.is_empty() {
                    styles.push(TextDecoration::new(
                        display,
                        HighlightStyle {
                            color: Some(p.muted.into()),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        self.field.update(cx, |v, cx| {
            let scroll = v.scroll_offset();
            let replaced = v.value().as_ref() != view.text;
            if replaced {
                v.set_value(view.text.clone(), w, cx);
            }
            if v.selected_range() != self.selected {
                v.set_selected_range(self.selected.clone(), cx);
            }
            if replaced {
                v.set_scroll_offset(scroll, cx);
            }
        });
        self.decorations.set(styles, cx);
        self.projection = view;
    }

    pub fn record(&mut self, source: &str, span: Span, added: String, after: Span) {
        self.redo.clear();
        if self.undo.len() >= 256 {
            self.undo.remove(0);
        }
        self.undo.push(ChangeSet {
            start: span.start,
            removed: source[span].to_owned(),
            added,
            before: self.raw.clone(),
            after,
        });
    }

    pub fn history(
        &mut self,
        notes: &Entity<TextareaState>,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) {
        let Some(change) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }) else {
            return;
        };
        let (old, new, range) = if redo {
            (&change.removed, &change.added, &change.after)
        } else {
            (&change.added, &change.removed, &change.before)
        };
        let mut source = notes.read(cx).value().to_string();
        if source.get(change.start..change.start + old.len()) != Some(old.as_str()) {
            self.undo.clear();
            self.redo.clear();
            return;
        }
        source.replace_range(change.start..change.start + old.len(), new);
        notes.update(cx, |v, cx| {
            v.set_value(source.clone(), w, cx);
            v.set_selected_range(range.clone(), cx)
        });
        self.refresh(&source, range.clone(), true, w, cx);
        if redo {
            self.undo.push(change)
        } else {
            self.redo.push(change)
        }
    }

    pub fn sync(
        &mut self,
        notes: &Entity<TextareaState>,
        w: &mut Window,
        cx: &mut Context<Board>,
    ) -> bool {
        let field = self.field.read(cx);
        let selection = field.selected_range();
        let view = &self.projection;
        let changed = field.text() != view.text.as_str();
        if !changed && selection == self.selected {
            return false;
        }
        let mut source = notes.read(cx).value();
        let range = if changed {
            let value = field.value();
            let (old, new) = view.edit(&value, &self.selected, selection.end);
            let mut start = view.source(old.start, true);
            let mut end = view.source(old.end, false);
            if old.is_empty() {
                start = self.raw.start;
                end = start;
            } else {
                // Consume paired markers only when all their content is deleted.
                for m in self.marks.iter().rev() {
                    if start <= m.inner.start && end >= m.inner.end {
                        if view.display(m.outer.start) == view.display(m.inner.start) {
                            start = start.min(m.outer.start);
                        }
                        if view.display(m.outer.end) == view.display(m.inner.end) {
                            end = end.max(m.outer.end);
                        }
                    }
                }
            }
            let added = &value[new.clone()];
            let caret = start + added.len();
            self.record(&source, start..end, added.to_owned(), caret..caret);
            let mut edited = source.to_string();
            edited.replace_range(start..end, added);
            source = edited.into();
            caret..caret
        } else if selection.is_empty() {
            let forward = selection.start > self.selected.start;
            let mut at = view.source(selection.start, forward);
            // A single visible character may have hidden delimiters on both
            // sides. Enter the run even if one arrow key crossed its full width.
            for mark in &self.marks {
                if forward
                    && self.raw.end <= mark.outer.start
                    && at == mark.outer.end
                    && mark.inner.end < at
                {
                    at = mark.inner.end;
                } else if !forward
                    && self.raw.start >= mark.outer.end
                    && at == mark.outer.start
                    && mark.inner.start > at
                {
                    at = mark.inner.start;
                }
            }
            at..at
        } else {
            view.source(selection.start, true)..view.source(selection.end, false)
        };
        notes.update(cx, |v, cx| {
            if changed {
                v.set_value(source.clone(), w, cx);
            }
            v.set_selected_range(range.clone(), cx);
        });
        if !changed && !selection.is_empty() {
            self.selected = selection;
            self.raw = range;
        } else {
            self.refresh(&source, range, changed, w, cx);
        }
        changed
    }
}

#[cfg(test)]
#[core::prelude::v1::test]
fn projection_shows_only_active_syntax() {
    let src = "## Title\n\n- [x] **café** and [paper](https://example.org)\n- *more*";
    let mut marks = vec![];
    collect(
        &mini_todo_markdown::parse(src).unwrap(),
        src,
        &mut marks,
        Palette::new(false),
    );
    let view = Projection::new(src, &marks, 0);
    assert_eq!(view.text, "Title\n\n☑ café and paper\n• more");
    let at = src.find("fé").unwrap();
    assert_eq!(view.source(view.display(at), true), at);
    let active = Projection::new(src, &marks, at);
    assert_eq!(active.text, "Title\n\n- [x] **café** and paper\n• more");
    let at = src.find("paper").unwrap() + 2;
    let active = Projection::new(src, &marks, at);
    assert_eq!(
        active.text,
        "Title\n\n- [x] café and [paper](https://example.org)\n• more"
    );
    for (offset, _) in view.text.char_indices() {
        for bias in [true, false] {
            let raw = view.source(offset, bias);
            assert!(src.is_char_boundary(raw));
            assert_eq!(view.display(raw), offset);
        }
    }
}

#[cfg(all(test, target_os = "macos", feature = "preview"))]
#[core::prelude::v1::test]
fn open_notes_take_the_colours_of_a_new_theme() {
    let root = tempfile::tempdir().unwrap();
    let db = Workspace::open(root.path(), true, today_date()).unwrap();
    let mut items = db.load().unwrap();
    let id = items[0].id;
    items[0].notes = "[paper](https://example.org)".into();
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let win = app.add_window(|w, cx| Board::new(db, items, vec![], true, w, cx));
    win.update(&mut app, |b, w, cx| {
        b.open(Panel::Inspect(id, None), point(px(60.), px(90.)), cx);
        b.prepare_details(w, cx);
        b.expand_document(w, cx);
    })
    .unwrap();
    for (choice, dark) in [(theme::Choice::Dark, true), (theme::Choice::Light, false)] {
        app.update(|cx| choice.apply(cx));
        app.run_until_parked();
        win.update(&mut app, |b, _, _| {
            let live = b.editors.full.as_ref().unwrap().1.live.as_ref().unwrap();
            let link = live.marks.iter().find(|m| m.url.is_some()).unwrap();
            assert_eq!(link.style.color, Some(Palette::new(dark).accent.into()));
        })
        .unwrap();
    }
}
