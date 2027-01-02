//! Whatever waits for the person over a box can be put aside with one press. It waits there as one quiet line until they want it,
//! with all that they picked in it, and nobody hears of that: no yes, no no, no word. One way for all of them: a question, several
//! on a card, leave for a step, a plan that waits for its start, and the card of an answer whose agent went on.

use std::collections::HashMap;

use nova_desk::{AtBox, Show, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::ask::{asked, several, waiting};
use super::{goal, place_id};
use crate::nova::{Nova, box_id};
use crate::press::{drawn_in, focus, hand, taken};
use crate::shown::card::{self, Over};
use crate::start::Icon;
use crate::{marks, plans, windows};

/// What of it has one line now.
pub struct Line {
    /// Whose it is. A helper can ask at the box of the one whom it helps.
    of: ThingId,
    all: Vec<AtBox>,
    /// The sign of the agent that waits.
    sign: Icon,
    says: String,
    /// How far the person got in it.
    far: String,
    /// So much else was put aside at this box.
    more: usize,
}

/// Where the keyboard was in what was put aside: at which of all that Tab comes to there, and before which letter.
#[derive(Default)]
struct Keyboards(HashMap<ThingId, (usize, Option<usize>)>);

pub fn line_id(thing: ThingId) -> String {
    format!("aside-{thing}")
}

/// The card of an answer over this box was put aside, or folded in the talk before its agent went on.
pub fn is_card(nova: &Nova, to: ThingId, it: &Over) -> bool {
    it.at_box().is_some_and(|is| nova.desk.is_put_aside(to, is)) || it.is_folded()
}

/// How much was put aside at this box: each question, a plan, a card.
pub fn all(nova: &Nova, to: ThingId) -> usize {
    let (of, asks) = waiting(nova, to);
    let asks = asks.iter().filter(|q| nova.desk.is_put_aside(of, AtBox::Asks(q.id))).count();
    let card = Over::of(nova, to).is_some_and(|it| is_card(nova, to, &it));
    asks + usize::from(plans::aside(nova, to).is_some()) + usize::from(card)
}

impl Line {
    /// What was put aside at this box, where nothing of it stands whole. Of several kinds the first has the line.
    pub fn of(nova: &Nova, to: ThingId) -> Option<Self> {
        let (of, asks) = waiting(nova, to);
        let sign = |by: ThingId| nova.desk.pick_of(by).map_or(Icon::MessageSquare, |it| marks::agent(&it.agent));
        let more = |own: usize| all(nova, to).saturating_sub(own);
        if let Some(first) = asks.first() {
            let by = nova.desk.asker(of, first.id).unwrap_or(of);
            let some = several(nova, to, of, &asks);
            let card = Over::several(nova, to, of, &some, asks.len());
            let says = match &asks[..] {
                [q] => {
                    let asks = windows::asks_to_open(nova, q).unwrap_or_else(|| goal::asks(nova, of, q).to_owned());
                    let wants = q.wants.as_ref().map(|it| it.thing.clone()).filter(|it| !it.is_empty());
                    wants.map_or(asks.clone(), |it| format!("{asks} {it}"))
                }
                all => card::questions(all.len()),
            };
            let far = match nova.desk.ticked(of, first.id).len() {
                _ if card.is_some() => card.map(|it| it.far()).unwrap_or_default(),
                0 => String::new(),
                n => format!("{n} picked"),
            };
            let all: Vec<_> = asks.iter().map(|q| AtBox::Asks(q.id)).collect();
            return Some(Self { of, more: more(all.len()), all, sign: sign(by), says, far });
        }
        if let Some(it) = plans::aside(nova, to) {
            let all = vec![AtBox::Plan(it.version())];
            return Some(Self {
                of: to,
                all,
                sign: sign(to),
                says: plans::named(it),
                far: String::new(),
                more: more(1),
            });
        }
        let it = Over::of(nova, to).filter(|it| is_card(nova, to, it))?;
        let all = it.at_box().into_iter().collect();
        Some(Self { of: to, all, sign: sign(to), says: it.title(), far: it.far(), more: more(1) })
    }

    pub fn draw(&self, doc: &mut Document, at: NodeId, to: ThingId) -> NodeId {
        let more = if self.more > 0 { format!("{} more", self.more) } else { String::new() };
        let heard = marks::listed(&[&self.says, &self.far, &more, "Open it again"]);
        ui!(retain doc, at =>
            <button id={line_id(to)} class="aside-line" title="Open it again" aria-label={heard} aria-expanded="false" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}
                on:keydown={move |doc: &mut Document, ev: &mut Event| leaves(doc, ev, to)}
                on:click={move |doc: &mut Document, _: &mut Event| {
                    let by_key = doc.focused() == doc.get_element_by_id(&line_id(to));
                    hand(doc, move |n| if let Some(it) = Self::of(n, to) { opens(n, to, (it.of, it.all), by_key) });
                }}>
                <i:{self.sign}/><span class="aside-says fades">{&self.says}</span>
                if !self.far.is_empty() { <span class="aside-far digits">{&self.far}</span> }
                if !more.is_empty() { <span class="aside-far digits">{more}</span> }
            </button>
        )
    }
}

/// Out of the empty box Tab comes to the line, and behind it goes on past the box, or one would go round here for ever.
fn leaves(doc: &mut Document, ev: &mut Event, to: ThingId) {
    let alone = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
    if ev.key == Some(Key::Tab) && alone && focus(doc, &format!("plus-{to}")) {
        ev.prevent();
    }
}

/// The button for it, at the right end of each head. It is no part of what scrolls there: a bar would lie over it, and it would be
/// gone with the first words of a long question.
pub fn button(doc: &mut Document, at: NodeId, does: impl Fn(&mut Document, &mut Event) + 'static) -> NodeId {
    ui!(retain doc, at =>
        <button class="icon mid puts-aside" data-does="minimize" title="Minimize" aria-label="Minimize" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}
            on:click={move |doc: &mut Document, ev: &mut Event| does(doc, ev)}><i:subtract/></button>
    )
}

/// The keys of a question and of a plan over the box. What is held down was for what stood there before, so it answers nothing.
pub fn keys(doc: &mut Document, ev: &mut Event, to: ThingId) {
    if matches!(ev.key, Some(Key::Enter | Key::Space | Key::Escape)) && crate::keys::is_held(doc) {
        return taken(ev);
    }
    let alone = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
    if ev.key == Some(Key::Escape) && alone {
        taken(ev);
        puts(doc, to);
    }
}

/// What stands whole over this box becomes its line, with all others that wait there in the same way. One that comes later was
/// seen by nobody, and shows itself.
pub fn puts(doc: &mut Document, to: ThingId) {
    let place = doc.get_element_by_id(&place_id(to));
    let at = doc.focused();
    let within = place.zip(at).filter(|(place, at)| doc.ancestors(*at).any(|it| it == *place));
    let was = within.filter(|(_, at)| !doc.has_class(*at, "puts-aside")).and_then(|(place, at)| {
        let nth = doc.tab_stops(place).iter().position(|it| *it == at)?;
        Some((nth, doc.matches(at, "input, textarea").then(|| before(doc, at))))
    });
    let to_box = within.is_some() || at.is_none();
    hand(doc, move |n| {
        let Some((of, all)) = whole(n, to) else { return };
        let all_keys = &mut n.quiet::<Keyboards>().0;
        match was {
            Some(was) => _ = all_keys.insert(to, was),
            None => _ = all_keys.remove(&to),
        }
        n.act(|d| d.puts_aside(of, &all, true));
        n.changed(Show::Box(to));
        if to_box {
            n.focus_box();
        }
    });
}

/// Before which letter the caret of a field stands.
fn before(doc: &Document, field: NodeId) -> usize {
    doc.input_value(field).get(..doc.node(field).input().caret()).map_or(0, |it| it.chars().count())
}

/// What is asked there now, where that was not put aside. The card of an answer is the last of them.
fn whole(nova: &Nova, to: ThingId) -> Option<(ThingId, Vec<AtBox>)> {
    if !asked(nova, to).1.is_empty() {
        let (of, all) = waiting(nova, to);
        return Some((of, all.iter().map(|q| AtBox::Asks(q.id)).collect()));
    }
    let plan = plans::stands(nova, to).map(|it| AtBox::Plan(it.version()));
    let it = plan.or_else(|| Over::of(nova, to)?.at_box())?;
    Some((to, vec![it]))
}

/// A card of an answer, from its row in the talk. Where its agent waits for something else first that stands there, and no press
/// for the card leads the keyboard into it.
pub fn opens_card(nova: &mut Nova, to: ThingId, card: AtBox) {
    if whole(nova, to).is_some_and(|it| it.1 != [card]) {
        return nova.focus_box();
    }
    opens(nova, to, (to, vec![card]), true);
}

/// It stands there whole again, and the keyboard is where it was in it. `by_key`: one came here with it, so it goes in.
pub fn opens(nova: &mut Nova, to: ThingId, (of, all): (ThingId, Vec<AtBox>), by_key: bool) {
    let was = nova.quiet::<Keyboards>().0.remove(&to);
    nova.act(|d| d.puts_aside(of, &all, false));
    nova.changed(Show::Box(to));
    card::unfolds(nova, to, &all);
    nova.later(move |doc, _| {
        let Some(place) = doc.get_element_by_id(&place_id(to)) else { return };
        let at = was.and_then(|(nth, caret)| Some((doc.tab_stops(place).get(nth).copied()?, caret)));
        if let Some((at, caret)) = at {
            doc.focus(at);
            if let Some(caret) = caret.filter(|_| doc.matches(at, "input, textarea")) {
                doc.select_input_range(at, caret, caret);
            }
        } else if (was.is_some() || by_key) && enters(doc, place) {
        } else if doc.focused().is_none() || by_key {
            focus(doc, &box_id(to));
        }
    });
}

/// The keyboard goes to the first thing that one answers it with.
fn enters(doc: &mut Document, place: NodeId) -> bool {
    if card::enter_over(doc, place) {
        return true;
    }
    let answers = drawn_in(doc, place, ".question:not(.question-goes) .question-answers");
    let first = answers.and_then(|it| doc.tab_stops(it).first().copied());
    first.inspect(|it| doc.focus(*it)).is_some()
}
