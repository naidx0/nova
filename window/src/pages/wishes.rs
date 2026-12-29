//! A page asks for what only the person can give: the microphone, the camera, where one is.

use std::collections::BTreeSet;

use nova_model::ThingId;
use nova_pages::{Holder, May, Start, Wish, scheme};
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};

use super::known::site;
use super::{page, page_mut, seen, signed};
use crate::control::switch;
use crate::nova::Nova;
use crate::over::rights;
use crate::press::press;
use crate::start::Icon;

/// Seconds before a yes counts. A page may put its question under a pointer that is about to press.
pub const SEEN: f64 = 0.5;

pub fn may(what: May) -> &'static str {
    match what {
        May::Hear => "listen to your microphone",
        May::See => "use your camera",
        May::Place => "know where you are",
        May::Notify => "send you notices",
        May::ReadCopied => "read what you copied",
        May::WriteFiles => "write into files you gave it",
        May::ManyFiles => "download several files",
        May::Instruments => "use your music instruments",
    }
}

fn words(it: &Wish) -> String {
    format!("{} wants to {}.", site(&it.origin), may(it.what))
}

fn asked(it: &Start) -> String {
    let who = if it.origin.is_empty() { "This page" } else { site(&it.origin) };
    format!("Open this in {}? {who} wants it.", it.program.as_deref().unwrap_or("another program"))
}

fn always_or_not(nova: &mut Nova, thing: ThingId, on: bool) {
    if let Some(it) = page_mut(nova, thing).and_then(|page| page.starts.as_mut()) {
        it.always = on;
    }
}

pub fn no_id(thing: ThingId) -> String {
    format!("wish-{thing}")
}

/// What stands there now. While an agent has the page nobody is asked.
pub fn now(nova: &Nova, thing: ThingId) -> Option<&Wish> {
    page(nova, thing).filter(|it| !matches!(it.held, Holder::Agent(_)))?.wish.as_ref().map(|(it, _)| it)
}

/// The page wanted it and was refused. The person hears of that when the system did it, because nobody was asked then.
pub fn refused(nova: &mut Nova, thing: ThingId, what: May) {
    if rights::shut_for_pages(nova, what)
        && let Some(page) = page_mut(nova, thing)
    {
        page.refused = Some(what);
    }
}

/// The program that a page wants to start, and since when the question stands there.
pub struct Starts {
    it: Start,
    since: f64,
    always: bool,
}

/// The person pressed something that leads to another program.
pub fn starts(nova: &mut Nova, thing: ThingId, it: Start) {
    // What the person said once counts where they are themselves, and an agent starts nothing.
    let Some(page) = page(nova, thing).filter(|it| !matches!(it.held, Holder::Agent(_))) else { return };
    let mine = page.mine;
    if it.program.is_none() {
        return nova
            .tell(format!("Nothing on this computer opens links that begin with \"{}:\".", scheme(&it.address)));
    }
    if mine && signed::may_start(nova, &it) {
        return goes(nova, thing, &it);
    }
    let since = nova.clock;
    if let Some(page) = page_mut(nova, thing) {
        page.starts = Some(Starts { it, since, always: false });
    }
}

fn goes(nova: &mut Nova, thing: ThingId, it: &Start) {
    #[cfg(test)]
    super::web(nova).did(thing, format_args!("starts {}", it.address));
    seen(nova).with(thing, |pages, _| pages.starts(&it.address));
}

/// A page has one question at a time.
fn is_starting(nova: &Nova, thing: ThingId) -> Option<&Starts> {
    let page = page(nova, thing).filter(|it| !matches!(it.held, Holder::Agent(_)) && it.wish.is_none())?;
    page.starts.as_ref()
}

/// Whether the page waits for a yes or a no.
pub fn asks(nova: &Nova, thing: ThingId) -> bool {
    now(nova, thing).is_some() || is_starting(nova, thing).is_some()
}

pub fn since(page: &super::Page) -> Option<f64> {
    page.wish.as_ref().map(|it| it.1).or_else(|| page.starts.as_ref().map(|it| it.since))
}

fn is_refused(nova: &Nova, thing: ThingId) -> Option<May> {
    page(nova, thing)
        .filter(|it| it.wish.is_none() && it.starts.is_none() && !matches!(it.held, Holder::Agent(_)))?
        .refused
}

/// Whether one of them stands there: a page has one pill at a time.
pub fn stands(nova: &Nova, thing: ThingId) -> bool {
    asks(nova, thing) || is_refused(nova, thing).is_some()
}

/// The person has read it.
pub fn read(nova: &mut Nova, thing: ThingId) -> bool {
    is_refused(nova, thing).is_some() && page_mut(nova, thing).is_some_and(|it| it.refused.take().is_some())
}

pub fn answer(nova: &mut Nova, thing: ThingId, yes: bool) {
    let clock = nova.clock;
    let Some(page) = page_mut(nova, thing) else { return };
    if since(page).is_none_or(|since| yes && clock - since < SEEN) {
        return;
    }
    if page.wish.is_none() {
        let it = page.starts.take().filter(|_| yes);
        if let Some(it) = it {
            if it.always {
                signed::lets_start(nova, &it.it);
            }
            goes(nova, thing, &it.it);
        }
        return nova.focus_box();
    }
    let wish = page.wish.take().filter(|_| yes);
    #[cfg(test)]
    super::web(nova).did(thing, format_args!("allow {yes}"));
    seen(nova).with(thing, |pages, id| pages.allow(id, yes));
    if let Some((it, _)) = wish {
        signed::lets(nova, &it.origin, it.what, true);
    }
    nova.focus_box();
}

/// Who listens or looks in this page now or in one that this session carries, whether or not it stands in a tab. Without
/// one: anywhere.
fn all(nova: &Nova, of: Option<ThingId>) -> Vec<(String, May)> {
    let its = |it: ThingId| of.is_none() || of == Some(it) || of == nova.desk.carrier(it);
    seen(nova).open.iter().filter(|(it, _)| its(**it)).flat_map(|(_, page)| page.listens.clone()).collect()
}

pub fn listens(nova: &Nova, of: Option<ThingId>) -> bool {
    !all(nova, of).is_empty()
}

/// Red, in the strip and in the list, also of a tab that nobody looks at. A press ends it, and one stays where one is.
pub fn live(doc: &mut Document, at: NodeId, nova: &Nova, of: Option<ThingId>) -> NodeId {
    let all = all(nova, of);
    let has = |what: May| all.iter().any(|it| it.1 == what);
    let what = match (has(May::Hear), has(May::See)) {
        (true, true) => "Microphone and camera",
        (false, true) => "Camera",
        _ => "Microphone",
    };
    let who: BTreeSet<_> = all.iter().map(|it| site(&it.0)).collect();
    let says = format!("{what} in use by {}. Press to end it.", who.into_iter().collect::<Vec<_>>().join(" and "));
    ui!(retain doc, at =>
        <button class="on-air" title={says.clone()} aria-label={says}
            on:pointerdown={|_: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { ev.stop(); }}
            on:click={press(move |n| ends(n, of))}>if has(May::See) { <i:looks/> } else { <i:hears/> }</button>
    )
}

fn ends(nova: &mut Nova, of: Option<ThingId>) {
    all(nova, of).iter().for_each(|(origin, what)| signed::lets(nova, origin, *what, false));
    nova.tell("Ended. The page loads again, and has to ask you.");
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let above = page(nova, thing).is_some_and(|p| p.hand.is_some());
    ui!(retain doc, at =>
        <div class="page-wishes">
            if let Some(it) = now(nova, thing) {
                <div class="page-sign page-wish" class:over-hand={above}>
                    <div class="glass floats page-yours" role="alertdialog" aria-label={words(it)}>
                        <p>{words(it)}</p>
                        <span class="page-sign-acts">
                            <button id={no_id(thing)} class="act page-way" data-does="no" title="Until the page loads again" on:click={press(move |n| answer(n, thing, false))}>"No"</button>
                            <button class="act page-way main page-does" data-does="allow" title="Until Nova is closed" on:click={press(move |n| answer(n, thing, true))}>"Allow"</button>
                        </span>
                    </div>
                </div>
            }
            if let Some(Starts { it, always, .. }) = is_starting(nova, thing) {
                <div class="page-sign page-wish page-starts" class:over-hand={above}>
                    <div class="glass floats page-yours" role="alertdialog" aria-label={asked(it)}>
                        <p>{asked(it)}</p>
                        if !it.origin.is_empty() {
                            <span class="page-always">"Always for this site"
                                {|doc: &mut Document, at| { let on = !always; switch(doc, at, &format!("always-{thing}"), "Always for this site", *always, move |n| always_or_not(n, thing, on)) }}
                            </span>
                        }
                        <span class="page-sign-acts">
                            <button id={no_id(thing)} class="act page-way" data-does="no" on:click={press(move |n| answer(n, thing, false))}>"Not now"</button>
                            <button class="act page-way main page-does" data-does="allow" on:click={press(move |n| answer(n, thing, true))}>"Open"</button>
                        </span>
                    </div>
                </div>
            }
            if let Some(what) = is_refused(nova, thing) {
                <div class="page-sign page-refused" class:over-hand={above}>
                    <div class="glass floats page-yours" role="status">
                        <p>{format!("Your Mac does not let Nova use the {}.", if what == May::See { "camera" } else { "microphone" })}</p>
                        <span class="page-sign-acts">
                            <button class="act page-way" data-does="no" on:click={press(move |n| { read(n, thing); n.focus_box(); })}>"Not now"</button>
                            <button class="act page-way main page-does" data-does="allow" on:click={press(move |n| { read(n, thing); rights::leads(n, what); })}>"Allow it"</button>
                        </span>
                    </div>
                </div>
            }
        </div>
    )
}
