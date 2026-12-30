//! What a page does, for the person who has it in front of them: with whom it talks, what did not get through, what it may
//! use, and what it takes of this computer. It is asked for in the page's menu, and while it does not show nobody looks.

use std::time::Duration;

use nova_model::ThingId;
use nova_pages::{Doing, May, PageId, site_of};
use stencil_ui::{Document, NodeId, ui};

use super::{Web, known, page, page_mut, seen, signed, web, wishes};
use crate::control::switch;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

/// Seconds between two looks. A share of a core is told from two of them.
const LOOKS: f64 = 2.0;
/// So many of a list stand there at first.
const FEW: usize = 5;

#[derive(Default)]
pub struct Does {
    is: Doing,
    /// Bytes, and thousandths of one core. None: nobody can say.
    takes: Option<u64>,
    busy: Option<u32>,
    worked: Option<(f64, Duration)>,
    next: f64,
    whole: [bool; 2],
}

fn id(thing: ThingId) -> String {
    format!("page-does-{thing}")
}

/// What the engine says now: what the page does, its memory, and how long its program worked so far.
fn told(nova: &Nova, id: PageId) -> Option<(Doing, Option<u64>, Option<Duration>)> {
    let web = seen(nova);
    #[cfg(test)]
    if let Some(it) = web.doing.get(&id) {
        return Some(it.clone());
    }
    let pages = web.pages.as_ref()?;
    Some((pages.doing(id)?, pages.weighs(id), pages.worked(id)))
}

pub fn opens(nova: &mut Nova, thing: ThingId) {
    if page(nova, thing).is_some_and(|it| it.does_now.is_some()) {
        return closes(nova, thing);
    }
    // One thing at a time stands in that corner.
    if page_mut(nova, thing).and_then(|it| it.find.take()).is_some() {
        seen(nova).with(thing, |pages, id| pages.find(id, ""));
    }
    if let Some(page) = page_mut(nova, thing) {
        page.does_now = Some(Does::default());
        let (its, clock) = (page.id, nova.clock);
        its.into_iter().for_each(|it| _ = looks(nova, thing, it, clock));
        nova.later(move |doc, _| doc.get_element_by_id(&id(thing)).into_iter().for_each(|it| doc.focus(it)));
    }
}

pub fn closes(nova: &mut Nova, thing: ThingId) {
    page_mut(nova, thing).into_iter().for_each(|it| it.does_now = None);
    nova.focus_box();
}

/// The line of the menu for a page that one had to wait for.
pub fn was_slow(nova: &Nova, thing: ThingId) -> Option<String> {
    page(nova, thing)?.took.as_ref()?.slow()
}

/// Looks again while somebody sees it. Gives when the next time is.
pub fn turn(nova: &mut Nova, shown: impl Fn(ThingId) -> bool) -> Option<f64> {
    let clock = nova.clock;
    let open = seen(nova).open.iter().filter(|(thing, it)| it.does_now.is_some() && shown(**thing));
    let all: Vec<_> = open.filter_map(|(thing, it)| Some((*thing, it.id?, it.does_now.as_ref()?.next))).collect();
    if nova.unseen {
        return None;
    }
    let mut next: Option<f64> = None;
    for (thing, id, at) in all {
        let at = if clock < at { at } else { looks(nova, thing, id, clock) };
        next = Some(next.map_or(at, |it| it.min(at)));
    }
    next
}

fn looks(nova: &mut Nova, thing: ThingId, id: PageId, clock: f64) -> f64 {
    let next = clock + LOOKS;
    let said = told(nova, id);
    let was = page(nova, thing).and_then(|it| it.does_now.as_ref());
    let Some(((is, takes, worked), was)) = said.zip(was) else { return next };
    let busy = worked.zip(was.worked).map(|(now, (at, then))| {
        (now.saturating_sub(then).as_secs_f64() / (clock - at).max(0.1) * 1000.0).round() as u32
    });
    // Whole megabytes and whole parts of a hundred are all that shows of it.
    let same = is == was.is && takes.map(says_size) == was.takes.map(says_size) && busy.map(part) == was.busy.map(part);
    let web: &mut Web = if same { nova.quiet() } else { web(nova) };
    if let Some(it) = web.open.get_mut(&thing).and_then(|it| it.does_now.as_mut()) {
        (it.is, it.takes, it.busy, it.next) = (is, takes, busy, next);
        it.worked = worked.map(|worked| (clock, worked));
    }
    next
}

fn says_size(bytes: u64) -> String {
    nova_desk::words::size(bytes)
}

fn part(busy: u32) -> String {
    if busy < 10 { "under 1% of a core".into() } else { format!("{}% of a core", busy / 10) }
}

fn others(many: usize, hears: bool) -> String {
    match many {
        _ if !hears => "Whom it talks to cannot be seen here".into(),
        0 => "Talks to nobody else".into(),
        1 => "Talks to 1 other site".into(),
        many => format!("Talks to {many} other sites"),
    }
}

/// With whom it talks, and how often.
fn rows(doc: &mut Document, at: NodeId, all: &[(String, u32)]) -> NodeId {
    ui!(retain doc, at =>
        <div>for (who, times) in all.iter(), key = who.clone() {
            <div class="page-does-row"><span class="fades">{who}</span><span class="digits page-does-times">{|doc: &mut Document, at| crate::count::bare(doc, at, &times.to_string())}</span></div>
        }</div>
    )
}

/// What did not get through, and why.
fn outs(doc: &mut Document, at: NodeId, all: &[(String, String, u32)]) -> NodeId {
    ui!(retain doc, at =>
        <div>for (i, (what, why, times)) in all.iter().enumerate(), key = i {
            <div class="page-does-row" title={why.clone()}><span class="fades">{known::bare(what)}</span>if *times > 1 { <span class="digits page-does-times">{times.to_string()}</span> }</div>
        }</div>
    )
}

/// The first few, and a line that shows the rest.
fn more(doc: &mut Document, at: NodeId, thing: ThingId, which: usize, left: usize, whole: bool) -> NodeId {
    let says = if whole { "Show less".to_owned() } else { format!("Show {left} more") };
    ui!(retain doc, at =>
        <button class="act bare page-does-more" aria-expanded={whole.to_string()} on:click={press(move |n| {
            if let Some(it) = page_mut(n, thing).and_then(|it| it.does_now.as_mut()) { it.whole[which] = !whole; }
        })}>{says}</button>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let Some((page, it)) = page(nova, thing).and_then(|page| Some((page, page.does_now.as_ref()?))) else { return at };
    let site = known::site(&page.address).to_owned();
    let takes = it.takes.map(says_size).into_iter().chain(it.busy.map(part)).collect::<Vec<_>>().join(", ");
    let may: Vec<(String, May, bool)> = signed::may_of(nova, site_of(&page.address).as_deref());
    let (talks, kept) = (it.is.talks.len(), it.is.kept_out.len());
    let [all_talks, all_kept] = it.whole;
    ui!(retain doc, at =>
        <div class="glass page-does-now" role="dialog" aria-label="What this page does">
            <div class="page-does-top">
                <b class="fades">{site}</b>
                <button id={id(thing)} class="icon" title="Close" aria-label="Close" on:click={press(move |n| closes(n, thing))}><i:x/></button>
            </div>
            <div class="page-does-in scrolls soft-end">
            if !takes.is_empty() { <p class="page-does-takes digits">{format!("Takes {takes}")}</p> }
            if let Some(took) = &page.took { <p class="page-does-takes digits">{took.says()}</p> }
            if !may.is_empty() {
                <p class="page-does-head">"You decided, until Nova is closed"</p>
                for (origin, what, on) in may.iter(), key = format!("{origin} {what:?}") {
                    <div class="connected-line"><span>{format!("{} may {}", known::site(origin), wishes::may(*what))}</span>
                        {|doc: &mut Document, at| { let (origin, what, on) = (origin.clone(), *what, *on); switch(doc, at, &format!("does-{what:?}-{}", known::site(&origin)), &format!("{} may {}", known::site(&origin), wishes::may(what)), on, move |n| signed::lets(n, &origin, what, !on)) }}
                    </div>
                }
            }
            <p class="page-does-head"><span>{others(talks, it.is.hears)}</span>if talks > 0 { <span>"Requests"</span> }</p>
            {|doc: &mut Document, at| rows(doc, at, &it.is.talks[..talks.min(FEW)])}
            if talks > FEW { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, all_talks, |doc, at| rows(doc, at, &it.is.talks[FEW..]))} <div>{|doc: &mut Document, at| more(doc, at, thing, 0, talks - FEW, all_talks)}</div> }
            if kept > 0 {
                <p class="page-does-head">"Did not get through"</p>
                {|doc: &mut Document, at| outs(doc, at, &it.is.kept_out[..kept.min(FEW)])}
                if kept > FEW { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, all_kept, |doc, at| outs(doc, at, &it.is.kept_out[FEW..]))} <div>{|doc: &mut Document, at| more(doc, at, thing, 1, kept - FEW, all_kept)}</div> }
            }
            </div>
        </div>
    )
}
