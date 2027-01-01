//! Numbers in an answer that a person may change, and all that hangs on them: tiles, bars and numbers in the middle of a
//! sentence. All parts of an answer are one sheet (`nova_model::sums`), and when one number moves every figure shows it in the
//! same picture. What is sent are words that the agent reads as facts, and only a press on "Send" does it.
//!
//! While an answer is written its numbers are words. Its row makes them live once all of it is there (`stands`), so where nobody
//! can be asked they stay words. An answer in which nothing can be changed has nothing of this.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::{CameBack, IN_NUMBERS, RowId};
use nova_model::parts::{Back, Number};
use nova_model::rooms::May;
use nova_model::sums::{Cell, Kind, Line, Piece, Row, Sums, may_change};
use nova_model::{Body, ItemId, Sent, ThingId, Who};
use serde::{Deserialize, Serialize};
use stencil_markdown_view::{Builder, EmbedFence};
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, Tag, ui};

use super::amount::{self, bare};
use super::lines;
use super::parts::line;
use super::picks::within;
use crate::nova::Nova;
use crate::press::{drawn_in, hand, soon, taken};

pub const LANGS: &[&str] = &["numbers", "chart"];

const FIGURE: &str = ".sums";
const TOLD: &str = ".part-told";
const SLIDER: &str = "[role=slider]";
/// The whole way of a number in a sentence, and how far a hand goes before that is no press.
const WAY: f32 = 240.0;
const BEGINS: f32 = 3.0;
/// A letter as wide as it is on the average, what a talk of the usual width has room for, and what every one has.
pub const LETTER: usize = 7;
const WIDE: usize = 560;
const NARROW: usize = 300;
/// The largest number of a chart is never lower than this part of its field when it is drawn first.
const LOWEST: f64 = 2.5;

type Place = (ThingId, RowId);
/// What the person gave, by the place of each number among all of its answer. What is not in there is as its agent guessed.
type Given = BTreeMap<usize, f64>;

/// One answer. While it is written it stands in several pieces of Markdown, and its numbers are of all of them.
#[derive(Default)]
struct Tries {
    sums: Sums,
    /// Where each part of it stands: in which piece, and as which figure there.
    parts: Vec<(NodeId, usize)>,
    now: Given,
    /// It began with these: what they sent last.
    was: Given,
    place: Option<Place>,
    /// Who is at this window may ask its agent.
    may: bool,
    /// Nothing was said since.
    next: bool,
    /// What its agent would take can be taken with one press in the same answer, and the numbers go with it.
    asks: bool,
    /// Nothing more of it comes.
    over: bool,
    /// Somebody waits for that it can be sent again.
    wanted: bool,
    /// This press changes a number before it is a press on what sends, so the number is only shown.
    halts: bool,
    /// What one is at, by hand or by key.
    at: Option<At>,
    grabs: Option<Grab>,
    /// From where to where each chart goes.
    reach: HashMap<usize, (f64, f64)>,
    /// The number that they were made for.
    reach_of: Option<usize>,
}

struct At {
    id: usize,
    /// How many letters of its field stand before the caret.
    caret: Option<usize>,
    /// What was given to it when one began there.
    before: Option<f64>,
    /// What stands in its field, when that is not the number it is.
    typed: Option<String>,
}

/// A hand on a number in a sentence, or on a bar.
struct Grab {
    id: usize,
    from: (f32, f32),
    is: f64,
    /// So much is one point, to the right and upwards.
    by: (f64, f64),
    pulls: bool,
}

/// On the row of an answer that is whole while it is drawn: its numbers are live a moment later, so nothing is drawn before that
/// as words.
struct Soon;

/// The row of an answer is about to be drawn.
pub fn comes_whole(doc: &mut Document, row: NodeId) {
    doc.set_state(row, Soon);
}

/// One figure of it.
pub struct Figure {
    n: usize,
    kind: Kind,
    pub sheet: Rc<nova_model::sums::Sheet>,
    /// Nothing more of it comes.
    whole: bool,
    live: bool,
    /// The last one of its answer has what one does with all of it. While more comes that is only there once it is needed.
    foot: bool,
}

impl Figure {
    /// Each row of these stands for one place along a number or along the days.
    fn are_lines(&self, rows: &[&Row]) -> bool {
        self.kind == Kind::Chart && self.whole && rows.len() == self.sheet.along.len()
    }

    fn has_lines(&self) -> bool {
        blocks(&self.sheet.lines).iter().any(|it| matches!(it, Block::Rows(all) if self.are_lines(all)))
    }
}

/// What the desk keeps beside the words of the box, for when the answer is drawn again or Nova starts again.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Held {
    numbers: Vec<(usize, f64)>,
    /// The desk wrote this down: what was sent and is taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    came: Option<CameBack>,
}

/// How often a whole answer was read to find what was sent from it.
#[cfg(test)]
thread_local! { pub static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Whether these words were sent from that answer, for each two that were asked. While more streams below it is asked thirty
/// times a second.
#[derive(Default)]
struct Asked(RefCell<HashMap<u64, bool>>);

/// This was sent from this answer, or from another one with the same names.
pub fn hears(nova: &Nova, text: &str, back: &Back) -> bool {
    let mut hash = DefaultHasher::new();
    (text, back).hash(&mut hash);
    let mut all = nova.see::<Asked>().0.borrow_mut();
    if all.len() > 1_000 {
        all.clear();
    }
    *all.entry(hash.finish()).or_insert_with(|| {
        #[cfg(test)]
        READ.set(READ.get() + 1);
        Sums::of(text).hears(back).is_some()
    })
}

/// What became of the numbers of one answer.
pub struct Heard {
    back: Option<Back>,
    past: bool,
    may: bool,
    held: Option<Held>,
}

/// What is held is no news: whoever changed it sees it already.
impl Hash for Heard {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (&self.back, self.past, self.may, self.held.as_ref().is_some_and(|it| it.came.is_some())).hash(state);
    }
}

impl Heard {
    /// None: nothing can be changed in this answer. `past`: something was said since.
    pub fn of(nova: &Nova, (thing, id): Place, text: &str, past: bool) -> Option<Self> {
        if !may_change(text) {
            return None;
        }
        let told = |item: &nova_model::Item| match &item.body {
            Body::Said(it) if !it.left_out && it.sent != Sent::TakenBack && !matches!(it.by, Who::Agent(_)) => {
                Back::read(&it.text).filter(|it| !it.not_now)
            }
            _ => None,
        };
        // Of two answers with the same names it was sent from the one that stands closer above it.
        let closer = |n: usize, back: &Back| {
            nova.desk.below(thing, id.item).take(n).any(|it| match &it.body {
                Body::Words { text, .. } => may_change(text) && hears(nova, text, back),
                _ => false,
            })
        };
        let all: Vec<_> =
            nova.desk.below(thing, id.item).enumerate().filter_map(|(n, it)| Some((n, told(it)?))).collect();
        let back = all.into_iter().rev().find(|(n, it)| hears(nova, text, it) && !closer(*n, it)).map(|it| it.1);
        let mut held = nova.desk.in_cards(thing, id.item);
        Some(Self {
            back,
            past,
            may: nova.desk.room(thing).is_none_or(|it| it.may() == May::Ask),
            held: held.find(|it| it.0 == IN_NUMBERS).and_then(|it| serde_json::from_str(it.1).ok()),
        })
    }
}

impl Tries {
    /// Which part of the answer this is. What stood behind it, or in a piece that is gone, is read once more.
    fn stands(&mut self, pieces: &[NodeId], part: (NodeId, usize)) -> usize {
        let place = |it: (NodeId, usize)| Some((pieces.iter().position(|piece| *piece == it.0)?, it.1));
        let is = place(part);
        let n = self.parts.iter().position(|it| place(*it).is_none_or(|it| Some(it) >= is)).unwrap_or(self.parts.len());
        if self.parts.get(n) != Some(&part) {
            self.parts.truncate(n);
            self.parts.push(part);
        }
        n
    }

    fn value(&self, given: &Given, id: usize) -> Option<f64> {
        let it = self.sums.number(id)?;
        Some(given.get(&id).copied().or(it.guess).unwrap_or(it.low))
    }

    fn is_changed(&self) -> bool {
        self.sums.free().any(|(id, ..)| self.value(&self.now, id) != self.value(&self.was, id))
    }

    fn reckoned(&self) -> Vec<f64> {
        self.sums.reckon(|id| self.now.get(&id).copied())
    }

    /// From where to where the axis of this chart goes. It stands still while one pulls, and for as long as all fits on it.
    fn reaches(&mut self, n: usize, ids: &[usize], now: &[f64]) -> (f64, f64) {
        let ends = |all: &mut dyn Iterator<Item = f64>| {
            all.filter(|it| it.is_finite()).fold((0.0, 0.0), |(low, high): (f64, f64), it| (low.min(it), high.max(it)))
        };
        let (low, high) = ends(&mut ids.iter().map(|id| now[*id]));
        let large = high.max(-low);
        if let Some((from, to)) = self.reach.get(&n).copied()
            && from <= low
            && to >= high
        {
            let holds = self.grabs.is_some() || self.at.is_some();
            if holds || (to - from) <= 2.0 * LOWEST * large {
                return (from, to);
            }
        }
        // To the end of what one can pull there, or as far as it can come.
        let free: Vec<_> = ids.iter().filter_map(|id| self.sums.number(*id)).collect();
        let far = if free.is_empty() {
            self.sums.ends(ids).unwrap_or_default()
        } else {
            ends(&mut free.iter().flat_map(|it| [it.low, it.high]))
        };
        // Where that is not enough while one pulls it changes once, and to where all has room.
        let most = if self.at.is_some() && self.reach.contains_key(&n) { f64::MAX } else { LOWEST * large };
        let mut reach = (far.0.max(-most).min(low), far.1.min(most).max(high));
        if reach.1 <= reach.0 {
            reach = (0.0, 1.0);
        }
        self.reach.insert(n, reach);
        reach
    }

    /// What the person changed and has not sent.
    fn changed(&self) -> Given {
        let all = self.sums.free().filter_map(|(id, ..)| Some((id, self.value(&self.now, id)?)));
        all.filter(|(id, is)| self.value(&self.was, *id) != Some(*is)).collect()
    }

    /// The same as it is written down. What another one sends in the meantime lies below it.
    fn held(&self) -> Option<String> {
        let numbers: Vec<_> = self.changed().into_iter().collect();
        if numbers.is_empty() { None } else { serde_json::to_string(&Held { numbers, came: None }).ok() }
    }

    /// What stands in the field that one is at is not the number that everything else shows.
    fn differs(&self) -> bool {
        let Some((at, typed)) = self.at.as_ref().and_then(|it| Some((it, it.typed.as_ref()?))) else { return false };
        let is = self.value(&self.now, at.id);
        self.sums.number(at.id).is_none_or(|it| it.typed(typed) != is)
    }
}

/// The answer that this stands in. Words that are none stand in one piece.
fn answer_of(doc: &Document, node: NodeId) -> Option<NodeId> {
    doc.closest(node, ".answer").or_else(|| doc.closest(node, ".md"))
}

fn root_of(doc: &Document, node: NodeId) -> Option<NodeId> {
    answer_of(doc, node).filter(|it| doc.state::<Tries>(*it).is_some())
}

/// Which number this node stands for.
fn id_of(doc: &Document, node: NodeId) -> Option<usize> {
    let node = doc.closest(node, "[data-id]")?;
    doc.attr(node, "data-id")?.text()?.parse().ok()
}

pub fn draw(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>) -> Option<NodeId> {
    let kind = Kind::of(fence.lang)?;
    let (n, root, sheet) = reads(builder, parent, kind, fence);
    let has_numbers = |it: &Line| match it {
        Line::Row(_) => true,
        Line::Says(all) => all.iter().any(|it| matches!(it, Piece::Number(_))),
    };
    let sheet = sheet.filter(|it| it.lines.iter().any(has_numbers));
    if sheet.is_none() && !fence.partial {
        return None;
    }
    let figure = builder.el(parent, Tag::Figure, &["part"]);
    // While it comes there is nothing until its first line is there.
    let Some(sheet) = sheet else { return Some(figure) };
    let doc = builder.doc();
    doc.add_class(figure, "sums");
    doc.set_state(figure, Figure { n, kind, sheet: sheet.into(), whole: !fence.partial, live: false, foot: false });
    first(doc, root, figure);
    Some(figure)
}

/// A choice that tells what one takes in numbers of the same answer. Each `TOLD` in this figure shows one of them, in the order
/// in which they are written, from now on.
pub fn tells(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>, figure: NodeId) {
    let (n, root, sheet) = reads(builder, parent, Kind::Choice, fence);
    let Some(sheet) = sheet else { return };
    let doc = builder.doc();
    doc.add_class(figure, "sums");
    let whole = !fence.partial;
    doc.set_state(figure, Figure { n, kind: Kind::Choice, sheet: sheet.into(), whole, live: false, foot: false });
    first(doc, root, figure);
}

fn first(doc: &mut Document, root: NodeId, figure: NodeId) {
    if doc.closest(root, ".row-answer").is_none_or(|it| doc.state::<Soon>(it).is_none()) {
        shows(doc, root, &[figure]);
    }
}

/// So many lines has the last chart above it, when they are lines: what one takes has their colours then. It goes by what was
/// read, because a chart is drawn after what stands under it when its answer is there already.
pub fn lines_above(doc: &Document, node: NodeId) -> usize {
    let all = answer_of(doc, node).map(|it| within(doc, it, FIGURE)).unwrap_or_default();
    let figure = all.iter().rev().filter_map(|it| doc.state::<Figure>(*it)).find(|it| it.has_lines());
    figure.map_or(0, |it| it.sheet.heads.len().saturating_sub(1))
}

/// This fence as one part of its answer: which one, where the numbers of all of them are, and what was read.
fn reads(
    builder: &mut Builder<'_>,
    parent: NodeId,
    kind: Kind,
    fence: &EmbedFence<'_>,
) -> (usize, NodeId, Option<nova_model::sums::Sheet>) {
    let figure = builder.next_figure();
    let doc = builder.doc();
    let view = doc.closest(parent, ".md").unwrap_or(parent);
    let root = answer_of(doc, parent).unwrap_or(view);
    let mut tries = doc.take_state::<Tries>(root).unwrap_or_default();
    let pieces: Vec<_> = if root == view { vec![view] } else { doc.children(root).to_vec() };
    let n = tries.stands(&pieces, (view, figure));
    let sheet = tries.sums.read(n, kind, fence.source, !fence.partial);
    doc.set_state(root, tries);
    (n, root, sheet)
}

/// So high it stands in for before it is drawn, in a talk of the usual width. Many are asked for that are never seen, so they
/// are only counted.
pub fn height(fence: &EmbedFence<'_>) -> Option<f32> {
    let kind = Kind::of(fence.lang)?;
    let lines = || fence.source.lines().filter(|it| !it.trim().is_empty());
    let title = if lines().next().is_some_and(|it| it.starts_with("title ")) { 28.0 } else { 0.0 };
    let rows = lines().filter(|it| it.contains('|') && !it.contains('{')).count();
    let says = lines().filter(|it| it.contains('{')).count() as f32 * 32.0;
    let high = if kind == Kind::Chart { 200.0 } else { rows.div_ceil(4) as f32 * 134.0 };
    Some(title + high + says)
}

/// Draws these figures as the numbers are now. What is there already stays, so a pull shows in the next picture.
fn shows(doc: &mut Document, root: NodeId, all: &[NodeId]) {
    let Some(mut tries) = doc.take_state::<Tries>(root) else { return };
    let now = tries.reckoned();
    for at in all.iter().copied() {
        let Some(figure) = doc.take_state::<Figure>(at) else { continue };
        one(doc, at, &mut tries, &figure, &now);
        doc.set_state(at, figure);
    }
    doc.set_state(root, tries);
}

fn shows_all(doc: &mut Document, root: NodeId) {
    let all = within(doc, root, FIGURE);
    shows(doc, root, &all);
}

/// What one draws with.
pub struct Look<'a> {
    tries: &'a Tries,
    pub now: &'a [f64],
    live: bool,
}

impl Look<'_> {
    pub fn number(&self, id: usize) -> String {
        self.tries.sums.says(id, self.now)
    }

    fn says(&self, cell: &Cell) -> String {
        match cell {
            Cell::Words(it) => it.clone(),
            Cell::Number(id) => self.tries.sums.says(*id, self.now),
            Cell::Gap => String::new(),
        }
    }

    /// One that can be changed here and now.
    fn free(&self, id: usize) -> Option<&Number> {
        self.tries.sums.number(id).filter(|_| self.live)
    }

    /// The one that a tile can be changed by, also while it cannot be changed yet.
    fn kept(&self, row: &Row) -> Option<(usize, &Number)> {
        let id = row.cells.first().and_then(number_in)?;
        Some((id, self.tries.sums.number(id)?))
    }

    /// What stands in its field.
    fn shown(&self, id: usize, all: &Number) -> String {
        let typed = self.tries.at.as_ref().filter(|it| it.id == id).and_then(|it| it.typed.clone());
        typed.unwrap_or_else(|| bare(all, self.now[id]))
    }
}

/// Rows beside each other, or a sentence.
enum Block<'a> {
    Rows(Vec<&'a Row>),
    Says(&'a [Piece]),
}

fn blocks(lines: &[Line]) -> Vec<Block<'_>> {
    let mut all: Vec<Block<'_>> = vec![];
    for line in lines {
        match (line, all.last_mut()) {
            (Line::Row(it), Some(Block::Rows(rows))) => rows.push(it),
            (Line::Row(it), _) => all.push(Block::Rows(vec![it])),
            (Line::Says(it), _) => all.push(Block::Says(it)),
        }
    }
    all
}

fn one(doc: &mut Document, at: NodeId, tries: &mut Tries, figure: &Figure, now: &[f64]) {
    let sheet = &*figure.sheet;
    if figure.kind == Kind::Choice {
        let look = Look { tries, now, live: false };
        for (node, line) in within(doc, at, TOLD).into_iter().zip(&sheet.lines) {
            let Line::Says(all) = line else { continue };
            let one = |it: &Piece| match it {
                Piece::Words(it) => it.clone(),
                Piece::Number(id) => look.number(*id),
            };
            doc.set_text(node, &all.iter().map(one).collect::<String>());
        }
        return;
    }
    let rows: Vec<_> =
        sheet.lines.iter().filter_map(|it| if let Line::Row(it) = it { Some(it) } else { None }).collect();
    let is_chart = figure.kind == Kind::Chart;
    let reach = if is_chart {
        let ids: Vec<_> = rows.iter().flat_map(|it| &it.cells).filter_map(number_in).collect();
        tries.reaches(figure.n, &ids, now)
    } else {
        (0.0, 1.0)
    };
    let look = Look { tries, now, live: figure.live };
    // Whoever hears a chart hears its table.
    let label = if is_chart { table(&look, figure, &rows) } else { sheet.title.clone() };
    if label.is_empty() {
        doc.remove_attr(at, "aria-label");
    } else {
        doc.set_attr(at, "aria-label", label);
    }
    doc.toggle_class(at, "sum-chart", is_chart && figure.whole);
    let changed = figure.foot && tries.is_changed();
    ui!(retain doc, at =>
        <div on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)} on:focusin={|doc: &mut Document, ev: &mut Event| comes(doc, ev)}
            on:focusout={|doc: &mut Document, ev: &mut Event| goes(doc, ev)} on:pointerup={|doc: &mut Document, ev: &mut Event| lets_go(doc, ev)}
            on:pointercancel={|doc: &mut Document, ev: &mut Event| lets_go(doc, ev)} on:pointerdown={|doc: &mut Document, ev: &mut Event| presses(doc, ev)}>
            if !sheet.title.is_empty() { <p class="part-title">{&sheet.title}</p> }
            for (n, block) in blocks(&sheet.lines).iter().enumerate(), key = n {
                <div class="sum-block">{|doc: &mut Document, at| match block {
                    Block::Says(all) => says(doc, at, &look, all),
                    Block::Rows(all) if figure.are_lines(all) => lines::draw(doc, at, &look, figure, all, reach),
                    Block::Rows(all) if is_chart && figure.whole => bars(doc, at, &look, figure, all, reach),
                    Block::Rows(all) if is_chart => words(doc, at, &look, all),
                    Block::Rows(all) => tiles(doc, at, &look, all),
                }}</div>
            }
            if !sheet.from.is_empty() { <p class="sum-from">{format!("From {}", sheet.from)}</p> }
            if figure.foot && (tries.over || changed) {
                <div class="sum-foot">
                    if changed {
                        <button class="act bare" data-does="as-it-was" on:click={|doc: &mut Document, ev: &mut Event| as_it_was(doc, ev.current)}>"As it was"</button>
                        if tries.may {
                            <button class="act large" class:main={tries.next && !tries.asks} data-does="send-numbers" on:click={|doc: &mut Document, ev: &mut Event| sends(doc, ev.current)}>"Send"</button>
                        } else { <span class="sum-only">"Only who may ask the agent here can send"</span> }
                    } else { <span>"Drag a number, the rest follows"</span> }
                </div>
            }
        </div>
    );
}

pub fn number_in(cell: &Cell) -> Option<usize> {
    if let Cell::Number(id) = cell { Some(*id) } else { None }
}

fn table(look: &Look<'_>, figure: &Figure, rows: &[&Row]) -> String {
    let sheet = &figure.sheet;
    let heads = sheet.heads.iter().map(|it| it.name.clone()).collect::<Vec<_>>().join("\t");
    let row = |row: &&Row| {
        std::iter::once(row.name.clone()).chain(row.cells.iter().map(|it| look.says(it))).collect::<Vec<_>>().join("\t")
    };
    let all = [sheet.title.clone(), heads].into_iter().filter(|it| !it.trim().is_empty()).chain(rows.iter().map(row));
    all.collect::<Vec<_>>().join("\n")
}

fn tiles(doc: &mut Document, at: NodeId, look: &Look<'_>, all: &[&Row]) -> NodeId {
    // One that has a small line gives its room to the others in the row, so that all of them stand on one ground.
    let lines = all.iter().any(|it| !it.was.is_empty());
    ui!(retain doc, at =>
           <div class="part-numbers">
               for (n, it, free) in all.iter().enumerate().map(|(n, it)| (n, it, look.kept(it))), key = n {
                   <div class="part-number" class:sum-star={it.star} class:sum-free={free.is_some()} data-id={free.map(|it| it.0.to_string())}>
                       <span class="part-name fades">{&it.name}</span>
                       if let Some((id, all)) = free.filter(|_| look.live) {
                           {|doc: &mut Document, at| amount::field(doc, at, all, (&it.name, &look.shown(id, all), Some(look.now[id])), true, types)}
                           if !it.note.is_empty() { <span class="part-note digits">{&it.note}</span> }
                           {|doc: &mut Document, at| {
    let rail = amount::rail(doc, at, all, Some(look.now[id]), pulls);
    doc.add_class(rail, "sum-pull");
    rail
    }}
                       } else {
                           // While it cannot be changed yet it has the same room.
                           <b class="digits fades">{it.cells.first().map(|it| look.says(it))}</b>
                           if free.is_none() || !it.note.is_empty() { <span class="part-note digits">{&it.note}</span> }
                           if free.is_some() { <div class="sum-room"/> }
                           else if lines { <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">if !it.was.is_empty() { <path d={line(&it.was)}/> }</svg> }
                       }
                   </div>
               }
           </div>
       )
}

/// `With 24 guests at €45 each it is €1,400.`
fn says(doc: &mut Document, at: NodeId, look: &Look<'_>, all: &[Piece]) -> NodeId {
    ui!(retain doc, at =>
        <p class="sum-says">
            for (n, it) in all.iter().enumerate(), key = n {
                <span>
                    if let Piece::Words(it) = it { {it} }
                    if let Piece::Number(id) = it {
                        if let Some(all) = look.free(*id) { {|doc: &mut Document, at| chip(doc, at, look, (*id, all))} }
                        else { <b class="digits">{look.tries.sums.says(*id, look.now)}</b> }
                    }
                </span>
            }
        </p>
    )
}

/// It stands in its line like a word, with a thin rail as its lower edge.
fn chip(doc: &mut Document, at: NodeId, look: &Look<'_>, (id, all): (usize, &Number)) -> NodeId {
    let (is, name) = (look.now[id], look.tries.sums.name(id));
    let name = if name.is_empty() { "Number" } else { name };
    let node = ui!(retain doc, at =>
        <span class="sum-chip" data-id={id.to_string()} on:pointerdown={|doc: &mut Document, ev: &mut Event| grabs(doc, ev)}
            on:pointermove={|doc: &mut Document, ev: &mut Event| drags(doc, ev)}>
            {|doc: &mut Document, at| amount::field(doc, at, all, (name, &look.shown(id, all), Some(is)), true, types)}
            <span class="sum-thread" aria-hidden="true"><i></i></span>
        </span>
    );
    doc.style(node).var("--at", amount::far(all, is));
    node
}

/// A chart that is still written, as the words that it is.
fn words(doc: &mut Document, at: NodeId, look: &Look<'_>, all: &[&Row]) -> NodeId {
    ui!(retain doc, at =>
        <div class="sum-words">
            for (n, row) in all.iter().enumerate(), key = n {
                <div><span class="fades">{&row.name}</span><span class="digits">{row.cells.iter().map(|it| look.says(it)).collect::<Vec<_>>().join("   ")}</span></div>
            }
        </div>
    )
}

/// Beside each other where all names and numbers have room for that, and else below each other: everywhere, or in a narrow
/// pane.
fn lies(look: &Look<'_>, rows: &[&Row]) -> (bool, bool) {
    let letters = |it: &str| it.chars().count() * LETTER;
    let needs = |row: &&Row| {
        let bars = 24 + 16 * row.cells.len().saturating_sub(1);
        let cap = row.cells.first().map_or(0, |it| letters(&look.says(it)));
        (letters(&row.name) + 16).max(cap + 8).max(bars + 10)
    };
    let all = rows.len() * rows.iter().map(needs).max().unwrap_or(0);
    (all > WIDE, all > NARROW)
}

/// A bar that can be pulled is a slider for who hears it, and Tab comes to it. `reach`: from where to where they go. A bar has its height by layout, so what stands on it goes with it.
fn bars(
    doc: &mut Document,
    at: NodeId,
    look: &Look<'_>,
    figure: &Figure,
    rows: &[&Row],
    (low, high): (f64, f64),
) -> NodeId {
    let (all, narrow) = lies(look, rows);
    let heads = &figure.sheet.heads;
    let many = rows.first().map_or(1, |it| it.cells.len());
    let star = |row: &Row, n: usize| if many == 1 { row.star } else { heads.get(n + 1).is_some_and(|it| it.star) };
    // What is compared stands beside the one that counts, or beside the first one.
    let main = (0..many).find(|n| many > 1 && star(rows[0], *n)).unwrap_or(0);
    let part = |it: f64| ((it - low) / (high - low)).clamp(0.0, 1.0);
    let bar = |id: usize| {
        let (is, naught) = (look.now[id], part(0.0));
        let is = if is.is_finite() { part(is) } else { naught };
        format!("--from: {:.5}; --far: {:.5}", is.min(naught), (is - naught).abs())
    };
    ui!(retain doc, at =>
        <div class="sum-bars" class:sum-lies={all} class:sum-lies-narrow={narrow}>
            if many > 1 {
                <div class="sum-keys">
                    for (n, head) in heads.iter().skip(1).enumerate(), key = n { <span class:sum-star={head.star} class:sum-past={n != main}><i></i>{&head.name}</span> }
                </div>
            }
            <div class="sum-field">
                for (n, row) in rows.iter().enumerate(), key = n {
                    <div class="sum-col">
                        <div class="sum-track"><div class="sum-way">
                            for (n, id, free) in row.cells.iter().enumerate().filter_map(|(n, it)| number_in(it).map(|id| (n, id, look.free(id)))), key = n {
                                <div class="sum-bar" class:sum-star={star(row, n)} class:sum-past={n != main} class:sum-below={look.now[id] < 0.0} class:sum-free={free.is_some()} data-id={id.to_string()} style={bar(id)}
                                    role={free.map(|_| "slider")} tabindex={free.map(|_| "0")} aria-label={free.map(|_| look.tries.sums.name(id))}
                                    aria-valuemin={free.map(|it| it.low.to_string())} aria-valuemax={free.map(|it| it.high.to_string())}
                                    aria-valuenow={free.map(|_| look.now[id].to_string())} aria-valuetext={free.map(|it| it.says(look.now[id]))}
                                    on:pointerdown={|doc: &mut Document, ev: &mut Event| grabs(doc, ev)} on:pointermove={|doc: &mut Document, ev: &mut Event| drags(doc, ev)}>
                                    if n == main { <span class="sum-cap digits">{look.tries.sums.says(id, look.now)}</span> }
                                    if free.is_some() { <i class="sum-grip"></i> }
                                </div>
                            }
                        </div></div>
                        <span class="sum-name">{&row.name}</span>
                    </div>
                }
            </div>
        </div>
    )
}

/// The number is this from now on, and everything shows it. `typed`: what stands in its field, when that is something else.
fn gives(doc: &mut Document, root: NodeId, id: usize, to: Option<f64>, typed: Option<String>) {
    let Some(tries) = doc.state_mut::<Tries>(root) else { return };
    match to {
        Some(to) => _ = tries.now.insert(id, to),
        None => _ = tries.now.remove(&id),
    }
    let pulls = tries.grabs.is_some();
    if let Some(at) = tries.at.as_mut().filter(|it| it.id == id) {
        at.typed = typed;
    }
    shows_all(doc, root);
    if !pulls {
        notes(doc, root);
    }
}

/// What is changed and not sent is written down, beside the words of the box.
fn notes(doc: &mut Document, root: NodeId) {
    let Some(tries) = doc.state::<Tries>(root) else { return };
    let (Some((thing, id)), is) = (tries.place, tries.held()) else { return };
    soon(doc, move |n| n.act(|d| d.fills_card(thing, id.item, IN_NUMBERS, is)));
}

/// One is at this number from now on. Said once more it goes on.
fn begins(doc: &mut Document, root: NodeId, id: usize) {
    if let Some(tries) = doc.state_mut::<Tries>(root)
        && tries.at.as_ref().is_none_or(|it| it.id != id)
    {
        tries.at = Some(At { id, caret: None, before: tries.now.get(&id).copied(), typed: None });
        // The axis has room for what this one can do, from its first step.
        if tries.reach_of.replace(id).is_some_and(|it| it != id) {
            tries.reach.clear();
        }
    }
}

/// A hand begins anew also where one was before: what it did there last is given back alone.
fn begins_anew(doc: &mut Document, root: NodeId, id: usize) {
    if let Some(tries) = doc.state_mut::<Tries>(root) {
        tries.at = None;
    }
    begins(doc, root, id);
}

fn comes(doc: &mut Document, ev: &Event) {
    if let (Some(root), Some(id)) = (root_of(doc, ev.current), id_of(doc, ev.target)) {
        begins(doc, root, id);
    }
}

/// What was typed is the number, or that one stands there again.
fn takes(doc: &mut Document, root: NodeId) {
    let Some(tries) = doc.state_mut::<Tries>(root) else { return };
    let Some(at) = tries.at.as_mut() else { return };
    let (id, typed) = (at.id, at.typed.take());
    let is = typed.and_then(|it| tries.sums.number(id)?.of(&it)).or(tries.now.get(&id).copied());
    gives(doc, root, id, is, None);
    if let Some(tries) = doc.state_mut::<Tries>(root) {
        let before = tries.now.get(&id).copied();
        tries.at.iter_mut().for_each(|it| it.before = before);
    }
}

/// In `on:pointerdown` around what sends. The field loses the keyboard with this press, and before the click it says something
/// else than it did.
pub fn presses(doc: &mut Document, ev: &mut Event) {
    let (Some(root), Some(_)) = (numbers_of(doc, ev.current), doc.closest(ev.target, "button")) else { return };
    if let Some(tries) = doc.state_mut::<Tries>(root) {
        tries.halts = tries.differs();
    }
}

/// Where the numbers are of the answer that this stands in, in whatever part of it.
fn numbers_of(doc: &Document, node: NodeId) -> Option<NodeId> {
    root_of(doc, node)
        .or_else(|| within(doc, doc.closest(node, ".row-answer")?, FIGURE).first().and_then(|it| root_of(doc, *it)))
}

/// What was typed is the number from now on. True: that is another one than what stood there, so nobody has seen yet what
/// would be sent. It is shown, and the next press sends it.
pub fn halts(doc: &mut Document, from: NodeId) -> bool {
    let Some(root) = numbers_of(doc, from) else { return false };
    let Some(tries) = doc.state_mut::<Tries>(root) else { return false };
    let halts = std::mem::take(&mut tries.halts) | tries.differs();
    if tries.at.as_ref().is_some_and(|it| it.typed.is_some()) {
        takes(doc, root);
    }
    halts
}

/// The keyboard leaves one. A hand can be at another one by then, or at the same one in another place, and is not done there.
fn goes(doc: &mut Document, ev: &Event) {
    let (Some(root), Some(id)) = (root_of(doc, ev.current), id_of(doc, ev.target)) else { return };
    let at = doc.state::<Tries>(root).and_then(|it| it.at.as_ref());
    let Some(typed) = at.filter(|it| it.id == id).map(|it| it.typed.is_some()) else { return };
    if typed {
        takes(doc, root);
    }
    let stays = doc.focused().is_some_and(|it| root_of(doc, it) == Some(root) && id_of(doc, it) == Some(id));
    if let Some(tries) = doc.state_mut::<Tries>(root).filter(|_| !stays) {
        tries.at = None;
    }
}

/// In `on:input` of a field. What is no number, or beyond its ends, is on the way to one: nothing follows from it yet.
fn types(doc: &mut Document, ev: &mut Event) {
    let text = doc.input_value(ev.current).to_owned();
    // It has these words from now on. Else the kit takes the next draw for a change of them.
    doc.sync_input_value(ev.current, stencil_ui::input::FieldIdentity::Stable, &text);
    let (Some(root), Some(id)) = (root_of(doc, ev.current), id_of(doc, ev.current)) else { return };
    begins(doc, root, id);
    let Some(tries) = doc.state::<Tries>(root) else { return };
    let Some(all) = tries.sums.number(id) else { return };
    let is_end = |is: f64| is == all.low || is == all.high;
    let is = all.of(&text).filter(|is| !is_end(*is) || bare(all, *is) == text.trim());
    let is = is.or(tries.now.get(&id).copied());
    let caret = text.get(..doc.node(ev.current).input().caret()).map(|it| it.chars().count());
    if let Some(at) = doc.state_mut::<Tries>(root).and_then(|it| it.at.as_mut()) {
        at.caret = caret;
    }
    gives(doc, root, id, is, Some(text));
}

/// The rail of a tile.
fn pulls(doc: &mut Document, ev: &mut Event, down: bool) {
    let (Some(root), Some(id)) = (root_of(doc, ev.current), id_of(doc, ev.current)) else { return };
    let Some(all) = doc.state::<Tries>(root).and_then(|it| it.sums.number(id)).cloned() else { return };
    let field = doc.parent(ev.current).and_then(|it| drawn_in(doc, it, ".ask-number"));
    if let Some(to) = amount::pulled(doc, ev, down, field, &all) {
        if down {
            begins_anew(doc, root, id);
        }
        gives(doc, root, id, Some(to), None);
    }
}

/// How much one point is: along a sentence, or along the way of a bar, which lies in a narrow pane.
fn by_point(doc: &Document, node: NodeId, all: &Number, reach: Option<(f64, f64)>) -> (f64, f64) {
    let Some(((low, high), way)) = reach.zip(doc.closest(node, ".sum-way")) else {
        return ((all.high - all.low) / f64::from(WAY), 0.0);
    };
    let is = doc.rect_now(way).raw();
    let name = doc.closest(node, ".sum-col").and_then(|it| drawn_in(doc, it, ".sum-name"));
    let lies = name.is_some_and(|it| doc.rect_now(it).raw().x < is.x);
    let by = |long: f32| (high - low) / f64::from(long.max(1.0));
    if lies { (by(is.w), 0.0) } else { (0.0, by(is.h)) }
}

/// A hand takes a number in a sentence, or a bar. Where on it does not matter: it goes along with the hand.
fn grabs(doc: &mut Document, ev: &mut Event) {
    let node = ev.current;
    let (Some(root), Some(id)) = (root_of(doc, node), id_of(doc, node)) else { return };
    let chart = doc.closest(node, FIGURE).and_then(|it| doc.state::<Figure>(it)).filter(|it| it.live).map(|it| it.n);
    let Some(tries) = doc.state::<Tries>(root).filter(|_| ev.button == PointerButton::Primary) else { return };
    let (Some(all), Some(is), Some(chart)) = (tries.sums.number(id), tries.value(&tries.now, id), chart) else {
        return;
    };
    let grab = Grab {
        id,
        from: (ev.x, ev.y),
        is,
        by: by_point(doc, node, all, tries.reach.get(&chart).copied()),
        pulls: false,
    };
    taken(ev);
    doc.set_pointer_capture(node);
    begins_anew(doc, root, id);
    if let Some(tries) = doc.state_mut::<Tries>(root) {
        tries.grabs = Some(grab);
    }
}

/// The hand is still down on what it took. A number that is drawn once more is another one, and hears nothing of the button.
fn is_held(doc: &Document, root: NodeId) -> bool {
    !within(doc, root, ".sum-chip:active, .sum-bar:active").is_empty()
}

fn drags(doc: &mut Document, ev: &mut Event) {
    let Some(root) = root_of(doc, ev.current) else { return };
    if !doc.matches(ev.current, ":active") {
        return;
    }
    let Some(tries) = doc.state_mut::<Tries>(root) else { return };
    let Some(it) = tries.grabs.as_mut() else { return };
    let (right, up) = (ev.x - it.from.0, it.from.1 - ev.y);
    let far = if it.by.0 > 0.0 { right } else { up };
    it.pulls |= far.abs() > BEGINS;
    if !it.pulls {
        return;
    }
    let (id, to) = (it.id, it.is + f64::from(right) * it.by.0 + f64::from(up) * it.by.1);
    let Some(to) = tries.sums.number(id).map(|all| all.near(to)) else { return };
    gives(doc, root, id, Some(to), None);
}

/// The hand lets it go. One that was only pressed is for the keyboard.
fn lets_go(doc: &mut Document, ev: &Event) {
    let Some(root) = root_of(doc, ev.current) else { return };
    let grab = doc.state_mut::<Tries>(root).and_then(|it| it.grabs.take());
    if let Some(grab) = grab {
        let slider = doc
            .closest(ev.target, "[data-id]")
            .and_then(|it| if doc.matches(it, SLIDER) { Some(it) } else { drawn_in(doc, it, SLIDER) });
        if let Some(slider) = slider {
            doc.focus(slider);
            if !grab.pulls && doc.matches(slider, "input") {
                doc.select_input(slider);
            }
        }
    }
    notes(doc, root);
}

fn keys(doc: &mut Document, ev: &mut Event) {
    let Some(root) = root_of(doc, ev.current) else { return };
    let mods = ev.mods;
    if mods.secondary || mods.alt || mods.shift || mods.primary && ev.key != Some(Key::Enter) {
        return;
    }
    let Some(id) = doc.closest(ev.target, SLIDER).and_then(|it| id_of(doc, it)) else { return };
    let is_field = doc.matches(ev.target, "input");
    let Some(tries) = doc.state::<Tries>(root) else { return };
    let (Some(all), Some(is)) = (tries.sums.number(id).cloned(), tries.value(&tries.now, id)) else { return };
    let at = tries.at.as_ref().filter(|it| it.id == id);
    let before = at.and_then(|it| it.before);
    let begun = at.is_some_and(|it| it.typed.is_some()) || tries.now.get(&id).copied() != before;
    let to = match ev.key {
        Some(Key::Enter) => {
            taken(ev);
            return if mods.primary { sends(doc, ev.target) } else { takes(doc, root) };
        }
        Some(Key::Escape) => {
            taken(ev);
            if !begun {
                return hand(doc, |n| n.focus_box());
            }
            if let Some(tries) = doc.state_mut::<Tries>(root) {
                tries.grabs = None;
            }
            within(doc, root, ".is-held").into_iter().for_each(|it| doc.remove_class(it, "is-held"));
            return gives(doc, root, id, before, None);
        }
        Some(Key::Left) if !is_field => Some(all.step(is, -1)),
        Some(Key::Right) if !is_field => Some(all.step(is, 1)),
        Some(Key::Home) if !is_field => Some(all.low),
        Some(Key::End) if !is_field => Some(all.high),
        key => amount::stepped(&all, Some(is), key),
    };
    if to.is_some() {
        taken(ev);
        gives(doc, root, id, to, None);
    }
}

fn as_it_was(doc: &mut Document, from: NodeId) {
    let Some(root) = root_of(doc, from) else { return };
    if let Some(tries) = doc.state_mut::<Tries>(root) {
        tries.now = tries.was.clone();
        tries.at = None;
    }
    shows_all(doc, root);
    notes(doc, root);
    // The button is gone, and one goes on with the first of them.
    if let Some(it) = drawn_in(doc, root, SLIDER) {
        doc.focus(it);
    }
}

/// What is changed in this answer and not sent, for what is taken in it: both go with one press. From now on it is sent.
pub fn goes_with(doc: &mut Document, row: NodeId) -> Option<Back> {
    let root = within(doc, row, FIGURE).first().and_then(|it| root_of(doc, *it))?;
    let tries = doc.state_mut::<Tries>(root).filter(|it| it.may && it.is_changed())?;
    let back = tries.sums.back(&tries.reckoned());
    (tries.was, tries.at, tries.asks) = (tries.now.clone(), None, false);
    shows_all(doc, root);
    Some(back)
}

/// What was changed goes to its agent, with what was left and what follows.
fn sends(doc: &mut Document, from: NodeId) {
    if halts(doc, from) {
        return;
    }
    let Some(root) = root_of(doc, from) else { return };
    let Some(tries) = doc.state_mut::<Tries>(root).filter(|it| it.may && it.is_changed()) else { return };
    let Some((thing, id)) = tries.place else { return };
    let words = tries.sums.back(&tries.reckoned()).says();
    (tries.was, tries.at) = (tries.now.clone(), None);
    shows_all(doc, root);
    hand(doc, move |n| {
        n.act(|d| {
            // First, so that the disk has it in one place at every moment.
            d.fills_card(thing, id.item, IN_NUMBERS, None);
            d.say_back(thing, &words, vec![]);
        });
        n.focus_box();
    });
}

/// The row of an answer was drawn. Its numbers can be changed from when each part that is there is whole, and then they stay so
/// while more comes. `over`: nothing more of it comes.
pub fn stands(doc: &mut Document, row: NodeId, place: Place, heard: Heard, over: bool) {
    let soon = doc.take_state::<Soon>(row).is_some();
    let all = within(doc, row, FIGURE);
    let is_whole = |doc: &Document, it: NodeId| doc.state::<Figure>(it).is_some_and(|it| it.whole);
    let whole = all.iter().all(|it| is_whole(doc, *it));
    let Some(root) = all.first().and_then(|it| root_of(doc, *it)) else { return };
    let last = all.iter().filter_map(|it| doc.state::<Figure>(*it)).map(|it| it.n).max().unwrap_or(0);
    let asks = doc.has_class(row, "picks-open") && drawn_in(doc, row, ".pick-card .act.main").is_some();
    let held = is_held(doc, root);
    let Some(tries) = doc.state_mut::<Tries>(root) else { return };
    let stood = tries.place == Some(place);
    if !whole && !stood {
        if soon {
            shows(doc, root, &all);
        }
        return;
    }
    tries.asks = asks;
    tries.sums.keeps(last + 1);
    if tries.sums.free().next().is_none() {
        if soon {
            shows(doc, root, &all);
        }
        return;
    }
    let sums = &tries.sums;
    let given = |back: &Back| sums.hears(back).map(|it| it.into_iter().collect::<Given>());
    let was = heard.back.as_ref().and_then(given).unwrap_or_default();
    // What this person changed and has not sent lies over what was sent last, whoever sent that.
    let is_mine = stood && (tries.at.is_some() || tries.is_changed());
    let now = match heard.held {
        Some(Held { came: Some(it), .. }) => {
            Back::read(&it.words).as_ref().and_then(given).unwrap_or_else(|| was.clone())
        }
        Some(it) if !is_mine => {
            let it = it.numbers.into_iter().filter(|it| sums.is_free(it.0));
            was.clone().into_iter().chain(it).collect()
        }
        _ => was.clone().into_iter().chain(if is_mine { tries.changed() } else { Given::new() }).collect(),
    };
    let same = (tries.now == now, tries.was == was) == (true, true);
    (tries.now, tries.was, tries.place) = (now, was, Some(place));
    (tries.may, tries.next, tries.over) = (heard.may, !heard.past, over);
    // The hand had a number that was drawn once more.
    let lost = tries.grabs.is_some() && !held;
    if lost {
        tries.grabs = None;
    }
    // What hangs on nothing that one can change stands as it is.
    let ends = |it: &Figure| {
        let cells = |line: &Line| match line {
            Line::Row(it) => it.cells.iter().filter_map(number_in).collect::<Vec<_>>(),
            Line::Says(all) => {
                all.iter().filter_map(|it| if let Piece::Number(id) = it { Some(*id) } else { None }).collect()
            }
        };
        it.sheet.lines.iter().flat_map(cells).collect::<Vec<_>>()
    };
    let moves: Vec<_> = all
        .iter()
        .copied()
        .filter(|at| {
            let ids = doc.state::<Figure>(*at).map(&ends).unwrap_or_default();
            is_whole(doc, *at) && doc.state::<Tries>(root).is_some_and(|it| ids.iter().any(|id| it.sums.moves(*id)))
        })
        .collect();
    // Of what still comes nothing is new here with most of its words.
    if !whole && same && moves.iter().all(|it| doc.state::<Figure>(*it).is_some_and(|it| it.live)) {
        return;
    }
    // Under what one takes there is a button already.
    let is_choice = |at: &NodeId| doc.state::<Figure>(*at).is_some_and(|it| it.kind == Kind::Choice);
    let foot = moves.iter().copied().rfind(|it| !is_choice(it));
    for at in &moves {
        if let Some(figure) = doc.state_mut::<Figure>(*at) {
            (figure.live, figure.foot) = (true, Some(*at) == foot);
        }
    }
    shows(doc, root, if soon { &all } else { &moves });
    if lost {
        notes(doc, root);
    }
    keeps_keys(doc, root);
    let wanted = doc.state_mut::<Tries>(root).is_some_and(|it| it.is_changed() && std::mem::take(&mut it.wanted));
    if let Some(foot) = drawn_in(doc, row, ".sum-foot").filter(|_| wanted) {
        super::card::comes_up(doc, foot);
    }
}

/// The number that one was at was drawn once more, and nothing has the keyboard: it is there again, or the next digits would
/// land in the box.
fn keeps_keys(doc: &mut Document, root: NodeId) {
    let Some((id, caret)) = doc.state::<Tries>(root).and_then(|it| it.at.as_ref()).map(|it| (it.id, it.caret)) else {
        return;
    };
    if doc.focused().is_some() || is_held(doc, root) {
        return;
    }
    let Some(slider) = within(doc, root, SLIDER).into_iter().find(|it| id_of(doc, *it) == Some(id)) else { return };
    doc.focus(slider);
    if let Some(caret) = caret.filter(|_| doc.matches(slider, "input")) {
        doc.select_input_range(slider, caret, caret);
    }
}

/// The person wants back what they changed there. False: no answer has these numbers. `gone`: those words are removed, and then
/// the desk says nothing more of them.
pub fn come_back(nova: &mut Nova, thing: ThingId, item: ItemId, words: &str, gone: bool) -> bool {
    let Some(id) = Back::read(words).and_then(|it| nova.desk.sums_of(thing, item, &it)) else { return false };
    if gone {
        let came = CameBack { words: words.into(), files: vec![] }.in_card();
        nova.act(|d| d.fills_card(thing, id.item, IN_NUMBERS, Some(came)));
    }
    nova.later(move |doc, _| {
        let all = within(doc, doc.root(), FIGURE).into_iter().filter_map(|it| root_of(doc, it));
        let root = all.into_iter().find(|it| doc.state::<Tries>(*it).is_some_and(|it| it.place == Some((thing, id))));
        match root.and_then(|it| doc.state_mut::<Tries>(it)) {
            Some(tries) => tries.wanted = true,
            None => soon(doc, move |n| n.act(|d| d.go_to(thing, Some(id.item)))),
        }
    });
    true
}
