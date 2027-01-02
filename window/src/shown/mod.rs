//! What stands in the middle of an answer and can be used: a table one sorts, a chart one touches, cards beside each other, numbers,
//! steps, colours.
//! Agents write them as Markdown, so whoever does not draw them has their words.

mod amount;
pub mod card;
#[cfg(test)]
pub mod card_tests;
pub mod chart;
mod day;
mod drawing;
#[cfg(test)]
mod far_tests;
mod lines;
#[cfg(test)]
mod money_tests;
#[cfg(test)]
mod over_look;
#[cfg(test)]
mod over_tests;
pub mod parts;
pub mod picks;
pub mod pictures;
mod slide;
mod sort;
pub mod sums;
#[cfg(test)]
pub mod sums_tests;
#[cfg(test)]
pub mod tests;

use std::borrow::Cow;

use nova_model::{ItemId, ThingId};
use stencil_markdown_view::{Embed, MarkdownCopy, register_embed};
use stencil_ui::css::{Keyword, Property};
use stencil_ui::input::SelectionSerializer;
use stencil_ui::{Document, NodeId, Sheet, Tag, sheet};

use crate::nova::Nova;

pub const SHEET: Sheet = sheet!("shown.css");
pub const SUMS: Sheet = sheet!("sums.css");

/// The kit draws a fence of this language as we say.
const FENCE: &str = "xychart";

pub fn begins() {
    register_embed(Embed { langs: &["excalidraw", "canvas"], render: drawing::draw, height: drawing::height });
    register_embed(Embed { langs: &[FENCE, "xychart-beta", "pie"], render: chart::draw, height: chart::height });
    register_embed(Embed { langs: parts::LANGS, render: parts::draw, height: parts::height });
    register_embed(Embed { langs: sums::LANGS, render: sums::draw, height: sums::height });
    crate::pages::tiny_begins();
    stencil_markdown_view::alike(crate::talk::rows::alike);
}

/// A fence of Mermaid that is a chart becomes one of ours. What comes behind the beginning of a text changes nothing in it,
/// and a fence that does not say yet what it is comes a little later.
pub fn charts(text: &str) -> Cow<'_, str> {
    const HEAD: &str = "```mermaid\n";
    let mut out = String::new();
    let mut from = 0;
    for (at, _) in text.match_indices(HEAD).filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n')) {
        let inside = &text[at + HEAD.len()..];
        if inside.starts_with("xychart") || inside.starts_with("pie") {
            out += &text[from..at];
            out += "```";
            out += FENCE;
            from = at + HEAD.len() - 1;
        }
    }
    if from == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[from..]) }
}

/// What is taken with the hand is copied as Markdown reads, and a row of a table is one line with its cells apart, so that it is
/// a table wherever it goes. The kit knows that only of rows it lays out itself, and ours are a grid.
pub struct Copies;

impl SelectionSerializer for Copies {
    fn spaced(&self, doc: &Document, node: NodeId) -> bool {
        MarkdownCopy.spaced(doc, node)
    }
    fn before_is_marker(&self, doc: &Document, before: NodeId) -> bool {
        MarkdownCopy.before_is_marker(doc, before)
    }
    fn one_line(&self, doc: &Document, node: NodeId) -> bool {
        doc.node(node).tag() == Some(Tag::Tr)
            && (doc.node(node).style().computed.is(Property::Display, Keyword::Grid)
                || doc.node(node).style().computed.is(Property::Display, Keyword::Flex))
            || MarkdownCopy.one_line(doc, node)
    }
}

/// Parts the cells of all tables, at a press and at the key that copies. While words come nobody needs that.
pub fn parts_cells(doc: &mut Document) {
    for cell in doc.query_all(".even table:not(.md-recs) :is(th, td):not(:first-child)").unwrap_or_default() {
        let first = doc.children(cell).first().copied();
        if first.is_none_or(|it| !doc.has_class(it, "cell-parts")) {
            let tab = doc.create(Tag::I);
            doc.add_class(tab, "cell-parts");
            doc.set_copy_text(tab, Some("\t".into()));
            doc.insert_before(cell, tab, first);
        }
    }
}

pub use sort::is_sorted;

/// The person wants back what they gave to an answer there. `writes`: to change it. `gone`: those words are removed. False: it is
/// changed as words.
pub fn comes_back(
    nova: &mut Nova,
    thing: ThingId,
    item: ItemId,
    given: (&str, &[String]),
    [writes, gone]: [bool; 2],
) -> bool {
    card::comes_back(nova, thing, item, given, writes) || sums::come_back(nova, thing, item, given.0, gone)
}

/// Looks over the tables that were drawn anew.
pub fn tables(doc: &mut Document, root: NodeId) {
    for table in doc.query_all_in(root, ".tbl").unwrap_or_default() {
        cells(doc, table);
    }
    doc.query_all_in(root, ".tbl").unwrap_or_default().into_iter().for_each(|it| sort::table(doc, it));
}

/// What a sheet cannot see of a cell: what its column is called, and that all of it is advice or a guess.
fn cells(doc: &mut Document, table: NodeId) {
    let heads = doc.query_all_in(table, "thead th").unwrap_or_default();
    let names: Vec<_> = heads.iter().map(|it| doc.text_content(*it).trim().to_owned()).collect();
    let rows = doc.query_all_in(table, "tbody > tr").unwrap_or_default();
    let rows: Vec<_> = rows.into_iter().map(|it| doc.children(it).to_vec()).collect();
    for (cell, name) in rows.iter().flat_map(|it| it.iter().zip(&names).skip(1)) {
        if doc.attr(*cell, "data-head").is_none() {
            doc.set_attr(*cell, "data-head", name.clone());
        }
    }
    // Record tables move prose into dd and wrap their title. Those have their
    // own layout, but the same advice mark as an ordinary cell.
    let cells = doc.query_all_in(table, "th, td, dd, .md-rec-t").unwrap_or_default();
    for cell in cells {
        let content: Vec<_> =
            doc.children(cell).iter().copied().filter(|it| !doc.has_class(*it, "cell-parts")).collect();
        let advice = matches!(&content[..], [one] if doc.node(*one).tag() == Some(Tag::Em));
        doc.toggle_class(cell, "advice", advice);
    }
}
