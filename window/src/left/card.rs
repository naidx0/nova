//! Beside the session that the pointer rests on: all that its line leaves out.

use nova_desk::{Lines, Sign, words};
use nova_model::{Kind, ThingId};
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, NodeId, ui};

use super::edge::{self, Edge};
use super::{Mine, OVER};
use crate::clock;
use crate::marks;
use crate::moving;
use crate::nova::Nova;
use crate::press::soon;
use crate::signs;
use crate::start::Icon;

/// The pointer lies still for so many seconds before it comes: one that goes through the list brings none.
const AFTER: f64 = 0.3;
/// So long after it went from one session it comes at the next at once: the person looks through them.
const NEXT: f64 = 0.4;
/// It stays so far away from the line at the bottom, and from the edge of the window.
const FREE: f32 = 8.0;
/// So far beside the list it stands.
const GAP: f32 = 4.0;
/// As wide as there is room, up to this. With less than the other it does not come: nobody could read it.
const WIDE: f32 = 280.0;
const LEAST: f32 = 180.0;

/// The session that the pointer is on and the id of its line, when its card is due, and whether it is there. On none:
/// since when.
#[derive(Default)]
pub struct Rests {
    on: Option<(ThingId, String)>,
    due: f64,
    said: bool,
    /// The keyboard brought it, so it goes with that.
    keyed: bool,
    /// The person put it away by key. It comes again with another one.
    hushed: Option<ThingId>,
}

pub fn over(nova: &mut Nova, id: ThingId, line: String) {
    // It would lie under what is held.
    if moving::is_held(nova) {
        return away(nova);
    }
    let clock = nova.clock;
    let it = nova.my::<Rests>();
    it.said = it.said && (it.on.is_some() || clock - it.due < NEXT);
    (it.on, it.due, it.keyed) = (Some((id, line)), clock + AFTER, false);
}

/// The keyboard is at this session, on its line or on what one can do with it. Who goes through them by key means each.
pub fn by_key(nova: &mut Nova, id: ThingId, line: String) {
    let it = nova.see::<Rests>();
    if it.hushed != Some(id) && it.on.as_ref().is_none_or(|(on, _)| *on != id) {
        *nova.my::<Rests>() = Rests { on: Some((id, line)), due: 0.0, said: true, keyed: true, hushed: None };
    }
}

/// The keyboard leaves it, maybe only for the next one.
pub fn leaves(nova: &mut Nova) {
    if nova.see::<Rests>().keyed {
        let it = nova.my::<Rests>();
        (it.on, it.said, it.keyed) = (None, false, false);
    }
}

/// The person has seen it: opened, or put away by key.
pub fn hush(nova: &mut Nova) {
    let hushed = nova.see::<Rests>().on.as_ref().map(|(id, _)| *id);
    *nova.my::<Rests>() = Rests { hushed, ..Rests::default() };
}

/// It moves on the same one. That draws nothing.
pub fn moved(nova: &mut Nova) {
    let due = nova.clock + AFTER;
    if nova.see::<Rests>().on.is_some() && !nova.see::<Rests>().said {
        nova.quiet::<Rests>().due = due;
    }
}

pub fn out(nova: &mut Nova, id: ThingId) {
    // The pointer may be on the next one already.
    if nova.see::<Rests>().on.as_ref().is_some_and(|(on, _)| *on == id) {
        let clock = nova.clock;
        let it = nova.my::<Rests>();
        (it.on, it.due) = (None, clock);
    }
}

/// Something was pressed: it goes, and comes with the next session.
pub fn away(nova: &mut Nova) {
    *nova.my::<Rests>() = Rests::default();
}

/// Brings it when it is due, but not beside a menu.
pub fn beat(doc: &mut Document, nova: &Nova) -> Option<f64> {
    let it = nova.see::<Rests>();
    if it.on.is_none() {
        return None;
    }
    // The list went from under the pointer, or the window got narrow.
    if place(nova).is_none() {
        soon(doc, away);
        return None;
    }
    if it.said {
        return None;
    }
    if nova.clock + 0.001 < it.due {
        return Some(it.due);
    }
    // The list itself can be such a sheet.
    let line = it.on.as_ref().and_then(|(_, line)| doc.get_element_by_id(line));
    let lies = doc.top_layer().is_some_and(|top| !line.is_some_and(|line| doc.ancestors(line).any(|it| it == top)));
    soon(doc, move |n| if lies { away(n) } else { n.my::<Rests>().said = true });
    None
}

/// Where it stands beside the list, and how wide it is. None: there is no room for it, or no list.
fn place(nova: &Nova) -> Option<(f32, f32)> {
    let lies_over = nova.is_open(OVER) || edge::is_out(nova, Edge::List);
    let list = if lies_over { FREE + nova.list_wide() } else { nova.left_wide() };
    let left = list + GAP;
    let wide = (nova.wide - left - FREE).min(WIDE);
    // Of a list that went from under the pointer nothing says so.
    let is_there = lies_over || !nova.narrow;
    (is_there && wide >= LEAST).then_some((left, wide))
}

/// The session it is about, and the id of its line.
fn now(nova: &Nova) -> Option<&(ThingId, String)> {
    let it = nova.see::<Rests>();
    it.on.as_ref().filter(|_| it.said && place(nova).is_some() && nova.see::<Mine>().naming.is_none())
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) {
    let entry = now(nova).and_then(|(id, _)| nova.desk.entry(*id));
    let (left, wide) = place(nova).unwrap_or_default();
    let comes = entry.is_some();
    ui!(retain doc, at =>
        <div class="abouts" aria-hidden="true" style={format!("left: {left}px; width: {wide}px")}>
            if let Some(it) = entry {
                <div id="about" class="glass about">
                    {|doc: &mut Document, at| {
                        let waits = nova.desk.waits_for(it.id);
                        let does = waits.map_or(&*it.line, |it| it.text);
                        let gone = it.absent.as_ref().filter(|it| !it.engine);
                        // Its last line says that whole.
                        let does = if gone.is_some() && does == words::AWAY { "" } else { does };
                        // It says how it stands before what is in it, as the row does: "not just an icon".
                        let stands = if matches!(it.sign, Sign::Works(_)) { "" } else { it.stands(it.sign) };
                        let stands = if gone.is_some() && stands == words::AWAY { "" } else { stands };
                        let does = if stands.is_empty() && does.is_empty() { words::sign(it.sign) } else { does };
                        let model = match it.kind {
                            Kind::Thread { .. } => marks::listed(&{ let (model, effort) = nova.desk.pick_words(it.id); [model, effort, nova.desk.account_of(it.id).unwrap_or_default().to_owned()] }.each_ref().map(|w| &**w)),
                            _ => String::new(),
                        };
                        let helpers = nova.desk.who_helps(it.id);
                        let wrote = nova.desk.wrote(it.id).map_or(String::new(), |(files, added, removed)| {
                            format!("{} in {}", words::lines(added, removed).replace('-', "\u{2212}"), words::many(files, "file", "files"))
                        });
                        let asked = nova.desk.thing(it.id).and_then(|it| it.asked.clone());
                        let wants = waits.map_or("", |it| it.wants);
                        let maker = nova.desk.pick_of(it.id).map_or(Icon::MessageSquare, |it| marks::agent(&it.agent));
                        // Its sign says what a fact is, so none has a word for that. What the line beside it says is not said twice; letters say none of it.
                        let (project, on) = if nova.slim() || nova.desk.lines() == Lines::One { (it.project, it.on) } else { ("", "") };
                        let facts = [(Icon::Asks, wants), (Icon::Folder, project), (marks::computer(it.made), on), (maker, &*model), (Icon::Users, &*helpers), (Icon::Diff, &*wrote)];
                        let on = if gone.is_some() { "" } else { on };
                        let facts = facts.map(|(sign, says)| if says == it.on { (sign, on) } else { (sign, says) });
                        ui!(retain doc, at =>
                            <div>
                                <p class="about-name">{it.name}</p>
                                if let Some(asked) = asked { <p class="about-asked">{asked}</p> }
                                if !stands.is_empty() { <p class="about-stands">{stands}</p> }
                                if !does.is_empty() && does != stands { <p class="about-does">{does}</p> }
                                <div class="about-facts">
                                    for (at, (sign, says)) in facts.into_iter().enumerate().filter(|(_, it)| !it.1.is_empty()), key = at {
                                        <p><span class="about-sign"><i:{sign}/></span><span class="about-says">{says}</span></p>
                                    }
                                    if let Some(it) = gone { <p class="about-gone"><span class="about-sign">{|doc: &mut Document, at| signs::asleep(doc, at, it.made)}</span><span class="about-says">{|doc: &mut Document, at| { let it = it.clone(); clock::tells(doc, at, it.seen, move |ms| it.tells(ms)) }}</span></p> }
                                </div>
                            </div>
                        )
                    }}
                </div>
            }
        </div>
    );
    // Over the sheet that the list is in a narrow window.
    if comes
        && nova.is_open(OVER)
        && let Some(card) = doc.get_element_by_id("about")
    {
        doc.show_top_layer(card, LayerTier::Tooltip, InputTrap::None);
    }
}

/// As high as its session, unless there is no room for it down there. `was`: how high it stood.
pub fn fit(doc: &mut Document, nova: &Nova, was: &mut f32) {
    let line = now(nova).and_then(|(_, line)| doc.get_element_by_id(line));
    let (Some(card), Some(line)) = (doc.get_element_by_id("about"), line) else { return *was = f32::NAN };
    let part = nova.larger();
    let foot = doc.get_element_by_id("foot").map_or(doc.viewport.h, |foot| doc.rect(foot).raw().y);
    let most = foot / part - FREE - doc.rect(card).raw().h / part;
    let top = (doc.rect(line).raw().y / part).min(most).max(FREE);
    if top != *was {
        *was = top;
        doc.set_style(card, format!("top: {top}px"));
    }
}
