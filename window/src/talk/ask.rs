//! A question of the agent. It is a part of the box, over the field, and moves neither the field nor the talk. An answer is
//! one press, and words of one's own are typed in the field, but never those that were on their way there before it asked.

use std::collections::HashMap;

use nova_desk::{Question, words};
use nova_model::{Answer, AskId, ThingId};
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use super::goal;
use crate::float::Under;
use crate::nova::{Nova, box_id};
use crate::press::{focus, opens, press};
use crate::start::Icon;
use crate::{helpers, plans, windows};

/// An answer longer than this is a sentence and has a line of its own.
const SHORT: usize = 32;
/// So many letters stand beside each other, with what is around each answer counted as some: over a box, and in Nova's glass.
const LINE: [usize; 2] = [84, 50];
const AROUND: usize = 5;
/// A second press comes this soon, in seconds. It is not for the question that took the place of the first.
const TWICE: f64 = 0.35;
/// In a list of those who help one goes on with a key, and an answer is one, too. For so long after a question appears, or
/// after another helper is chosen, no key answers: it was meant for what stood there before.
const READS: f64 = 0.5;

/// What is ticked as an answer, before it is given.
#[derive(Default)]
pub struct Mine {
    ticks: HashMap<AskId, Vec<u32>>,
}

/// What stands over a box, or stood there last.
#[derive(Default)]
pub struct Asked {
    shown: Option<Give>,
    /// The question the words were started for. A new one can take only an empty box.
    own: Option<Give>,
    /// When the last one went.
    gone: Option<f64>,
    /// Since when this one stands there.
    since: f64,
}

/// An answer by its number, with one key.
#[derive(Clone, Copy)]
pub struct ByKey {
    give: Give,
    pub since: f64,
}

impl ByKey {
    pub fn id(self) -> AskId {
        self.give.id
    }

    pub fn gives(self, nova: &mut Nova, nth: usize) {
        if nova.clock < self.since + READS {
            return;
        }
        let (_, all) = asked(nova, self.give.to);
        let one = all.first().filter(|q| q.id == self.give.id).and_then(|q| gives(q).into_iter().nth(nth));
        if let Some((_, _, answer)) = one {
            self.give.answer(nova, answer);
        }
    }
}

/// Whose questions stand at this box, and which. A helper within the program of its session asks through that.
fn asked(nova: &Nova, to: ThingId) -> (ThingId, Vec<Question<'_>>) {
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

/// Whose questions stand at this box, and which. A helper within the program of its session asks through that.
fn asked(nova: &Nova, to: ThingId) -> (ThingId, Vec<Question<'_>>) {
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

impl Asked {
    pub fn open(&self) -> bool {
        self.shown.is_some()
    }

    pub fn id(&self) -> Option<AskId> {
        self.shown.map(|it| it.id)
    }

    /// What is typed in the box answers this one, and what the box says of it.
    pub fn own_words(&self) -> Option<(Give, &'static str)> {
        self.own.map(|it| (it, if it.free { words::OWN_WORDS } else { words::INSTEAD }))
    }

    /// What the box says of the words in it, when they are the answer and none of those that stand there.
    pub fn says(&self, nova: &Nova, thing: ThingId) -> Option<&'static str> {
        let give = self.own.filter(|it| self.shown.map(Give::key) == Some(it.key()))?;
        let (of, all) = asked(nova, thing);
        let q = all.first().filter(|q| q.id == give.id)?;
        let own = !nova.desk.paper(thing).text.trim().is_empty() && typed(nova, of, thing, q).is_none();
        own.then_some(if give.free { words::YOUR_ANSWER } else { words::DO_THIS })
    }

    /// What it asks now.
    pub fn turn(&mut self, nova: &Nova, thing: ThingId) {
        // Until the talk is here nobody knows whether it asked before one came.
        if nova.desk.thing(thing).is_some() && !nova.desk.around(thing).loaded {
            return;
        }
        let (of, all) = asked(nova, thing);
        if self.shown.map(Give::key) != all.first().map(|q| (of, q.id)) {
            if self.open() {
                self.gone = Some(nova.clock);
            }
            let next = self.gone.is_some_and(|at| nova.clock - at < 1.0);
            let not_before = if next { nova.clock + TWICE } else { 0.0 };
            self.since = nova.clock;
            self.shown = all.first().map(|q| Give { thing: of, to: thing, id: q.id, free: q.free, not_before });
        }
        if nova.desk.paper(thing).text.is_empty() || self.own.map(Give::key) == self.shown.map(Give::key) {
            self.own = self.shown;
        }
    }

    /// What a key can answer. Of several things to tick none.
    pub fn by_key(&self, nova: &Nova) -> Option<ByKey> {
        let give = self.shown?;
        let (_, all) = asked(nova, give.to);
        all.first().filter(|q| q.id == give.id && !q.many)?;
        Some(ByKey { give, since: self.since })
    }

    /// Its place, which is empty while nothing is asked.
    pub fn draw(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
        let (to, thing) = (thing, self.shown.map_or(thing, |it| it.thing));
<<<<<<< the-base
        let all = if self.open() { asked(nova, to).1 } else { vec![] };
||||||| 993d694b1b
        let all = if self.open() { nova.desk.questions(thing) } else { vec![] };
=======
        let all = if self.open() { asked(nova, to).1 } else { vec![] };
        let by_key = helpers::of(doc, at).is_some();
>>>>>>> as-it-was
        // One within the program of the session asks through it.
        let by = self.shown.and_then(|it| nova.desk.asker(it.thing, it.id)).unwrap_or(thing);
        let who = nova.desk.thing(by).filter(|_| to != by).map(|it| &*it.name);
        let own = self.own.map(Give::key) == self.shown.map(Give::key);
        let more = all.len().saturating_sub(1);
        let plan = plans::stands(nova, to);
        ui!(retain doc, at =>
            <div class="question-place" class:glass={nova.desk.nova() != Some(to)}>
                for (q, give) in all.first().zip(self.shown).into_iter(), key = q.id.0 {
                    <div class="question" role="group" aria-label={q.text} exit={ExitTransition::class("question-goes")}><div class="question-in">
                        <div class="question-words scrolls">
                            <p class="asked" title={q.why}><i class="needs" aria-hidden="true"><i:asks/></i><span>{goal::asks(nova, thing, q)}</span>
                                if let Some(who) = who { <button class="act bare question-of" title="Show its page" on:click={opens(move |n| helpers::shows(n, to, by))}><span class="fades">{who}</span></button> }
                                if more > 0 { <span class="question-more">{format!("{more} more")}</span> }
                            </p>
                            if nova.desk.begins(thing, q.id).is_some() { {|doc: &mut Document, at| goal::draw(doc, at, nova, thing, q)} } else if (q.needs || q.text == nova_model::SIGN_INS) && !q.why.is_empty() { <p class="why">{q.why}</p> }
                            if let Some(window) = windows::meant(nova, q) { <p class="meant"><i:{Icon::Monitor}/><span class="fades">{window}</span></p> }
                            if let Some(wants) = q.wants.as_ref() { <pre class="output">{wants.whole}</pre> }
                        </div>
                        {|doc: &mut Document, at| answers(doc, at, nova, give, q, own, by_key)}
                    </div></div>
                }
                if all.is_empty() && let Some(it) = plan { {|doc: &mut Document, at| plans::comes(doc, at, nova, it)} }
            </div>
        )
    }
}

/// The answers that are one press: what each says, why, and what it is.
fn gives<'a>(q: &'a Question) -> Vec<(&'a str, &'a str, Answer)> {
    if q.wants.is_none() {
        return (0..).zip(q.choices).map(|(i, it)| (&*it.label, &*it.note, Answer::Picked(vec![i]))).collect();
    }
    vec![(words::ALLOW, "", Answer::Allow), (words::DENY, "", Answer::Deny)]
}

/// Whether its answers have numbers. To allow something is pressed or written out: a digit typed by habit runs nothing.
fn has_numbers(nova: &Nova, thing: ThingId, q: &Question) -> bool {
    !q.many && !q.allows && (q.choices.len() > 1 || nova.desk.nova() == Some(thing))
}

/// The answer that is typed as it is called, or by its number. It lights up, and Enter gives it: not the digit itself, because
/// "21:30 is better" begins with one too. Where the answers are numbers themselves only their names count.
fn typed(nova: &Nova, thing: ThingId, to: ThingId, q: &Question) -> Option<Answer> {
    let (text, mut all) = (nova.desk.paper(to).text.trim().to_lowercase(), gives(q));
    if text.is_empty() || q.many || q.wants.is_some() && nova.desk.nova() != Some(thing) {
        return None;
    }
    let called = all.iter().position(|it| it.0.to_lowercase() == text);
    let names = || all.iter().any(|it| it.0.parse::<f64>().is_ok());
    let at = called.or_else(|| {
        text.parse::<usize>()
            .ok()?
            .checked_sub(1)
            .filter(|at| has_numbers(nova, thing, q) && *at < all.len() && !names())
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

/// Behind the last answer comes the box again, and before the first one too.
fn leave(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    if ev.key != Some(Key::Tab) || ev.mods.alt || ev.mods.primary || ev.mods.secondary {
        return;
    }
    let all = doc.tab_stops(ev.current);
    let end = if ev.mods.shift { all.first() } else { all.last() };
    if end.copied() == doc.focused() && focus(doc, &box_id(thing)) {
        ev.prevent();
    }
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
            return nova.tell("The question changed. Clear the box to start again.");
        };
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
            || answer == Answer::Picked(vec![0]) && goal::begins(nova, self.thing, self.id)
        {
            return;
        }
        nova.my::<Mine>().ticks.remove(&self.id);
        nova.act_then_type(|d| d.answer(self.thing, self.id, answer));
    }
}

/// `by_key`: a digit answers at once, as long as the box is empty.
fn answers(doc: &mut Document, at: NodeId, nova: &Nova, give: Give, q: &Question, own: bool, by_key: bool) -> NodeId {
    let (id, many, leave_to, messenger) = (q.id, q.many, q.wants.is_some(), nova.desk.nova() == Some(give.thing));
    let ticks = nova.see::<Mine>().ticks.get(&id).cloned().unwrap_or_default();
    let all = gives(q);
    let numbers = has_numbers(nova, give.thing, q) || by_key && !q.many;
    let lit = if own { typed(nova, give.thing, give.to, q) } else { None };
    // Words in the box go instead of what stands here, so nothing looks as if Enter gave it.
    let writes = !nova.desk.paper(give.to).text.trim().is_empty();
    let long = |says: &str| says.chars().count();
    let short = all.iter().all(|(says, why, _)| why.is_empty() && long(says) <= SHORT);
    let line =
        leave_to || short && all.iter().map(|it| long(it.0) + AROUND).sum::<usize>() <= LINE[usize::from(messenger)];
    let two = leave_to || all.len() == 2 && !many && line;
    ui!(retain doc, at =>
        <div id={answers_id(id)} class="question-answers" on:keydown={move |doc: &mut Document, ev: &mut Event| leave(doc, ev, give.to)}>
            <div class="answers scrolls" class:soft-end={!line} class:line={line} class:two={two} class:writes-own={writes}>
                for (i, (says, why, is)) in (0..).zip(all), key = i {
                    <button class="act pill" class:main={two && i == 0} class:likely={!many && i == 0} class:lit-one={lit.as_ref() == Some(&is)} class:on={ticks.contains(&i)} role={if many { "checkbox" } else { "button" }}
                        aria-checked={many.then(|| ticks.contains(&i).to_string())} title={leave_to.then_some(says)}
                        on:click={press(move |n| {
                            if !many { return give.answer(n, is.clone()); }
                            let ticks = n.my::<Mine>().ticks.entry(id).or_default();
                            if ticks.contains(&i) { ticks.retain(|it| *it != i) } else { ticks.push(i) }
                        })}>
                        <span class:fades={line}>{says}</span>
                        if numbers && i < 9 { <kbd>{(i + 1).to_string()}</kbd> }
                        if !why.is_empty() { <span class="why">{why}</span> }
                    </button>
                }
                if let Some(says) = q.always {
                    <button class="act bare always" on:click={press(move |n| give.answer(n, Answer::AllowAlways))}>{says}</button>
                }
            </div>
            if !ticks.is_empty() {
                <button class="act pill main" on:click={press(move |n| {
                    let mut picked = n.see::<Mine>().ticks.get(&id).cloned().unwrap_or_default();
                    picked.sort_unstable();
                    give.answer(n, Answer::Picked(picked));
                })}>"Answer"</button>
            }
        </div>
    )
}
