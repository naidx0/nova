//! How this computer stands beside the others of the person, in numbers, with one press for all that is missing: on top of
//! the three groups, and once as a card on the first page after this computer was paired.

use nova_desk::works::{self, Sum};
use nova_desk::{Desk, Over, View, words};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::{Page, change, connected, skills};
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

/// An empty page has the card. Behind the list, which says the same, it has none.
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
        change(nova, |page, d| page.connected.asks_github(d));
    }
}

/// What has to be known before the press.
fn first(it: &Sum) -> Option<String> {
    let comes: Vec<_> = it.lacks.iter().filter(|it| it.comes).map(|it| it.title.clone()).collect();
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
fn there(d: &Desk, skills: bool) -> Option<String> {
    let projects = d.projects().iter().any(|it| it.name != words::NO_PROJECT);
    let all = [("projects", projects), ("skills", skills), ("memory", !d.memories().is_empty())];
    let all: Vec<_> = all.into_iter().filter(|it| it.1).map(|it| it.0.to_owned()).collect();
    let needs = if all.len() == 1 && all[0] != "projects" && all[0] != "skills" { "needs" } else { "need" };
    let mut line = format!("{} {needs} no sign-in", words::and(all.clone()));
    line[..1].make_ascii_uppercase();
    (!all.is_empty()).then_some(line)
}

fn whole(doc: &mut Document, at: NodeId, nova: &Nova, sum: &Sum, page: Option<&Page>) -> NodeId {
    let d = &nova.desk;
    let goes = round::of_all(nova);
    let many = page.map_or(0, |it| it.skills.many());
    let open = page.is_some_and(|it| it.skills.open());
    let lines = [through(d, sum), first(sum).filter(|_| !goes), there(d, many > 0)];
    // In the list one alone has its button in its row.
    let one = sum.lacks.first().filter(|_| sum.lacks.len() == 1 && page.is_none());
    // Only what one can press, or what came just now.
    let mut over = crossing::lines(nova);
    over.retain(|it| it.knows && (it.next.is_some() || it.came));
    ui!(retain doc, at =>
        <div class="whole-in">
            <div class="whole-top">
                <p class="whole-sums digits" role="status">{sum.says()}</p>
                if !goes && sum.lacks.len() > 1 {
                    <button id="sign-in-all" class="act main" on:click={press(round::all)}>"Sign in to all"</button>
                } else if let Some(it) = one.filter(|_| !goes) {
                    <button id="sign-in-all" class="act main" on:click={press(round::all)}>{format!("Sign in to {}", it.title)}</button>
                }
                if page.is_none() { <button id="whole-close" class="icon" title="Close" aria-label="Close" on:click={press(closes)}><i:x/></button> }
            </div>
            for (n, it) in over.iter().enumerate(), key = it.road.clone() {
                <div class="whole-over">
                    <p class="whole-line" role="status">{format!("From {}: {}", it.name, it.says)}</p>
                    if let Some(next) = it.next { <button id={format!("over-{n}")} class="act" on:click={press({ let road = it.road.clone(); move |n| crossing::bring(n, &road) })}>{next}</button> }
                </div>
            }
            if goes { {|doc: &mut Document, at| round::draw(doc, at, nova)} }
            for line in lines.iter().flatten(), key = line.clone() { <p class="whole-line">{line}</p> }
            if many > 0 {
                <button id="skills-show" class="act bare need-quiet" aria-expanded={if open { "true" } else { "false" }} on:click={press(move |n| change(n, |page, _| page.skills.opens(!open)))}>
                    {if open { "Hide skills".into() } else { format!("Show {}", words::many(many, "skill", "skills")) }}</button>
            }
        </div>
    )
}

/// On top of the three groups, and the skills behind their one line.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let Some(sum) = page.connected.sum(&nova.desk) else { return at };
    ui!(retain doc, at =>
        <div>
            <div id="whole" class="whole-place">{|doc: &mut Document, at| whole(doc, at, nova, &sum, Some(page))}</div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, page.skills.open(), |doc, at| ui!(retain doc, at => <div id="whole-skills">
                for skill in page.skills.shown().iter(), key = skill.id() {
                    <div>{|doc: &mut Document, at| skills::row(doc, at, &nova.desk, page, skill)}</div>
                }
            </div>))}
            // Also why there are none.
            if page.skills.open() || page.skills.many() == 0 { <div>{|doc: &mut Document, at| skills::ends(doc, at, &nova.desk, page)}</div> }
        </div>
    )
}

/// On the first page of a computer that was just paired.
pub fn card(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let Some(sum) = super::sum(nova) else { return at };
    ui!(retain doc, at =>
        <div id="whole-card" class="whole-place whole-card" role="group" aria-label="This computer">{|doc: &mut Document, at| whole(doc, at, nova, &sum, None)}</div>
    )
}
