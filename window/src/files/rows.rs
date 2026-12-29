//! Code and other text by its lines, and a table by its rows. Only what is near the eye is drawn, however long the file is.

use std::sync::Arc;

use nova_model::ThingId;
use stencil_highlight::{Grammar, Lines, Token, Tracker};
use stencil_ui::{Document, ItemSelection, NodeId, ScrollBlock, Tag, ui};

use super::read::{Got, Table, Text};
use super::{Files, body_id, path, says_all};
use crate::all;
use crate::areas::{Area, few_spare};
use crate::news::News;
use crate::nova::Nova;

/// How high a row is as long as nobody has seen it, and about how many letters go into it before it needs a second line.
const LINE: f32 = 22.0;
const ROW: f32 = 34.0;
/// A letter of a table, as wide as a digit.
const LETTER: f32 = 8.0;
const LETTERS: usize = 90;
/// Rows around those one sees that get their colours before.
const AHEAD: usize = 80;

/// Colours came for some lines.
#[derive(Default)]
struct Coloured;

pub struct Rows {
    thing: ThingId,
    head: NodeId,
    list: NodeId,
    round: u64,
    is: Is,
    /// The row one was at is to be on top again.
    back: bool,
}

enum Is {
    Nothing,
    Text(Arc<Text>, Tracker),
    Table(Arc<Table>),
}

impl Rows {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId) -> Self {
        let [mut head, mut list] = [NodeId::default(); 2];
        ui!(retain doc, at =>
            <div id={body_id(thing)} class="file-scroll scrolls soft-end" role="document" tabindex="0">
                <div ref={&mut head} class="file-table-head"></div>
                <div ref={&mut list} class="file-rows"></div>
            </div>
        );
        doc.parent(list).into_iter().for_each(|it| all::reads(doc, it, move |n| says_all(n, thing)));
        Self { thing, head, list, round: 0, is: Is::Nothing, back: true }
    }

    fn bind(&self, doc: &mut Document) {
        doc.bind_item_rows(self.list, |doc, i, _, old| {
            let node = old.unwrap_or_else(|| doc.create(Tag::Div));
            match &self.is {
                Is::Text(text, colours) => line(doc, node, i, text.at(i), colours.spans(i).map_or(&[], |it| it.0)),
                Is::Table(table) => _ = cells(doc, node, table, i + 1),
                Is::Nothing => {}
            }
            node
        });
    }
}

/// One line with its number. `colours` count letters.
fn line(doc: &mut Document, node: NodeId, i: usize, text: &str, colours: &[(Token, std::ops::Range<u32>)]) {
    let mut parts: Vec<(&'static str, String)> = vec![];
    let (mut letters, mut at) = (text.chars(), 0);
    for (token, range) in colours {
        let before: String = letters.by_ref().take((range.start as usize).saturating_sub(at)).collect();
        let is: String = letters.by_ref().take(range.len()).collect();
        parts.extend([("", before), (token.class(), is)]);
        at = range.end as usize;
    }
    parts.push(("", letters.collect()));
    doc.add_class(node, "file-line-of");
    ui!(retain doc, node =>
        <div class="file-code">
            <span class="file-number">{(i + 1).to_string()}</span>
            <code>for (k, (class, text)) in parts.into_iter().filter(|it| !it.1.is_empty()).enumerate(), key = k { <span class={class}>{text}</span> }</code>
        </div>
    );
}

pub fn cells(doc: &mut Document, node: NodeId, table: &Table, row: usize) -> NodeId {
    let row = table.rows.get(row).map_or(&[][..], |it| it);
    ui!(retain doc, node =>
        <div class="file-cells" role="row">
            for (k, (letters, number)) in table.columns.iter().enumerate(), key = k {
                <span class="file-cell fades" class:number={*number} role="cell" style={wide(*letters)} title={row.get(k).cloned().unwrap_or_default()}>{row.get(k).cloned().unwrap_or_default()}</span>
            }
        </div>
    )
}

fn wide(letters: usize) -> String {
    format!("width: {}px", letters as f32 * LETTER + 24.0)
}

impl Area for Rows {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let Some(open) = nova.see::<Files>().open.get(&self.thing) else { return };
        if self.round != open.round {
            self.round = open.round;
            let count = match &open.got {
                Some(Got::Lines(text)) => {
                    let post = nova.post();
                    let grammar =
                        Grammar::Path(path(nova, self.thing).unwrap_or_default().to_string_lossy().into_owned());
                    let colours = Tracker::start(grammar, text.clone(), move || post.send(|n| _ = n.my::<Coloured>()));
                    self.is = Is::Text(text.clone(), colours);
                    text.len()
                }
                Some(Got::Table(table)) => {
                    self.is = Is::Table(table.clone());
                    table.rows.len().saturating_sub(1)
                }
                _ => 0,
            };
            let table = if let Is::Table(it) = &self.is { Some(it.clone()) } else { None };
            ui!(retain doc, self.head => <div>if let Some(table) = &table { {|doc: &mut Document, at| cells(doc, at, table, 0)} }</div>);
            let all: f32 = table.iter().flat_map(|it| &it.columns).map(|it| it.0 as f32 * LETTER + 24.0).sum();
            doc.set_style(self.list, if table.is_some() { format!("width: {}px", all + 56.0) } else { String::new() });
            let (round, is) = (self.round, &self.is);
            let guess =
                |i: usize| if let Is::Text(it, _) = is { (1 + it.at(i).len() / LETTERS) as f32 * LINE } else { ROW };
            doc.sync_items(self.list, ItemSelection::Stored, (0..count as u64).map(|i| (i, round)), |i, _| guess(i));
            few_spare(doc, self.list, count);
            self.bind(doc);
        } else if news.own::<Coloured>()
            && let Is::Text(_, colours) = &mut self.is
            && colours.sync().is_some()
        {
            self.bind(doc);
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let Some(open) = nova.see::<Files>().open.get(&self.thing) else { return };
        if doc.items_pending(self.list) {
            self.bind(doc);
        }
        let mut place = open.place.borrow_mut();
        if std::mem::take(&mut self.back) && place.at > 0 {
            doc.reveal_item(self.list, place.at, ScrollBlock::Start);
        }
        let seen = doc.visible_items(self.list);
        place.at = seen.start;
        if let Is::Text(_, colours) = &mut self.is {
            colours.want(seen.start.saturating_sub(AHEAD)..seen.end + AHEAD, None);
        }
        for i in doc.missing_item_texts(self.list) {
            let text = match &self.is {
                Is::Text(text, _) => text.at(i).to_owned(),
                Is::Table(table) => table.rows.get(i + 1).map_or_else(String::new, |row| row.join("\t")),
                Is::Nothing => return,
            };
            doc.set_item_text(self.list, i, text.into(), false);
        }
    }
}
