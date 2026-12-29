//! Ctrl and A takes all of what one is in, and Ctrl and C copies it: what stands in a field first, then one answer, then its
//! whole talk; a page like Usage or the Inbox, a file, the changes, a sheet that lies over it. The kit marks only what a
//! pointer went over, and of a long talk it holds only what is seen. So the place itself is marked here, and it says its
//! words.

#[cfg(test)]
mod tests;

use std::rc::Rc;

use stencil_markdown::{Block, Cell, Inline, Options, parse, plain as letters};
use stencil_ui::css::{Keyword, Property};
use stencil_ui::{Code, Document, Event, EventKind, Key, NodeId, Tag, TextPos};

use crate::nova::Nova;
use crate::press::{drawn, drawn_in, hand};
use crate::shown::chart::Chart;

/// What the words of a place are, where not all of them are drawn or they were written otherwise.
struct Reads(Rc<dyn Fn(&Nova) -> String>);

#[derive(Default)]
struct Taken {
    it: Option<NodeId>,
    /// Where the person pressed last: there they are.
    pressed: Option<NodeId>,
    /// The field that was taken before, and how long its words were.
    field: Option<(NodeId, usize)>,
}

/// All of this can be taken at once, and then it says this.
pub fn reads(doc: &mut Document, node: NodeId, says: impl Fn(&Nova) -> String + 'static) {
    doc.set_state(node, Reads(Rc::new(says)));
    doc.add_class(node, "all");
}

pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.set_state(root, Taken::default());
    doc.on_capture_event(root, EventKind::PointerDown, |doc, ev| {
        let pressed = Some(ev.target);
        take(doc, None, |it| (it.pressed, it.field) = (pressed, None));
        crate::shown::parts_cells(doc);
    });
    doc.on_capture_event(root, EventKind::PointerUp, |doc, _| crate::shown::parts_cells(doc));
}

fn take(doc: &mut Document, now: Option<NodeId>, more: impl FnOnce(&mut Taken)) {
    let root = doc.root();
    let Some(it) = doc.state_mut::<Taken>(root) else { return };
    more(it);
    let was = std::mem::replace(&mut it.it, now);
    if was != now {
        was.filter(|it| doc.is_attached(*it)).into_iter().for_each(|it| doc.remove_class(it, "all-taken"));
        now.into_iter().for_each(|it| doc.add_class(it, "all-taken"));
    }
}

/// Whether this key was one of the two and is done.
pub fn key(doc: &mut Document, ev: &mut Event) -> bool {
    let Some(key) = ev.key.filter(|it| it.modifier().is_none() && !ev.is_prevented()) else { return false };
    let is = |c: char| {
        matches!(key, Key::Char(it) if it.eq_ignore_ascii_case(&c)) && ev.mods.primary && !ev.mods.shift && !ev.mods.alt
    };
    let root = doc.root();
    let (taken, before) =
        doc.state::<Taken>(root).map_or((None, None), |it| (it.it.filter(|it| doc.is_attached(*it)), it.field));
    if let Some(it) = taken.filter(|_| is('c')) {
        ev.prevent();
        hand(doc, move |n| {
            n.later(move |doc, n| {
                let reads = doc.state::<Reads>(it).map(|it| Rc::clone(&it.0));
                let words = reads.map_or_else(|| seen(doc, it), |says| says(n));
                if !words.is_empty() {
                    doc.copy(words);
                }
            })
        });
        return true;
    }
    // A table may have come since the last press.
    if is('c') || ev.mods.primary && key == Key::Other(Code::Insert) {
        crate::shown::parts_cells(doc);
    }
    if !is('a') {
        // One goes on reading with it.
        let stays = matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End);
        take(doc, taken.filter(|_| stays), |it| it.field = None);
        return false;
    }
    let field = doc.focused().filter(|it| doc.matches(*it, "textarea, input"));
    let field = field.map(|it| (it, doc.input_value(it).chars().count())).filter(|it| it.1 > 0);
    if field.is_some() && field != before && taken.is_none() {
        // The kit does that. Once more, and it is what lies around it.
        take(doc, None, |it| it.field = field);
        return false;
    }
    let Some(it) = around(doc, taken) else { return false };
    if let Some((field, end)) = field {
        doc.select_input_range(field, end, end);
    }
    doc.clear_selection();
    take(doc, Some(it), |_| {});
    ev.prevent();
    true
}

/// The smallest place that the person is in, or the next one around what is taken.
fn around(doc: &Document, taken: Option<NodeId>) -> Option<NodeId> {
    let pressed = doc.state::<Taken>(doc.root()).and_then(|it| it.pressed).filter(|it| doc.is_attached(*it));
    let room = doc.top_layer().or_else(|| drawn(doc, ".pane.on .inside"))?;
    let within = |it: &NodeId| std::iter::successors(Some(*it), |it| doc.parent(*it)).any(|it| it == room);
    let from = taken.map_or(pressed, |it| doc.parent(it));
    from.and_then(|it| doc.closest(it, ".all")).filter(within).or_else(|| drawn_in(doc, room, ".all")).or(Some(room))
}

/// The words as they stand there: what is side by side stays on one line.
fn seen(doc: &mut Document, at: NodeId) -> String {
    let display = |doc: &Document, it: NodeId| doc.node(it).style().computed.keyword(Property::Display);
    let holds = |doc: &Document, it: NodeId| {
        std::iter::successors(doc.parent(it), |it| doc.parent(*it))
            .find(|it| display(doc, *it) != Some(Keyword::Inline))
    };
    let (mut out, mut last) = (String::new(), None);
    let mut todo = vec![at];
    while let Some(node) = todo.pop() {
        let hidden = doc.attr(node, "aria-hidden").and_then(|it| it.text()).is_some_and(|it| it == "true");
        if hidden {
            continue;
        }
        let field = matches!(doc.node(node).tag(), Some(Tag::Textarea | Tag::Input));
        if !field && !doc.node(node).is_text() {
            todo.extend(doc.children(node).iter().rev());
            continue;
        }
        let words = if field { doc.input_value(node).to_owned() } else { doc.text_content(node) };
        let lines = if field {
            [doc.rect(node).raw()].into_iter().collect()
        } else {
            doc.text_rects(TextPos::new(doc, node, 0), TextPos::new(doc, node, words.len()))
        };
        let (Some(first), Some(end)) = (lines.first().copied(), lines.last().copied()) else { continue };
        if words.trim().is_empty() || first.h <= 0.0 {
            continue;
        }
        let holder = holds(doc, node);
        if let Some((was, held)) = last.replace((end, holder)) {
            let was: stencil_ui::gfx::Rect = was;
            let middle = first.y + first.h / 2.0;
            let flows = held == holder
                && !matches!(holder.and_then(|it| display(doc, it)), Some(Keyword::Flex | Keyword::Grid));
            out.push_str(match () {
                () if flows => "",
                () if middle > was.y && middle < was.y + was.h => " ",
                () if first.y - was.y - was.h > was.h => "\n\n",
                () => "\n",
            });
        }
        out.push_str(&words);
    }
    out.trim().to_owned()
}

/// What Markdown says, without the signs it is written with.
pub fn plain(text: &str) -> String {
    let options = Options { breaks: true, ..Options::default() };
    blocks(&parse(text, &options).blocks, "\n\n")
}

fn blocks(all: &[Block], between: &str) -> String {
    all.iter().map(block).filter(|it| !it.is_empty()).collect::<Vec<_>>().join(between)
}

fn block(it: &Block) -> String {
    let line = |all: &[Inline]| all.split(|it| matches!(it, Inline::Break)).map(letters).collect::<Vec<_>>().join("\n");
    match it {
        Block::Heading { content, .. } | Block::Paragraph(content) => line(content),
        Block::List { start, tight, items, .. } => {
            let one = |(i, it): (usize, &stencil_markdown::ListItem)| {
                let sign = match (it.task, start) {
                    (Some(done), _) => {
                        if done {
                            "[x] ".into()
                        } else {
                            "[ ] ".into()
                        }
                    }
                    (None, Some(from)) => format!("{}. ", from + i as u64),
                    (None, None) => "- ".to_owned(),
                };
                let more = format!("\n{}", " ".repeat(sign.len()));
                sign + &blocks(&it.blocks, "\n").replace('\n', &more)
            };
            items.iter().enumerate().map(one).collect::<Vec<_>>().join(if *tight { "\n" } else { "\n\n" })
        }
        Block::Table { head, rows, .. } => {
            let cell = |it: &Cell| if let Cell::Inline(it) = it { line(it) } else { String::new() };
            let head = head.iter().map(|it| line(it)).collect::<Vec<_>>().join("\t");
            let rows = rows.iter().map(|it| it.iter().map(cell).collect::<Vec<_>>().join("\t"));
            std::iter::once(head).chain(rows).collect::<Vec<_>>().join("\n")
        }
        Block::Code { text, .. } | Block::Diff { text, .. } => text.trim_end().into(),
        Block::Mermaid { source, .. } => {
            Chart::read(source, true).map_or_else(|| source.trim_end().into(), |it| it.words())
        }
        Block::Math { tex } => tex.trim().into(),
        it => {
            let mut all = vec![];
            it.for_each_nested(&mut |it| all.push(blocks(it, "\n\n")));
            all.join("\n\n")
        }
    }
}
