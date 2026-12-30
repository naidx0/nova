//! Something of the Inbox in the hand: a letter, a ticket, a question of an agent, or several of them. It moves nowhere. Where
//! it is let go it is given: into the box of a talk, where it lies until the person sends, or to its own page beside or as a
//! tab. How it is held is in `moving`.

use std::collections::HashMap;
use std::rc::Rc;

use nova_desk::notice::About;
use nova_desk::{Hold, Onto, Show, Side, View};
use nova_model::brain::Kind as Came;
use nova_model::{How, Kind, Letter, MAIL, Ms, PersonId, ThingId, rooms::May};
use stencil_kit::MenuItem;
use stencil_math::Vec2;
use stencil_ui::{Document, NodeId, ui};

use crate::areas::Area;
use crate::control::came;
use crate::find;
use crate::float::Under;
use crate::glide;
use crate::left::{self, change::guest};
use crate::moving::{self, Box4};
use crate::news::News;
use crate::nova::Nova;
use crate::pages;
use crate::press::{drawn_in, item, press};
use crate::reach;
use crate::rooms;
use crate::start::Icon;

/// A fifth of a pane at its edge is beside it, but no less and no more than this.
const EDGE: (f32, f32) = (80.0, 160.0);
/// Held still over a session for so long, in seconds, one is in it and goes on pulling.
const OPENS: f64 = 0.6;
const LATELY: usize = 8;
const ASKS: &str = "Who will see it";

/// What is in the hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub of: Vec<About>,
    /// As they were when the hand took them: their lines can go meanwhile.
    pub letters: Vec<Letter>,
    /// Of the first, and how many more there are.
    pub name: String,
}

impl Given {
    pub fn new(nova: &Nova, of: Vec<About>) -> Option<Self> {
        // What went away meanwhile is not in the hand, and what has no words cannot be given.
        let (of, letters): (Vec<_>, Vec<_>) =
            of.into_iter().filter_map(|it| Some((it, nova.desk.letter_of(it)?))).unzip();
        let first = letters.first()?.says.clone();
        let name = if let more @ 1.. = of.len() - 1 { format!("{first} and {more} more") } else { first };
        Some(Self { of, letters, name })
    }
}

/// What is under the hand, by what is drawn there.
#[derive(Clone, Debug)]
pub enum Below {
    Box(ThingId, Box4),
    Pane(u64, f32, Box4),
    Line(ThingId, Box4),
    Group(String, Box4),
    /// The button that begins something new, and that of Nova.
    New(Box4),
    Nova(Box4),
    Tabs(Box4),
}

/// Where it goes when it is let go now.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Box(ThingId),
    /// The box of a session in the list. One stays where one is.
    Line(ThingId),
    Beside(u64, Side),
    Tab,
    New(Option<String>),
}

/// Over what it is, what is said there, and where the light is.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    pub to: To,
    pub says: String,
    pub light: Box4,
    /// Its corners are those of what is under it.
    pub like: &'static str,
    /// Since when it is there.
    since: f64,
}

pub fn under(doc: &mut Document, (x, y): (f32, f32)) -> Option<Below> {
    let hit = doc.hit_test(x, y)?;
    let find = |doc: &mut Document, what: &str| {
        let node = doc.closest(hit, what)?;
        let id = doc.attr(node, "id").and_then(|it| Some(it.text()?.to_string())).unwrap_or_default();
        let r = doc.rect(node).raw();
        Some((id, [r.x, r.y, r.w, r.h]))
    };
    let thing = |id: &str| id.split_once('-').and_then(|it| it.1.parse().ok());
    if let Some((id, r)) = find(doc, ".box") {
        return thing(&id).map(|it| Below::Box(it, r));
    }
    if let Some((_, r)) = find(doc, "#new-tab") {
        return Some(Below::New(r));
    }
    if let Some((_, r)) = find(doc, "#nova, #face") {
        return Some(Below::Nova(r));
    }
    if let Some((_, r)) = find(doc, "#tabs") {
        return Some(Below::Tabs(r));
    }
    if let Some((id, r)) = find(doc, ".pane") {
        return Some(Below::Pane(id.strip_prefix("pane-")?.parse().ok()?, x - r[0], r));
    }
    if let Some((id, r)) = find(doc, ".group") {
        return Some(Below::Group(id.strip_prefix("group-")?.into(), r));
    }
    let (_, r) = find(doc, ".line")?;
    let line = doc.closest(hit, ".line").and_then(|it| drawn_in(doc, it, ".what"))?;
    let id = doc.attr(line, "id")?.text()?.to_string();
    thing(&id).map(|it| Below::Line(it, r))
}

/// A talk with a box into which the person can write.
pub fn takes(nova: &Nova, thing: ThingId) -> bool {
    let talk = match nova.desk.thing(thing) {
        Some(it) => matches!(it.kind, Kind::Thread { .. }) && !it.inside || nova.desk.nova() == Some(thing),
        None => !pages::begins(nova, thing),
    };
    // Only words go into the room of somebody else, and what came to the person is theirs.
    talk && !guest(nova, thing) && nova.desk.room(thing).is_none_or(|room| room.may() != May::Read)
}

/// It can go while one holds something over it, also at another computer. A new tab is no session yet.
fn is_there(nova: &Nova, thing: ThingId) -> bool {
    let new = |tab: &nova_desk::Tab| tab.panes().iter().any(|it| it.view == View::New(thing));
    nova.desk.thing(thing).is_some() || nova.desk.nova() == Some(thing) || nova.desk.tab().is_some_and(new)
}

/// A tab, a pane or a session over the box of a talk: it lies there as a chip, and stays where it is.
pub fn names(nova: &Nova, hold: Hold, thing: ThingId) -> Option<String> {
    let it = moving::view(nova, hold)?.thing()?;
    // In a room it is shared, with a question of its own.
    let may = rooms::of(nova, thing).is_none() && takes(nova, thing) && nova.desk.chip_of(thing, it).is_some();
    may.then(|| says(nova, thing))
}

pub fn onto_box(nova: &mut Nova, hold: Hold, thing: ThingId, plate: Vec2) {
    let Some(it) = moving::view(nova, hold).and_then(View::thing) else { return };
    let had = nova.desk.paper(thing).files.len();
    nova.act(|d| d.add_chip(thing, it));
    let new = nova.desk.paper(thing).files.iter().skip(had).cloned().collect();
    arrives(nova, thing, new, Some(plate));
    if nova.desk.nova() == Some(thing) {
        nova.focus_on(crate::nova::box_id(thing), Some(usize::MAX));
    } else {
        nova.focus_box();
    }
}

fn says(nova: &Nova, thing: ThingId) -> String {
    if nova.desk.nova() == Some(thing) {
        return "Give to Nova".into();
    }
    let name = nova.desk.thing(thing).map(|it| it.name.clone());
    name.map_or_else(|| "Add to the new session".into(), |name| format!("Add to \"{name}\""))
}

/// Of one alone, when it has a page of its own.
fn page_of(nova: &Nova, given: &Given) -> Option<String> {
    let [of] = given.of[..] else { return None };
    nova.desk.place_outside(of)?.url
}

pub fn over(nova: &Nova, given: &Given, at: &Below, was: Option<&Over>) -> Option<Over> {
    let boxes = |thing: ThingId, light: Box4| takes(nova, thing).then(|| (To::Box(thing), says(nova, thing), light));
    let (to, says, light) = match at {
        Below::Box(thing, r) => boxes(*thing, *r)?,
        Below::Nova(r) => boxes(nova.desk.nova()?, *r)?,
        Below::New(r) => (To::New(None), "New session".into(), *r),
        Below::Line(thing, r) => (To::Line(takes(nova, *thing).then_some(*thing)?), says(nova, *thing), *r),
        Below::Group(name, r) => (To::New(Some(name.clone())), format!("New session in {name}"), *r),
        Below::Tabs(r) => page_of(nova, given).map(|_| (To::Tab, "Open as a tab".into(), *r))?,
        Below::Pane(id, x, r) => {
            let part = nova.larger();
            let edge = (r[2] * 0.2).clamp(EDGE.0 * part, EDGE.1 * part);
            let side = if *x < edge {
                Some(Side::Left)
            } else if *x > r[2] - edge {
                Some(Side::Right)
            } else {
                None
            };
            let half = |side| [if side == Side::Left { r[0] } else { r[0] + r[2] / 2.0 }, r[1], r[2] / 2.0, r[3]];
            match side.filter(|_| page_of(nova, given).is_some()) {
                Some(side) => (To::Beside(*id, side), "Open beside".into(), half(side)),
                None => {
                    let pane = nova.desk.tab()?.panes().iter().find(|it| it.id == *id)?.view;
                    let (View::Thing(thing) | View::New(thing)) = pane else { return None };
                    boxes(thing, *r)?
                }
            }
        }
    };
    let since = was.filter(|it| it.to == to).map_or(nova.clock, |it| it.since);
    let like = match at {
        Below::Box(..) => "lands gives-light in-give",
        Below::Pane(..) => "lands gives-light in-pane",
        _ => "lands gives-light over-row",
    };
    Some(Over { to, says, light, like, since })
}

/// Held still over a session it opens, and one goes on pulling there. Gives when, or that it did.
pub fn opens(nova: &mut Nova, over: &Over) -> Result<(), f64> {
    let To::Line(thing) = over.to else { return Err(f64::MAX) };
    if !is_there(nova, thing) {
        return Err(f64::MAX);
    }
    let at = over.since + OPENS;
    if nova.clock < at {
        return Err(at);
    }
    nova.act(|d| d.visit(View::Thing(thing)));
    Ok(())
}

/// It was let go there, with its plate here. False when there is nobody to take it any more.
pub fn lets_go(nova: &mut Nova, given: &Rc<Given>, to: To, plate: Vec2) -> bool {
    if let To::Box(thing) | To::Line(thing) = to
        && !is_there(nova, thing)
    {
        nova.tell("That session is not there any more.");
        return false;
    }
    nova.my::<Plate>().0 = Some(plate);
    lands(nova, given, to);
    nova.my::<Plate>().0 = None;
    true
}

pub fn lands(nova: &mut Nova, given: &Rc<Given>, to: To) {
    match to {
        To::Box(thing) => into(nova, given, thing, true),
        To::Line(thing) => into(nova, given, thing, false),
        To::New(group) => {
            let project = group.as_ref().and_then(|name| {
                (0..).map_while(|at| nova.desk.group(at)).find(|it| it.name == *name && !it.own)?.project
            });
            left::begin(nova, project, group.filter(|_| project.is_none()));
            if let View::New(thing) = nova.desk.front() {
                into(nova, given, thing, true);
            }
        }
        To::Tab => _ = given.of.first().is_some_and(|of| nova.act(|d| d.go_there(*of))),
        To::Beside(pane, side) => {
            let (Some(of), Some(was)) = (given.of.first(), nova.desk.tab().map(|it| it.id)) else { return };
            nova.act(|d| {
                d.go_there(*of);
                let new = d.front().thing();
                d.go_tab(was);
                if let Some(new) = new {
                    d.put_down(Hold::Thing(new), Onto::Pane(pane, side));
                }
            });
        }
    }
}

/// Where the plate of it was when it was let go, for the chip that it becomes.
#[derive(Default)]
struct Plate(Option<Vec2>);

/// The name of this chip in the box of this talk.
pub fn lies(thing: ThingId, file: &str) -> String {
    let what = Letter::of(file).map_or_else(|| file.to_owned(), |it| it.about);
    format!("lies-{thing}-{what}")
}

/// What was let go is the chip now: that comes from there to its place.
fn arrives(nova: &mut Nova, thing: ThingId, files: Vec<String>, from: Option<Vec2>) {
    let Some(from) = from else { return };
    nova.later(move |doc, _| {
        if doc.reduced_motion {
            return;
        }
        for file in files {
            let Some(it) = doc.get_element_by_id(&lies(thing, &file)) else { continue };
            let r = doc.rect(it).raw();
            glide::goes(doc, it, from - Vec2::new(r.x, r.y), glide::SLIDES);
        }
    });
}

/// To whom the person said that they may see what lies in a box, by the box and what it is. Not kept: after a new start it is
/// asked again.
#[derive(Default)]
struct Shown(HashMap<(ThingId, String), Vec<PersonId>>);

/// The others who are in it now.
fn others(nova: &Nova, thing: ThingId) -> Vec<PersonId> {
    let Some(room) = rooms::of(nova, thing) else { return vec![] };
    let all = room.guests.iter().map(|it| it.who.id).chain([room.owner.id]);
    all.filter(|it| *it != room.me.unwrap_or(room.owner.id)).collect()
}

fn letters(nova: &Nova, thing: ThingId) -> Vec<Letter> {
    nova.desk.paper(thing).files.iter().filter_map(|it| Letter::of(it)).collect()
}

/// With others in it first who that is: what came to the person is not for them until the person says so.
fn into(nova: &mut Nova, given: &Rc<Given>, thing: ThingId, goes: bool) {
    if others(nova, thing).is_empty() {
        return puts(nova, given, thing, goes);
    }
    let given = Rc::clone(given);
    let name = given.name.clone();
    asks(nova, thing, name, move |n| puts(n, &given, thing, goes));
}

/// Somebody is in this talk now who was not when a letter was put into its box, so it is asked before that goes. True when
/// it does not go yet. `how`: as it was to go.
pub fn holds(nova: &mut Nova, thing: ThingId, how: Option<How>) -> bool {
    let now = others(nova, thing);
    let shown = &nova.see::<Shown>().0;
    let knows =
        |it: &Letter| shown.get(&(thing, it.about.clone())).is_some_and(|of| now.iter().all(|it| of.contains(it)));
    let mut new = letters(nova, thing).into_iter().filter(|it| !knows(it));
    let Some(first) = new.next().filter(|_| !now.is_empty()) else { return false };
    let more = new.count();
    let name = if more > 0 { format!("{} and {more} more", first.says) } else { first.says };
    asks(nova, thing, name, move |n| {
        says_yes(n, thing);
        crate::talk::send_as(n, thing, None, how);
    });
    true
}

fn asks(nova: &mut Nova, thing: ThingId, name: String, yes: impl Fn(&mut Nova) + 'static) {
    let yes: Rc<dyn Fn(&mut Nova)> = Rc::new(yes);
    nova.sheet(Under::Window, ASKS, move |_, at, nova| {
        let of = others(nova, thing);
        Box::new(Asks { at, name: name.clone(), thing, of, yes: Rc::clone(&yes) })
    });
}

fn says_yes(nova: &mut Nova, thing: ThingId) {
    let of = others(nova, thing);
    let all = letters(nova, thing);
    nova.my::<Shown>().0.extend(all.into_iter().map(|it| ((thing, it.about), of.clone())));
}

fn puts(nova: &mut Nova, given: &Given, thing: ThingId, goes: bool) {
    let had = nova.desk.paper(thing).files.len();
    nova.act(|d| d.add_letters(thing, &given.letters));
    says_yes(nova, thing);
    if goes {
        let new = nova.desk.paper(thing).files.iter().skip(had).cloned().collect();
        let from = nova.see::<Plate>().0;
        arrives(nova, thing, new, from);
    }
    if goes && nova.desk.nova() == Some(thing) {
        reach::show(nova);
        nova.focus_on(crate::nova::box_id(thing), Some(usize::MAX));
    } else if goes {
        // It can come from the Inbox at the side of that talk, and then that one is in front.
        if nova.desk.front() == View::Inbox(thing) {
            nova.act(|d| d.go(View::Thing(thing)));
        }
        nova.focus_box();
    } else {
        nova.tell(format!("Added to \"{}\".", nova.desk.thing(thing).map_or("", |it| &it.name)));
    }
}

struct Asks {
    at: NodeId,
    /// The first of them, and how many more.
    name: String,
    thing: ThingId,
    /// Who is named in it. Whoever comes in meanwhile is not, and then the yes is for nobody.
    of: Vec<PersonId>,
    yes: Rc<dyn Fn(&mut Nova)>,
}

impl Area for Asks {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::List | Show::Thing(_))) {
            return;
        }
        self.of = others(nova, self.thing);
        let (thing, of, yes) = (self.thing, self.of.clone(), Rc::clone(&self.yes));
        let who = rooms::of(nova, thing).map_or_else(|| "whoever comes in".into(), rooms::names);
        let says = move |n: &mut Nova| {
            // Somebody came in since it was read, and this is drawn again with their name.
            if others(n, thing) == of {
                n.shut();
                yes(n);
            }
        };
        ui!(retain doc, self.at =>
            <div class="deletes">
                <p>{format!("Show \"{}\" to {who}?", self.name)}</p>
                <div class="answers two">
                    <button id="gives-yes" class="act pill main" on:click={press(says)}>"Show"</button>
                    <button id="gives-no" class="act pill" on:click={press(Nova::shut)}>"Leave"</button>
                </div>
            </div>
        );
    }
}

/// The same without a mouse: the last sessions, a new one, Nova, and every other by its name.
pub fn chooses(nova: &mut Nova, of: Vec<About>, under: Under) {
    let Some(given) = Given::new(nova, of).map(Rc::new) else { return };
    let mut all: Vec<(Ms, ThingId, String)> = nova
        .desk
        .awake()
        .filter(|it| nova.desk.nova() != Some(it.id) && takes(nova, it.id))
        .map(|it| (it.touched, it.id, it.name.clone()))
        .collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.0));
    let one = |icon: Icon, name: String, to: To| -> MenuItem {
        let given = Rc::clone(&given);
        item(icon, name, move |n: &mut Nova| lands(n, &given, to.clone()))
    };
    let mut lines = vec![one(Icon::MessageSquare, "New session".into(), To::New(None))];
    lines.extend(all.into_iter().take(LATELY).map(|(_, id, name)| one(Icon::MessageSquare, name, To::Line(id))));
    if let Some(own) = nova.desk.nova().filter(|it| takes(nova, *it)) {
        lines.push(one(Icon::MessageSquare, "Nova".into(), To::Box(own)));
    }
    lines.push(item(Icon::Search, "Search sessions", move |n: &mut Nova| find::gives(n, Rc::clone(&given))));
    nova.menu(under, "Add to chat", lines);
}

/// The sign of its source, by its key.
pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova, feed: &str) -> NodeId {
    if feed.is_empty() {
        return ui!(retain doc, at => <span class="logo"><i:{Icon::Cell}/></span>);
    }
    let of = nova.desk.came().feed(feed);
    let kind = of.map_or(if feed == MAIL { Came::Mail } else { Came::Service }, |it| it.kind);
    came::logo(doc, at, feed, kind, of.map_or("", |it| &it.name))
}

/// How it lies in the box, when there is something to say about that.
pub fn state(nova: &Nova, it: &Letter) -> Option<String> {
    use nova_desk::went::Lies;
    match nova.desk.lies(it) {
        Lies::Here | Lies::Comes => None,
        Lies::Cut => Some("Only the last of it".into()),
        Lies::Away(name) => Some(format!("{name} is away")),
        Lies::Gone => Some("Not in the Inbox any more".into()),
    }
}
