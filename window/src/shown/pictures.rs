//! Pictures of the project in an answer: two of the same thing with a line to pull between how it was and how it is, or
//! several in one row, of which a press opens one large. They are read once and kept small.

use nova_desk::Weight;
use std::path::PathBuf;

use nova_model::ThingId;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use super::picks::{named, within};
use crate::files::{self, Got, Seen, Stage, Tiny, sized};
use crate::lately::{Kept, Lately};
use crate::nova::Nova;
use crate::press::{hand, made, made_in, open, taken};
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
        let (path, says) = line.split_once('|').unwrap_or((line, ""));
        let (path, says) = (path.trim().to_owned(), says.trim().to_owned());
        (!path.is_empty() && !says.contains('|') && !path.contains("://")).then_some(Self { path, says })
    }
}

#[derive(Clone)]
enum Is {
    /// With the tiny one that stands there until then.
    Asked(Option<Box<Seen>>),
    There(Box<Seen>),
    /// The file is not there, or no picture.
    Gone,
}

impl Kept for Is {
    fn tiny(&self) -> Option<Self> {
        match self {
            Self::Asked(tiny) => tiny.clone().map(Self::There),
            Self::There(it) => it.tiny().map(|it| Self::There(Box::new(it))),
            Self::Gone => None,
        }
    }
}

/// A file, and for how many dots there is room.
type Wants = (PathBuf, [u32; 2]);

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
            <div class="part-ends"><span>{says(0)}</span><span>{says(1)}</span></div>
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
            n.tell("This picture is not there any more.");
        }
    });
}

/// The row of an answer was drawn. Its pictures come from anywhere on this computer: agents keep theirs in temporary folders.
pub fn stands(doc: &mut Document, row: NodeId, nova: &Nova, thing: ThingId) {
    let parts = made_in::<Shots>(doc, row);
    for shot in parts.into_iter().flat_map(|it| within(doc, it, ".part-shot")).collect::<Vec<_>>() {
        let name = named(doc, shot);
        if let Some(part) = doc.closest(shot, ".part") {
            doc.set_state(part, Of(thing));
        }
        let room = if doc.closest(shot, ".part-row").is_some() { IN_A_ROW } else { OF_TWO };
        let dots = room.map(|it| (it * files::fine(nova)) as u32);
        let wants = files::find(nova, thing, &name).map(|path| (path, dots));
        match wants.as_ref().map(|it| nova.see::<Shots>().0.get(it, nova.clock)) {
            None => fills(doc, shot, &Is::Gone),
            Some(is) => {
                is.into_iter().for_each(|is| fills(doc, shot, is));
                // One that stands there whole needs no other copy of itself.
                let wants = wants.clone().unwrap_or_default();
                if !stands_whole(doc, shot) && !nova.see::<Shots>().0.contains_key(&wants) {
                    hand(doc, move |n| asks(n, wants));
                }
            }
        }
        doc.set_state(shot, File(wants));
    }
}

/// Which file it shows.
struct File(Option<Wants>);

fn asks(nova: &mut Nova, wants: Wants) {
    if nova.see::<Shots>().0.contains_key(&wants) {
        return;
    }
    let now = nova.clock;
    let tiny = match nova.see::<Shots>().0.get(&wants, now) {
        Some(Is::There(it)) => Some(it.clone()),
        _ => None,
    };
    nova.quiet::<Shots>().0.put(wants.clone(), Is::Asked(tiny), 0, now);
    let (post, data) = (nova.post(), nova.data.clone());
    std::thread::spawn(move || {
        let is = match sized(&wants.0, &data, LARGE) {
            Some(Got::Picture(seen)) => Is::There(Box::new(seen.fitting(wants.1.map(|it| it as f32)))),
            _ => Is::Gone,
        };
        post.send(move |n| came(n, wants, is));
    });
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
    nova.quiet::<Shots>().0.rests(now, |_| false);
    let last = nova.quiet::<Drawings>();
    if now - last.0 >= DRAWINGS {
        last.0 = now;
        stencil_diagram_view::rests();
    }
}

fn came(nova: &mut Nova, wants: Wants, is: Is) {
    let (now, weighs) = (nova.clock, if let Is::There(it) = &is { it.weighs() } else { 0 });
    nova.quiet::<Shots>().0.put(wants.clone(), is.clone(), weighs, now);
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

fn fills(doc: &mut Document, shot: NodeId, is: &Is) {
    doc.toggle_class(shot, "is-gone", matches!(is, Is::Gone));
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
        if let Some(button) = doc.closest(shot, ".part-open") {
            doc.remove_attr(button, "disabled");
        }
    }
}

fn stands_at(doc: &mut Document, both: NodeId, at: f32) {
    let at = at.clamp(0.0, 1.0);
    if let Some(it) = doc.state_mut::<Pulls>(both) {
        it.at = at;
    }
    doc.style(both).var("--at", at);
    let part = (at * 100.0).round();
    doc.set_attr(both, "aria-valuenow", part.to_string());
    doc.set_attr(both, "aria-valuetext", format!("{part}% as it was"));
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
