//! What is offered for a new page under the box of a new tab: the sites used most, what runs on this computer, pages that were
//! closed lately, and while one types what fits.

use std::borrow::Cow;

use nova_desk::{Absent, Entry, View, words};
use nova_model::{Kind, Ms, Profile, Thing, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::hits::{self, Hit, Is};
use super::icon::shows;
use super::known::bare;
use super::ports::Asked;
use super::{Web, seen, web};
use crate::marks::listed;
use crate::nova::{Nova, now};
use crate::press::{Press, opens};
use crate::start::Icon;
use crate::{clock, signs};

pub const HINT: &str = "Address, or words to look for";
/// Seconds until it looks again what runs here, and when nobody touched the window for a while. On a Mac each look starts a program.
const LOOKS: f64 = 3.0;
const RESTS: f64 = 60.0;
const ALREADY: &str = "Open already, go there";
/// So many pages are offered below the box of a new tab.
const OFFERS: usize = 4;

/// What runs here, and when that was looked at.
#[derive(Default)]
pub struct Here {
    pub(super) all: Asked,
    looks: bool,
    pub(super) looked: Option<f64>,
}

/// Everything there is to choose, in the order in which it stands there.
pub fn all(nova: &Nova, thing: ThingId) -> Vec<Hit> {
    let web = seen(nova);
    let typed = nova.desk.paper(thing).text;
    let mut all = hits::hits(typed, &web.known, &web.here.all, &nova.desk, now(), None);
    // In the half of a split it would be torn out of its tab, so there it is only offered.
    if !typed.trim().is_empty() && is_alone(nova, thing) && nova.desk.in_a_tab().is_none() {
        let at = |t: &Thing| match &t.kind {
            Kind::Page { url, .. } => Some(super::page(nova, t.id).map_or(&**url, |it| &*it.address).to_owned()),
            _ => None,
        };
        hits::already(&mut all, &nova.desk, at);
    }
    all
}

fn is_alone(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.tab().is_some_and(|t| t.views() == [View::New(thing)])
}

pub fn takes(nova: &mut Nova, thing: ThingId, hit: Hit) {
    let alone = is_alone(nova, thing);
    match hit.is {
        _ if nova.desk.in_a_tab().is_some() => {
            nova.act(|d| d.typed(thing, ""));
            nova.act(|d| d.page_as_tab(thing, Kind::Page { url: hit.address, profile: Profile::Mine }, &hit.name));
        }
        // The very page comes back, with its place among the sessions.
        Is::Closed(page) if alone => nova.act(|d| d.go(View::Thing(page))),
        // Into the half of a split it comes itself.
        Is::Open(page) if !alone => {
            nova.act(|d| d.typed(thing, ""));
            nova.act(|d| d.finds_into(thing, page));
        }
        Is::Open(page) | Is::There(page) => {
            let empty = nova.desk.tab().map(|t| t.id);
            nova.act(|d| {
                d.typed(thing, "");
                d.go(View::Thing(page));
                empty.into_iter().for_each(|tab| d.close_tab(tab));
            });
        }
        _ => {
            nova.act(|d| d.typed(thing, ""));
            nova.act(|d| d.start(thing, Kind::Page { url: hit.address, profile: Profile::Mine }, &hit.name));
        }
    }
    nova.focus_box();
}

/// Looks again now and then what runs here, as long as somebody sees it.
pub fn look_here(nova: &mut Nova) -> Option<f64> {
    let here = &seen(nova).here;
    if here.looks || nova.unseen || nova.window.is_none() {
        return None;
    }
    let next = here.looked.map_or(0.0, |at| at + if nova.rests { RESTS } else { LOOKS });
    if nova.clock < next {
        return Some(next);
    }
    let (before, post) = (here.all.clone(), nova.post());
    nova.quiet::<Web>().here.looks = true;
    std::thread::spawn(move || {
        let all = before.look();
        post.send(move |n: &mut Nova| looked(n, all));
    });
    None
}

/// Only what runs since then, or no more, is drawn.
fn looked(nova: &mut Nova, all: Asked) {
    let looked = Some(nova.clock);
    let same = seen(nova).here.all.all() == all.all();
    let web = if same { nova.quiet() } else { web(nova) };
    web.here = Here { all, looks: false, looked };
}

/// The pages one could mean with what is typed for a new tab: one word that is an address or begins like something known.
/// Words are for an agent, so nothing is offered for them.
pub fn fits(nova: &Nova, thing: ThingId) -> Vec<Hit> {
    let typed = nova.desk.paper(thing).text.trim();
    if typed.chars().count() < 2 || typed.contains(char::is_whitespace) {
        return vec![];
    }
    all(nova, thing)
        .into_iter()
        .filter(|hit| hit.is != Is::Look && !(hit.is == Is::Named && super::names::is_word(typed)))
        .take(OFFERS)
        .collect()
}

/// What is typed there, looked for on the web.
pub fn look(nova: &Nova, typed: &str) -> Option<Hit> {
    nova.desk.search(typed).map(|(address, name)| Hit { is: Is::Look, address, name })
}

/// A line for one. `key`: what brings it, where that is said.
pub fn offer(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    thing: ThingId,
    hit: &Hit,
    chosen: bool,
    key: &str,
) -> NodeId {
    let to = hit.clone();
    let comes = |page| nova.desk.offered(thing).iter().any(|it| it.main == View::Thing(page));
    let there = if matches!(hit.is, Is::Open(page) if comes(page)) { "Bring that tab here" } else { "Go to that tab" };
    line(doc, at, nova, hit, there, chosen, key, opens(move |n| takes(n, thing, to.clone())))
}

/// The same line for whatever a press on it does.
pub fn row(doc: &mut Document, at: NodeId, nova: &Nova, hit: &Hit, chosen: bool, key: &str, does: Press) -> NodeId {
    line(doc, at, nova, hit, "Go to that tab", chosen, key, does)
}

#[allow(clippy::too_many_arguments)]
fn line(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    hit: &Hit,
    there: &str,
    chosen: bool,
    key: &str,
    does: Press,
) -> NodeId {
    let address = bare(&hit.address);
    let with = nova.desk.searches().0;
    let twice = format!("{ALREADY}. {} opens it again", crate::keys::here("Ctrl Enter"));
    let (first, second) = match hit.is {
        Is::Look => (format!("Search {with}"), &*hit.name),
        Is::Typed => (format!("Open {address}"), ""),
        Is::Open(_) => (hit.name.clone(), there),
        Is::There(_) if chosen => (hit.name.clone(), &*twice),
        Is::There(_) => (hit.name.clone(), ALREADY),
        _ => (hit.name.clone(), address),
    };
    // What says the same twice says it once.
    let second = if second == first { "" } else { second };
    leads(doc, at, chosen, |doc, at| picture(doc, at, nova, hit), [&first, second], End::says(key), does)
}

/// A line that leads somewhere: its picture, what it is, quiet behind that what else, and at its end a key or a time.
pub fn leads(
    doc: &mut Document,
    at: NodeId,
    lit: bool,
    picture: impl FnOnce(&mut Document, NodeId) -> NodeId,
    [first, second]: [&str; 2],
    end: End,
    does: Press,
) -> NodeId {
    let (holds, since, end) =
        if let End::Runs(holds, since, last) = end { (holds, since, *last) } else { (None, None, end) };
    let word = if let End::Says(it) = &end { Some(&**it) } else { None };
    let (none, key) = (word == Some(""), matches!(word, Some("Enter" | "Tab" | "Down")));
    ui!(retain doc, at =>
        <button class="goes" class:at={lit} aria-label={listed(&[first, second, holds.as_deref().unwrap_or_default()])} on:click={Press::clone(&does)}>
            {|doc: &mut Document, at| picture(doc, at)}
            <span class="fades goes-first">{first}</span>
            <span class="fades goes-second">{second}</span>
            if let Some(holds) = &holds { <span class="goes-holds digits">{holds}</span> }
            if let Some(since) = since { <span class="goes-for digits">{|doc: &mut Document, at| clock::brief(doc, at, since)}</span> }
            if !none { <span class="goes-when digits" class:goes-key={key}>{|doc: &mut Document, at| end.clone().draw(doc, at)}</span> }
        </button>
    )
}

/// What stands at the end of such a line.
#[derive(Clone)]
pub enum End<'a> {
    /// A key, a word, or nothing.
    Says(Cow<'a, str>),
    /// How long ago that was.
    Ago(Ms),
    /// The words for it until then, and the word for its sign when that is over.
    Until(Ms, String),
    /// Its computer is away.
    Gone(Absent),
    /// Of what runs: how much it holds, since when when that does not stand at the end, and what does.
    Runs(Option<String>, Option<Ms>, Box<Self>),
}

impl<'a> End<'a> {
    pub fn says(it: impl Into<Cow<'a, str>>) -> Self {
        Self::Says(it.into())
    }

    /// Of a session: until when it stands at its limit, that its computer is away, or when something came last.
    pub fn of(it: &Entry) -> Self {
        match (&it.until, &it.limit) {
            (Some((until, says)), _) => Self::Until(*until, says.clone()),
            (None, Some(limit)) => Self::says(limit.clone()),
            _ if it.seen.is_some() => match &it.absent {
                Some(who) if !who.engine => Self::Gone(who.clone()),
                _ => Self::says(words::AWAY),
            },
            _ => Self::Ago(it.touched),
        }
    }

    pub fn draw(self, doc: &mut Document, at: NodeId) -> NodeId {
        match self {
            Self::Says(it) => ui!(retain doc, at => <span>{&*it}</span>),
            Self::Ago(then) => clock::brief(doc, at, then),
            Self::Until(then, says) => clock::tells(doc, at, then, move |ms| words::limit(ms, &says)),
            Self::Gone(who) => signs::gone(doc, at, &who, true),
            Self::Runs(.., last) => last.draw(doc, at),
        }
    }

    /// What it says in this moment, for who hears it once.
    pub fn once(self) -> String {
        match self {
            Self::Says(it) => it.into_owned(),
            Self::Ago(then) => {
                let ms = now() - then;
                words::ago(ms)
            }
            Self::Until(then, says) => {
                let ms = now() - then;
                words::limit(ms, &says)
            }
            Self::Gone(who) => who.tells(now() - who.seen),
            Self::Runs(.., last) => last.once(),
        }
    }

    /// It is heard behind these words, and in the words that stand there.
    pub fn names(self, doc: &mut Document, node: NodeId, before: String) {
        let (then, says): (Ms, Box<dyn Fn(Ms) -> String>) = match self {
            Self::Says(it) => return doc.set_attr(node, "aria-label", listed(&[&before, &it])),
            Self::Ago(then) => (then, Box::new(words::ago)),
            Self::Until(then, says) => (then, Box::new(move |ms| words::limit(ms, &says))),
            Self::Gone(who) => (who.seen, Box::new(move |ms| who.tells(ms))),
            Self::Runs(.., last) => return last.names(doc, node, before),
        };
        clock::names(doc, node, "aria-label", then, move |ms| listed(&[&before, &says(ms)]));
    }
}

/// The site's own picture, or one for its kind.
fn picture(doc: &mut Document, at: NodeId, nova: &Nova, hit: &Hit) -> NodeId {
    let drawn = crate::vault::icon_at(&hit.address);
    let known = drawn.as_ref().or_else(|| seen(nova).known.icon(&hit.address));
    let (kind, icon) = match hit.is {
        Is::Look => (Icon::Search, None),
        Is::Runs => (Icon::Terminal, known),
        _ => (Icon::Globe, known),
    };
    let mut place = NodeId::default();
    let node = ui!(retain doc, at =>
        <span class="goes-picture">
            if icon.is_some() { <i ref={&mut place} class="site-icon"></i> } else { <i:{kind}/> }
        </span>
    );
    if let Some(icon) = icon {
        shows(doc, place, icon);
    }
    node
}

/// Whether something in this page needs the person: what a site asks, and what its agent cannot do itself. In a tab that
/// nobody looks at neither would ever be seen.
pub fn needs_me(nova: &Nova, thing: ThingId) -> bool {
    super::wishes::asks(nova, thing) || super::page(nova, thing).is_some_and(super::hand::wants_me)
}

/// It is on its way, and nothing of it is there yet.
fn comes(nova: &Nova, thing: ThingId) -> bool {
    let web = seen(nova);
    web.trouble.is_none() && super::page(nova, thing).is_some_and(|it| it.loading && it.trouble.is_none() && !it.sleeps)
}

/// The site's own picture of an open page, when it said one.
pub fn icon(nova: &Nova, thing: Option<ThingId>) -> Option<&super::Pixels> {
    // One that sleeps since the last time was not loaded yet, but its site is known.
    match thing.and_then(|it| super::page(nova, it)) {
        Some(page) if !page.address.is_empty() => {
            page.icon.as_ref().or_else(|| seen(nova).known.icon(&page.address).filter(|_| page.loading))
        }
        _ => thing
            .and_then(|it| super::address_of(nova, it))
            .filter(|(_, whose)| *whose == Profile::Mine)
            .and_then(|(it, _)| seen(nova).known.icon(it)),
    }
}

/// What stands before the name of an open page: the site's own picture, or the globe until it said one, and in their place
/// that something in it needs the person.
pub fn mark(doc: &mut Document, at: NodeId, nova: &Nova, thing: Option<ThingId>, calls: bool) -> NodeId {
    let calls = calls || thing.is_some_and(|it| needs_me(nova, it));
    let node = if let Some(icon) = icon(nova, thing).filter(|_| !calls) {
        site(doc, at, icon)
    } else {
        // Where a service asks for the Allow there is a page and no thing.
        let kind = thing.map_or(Icon::Globe, |it| crate::marks::of(nova, Some(it)));
        crate::marks::what(doc, at, kind, calls)
    };
    doc.toggle_class(node, "comes", !calls && thing.is_some_and(|it| comes(nova, it)));
    node
}

/// The picture of a site where its name is.
pub fn site(doc: &mut Document, at: NodeId, icon: &super::Pixels) -> NodeId {
    let mut place = NodeId::default();
    let node = ui!(retain doc, at =>
        <span class="mark"><i ref={&mut place} class="site-mark"></i></span>
    );
    shows(doc, place, icon);
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Screen;
    #[cfg(target_os = "linux")]
    use {
        nova_desk::Strip,
        stencil_ui::{InputEvent, Modifiers, Pointer},
    };

    #[test]
    fn a_look_that_finds_nothing_new_draws_nothing() {
        let mut s = Screen::new();
        let n = &mut s.window.nova;
        n.take_news();
        looked(n, Asked::default());
        assert!(n.take_news().is_empty(), "the same runs as before");
        looked(n, Asked::with(4100, "Shop"));
        assert!(!n.take_news().is_empty(), "it is offered");
        looked(n, Asked::with(4100, "Shop"));
        assert!(n.take_news().is_empty(), "it is offered already");
    }

    /// On a Mac a program starts for each of these looks. It was one every three seconds, day and night.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_page_that_nobody_touches_looks_seldom_what_runs_here_and_at_once_with_the_first_move() {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        // Without one nobody looks.
        s.window.nova.window = Some(1);
        s.window.nova.act(|d| _ = d.new_tab(Strip::Browser));
        // How many looks in so many seconds. One that began is let come to its end, in real time.
        let looks = |s: &mut Screen, seconds: u32, moves: bool| {
            let mut count = 0;
            for second in 0..seconds {
                if moves {
                    let (x, y) = (300.0 + second as f32, 300.0);
                    s.does(InputEvent::PointerMove { x, y, pointer: Pointer::MOUSE, mods: Modifiers::default() });
                }
                s.frame_at(s.now + 1_000.0);
                count += usize::from(seen(&s.window.nova).here.looks);
                s.until("the look", |s| !seen(&s.window.nova).here.looks);
            }
            count
        };
        let touched = looks(&mut s, 30, true);
        assert!((8..=11).contains(&touched), "{touched} looks in half a minute with a hand on it");
        looks(&mut s, 60, false);
        let rests = looks(&mut s, 300, false);
        assert!(rests <= 6, "{rests} looks in five minutes in which nobody touched it");
        looks(&mut s, 10, false);
        assert_eq!(looks(&mut s, 1, true), 1, "somebody is back");
        looks(&mut s, 60, false);
        assert_eq!(looks(&mut s, 5, false), 0);
        super::super::in_front(&mut s.window.nova, true);
        assert_eq!(looks(&mut s, 1, false), 1, "the window came to the front by a key");
    }
}
