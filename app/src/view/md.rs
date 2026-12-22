//! Markdown and plain words, drawn so that a growing text redraws only its last part.

use stencil_markdown::{Block, Cell, Inline, Math, Options, chunks, parse};
use stencil_ui::{Document, EventKind, Key, NodeId, Tag};

use super::Do;

/// The parts a text was drawn in: the source of each, whether its last words were still sharpening, and its node.
#[derive(Default)]
struct Drawn(Vec<(String, bool, NodeId)>);

/// Draws `text` into `node`. `ages` tells how long ago each of its last words came, first to last.
pub fn draw(doc: &mut Document, node: NodeId, text: &str, ages: &[f64]) {
    let mut old = doc.state_mut::<Drawn>(node).map(std::mem::take).unwrap_or_default().0;
    let chunks = chunks(text);
    for gone in old.drain(chunks.len().min(old.len())..) {
        doc.remove(gone.2);
    }
    let last = chunks.len().saturating_sub(1);
    for (i, range) in chunks.into_iter().enumerate() {
        let source = &text[range];
        let ages = if i == last { ages } else { &[] };
        if old.get(i).is_some_and(|(was, fresh, _)| was == source && !fresh && ages.is_empty()) {
            continue;
        }
        let part = doc.create(Tag::Div);
        doc.add_class(part, "ck");
        let mut words = Vec::new();
        let options = Options { math: Math::Off, ..Options::default() };
        Writer { doc, words: &mut words }.blocks(part, &parse(source, &options).blocks);
        sharpen(doc, words, ages);
        let drawn = (source.to_owned(), !ages.is_empty(), part);
        if let Some(slot) = old.get_mut(i) {
            doc.insert_before(node, part, Some(slot.2));
            doc.remove(slot.2);
            *slot = drawn;
        } else {
            doc.append(node, part);
            old.push(drawn);
        }
    }
    doc.set_state(node, Drawn(old));
}

/// Draws words as they are.
pub fn plain(doc: &mut Document, node: NodeId, text: &str, ages: &[f64]) {
    let old = doc.state_mut::<Drawn>(node).map(std::mem::take).unwrap_or_default().0;
    if ages.is_empty() && old.first().is_some_and(|(was, fresh, _)| was == text && !fresh) {
        doc.set_state(node, Drawn(old));
        return;
    }
    for child in doc.children(node).to_vec() {
        doc.remove(child);
    }
    let words = doc.create_text(text);
    doc.append(node, words);
    sharpen(doc, vec![(words, text.to_owned())], ages);
    doc.set_state(node, Drawn(vec![(text.to_owned(), !ages.is_empty(), words)]));
}

/// Gives the last words an element each, as far into its motion as the word is old.
fn sharpen(doc: &mut Document, words: Vec<(NodeId, String)>, ages: &[f64]) {
    let mut ages = ages.iter().rev().peekable();
    for (node, text) in words.into_iter().rev() {
        let mut head = text.as_str();
        let mut before = None;
        let Some(parent) = doc.parent(node) else { continue };
        let after = doc.children(parent).iter().position(|c| *c == node).map_or(0, |i| i + 1);
        let next = doc.children(parent).get(after).copied();
        while !head.trim().is_empty()
            && let Some(age) = ages.next()
        {
            let word = head.trim_end();
            let from =
                word.rfind(char::is_whitespace).map_or(0, |i| i + word[i..].chars().next().map_or(1, char::len_utf8));
            let span = doc.create(Tag::Span);
            doc.add_class(span, "wd");
            doc.set_style(span, format!("animation-delay: -{age:.0}ms"));
            let inside = doc.create_text(&word[from..]);
            doc.append(span, inside);
            let space = doc.create_text(&head[word.len()..]);
            doc.insert_before(parent, space, before.or(next));
            doc.insert_before(parent, span, Some(space));
            before = Some(span);
            head = &head[..from];
        }
        doc.set_text(node, head);
        if ages.peek().is_none() {
            return;
        }
    }
}

struct Writer<'d> {
    doc: &'d mut Document,
    /// The pieces of text, in reading order.
    words: &'d mut Vec<(NodeId, String)>,
}

impl Writer<'_> {
    fn add(&mut self, parent: NodeId, tag: Tag) -> NodeId {
        let node = self.doc.create(tag);
        self.doc.append(parent, node);
        node
    }

    fn text(&mut self, parent: NodeId, text: &str) {
        let node = self.doc.create_text(text);
        self.doc.append(parent, node);
        self.words.push((node, text.to_owned()));
    }

    fn blocks(&mut self, parent: NodeId, blocks: &[Block<'_>]) {
        for block in blocks {
            self.block(parent, block);
        }
    }

    fn block(&mut self, parent: NodeId, block: &Block<'_>) {
        match block {
            Block::Heading { level, content, .. } => {
                let node = self.add(parent, [Tag::H1, Tag::H2, Tag::H3, Tag::H4][usize::from(*level).clamp(1, 4) - 1]);
                self.inlines(node, content);
            }
            Block::Paragraph(content) => {
                let node = self.add(parent, Tag::P);
                self.inlines(node, content);
            }
            Block::List { start, tight, items, .. } => {
                let list = self.add(parent, if start.is_some() { Tag::Ol } else { Tag::Ul });
                if let Some(start) = start.filter(|n| *n != 1) {
                    self.doc.set_attr(list, "start", start.to_string());
                }
                for item in items {
                    let node = self.add(list, Tag::Li);
                    if let Some(done) = item.task {
                        self.text(node, if done { "Done: " } else { "To do: " });
                    }
                    for block in &item.blocks {
                        match block {
                            Block::Paragraph(content) if *tight => self.inlines(node, content),
                            block => self.block(node, block),
                        }
                    }
                }
            }
            Block::Quote(blocks) => {
                let node = self.add(parent, Tag::Blockquote);
                self.blocks(node, blocks);
            }
            Block::Callout { title, blocks, .. } | Block::Details { summary: title, blocks } => {
                let node = self.add(parent, Tag::P);
                let strong = self.add(node, Tag::Strong);
                self.inlines(strong, title);
                self.blocks(parent, blocks);
            }
            Block::Table { head, rows, .. } => {
                let table = self.add(parent, Tag::Table);
                let row = self.add(table, Tag::Tr);
                for cell in head {
                    let node = self.add(row, Tag::Th);
                    self.inlines(node, cell);
                }
                for cells in rows {
                    let row = self.add(table, Tag::Tr);
                    for cell in cells {
                        let node = self.add(row, Tag::Td);
                        match cell {
                            Cell::Inline(content) => self.inlines(node, content),
                            Cell::Severity { text, .. } => self.text(node, text),
                        }
                    }
                }
            }
            Block::Code { text, .. }
            | Block::Diff { text, .. }
            | Block::Mermaid { source: text, .. }
            | Block::Svg { source: text, .. }
            | Block::Math { tex: text }
            | Block::Html(text) => self.code(parent, text),
            Block::Rule => _ = self.add(parent, Tag::Hr),
            other => other.for_each_nested(&mut |blocks| self.blocks(parent, blocks)),
        }
    }

    fn code(&mut self, parent: NodeId, text: &str) {
        let node = self.add(parent, Tag::Div);
        self.doc.add_classes(node, "code raw");
        self.text(node, text.trim_end_matches('\n'));
    }

    fn inlines(&mut self, parent: NodeId, inlines: &[Inline<'_>]) {
        for inline in inlines {
            match inline {
                Inline::Text(text)
                | Inline::Html(text)
                | Inline::Pill { text, .. }
                | Inline::Math { tex: text, .. } => {
                    self.text(parent, text);
                }
                Inline::Swatch { text, .. } => self.text(parent, text),
                Inline::SoftBreak => self.text(parent, " "),
                Inline::Break => {
                    let node = self.add(parent, Tag::Span);
                    self.doc.add_class(node, "nl");
                }
                Inline::Code { text, .. } => {
                    let node = self.add(parent, Tag::Code);
                    self.text(node, text);
                }
                Inline::Link { content, href, .. } => {
                    let node = self.add(parent, Tag::A);
                    self.inlines(node, content);
                    self.link(node, href);
                }
                Inline::Image { alt, src, .. } => {
                    let node = self.add(parent, Tag::A);
                    self.text(node, if alt.is_empty() { src } else { alt });
                    self.link(node, src);
                }
                Inline::Strong(content) => self.inside(parent, Tag::Strong, content),
                Inline::Em(content) => self.inside(parent, Tag::Em, content),
                Inline::Del(content) => self.inside(parent, Tag::Del, content),
            }
        }
    }

    fn inside(&mut self, parent: NodeId, tag: Tag, content: &[Inline<'_>]) {
        let node = self.add(parent, tag);
        self.inlines(node, content);
    }

    /// Only web pages open. What an agent writes cannot start anything else.
    fn link(&mut self, node: NodeId, href: &str) {
        if !(href.starts_with("https://") || href.starts_with("http://")) {
            return;
        }
        let href = href.to_owned();
        self.doc.set_attr(node, "title", href.clone());
        self.doc.set_attr(node, "tabindex", "0");
        self.doc.set_attr(node, "role", "link");
        let to = href.clone();
        self.doc.on_event(node, EventKind::KeyDown, move |doc, ev| {
            if ev.key == Some(Key::Enter) {
                ev.prevent();
                doc.emit(ev.current, Do::Open(to.clone()));
            }
        });
        self.doc.on_event(node, EventKind::Click, move |doc, ev| {
            doc.emit(ev.current, Do::Open(href.clone()));
        });
    }
}
