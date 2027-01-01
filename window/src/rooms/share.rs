//! What goes into a room: a card in the talk for each, how it gets there, and how it is read.

use nova_desk::{Hold, Is, Show, View};
use nova_model::{
    Get, Got, ItemId, Kind, No, ThingId, Up,
    rooms::{Share, Shared, SharedIs},
};
use stencil_ui::{Document, ItemSelection, NodeId, Tag, ui};

use super::{Rooms, names, of};
use crate::areas::{Area, few_spare};
use crate::changes;
use crate::float::Under;
use crate::gives;
use crate::moving;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn_in, opens, press};
use crate::start::Icon;
use crate::talk;

/// The window's own count for what it asks about rooms starts here. The desk's and the one for changes are far below.
pub const MINE: u64 = 1 << 41;
const NAME: &str = "Shared here";
const LINE: f32 = 22.0;

pub struct Reading {
    room: ThingId,
    it: Shared,
    ask: u64,
    /// Nothing until it came. Then the words, or why there are none.
    words: Option<Result<Words, String>>,
}

struct Words {
    all: String,
    /// Where each line begins and ends, so that only those in sight are drawn however many there are.
    lines: Vec<std::ops::Range<usize>>,
}

impl Words {
    fn of(all: String) -> Self {
        let from = |line: &str| line.as_ptr() as usize - all.as_ptr() as usize;
        let lines = all.lines().map(|line| from(line)..from(line) + line.len()).collect();
        Self { all, lines }
    }
}

pub fn what(is: SharedIs) -> &'static str {
    match is {
        SharedIs::File => "A file, as it was when shared",
        SharedIs::Change => "A change, as it was when shared",
        SharedIs::Page => "The address of a page",
        SharedIs::Thread => "A session, up to when it was shared",
        SharedIs::Terminal => "A terminal, to look at",
    }
}

fn picture(is: SharedIs) -> Icon {
    match is {
        SharedIs::File => Icon::FileText,
        SharedIs::Change => Icon::Diff,
        SharedIs::Page => Icon::Globe,
        SharedIs::Thread => Icon::MessageSquare,
        SharedIs::Terminal => Icon::Terminal,
    }
}

// How it gets there.

fn mine(nova: &Nova, thing: ThingId) -> bool {
    of(nova, thing).is_some_and(|room| room.me.is_none())
}

/// What a view would put into this room.
fn share_of(nova: &Nova, view: View, room: ThingId) -> Option<Share> {
    let d = &nova.desk;
    match view {
        View::Changes(thing) => Some(Share::Change { thing, span: changes::span(nova, thing) }),
        View::Thing(thing) if thing != room && d.nova() != Some(thing) && d.road_of(thing) == d.road_of(room) => {
            let can = matches!(d.thing(thing)?.kind, Kind::Thread { .. } | Kind::Page { .. } | Kind::Terminal { .. });
            can.then_some(Share::Thing(thing))
        }
        _ => None,
    }
}

/// The room in the same tab, and what this view would put into it, also when it is in there already.
fn in_tab(nova: &Nova, view: View) -> Option<(ThingId, Share)> {
    let of_it = view.thing().filter(|it| matches!(view, View::Changes(_)) && mine(nova, *it));
    let tab = || nova.desk.tab()?.views().into_iter().filter_map(View::thing).find(|it| mine(nova, *it));
    let room = of_it.or_else(tab)?;
    share_of(nova, view, room).map(|what| (room, what))
}

/// A change is another one each time.
fn is_in(nova: &Nova, view: View, room: ThingId) -> bool {
    !matches!(view, View::Changes(_))
        && of(nova, room)
            .is_some_and(|it| it.shared.iter().any(|it| it.is != SharedIs::Change && it.from == view.thing()))
}

/// The same. Nothing when it is in there already.
pub fn beside(nova: &Nova, view: View) -> Option<(ThingId, Share)> {
    in_tab(nova, view).filter(|(room, _)| !is_in(nova, view, *room))
}

/// Into the only room there is.
fn in_only(nova: &Nova, view: View) -> Option<(ThingId, Share)> {
    let mut all = nova.desk.rooms().map(|room| room.thing).filter(|it| mine(nova, *it));
    let room = all.next().filter(|_| all.next().is_none())?;
    share_of(nova, view, room).map(|what| (room, what))
}

/// Beside it, or into the only room there is.
pub fn could_share(nova: &Nova, view: View) -> Option<(ThingId, Share)> {
    beside(nova, view).or_else(|| in_only(nova, view))
}

/// With one key: what is in front goes into the room, once the person has read who gets it and said yes.
pub fn share_front(nova: &mut Nova) {
    let view = nova.desk.front();
    let Some((room, what)) = in_tab(nova, view).or_else(|| in_only(nova, view)) else {
        return nova.tell("Open it beside the room first");
    };
    let who = of(nova, room).map_or(String::new(), names);
    if is_in(nova, view, room) {
        return nova.tell(format!("Shared with {who} already."));
    }
    asks(nova, view, room, what);
}

/// From the sign in the head of a pane, whose words are seen only under the pointer.
pub fn share_beside(nova: &mut Nova, view: View) {
    if let Some((room, what)) = beside(nova, view) {
        asks(nova, view, room, what);
    }
}

fn asks(nova: &mut Nova, view: View, room: ThingId, what: Share) {
    let name = crate::panes::called(nova, view).into_owned();
    gives::asks(nova, room, name, move |n| {
        if !mine(n, room) || share_of(n, view, room).is_none() {
            return n.tell(gives::GONE);
        }
        let who = of(n, room).map_or(String::new(), names);
        n.act(|d| d.put_in(room, what.clone()));
        n.tell(format!("Shared with {who}."));
    });
    // One answers by the keys, also out of a terminal, which would keep Enter and Escape.
    nova.later(|doc, _| {
        if let Some(yes) = doc.get_element_by_id("gives-yes") {
            doc.focus(yes);
        }
    });
}

/// In a room a file that goes with a message goes to everybody in it.
pub fn share_files(nova: &mut Nova, thing: ThingId) {
    if mine(nova, thing) {
        // What Nova keeps in the box under a name of its own is no file.
        for path in
            nova.desk.paper(thing).files.iter().filter(|it| !it.starts_with("nova:")).cloned().collect::<Vec<_>>()
        {
            nova.act(|d| d.put_in(thing, Share::File { path }));
        }
    }
}

/// What is held, as something for this room.
fn held(nova: &Nova, hold: Hold, room: ThingId) -> Option<Share> {
    share_of(nova, moving::view(nova, hold)?, room).filter(|_| mine(nova, room))
}

/// Who would get it when it is let go over the box of this thread.
pub fn goes_in(nova: &Nova, hold: Hold, room: ThingId) -> Option<String> {
    held(nova, hold, room)?;
    of(nova, room).map(names)
}

/// The box of a room takes what is put down on it.
pub fn onto_box(nova: &mut Nova, hold: Hold, room: ThingId) {
    if let Some(what) = held(nova, hold, room) {
        nova.act(|d| d.put_in(room, what));
    }
}

// How it is read.

/// One line in the talk. It opens with a press, for as long as it is shared.
pub fn card(doc: &mut Document, at: NodeId, room: ThingId, it: &Shared) -> NodeId {
    let what = if it.open { what(it.is) } else { "Not shared any more" };
    let shared = it.clone();
    ui!(retain doc, at =>
        <button id={format!("card-{}", it.id)} class="room-card" aria-label={format!("{}, {what}", it.name)} disabled={!it.open} on:click={opens(move |n| read(n, room, &shared))}>
            <i:{picture(it.is)}/>
            <span class="room-who"><span class="room-called fades">{&it.name}</span><span class="room-more fades">{what}</span></span>
        </button>
    )
}

fn read(nova: &mut Nova, room: ThingId, it: &Shared) {
    if let Some(from) = it.from.filter(|from| nova.desk.thing(*from).is_some())
        && matches!(it.is, SharedIs::Terminal | SharedIs::Page | SharedIs::Thread)
    {
        nova.act(|d| d.go(View::Thing(from)));
        return nova.focus_box();
    }
    if it.is == SharedIs::Terminal {
        // Its card came a moment before it did.
        return;
    }
    let mine = nova.my::<Rooms>();
    mine.asked += 1;
    let ask = MINE + mine.asked;
    mine.reading = Some(Reading { room, it: it.clone(), ask, words: None });
    nova.ask(room, Up::Get { id: ask, get: Get::Shared { thing: room, id: it.id } });
    if it.is != SharedIs::Page && !nova.is_open(NAME) {
        nova.sheet(nova.at_press(), NAME, |_, at, _| Box::new(Reads { at }));
    }
}

/// An engine answered what was asked here.
pub fn hear(nova: &mut Nova, id: u64, got: Result<Got, No>) {
    let Some(reading) = nova.see::<Rooms>().reading.as_ref().filter(|it| it.ask == id) else { return };
    let (room, page) = (reading.room, reading.it.is == SharedIs::Page);
    let words = match got {
        Ok(Got::Shared(words)) => Ok(words),
        Ok(_) => return,
        Err(why) => Err(why.words),
    };
    if !page {
        if let Some(reading) = &mut nova.my::<Rooms>().reading {
            reading.words = Some(words.map(Words::of));
        }
        return;
    }
    nova.my::<Rooms>().reading = None;
    match words {
        Ok(address) => talk::follow(nova, room, &address),
        Err(why) => nova.tell(why),
    }
}

/// Whether it can still be read: what was ended goes from the screen, too.
fn is_open(nova: &Nova, room: ThingId, id: ItemId) -> bool {
    let mut rows = (0..nova.desk.rows(room)).rev().filter_map(|at| nova.desk.row(room, at));
    rows.find_map(|row| if let Is::Shared(it) = row.is { (it.id == id).then_some(it.open) } else { None })
        .unwrap_or(false)
}

/// What is read, at the card that was pressed for it.
struct Reads {
    at: NodeId,
}

impl Reads {
    /// Only the lines in sight exist.
    fn bind(doc: &mut Document, list: NodeId, nova: &Nova) {
        let Some(it) = &nova.see::<Rooms>().reading else { return };
        let Some(Ok(words)) = &it.words else { return };
        let change = it.it.is == SharedIs::Change;
        doc.bind_item_rows(list, |doc, i, _, old| {
            let node = old.unwrap_or_else(|| doc.create(Tag::Div));
            let line = words.lines.get(i).map_or("", |at| &words.all[at.clone()]).replace('\t', "    ");
            let kind = match line.as_bytes().first() {
                Some(b'+') if change => "room-came",
                Some(b'-') if change => "room-went",
                Some(b'@') if change => "room-where",
                _ => "",
            };
            for name in ["room-came", "room-went", "room-where"] {
                doc.toggle_class(node, name, name == kind);
            }
            ui!(retain doc, node => <span class="room-code fades">{line}</span>);
            node
        });
    }

    fn list(&self, doc: &Document) -> Option<NodeId> {
        drawn_in(doc, self.at, ".room-code-lines")
    }
}

impl Area for Reads {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let Some(reading) = &nova.see::<Rooms>().reading else { return };
        let room = reading.room;
        if !news.own::<Rooms>()
            && !news.any(|show| matches!(show, Show::Rows { thing, .. } | Show::Chat(thing) if *thing == room))
        {
            return;
        }
        let open = is_open(nova, room, reading.it.id);
        let words = reading.words.as_ref().filter(|_| open);
        let why = match words {
            _ if !open => Some("This is not shared any more."),
            None => Some("One moment."),
            Some(Err(why)) => Some(&**why),
            Some(Ok(_)) => None,
        };
        let words = words.and_then(|it| it.as_ref().ok());
        let copy = words.map(|it| it.all.clone());
        let mut list = None;
        ui!(retain doc, self.at =>
            <div class="room-reads">
                <div class="room-reads-head">
                    <div class="room-who"><h2 class="room-called fades">{&reading.it.name}</h2><p class="room-more fades">{what(reading.it.is)}</p></div>
                    if let Some(copy) = copy {
                        <button id="room-copy" class="act bare" on:click={press(move |n| {
                            n.copy(copy.clone());
                            n.tell("Copied.");
                        })}>"Copy"</button>
                    }
                </div>
                if let Some(why) = why { <p class="room-why" role="status">{why}</p> }
                if let Some(words) = words {
                    if reading.it.is == SharedIs::Thread {
                        <div class="room-text scrolls">{|doc: &mut Document, at| talk::say(doc, at, &words.all, None)}</div>
                    } else {
                        <div class="room-text scrolls"><div class="room-code-in">{|doc: &mut Document, at| {
                            let node = ui!(retain doc, at => <div class="room-code-lines"></div>);
                            list = Some((node, words.lines.len()));
                            node
                        }}</div></div>
                    }
                }
            </div>
        );
        if let Some((list, count)) = list {
            doc.set_uniform_items_css(list, ItemSelection::Widget, count, LINE);
            few_spare(doc, list, count);
            Self::bind(doc, list, nova);
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some(list) = self.list(doc).filter(|list| doc.items_pending(*list)) {
            Self::bind(doc, list, nova);
        }
    }
}
