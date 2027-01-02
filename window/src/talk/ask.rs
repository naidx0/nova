//! A question of the agent. It is a part of the box, over the field, and moves neither the field nor the talk. An answer is
//! one press, and words of one's own are typed in the field, but never those that were on their way there before it asked.

use std::borrow::Cow;
use std::collections::HashMap;

use nova_desk::{AtBox, Question, Show, words};
use nova_model::{Answer, AskId, ItemId, ThingId};
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ScrollBlock, ui};

use super::aside::{self, Line};
use super::goal;
use crate::float::Under;
use crate::nova::{Nova, box_id};
use crate::press::{focus, made, opens, press};
use crate::shown::card::{self, Over, OverBox};
use crate::start::Icon;
use crate::{helpers, plans, rove, windows};

/// An answer longer than this is a sentence and has a line of its own.
const SHORT: usize = 32;
/// So many letters stand beside each other, with what is around each answer counted as some: over a box, and in Nova's glass.
const LINE: [usize; 2] = [84, 50];
const AROUND: usize = 5;
/// A second press comes this soon, in seconds. It is not for the question that took the place of the first.
const TWICE: f64 = 0.35;

const CHANGED: &str = "The question changed. Clear the box to start again.";

/// What stands over a box, or stood there last.
#[derive(Default)]
pub struct Asked {
    shown: Option<Give>,
    /// The question the words were started for. A new one can take only an empty box.
    own: Option<Give>,
    /// When the last one went.
    gone: Option<f64>,
    /// The card over the box: of several questions at once, or while its agent stands still for nothing the one that it asked
    /// with and went on.
    over: Option<Over>,
    /// It is that of several questions.
    several: bool,
    /// What waits there was put aside, and has this line.
    line: Option<Line>,
    /// The line just took the place of what stood there, or gave it back. That is no question that comes or goes.
    turns: bool,
    /// It was looked at once. What is there from the beginning turned into nothing.
    begun: bool,
    /// For which question the words in the box were begun when that was put aside, and which these were.
    began: Option<((ThingId, AskId), String)>,
}

/// Whose questions stand whole at this box, and which.
pub(super) fn asked(nova: &Nova, to: ThingId) -> (ThingId, Vec<Question<'_>>) {
    let (of, mut all) = waiting(nova, to);
    all.retain(|q| !nova.desk.is_put_aside(of, AtBox::Asks(q.id)));
    (of, all)
}

/// The same with those that were put aside. A helper within the program of its session asks through that.
pub(super) fn waiting(nova: &Nova, to: ThingId) -> (ThingId, Vec<Question<'_>>) {
    match nova.desk.thing(to).filter(|it| it.inside).and_then(|it| it.from) {
        Some(from) => {
            let mut all = nova.desk.questions(from);
            all.retain(|q| nova.desk.asker(from, q.id) == Some(to));
            (from, all)
        }
        None => {
            let of = nova.desk.who_asks(to);
            (of, nova.desk.questions(of))
        }
    }
}

/// Several of them that stand on one card. In Nova's own talk each is a bubble.
pub(super) fn several<'a>(
    nova: &'a Nova,
    to: ThingId,
    of: ThingId,
    all: &[Question],
) -> Vec<(Question<'a>, Option<usize>)> {
    let mut some = if nova.desk.nova() == Some(to) { vec![] } else { nova.desk.several(of) };
    let had = some.len();
    some.retain(|(q, _)| all.iter().any(|it| it.id == q.id));
    // The others were put aside, so this one stands alone, unless something is filled in for it.
    let filled = |q: &Question| nova.desk.in_cards(of, ItemId(q.id.0)).any(|it| it.0 == 0);
    if some.len() < had && matches!(&some[..], [(q, _)] if !filled(q)) { vec![] } else { some }
}

impl Asked {
    pub fn open(&self) -> bool {
        self.shown.is_some()
    }

    /// One question stands on the edge of the box, and is one piece with it.
    pub fn is_one(&self) -> bool {
        self.open() && !self.several
    }

    /// A card waits there while its agent works on.
    pub fn is_loose(&self) -> bool {
        self.over.is_some() && !self.several
    }

    /// All that waits there is one line.
    pub fn is_aside(&self) -> bool {
        self.line.is_some()
    }

    pub fn id(&self) -> Option<AskId> {
        self.shown.map(|it| it.id)
    }

    /// The button of a card is the white one now. None: no card stands over the box.
    pub fn card_is_next(&self) -> Option<bool> {
        self.over.as_ref().map(Over::is_next)
    }

    /// That card, in its place over the box.
    pub fn card(&self, doc: &mut Document, at: NodeId) -> NodeId {
        let seen = self.over.as_ref().is_some_and(|it| it.was_seen(doc));
        ui!(retain doc, at =>
            <div class="over-cards">
                for it in self.over.iter(), key = it.key() {
                    <div class="over-card" class:was-seen={seen} exit={ExitTransition::class("card-goes")}>{|doc: &mut Document, at| {
                        made::<OverBox>(doc, at);
                        it.draw(doc, at)
                    }}</div>
                }
            </div>
        )
    }

    /// What is typed in the box answers this one, and what the box says of it.
    pub fn own_words(&self, doc: &Document) -> Option<(Give, String)> {
        let says = |it: Give| if it.free { words::OWN_WORDS } else { words::INSTEAD }.to_owned();
        self.own.map(|it| (it, self.which(doc).unwrap_or_else(|| says(it))))
    }

    /// Of several one is open, and the words are for that one. A single question stands on the edge of the box itself.
    fn which(&self, doc: &Document) -> Option<String> {
        let (asks, free) = self.over.as_ref()?.answers(doc)?;
        Some(words::answers_to(asks, free))
    }

    /// What the box says of the words in it, when they are the answer and none of those that stand there.
    pub fn says(&self, doc: &Document, nova: &Nova, thing: ThingId) -> Option<String> {
        let give = self.own.filter(|it| self.shown.map(Give::key) == Some(it.key()))?;
        let (of, all) = asked(nova, thing);
        let q = all.first().filter(|q| q.id == give.id)?;
        let own =
            !nova.desk.paper(thing).text.trim().is_empty() && (self.several || typed(nova, of, thing, q).is_none());
        let says = || if give.free { words::YOUR_ANSWER } else { words::DO_THIS }.to_owned();
        own.then(|| self.which(doc).unwrap_or_else(says))
    }

    /// What it asks now. True: what stood there became its line, or the other way.
    pub fn turn(&mut self, nova: &Nova, thing: ThingId) -> bool {
        // Until the talk is here nobody knows whether it asked before one came.
        if nova.desk.thing(thing).is_some() && !nova.desk.around(thing).loaded {
            return false;
        }
        let (of, all) = asked(nova, thing);
        let some = several(nova, thing, of, &all);
        let (plan, more) = (plans::stands(nova, thing).is_some(), aside::all(nova, thing));
        self.several = !some.is_empty();
        self.over = match () {
            () if self.several => Over::several(nova, thing, of, &some, all.len() + more),
            () if !all.is_empty() || plan => None,
            () => Over::of(nova, thing).filter(|it| !aside::is_card(nova, thing, it)).map(|it| it.beside(more)),
        };
        let whole = !all.is_empty() || plan || self.over.is_some();
        let had = self.line.is_some();
        self.line = if whole || more == 0 { None } else { Line::of(nova, thing) };
        let turned = had != self.line.is_some() && self.begun;
        self.turns |= turned;
        if self.shown.map(Give::key) != all.first().map(|q| (of, q.id)) {
            if self.open() {
                self.gone = Some(nova.clock);
            }
            self.turns = turned;
            let next = turned || self.gone.is_some_and(|at| nova.clock - at < 1.0);
            let not_before = if next { nova.clock + TWICE } else { 0.0 };
            self.shown = all.first().map(|q| Give { thing: of, to: thing, id: q.id, free: q.free, not_before });
        }
        let (text, shown) = (nova.desk.paper(thing).text, self.shown.map(Give::key));
        // Nobody sees what these words would answer, so they answer nothing. Opened again it has them back, as they were.
        if let Some(own) = self.own.filter(|it| nova.desk.is_put_aside(it.thing, AtBox::Asks(it.id))) {
            self.began = (!text.is_empty()).then(|| (own.key(), text.to_owned()));
            self.own = None;
        }
        let again = self.began.as_ref().is_some_and(|it| Some(it.0) == shown && it.1 == text);
        if text.is_empty() || self.own.map(Give::key) == shown || again {
            self.own = self.shown;
        }
        self.begun = true;
        turned
    }

    /// Its place, which is empty while nothing is asked.
    pub fn draw(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
        let (to, thing) = (thing, self.shown.map_or(thing, |it| it.thing));
        let all = if self.is_one() { asked(nova, to).1 } else { vec![] };
        // One within the program of the session asks through it.
        let by = self.shown.and_then(|it| nova.desk.asker(it.thing, it.id)).unwrap_or(thing);
        let who = nova.desk.thing(by).filter(|_| to != by).map(|it| &*it.name);
        let own = self.own.map(Give::key) == self.shown.map(Give::key);
        let more = (all.len() + aside::all(nova, to)).saturating_sub(1);
        let plan = plans::stands(nova, to);
        // The words that are read and those that are heard.
        let says = |q: &Question| match windows::asks_to_open(nova, q) {
            Some(it) => [it.clone(), it],
            None => [goal::asks(nova, thing, q), q.text].map(str::to_owned),
        };
        ui!(retain doc, at =>
            <div class="question-place" class:glass={nova.desk.nova() != Some(to)} class:turns={self.turns}>
                for (q, give, [asks, heard]) in all.first().zip(self.shown).map(|(q, give)| (q, give, says(q))).into_iter(), key = q.id.0 {
                    <div class="question" role="group" aria-label={heard} exit={ExitTransition::class("question-goes")} on:keydown={move |doc: &mut Document, ev: &mut Event| aside::keys(doc, ev, to)}><div class="question-in">
                        <div class="question-words scrolls">
                            <p class="asked" title={q.why}><i class="needs" aria-hidden="true"><i:asks/></i><span>{asks}</span>
                                if let Some(who) = who { <button class="act bare question-of" title="Open helper" on:click={opens(move |n| helpers::shows(n, to, by))}><span class="fades">{who}</span></button> }
                                if more > 0 { <span class="question-more">{format!("{more} more")}</span> }
                            </p>
                            if nova.desk.begins(thing, q.id).is_some() { {|doc: &mut Document, at| goal::draw(doc, at, nova, thing, q)} } else if (q.needs || q.sessions || q.signs_in || q.text == nova_model::SIGN_INS) && !q.why.is_empty() { <p class="why">{q.why}</p> }
                            if let Some(window) = windows::meant(nova, q) { <p class="meant"><i:{Icon::Monitor}/><span class="fades">{window}</span></p> }
                            if let Some(wants) = q.wants.as_ref() { <pre class="output">{wants.whole}</pre> }
                        </div>
                        {|doc: &mut Document, at| aside::button(doc, at, move |doc, _| aside::puts(doc, to))}
                        {|doc: &mut Document, at| answers(doc, at, nova, give, q, own)}
                    </div></div>
                }
                if !self.open() && let Some(it) = plan { {|doc: &mut Document, at| plans::comes(doc, at, nova, it, aside::all(nova, to))} }
                if let Some(it) = &self.line { {|doc: &mut Document, at| it.draw(doc, at, to)} }
            </div>
        )
    }
}

/// The answers that are one press: what each says, why, and what it is.
fn gives<'a>(nova: &Nova, q: &'a Question) -> Vec<(Cow<'a, str>, &'a str, Answer)> {
    if q.wants.is_some() {
        return vec![(words::ALLOW.into(), "", Answer::Allow), (words::DENY.into(), "", Answer::Deny)];
    }
    let picked = |i| Answer::Picked(vec![i]);
    let mut all: Vec<_> = (0..).zip(q.choices).map(|(i, it)| (Cow::from(&*it.label), &*it.note, picked(i))).collect();
    if let (Some(says), Some(yes)) = (windows::opens_first(nova, q), all.first_mut()) {
        yes.0 = says.into();
    }
    if let Some((says, is)) = windows::whole(nova, q) {
        all.insert(1.min(all.len()), (says.into(), "", is));
    }
    if windows::is_opening(nova, q.id) {
        all.drain(..all.len().saturating_sub(1));
    }
    all
}

/// Whether its answers have numbers. To allow something is pressed or written out: a digit typed by habit runs nothing.
fn has_numbers(nova: &Nova, thing: ThingId, q: &Question) -> bool {
    !q.many && !q.allows && (q.choices.len() > 1 || nova.desk.nova() == Some(thing))
}

/// The answer that is typed as it is called, or by its number, of more than have a number by its first letters as soon as no
/// other begins so, and to a step that asks for leave a yes or a no in words. It lights up, and Enter gives it: not the digit
/// itself, because "21:30 is better" begins with one too. Where the answers are numbers themselves only their names count.
fn typed(nova: &Nova, thing: ThingId, to: ThingId, q: &Question) -> Option<Answer> {
    if q.wants.is_some() {
        return q.means(nova.desk.paper(to).text);
    }
    let (text, mut all) = (nova.desk.paper(to).text.trim().to_lowercase(), gives(nova, q));
    if text.is_empty() || q.many {
        return None;
    }
    let called = all.iter().position(|it| it.0.to_lowercase() == text);
    let names = || all.iter().any(|it| it.0.parse::<f64>().is_ok());
    let at = called.or_else(|| {
        text.parse::<usize>()
            .ok()?
            .checked_sub(1)
            .filter(|at| has_numbers(nova, thing, q) && *at < all.len().min(rove::NUMBERED) && !names())
    });
    let at = at.or_else(|| {
        let mut fits = (0..all.len()).filter(|at| all[*at].0.to_lowercase().starts_with(&text));
        let one = fits.next().filter(|_| all.len() > rove::NUMBERED);
        one.filter(|_| fits.next().is_none())
    })?;
    Some(all.swap_remove(at).2)
}

/// The answers to a question.
fn answers_id(id: AskId) -> String {
    format!("answers-{}", id.0)
}

/// The keyboard goes from the box to the first answer. False: there is none.
pub fn enter(doc: &mut Document, id: AskId) -> bool {
    let first = doc.get_element_by_id(&answers_id(id)).and_then(|all| doc.tab_stops(all).first().copied());
    first.inspect(|it| doc.focus(*it)).is_some()
}

/// Behind the last answer comes the box again, and before the first one too. The arrows go from one to the next.
fn leave(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    if rove::along(doc, ev, ev.current, ".answers .act", [&[Key::Left, Key::Up], &[Key::Right, Key::Down]]) {
        if let Some(it) = doc.focused() {
            comes_into_sight(doc, it);
        }
        return;
    }
    if ev.key != Some(Key::Tab) || ev.mods.alt || ev.mods.primary || ev.mods.secondary {
        return;
    }
    let all = doc.tab_stops(ev.current);
    let end = if ev.mods.shift { all.first() } else { all.last() };
    if end.copied() == doc.focused() && focus(doc, &box_id(thing)) {
        ev.prevent();
    }
}

/// For which question of several the words in a box began. It may be answered elsewhere before they are sent, and then they are
/// not for the one that opens in its place.
#[derive(Default)]
struct Began(HashMap<ThingId, AskId>);

/// Something was typed in this box while that one is open. `anew`: the box was empty before.
pub fn began(nova: &mut Nova, to: ThingId, open: Option<AskId>, anew: bool) {
    if !anew && is_gone(nova, to) {
        return;
    }
    let all = &mut nova.quiet::<Began>().0;
    match open {
        Some(open) => _ = all.insert(to, open),
        None => _ = all.remove(&to),
    }
}

/// The answer that the words in this box lit may be further down in a long list. This comes with every letter, so it looks only
/// where an open question has more answers than have a number, and there at those alone.
pub fn shows_lit(nova: &mut Nova, to: ThingId) {
    let (_, all) = asked(nova, to);
    let Some(id) = all.first().filter(|q| q.choices.len() > rove::NUMBERED).map(|q| q.id) else { return };
    nova.later(move |doc, _| {
        let all = doc.get_element_by_id(&answers_id(id));
        let lit = all.and_then(|all| doc.query_all_in(all, ".lit-one").ok()?.first().copied());
        if let Some(lit) = lit {
            comes_into_sight(doc, lit);
        }
    });
}

/// With the ones beside it, because the list ends softly and one at its edge could not be read.
fn comes_into_sight(doc: &mut Document, answer: NodeId) {
    let all = doc.parent(answer).map(|it| doc.children(it).to_vec()).unwrap_or_default();
    let at = all.iter().position(|it| *it == answer).unwrap_or(0);
    let beside = [at.checked_sub(1), Some(at + 1)].into_iter().flatten().filter_map(|at| all.get(at).copied());
    for it in beside.chain([answer]) {
        doc.scroll_into_view(it, ScrollBlock::Nearest);
    }
}

/// The one that the words in this box are for waits no more.
fn is_gone(nova: &Nova, to: ThingId) -> bool {
    let began = nova.see::<Began>().0.get(&to);
    began.is_some_and(|it| asked(nova, to).1.iter().all(|q| q.id != *it))
}

#[derive(Clone, Copy)]
pub struct Give {
    thing: ThingId,
    /// The box that it stands at.
    to: ThingId,
    id: AskId,
    free: bool,
    not_before: f64,
}

impl Give {
    fn key(self) -> (ThingId, AskId) {
        (self.thing, self.id)
    }

    /// What stands in the box of a helper within a program answers it: one of the choices, by its name or its number, or own
    /// words where they are an answer. Other words are for the helper.
    pub fn takes_words(self, nova: &Nova) -> bool {
        let (of, all) = asked(nova, self.to);
        let q = all.first().filter(|q| (of, q.id) == self.key());
        q.is_none_or(|q| q.free || typed(nova, of, self.to, q).is_some())
    }

    pub fn answer(self, nova: &mut Nova, answer: Answer) {
        if nova.clock < self.not_before {
            return;
        }
        let (of, all) = asked(nova, self.to);
        let Some(q) = all.first().filter(|q| (of, q.id) == self.key()) else {
            return nova.tell(CHANGED);
        };
        if matches!(answer, Answer::Words(_)) && is_gone(nova, self.to) {
            return nova.tell(CHANGED);
        }
        if let Answer::Words(words) = &answer
            && !several(nova, self.to, of, &all).is_empty()
        {
            card::answers_in_words(nova, (of, q.id), words.clone());
            nova.act(|d| d.typed(self.to, ""));
            return super::compose::sent(nova, self.to);
        }
        let answer = if let Answer::Words(words) = answer {
            let choice = typed(nova, of, self.to, q);
            nova.act(|d| d.typed(self.to, ""));
            let Some(choice) = choice else {
                nova.act(|d| d.answer_in_words(of, self.id, &words));
                return super::compose::sent(nova, self.to);
            };
            choice
        } else {
            answer
        };
        if !windows::answers(nova, self.thing, self.id, &answer)
            || !crate::left::bring::answers(nova, self.thing, self.id, &answer)
            || answer == Answer::Picked(vec![0]) && goal::begins(nova, self.thing, self.id)
        {
            return;
        }
        nova.act_then_type(|d| d.answer(self.thing, self.id, answer));
    }
}

fn answers(doc: &mut Document, at: NodeId, nova: &Nova, give: Give, q: &Question, own: bool) -> NodeId {
    let (id, many, leave_to, messenger) = (q.id, q.many, q.wants.is_some(), nova.desk.nova() == Some(give.thing));
    let ticks = nova.desk.ticked(give.thing, id);
    let all = gives(nova, q);
    let numbers = has_numbers(nova, give.thing, q);
    let lit = if own { typed(nova, give.thing, give.to, q) } else { None };
    // Words in the box go instead of what stands here, so nothing looks as if Enter gave it.
    let writes = !nova.desk.paper(give.to).text.trim().is_empty();
    let long = |says: &str| says.chars().count();
    let short = all.iter().all(|(says, why, _)| why.is_empty() && long(says) <= SHORT);
    let line =
        leave_to || short && all.iter().map(|it| long(&it.0) + AROUND).sum::<usize>() <= LINE[usize::from(messenger)];
    let two = leave_to || all.len() == 2 && !many && line;
    ui!(retain doc, at =>
        <div id={answers_id(id)} class="question-answers" on:keydown={move |doc: &mut Document, ev: &mut Event| leave(doc, ev, give.to)}>
            <div class="answers scrolls" class:soft-end={!line} class:line={line} class:two={two} class:writes-own={writes}>
                for (i, (says, why, is)) in (0..).zip(all), key = i {
                    <button class="act pill" class:main={two && i == 0} class:likely={!many && i == 0} class:lit-one={lit.as_ref() == Some(&is)} class:on={ticks.contains(&i)} role={if many { "checkbox" } else { "button" }}
                        aria-checked={many.then(|| ticks.contains(&i).to_string())} title={if leave_to { Some(&*says) } else { (numbers && i >= rove::NUMBERED as u32).then_some(rove::LETTERS) }}
                        on:click={press(move |n| {
                            if !many { return give.answer(n, is.clone()); }
                            let mut ticks = n.desk.ticked(give.thing, id);
                            if ticks.contains(&i) { ticks.retain(|it| *it != i) } else { ticks.push(i) }
                            n.act(|d| d.ticks(give.thing, id, ticks));
                            n.changed(Show::Box(give.to));
                        })}>
                        <span class:fades={line}>{says}</span>
                        if numbers && i < rove::NUMBERED as u32 { <kbd>{(i + 1).to_string()}</kbd> }
                        if !why.is_empty() { <span class="why">{why}</span> }
                    </button>
                }
                if let Some(says) = q.always {
                    <button class="act bare always" class:lit-one={lit == Some(Answer::AllowAlways)} on:click={press(move |n| give.answer(n, Answer::AllowAlways))}>{says}</button>
                }
            </div>
            if !ticks.is_empty() {
                <button class="act pill main" on:click={press(move |n| {
                    let mut picked = n.desk.ticked(give.thing, id);
                    picked.sort_unstable();
                    give.answer(n, Answer::Picked(picked));
                })}>"Answer"</button>
            }
        </div>
    )
}
