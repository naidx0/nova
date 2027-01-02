//! A talk: its rows, of which only those near the eye exist, over their end the box, and in that a question.

mod activity;
pub mod aside;
mod ask;
pub mod by_page;
mod chart;
pub mod compose;
pub mod crew;
pub use crew::Watched;
pub use passed::chosen_blocks;
#[cfg(test)]
mod aside_tests;
#[cfg(test)]
mod at_end_tests;
#[cfg(test)]
mod beat_tests;
#[cfg(test)]
mod did_tests;
mod edge;
pub mod elsewhere;
#[cfg(test)]
mod film_tests;
#[cfg(test)]
mod floats_tests;
pub mod folders;
#[cfg(test)]
mod folds_read_tests;
#[cfg(test)]
mod folds_tests;
pub mod forked;
#[cfg(test)]
mod forked_tests;
pub mod given;
#[cfg(test)]
mod given_tests;
mod goal;
#[cfg(test)]
mod goal_tests;
pub mod going;
#[cfg(test)]
mod halts_tests;
pub mod head;
mod held;
#[cfg(test)]
mod held_tests;
mod helps;
pub(crate) mod ink;
pub mod keep;
#[cfg(test)]
mod keep_tests;
mod lacks;
#[cfg(test)]
mod lacks_tests;
pub(crate) mod large;
pub mod leaving;
mod left;
#[cfg(test)]
mod left_tests;
mod line;
pub mod links;
pub mod models;
#[cfg(test)]
mod models_tests;
mod names;
#[cfg(test)]
mod names_tests;
pub use models::{
    Models, NAME as MODELS, TALL, open as choose_model, open_for_new, open_for_new_in, turn as who_answers,
};
#[cfg(test)]
mod afar_tests;
#[cfg(test)]
mod back_read_tests;
#[cfg(test)]
mod back_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod long_tests;
pub mod may;
mod opened;
mod passed;
#[cfg(test)]
mod place_tests;
mod prints;
pub mod projects;
mod proof;
#[cfg(test)]
pub mod proof_tests;
#[cfg(test)]
mod read_tests;
pub mod relay;
mod retired;
pub mod rows;
pub mod sees;
#[cfg(test)]
mod sent_tests;
pub mod settled;
#[cfg(test)]
mod settled_tests;
#[cfg(test)]
mod stands_tests;
#[cfg(test)]
mod steer_tests;
pub mod there;
#[cfg(test)]
mod there_tests;
#[cfg(test)]
mod twice_tests;
pub mod voice;
mod waits;
#[cfg(test)]
mod waits_tests;
#[cfg(test)]
mod walk_tests;
pub use compose::{send, send_as, sent, turn as sends};
pub use given::{listen, one_file, paste, put};
pub use head::{folds, is_open_over};
#[cfg(target_os = "macos")]
pub use helps::pastes;
pub use links::follow;
pub use rows::say;
pub use waits::uncovered;
#[cfg(test)]
mod ask_tests;
#[cfg(test)]
mod chapters_tests;
#[cfg(test)]
mod compacts_tests;
#[cfg(test)]
mod opened_tests;
#[cfg(test)]
mod passed_tests;
#[cfg(test)]
mod plain_tests;
mod slider;
mod sources;
#[cfg(test)]
mod sources_tests;
#[cfg(test)]
mod stopped_tests;
#[cfg(test)]
mod story_tests;
#[cfg(test)]
mod stream_tests;
mod swap;
#[cfg(test)]
mod swap_tests;
#[cfg(test)]
pub mod tests;
mod thinks;
#[cfg(test)]
mod thinks_tests;
pub mod trace;
#[cfg(test)]
mod turns_tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::rc::Rc;

use nova_desk::{Hand, Is, Message, RowId, Show};
use nova_model::{ThingId, Who};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, ItemSelection, NodeId, ScrollBlock, Sheet, sheet, ui};

use crate::all;
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::once::once;
use crate::press::soon;
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("talk.css");

/// What a row is taken to be until it has been drawn once.
const GUESS: f32 = 44.0;
/// This near to the first row, older ones are asked for. Two fingers throw a talk so far in two or three pictures.
const NEAR: f32 = 4000.0;
/// How strongly the end draws the talk to it: a line is gone in a third of a second.
const PULLS: f64 = 18.0;
/// So long after one came to a talk, sent something or pressed, what comes of that is there at once and does not glide.
const SOON: f64 = 0.3;
/// By then what was pressed has unrolled, and a line near the end came up for it.
const UNROLLED: f64 = 0.2;
/// So long nobody is at a block of helpers that is over before it folds: `--holds`.
const HOLDS: f64 = 0.9;
/// So long after the end of a turn its work goes into its line.
const OVER: f64 = 1.0;
/// So long one that is done keeps its line, and not more often than that do lines change.
const STAYS: f64 = 2.0;
const GIVES: f64 = 1.0;
/// The pill of what is kept in sight, with the 8 of air under it.
const FLOATS: f32 = 36.0;
/// This far from the end a button leads there.
const FAR: f32 = 120.0;
/// A line of the talk. With less than that below, nothing of it goes out before the box.
const UNDER: f32 = 24.0;
/// A thought of two lines.
const PLACE: f32 = 52.0;
/// One line of what a step says.
const ONE: f32 = 24.0;
/// So much under a line that was pressed is seen at the least: three lines of what it opened. And so much of a talk that holds
/// its place.
const SHOWS: f32 = 72.0;
/// The air between a card that was opened again and the box.
const CLEAR: f32 = 8.0;
/// The air over the first thing in sight.
const TOP: f32 = 12.0;
/// Over so much of its upper edge the talk goes out of sight.
pub const GONE: f32 = 24.0;

/// So long is a row lit that one was led to: `--meant`.
const MEANT: f64 = 1_600.0;

/// As high as `.work-line`. Inside the work that goes on it is 2 less.
const LINE: f32 = 28.0;
/// As `.inside-2`.
const INSIDE: f32 = 25.0;

/// The row that one was led to is lit for a moment, once it is drawn there.
fn meant(doc: &mut Document, list: NodeId, id: RowId) {
    doc.after_for(list, 60.0, move |doc| {
        let is = |node: &NodeId| rows::line_of(doc, *node).is_some_and(|it| it.0 == id);
        let Some(row) = doc.children(list).iter().copied().find(is) else { return };
        doc.add_class(row, "is-meant");
        doc.after_for(row, MEANT, move |doc| doc.remove_class(row, "is-meant"));
    });
}

/// How high a row is before it is laid out, with the room that keeps it at its distance. Of words about as much as their lines
/// need, or a window full of long ones is made to find out that one of them fills it.
fn guess(nova: &Nova, around: &rows::Around, i: usize) -> f32 {
    let lines = |text: &str| text.lines().map(|line| 1 + line.len() / 90).sum::<usize>().max(1) as f32;
    let Some(row) = nova.desk.row(around.thing(), i) else { return GUESS };
    if rows::is_away(around, &row) {
        return 0.0;
    }
    let inside = row.inside > 1;
    let line = if inside { LINE - 2.0 } else { LINE };
    // One line. Taken for higher, what is over it came down by the rest a picture later.
    let own = match row.is {
        Is::Said(Message { by_nova: Some(_), open: false, .. }) => 24.0,
        Is::Said(Message { by: Who::Me, text, open: false, .. }) if rows::is_long(text) => 280.0,
        Is::Words { text, .. } => 24.0 * lines(text),
        Is::Said(Message { by: Who::Me, text, .. }) => 16.0 + 24.0 * lines(text),
        Is::Work(it) if let Some(state) = sees::state(nova, around.thing(), &it) => {
            if state.large {
                464.0
            } else {
                185.0
            }
        }
        Is::Live { .. } | Is::Head { .. } | Is::Quiet { .. } => opened::LINE,
        // An answer has a line of its own under what it answers.
        Is::Passed { all, .. } => all.iter().map(|it| if it.answer().is_some() { 2.0 * LINE } else { LINE }).sum(),
        Is::End(_) | Is::Over(..) | Is::Speaks(_) | Is::Rest { .. } => LINE,
        Is::Fold { .. } => LINE - 2.0,
        Is::Files(_) => LINE - 5.0,
        Is::Thinks { text, .. } => 8.0 + 22.0 * lines(&text),
        // A thought alone rolls up to its line by itself: `Talk::rolls`.
        Is::Work(it) if !it.open && it.reads.is_empty() && (inside || !it.thought) => {
            if row.inside == 2 {
                LINE
            } else {
                line
            }
        }
        Is::Made(ended) => crate::files::row_height(nova, around.thing(), row.id.item, ended),
        Is::Saw(_) => 64.0,
        Is::Shared(_) => 56.0,
        Is::Ask(_) => 30.0,
        _ => GUESS,
    };
    own + rows::room(nova, around, i)
}

/// What the person did last in a talk: sent something, and whoever does that looks at its end, or pressed this line, which
/// stood so high, to open it. It stays there, under the pointer.
#[derive(Clone, Copy)]
struct Did {
    thing: ThingId,
    line: Option<(NodeId, f32)>,
    sent: bool,
    /// It gets lower, and what is over it stays where it is: what comes next takes that room.
    leaves: bool,
}

/// A line of what an agent did: a step, or one that stands for several.
fn is_work(doc: &Document, row: NodeId) -> bool {
    ["in-story", "told-under", "row-heads", "row-live", "row-work", "row-thinks", "row-quiet"]
        .iter()
        .any(|it| doc.has_class(row, it))
}

#[derive(Default)]
struct Looks(Option<Did>);

pub fn looks(nova: &mut Nova, thing: ThingId, opens: Option<(NodeId, f32)>) {
    if opens.is_none() {
        nova.desk.stand(thing, u64::MAX);
    }
    nova.my::<Looks>().0 = Some(Did { thing, line: opens, sent: opens.is_none(), leaves: false });
}

/// Something was pressed in a card of an answer that makes it higher or lower, or sent from there.
pub fn looks_at(nova: &mut Nova, thing: ThingId, card: (NodeId, f32), sent: bool) {
    nova.my::<Looks>().0 = Some(Did { thing, line: Some(card), sent, leaves: true });
}

/// The row on top, how far down in it one is, and how wide and high it is.
#[derive(Clone, Copy)]
struct Place {
    row: RowId,
    down: f32,
    size: [f32; 2],
    edge: Option<Edge>,
}

/// What stands at the edge of the page in a long answer: which of its paragraphs, how much of that is gone over the edge, and so
/// many points more.
#[derive(Clone, Copy)]
struct Edge {
    which: usize,
    gone: f32,
    more: f32,
}

/// What the words of an answer stand in.
const PARAGRAPHS: &str = "p, li, h1, h2, h3, h4, pre, tr";
/// One that begins no further than this under the edge is what one reads first.
const READS: f32 = 200.0;

impl Edge {
    /// `down`: so far down in the row the edge is. A paragraph that begins near it stays as far from it as it was. Of one that fills
    /// the page it is a part.
    fn of(doc: &mut Document, row: NodeId, down: f32, part: f32) -> Option<Self> {
        let edge = doc.rect(row).raw().y + down * part;
        let all = doc.query_all_in(row, PARAGRAPHS).ok()?;
        let which = all.partition_point(|it| doc.rect(*it).raw().y < edge);
        if let Some(it) = all.get(which) {
            let under = (doc.rect(*it).raw().y - edge) / part;
            if under < READS {
                return Some(Self { which, gone: 0.0, more: -under });
            }
        }
        let which = which.checked_sub(1)?;
        let it = doc.rect(all[which]).raw();
        let gone = (edge - it.y).min(it.h);
        Some(Self { which, gone: gone / it.h.max(1.0), more: (edge - it.y - gone) / part })
    }

    /// How far down in the row that is now.
    fn now(self, doc: &mut Document, row: NodeId, part: f32) -> Option<f32> {
        let it = *doc.query_all_in(row, PARAGRAPHS).ok()?.get(self.which)?;
        let [row, it] = [row, it].map(|it| doc.rect(it).raw());
        Some(it.y - row.y + self.gone * it.h + self.more * part)
    }
}

/// Which row was on top in the talks that went out of sight, and how far down in it one was. That row the desk keeps too.
#[derive(Default)]
struct Places(RefCell<HashMap<ThingId, Place>>);

/// Where the person looks. The listeners of the talk change it, too.
#[derive(Default)]
struct Eye {
    /// At the last row, and not at something further up.
    follows: Cell<bool>,
    /// A question opens over the talk without moving it. A press on "To the end" scrolls clear of it.
    clear_box: Cell<bool>,
    /// The line at the end that was pressed to open it, until it is closed or the person goes elsewhere.
    opened: Cell<Option<NodeId>>,
    /// What a question in the box needs. It gives the talk more room to scroll and moves nothing.
    room: Cell<f32>,
    /// A line gets lower because somebody shut it: the talk is shorter than its page for some pictures, and an end there is none.
    shuts: Cell<bool>,
    /// Where it stood last. Only who goes up from there leaves the end.
    y: Cell<f32>,
    /// Where a glide goes that is under way.
    heads: Cell<Option<by_page::Heads>>,
    first: Cell<Option<RowId>>,
    /// Somebody comes back to where they read, and their row is not laid out yet.
    back: Cell<bool>,
    /// What the desk heard of `follows`: who reads further up keeps the place when much was missed.
    told: Cell<Option<bool>>,
    /// There are rows before the first one that is here.
    older: Cell<bool>,
    /// When the pointer last moved over the talk or pressed there, and at which row.
    moved: Cell<Option<(f64, RowId)>>,
    /// When the wheel last turned there, and when a key was last pressed.
    turned: Cell<Option<f64>>,
    typed: Cell<Option<f64>>,
}

/// So long after its last movement a hand is at what it did, in milliseconds. What comes under a pointer that lies there is not
/// under a hand.
const HAND: f64 = 3_000.0;

/// Where in the talk stood what Nova did, and how far it is held from its place in the page for that.
struct Stood {
    at: [f32; 2],
    by: [f32; 2],
}

/// A row that is laid out: which it is, how far down in the window and how high.
type Row = (RowId, NodeId, f32, f32);

#[derive(Default)]
pub struct Talk {
    thing: ThingId,
    at: NodeId,
    scroll: NodeId,
    list: NodeId,
    end: NodeId,
    back: NodeId,
    /// The way back to where one came from.
    came: NodeId,
    /// One was led to this row.
    lights: Option<RowId>,
    dock: NodeId,
    /// Where it goes out at its upper end, and the way to the lower one.
    fades: NodeId,
    to_end: NodeId,
    /// It lies on glass, and what goes out there is masked.
    glass: bool,
    pane: Option<NodeId>,
    /// What is open over the line of the box stands in it.
    view: Option<NodeId>,
    /// What is kept in sight lies over the last words.
    kept: bool,
    /// Pending bubbles at the end of the talk.
    waits: Option<NodeId>,
    /// What is said over the box, the line right over it, and what was left behind. Such a line has the beat of the talk while
    /// nothing else is there.
    over_box: [Option<NodeId>; 3],
    /// Only the local send can lead us ahead of messages queued for later.
    sent_item: Option<nova_model::ItemId>,
    asked: ask::Asked,
    /// Where the key leads that goes through what waits, as it stands over the box.
    leads: Option<nova_desk::Leads>,
    /// Where it stands.
    question: NodeId,
    /// So high a card of questions stands over the box.
    card: f32,
    /// And all that waits there. What waits became its line in this picture, or the other way.
    asks_high: f32,
    turned: bool,
    /// The field and what stands behind its caret.
    field: NodeId,
    quiet: NodeId,
    helps: helps::Quiet,
    eye: Rc<Eye>,
    /// The line that was pressed just now, where it stood and how high it was.
    pressed: Option<(NodeId, f32, f32)>,
    /// It is the last line of the talk, right over the box, and what it opens is the new end.
    at_end: bool,
    /// The row of the line that was pressed last. It can be drawn anew, and is the same one all the same.
    line_row: Option<RowId>,
    /// Its line stood for one step alone, and that step takes its place: its row is another one, and nothing is known of that yet.
    gave_place: bool,
    /// That row goes from where its line stood: how far down in it that is can be another then.
    by_line: Option<RowId>,
    /// Until then the line that was shut gets lower, and what it leaves free under the talk stays free: else all would come down,
    /// and the line would go from under the pointer.
    shuts: f64,
    /// When that line was shut, until something new comes or the person goes elsewhere: nothing goes to the end for it.
    was_shut: Option<f64>,
    /// How the rows stood from that of the opened line to the end, until something new came there. Not only the last one: who helps
    /// stays at the end as long as they work, and what comes next stands over them.
    had: Vec<(RowId, u32)>,
    news: bool,
    /// All that came since is in sight together with that line, and the talk goes on with what comes.
    along: bool,
    /// When rows came or went last.
    changed: f64,
    /// When the talk got shorter than the place where somebody reads further up. Free room under it keeps their row, and they see its
    /// end without having gone there: nothing leads them away until something new comes or they turn the wheel.
    keeps_up: Option<f64>,
    /// Since they went up the end was out of sight. Who is in a talk that is seen whole has nowhere to go up to, and goes on with it.
    apart: bool,
    /// How the rows stood when it was pressed, until they stand still again.
    lines: Vec<Row>,
    /// How they stood when a step went into the line over it.
    joins: Vec<Row>,
    /// Those that were sent off in this picture, and where they were taken to end.
    sent: (f64, Vec<Row>),
    /// The air under the last row, as if nothing were drawn larger: as high as the box, and more after that got lower, until
    /// something new stands in it.
    air: f32,
    /// How high the head over it is. A talk that is alone in its tab has none.
    below: f32,
    /// Before its first message: how the page under the box stands.
    new: crate::fresh::Stands,
    /// How much has gone out at the upper end, as far as it fades there.
    gone: f32,
    size: [f32; 2],
    rows: usize,
    /// The rows that stood here in the last picture, from the last line of work on: which, how far down and how high.
    under: Vec<(RowId, f32, f32)>,
    /// All rows that stood there.
    all: Vec<RowId>,
    /// Where the talk stood in it.
    stood: f32,
    first: Option<RowId>,
    /// It began with this row again, and still stands there.
    began: Option<usize>,
    /// The same, and how far down in it one stood, until it is laid out.
    back_to: Option<Place>,
    /// That row was there in the picture before.
    back_there: bool,
    /// The row on top and how far down in it one is, for who reads further up.
    stands: Option<Place>,
    writing: Option<RowId>,
    /// From when on the end is there at once, by the clock. It is still to come: without end.
    at_once: f64,
    /// Until then it glides to the end all the same: what was pressed is a part of the talk, and goes along.
    softly: f64,
    /// And until then nothing over that comes down when it gets lower.
    leaves: f64,
    /// Where the last row ended when a card was pressed, and those that came since.
    after: (f32, Vec<RowId>),
    /// When a long thought that is over got lower last, and which.
    thought: (f64, Option<NodeId>),
    /// From where on the steps stood in the last picture.
    steps: Option<u64>,
    /// Where somebody was in what it did, as the desk was told.
    hand: Option<Hand>,
    /// The turn that is over, by the place behind it, and since when one sees that.
    over: Option<(u64, f64)>,
    /// Lines went into the one over them in this picture, and what had done so until then.
    falls: bool,
    folds: [u64; 2],
    /// The last row that stood there when something folded, and where one saw it: there it stays.
    keeps: Option<(RowId, f32)>,
    /// The same for who reads at a line that they opened, until the picture is drawn: what is over it can still turn out higher.
    held: Option<(f64, RowId, f32)>,
    /// It was all of a turn that folded, and not a step of it.
    whole: bool,
    /// So much room is over the first row of a talk that got shorter than its page, until new words fill it.
    over_it: f32,
    /// It glides, and when it moved last.
    glides: bool,
    /// The block that is over, and since when nobody is at it.
    rests: Option<(RowId, f64)>,
    /// It folds since then, and its head was in sight when that began: else what stands under it stays where it is.
    closes: Option<(f64, bool)>,
    /// Those in a block that are done and can give their line to one at work, and since when.
    done: Vec<(ThingId, f64)>,
    /// When a line was given last.
    gave: f64,
    /// How fast what is left of its way gets less, a second.
    speed: f64,
    clock: f64,
    /// Where its way ends and how high its page is, when nothing but that way moved in the last picture.
    way: Option<[f32; 2]>,
    /// From where to where it went in this picture before all was laid out.
    ahead: Option<[f32; 2]>,
}

/// What is left of the way after so many seconds. It sets out softly, lands softly and never goes beyond, and when more comes
/// on its way it goes on at the speed that it has: a page that sets out at once with each new line goes in jolts.
fn glide(left: f32, speed: &mut f64, since: f64) -> f32 {
    let (way, fades) = (f64::from(left), (-PULLS * since).exp());
    let turns = PULLS * way - *speed;
    *speed = (*speed + PULLS * since * turns) * fades;
    ((way + turns * since) * fades).max(0.0) as f32
}

impl Talk {
    pub fn new(doc: &mut Document, host: NodeId, thing: ThingId, _: &Nova) -> Self {
        let eye = Rc::new(Eye { follows: Cell::new(true), ..Eye::default() });
        let (seen, goes) = (Rc::clone(&eye), Rc::clone(&eye));
        let (mut scroll, mut list, mut end, mut back, mut came, mut dock, mut fades, mut to_end) = Default::default();
        let at = ui!(retain doc, host =>
            <div class="talk reads" on:dragenter={move |doc: &mut Document, ev: &mut Event| given::over(doc, ev, thing)}
                on:dragover={move |doc: &mut Document, ev: &mut Event| given::over(doc, ev, thing)}
                on:dragleave={|doc: &mut Document, ev: &mut Event| doc.remove_class(ev.current, "talk-takes")}
                on:drop={move |doc: &mut Document, ev: &mut Event| given::dropped(doc, ev, thing)}>
                <div ref={&mut fades} class="talk-fades"></div>
                <div ref={&mut scroll} class="talk-scroll scrolls" role="log" aria-label="Session"
                    on:scroll={move |doc: &mut Document, ev: &mut Event| {
                        let (y, most) = (doc.node(ev.current).scroll.y, doc.max_scroll(ev.current).y);
                        let (was, ends) = (seen.y.get(), most - seen.room.get() - y < 2.0);
                        // Something above grew in the moment of a wheel: what the person did is told right after this.
                        if !ev.anchored || y > was {
                            seen.y.set(y);
                        }
                        // On the way back its rows are as high as they were guessed, and an end there is none.
                        let ends = ends && !seen.back.get() && !seen.shuts.get();
                        let follows = ends || seen.follows.get() && y >= was - 0.5;
                        if ends && !ev.anchored && y > was + 0.5 {
                            seen.opened.set(None);
                        }
                        if !ev.anchored {
                            seen.follows.set(follows);
                        }
                        let follows = seen.follows.get();
                        if seen.told.replace(Some(follows)) != Some(follows) {
                            soon(doc, move |n| n.act(|d| d.reads_above(thing, !follows)));
                        }
                        if y < NEAR && most > 0.0 && seen.older.get() {
                            soon(doc, move |n| if n.desk.around(thing).older { n.act(|d| d.scrolled_up(thing)) });
                        }
                    }}>
                    <div ref={&mut list} class="talk-rows"></div>
                    <div ref={&mut end} class="talk-end"></div>
                </div>
                <div ref={&mut back}></div>
                <div ref={&mut came}></div>
                <div ref={&mut dock} class="dock"></div>
                <button ref={&mut to_end} class="glass clear icon to-end" title="Scroll to bottom" aria-label="Scroll to bottom" on:click={move |doc: &mut Document, _: &mut Event| {
                    by_page::to_end(doc, &goes);
                    soon(doc, |n| n.focus_box());
                }}><i:arrow-down/></button>
            </div>
        );
        #[cfg(all(windows, feature = "measure"))]
        doc.on(at, stencil_ui::EventKind::Input, |_, _| crate::meter::input());
        for kind in [stencil_ui::EventKind::PointerMove, stencil_ui::EventKind::PointerDown] {
            let eye = Rc::clone(&eye);
            doc.on(scroll, kind, move |doc, ev| {
                let row = doc.closest(ev.target, ".talk-row").and_then(|it| rows::line_of(doc, it));
                eye.moved.set(row.map(|it| (doc.now, it.0)));
            });
        }
        let (turns, types) = (Rc::clone(&eye), Rc::clone(&eye));
        doc.on(scroll, stencil_ui::EventKind::Wheel, move |doc, _| turns.turned.set(Some(doc.now)));
        doc.on(scroll, stencil_ui::EventKind::KeyDown, move |doc, _| types.typed.set(Some(doc.now)));
        links::listen(doc, scroll, thing);
        by_page::listen(doc, scroll, Rc::clone(&eye));
        all::reads(doc, scroll, move |n| rows::says_all(n, thing));
        doc.sync_items(list, ItemSelection::Stored, [], |_, _| GUESS);
        let pane = doc.closest(host, ".pane");
        let glass = doc.closest(host, ".talk-on-glass").is_some();
        Self {
            thing,
            at,
            scroll,
            list,
            end,
            back,
            came,
            dock,
            fades,
            to_end,
            glass,
            pane,
            eye,
            at_once: f64::INFINITY,
            softly: 0.0,
            leaves: 0.0,
            thought: (f64::NEG_INFINITY, None),
            ..Self::default()
        }
    }

    /// How high the view over the box stands now, and to where it is on its way: what is in it hangs at its lower edge.
    fn opens_to(&self, doc: &mut Document, view: NodeId, most: f32, part: f32) -> [f32; 2] {
        let now = doc.rect(view).raw().h;
        doc.style(view).var("--half", &format!("{}px", most / part));
        let there = |doc: &Document, of: NodeId, what: &str| {
            doc.children(of).iter().copied().find(|it| doc.has_class(*it, what) && !doc.has_class(*it, "bye"))
        };
        let slot = there(doc, view, "over-slot");
        let is = slot.and_then(|it| there(doc, it, "sheet")).or_else(|| there(doc, view, "over-crew"));
        let high = is.map_or(0.0, |it| doc.rect(it).raw().h);
        // One comes to a talk in which it was open already.
        doc.toggle_class(view, "at-once", self.at_once == f64::INFINITY);
        doc.style(view).var("--high", &format!("{}px", high / part));
        [now, high]
    }

    /// Where one stood when it went out of sight, if that row is there.
    fn stood_at(&self, nova: &Nova) -> Option<(usize, Place)> {
        let place = *nova.see::<Places>().0.borrow().get(&self.thing)?;
        Some((nova.desk.row_ids(self.thing).position(|it| it.0 == place.row)?, place))
    }

    /// How wide and high a row is that stands there.
    fn row_size(&self, doc: &mut Document, row: usize, part: f32) -> [f32; 2] {
        let rect = doc.item_element(self.list, row).map(|it| doc.rect(it).raw());
        rect.map_or([0.0; 2], |it| [it.w / part, it.h / part])
    }

    /// Every row that is near the eye, as it is now. One that looks the same is left alone.
    fn bind(&self, doc: &mut Document, nova: &Nova) {
        let around = rows::Around::of(nova, self.thing);
        doc.bind_item_rows(self.list, |doc, i, _, old| rows::bind(doc, nova, &around, i, old));
    }
}

#[cfg(test)]
thread_local! {
    static DRAWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How often a talk asked before a picture who works.
    pub static ASKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where what waits for the person stands at this box.
fn place_id(thing: ThingId) -> String {
    format!("at-box-{thing}")
}

impl Talk {
    /// It came from the talk, or it went and what stands over it comes down onto the box.
    /// `all`: so high stands all that waits there. What becomes its line, or comes out of it, takes them along as well.
    fn over_card(&mut self, doc: &mut Document, high: f32, all: f32) {
        let (was, had) = (std::mem::replace(&mut self.card, high), std::mem::replace(&mut self.asks_high, all));
        crate::shown::card::lands(doc);
        let by = match () {
            () if std::mem::take(&mut self.turned) => all - had,
            () if high == 0.0 => -was,
            () => 0.0,
        };
        if by != 0.0 && self.at_once != f64::INFINITY && !crate::pace::at_once(doc) {
            for node in doc.query_all_in(self.dock, ".over-lines, .box-above").unwrap_or_default() {
                crate::glide::goes(doc, node, Vec2::new(0.0, by), crate::glide::SLIDES);
            }
        }
    }

    /// The rows from the last line of work on, as they are laid out.
    fn under(&self, doc: &Document) -> Vec<(NodeId, RowId, f32, f32)> {
        let children = doc.children(self.list);
        if !children.iter().any(|&node| rows::line_of(doc, node).is_some_and(|(_, work)| work)) {
            return Vec::new();
        }
        let mut all: Vec<_> = children
            .iter()
            .filter_map(|&node| {
                let (id, work) = rows::line_of(doc, node)?;
                Some((work, (node, id, doc.offset_in(node, self.list).y, doc.box_size(node).h)))
            })
            .collect();
        all.sort_by(|a, b| a.1.2.total_cmp(&b.1.2));
        let from = all.iter().rposition(|it| it.0).unwrap_or(all.len());
        all.into_iter().skip(from).map(|it| it.1).collect()
    }

    /// What came since the last picture is not in the list yet: its numbers are those of other rows. It is drawn next.
    fn is_behind(&self, nova: &Nova) -> bool {
        self.rows != nova.desk.rows(self.thing) || self.first != nova.desk.row_ids(self.thing).next().map(|it| it.0)
    }

    /// Nothing goes on in it but its way to the end: nobody is at it, and nothing folds, opens or waits.
    fn only_goes(&self, doc: &Document, nova: &Nova) -> bool {
        let eye = &self.eye;
        let hand = crate::pace::busy(doc) || crate::pace::at_once(doc) || doc.scroll_target(self.scroll).is_some();
        let just = nova.clock - self.at_once.max(nova.pressed) < SOON || nova.clock < self.shuts.max(self.leaves);
        let held = self.pressed.is_some() || self.keeps.is_some() || self.held.is_some() || self.was_shut.is_some();
        let moves = !self.lines.is_empty() || !self.joins.is_empty() || self.over_it != 0.0 || self.closes.is_some();
        let waits = self.waits.is_some() || self.sent_item.is_some() || self.back_to.is_some();
        let seen = !nova.unseen && !nova.undrawn && !nova.returns && eye.follows.get() && eye.opened.get().is_none();
        seen && !hand && !just && !held && !moves && !waits && !self.is_behind(nova)
    }

    /// How far down one can scroll in it, and less than nothing when it is lower than its page.
    fn depth(&self, doc: &Document) -> f32 {
        let most = doc.max_scroll(self.scroll).y;
        let lacks = doc.offset_in(self.end, self.scroll).y + doc.box_size(self.end).h - doc.box_size(self.scroll).h;
        if most > 0.0 { most } else { lacks.min(0.0) }
    }

    /// How high a row is that changed the list knows a picture later, and the row itself at once. What stands under it, as this row,
    /// is elsewhere then. `row`: one that is in sight, and of those over it only the ones in sight count.
    fn is_late(&self, doc: &Document, row: NodeId) -> bool {
        let top = doc.offset_in(self.scroll, doc.root()).y;
        let all = self.lines(doc);
        let over = all.iter().position(|it| it.1 == row).unwrap_or(0);
        // With the one right under it: what the row itself opened is not known either.
        all[..all.len().min(over + 2)]
            .windows(2)
            .any(|two| two[0].2 + two[0].3 > top && (two[1].2 - two[0].2 - two[0].3).abs() > 0.5)
    }

    fn lines(&self, doc: &Document) -> Vec<Row> {
        let from = doc.offset_in(self.list, doc.root()).y - doc.node(self.scroll).scroll.y;
        let row = |node: &NodeId| {
            let y = from + doc.offset_in(*node, self.list).y;
            Some((rows::line_of(doc, *node)?.0, *node, y, doc.box_size(*node).h))
        };
        let mut all: Vec<_> = doc.children(self.list).iter().filter_map(row).collect();
        all.sort_by(|a, b| a.2.total_cmp(&b.2));
        all
    }

    /// Rows came or went under the line that was pressed. Those in sight go from where they stood, and no other one: what
    /// unrolls in a row makes room by itself. `rect`: what one sees of the talk. `card`: that was pressed, and all goes along
    /// with it when it gets higher or lower.
    fn unfolds(&mut self, doc: &mut Document, rect: [f32; 2], card: bool) {
        if self.lines.is_empty() {
            return self.ends_elsewhere(doc);
        }
        let now = self.lines(doc);
        let was = std::mem::take(&mut self.lines);
        let seen = |it: &Row| it.2 < rect[1] && it.2 + it.3 > rect[0];
        let old = |it: &Row| was.iter().find(|old| old.0 == it.0);
        // One that got longer in one picture, as words that were cut, uncovers the rest of itself.
        let grew = |it: &Row| old(it).map_or(0.0, |old| it.3 - old.3);
        let longer: Vec<_> = now.iter().filter(|it| seen(it) && grew(it) > 4.0).map(|it| (it.1, grew(it))).collect();
        let ids = |all: &[Row]| all.iter().map(|it| it.0).collect::<Vec<_>>();
        self.after.1.retain(|_| card);
        self.after.1.extend(now.iter().filter(|it| card && old(it).is_none()).map(|it| it.0));
        let came = |it: &Row| self.after.1.contains(&it.0);
        let went = |it: &Row| card && old(it).is_some_and(|old| (it.2 - old.2).abs() > 0.5);
        let stands = |it: &Row| grew(it).abs() < 4.0 && !went(it);
        if ids(&now) == ids(&was) && longer.is_empty() && now.iter().all(stands) {
            return;
        }
        let short = |all: &[Row], which: &dyn Fn(&Row) -> bool| {
            all.iter().filter(|it| which(it)).map(|it| (it.0, it.1, it.2)).collect::<Vec<_>>()
        };
        let moves = short(&now, &|it| seen(it) || old(it).is_some_and(seen));
        let ends = now.last().map(|it| (it.2 + it.3).min(rect[1]));
        crate::glide::along(doc, &short(&was, &|it| !came(it)), &moves, ends.filter(|_| !card));
        // What the person said by a card has its place, and the edge of that uncovers it as it goes up.
        let mut first = None;
        for (_, node, y, _) in now.iter().filter(|it| came(it)) {
            let covered = self.after.0 - y - crate::glide::off(doc, *node).y;
            crate::glide::bares(doc, *node, [covered, *first.get_or_insert(*y) - y]);
        }
        for (node, by) in longer {
            crate::glide::opens(doc, node, by);
        }
        // How high it is what came is known in the next picture only. And the list hears of the height of a card after this,
        // and says in the same picture where all under it stands.
        let settles = |it: &Row| old(it).is_none_or(|old| (it.3 - old.3).abs() > 0.5);
        if self.pressed.is_some() || card && now.iter().any(settles) {
            self.lines = now;
        } else {
            self.sent = (doc.now, now.into_iter().filter(|it| was.iter().any(|old| old.0 == it.0)).collect());
        }
    }

    /// How high a new row is was guessed when those under it were sent off, and in the same picture it is known: they still
    /// begin where one saw them.
    fn ends_elsewhere(&mut self, doc: &mut Document) {
        if self.sent.0 != doc.now {
            return self.sent.1.clear();
        }
        if self.sent.1.is_empty() {
            return;
        }
        for (id, node, y, _) in self.lines(doc) {
            if let Some(it) = self.sent.1.iter_mut().find(|it| it.0 == id)
                && (it.2 - y).abs() > 0.1
            {
                crate::glide::goes(doc, node, Vec2::new(0.0, it.2 - y), crate::glide::UNROLLS);
                it.2 = y;
            }
        }
    }

    /// A step went into the line over it: all under it comes up from where it stood, in one movement.
    fn comes_up(&mut self, doc: &mut Document) {
        let was = std::mem::take(&mut self.joins);
        if was.is_empty() || crate::pace::at_once(doc) {
            return;
        }
        let now = self.lines(doc);
        // How high a row is that changed the list knows a picture later, and the row itself at once.
        let mut y = now.first().map_or(0.0, |it| it.2);
        for (id, node, _, high) in &now {
            let by = was.iter().find(|it| it.0 == *id).map_or(0.0, |old| old.2 - y);
            if by > 1.0 {
                crate::glide::goes(doc, *node, Vec2::new(0.0, by), opened::PLACE);
            }
            y += high;
        }
    }

    /// What it said becomes the head of what it does now: its sign comes, and its words make room for it.
    fn names(&self, doc: &mut Document) {
        for node in doc.children(self.list).to_vec() {
            let Some((id, _)) = rows::line_of(doc, node).filter(|it| it.0.part == nova_desk::Part::Chapter) else {
                continue;
            };
            let was = RowId { part: nova_desk::Part::Item, ..id };
            if !self.all.contains(&id) && self.all.contains(&was) {
                doc.add_class(node, "told-names");
            }
        }
    }

    /// What Nova did goes where it stood.
    fn rolls(&mut self, doc: &mut Document, nova: &Nova) {
        let row = |node: &NodeId| Some(rows::line_of(doc, *node)?.0);
        self.all = doc.children(self.list).iter().filter_map(row).collect();
        // It stands behind the rows, and how high the new ones are is known a picture later.
        for goes in doc.query_all_in(self.end, ".typing-row.bye").unwrap_or_default() {
            let Some(mut it) = doc.take_state::<Stood>(goes) else { continue };
            let (list, now) = (doc.rect(self.list).raw(), doc.rect(goes).raw());
            it.by = [it.by[0] + it.at[0] - (now.x - list.x), it.by[1] + it.at[1] - (now.y - list.y)];
            let [x, y] = it.by.map(|it| it / nova.larger());
            doc.style(goes).var("--was", &format!("{x}px, {y}px"));
            doc.set_state(goes, it);
        }
    }

    fn row_at(&self, doc: &Document, row: RowId) -> Option<NodeId> {
        let has = |it: &&NodeId| rows::line_of(doc, **it).is_some_and(|it| it.0 == row);
        doc.children(self.list).iter().find(has).copied()
    }

    /// Somebody is at this block, or reads further up: nothing changes there by itself.
    fn reads(&self, doc: &Document, row: RowId) -> bool {
        let near = |it| doc.hovered_within(it).is_some() || doc.focused_within(it).is_some();
        self.row_at(doc, row).is_some_and(near) || !self.eye.follows.get() || self.pressed.is_some()
    }

    /// The last row in the list that stands there in this picture as well, and where one sees it. What was said is the head of
    /// a part once something was done for it. A step that goes into the line that counts moves nothing over it: what still works
    /// under it comes up into its place (99).
    fn last_kept(&self, doc: &Document, nova: &Nova) -> Option<(RowId, f32)> {
        let now: HashSet<_> = nova.desk.row_ids(self.thing).map(|it| it.0.item).collect();
        let mut all = self.lines(doc);
        let stands = |it: &Row| now.contains(&it.0.item);
        // Who opened a line reads there: the first row that they see stays where it is.
        let top = doc.offset_in(self.scroll, doc.root()).y - 0.5;
        if self.reads_there()
            && let Some(it) = all.iter().find(|it| stands(it) && it.2 >= top)
        {
            return Some((it.0, it.2));
        }
        let steps = |it: &Row| is_work(doc, it.1) && !doc.has_class(it.1, "row-heads");
        if let Some(gone) = all.iter().position(|it| !stands(it)).filter(|gone| all[*gone..].iter().all(steps)) {
            all.truncate(gone);
        }
        all.into_iter().rev().find(stands).map(|it| (it.0, it.2))
    }

    /// This line is under the last words of the talk, and nothing stands under it.
    fn is_last(&self, doc: &Document, line: NodeId) -> bool {
        let row = doc.closest(line, ".told").and_then(|_| doc.closest(line, ".talk-row"));
        let down = |it| doc.offset_in(it, self.scroll).y;
        row.is_some_and(|row| down(self.end) - down(row) - doc.box_size(row).h < ONE)
    }

    /// The line that was pressed last, in the row that took the place of its own.
    fn finds_line(&mut self, doc: &Document) {
        let other = std::mem::take(&mut self.gave_place);
        let gone = |it: NodeId| other || !doc.is_attached(it);
        let (pressed, opened) = (self.pressed.map(|it| it.0), self.eye.opened.get());
        if !pressed.or(opened).is_some_and(gone) {
            return;
        }
        let Some(id) = self.line_row else { return };
        let all = || doc.children(self.list).iter().filter_map(|it| Some((*it, rows::line_of(doc, *it)?.0)));
        let Some((row, _)) = all().find(|it| it.1 == id).or_else(|| all().find(|it| it.1.item == id.item)) else {
            return;
        };
        let line = doc.query_all_in(row, "[aria-expanded]").ok().and_then(|it| it.first().copied()).unwrap_or(row);
        if let Some(it) = self.pressed.as_mut().filter(|it| gone(it.0)) {
            it.0 = line;
        }
        if opened.is_some_and(gone) {
            self.eye.opened.set(Some(line));
        }
    }

    /// Who opened a line at the end reads there, and nothing leads away from it. What comes after that has to be seen all the same:
    /// once it has room together with that line the talk goes on with its end, as it did before.
    fn reads_there(&self) -> bool {
        self.eye.opened.get().is_some() && !self.along
    }

    /// Whether it goes on with what came after a line was opened. Nothing moves while words are marked or a hand is at the wheel.
    fn goes_along(&self, doc: &mut Document, nova: &Nova, end: f32) -> bool {
        let Some(line) = self.eye.opened.get().filter(|it| doc.is_attached(*it)) else { return self.along };
        if !self.along && (!self.news || self.pressed.is_some() || self.keeps.is_some()) {
            return false;
        }
        let at = doc.rect(self.scroll).raw();
        let marked = |it: &stencil_ui::gfx::Rect| it.x < at.x + at.w && at.x < it.x + it.w;
        if stencil_ui::input::selection_rects(doc).iter().any(marked) {
            return false;
        }
        // How high it is what it opened is known only then.
        let rests = [(self.at_once + SOON) * 1_000.0, self.eye.turned.get().map_or(0.0, |it| it + HAND)];
        let rests = rests.into_iter().fold(0.0, f64::max);
        if !self.along && doc.now < rests {
            doc.wake_at(rests);
            return false;
        }
        // Where the talk ends is not known before the list has heard how high the newest row is, and that is a picture later.
        if !self.along && !self.knows_rows(doc) {
            doc.wake_at(doc.now);
            return false;
        }
        // Nothing has to move for it, or that line is in sight too once the talk has gone to its end.
        let stands = end - doc.node(self.scroll).scroll.y < 0.5;
        self.along || stands || doc.offset_in(line, self.scroll).y - end >= TOP * nova.larger()
    }

    fn knows_rows(&self, doc: &Document) -> bool {
        let rows = doc.mounted_items(self.list).map(|it| doc.item_extent(self.list, it));
        rows.filter_map(|it| Some(doc.box_size(it.element?).h - it.px)).all(|it| it.abs() < 0.5)
    }

    /// The line that was pressed last is open.
    fn reads_line(&self, doc: &Document) -> bool {
        let row = self.line_row.and_then(|id| {
            doc.children(self.list).iter().copied().find(|it| rows::line_of(doc, *it).is_some_and(|it| it.0 == id))
        });
        let open = |it: &NodeId| doc.attr(*it, "aria-expanded").and_then(|it| it.text()).is_some_and(|it| it == "true");
        row.and_then(|it| doc.query_all_in(it, "[aria-expanded]").ok()).is_some_and(|all| all.iter().any(open))
    }

    /// How high the last line of what it does stands there, and nothing when words or a card are behind it.
    fn newest(&self, doc: &Document) -> f32 {
        self.lines(doc).last().filter(|it| is_work(doc, it.1)).map_or(0.0, |it| it.3)
    }

    /// Something folded, and this is the end that it leaves: all goes there at once, and `unfolds` shows it as one movement. The
    /// last row that stood there never comes down for it. In a talk that is shorter than its page it does not go up either: there
    /// is room over the first row then, and what comes next takes that.
    fn stays(&mut self, doc: &mut Document, end: f32, part: f32, shuts: bool) {
        let y = doc.node(self.scroll).scroll.y;
        // Who opened something reads there, and nothing leads away from it.
        let reads = shuts || self.reads_there() || self.pressed.is_some();
        let mut to = if reads { y.min(end) } else { end }.max(0.0);
        let mut over = self.over_it;
        // Who was led to something further up in this same picture stays there.
        if let Some((id, was)) = self.keeps.take()
            && self.eye.follows.get()
        {
            // What was said can stand there as itself and as the head of what was done for it.
            let rows = self.lines(doc);
            let row = rows.iter().find(|it| it.0 == id).or_else(|| rows.iter().find(|it| it.0.item == id.item));
            let down = row.map_or(0.0, |it| it.2 + y - to - was);
            // Held where next to nothing of it is left it would be an empty page: one is at its end then.
            let ends = doc.offset_in(self.end, self.scroll).y - SHOWS * part;
            let down = if to + down > ends { 0.0 } else { down };
            if down > 0.5 {
                to += down;
                // What is left can be shorter than its page, and then more than that is free under it.
                let under = doc.max_scroll(self.scroll).y - end;
                let short = if self.whole {
                    0.0
                } else {
                    -(doc.offset_in(self.end, self.scroll).y + doc.box_size(self.end).h - doc.rect(self.scroll).raw().h)
                };
                self.air += (down + short.max(0.0)) / part;
                doc.style(if self.glass { self.at } else { self.end }).var("--air", &format!("{}px", self.air));
                doc.rect(self.scroll);
                let over = doc.max_scroll(self.scroll).y - under - to;
                if over > 0.5 && short > 0.0 || over < -0.5 {
                    self.air -= over / part;
                    doc.style(if self.glass { self.at } else { self.end }).var("--air", &format!("{}px", self.air));
                }
            } else if reads && down < -0.5 {
                to = (to + down).max(0.0);
            } else if to < 0.5 && down < -0.5 {
                over -= down;
            }
        } else if over > 0.0 && self.eye.follows.get() && !reads {
            over = (over - to).max(0.0);
            to = (y - (self.over_it - over)).max(0.0);
        } else {
            return;
        }
        if (over - self.over_it).abs() > 0.01 {
            self.over_it = over;
            doc.style(self.list).var("--over", &format!("{}px", over / part));
        }
        doc.rect(self.scroll);
        self.stood = to;
        self.eye.y.set(to);
        doc.set_scroll(self.scroll, 0.0, to);
    }

    /// Whether lines of what it did are gone that stood there in the last picture.
    fn folded(&self, doc: &Document, nova: &Nova) -> bool {
        let now: HashSet<_> = nova.desk.row_ids(self.thing).map(|it| it.0).collect();
        let gone = |it: &NodeId| rows::line_of(doc, *it).is_some_and(|it| !now.contains(&it.0));
        doc.children(self.list).iter().any(|it| is_work(doc, *it) && gone(it))
    }

    /// Where somebody is in what it did: the first line of it that is under the pointer or the keys, or has something chosen in it.
    /// A button that was pressed with the pointer keeps the keys, and nobody is there for that.
    fn at_hand(&self, doc: &Document) -> Hand {
        if !self.eye.follows.get() {
            return Hand::Above;
        }
        let chosen = stencil_ui::input::selection_rects(doc);
        let keys = doc.has_class(doc.root(), "by-key");
        let from = doc.offset_in(self.list, doc.root()).y - doc.node(self.scroll).scroll.y;
        let has = |it: NodeId| {
            let y = from + doc.offset_in(it, self.list).y;
            chosen.iter().any(|one| one.y < y + doc.box_size(it).h && y < one.y + one.h)
        };
        let late = |it: Option<f64>| it.is_some_and(|it| doc.now - it < HAND);
        let moved = |it: NodeId| {
            self.eye
                .moved
                .get()
                .is_some_and(|(at, row)| late(Some(at)) && rows::line_of(doc, it).is_some_and(|it| it.0 == row))
        };
        let (turned, typed) = (late(self.eye.turned.get()), late(self.eye.typed.get()));
        let near = |it: NodeId| {
            doc.hovered_within(it).is_some() && (turned || moved(it))
                || keys && typed && doc.focused_within(it).is_some()
                || !chosen.is_empty() && has(it)
        };
        let at = doc.children(self.list).iter().copied().filter(|it| is_work(doc, *it) && near(*it));
        let first = at.min_by(|a, b| doc.offset_in(*a, self.list).y.total_cmp(&doc.offset_in(*b, self.list).y));
        first.and_then(|it| rows::line_of(doc, it)).map_or(Hand::Away, |it| Hand::At(it.0))
    }

    /// One that is done gives its line to one at work, when one saw that it is done. Several do it together.
    fn gives(&mut self, doc: &mut Document, nova: &Nova) {
        let Some((row, all)) = nova.desk.next_to_leave(self.thing) else { return self.done.clear() };
        self.done.retain(|it| all.iter().any(|one| one.who == it.0));
        for it in all {
            let since = if it.at_once { f64::NEG_INFINITY } else { nova.clock };
            match self.done.iter_mut().find(|one| one.0 == it.who) {
                Some(one) => one.1 = one.1.min(since),
                None => self.done.push((it.who, since)),
            }
        }
        if self.reads(doc, row) {
            return;
        }
        let now = nova.clock;
        let ready: Vec<_> = self.done.iter().filter(|it| it.1 + STAYS <= now).map(|it| it.0).collect();
        let first = self.done.iter().map(|it| it.1 + STAYS).fold(f64::INFINITY, f64::min);
        let left = first.max(self.gave + GIVES) - now;
        if left > 0.0 {
            doc.wake_at(doc.now + left * 1_000.0);
        } else {
            let thing = self.thing;
            self.gave = now;
            soon(doc, move |n| n.act(|d| d.leave_lines(thing, row, &ready)));
        }
    }

    /// All who helped are done: their lines go into the head when neither the pointer nor the keyboard is there and one reads
    /// the end. Whether that goes on in sight now, so that what stands under it comes up and nothing over it moves.
    fn closes(&mut self, doc: &mut Document, nova: &Nova, top: f32) -> bool {
        if let Some(row) = nova.desk.next_to_fold(self.thing) {
            if self.reads(doc, row) {
                self.rests = None;
            } else {
                let since = self.rests.filter(|it| it.0 == row).map_or(nova.clock, |it| it.1);
                self.rests = Some((row, since));
                let left = since + HOLDS - nova.clock;
                if left > 0.0 {
                    doc.wake_at(doc.now + left * 1_000.0);
                } else {
                    let thing = self.thing;
                    let head = self.row_at(doc, row).is_some_and(|it| doc.rect(it).raw().y >= top);
                    (self.rests, self.closes) = (None, Some((nova.clock, head)));
                    soon(doc, move |n| n.act(|d| d.fold_block(thing, row)));
                }
            }
        }
        // A picture or two go by before it begins.
        self.closes = self.closes.filter(|it| nova.clock - it.0 < 2.0 * UNROLLED);
        self.closes.is_some_and(|it| it.1)
    }

    /// Work that is over goes into its line: what stands under it comes up in one movement. Whether any did.
    fn folds(&mut self, doc: &mut Document, nova: &Nova, falls: bool) -> bool {
        let now = self.under(doc);
        let was = std::mem::replace(&mut self.under, now.iter().map(|it| (it.1, it.2, it.3)).collect());
        let pressed = self.pressed.is_some() || nova.clock - self.at_once.max(nova.pressed) < SOON;
        if falls {
            return false;
        }
        // The first steps get a head right over them. What is over it goes up for that, and they stay where they are. A talk
        // that does not fill its page has nowhere to go up to: there they go down for it, and what is over it stays.
        // What it does now has kept the room of its line from the first step on.
        if let [head, first, ..] = &now[..]
            && doc.has_class(head.0, "row-rest")
            && !self.all.contains(&head.1)
            && self.all.contains(&first.1)
            && self.eye.follows.get()
            && !pressed
            && !crate::pace::at_once(doc)
        {
            let (room, y) = (first.2 - head.2, doc.node(self.scroll).scroll.y);
            let up = if y < 1.0 { doc.max_scroll(self.scroll).y.min(room) } else { room };
            for node in doc.children(self.list).to_vec() {
                if node == head.0 {
                    continue;
                }
                if doc.offset_in(node, self.list).y < head.2 {
                    crate::glide::rises(doc, node, up / nova.larger());
                } else {
                    // The step that was there alone stood at the edge of the words.
                    let aside = if node == first.0 { INSIDE * nova.larger() } else { 0.0 };
                    crate::glide::goes(doc, node, Vec2::new(-aside, up - room), crate::glide::SLIDES);
                }
            }
            crate::glide::shows(doc, head.0);
            doc.set_scroll(self.scroll, 0.0, y + up);
            self.eye.y.set(y + up);
            // A thought may have gone in the same picture. Then the talk is too short for that until it gets air.
            self.stood = y + up;
            return true;
        }
        // The newest steps had the room of that line in theirs, and now it stands there.
        let same = |now: &(NodeId, RowId, f32, f32), it: &(RowId, f32, f32)| {
            now.1 == it.0 || now.1.item == it.0.item && it.0.part == nova_desk::Part::Live
        };
        let Some(line) = was.first().filter(|it| now.first().is_some_and(|now| same(now, it)) && !pressed) else {
            return false;
        };
        let gone: f32 = was.iter().filter(|it| now.iter().all(|now| now.1 != it.0)).map(|it| it.2).sum();
        let gone = if now[0].1 == line.0 { gone } else { gone - now[0].3 };
        if gone < 1.0 || crate::pace::at_once(doc) {
            return gone >= 1.0;
        }
        let known = |id: RowId, y: f32| Some((was.iter().find(|it| it.0 == id)?.1 - line.1) - (y - now[0].2));
        let mut goes = if now[1..].iter().any(|it| known(it.1, it.2).is_some()) { 0.0 } else { gone };
        for (node, id, y, _) in &now[1..] {
            // One that is new comes along with the one before it.
            goes = known(*id, *y).unwrap_or(goes);
            let from = goes;
            // One that is still on its way goes on from where it is.
            let on_way = doc.rect(*node).raw().y - doc.rect(self.list).raw().y - y;
            let from = from + on_way;
            if from > 1.0 {
                crate::glide::rises(doc, *node, from / nova.larger());
            }
        }
        true
    }
}

impl Area for Talk {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        #[cfg(test)]
        crate::panes::tests::drew(thing);
        let led = self.leads.clone();
        let mine = |show: &Show| match show {
            Show::Rows { thing: it, .. }
            | Show::At { thing: it, .. }
            | Show::On { thing: it, .. }
            | Show::Chat(it)
            | Show::Box(it)
            | Show::Plan(it) => *it == thing,
            Show::Control | Show::Tabs | Show::Models | Show::Computers => true,
            // Only a new one offers what is in the list.
            Show::List => nova.desk.rows(thing) == 0 || led != compose::leads(nova, thing),
            // One that it helps is settled, or is back: that is said here too.
            Show::Thing(it) => *it == thing || nova.desk.works_for(thing, *it),
            _ => false,
        };
        // A file in its box is called as its tab, and that may just have got another name.
        let given = &nova.desk.paper(thing).files;
        let named = !given.is_empty()
            && news.any(|show| {
                let Show::Thing(it) = show else { return false };
                nova.desk.thing(*it).is_some_and(|it| {
                    it.kind.file().is_some_and(|it| given.contains(&it))
                        || it.before.iter().any(|it| given.contains(it))
                })
            });
        let lent = news.own::<crate::windows::Lending>() || news.own::<crate::pages::Web>();
        let own = news.own::<Looks>()
            || news.own::<sees::Sees>()
            || news.own::<voice::Voice>()
            || crate::fresh::changed(news)
            || lent
            || named
            || crate::first::changed(news)
            || crate::control::cards::changed(nova, news)
            || crate::control::changed(news)
            || crate::reach::changed(news)
            || crate::float::changed(news)
            || crate::over::rights::changed(news)
            || crate::plugs::changed(news)
            || crew::changed(news)
            || crate::plans::changed(news)
            || crate::files::changed(news);
        if news.any(|show| matches!(show, Show::Says(it) if *it == thing)) {
            for node in doc.children(self.list).to_vec() {
                let Some((id, _)) = rows::line_of(doc, node).filter(|it| it.0.part == nova_desk::Part::Live) else {
                    continue;
                };
                let at = nova.desk.row_ids(thing).position(|it| it.0 == id);
                if let Some(Is::Live { it, .. }) = at.and_then(|at| nova.desk.row(thing, at)).map(|it| it.is) {
                    opened::says_more(doc, node, it);
                }
            }
        }
        // A step that runs says more, and its row is the same one.
        let more = |show: &Show| matches!(show, Show::Says(it) | Show::Thinks(it) if *it == thing);
        self.news |= self.reads_there() && news.any(more);
        if !news.any(mine) && !own {
            return;
        }
        #[cfg(test)]
        crate::panes::tests::WORKED.set(crate::panes::tests::WORKED.get() + 1);
        self.leads = compose::leads(nova, thing);
        self.eye.older.set(nova.desk.around(thing).older);
        let count = nova.desk.rows(thing);
        let did = if news.own::<Looks>() { nova.see::<Looks>().0.filter(|it| it.thing == thing) } else { None };
        let sent = did.is_some_and(|it| it.sent);
        // From further up the end is far, and one is there at once.
        let line = did.and_then(|it| it.line).filter(|_| !sent || self.eye.follows.get());
        if let Some(mut line) = line {
            if did.is_some_and(|it| it.leaves && !it.sent) {
                // Pressed at the foot of a card that is longer than its page: the line that is left of it comes into sight.
                let over = (doc.rect(self.scroll).raw().y + TOP * nova.larger() - line.1).max(0.0);
                line.1 += over;
                self.stood -= over;
            }
            let high = doc.rect(line.0).raw().h;
            (self.pressed, self.at_once, self.softly) = (Some((line.0, line.1, high)), nova.clock, nova.clock + SOON);
            self.at_end = self.is_last(doc, line.0);
            self.line_row = doc.closest(line.0, ".talk-row").and_then(|it| rows::line_of(doc, it)).map(|it| it.0);
            let step = nova.desk.gave_place(thing).filter(|it| self.line_row == Some(it.0));
            self.gave_place = step.is_some();
            if self.gave_place {
                opened::takes_turn(doc);
            }
            self.line_row = step.map(|it| it.1).or(self.line_row);
            self.by_line = self.line_row.filter(|_| !did.is_some_and(|it| it.leaves));
            // A key opens without movement, but a card is answered by key as by hand.
            let still =
                crate::pace::at_once(doc) || doc.has_class(doc.root(), "by-key") && !did.is_some_and(|it| it.leaves);
            self.lines = if still { vec![] } else { self.lines(doc) };
            self.after = (self.lines.last().map_or(0.0, |it| it.2 + it.3), vec![]);
            // Where one sees them, also on their way: a row that changes gets another node.
            for (id, node, y, _) in &mut self.lines {
                *y = doc.rect(*node).raw().y;
                crate::glide::forgets(doc, *node);
                // The step comes from where its line stood, and not the line that another one leaves there.
                *id = step.filter(|it| it.0 == *id).map_or(*id, |it| it.1);
            }
        }
        let from = |line: Option<RowId>| {
            let mut all: Vec<_> = nova.desk.row_ids(thing).rev().take_while(|it| Some(it.0) != line).collect();
            all.extend(nova.desk.row_ids(thing).rev().nth(all.len()));
            all
        };
        if let Some(did) = did {
            self.eye.opened.set(line.map(|it| it.0));
            (self.had, self.news, self.along) = (line.map_or(vec![], |_| from(self.line_row)), false, false);
            self.leaves = if did.leaves { nova.clock + SOON } else { 0.0 };
        }
        if sent {
            self.eye.follows.set(true);
            self.was_shut = None;
            self.eye.opened.set(None);
        }
        if !self.news && self.reads_there() {
            self.news = from(self.line_row) != self.had;
        }
        // The turn before goes into its line with the message that comes, in one movement.
        let had = |it: &RowId| it.part == nova_desk::Part::Live && nova.desk.row_ids(thing).all(|row| row.0 != *it);
        // Of a card that was answered the lines stand there already, as one saw them.
        if sent && line.is_none() && !crate::pace::at_once(doc) && self.all.iter().any(had) {
            self.lines = self.lines(doc);
        }
        // A step that is over goes into the line over it, and what stands under it comes up by its line.
        // Of a turn that is put away no line is left that took it.
        let took = |two: &[RowId]| !had(&two[0]) && had(&two[1]) && two[0].part == nova_desk::Part::Live;
        // A part that is over folds into its line, and lines that are done into the one over them. What stands under those comes up
        // by no more than what is new, and else what is over them comes down: nobody loses what they read.
        let folds = nova.desk.went_in(thing);
        let other = std::mem::replace(&mut self.folds, folds) != folds;
        self.falls = other && did.is_none() && self.pressed.is_none() && self.folded(doc, nova);
        // Also when all of a turn went into its line, and not for a message that takes its own place.
        let over = nova.desk.steps_from(thing) != self.steps && did.is_none() && self.pressed.is_none();
        self.keeps = if (self.falls || over) && self.eye.follows.get() { self.last_kept(doc, nova) } else { None };
        self.whole = over;
        if self.falls {
            opened::takes_turn(doc);
        }
        if self.falls && self.lines.is_empty() && !crate::pace::at_once(doc) {
            self.lines = self.lines(doc);
            for (_, node, y, _) in &mut self.lines {
                *y = doc.rect(*node).raw().y;
                crate::glide::forgets(doc, *node);
            }
        }
        if !self.falls && !sent && did.is_none() && self.pressed.is_none() && self.all.windows(2).any(took) {
            self.joins = self.lines(doc);
            opened::joins(doc);
        }
        let opens = std::mem::replace(&mut self.rows, count) == 0;
        if opens {
            (self.over_it, self.was_shut) = (0.0, None);
            doc.style(self.list).var("--over", "0px");
            self.hand = None;
        }
        if opens || sent && line.is_none() {
            self.at_once = f64::INFINITY;
        }
        // Nova speaks now, or rests: what it did goes where it stood, also when new rows push its place down.
        if nova.desk.nova() == Some(thing)
            && rows::now(nova, thing).is_none()
            && let Ok([goes, ..]) = doc.query_all_in(self.end, ".typing-row:not(.bye)").as_deref()
        {
            let (list, now) = (doc.rect(self.list).raw(), doc.rect(*goes).raw());
            doc.set_state(*goes, Stood { at: [now.x - list.x, now.y - list.y], by: [0.0; 2] });
        }
        let fresh = count == 0 && nova.desk.thing(thing).is_none();
        // The page under the box goes with the first message, and how far down one was.
        if doc.has_class(self.at, "fresh") && !fresh {
            doc.set_scroll(self.dock, 0.0, 0.0);
        }
        doc.toggle_class(self.at, "fresh", fresh);
        doc.toggle_class(self.at, "messenger", nova.desk.nova() == Some(thing));
        let last = count
            .checked_sub(1)
            .and_then(|i| nova.desk.row(thing, i))
            .filter(|row| matches!(row.is, Is::Words { live: true, .. }));
        let writing = last.as_ref().map(|row| row.id);
        let grew = std::mem::replace(&mut self.writing, writing) == writing
            && writing.is_some()
            && !own
            && !news.any(|show| {
                mine(show)
                    && !matches!(show, Show::Rows { splice, .. }
                if splice.new == 1 && splice.gone == 1 && splice.at + 1 == count)
            });
        let keys = BuildHasherDefault::<DefaultHasher>::default();
        // A word in the same last answer changes just its stamp. The keys of all earlier rows stand.
        if let Some(last) = last.filter(|_| grew) {
            self.was_shut = None;
            if !self.eye.follows.get() {
                doc.rect(self.scroll);
            }
            doc.restamp_item(self.list, keys.hash_one(last.id), u64::from(last.version), || {
                guess(nova, &rows::Around::of(nova, thing), count - 1)
            });
        } else if news.any(|show| matches!(show, Show::Rows { thing: it, .. } | Show::Chat(it) if *it == thing)) {
            self.changed = nova.clock;
            // While a line that was shut gets lower, rows come and go for that alone. What somebody says or does under it is new at
            // once: nothing else may come after it, and who reads the end would not see it.
            let new = || {
                let last = nova.desk.row_ids(thing).next_back();
                last.is_some_and(|(it, _)| self.all.iter().all(|was| was.item != it.item))
            };
            if self.keeps_up.is_some() && new() {
                self.keeps_up = None;
                // Who opened a line there reads that.
                self.eye.follows.set(!self.reads_line(doc));
            }
            if did.is_none() && (nova.clock >= self.shuts || new()) {
                self.was_shut = None;
            }
            // A waiting message becoming a chat row already moves the list. Match it before
            // the pending buttons disappear, so ordinary streaming cannot cancel a removal.
            if let Some(list) = self.waits.filter(|it| doc.is_attached(*it))
                && news.any(|show| {
                    let Show::Rows { thing: it, splice } = show else { return false };
                    *it == thing
                        && nova
                            .desk
                            .row_ids(thing)
                            .skip(splice.at)
                            .take(splice.new)
                            .any(|(id, _)| doc.get_element_by_id(&waits::line_id(id.item)).is_some())
                })
            {
                doc.take_state::<waits::Stood>(list);
            }
            let all = nova.desk.row_ids(thing).map(|(id, version)| {
                #[cfg(test)]
                tests::SYNCED.set(tests::SYNCED.get() + 1);
                (keys.hash_one(id), u64::from(version))
            });
            let first = nova.desk.row_ids(thing).next().map(|(id, _)| id);
            let older = self
                .first
                .is_some_and(|was| first != Some(was) && nova.desk.row_ids(thing).skip(1).any(|(id, _)| id == was));
            self.first = first;
            // The kit takes down what one reads with the next layout, and at the very top nothing. Older rows that come before
            // that push it away.
            if !self.eye.follows.get() {
                if older && doc.node(self.scroll).scroll.y < 1.0 {
                    doc.set_scroll(self.scroll, 0.0, 1.0);
                }
                doc.rect(self.scroll);
            }
            let around = rows::Around::of(nova, thing);
            doc.sync_items(self.list, ItemSelection::Stored, once(all), |i, _| guess(nova, &around, i));
            // Which rows are in sight it knows by their numbers from before, until it has looked again.
            if older {
                doc.rect(self.scroll);
            }
        }
        // That it works, stops or has a plan above the box changes rows that say nothing new themselves.
        self.bind(doc, nova);
        rows::end(doc, self.end, nova, thing);
        // In its tab again, at another side or in a window that is wide enough again it is drawn anew, and one reads on there.
        let again = opens.then(|| self.stood_at(nova)).flatten().map(|it| Show::On { thing, row: it.0 });
        for show in again.iter().chain(news.all()) {
            if let Show::At { thing: it, row } | Show::On { thing: it, row } = show
                && *it == thing
            {
                let looked_for = matches!(show, Show::At { .. });
                let stood = self.stood_at(nova).filter(|_| !looked_for);
                let row = &stood.map_or(*row, |it| it.0);
                self.back_to = stood.map(|it| it.1);
                self.back_there = false;
                self.eye.back.set(self.back_to.is_some());
                self.began = Some(*row).filter(|_| !looked_for);
                self.eye.follows.set(false);
                // The desk knows it, for it led there. So it hears when this is at the end again.
                self.eye.told.set(Some(false));
                let place = if looked_for { ScrollBlock::Center } else { ScrollBlock::Start };
                let from = doc.node(self.scroll).scroll.y;
                doc.reveal_item(self.list, *row, place);
                // One that opens there is there.
                if looked_for && !nova.unseen && !nova.returns && self.at_once.is_finite() {
                    let below = doc.node(self.scroll).scroll.y - doc.item_top(self.list, *row);
                    by_page::comes(doc, self.scroll, from);
                    let row = nova.desk.row_ids(thing).nth(*row);
                    self.eye.heads.set(row.map(|it| by_page::Heads::Row(it.0, below)));
                }
                self.lights = nova.desk.row_ids(thing).nth(*row).filter(|_| looked_for).map(|it| it.0);
            }
        }
        if grew {
            return;
        }
        #[cfg(test)]
        DRAWS.set(DRAWS.get() + 1);
        if self.asked.turn(nova, thing) {
            // Where the talk ended over it, its words stay as they are, and what comes next takes the room that it left.
            (self.turned, self.leaves) = (true, self.leaves.max(nova.clock + SOON));
        }
        crate::reach::back(doc, self.back, nova, thing);
        trace::back(doc, self.came, nova, thing);
        let it = compose::draw(doc, self.dock, nova, thing, &self.asked);
        // Nova sees to its own memory, and nobody has to look. A new tab has none.
        if nova.desk.nova() != Some(thing) && nova.desk.thing(thing).is_some() {
            edge::draw(doc, it.edge, nova, thing);
        }
        (self.question, self.field, self.quiet) = (it.question, it.field, it.quiet);
        let first =
            |doc: &Document, what| doc.query_all_in(self.dock, what).ok().and_then(|it: Vec<_>| it.first().copied());
        (self.view, self.kept) = (first(doc, ".over-in"), first(doc, ".kept-place").is_some());
        self.waits = doc.query_all_in(self.end, ".waits-all").ok().and_then(|it| it.first().copied());
        let line = ".box-above > .talk-now:not(.only-signs), .box-above > .looks-now";
        self.over_box = [".over-lines", line, ".left-behind"].map(|it| first(doc, it));
        if sent {
            // The newest: one that went into the work stands before those that wait.
            self.sent_item = nova.desk.said_waiting(thing).iter().map(|it| it.item).max_by_key(|it| it.0);
        }
        if self.glass {
            let lines = ".question, .aside-line, .left-behind, .talk-now:not(.only-signs), .looks-now, .over-lines :is(.lacks, .also, .tab-line, .cannot)";
            let line = first(doc, lines).is_some();
            doc.toggle_class(self.at, "talk-ends", line);
        }
        self.helps.stale();
    }

    /// On its way to the end it goes on before all is laid out. From inside of that each picture would be laid out twice. `fit`
    /// counts it once more, and has the last word.
    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        self.ahead = None;
        let near = crate::plans::near::beat(doc, nova, self.thing);
        let (y, since) = (doc.node(self.scroll).scroll.y, (nova.clock - self.clock).min(0.1));
        let goes = self.way.take().filter(|_| y == self.stood && since > 0.0 && self.only_goes(doc, nova));
        let Some([end, high]) = goes else { return near };
        let mut speed = self.speed;
        let left = glide((end - y).min(high), &mut speed, since);
        let to = if left > 0.5 { end - left } else { end };
        self.ahead = Some([y, to]);
        self.eye.y.set(to);
        doc.set_scroll(self.scroll, 0.0, to);
        near
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        // Seen again it stands at its end at once.
        if nova.unseen || nova.returns {
            self.at_once = f64::INFINITY;
            if let Some(list) = self.waits.filter(|it| doc.is_attached(*it)) {
                doc.take_state::<waits::Stood>(list);
            }
        }
        if nova.undrawn {
            return;
        }
        if self.is_behind(nova) {
            return;
        }
        // One that opens without its beginning stands at the box with its end, until what comes over that fills the page.
        let lacked = doc.has_class(self.scroll, "has-older");
        let opens = lacked || self.at_once == f64::INFINITY;
        let short = opens && nova.desk.around(self.thing).older && doc.max_scroll(self.scroll).y < 1.0;
        if lacked && !short && self.at_once.is_finite() {
            self.at_once = nova.clock;
        }
        doc.toggle_class(self.scroll, "has-older", short);
        // One that opens is read from its end: else the rows at its beginning were built first, and never seen.
        if self.eye.follows.get() && doc.mounted_items(self.list).is_empty() {
            let end = doc.max_scroll(self.scroll).y;
            if end > 0.0 {
                self.eye.y.set(end);
                doc.set_scroll(self.scroll, 0.0, end);
                doc.rect(self.scroll);
            }
        }
        if doc.items_pending(self.list) {
            self.bind(doc, nova);
        }
        // How far down in a long row that is shows only when it is there.
        if let Some(place) = self.back_to {
            doc.rect(self.scroll);
            let row =
                nova.desk.row_ids(self.thing).position(|it| it.0 == place.row).filter(|_| !self.eye.follows.get());
            // The first picture still takes a row for as high as it was guessed, and one can have stood further down in it.
            let settled = |row| doc.mounted_items(self.list).contains(&row) && self.back_there;
            if row.is_none_or(settled) {
                self.back_to = None;
            }
            self.back_there = row.is_some_and(|row| doc.mounted_items(self.list).contains(&row));
            doc.wake_at(doc.now);
            if let Some(row) = row {
                // In a pane of another width its lines are longer or shorter, and the same line lies further up or down in it.
                let (top, part) = (doc.item_top(self.list, row), nova.larger());
                let ([wide, high], [w, h]) = (place.size, self.row_size(doc, row, part));
                // One that got higher in as much room has something more under that line.
                let other = (w - wide).abs() > 0.5 && place.down > 0.0 && high > 0.0 && h > 0.0;
                let edge = place.edge.filter(|_| other).zip(doc.item_element(self.list, row));
                let down = edge.and_then(|(edge, row)| edge.now(doc, row, part));
                let y = top + down.unwrap_or(place.down * if other { h / high } else { 1.0 } * part);
                self.eye.y.set(y.clamp(0.0, doc.max_scroll(self.scroll).y));
                doc.set_scroll(self.scroll, 0.0, self.eye.y.get());
                doc.rect(self.scroll);
                if doc.items_pending(self.list) {
                    self.bind(doc, nova);
                }
            }
        }
        self.eye.back.set(false);
        // What was marked from one end of a long talk to the other is copied whole.
        for i in doc.missing_item_texts(self.list) {
            let says =
                nova.desk.row(self.thing, i).map(|it| rows::says(nova, self.thing, &it)).filter(|it| !it.is_empty());
            match says {
                Some(says) => doc.set_item_text(self.list, i, says.into(), true),
                None => doc.exclude_item_from_copy(self.list, i),
            }
        }
        sees::asks(doc, nova, self.thing, self.scroll);
        crate::shown::pictures::come(doc, nova, self.thing, self.scroll);
        crate::files::stand(doc, nova, self.thing, self.scroll);
        crate::fresh::runs::fit_all(doc);
        if doc.has_class(self.at, "fresh") {
            crate::fresh::fit(doc, self.dock, nova, self.thing, &mut self.new);
        }
        self.helps.fit(doc, self.field, self.quiet, nova, self.thing);
        self.eye.first.set(self.first);
        by_page::holds(doc, self.scroll, &self.eye, |doc, id| {
            let row = id.map_or(Some(0), |id| nova.desk.row_ids(self.thing).position(|it| it.0 == id));
            row.map(|row| doc.item_top(self.list, row))
        });
        // It is lit when one is there, and not on the way.
        if doc.scroll_target(self.scroll).is_none()
            && let Some(id) = self.lights.take()
        {
            meant(doc, self.list, id);
        }
        let part = nova.larger();
        let since = nova.clock - std::mem::replace(&mut self.clock, nova.clock);
        // A question may lie over the last words. What Nova asks is a bubble and stands under them.
        let covers = if nova.desk.nova() == Some(self.thing) { 0.0 } else { 1.0 };
        let rect = doc.rect(self.scroll).raw();
        if std::mem::replace(&mut self.size, [rect.w, rect.h]) != [rect.w, rect.h] {
            self.at_once = f64::INFINITY;
            for node in [self.dock, self.end] {
                doc.style(node).var("--third", &format!("{}px", rect.h / part / 3.0));
            }
        }
        // The head of its pane comes over it and goes again, and what one reads further up stays where it is.
        let below = rect.y - self.pane.map_or(rect.y, |it| doc.rect(it).raw().y);
        let came = below - std::mem::replace(&mut self.below, below);
        let y = doc.node(self.scroll).scroll.y;
        if came != 0.0 && y >= 1.0 && !self.eye.follows.get() {
            self.eye.y.set((y + came).clamp(0.0, doc.max_scroll(self.scroll).y));
            doc.set_scroll(self.scroll, 0.0, self.eye.y.get());
        }
        for it in doc.query_all_in(self.question, ".over-card:not(.card-goes) .ask-card").unwrap_or_default() {
            doc.parent(it).into_iter().for_each(|it| crate::shown::card::fits(doc, it));
        }
        // Also while it goes: what is said stands still under it.
        let question = doc.rect(self.question).raw().h;
        // A card that waits there is as the box itself: the talk ends over it, and when it goes nothing of the talk comes down.
        let card = doc.query_all_in(self.question, ".over-card:not(.card-goes)").unwrap_or_default();
        let card = card.first().map_or(0.0, |it| doc.rect(*it).raw().h);
        // So is the line of what was put aside: it can stand there for long, and nothing that comes is read through it.
        let card = if self.asked.is_aside() { question } else { card };
        self.over_card(doc, if self.asked.is_loose() || self.asked.is_aside() { card } else { 0.0 }, question);
        let question = question - card;
        let [says, line, left] = self.over_box.map(|it| it.filter(|it| doc.is_attached(*it)));
        let alone =
            line.or(left).is_some() && question + card < 1.0 && says.is_none_or(|it| doc.rect(it).raw().h < 1.0);
        doc.toggle_class(self.at, "line-alone", alone);
        doc.toggle_class(self.at, "after-told", alone && rows::ends_told(nova, self.thing));
        // What is open over the line and what is kept lie over the last words too, and they can be scrolled clear of them.
        let [now, view] = self
            .view
            .filter(|it| doc.is_attached(*it))
            .map_or([0.0; 2], |it| self.opens_to(doc, it, rect.h / 2.0, part));
        let dock = (doc.rect(self.dock).raw().h - question - now) / part;
        if let Some(item) = self.sent_item.take()
            && self.eye.follows.get()
            && let Some(button) = doc.get_element_by_id(&waits::line_id(item))
            && let Some(line) = doc.closest(button, ".waits-line")
            && let Some(list) = self.waits
            && doc.focused_within(list).is_none()
        {
            if doc.has_class(line, "waits-queued") {
                self.sent_item = Some(item);
            } else {
                // Measure before the reorder animation. The engine can promote this message past a whole screen.
                let y = (doc.offset_in(line, self.scroll).y - 8.0).max(0.0);
                if y < doc.node(self.scroll).scroll.y {
                    self.eye.follows.set(false);
                    self.eye.y.set(y);
                    doc.set_scroll(self.scroll, 0.0, y);
                    let _ = doc.take_state::<waits::Stood>(list);
                }
            }
        }
        if let Some(it) = self.waits.filter(|it| doc.is_attached(*it)) {
            waits::moves(doc, it, self.scroll);
        }
        // The end of the talk lies on a whole pixel. A room of a part of one would move all of it by one, as words are high in parts.
        let room = (question + view + if self.kept { FLOATS * part } else { 0.0 }).round();
        // A long thought that is over gets lower, and nothing over it comes down for that.
        let thought = nova.clock - self.thought.0 < SOON && self.pressed.is_none();
        if let Some(it) = opened::fit(doc, self.list, part) {
            self.thought = (nova.clock, Some(it));
        }
        self.finds_line(doc);
        // All that a turn did went into one line, and nothing is left where it stood, whatever came in the same picture.
        let steps = nova.desk.steps_from(self.thing);
        let falls = std::mem::take(&mut self.falls);
        let put_away = std::mem::replace(&mut self.steps, steps) != steps || falls;
        let folds = self.folds(doc, nova, falls) | self.closes(doc, nova, rect.y)
            || thought
            || nova.clock < self.leaves
            // Who opened a line reads there. New words can turn out lower than they were taken for, and nothing comes down for that.
            || self.reads_there()
            || self.pressed.is_none() && (opened::goes_on(doc) || nova.clock < self.shuts);
        self.gives(doc, nova);
        self.names(doc);
        compose::fits(doc, nova, self.thing);
        self.rolls(doc, nova);
        // A new question may cover an answer, but must leave pending messages within reach.
        let clear =
            self.waits.is_some() || self.eye.clear_box.get() || question > 0.0 && nova.clock - self.at_once < SOON;
        let covers = if clear { 0.0 } else { covers };
        let under = covers * self.eye.room.get();
        // Its end lies on whole pixels, and on the way there it can stand on a part of one. Held at that part, its end would be
        // over it and under it in turns, and every line tremble. It goes up to the next whole one.
        // A thought that was longer than its page shows how it begins, or its page would be empty.
        let begins = self.thought.1.filter(|it| thought && doc.is_attached(*it));
        let begins = begins.map_or(f32::INFINITY, |it| (doc.offset_in(it, self.scroll).y - TOP * part).max(0.0));
        // Who reads further up keeps their row, whatever gets shorter under it by itself.
        let above = self.apart && !self.eye.follows.get() && self.back_to.is_none() && nova.clock >= self.shuts;
        let begins = if above { self.eye.y.get() } else { begins };
        let held = (self.stood.min(begins) + under - 0.01).ceil();
        let lost = held - self.depth(doc);
        // Held where next to nothing of it is left it would be an empty page.
        let stays = !put_away && doc.offset_in(self.end, self.scroll).y - (held - under) >= SHOWS * part;
        let holds = (self.eye.follows.get() || nova.clock < self.shuts) && folds;
        self.keeps_up = self.keeps_up.filter(|at| above && self.eye.turned.get().is_none_or(|it| it <= *at));
        if (holds || above) && self.at_once != f64::INFINITY && lost > 0.5 && stays {
            if above {
                self.keeps_up = Some(doc.now);
                self.eye.shuts.set(true);
            }
            // What it did went into its line, what it thought made room for words, or a card was answered. All over it stays
            // where it is, and what comes next takes that room.
            self.stood = held - under;
            self.air += lost / part;
            doc.style(if self.glass { self.at } else { self.end }).var("--air", &format!("{}px", self.air));
            doc.rect(self.scroll);
            self.eye.y.set(self.stood);
            doc.set_scroll(self.scroll, 0.0, self.stood);
        }
        // What it does now has one place, as high as a thought of two lines. A step of one line leaves the rest of it free, and what
        // comes there next moves nothing. Who works is asked last: to the desk it is a whole row of the list, for each picture.
        let works = || {
            #[cfg(test)]
            ASKS.set(ASKS.get() + 1);
            nova.desk.at_work(self.thing).is_some()
        };
        let newest = if doc.max_scroll(self.scroll).y > 0.5 { self.newest(doc) } else { 0.0 };
        let free = if newest > 0.0 && works() { (PLACE * nova.larger() - newest / part).max(0.0) } else { 0.0 };
        let least = dock + free;
        let mut high = least;
        if high < self.air && self.at_once != f64::INFINITY {
            // What is read never comes down by itself: what is new goes up into the air that the box left.
            // The end is a whole number, and by less than one pixel this would come to no end.
            // On its way there it stands on a part of one, and by that part it came down: here, too, it goes to the next whole one.
            let y = (doc.node(self.scroll).scroll.y - 0.01).ceil();
            let new = doc.max_scroll(self.scroll).y - covers * self.eye.room.get() - y;
            // The end lies on whole dots. What is less than one is nothing new, and taken away it would shake the talk.
            let new = if new < 1.0 { 0.0 } else { new };
            high = high.max(self.air - new / part);
        }
        if (high - self.air).abs() > 0.01 || (room - self.eye.room.get()).abs() > 0.5 {
            self.air = high;
            self.eye.room.set(room);
            // Said to the whole talk, all rows would be gone through for it.
            let to = if self.glass { vec![self.at] } else { vec![self.end, self.to_end] };
            for it in to {
                doc.style(it)
                    .var("--air", &format!("{high}px"))
                    .var("--room", &format!("{}px", room / part))
                    .var("--asks", &format!("{}px", (question + view) / part));
            }
            // Else its end is still that of the picture before, and the way there too long.
            doc.rect(self.scroll);
        }
        // Who is led to a row at the end, or in a talk that is seen whole, is at the end, though nothing moved for it.
        let stays = doc.scroll_target(self.scroll).is_none() && !doc.items_pending(self.list);
        self.eye.shuts.set(nova.clock < self.shuts || self.keeps_up.is_some());
        let left = doc.max_scroll(self.scroll).y - self.eye.room.get() - doc.node(self.scroll).scroll.y;
        // The free room is taken, and the end is out of sight again.
        self.keeps_up = self.keeps_up.filter(|_| left < 2.0);
        if !self.eye.follows.get() && self.back_to.is_none() && self.keeps_up.is_none() && stays && left < 2.0 {
            // While something folds or is shut the talk can get shorter than its page by itself. Who reads further up is no reader of its end for
            // that, or all would come down to where that was.
            let turned = self.eye.turned.get().is_some_and(|it| doc.now - it < SOON * 1_000.0);
            let went = turned || nova.clock - self.at_once < SOON;
            let waits = self.shuts.max(self.changed + SOON) - nova.clock;
            if went && nova.clock >= self.shuts || waits <= 0.0 {
                self.eye.follows.set(true);
            } else {
                doc.wake_at(doc.now + waits * 1_000.0);
            }
        }
        self.apart = !self.eye.follows.get() && (self.apart || left >= 2.0);
        // A press on "To the end" goes there without an event, and the desk would lead one back to where one read before.
        let (thing, follows) = (self.thing, self.eye.follows.get());
        if self.eye.told.replace(Some(follows)) != Some(follows) {
            soon(doc, move |n| n.act(|d| d.reads_above(thing, !follows)));
        }
        let end = doc.max_scroll(self.scroll).y - covers * room;
        let open = |doc: &Document, line| {
            // Of a row with several buttons the row itself is held.
            doc.has_class(line, "stands-open")
                || doc.attr(line, "aria-expanded").and_then(|it| it.text()).is_some_and(|it| it == "true")
        };
        self.pressed = self.pressed.filter(|it| doc.is_attached(it.0) && nova.clock - self.at_once < UNROLLED);
        if let Some((line, stood, high)) = self.pressed {
            let row = doc.closest(line, ".talk-row");
            // Where it ends, also while its row is on its way there.
            let mut now = doc.rect(line).raw();
            now.y -= row.map_or(0.0, |it| crate::glide::off(doc, it).y);
            // What it opens comes under it, however high that is, also when it is a part of what is held here. It goes up only when
            // not one line of that would be in sight, and then until there are three.
            // What proves work stands at the very end, where nobody would see it open: that comes up as a whole. So does a card,
            // which one answers: where there is no room for all of it, from its head on.
            let card = doc.has_class(line, "ask-card").then(|| now.h - high + CLEAR * part);
            let shows = proof::opened(doc, line).or(card).map(|it| it.max(SHOWS * part));
            let ends = rect.y + rect.h - dock * part - room - now.h.min(high);
            let hides = open(doc, line) && ends - stood < shows.unwrap_or(ONE * part);
            let least = (ends - shows.unwrap_or(SHOWS * part)).max(rect.y + TOP * part);
            let y = doc.node(self.scroll).scroll.y + now.y;
            // Under what Nova said last that line is the end of the talk. All that it opens comes up over the box, and where that is
            // more than half of the page the line stands in the middle: what was said is over it, what was done under it.
            let middle = rect.y + (rect.h - dock * part - room) / 2.0;
            let stands = if self.at_end && shows.is_none() && open(doc, line) {
                stood.min((y - end).max(middle))
            } else if hides {
                stood.min(least)
            } else {
                stood
            };
            let y = y - stands;
            let lacks = y - doc.max_scroll(self.scroll).y;
            if !open(doc, line) {
                self.shuts = nova.clock + SOON;
                self.eye.shuts.set(true);
                self.was_shut = Some(doc.now);
                if lacks > 0.5 {
                    self.air += lacks / part;
                    doc.style(if self.glass { self.at } else { self.end }).var("--air", &format!("{}px", self.air));
                    doc.rect(self.scroll);
                }
            }
            self.eye.y.set(y.clamp(0.0, doc.max_scroll(self.scroll).y));
            doc.set_scroll(self.scroll, 0.0, self.eye.y.get());
            if let Some((id, row)) = self.by_line.take().zip(row)
                && let Some(it) = self.lines.iter_mut().find(|it| it.0 == id)
            {
                it.2 = stood - (doc.rect(line).raw().y - doc.rect(row).raw().y);
            }
            // How high it is what it opened is known to the list in the next picture, and so is what changed over it: a step that
            // one opened stays there as a row of its own when its line is shut.
            if y > self.eye.y.get() + 0.5 || row.is_some_and(|it| self.is_late(doc, it)) {
                doc.wake_at(doc.now);
            } else {
                self.pressed = None;
            }
        }
        self.along = self.goes_along(doc, nova, end);
        if self.keeps.is_none() {
            self.keeps = self.held.filter(|it| it.0 == nova.clock).map(|it| (it.1, it.2));
        } else {
            let opened = self.reads_there();
            self.held = self.keeps.filter(|_| opened).map(|it| (nova.clock, it.0, it.1));
        }
        self.was_shut = self.was_shut.filter(|at| self.eye.turned.get().is_none_or(|it| it <= *at));
        self.stays(doc, end, part, nova.clock < self.shuts || self.was_shut.is_some());
        let end = doc.max_scroll(self.scroll).y - covers * room;
        // A turn that went into its line can be shorter than its page, and all that glides begins from where that ends.
        if self.pressed.is_none() && !self.lines.is_empty() && self.eye.follows.get() && self.stood > end {
            self.stood = end.max(0.0);
            self.eye.y.set(self.stood);
            doc.set_scroll(self.scroll, 0.0, self.stood);
        }
        self.unfolds(doc, [rect.y, rect.y + rect.h], nova.clock < self.leaves);
        self.comes_up(doc);
        // Who shuts one part of a turn still reads the others, until somebody spoke under it.
        let reads = |doc: &Document, line| {
            let at = |it| doc.offset_in(it, self.list).y;
            let over = |what| doc.query_all_in(self.list, what).unwrap_or_default().into_iter().map(at);
            let begins = over(".row-mine").filter(|it| *it <= at(line)).fold(f32::MIN, f32::max);
            doc.closest(line, ".in-story").is_some()
                && !over(".row-mine").any(|it| it > at(line))
                && over(".row-fold .took.open").any(|it| (begins..=at(line)).contains(&it))
        };
        let opened =
            self.eye.opened.get().filter(|line| {
                self.eye.follows.get() && doc.is_attached(*line) && (open(doc, *line) || reads(doc, *line))
            });
        // It is shut again, or its line went, and the end is out of sight for all else that is open: one reads further up.
        let was = self.eye.opened.replace(opened).is_some() && !self.along;
        if was && opened.is_none() && nova.clock >= self.leaves && end - self.eye.y.get() > ONE * part {
            self.eye.follows.set(false);
        }
        let hand = self.at_hand(doc);
        if matches!(hand, Hand::At(_)) {
            let last = [self.eye.moved.get().map(|it| it.0), self.eye.turned.get(), self.eye.typed.get()];
            doc.wake_at((last.into_iter().flatten().fold(0.0, f64::max) + HAND).max(doc.now + 1.0));
        }
        if self.hand.replace(hand) != Some(hand) {
            let thing = self.thing;
            soon(doc, move |n| n.act(|d| d.hand_at(thing, hand)));
        }
        // A turn is over: a second later its work goes into its line where one reads the end, and what is said stands still. What
        // one opened and reads stays, wherever the hand is.
        let rests = hand == Hand::Away && self.pressed.is_none();
        if let Some(from) = nova.desk.ends_from(self.thing) {
            let row = opened.and_then(|it| doc.closest(it, ".talk-row")).and_then(|it| rows::line_of(doc, it));
            let rests = rests && row.is_none_or(|it| !nova.desk.is_of_turn(self.thing, from, it.0.item));
            let since = self.over.filter(|it| it.0 == from).map_or(nova.clock, |it| it.1);
            self.over = Some((from, since));
            let left = if nova.desk.went_on(self.thing, from) { 0.0 } else { since + OVER - nova.clock };
            if left > 0.0 {
                doc.wake_at(doc.now + left * 1_000.0);
            } else if rests {
                let thing = self.thing;
                self.lines = if crate::pace::at_once(doc) { vec![] } else { self.lines(doc) };
                soon(doc, move |n| n.act(|d| d.stand(thing, from)));
            }
        }
        // Of a talk that got shorter this is still the old place, and held in the same picture it would be a page of nothing.
        let y = doc.node(self.scroll).scroll.y.min(doc.max_scroll(self.scroll).y);
        let gone = (y / part).clamp(0.0, GONE);
        if self.gone != gone {
            self.gone = gone;
            doc.style(if self.glass { self.at } else { self.fades }).var("--gone", &format!("{gone}px"));
        }
        let up = !self.eye.follows.get() || self.reads_there();
        doc.toggle_class(self.at, "looks-up", up && end - y > FAR * part);
        doc.toggle_class(self.at, "before-the-end", up && end - y > part);
        doc.toggle_class(self.at, "goes-under", up && end - y > UNDER * part);
        // What it did is put away where nobody sees it: over the first row in sight.
        let (thing, first) = (self.thing, doc.visible_items(self.list).start);
        self.stands = None;
        if !self.eye.follows.get() {
            // The row over the one that it began with shows its edge there, and nobody went up to it.
            self.began = self.began.filter(|row| (first..=first + 1).contains(row));
            let row = self.began.unwrap_or(first);
            let (down, size) = ((y - doc.item_top(self.list, row)) / part, self.row_size(doc, row, part));
            self.stands = nova.desk.on_top(thing, row).map(|row| Place { row, down, size, edge: None });
        }
        if let Some(from) = nova.desk.stands_from(thing, first) {
            soon(doc, move |n| n.act(|d| d.stand(thing, from)));
        }
        // What came while one was away is no news, however late its computer tells it.
        if self.at_once == f64::INFINITY && !nova.desk.catches_up(thing) {
            self.at_once = nova.clock;
        }
        // It went on before all was laid out, and its end can be further down now: the way is counted from where it was.
        let ahead = self.ahead.take().filter(|it| it[1] == y);
        let y = ahead.map_or(y, |it| it[0]);
        self.stood = y;
        // Laid out it can be a little shorter than where it was led to, and the kit took it up by that. Nobody went up there.
        if self.eye.follows.get() && end - y < 0.5 {
            self.eye.y.set(self.eye.y.get().min(y));
        }
        // A line that is shut gets lower in more than one picture, and nothing goes to the end meanwhile.
        let mut shuts = nova.clock < self.shuts;
        if shuts && end - y >= 0.5 {
            doc.wake_at(doc.now);
        }
        // Then it is a line at the most, and who shut it has it under the pointer.
        shuts |= self.was_shut.is_some();
        if !self.eye.follows.get() || self.reads_there() || shuts || end - y < 0.5 {
            if ahead.is_some() {
                self.eye.y.set(y);
                doc.set_scroll(self.scroll, 0.0, y);
            }
            self.eye.clear_box.set(false);
            (self.glides, self.speed) = (false, 0.0);
            return;
        }
        // One that stood still sets out with a small step, and one that is late catches up.
        let since = if self.glides { since.min(0.1) } else { 0.008 };
        // From far away only the last bit of the way is seen.
        let left = (end - y).min(rect.h);
        // What waits is not taken from under the hand or the keyboard: the new words come in over it at once.
        let near = |it: NodeId| doc.hovered_within(it).is_some() || doc.focused_within(it).is_some();
        // A diagram that gets its height is nothing new to go to: who reads the end sees it stand.
        let left = if nova.clock - self.at_once.max(nova.pressed) < SOON && nova.clock >= self.softly
            || crate::pace::at_once(doc)
            || rows::draws(doc, self.list)
            || self.waits.is_some_and(near)
        {
            0.0
        } else {
            glide(left, &mut self.speed, since)
        };
        self.glides = left > 0.5;
        if !self.glides {
            self.speed = 0.0;
        }
        let y = if self.glides { end - left } else { end };
        self.eye.y.set(y);
        self.stood = y;
        doc.set_scroll(self.scroll, 0.0, y);
        if self.glides {
            // Air under the last row gets less by how far it still is to the end, and that is known only in here.
            self.way = (self.air - least < 0.01).then_some([end, rect.h]);
            doc.wake_at(doc.now);
        } else {
            self.eye.clear_box.set(false);
        }
    }

    fn leaves(&mut self, doc: &mut Document, nova: &Nova) {
        let thing = self.thing;
        soon(doc, move |n| crate::plans::near::gone(n, thing));
        // What stands at the edge is looked for only now, and not with each picture while one scrolls.
        let stands = self.stands.map(|it| {
            let row = nova.desk.row_ids(thing).position(|row| row.0 == it.row);
            let row = row.and_then(|row| doc.item_element(self.list, row)).filter(|_| it.down > 0.0);
            Place { edge: row.and_then(|row| Edge::of(doc, row, it.down, nova.larger())), ..it }
        });
        let mut all = nova.see::<Places>().0.borrow_mut();
        match self.back_to.or(stands) {
            Some(it) => _ = all.insert(self.thing, it),
            None => _ = all.remove(&self.thing),
        }
    }
}
