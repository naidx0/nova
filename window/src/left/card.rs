//! Beside the session that the pointer rests on: all that its line leaves out.

use nova_desk::{Lines, Sign, words};
use nova_model::{Kind, ThingId};
use stencil_ui::{Document, Event, EventKind, NodeId, ui};

use super::Mine;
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
/// It stays so far away from the line at the bottom.
const FREE: f32 = 8.0;

/// The session that the pointer is on and the id of its line, when its card is due, and whether it is there. On none:
/// since when.
#[derive(Default)]
pub struct Rests {
    on: Option<(ThingId, String)>,
    /// This one came under a pointer that lay still. Nobody pointed at it before the pointer moves there.
    slid: Option<(ThingId, String)>,
    due: f64,
    said: bool,
}

/// Where the pointer was moved to last.
struct Moved(f32, f32);

pub fn listen(doc: &mut Document) {
    doc.on_capture_event(doc.root(), EventKind::PointerMove, |doc, ev| doc.set_state(ev.current, Moved(ev.x, ev.y)));
}

/// Whether the pointer came here itself, and not the line under it. What it comes into hears that before its move is told.
pub fn came(doc: &Document, ev: &Event) -> bool {
    doc.state::<Moved>(doc.root()).is_none_or(|it| (it.0, it.1) != (ev.x, ev.y))
}

pub fn over(nova: &mut Nova, id: ThingId, line: String, came: bool) {
    // It would lie under what is held.
    if moving::is_held(nova) {
        return away(nova);
    }
    if !came {
        let clock = nova.clock;
        let it = nova.my::<Rests>();
        (it.on, it.slid, it.due) = (None, Some((id, line)), clock);
        return;
    }
    let clock = nova.clock;
    let it = nova.my::<Rests>();
    it.said = it.said && (it.on.is_some() || clock - it.due < NEXT);
    (it.on, it.slid, it.due) = (Some((id, line)), None, clock + AFTER);
}

/// It moves on the same one. That draws nothing.
pub fn moved(nova: &mut Nova) {
    if let Some((id, line)) = nova.see::<Rests>().slid.clone() {
        return over(nova, id, line, true);
    }
    let due = nova.clock + AFTER;
    if nova.see::<Rests>().on.is_some() && !nova.see::<Rests>().said {
        nova.quiet::<Rests>().due = due;
    }
}

pub fn out(nova: &mut Nova, id: ThingId) {
    if nova.see::<Rests>().slid.as_ref().is_some_and(|(slid, _)| *slid == id) {
        nova.my::<Rests>().slid = None;
    }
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
    if it.said || it.on.is_none() {
        return None;
    }
    if nova.clock + 0.001 < it.due {
        return Some(it.due);
    }
    let lies = doc.top_layer().is_some();
    soon(doc, move |n| if lies { away(n) } else { n.my::<Rests>().said = true });
    None
}

/// The session it is about, and the id of its line.
fn now(nova: &Nova) -> Option<&(ThingId, String)> {
    let it = nova.see::<Rests>();
    it.on.as_ref().filter(|_| it.said && !nova.narrow && nova.see::<Mine>().naming.is_none())
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) {
    let entry = now(nova).and_then(|(id, _)| nova.desk.entry(*id));
    ui!(retain doc, at =>
        <div class="abouts" aria-hidden="true">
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
