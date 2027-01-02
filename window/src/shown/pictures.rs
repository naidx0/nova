//! Pictures of the project in an answer: two of the same thing with a line to pull between how it was and how it is, or
//! several in one row, of which a press opens one large. They are read once and kept small.

use std::collections::HashSet;
use std::path::PathBuf;

use nova_desk::words::{file_link, shot};
use nova_desk::{Part, RowId, View, Weight};

use nova_model::{ItemId, ThingId};
use stencil_ui::gfx::Rect;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use super::picks::{named, within};
use crate::files::{self, Got, Seen, Stage, Tiny, far, sized};
use crate::lately::{Kept, Lately};
use crate::nova::Nova;
use crate::press::{hand, made, made_in, open, soon, taken};
use crate::start::Icon;

/// How it was and how it is, and a row of several.
pub const TWO: &str = "compare";
pub const ROW: &str = "pictures";

/// So many points a picture is read for, and the most that one of two and one in a row has.
const LARGE: [f32; 2] = [760.0, 520.0];
const OF_TWO: [f32; 2] = [800.0, 520.0];
const IN_A_ROW: [f32; 2] = [360.0, 150.0];
/// So many are kept, and so many bytes of them: two that lie on each other.
const KEPT: usize = 32;
const WEIGH: usize = 16 << 20;

/// `shots/before.png | Before`.
#[derive(Debug, PartialEq)]
pub struct Shot {
    path: String,
    says: String,
}

impl Shot {
    pub fn read(line: &str) -> Option<Self> {
        shot(line).map(|(path, says)| Self { path: path.into(), says: says.into() })
    }
}

#[derive(Clone)]
enum Is {
    /// With the tiny one that stands there until then.
    Asked(Option<Box<Seen>>),
    There(Box<Seen>),
    /// The file is not there, or no picture.
    Gone,
    /// It lies on another computer, and this is why it does not stand here.
    Not(&'static str),
}

impl Kept for Is {
    fn tiny(&self) -> Option<Self> {
        match self {
            Self::Asked(tiny) => tiny.clone().map(Self::There),
            Self::There(it) => it.tiny().map(|it| Self::There(Box::new(it))),
            Self::Gone | Self::Not(_) => None,
        }
    }
}

/// A file, and for how many dots there is room.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Wants {
    path: PathBuf,
    pub dots: [u32; 2],
    /// It lies on another computer, and this answer names it: a later one can mean what was written there since.
    far: Option<(ThingId, RowId)>,
    /// It is the result of a turn, and this is the place in its card.
    card: Option<String>,
}

impl Wants {
    /// What an agent on another computer made, for its card.
    pub fn of_card(talk: ThingId, item: ItemId, path: &str, dots: [u32; 2], card: String) -> Self {
        let row = RowId { item, part: Part::Made };
        Self { path: path.into(), dots, far: Some((talk, row)), card: Some(card) }
    }

    /// The session whose computer has it.
    pub fn talk(&self) -> ThingId {
        self.far.map_or(ThingId(Default::default()), |it| it.0)
    }

    pub fn name(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

#[derive(Default)]
pub struct Shots(Lately<Wants, Is, KEPT, WEIGH>);

/// Where the line stands, and whether a hand is on it.
struct Pulls {
    at: f32,
    held: bool,
}

pub fn two(doc: &mut Document, at: NodeId, title: &str, all: &[Shot]) -> NodeId {
    let mut both = NodeId::default();
    let says = |n: usize| match all[n].says.as_str() {
        "" => ["Before", "After"][n],
        it => it,
    };
    let node = ui!(retain doc, at =>
        <div class="part-pair">
            <div ref={&mut both} class="part-both" role="slider" tabindex="0" aria-label={if title.is_empty() { "Before and after" } else { title }} aria-valuemin="0" aria-valuemax="100"
                on:pointerdown={|doc: &mut Document, ev: &mut Event| down(doc, ev)} on:pointermove={|doc: &mut Document, ev: &mut Event| pull(doc, ev)}
                on:pointerup={|doc: &mut Document, ev: &mut Event| lets(doc, ev)} on:pointercancel={|doc: &mut Document, ev: &mut Event| lets(doc, ev)}
                on:lostpointercapture={|doc: &mut Document, ev: &mut Event| lets(doc, ev)} on:keydown={|doc: &mut Document, ev: &mut Event| key(doc, ev)}>
                <i class="part-tall" aria-hidden="true"></i>
                <div class="part-side"><span class="part-shot" data-is={&all[0].path}></span></div>
                <div class="part-side is-after"><span class="part-shot" data-is={&all[1].path}></span></div>
                <span class="part-edge" aria-hidden="true"><b><i:{Icon::Sides}/></b></span>
            </div>
            <div class="part-ends">
                for n in 0..2, key = n {
                    <button class="part-end" title={format!("Open {}", all[n].path)} aria-label={format!("Open {}", says(n))} data-is={&all[n].path} disabled={true}
                        on:click={|doc: &mut Document, ev: &mut Event| opens(doc, ev.current)}><span>{says(n)}</span></button>
                }
            </div>
        </div>
    );
    let at = doc.state::<Pulls>(both).map_or(0.5, |it| it.at);
    if doc.state::<Pulls>(both).is_none() {
        doc.set_state(both, Pulls { at, held: false });
    }
    stands_at(doc, both, at);
    made::<Shots>(doc, node);
    node
}

pub fn row(doc: &mut Document, at: NodeId, all: &[Shot]) -> NodeId {
    let node = ui!(retain doc, at =>
        <div class="part-row scrolls">
            for (n, it) in all.iter().enumerate(), key = n {
                <button class="part-open" title={format!("Open {}", it.path)} aria-label={format!("Open {}", if it.says.is_empty() { &it.path } else { &it.says })} data-is={&it.path} disabled={true}
                    on:click={|doc: &mut Document, ev: &mut Event| opens(doc, ev.current)}>
                    <span class="part-shot" data-is={&it.path}></span>
                    if !it.says.is_empty() { <span class="part-note fades">{&it.says}</span> }
                </button>
            }
        </div>
    );
    made::<Shots>(doc, node);
    node
}

/// Whose talk it is.
struct Of(ThingId);

fn opens(doc: &mut Document, button: NodeId) {
    let Some(thing) = doc.closest(button, ".part").and_then(|it| doc.state::<Of>(it)).map(|it| it.0) else { return };
    let path = named(doc, button);
    open(doc, move |n| {
        if !files::open(n, thing, &path, false) {
            n.tell("This image is no longer available.");
        }
    });
}

/// The row of an answer was drawn. Its pictures come from anywhere on its computer: agents keep theirs in temporary folders.
pub fn stands(doc: &mut Document, row: NodeId, nova: &Nova, (thing, id): (ThingId, RowId)) {
    let parts = made_in::<Shots>(doc, row);
    for shot in parts.into_iter().flat_map(|it| within(doc, it, ".part-shot")).collect::<Vec<_>>() {
        let name = named(doc, shot);
        if let Some(part) = doc.closest(shot, ".part") {
            doc.set_state(part, Of(thing));
        }
        let room = if doc.closest(shot, ".part-row").is_some() { IN_A_ROW } else { OF_TWO };
        let dots = room.map(|it| (it * files::fine(nova)) as u32);
        let wants = if nova.desk.is_here(thing) {
            files::find(nova, thing, &name).map(|path| Wants { path, dots, far: None, card: None })
        } else {
            Some(Wants { path: file_link(&name).0.into(), dots, far: Some((thing, id)), card: None })
        };
        match wants.as_ref().map(|it| nova.see::<Shots>().0.get(it, nova.clock)) {
            None => fills(doc, shot, &Is::Gone),
            Some(is) => {
                is.into_iter().for_each(|is| fills(doc, shot, is));
                // One that stands there whole needs no other copy of itself.
                // One of another computer is asked for once it is in sight.
                let new = |it: &&Wants| it.far.is_none() && !nova.see::<Shots>().0.contains_key(*it);
                if let Some(wants) = wants.as_ref().filter(|_| !stands_whole(doc, shot)).filter(new).cloned() {
                    hand(doc, move |n| asks(n, wants));
                }
            }
        }
        doc.set_state(shot, File(wants));
    }
}

/// Which file it shows.
struct File(Option<Wants>);

/// With the tiny one that stands there meanwhile. False: it is here, or on its way.
fn is_new(nova: &mut Nova, wants: &Wants) -> bool {
    if nova.see::<Shots>().0.contains_key(wants) {
        return false;
    }
    let now = nova.clock;
    let tiny = match nova.see::<Shots>().0.get(wants, now) {
        Some(Is::There(it)) => Some(it.clone()),
        _ => None,
    };
    nova.quiet::<Shots>().0.put(wants.clone(), Is::Asked(tiny), 0, now);
    true
}

fn asks(nova: &mut Nova, wants: Wants) {
    if !is_new(nova, &wants) {
        return;
    }
    let (post, data) = (nova.post(), nova.data.clone());
    std::thread::spawn(move || {
        let is = match sized(&wants.path, &data, LARGE) {
            Some(Got::Picture(seen)) => Is::There(Box::new(seen.fitting(wants.dots.map(|it| it as f32)))),
            _ => Is::Gone,
        };
        post.send(move |n| came(n, wants, is));
    });
}

/// The rows have their places. A picture of another computer that somebody sees is asked for now, and one that cannot come
/// says why.
pub fn come(doc: &mut Document, nova: &Nova, thing: ThingId, scroll: NodeId) {
    if nova.desk.is_here(thing) {
        return;
    }
    let shots = doc.query_all_in(scroll, ".part-shot").unwrap_or_default();
    if shots.is_empty() {
        return;
    }
    let (mut free, keeps) = (far::free_for_shots(nova, thing), far::keeps_shots(nova, thing));
    let (room, cache) = (doc.rect(scroll).raw(), &nova.see::<Shots>().0);
    let mut asked = vec![];
    for shot in shots {
        let Some(wants) = doc.state::<File>(shot).and_then(|it| it.0.clone()) else { continue };
        let row = doc.closest(shot, ".part-row").map_or(room, |it| doc.rect(it).raw());
        let at = doc.rect(shot).raw();
        let within = |it: Rect| at.x < it.x + it.w && at.x + at.w > it.x && at.y < it.y + it.h && at.y + at.h > it.y;
        let seen = at.w > 0.0 && within(room) && within(row);
        // One out of sight never pushes one in sight out of what is kept: that would be asked for again, without end.
        let is = if seen { cache.get(&wants, nova.clock) } else { cache.look(&wants) };
        let none = doc.painted::<Stage>(shot).is_none() && !matches!(is, Some(Is::There(_)));
        let why = match is {
            Some(Is::Not(why)) => Some(*why),
            Some(Is::Gone) => None,
            _ => keeps.as_deref().filter(|_| none),
        };
        says(doc, shot, why.unwrap_or(""));
        if free == 0 || stands_whole(doc, shot) || cache.contains_key(&wants) || asked.contains(&wants) {
            continue;
        }
        if seen {
            asked.push(wants.clone());
            soon(doc, move |n| {
                if is_new(n, &wants) {
                    far::asks_shot(n, wants);
                }
            });
            free -= 1;
        }
    }
}

/// Quietly in its place, for as long as no picture is there.
fn says(doc: &mut Document, shot: NodeId, why: &str) {
    let has = doc.query_all_in(shot, ".part-why").ok().and_then(|it| it.first().copied());
    if has.map_or(why.is_empty(), |it| doc.text_content(it) == why) {
        return;
    }
    has.into_iter().for_each(|it| doc.remove(it));
    if !why.is_empty() {
        ui!(retain doc, shot => <span class="part-why">{why}</span>);
    }
}

/// It came from another computer. It is made for its place beside the window.
pub fn is_there(nova: &mut Nova, wants: Wants, bytes: Vec<u8>) {
    let post = nova.post();
    std::thread::spawn(move || {
        let seen = kind(&bytes).and_then(|end| Seen::of(&bytes, end, u32::MAX).ok());
        if let Some(card) = wants.card {
            return post.send(move |n| files::came_from_afar(n, card, seen));
        }
        let is = match seen {
            Some(it) => Is::There(Box::new(it.fitting(wants.dots.map(|it| it as f32)))),
            None => Is::Not("Can't read this image"),
        };
        post.send(move |n| came(n, wants, is));
    });
}

/// Its own computer says so.
pub fn is_gone(nova: &mut Nova, wants: Wants) {
    is(nova, wants, Is::Gone);
}

pub fn is_not(nova: &mut Nova, wants: Wants, why: &'static str) {
    is(nova, wants, Is::Not(why));
}

fn is(nova: &mut Nova, wants: Wants, is: Is) {
    match wants.card {
        Some(card) => files::came_from_afar(nova, card, None),
        None => came(nova, wants, is),
    }
}

/// It did not come, and is asked for again when somebody sees its place.
pub fn not_yet(nova: &mut Nova, wants: &Wants) {
    match &wants.card {
        Some(card) => files::not_yet_from_afar(nova, card),
        None => _ = nova.my::<Shots>().0.forget(wants),
    }
}

/// What it is by its first bytes, as the end of a name would say it. Nothing: it is no picture.
pub fn kind(bytes: &[u8]) -> Option<&'static str> {
    if !nova_host::is_picture(&bytes[..bytes.len().min(4 << 10)]) {
        return None;
    }
    Some(if stencil_image::Format::sniff(bytes).is_none() { "svg" } else { "" })
}

/// How many dots each has that is kept here.
#[cfg(test)]
pub fn copies(nova: &Nova) -> Vec<[u32; 2]> {
    let dots = |is: &Is| match is {
        Is::There(it) => {
            if let files::Drawn::Dots(it) = &it.is {
                Some([it.width, it.height])
            } else {
                None
            }
        }
        _ => None,
    };
    nova.see::<Shots>().0.values().filter_map(dots).collect()
}

pub fn weighs(nova: &Nova) -> Weight {
    let (many, bytes) = nova.see::<Shots>().0.weighs();
    Weight { what: "pictures in answers", many, bytes }
}

/// Drawings that nobody asked for from one of these times to the next go, in seconds. A little less than from one time that a
/// window at rest is woken to the next: `start::rules_go`.
pub const DRAWINGS: f64 = 290.0;

/// When they were looked through last.
#[derive(Default)]
struct Drawings(f64);

/// Before each picture.
pub fn rest(nova: &mut Nova) {
    let now = nova.clock;
    let far: HashSet<_> = nova.see::<Shots>().0.keys().filter_map(|it| Some(it.far?.0)).collect();
    if !far.is_empty() {
        // Their computer can be away when somebody scrolls back to them, so these stay while their talk is open.
        let tabs = nova.desk.in_tabs();
        let open: Vec<_> = far.into_iter().filter(|it| tabs.contains(&View::Thing(*it))).collect();
        let held = |it: &Wants, is: &Is| match it.far {
            Some((talk, _)) => matches!(is, Is::Asked(_)) || !matches!(is, Is::Gone) && open.contains(&talk),
            None => false,
        };
        nova.see::<Shots>().0.holds(now, held);
    }
    nova.quiet::<Shots>().0.rests(now, |_| false);
    let last = nova.quiet::<Drawings>();
    if now - last.0 >= DRAWINGS {
        last.0 = now;
        stencil_diagram_view::rests();
    }
}

fn came(nova: &mut Nova, wants: Wants, is: Is) {
    let (now, weighs) = (nova.clock, if let Is::There(it) = &is { it.weighs() } else { 0 });
    let shots = if wants.far.is_some() { nova.my::<Shots>() } else { nova.quiet::<Shots>() };
    shots.0.put(wants.clone(), is.clone(), weighs, now);
    nova.later(move |doc, _| {
        for shot in doc.query_all(".part-shot").unwrap_or_default() {
            if doc.state::<File>(shot).is_some_and(|it| it.0.as_ref() == Some(&wants)) {
                fills(doc, shot, &is);
            }
        }
    });
}

fn stands_whole(doc: &Document, shot: NodeId) -> bool {
    doc.painted::<Stage>(shot).is_some_and(|it| !it.is_tiny)
}

/// What opens it large: itself in a row, and of two its name, for the line between them is pulled.
fn can_open(doc: &mut Document, shot: NodeId) {
    let button = doc.closest(shot, ".part-open").or_else(|| {
        let (pair, n) = (doc.closest(shot, ".part-pair")?, usize::from(doc.closest(shot, ".is-after").is_some()));
        within(doc, pair, ".part-end").get(n).copied()
    });
    button.into_iter().for_each(|it| doc.remove_attr(it, "disabled"));
}

fn fills(doc: &mut Document, shot: NodeId, is: &Is) {
    doc.toggle_class(shot, "is-gone", matches!(is, Is::Gone));
    if matches!(is, Is::Not(_)) {
        // Large it can still be seen.
        can_open(doc, shot);
    }
    let (Is::There(seen) | Is::Asked(Some(seen))) = is else {
        // The file went while nobody looked, and says so in its place.
        if matches!(is, Is::Gone) && !stands_whole(doc, shot) {
            doc.clear_painted(shot);
        }
        return;
    };
    let is_tiny = matches!(seen.tiny, Tiny::Is);
    if stands_whole(doc, shot) || is_tiny && doc.painted::<Stage>(shot).is_some() {
        return;
    }
    let stage = Stage::new(doc, shot, seen, 1.0);
    doc.set_painted(shot, stage);
    doc.toggle_class(shot, "is-on-light", seen.on_light);
    let shape = seen.size.w / seen.size.h.max(1.0);
    if let Some(both) = doc.closest(shot, ".part-both") {
        // Both lie on each other: the one that is now says how high.
        if doc.closest(shot, ".is-after").is_some() {
            doc.style(both).var("--shape", shape);
            if let Some(pair) = doc.closest(both, ".part-pair") {
                doc.style(pair).var("--wide", seen.size.w);
            }
        }
    } else {
        doc.style(shot).var("--shape", shape.clamp(0.4, 2.4));
    }
    can_open(doc, shot);
}

fn stands_at(doc: &mut Document, both: NodeId, at: f32) {
    let at = at.clamp(0.0, 1.0);
    if let Some(it) = doc.state_mut::<Pulls>(both) {
        it.at = at;
    }
    doc.style(both).var("--at", at);
    let part = (at * 100.0).round();
    doc.set_attr(both, "aria-valuenow", part.to_string());
    doc.set_attr(both, "aria-valuetext", format!("{part}% before"));
}

fn follows(doc: &mut Document, both: NodeId, x: f32) {
    let room = doc.rect_now(both).raw();
    stands_at(doc, both, (x - room.x) / room.w.max(1.0));
}

fn down(doc: &mut Document, ev: &mut Event) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let both = ev.current;
    taken(ev);
    doc.focus(both);
    doc.set_pointer_capture(both);
    doc.state_mut::<Pulls>(both).into_iter().for_each(|it| it.held = true);
    follows(doc, both, ev.x);
}

fn pull(doc: &mut Document, ev: &mut Event) {
    if doc.state::<Pulls>(ev.current).is_some_and(|it| it.held) {
        follows(doc, ev.current, ev.x);
    }
}

fn lets(doc: &mut Document, ev: &mut Event) {
    doc.state_mut::<Pulls>(ev.current).into_iter().for_each(|it| it.held = false);
}

fn key(doc: &mut Document, ev: &mut Event) {
    let Some(at) = doc.state::<Pulls>(ev.current).map(|it| it.at) else { return };
    let to = match ev.key {
        Some(Key::Left) => at - 0.05,
        Some(Key::Right) => at + 0.05,
        Some(Key::Home) => 0.0,
        Some(Key::End) => 1.0,
        _ => return,
    };
    taken(ev);
    stands_at(doc, ev.current, to);
}

/// So high it stands in for before it is drawn.
pub fn height(two: bool) -> f32 {
    if two { 446.0 } else { 178.0 }
}
