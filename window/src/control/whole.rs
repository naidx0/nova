//! How this computer stands beside the others of the person, in numbers, with one press for all that is missing: once,
//! as a card on the first page after this computer was paired. After that the page Connections says it.

use nova_desk::works::{self, Lack, Sum};
use nova_desk::{Desk, Over, View, words};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::{connected, links};
use crate::first::round;
use crate::nova::Nova;
use crate::pages::{self, crossing};
use crate::press::press;
use crate::start::Icon;

/// The card is still to be shown, for as long as this lies there.
const FILE: &str = "whole";

/// This computer was just paired, and the card was not closed yet.
#[derive(Default)]
pub struct Whole(bool);

impl Whole {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.0 = kept.iter().any(|it| it.0 == FILE);
    }
}

/// It came to another computer of the person just now.
pub fn begins(nova: &mut Nova) {
    nova.my::<Whole>().0 = true;
    nova.keep(FILE, Some(b"1".to_vec()));
}

fn closes(nova: &mut Nova) {
    nova.my::<Whole>().0 = false;
    nova.keep(FILE, None);
}

/// An empty page has the card. Beside the page Connections, which says the same, it has none.
pub fn on_page(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Whole>().0
        && nova.desk.thing(thing).is_none()
        && works::several(&nova.desk)
        && !pages::begins(nova, thing)
        && !connected::in_front(nova)
}

/// One sees the card right now.
pub fn in_sight(nova: &Nova) -> bool {
    nova.desk.over() == Over::Nothing && matches!(nova.desk.front(), View::New(it) if on_page(nova, it))
}

/// The card counts GitHub, too, for which else only the list asks.
pub fn turn(nova: &mut Nova) {
    if in_sight(nova) && super::lacks_github(nova) {
        links(nova, |page, d| page.connected.asks_github(d));
    }
}

/// What has to be known before the press.
pub fn first(all: &[Lack]) -> Option<String> {
    let comes: Vec<_> = all.iter().filter(|it| it.comes).map(|it| it.title.clone()).collect();
    let is = if comes.len() == 1 { "is" } else { "are" };
    (!comes.is_empty()).then(|| format!("{} {is} installed first", words::and(comes)))
}

/// What works through the other computers, in one line. With one that is away it waits.
fn through(d: &Desk, it: &Sum) -> Option<String> {
    let one = |&(at, n): &(usize, usize)| {
        let ends = if n == 1 { "s" } else { "" };
        let does = if d.absent(at).is_some() { format!("wait{ends} for") } else { format!("work{ends} through") };
        format!("{n} {does} {}", d.nick(at))
    };
    (!it.through.is_empty()).then(|| words::and(it.through.iter().map(one).collect()))
}

/// What is simply there. Only what the person has.
fn there(d: &Desk) -> Option<String> {
    let projects = d.projects().iter().any(|it| it.name != words::NO_PROJECT);
    let all = [("projects", projects), ("memory", !d.memories().is_empty())];
    let all: Vec<_> = all.into_iter().filter(|it| it.1).map(|it| it.0.to_owned()).collect();
    let needs = if all.len() == 1 && all[0] != "projects" { "needs" } else { "need" };
    let mut line = format!("{} {needs} no sign-in", words::and(all.clone()));
    line[..1].make_ascii_uppercase();
    (!all.is_empty()).then_some(line)
}

/// The passwords that the other computers have, each with its press: only what one can press, or what came just now.
pub fn over(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let mut all = crossing::lines(nova);
    all.retain(is_over);
    ui!(retain doc, at =>
        <div>
            for (n, it) in all.iter().enumerate(), key = it.road.clone() {
                <div class="whole-over">
                    <p class="whole-line" role="status">{format!("From {}: {}", it.name, it.says)}</p>
                    if let Some(next) = it.next { <button id={format!("over-{n}")} class="act" on:click={press({ let road = it.road.clone(); move |n| crossing::bring(n, &road) })}>{next}</button> }
                </div>
            }
        </div>
    )
}

fn is_over(it: &crossing::Line) -> bool {
    it.knows && (it.next.is_some() || it.came)
}

pub fn has_over(nova: &Nova) -> bool {
    crossing::lines(nova).iter().any(is_over)
}

/// On the first page of a computer that was just paired. `signs`: the page under it asks for a sign-in itself, and one at a
/// time is enough.
pub fn card(doc: &mut Document, at: NodeId, nova: &Nova, signs: bool) -> NodeId {
    let Some(sum) = super::sum(nova) else { return at };
    let d = &nova.desk;
    let goes = round::of_all(nova);
    let lines = [through(d, &sum), first(&sum.lacks).filter(|_| !goes), there(d)];
    let one = sum.lacks.first().filter(|_| sum.lacks.len() == 1);
    ui!(retain doc, at =>
        <div id="whole-card" class="whole-place whole-card" role="group" aria-label="This computer">
            <div class="whole-in">
                <div class="whole-top">
                    <p class="whole-sums digits" role="status">{sum.says()}</p>
                    if !goes && !signs && sum.lacks.len() > 1 {
                        <button id="sign-in-all" class="act main" on:click={press(round::all)}>"Sign in to all"</button>
                    } else if let Some(it) = one.filter(|_| !goes && !signs) {
                        <button id="sign-in-all" class="act main" on:click={press(round::all)}>{format!("Sign in to {}", it.title)}</button>
                    }
                    <button id="whole-close" class="icon" title="Close" aria-label="Close" on:click={press(closes)}><i:x/></button>
                </div>
                <div>{|doc: &mut Document, at| over(doc, at, nova)}</div>
                if goes { {|doc: &mut Document, at| round::draw(doc, at, nova)} }
                for line in lines.iter().flatten(), key = line.clone() { <p class="whole-line">{line}</p> }
            </div>
        </div>
    )
}
