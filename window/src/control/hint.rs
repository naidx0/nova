//! Beside the letter that the pointer rests on, or that the keys are at: what it is about, as far as one knows it without
//! opening it. Only for the Inbox at the side of a session, where its lines have all the room and the talk lends some of its own.

use nova_desk::through::At as Asked;
use nova_desk::{Need, Over as Lies};
use nova_model::Ms;
use nova_model::brain::Kind;
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, NodeId, ui};

use super::table::{self, Is};
use super::{Mine, Page, beside, came};
use crate::clock;
use crate::moving;
use crate::nova::Nova;
use crate::press::soon;

/// The pointer lies still for so many seconds before it comes, as at the sessions.
const AFTER: f64 = 0.3;
/// So long after it went from one letter it comes at the next at once: the person looks through them.
const NEXT: f64 = 0.4;
const GAP: f32 = 8.0;
const WIDE: f32 = 320.0;
/// With less than this beside the side nobody could read it.
const LEAST: f32 = 200.0;
const CARD: &str = "letter-about";

/// The line that the pointer or the keys are at, when its card is due, and whether it is there. On none: since when.
#[derive(Default)]
pub struct Rests {
    on: Option<(Is, String)>,
    due: f64,
    said: bool,
    keyed: bool,
    /// One pressed this one. It has none until they are at another one.
    hushed: Option<Is>,
}

/// The pointer moves over this line.
pub fn over(nova: &mut Nova, is: Is) {
    if !beside::is_aside(nova) {
        return;
    }
    let (clock, held) = (nova.clock, moving::is_held(nova));
    let it = nova.see::<Rests>();
    if it.hushed == Some(is) || held {
        return;
    }
    if !it.keyed && it.on.as_ref().is_some_and(|(on, _)| *on == is) {
        // It moves on the same one. That draws nothing.
        if !it.said {
            nova.quiet::<Rests>().due = clock + AFTER;
        }
        return;
    }
    let it = nova.my::<Rests>();
    it.said = it.said && (it.on.is_some() || clock - it.due < NEXT);
    (it.on, it.due, it.keyed, it.hushed) = (Some((is, table::id_of(is))), clock + AFTER, false, None);
}

/// A line came under the pointer, which may lie still: one scrolled, or letters came in over it. Where another line lay just
/// now it is as if the pointer had gone from that one to this one.
pub fn enters(nova: &mut Nova, is: Is) {
    let it = nova.see::<Rests>();
    if it.on.is_none() && it.due > 0.0 && nova.clock - it.due < NEXT {
        over(nova, is);
    }
}

pub fn out(nova: &mut Nova, is: Is) {
    // The pointer may be on the next one already.
    if nova.see::<Rests>().on.as_ref().is_some_and(|(on, _)| *on == is) {
        let clock = nova.clock;
        let it = nova.my::<Rests>();
        (it.on, it.due) = (None, clock);
    } else if nova.see::<Rests>().hushed == Some(is) {
        nova.quiet::<Rests>().hushed = None;
    }
}

/// The keys came to a line. Who goes through them by key means each.
pub fn by_key(nova: &mut Nova) {
    let page = nova.see::<Mine>().0.borrow();
    let is = page.here().filter(|_| !page.reading() && beside::is_aside(nova));
    drop(page);
    if let Some(is) = is {
        let on = Some((is, table::id_of(is)));
        *nova.my::<Rests>() = Rests { on, due: 0.0, said: true, keyed: true, hushed: None };
    }
}

/// It was pressed, or something else is done: it goes, and comes with another letter.
pub fn hush(nova: &mut Nova) {
    let it = nova.see::<Rests>();
    if it.on.is_some() {
        let hushed = it.on.as_ref().map(|(is, _)| *is);
        *nova.my::<Rests>() = Rests { hushed, ..Rests::default() };
    }
}

/// The list went, and with it all that was said of its lines.
pub fn forgets(nova: &mut Nova) {
    let it = nova.see::<Rests>();
    if it.on.is_some() || it.hushed.is_some() {
        *nova.my::<Rests>() = Rests::default();
    }
}

/// Something lies over the window, or a letter is in the hand and goes over the talk.
fn is_else(nova: &Nova) -> bool {
    nova.desk.over() != Lies::Nothing || moving::is_held(nova)
}

/// Brings it when it is due, but not beside a menu.
pub fn beat(doc: &mut Document, nova: &Nova) -> Option<f64> {
    let it = nova.see::<Rests>();
    let (_, line) = it.on.as_ref()?;
    if it.said {
        return None;
    }
    if nova.clock + 0.001 < it.due {
        return Some(it.due);
    }
    let lies = doc.top_layer().is_some() || is_else(nova) || doc.get_element_by_id(line).is_none();
    soon(doc, move |n| if lies { forgets(n) } else { n.my::<Rests>().said = true });
    None
}

/// What a letter says of itself in the list.
struct Tells {
    who: String,
    title: String,
    asks: String,
    line: String,
    /// Its key, its kind and its name.
    source: Option<(String, Kind, String)>,
    at: Ms,
    many: u32,
}

fn tells(nova: &Nova, page: &Page, is: Is) -> Option<Tells> {
    let d = &nova.desk;
    // Of several from one sender in one line the newest one is told, and how many there are.
    let folded = if let Is::Same(key) = is { table::lines(d, page).letters(d, key) } else { vec![] };
    let card = match is {
        Is::Asks(Asked::Need(Need::Decision(id))) => Some(id),
        _ => None,
    };
    let talk = match is {
        Is::Talk(id) => d.came().of(id),
        Is::Same(_) => d.came().of(*folded.first()?),
        _ => card.and_then(|card| d.came().talks().find(|it| it.card == Some(card))),
    };
    if let Some(it) = talk {
        // What it asks stands there by itself, and not once more in its first lines.
        let line = it.line.trim();
        let asks = if it.waits { it.asks.trim() } else { "" };
        return Some(Tells {
            who: it.who.clone(),
            title: it.title.clone(),
            asks: asks.into(),
            line: if line == asks { String::new() } else { line.into() },
            source: d.came().feed(&it.feed).map(|one| (it.feed.clone(), it.kind, one.name.clone())),
            at: it.at,
            many: if folded.is_empty() { it.many } else { folded.len() as u32 },
        });
    }
    let it = d.decision(card?)?;
    let line = if it.whole.trim().is_empty() { &it.came } else { &it.whole };
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(280).collect();
    Some(Tells {
        who: it.from.clone(),
        title: it.title.clone(),
        asks: String::new(),
        line: if line.is_empty() { it.why.clone() } else { line },
        source: None,
        at: it.made,
        many: 0,
    })
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let it = nova.see::<Rests>();
    let is = it.on.as_ref().filter(|_| it.said && !page.reading() && beside::is_aside(nova)).map(|it| it.0);
    let all = is.and_then(|is| tells(nova, page, is));
    let comes = all.is_some();
    let node = ui!(retain doc, at => <div class="letter-abouts" aria-hidden="true">
        if let Some(it) = all { <div id={CARD} class="glass deep about letter-about"><div class="about-in">
            <p class="letter-about-who"><span class="about-name fades">{&*it.who}</span><span class="about-time digits">{|doc: &mut Document, at| clock::ago(doc, at, it.at)}</span></p>
            <p class="letter-about-title">{&*it.title}</p>
            if !it.asks.is_empty() { <p class="about-asks">{&*it.asks}</p> }
            if !it.line.is_empty() { <p class="letter-about-line">{&*it.line}</p> }
            <div class="about-facts">
                if let Some((key, kind, name)) = &it.source { <p><span class="about-sign">{|doc: &mut Document, at| came::logo(doc, at, key, *kind, name)}</span><span class="about-says">{table::mailbox(nova, name).1}</span></p> }
                if it.many > 1 { <p>{format!("{} letters", it.many)}</p> }
            </div>
        </div></div> }
    </div>);
    if comes && let Some(card) = doc.get_element_by_id(CARD) {
        doc.show_top_layer(card, LayerTier::Tooltip, InputTrap::None);
    }
    node
}

/// Left of the side, as high as its line, and whole above the foot.
pub fn fit(doc: &mut Document, nova: &Nova, host: NodeId) {
    let line = nova.see::<Rests>().on.as_ref().map(|it| it.1.clone());
    // Who went through the list by key is somewhere else now.
    if nova.see::<Rests>().keyed && !beside::has_keys(doc) {
        return soon(doc, forgets);
    }
    let Some(card) = doc.get_element_by_id(CARD) else { return };
    if is_else(nova) {
        // Under the settings the Inbox is not drawn, and its card would stay over them.
        doc.set_style(card, "display: none".to_owned());
        return soon(doc, hush);
    }
    let Some(line) = line.and_then(|it| doc.get_element_by_id(&it)) else {
        return soon(doc, forgets);
    };
    let part = nova.larger();
    let side = doc.rect(host).raw().x / part;
    let wide = (side - 2.0 * GAP).min(WIDE);
    let foot = doc.get_element_by_id("foot").map_or(doc.viewport.h, |foot| doc.rect(foot).raw().y);
    let most = foot / part - GAP - doc.rect(card).raw().h / part;
    let top = (doc.rect(line).raw().y / part).min(most).max(GAP);
    let shows = if wide < LEAST { "none" } else { "block" };
    let style = format!("left: {}px; top: {top}px; width: {wide}px; display: {shows}", side - GAP - wide);
    if doc.attr(card, "style").and_then(|it| it.text()).is_none_or(|it| *it != *style) {
        doc.set_style(card, style);
    }
}
