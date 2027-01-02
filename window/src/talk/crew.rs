//! Each helper keeps its sign. Above the box the signs open a floating view.
//! In the talk a turn starts as one line, with details on request.

use std::collections::HashMap;

use nova_desk::{
    Far, Helper, SWARM, View,
    words::{self, Ends},
};
use nova_model::{Copied, Fares, ItemId, Stage, ThingId};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use crate::float::Under;
use crate::left::SIGNS;
use crate::news::News;
use crate::nova::{Nova, now};
use crate::press::{Press, focus, hand, item, opens, press, soon, taken};
use crate::start::Icon;
use crate::{clock, helpers, marks, rove, signs};

/// The sessions whose helpers the person watches, the last one at the end.
#[derive(Default)]
pub struct Watched(Vec<ThingId>);

/// Its name among what the window keeps, and of how many sessions.
const PIECE: &str = "watched";
const MOST: usize = 100;

impl Watched {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.0 =
            kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok()).unwrap_or_default();
    }
}

fn watch(nova: &mut Nova, thing: ThingId, on: bool) {
    let all = &mut nova.my::<Watched>().0;
    all.retain(|it| *it != thing);
    if on {
        all.push(thing);
    }
    all.drain(..all.len().saturating_sub(MOST));
    let bytes = serde_json::to_vec(all).ok();
    nova.keep(PIECE, bytes);
    if !on {
        left(nova, thing);
    } else if nova.see::<Peeks>().over == Some(thing) {
        nova.my::<Peeks>().over = None;
    }
}

/// Whether one chose to watch or the pointer rests there: it folds.
pub fn hides(nova: &mut Nova, thing: ThingId) {
    watch(nova, thing, false);
}

/// The person watches who helps this one.
pub fn watched(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Watched>().0.contains(&thing)
}

/// So long the pointer rests on them before the glass opens, and is away from it before it closes, in milliseconds.
const RESTS: f64 = 600.0;
const LEAVES: f64 = 150.0;

/// What is open only as long as the pointer is there.
#[derive(Default)]
struct Peeks {
    over: Option<ThingId>,
    /// The positions under the pointer when it came into the glass.
    held: HashMap<ThingId, HashMap<String, usize>>,
}

/// A pane can go away without a pointer leave. Only the choice to watch belongs to the session.
pub fn left(nova: &mut Nova, thing: ThingId) {
    let peeks = nova.my::<Peeks>();
    peeks.held.remove(&thing);
    if peeks.over == Some(thing) {
        peeks.over = None;
    }
}

/// One timer on the box. Moving between the line and the glass or closing by hand cancels it.
pub fn pointed(doc: &mut Document, ev: &Event, thing: ThingId, on: Option<bool>) {
    let Some(at) = doc.closest(ev.current, ".box-above") else { return };
    if let Some(timer) = doc.take_state::<stencil_ui::TimerId>(at) {
        doc.cancel_timer_for(at, timer);
    }
    let Some(on) = on else { return };
    let timer = doc.after_for(at, if on { RESTS } else { LEAVES }, move |doc| {
        soon(doc, move |n| {
            if on && !shown(n, thing) {
                n.my::<Peeks>().over = Some(thing);
            }
            if !on && n.see::<Peeks>().over == Some(thing) {
                left(n, thing);
            }
        })
    });
    doc.set_state(at, timer);
}

/// The glass is there: the person chose to watch, or the pointer rests there.
pub fn shown(nova: &Nova, thing: ThingId) -> bool {
    watched(nova, thing) || nova.see::<Peeks>().over == Some(thing)
}

/// A press keeps a preview open. Only another press hides it.
fn button(nova: &Nova, thing: ThingId) -> (bool, bool, &'static str) {
    let (on, open) = (watched(nova, thing), shown(nova, thing));
    (
        on,
        open,
        if on {
            "Hide who helps"
        } else if open {
            "Keep watching"
        } else {
            "Watch who helps"
        },
    )
}

fn toggle(doc: &mut Document, ev: &Event, thing: ThingId, on: bool) {
    pointed(doc, ev, thing, None);
    hand(doc, move |n| {
        watch(n, thing, !on);
        n.focus_box();
    });
}

/// The sign, by which the keyboard finds it.
pub fn switch(thing: ThingId) -> String {
    format!("crew-{thing}")
}

pub fn changed(news: &News) -> bool {
    news.own::<Watched>() || news.own::<Opened>() || news.own::<Peeks>()
}

pub struct Crew {
    all: Vec<Helper>,
    /// How each stands, in the order they were started. Nothing for fewer than a swarm.
    field: Vec<Cell>,
    /// Who is done has no line over the box (decided 118), but it goes from there only when the pointer is away.
    gone: Vec<String>,
    /// The parts of the work that several do, when there is more than one, and which of them is open.
    parts: Vec<String>,
    opened: Option<String>,
    /// Who of them has a line in the block of the talk.
    lines: Vec<ThingId>,
}

/// What stands there: one that helps, or all of one part.
enum Stand<'a> {
    One(&'a Helper),
    /// A member of the open part. A helper that needs the person stands on its own instead.
    Of(&'a Helper),
    Part(&'a str, Vec<&'a Helper>),
}

/// All that the line of one shows and does.
#[derive(PartialEq)]
pub struct Shows(Box<(Helper, Fares, Option<Stops>, bool, Option<String>)>);

impl Shows {
    pub fn of(nova: &Nova, thing: ThingId, it: &Helper) -> Self {
        let copy = it.copy.as_ref().and(it.thing).and_then(|of| nova.desk.thing(of)).map(|it| it.name.clone());
        let (stops, gave_up) = (stops(nova, thing, it), gave_up(nova, thing, it));
        Self(Box::new((it.clone(), it.fares(now()), stops, gave_up, copy)))
    }
}

/// All that a card shows and does. While it is the same the card is not built again: with a hundred at work one of them takes
/// a step twenty times in a second, and the other ninety-nine are as they were.
#[derive(PartialEq)]
enum Looks {
    One(Shows),
    Part(Vec<(Fares, bool, bool, bool)>, bool),
}

/// Which part of its work a session has open here.
#[derive(Default)]
struct Opened(HashMap<ThingId, String>);

impl Crew {
    /// Nothing when none of them runs or wants something: what came of them stands in the talk. That one failed is said until
    /// the person begins something else.
    pub fn of(nova: &Nova, thing: ThingId) -> Option<Self> {
        let mut all = nova.desk.helping(thing);
        // What only runs on has a sign of its own.
        all.retain(|it| it.runs.is_none());
        let here = |it: &Helper| it.stays(thing) || it.failed || undo_goes(it).is_some();
        if !all.iter().any(here) {
            return None;
        }
        if nova.desk.entry(thing).is_some_and(|it| it.away) {
            all.iter_mut().for_each(|it| it.heard = None);
        }
        all.sort_by_key(|it| (it.since, it.thing));
        let field = if all.len() >= SWARM { all.iter().map(Cell::of).collect() } else { vec![] };
        Helper::in_order(&mut all, now());
        all.sort_by_key(|it| it.thing != Some(thing));
        let held = nova.see::<Peeks>().held.get(&thing);
        if let Some(held) = held {
            all.sort_by_cached_key(|it| held.get(&it.key()).copied().unwrap_or(usize::MAX));
        }
        let over = all.iter().filter(|it| !here(it)).map(Helper::key);
        Some(Self {
            gone: over.filter(|it| held.is_none_or(|held| !held.contains_key(it))).collect(),
            parts: parts(&all),
            all,
            field,
            opened: nova.see::<Opened>().0.get(&thing).cloned(),
            lines: vec![],
        })
    }

    /// Those that helped with one work, in its block in the talk, as they were sent.
    pub fn of_job(all: Vec<Helper>, lines: Vec<ThingId>) -> Self {
        Self { all, field: vec![], gone: vec![], parts: vec![], opened: None, lines }
    }

    /// Those of a block that have a line. One without a page has none of its own, and is said all the same.
    fn in_block(&self) -> Vec<Stand<'_>> {
        let has = |it: &&Helper| it.thing.is_none_or(|it| self.lines.contains(&it));
        self.all.iter().filter(has).map(Stand::One).collect()
    }

    /// Several parts have a card each, and behind the open one stand those that do it. Whoever needs the person or failed
    /// stands before them, whatever part it is of. Who is done is only in the numbers.
    fn stands(&self) -> Vec<Stand<'_>> {
        let calls = |it: &Helper| matches!(it.fares(now()), Fares::Needs | Fares::Stopped { failed: true });
        let here = |it: &&Helper| !self.gone.contains(&it.key());
        let alone = |it: &&Helper| calls(it) || !self.parts.contains(&it.part);
        let mut all: Vec<_> = self.all.iter().filter(here).filter(alone).map(Stand::One).collect();
        for part in &self.parts {
            let its: Vec<_> = self.all.iter().filter(|it| it.part == *part).collect();
            if !its.iter().any(here) {
                continue;
            }
            let open = if self.opened.as_ref() == Some(part) {
                its.iter().copied().filter(here).filter(|it| !calls(it)).collect()
            } else {
                vec![]
            };
            all.push(Stand::Part(part, its));
            all.extend(open.into_iter().map(Stand::Of));
        }
        all
    }

    /// How many still run. It speaks only when somebody needs the person or failed, and never of those that are done. What the
    /// session itself came to stands there in words.
    pub fn sign(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, faces: bool) -> NodeId {
        let (ends, needs) = (Ends::helpers(&self.all), self.all.iter().any(|it| it.asks));
        let own = self.all.first().filter(|it| it.thing == Some(thing) && !needs && ends.over == ends.all);
        let broke = ends.broke().filter(|_| !needs && own.is_none());
        let (on, open, title) = button(nova, thing);
        let stack = faces && own.is_none() && ends.over < ends.all;
        let says = match (own, &broke) {
            (Some(it), _) if nova.desk.is_fork(thing) => {
                it.copy.as_ref().map_or_else(String::new, |it| words::copied(it, false, false))
            }
            (Some(it), _) => it.does.clone(),
            (_, Some(broke)) => broke.clone(),
            _ if needs => words::in_short(&self.all),
            _ if ends.over == ends.all => ends.halted().unwrap_or_default(),
            _ if stack => String::new(),
            _ => (ends.all - ends.over).to_string(),
        };
        if let Some(left) = self.all.iter().filter_map(undo_goes).min() {
            doc.debounce(at, left as f64 + 20.0, move |doc| hand(doc, move |n| n.changed(nova_desk::Show::Box(thing))));
        }
        let heard = format!(
            "{}: {}",
            self.called(nova, thing),
            marks::listed(&[&words::in_short(&self.all), &broke.clone().unwrap_or_default()])
        );
        ui!(retain doc, at =>
            <button id={switch(thing)} class="over-sign crew-switch digits" class:on={on && !nova.is_open_in_box(thing)} class:calls-you={needs} class:broke={broke.is_some()} aria-expanded={open.to_string()} aria-pressed={on.to_string()} title={title} aria-label={heard}
                on:pointerenter={move |doc: &mut Document, ev: &mut Event| pointed(doc, ev, thing, Some(true))}
                on:pointerleave={move |doc: &mut Document, ev: &mut Event| pointed(doc, ev, thing, None)}
                on:click={move |doc: &mut Document, ev: &mut Event| toggle(doc, ev, thing, on)}>
                if stack {
                    {|doc: &mut Document, at| stack_of(doc, at, thing, &self.all, says.is_empty())}
                } else { <i:{match own { Some(_) if nova.desk.is_fork(thing) => Icon::Diff, Some(_) => Icon::Goal, None => Icon::Users }}/> }
                if !says.is_empty() { <span>{says}</span> }
            </button>
        )
    }

    /// Its sign has more to say than that they are at it: one failed.
    pub fn says_more(&self) -> bool {
        Ends::helpers(&self.all).failed > 0
    }

    fn called(&self, nova: &Nova, thing: ThingId) -> &'static str {
        if nova.desk.nova() == Some(thing) { "What goes on" } else { "Who helps" }
    }

    /// All of them on one glass over the line, as long as the person wants to watch: how far they are in numbers, and under that
    /// a line for each.
    pub fn glass(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
        let keys: Vec<_> = self.all.iter().map(Helper::key).collect();
        let (stands, ends) = (self.stands(), Ends::helpers(&self.all));
        let since = self.all.iter().filter(|it| it.took.is_none()).map(|it| it.since).min();
        let steps: usize = self.all.iter().map(|it| it.steps as usize).sum();
        let files: usize = self.all.iter().filter_map(|it| it.copy.as_ref()).map(|it| it.changed as usize).sum();
        let done = if ends.done() > 0 { format!("{} of {}", ends.done(), ends.all) } else { ends.all.to_string() };
        let helpers = match (ends.done(), ends.all) {
            (0, 1) => "helper",
            (0, _) => "helpers",
            (_, 1) => "helper done",
            _ => "helpers done",
        };
        let counts = [(steps, "step", "steps"), (files, "file changed", "files changed")];
        let sums = |doc: &mut Document, at: NodeId| {
            ui!(retain doc, at =>
                <div class="crew-sums digits">
                    if self.all.iter().any(|it| it.thing != Some(thing)) { <span class="crew-sum"><b>{|doc: &mut Document, at| crate::count::bare(doc, at, &done)}</b><span>{helpers}</span></span> }
                    if let Some(since) = since { <span class="crew-sum"><b>{|doc: &mut Document, at| clock::short(doc, at, since)}</b><span>"at work"</span></span> }
                    for (count, one, more) in counts.into_iter().filter(|it| it.0 > 0), key = one { <span class="crew-sum"><b>{|doc: &mut Document, at| crate::count::bare(doc, at, &count.to_string())}</b><span>{if count == 1 { one } else { more }}</span></span> }
                    <span class="with-grows"></span>
                    if self.all.iter().filter(|it| it.thing.is_some_and(|it| it != thing)).count() > 1 && nova.desk.nova() != Some(thing) {
                        <button id="crew-see" class="icon mid" title="See all" aria-label="See all" on:click={press(move |n| helpers::sees(n, thing))}><i:{Icon::List}/></button>
                    }
                </div>
            )
        };
        ui!(retain doc, at =>
            <div retain="fragment" class="crew-glass" class:gives-way={nova.is_open_in_box(thing)} role="group" aria-label={self.called(nova, thing)}
                on:pointerenter={move |doc: &mut Document, _: &mut Event| {
                    let held = keys.iter().cloned().zip(0..).collect();
                    soon(doc, move |n| _ = n.my::<Peeks>().held.insert(thing, held));
                }}
                on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| _ = n.my::<Peeks>().held.remove(&thing))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Escape) && doc.query_all(".sheet:not(.bye)").is_ok_and(|it| it.is_empty()) {
                    taken(ev);
                    pointed(doc, ev, thing, None);
                    hand(doc, move |n| { watch(n, thing, false); n.later(move |doc, _| _ = focus(doc, &switch(thing))); });
                } else {
                    rove::along(doc, ev, ev.current, ".helper:not([disabled])", [&[Key::Up], &[Key::Down]]);
                }}>
                {|doc: &mut Document, at| super::head::draw(doc, at, thing, "who helps", None, &sums)}
                if !self.field.is_empty() { {|doc: &mut Document, at| comb(doc, at, thing, &self.field)} }
                <div class="crew-list scrolls">{|doc: &mut Document, at| self.cards(doc, at, nova, thing, &stands)}</div>
            </div>
        )
    }

    fn cards(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, stands: &[Stand]) -> NodeId {
        ui!(retain doc, at =>
            <div class="crew-row">
                for it in stands.iter(), key = it.key() { <div class="crew-card" class:crew-of={matches!(it, Stand::Of(_))} memo={self.looks(nova, thing, it)}>{|doc: &mut Document, at| match it {
                    Stand::One(it) | Stand::Of(it) => helps(doc, at, nova, thing, it, true),
                    Stand::Part(part, its) => self.part(doc, at, thing, part, its),
                }}</div> }
            </div>
        )
    }

    /// Under each other in the talk, a line for each, and of many the way to the others.
    pub fn block(&self, doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
        let (stands, more) = (self.in_block(), self.all.len());
        let more = more - stands.len();
        // What they do begins in one column, behind the longest name, also of one that has no line yet.
        let letters = self.all.iter().map(|it| it.does.chars().count()).max().unwrap_or(0).min(28);
        let mut lines = NodeId::default();
        let node = ui!(retain doc, at =>
            <div retain="fragment" class="who-helps" style:--letters={letters} role="group" aria-label={self.called(nova, thing)}
                on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".helper:not([disabled])", [&[Key::Up], &[Key::Down]])}>
                <div ref={&mut lines} class="job-lines">
                    for (n, it) in stands.iter().enumerate(), key = it.key() {
                        <div class="crew-card" style:--at={n} exit={ExitTransition::class("bye")}>
                            <div class="job-line" memo={self.looks(nova, thing, it)}>{|doc: &mut Document, at| match it {
                                Stand::One(it) => helps(doc, at, nova, thing, it, false),
                                _ => at,
                            }}</div>
                        </div>
                    }
                </div>
                if more > 0 { <button class="act bare job-more digits" on:click={press(move |n| helpers::sees(n, thing))}>{format!("{more} more")}</button> }
            </div>
        );
        passes(doc, lines, stands.iter().map(Stand::key).collect());
        node
    }

    fn looks(&self, nova: &Nova, thing: ThingId, it: &Stand) -> Looks {
        match it {
            Stand::One(it) | Stand::Of(it) => Looks::One(Shows::of(nova, thing, it)),
            Stand::Part(part, its) => Looks::Part(
                its.iter().map(|it| (it.fares(now()), it.asks, it.took.is_some(), it.away.is_some())).collect(),
                self.opened.as_deref() == Some(*part),
            ),
        }
    }

    /// All of one part as one card, with how many are done and no time, as for a swarm. A press shows who does it, behind it.
    fn part(&self, doc: &mut Document, at: NodeId, thing: ThingId, part: &str, its: &[&Helper]) -> NodeId {
        let open = self.opened.as_deref() == Some(part);
        let works = its.iter().any(|it| works(it));
        let ends = Ends::of(its.iter().map(|it| (it.fares(now()), it.took.is_some())));
        let (done, broke, halted) = (ends.says(), ends.broke().unwrap_or_default(), ends.halted().unwrap_or_default());
        let says = marks::listed(&[&done, &broke, &halted]);
        // Who asks has a line of its own.
        let of = its.iter().find(|it| it.took.is_none() && !it.asks).unwrap_or(&its[0]);
        let sign = |doc: &mut Document, at| sign(doc, at, of);
        let step = |doc: &mut Document, at| {
            let says = |doc: &mut Document, at| crate::count::bare(doc, at, &says);
            ui!(retain doc, at => <span class="helper-step digits">{|doc: &mut Document, at| lit(doc, at, works, &says)}</span>)
        };
        let name = part.to_owned();
        card(
            doc,
            at,
            &Card {
                id: None,
                sign: &sign,
                picture: None,
                name: part,
                kind: "",
                on: None,
                step: &step,
                time: None,
                end: None,
                acts: None,
                heard: marks::listed(&[part, &says, if open { "open" } else { "" }]),
                title: format!("{part}\n{says}"),
                class: if open { "crew-opened" } else { "" },
                goes: Some(press(move |n| {
                    let all = &mut n.my::<Opened>().0;
                    if open {
                        all.remove(&thing);
                    } else {
                        all.insert(thing, name.clone());
                    }
                })),
            },
        )
    }
}

/// Those that had a line in this block the last time.
struct Had(Vec<(String, NodeId)>);

/// So high is a line in a block.
const LINE: f32 = 30.0;

/// One gave its line to another: those under it come up over it in one movement, and the new one comes in with them at the end.
/// The edge of what comes up covers the one that goes, so that their words never mix.
fn passes(doc: &mut Document, lines: NodeId, has: Vec<String>) {
    let had = doc.take_state::<Had>(lines).map(|it| it.0).unwrap_or_default();
    let cards: Vec<_> = doc.children(lines).iter().copied().filter(|it| !doc.has_class(*it, "bye")).collect();
    let has: Vec<_> = has.into_iter().zip(cards).collect();
    let now = |key: &String| has.iter().position(|it| it.0 == *key);
    let gone = had.iter().filter(|it| now(&it.0).is_none()).count();
    if gone > 0 && !crate::pace::at_once(doc) {
        let line = LINE * doc.current_zoom(lines);
        for (n, (key, node)) in has.iter().enumerate() {
            let from = had.iter().position(|it| it.0 == *key);
            doc.toggle_class(*node, "comes", from.is_none());
            let by = from.map_or(gone as f32, |from| from as f32 - n as f32);
            if by != 0.0 {
                crate::glide::goes(doc, *node, Vec2::new(0.0, by * line), crate::glide::SLIDES);
            }
        }
        for (n, (_, node)) in had.iter().enumerate().filter(|it| now(&it.1.0).is_none()) {
            // Under the last one that stays the new ones come.
            let under = had[n..].iter().enumerate().find_map(|(i, it)| Some((n + i, now(&it.0)?)));
            let (from, to) = under.unwrap_or((had.len(), had.len() - gone));
            let over = [from, to].map(|edge| (n as f32 - edge as f32) * line);
            crate::glide::closes(doc, *node, 0.0, over);
        }
    }
    doc.set_state(lines, Had(has));
}

/// So long the tick of one that is done stands there, and the model of one that begins, in milliseconds.
const TICKS: f64 = 1_200.0;
const NAMED: i64 = 4_000;

/// So long one can take back over the box what went into the project, in milliseconds. Then only in the talk of that helper.
const UNDO: i64 = 60_000;

/// How long "Undo" of this one still stands over the box.
fn undo_goes(it: &Helper) -> Option<i64> {
    let taken = it.copy.as_ref().filter(|_| it.undoes())?.taken?;
    // The clock of its computer can go otherwise.
    Some(UNDO - (now() - taken).abs()).filter(|left| *left > 0)
}

/// Who was seen at work here, and since when each of them is done. Not every program says how long one took.
#[derive(Default)]
struct Stood(HashMap<String, Option<f64>>);

/// Those at work, one over the other. Whoever needs the person is always among them, and one that is done has its tick
/// before it goes. `counts`: no words beside them say already what matters most.
fn stack_of(doc: &mut Document, at: NodeId, thing: ThingId, all: &[Helper], counts: bool) -> NodeId {
    let mut stood = doc.take_state::<Stood>(at).unwrap_or_default();
    stood.0.retain(|key, _| all.iter().any(|it| it.key() == *key));
    for it in all {
        if it.took.is_none() {
            stood.0.insert(it.key(), None);
        } else if let Some(done) = stood.0.get_mut(&it.key()) {
            done.get_or_insert(doc.now);
        }
    }
    let (clock, now) = (doc.now, now());
    let ticks = |it: &Helper| Some((*stood.0.get(&it.key())?)? + TICKS - clock).filter(|left| *left > 0.0);
    let named = |it: &Helper| {
        Some((it.since + NAMED - now) as f64).filter(|left| (1.0..=NAMED as f64).contains(left) && it.took.is_none())
    };
    let mut seen: Vec<_> = all.iter().filter(|it| it.took.is_none() || ticks(it).is_some()).collect();
    seen.sort_by_key(|it| (!it.asks, it.since, it.thing));
    // A tick that goes in a moment makes no number.
    let works = seen.iter().filter(|it| it.took.is_none()).count();
    let signs = if works > SIGNS { SIGNS - 1 } else { SIGNS };
    let more = seen.iter().skip(signs).filter(|it| it.took.is_none()).count();
    seen.truncate(signs);
    // Whoever needs the person is what the line is about then.
    let calls = all.iter().any(|it| it.asks || it.failed);
    let by =
        all.iter().filter(|_| !calls).filter(|it| !it.by.is_empty() && named(it).is_some()).max_by_key(|it| it.since);
    let next = all.iter().filter_map(|it| ticks(it).or_else(|| named(it))).reduce(f64::min);
    let node = ui!(retain doc, at =>
        <span class="helper-stack">
            <span class="stack-signs" style={format!("--of: {}", seen.len())}>
                for (n, it) in seen.into_iter().enumerate(), key = it.key() {
                    <span class="waits-one" style={format!("--n: {n}")} title={(!it.by.is_empty()).then(|| marks::listed(&[&it.does, &it.by]))} data-tab-thing={it.thing.map(|id| id.to_string())} exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| sign(doc, at, it)}</span>
                }
            </span>
            if counts && more > 0 { <span class="stack-more digits">{|doc: &mut Document, at| crate::count::bare(doc, at, &format!("+{more}"))}</span> }
            if let Some(it) = by { <span class="stack-by" exit={ExitTransition::class("bye")}>{&it.by}</span> }
        </span>
    );
    doc.set_state(at, stood);
    if let Some(next) = next {
        doc.debounce(node, next + 20.0, move |doc| hand(doc, move |n| n.changed(nova_desk::Show::Box(thing))));
    }
    node
}

/// What the session does while it only waits for them: their signs, since when, and for whom. A press opens the glass.
/// `alone`: they have no other sign.
pub fn waits(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    thing: ThingId,
    all: &[Helper],
    (since, says): (nova_model::Ms, &str),
    alone: bool,
) -> NodeId {
    let (on, open, title) = button(nova, thing);
    let (needs, mut lit) = (all.iter().any(|it| it.asks), None);
    // One stopped the session, and these work on.
    let stops = nova.desk.help_to_stop(thing);
    let node = ui!(retain doc, at =>
        <div class="talk-does" class:calls-you={needs} role="status" aria-label={says}>
            <button id={if alone { switch(thing) } else { format!("waits-{thing}") }} class="talk-runs" class:crew-switch={alone} aria-expanded={open.to_string()} aria-pressed={on.to_string()} title={title}
                on:pointerenter={move |doc: &mut Document, ev: &mut Event| pointed(doc, ev, thing, Some(true))}
                on:pointerleave={move |doc: &mut Document, ev: &mut Event| pointed(doc, ev, thing, None)}
                on:click={move |doc: &mut Document, ev: &mut Event| toggle(doc, ev, thing, on)}>
                {|doc: &mut Document, at| stack_of(doc, at, thing, all, true)}
                <span class="talk-since">{|doc: &mut Document, at| clock::draw(doc, at, since)}</span>
                if needs { <span class="talk-says fades">{says}</span> } else { <span ref={&mut lit} class="talk-says brief fades">{says}</span> }
            </button>
            if !stops.is_empty() { <button class="act bare stops-them" on:click={{
                let stops = stops.clone();
                press(move |n| n.act_then_type(|d| stops.iter().for_each(|it| d.stop(*it))))
            }}>{words::stop_them(stops.len())}</button> }
        </div>
    );
    clock::shine(doc, lit, clock::Light::Words);
    node
}

/// The parts of the work that several do, when there is more than one. They stay where they are, whoever of them asks.
pub fn parts(all: &[Helper]) -> Vec<String> {
    let mut parts: Vec<String> = vec![];
    for it in all {
        if !it.part.is_empty()
            && !parts.contains(&it.part)
            && all.iter().filter(|other| other.part == it.part).count() > 1
        {
            parts.push(it.part.clone());
        }
    }
    if parts.len() < 2 {
        parts.clear();
    }
    parts.sort_by_key(|part| all.iter().filter(|it| it.part == *part).map(|it| (it.since, it.thing)).min());
    parts
}

impl Stand<'_> {
    fn key(&self) -> String {
        match self {
            Self::One(it) | Self::Of(it) => it.key(),
            Self::Part(part, _) => format!("part {part}"),
        }
    }
}

/// What draws one part of a card.
pub type Part<'a> = &'a dyn Fn(&mut Document, NodeId) -> NodeId;

/// One thing that goes on beside the talk, as a card in the row over the box: its sign and name with the time at the end, and
/// under that what it does now.
pub struct Card<'a> {
    pub id: Option<String>,
    pub sign: Part<'a>,
    /// A small picture of it, 44 by 28, in the place of the sign.
    pub picture: Option<Part<'a>>,
    pub name: &'a str,
    pub kind: &'a str,
    /// The computer that it works on, when that is another one.
    pub on: Option<&'a (nova_model::computer::Kind, String)>,
    pub step: Part<'a>,
    pub time: Option<Part<'a>>,
    /// Comes with the pointer, in the place of the time.
    pub end: Option<Part<'a>>,
    /// What one can do with what came of it, behind the step.
    pub acts: Option<Part<'a>>,
    pub heard: String,
    pub title: String,
    /// `calls-you`, `silent`, `broke`.
    pub class: &'a str,
    pub goes: Option<Press>,
}

pub fn card(doc: &mut Document, at: NodeId, it: &Card) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let goes = it.goes.clone().unwrap_or_else(|| press(|_| ()));
    ui!(retain doc, at =>
        <div class={format!("helps {}", it.class)}>
            <button id={it.id.clone()} class="helper" title={it.title.clone()} aria-label={it.heard.clone()} disabled={it.goes.is_none()} on:click={Press::clone(&goes)}>
                if let Some(picture) = it.picture { <span class="helper-picture">{|doc: &mut Document, at| picture(doc, at)}</span> } else { <span class="helper-sign">{|doc: &mut Document, at| (it.sign)(doc, at)}</span> }
                <span class="helper-says">
                    <span class="helper-first">
                        <span class="helper-name"><span class="fades">{it.name}</span>if !it.kind.is_empty() { <span class="helper-role">{it.kind}</span> }</span>
                        if let Some((made, name)) = it.on { <span class="helper-on" title={name.clone()}><i:{marks::computer(*made)}/></span> }
                        if let Some(time) = it.time { <span class="helper-time">{|doc: &mut Document, at| time(doc, at)}</span> }
                    </span>
                    <span retain="fragment" class="helper-now fades">{|doc: &mut Document, at| (it.step)(doc, at)}</span>
                </span>
            </button>
            if let Some(end) = it.end { <span class="helper-end">{|doc: &mut Document, at| end(doc, at)}</span> }
            if let Some(acts) = it.acts { {|doc: &mut Document, at| acts(doc, at)} }
        </div>
    )
}

fn works(it: &Helper) -> bool {
    it.took.is_none() && !it.asks && it.away.is_none()
}

/// It is what the session itself worked towards, and it did not get there.
fn gave_up(nova: &Nova, thing: ThingId, it: &Helper) -> bool {
    it.thing == Some(thing)
        && nova.desk.thing(thing).and_then(|it| it.goal.as_ref()).is_some_and(|it| it.is == Stage::Stopped)
}

/// A helper or what the session itself has, as such a card.
/// A press goes to its talk. `glass`: it stands over the box, where the light of the line there goes over what it does.
pub fn helps(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Helper, glass: bool) -> NodeId {
    let (to, gave_up) = (it.thing.filter(|to| *to != thing), gave_up(nova, thing, it));
    let copy =
        it.copy.as_ref().map(|copy| words::copied(copy, it.took.is_none(), it.no_env)).filter(|it| !it.is_empty());
    let told = it.copy.as_ref().map(|copy| words::copy_told(copy)).unwrap_or_default();
    let steps = if it.steps > 0 { words::many(it.steps as usize, "step", "steps") } else { String::new() };
    // All of it, also what has no room in the card.
    let does = does(it, copy.as_deref());
    // Of a computer that is away the last thing known, too.
    let said = if it.away.is_some() { marks::listed(&[&does, &it.line]) } else { does.clone() };
    let ran = it.took.and_then(words::took).map(|took| format!("Took {took}")).unwrap_or_default();
    let whole = if it.whole.is_empty() { &it.does } else { &it.whole };
    let on = it.on.as_ref().map_or("", |it| &*it.1);
    let title = [marks::listed(&[whole, &it.role, &it.by, on, &steps, &ran]), said, told]
        .into_iter()
        .filter(|it| !it.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let stands = it.fares(now());
    let stop = stops(nova, thing, it);
    let (copied, time) = (it.waits() || it.undoes(), |doc: &mut Document, at| time(doc, at, it));
    let sign = |doc: &mut Document, at| if gave_up { over(doc, at, true, false) } else { sign(doc, at, it) };
    // Where its session is on that computer too, the line over the box says so for both (decided 67).
    let said = it.away.is_some() && it.away == nova.desk.absent_from(thing);
    let step = |doc: &mut Document, at| step(doc, at, it, &does, glass, said);
    let end = |doc: &mut Document, at| {
        let Some(stop) = stop else { return at };
        ui!(retain doc, at => <button class="icon helper-stop" title={words::STOP} aria-label={format!("Stop {}", it.does)} on:click={press(move |n| n.act_then_type(|d| stop.does(d)))}><i:stop/></button>)
    };
    let of = it.thing.zip(it.copy.as_ref()).filter(|_| copied);
    let next = it.next(thing);
    let acts = |doc: &mut Document, at| {
        if let Some(id) = it.thing.filter(|_| it.starts.is_some()) {
            starts(doc, at, id, it, if glass { "glass" } else { "card" })
        } else if let Some(id) = it.thing.filter(|_| !next.is_empty() || it.elsewhere.is_some()) {
            goes_on(doc, at, id, next, it.elsewhere.as_ref(), &it.does)
        } else {
            of.map_or(at, |(of, copy)| {
                take_over(doc, at, of, nova.desk.thing(of).map_or(&it.does, |it| &it.name), copy)
            })
        }
    };
    let heard = marks::listed(&[&it.does, &it.by, on, &does]);
    let node = card(
        doc,
        at,
        &Card {
            id: None,
            sign: &sign,
            picture: None,
            name: &it.does,
            // What its program calls the kind of it nobody else knows. That stands on its page.
            kind: if works(it) { &it.by } else { "" },
            // The sign of one that is away names it already.
            on: it.on.as_ref().filter(|_| it.away.is_none()),
            step: &step,
            time: (!copied).then_some(&time as Part),
            end: stop.is_some().then_some(&end as Part),
            acts: (of.is_some() || !next.is_empty() || it.starts.is_some() || it.elsewhere.is_some())
                .then_some(&acts as Part),
            heard: heard.clone(),
            title,
            class: match stands {
                Fares::Needs if it.asks => "calls-you",
                Fares::Quiet => "silent",
                Fares::Stopped { failed: true } => "broke",
                Fares::Done | Fares::Aside | Fares::Stopped { .. } => "crew-over",
                _ => "",
            },
            goes: to.map(|to| opens(move |n| helpers::shows(n, thing, to))),
        },
    );
    if let Some(button) = doc.query_all_in(node, ".helper").into_iter().flatten().next() {
        let heard = if it.away.is_some() { marks::listed(&[&it.does, &it.by]) } else { heard };
        signs::hears_gone(doc, button, heard, it.away.as_ref());
    }
    node
}

/// What it does now or what came of it, in words.
pub fn does(it: &Helper, copy: Option<&str>) -> String {
    match copy {
        _ if let Some(who) = &it.away => who.says(),
        _ if it.fares(0) == Fares::Aside => words::ASIDE.into(),
        _ if it.asks && it.took.is_none() && !it.question.is_empty() => it.question.clone(),
        _ if it.asks && it.took.is_none() => "Needs you".into(),
        Some(copy) if it.took.is_some() => copy.into(),
        _ if !it.line.is_empty() => it.line.clone(),
        _ if it.took.is_none() => words::AT_WORK.into(),
        _ if it.failed => "Did not get to its end".into(),
        _ => "Done".into(),
    }
}

/// Of one or several that work no more: nothing where nothing went wrong and not all is done.
pub fn over(doc: &mut Document, at: NodeId, failed: bool, stopped: bool) -> NodeId {
    if stopped && !failed {
        ui!(retain doc, at => <i class="sign-shape"></i>)
    } else {
        signs::helper(doc, at, None, if failed { Far::Stopped } else { Far::Done })
    }
}

/// So long ago at most it was done just now.
const JUST: i64 = 2_000;

/// Its own sign as long as it is at it, and what came of it then. A light goes over those at work, and once more over one that
/// is done.
pub fn sign(doc: &mut Document, at: NodeId, it: &Helper) -> NodeId {
    let fares = it.fares(now());
    let far = match fares {
        _ if it.asks => Far::Waits,
        _ if it.took.is_some() && it.failed => Far::Stopped,
        Fares::Waits | Fares::Stopped { failed: false } if it.limit && it.away.is_none() => Far::Limit,
        // As its turn has it in the talk. Its own drawing would be pale here, and one of these looks like a warning.
        Fares::Aside | Fares::Stopped { failed: false } if it.took.is_some() => {
            return ui!(retain doc, at => <i:{Icon::Stopped} class="sign-shape sign-stopped"/>);
        }
        _ if it.took.is_some_and(|took| (0..JUST).contains(&(now() - it.since - took))) => return signs::done(doc, at),
        _ if it.took.is_some() => Far::Done,
        // It has nothing in hand itself, as a session that waits, and has the same sign.
        Fares::Waits if it.away.is_none() => return ui!(retain doc, at => <i:waits class="sign-shape"/>),
        _ if it.away.is_some() || rests(fares) => return its(doc, at, it, true),
        _ if it.alone => return its(doc, at, it, false),
        _ => return signs::works(doc, at, it.who),
    };
    signs::helper(doc, at, it.thing, far)
}

/// Whose work it is. A session that helps nobody has the sign of one, as where it says something (`passed`).
fn its(doc: &mut Document, at: NodeId, it: &Helper, rests: bool) -> NodeId {
    if it.alone {
        return ui!(retain doc, at => <i:{Icon::MessageSquare} class="sign-shape"/>);
    }
    signs::who(doc, at, it.who, rests)
}

pub fn time(doc: &mut Document, at: NodeId, it: &Helper) -> NodeId {
    if let Some(took) = it.took {
        ui!(retain doc, at => <span class="digits clock">{words::took_them(clock::seconds(it.since, it.since + took)).unwrap_or_default()}</span>)
    } else {
        // Of a computer that is away one knows since when, and not what goes on there.
        clock::short(doc, at, it.away.as_ref().map_or(it.since, |it| it.seen))
    }
}

/// Words over the box while somebody works on them, under the light of the line there. Who is done has others, without it.
fn lit(doc: &mut Document, at: NodeId, works: bool, says: Part) -> NodeId {
    if !works {
        return ui!(retain doc, at => <span>{|doc: &mut Document, at| says(doc, at)}</span>);
    }
    let node = ui!(retain doc, at => <span class="step-lit">{|doc: &mut Document, at| says(doc, at)}</span>);
    clock::shine(doc, Some(node), clock::Light::Words);
    node
}

/// Its newest step, and since when nothing came of it. `over` the box it has the light of the line there, and in the talk that
/// of the titles at the left. `said`: who is away is said already.
/// Around it stands `helper-now` as a recording of its own, with the edge where it fades: else the light draws the whole row anew.
fn step(doc: &mut Document, at: NodeId, it: &Helper, does: &str, over: bool, said: bool) -> NodeId {
    let (works, mut lit, mut passes) = (works(it), None, None);
    let quiet = it.heard.filter(|_| works);
    if let Some(who) = &it.away {
        return ui!(retain doc, at => <span class="helper-step">if !said { {|doc: &mut Document, at| signs::gone(doc, at, who, true)} }</span>);
    }
    let node = ui!(retain doc, at =>
        <span class="helper-step" class:busy-step={it.busy}>
            if let Some(heard) = quiet.filter(|_| !it.busy) { <span class="helper-quiet silences">{|doc: &mut Document, at| clock::quiet(doc, at, heard, false)}</span> }
            if over && works { <span ref={&mut lit} class="step-lit">{does}</span> }
            else { <span ref={&mut passes} class:shines={works}>{does}</span> }
            if let Some(heard) = quiet.filter(|_| it.busy) { <span class="helper-quiet">{|doc: &mut Document, at| clock::quiet(doc, at, heard, true)}</span> }
        </span>
    );
    clock::shine(doc, lit, clock::Light::Words);
    clock::passes(doc, passes, works);
    node
}

/// The same parts in one line over the box of its own page. Its name stands on top of that page.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Helper) -> NodeId {
    let away = nova.desk.entry(thing).is_some_and(|it| it.away);
    let it = &Helper { heard: it.heard.filter(|_| !away), ..it.clone() };
    let silent = it.fares(now()) == Fares::Quiet;
    let does = does(it, None);
    ui!(retain doc, at =>
        <div class="helper-line helps" class:silent={silent} class:calls-you={it.asks}>
            <span class="helper-sign">{|doc: &mut Document, at| sign(doc, at, it)}</span>
            <span retain="fragment" class="helper-now fades">{|doc: &mut Document, at| step(doc, at, it, &does, true, false)}</span>
            <span class="helper-time">{|doc: &mut Document, at| time(doc, at, it)}</span>
        </div>
    )
}

/// What a person can do for one that waits for room: it begins at once, and what that means stands before the press. Or
/// another one begins on a computer that has room.
pub fn starts(doc: &mut Document, at: NodeId, id: ThingId, it: &Helper, place: &str) -> NodeId {
    let cost = it.starts.filter(|it| !it.is_empty());
    let label = marks::listed(&[&format!("{START_NOW}: {}", it.does), cost.unwrap_or_default()]);
    ui!(retain doc, at =>
        <div class="helper-starts" class:starts-in-list={place != "own"}>
            if let Some(cost) = cost { <span class="starts-cost">{cost}</span> }
            <button class="act" data-does="start-now" title="It begins before all others and does not wait for room." aria-label={label} on:click={press(move |n| n.act(|d| d.start_now(id)))}>{START_NOW}</button>
            if let Some(way) = &it.elsewhere { {|doc: &mut Document, at| super::relay::button(doc, at, id, way, true, place, &it.does)} }
        </div>
    )
}

const START_NOW: &str = "Start now";

/// One of a swarm: its sign without the drawing, which nobody could tell apart at that size.
#[derive(PartialEq)]
struct Cell {
    to: Option<ThingId>,
    says: String,
    who: usize,
    fares: Fares,
}

impl Cell {
    fn of(it: &Helper) -> Self {
        Self { to: it.thing, says: marks::listed(&[&it.does, &does(it, None)]), who: it.who, fares: it.fares(now()) }
    }
}

const ROWS: usize = 3;

/// How all of a swarm stand, each in the place that it keeps. The pointer says who it is, and a press opens it.
fn comb(doc: &mut Document, at: NodeId, thing: ThingId, all: &[Cell]) -> NodeId {
    ui!(retain doc, at =>
        <div class="comb" style:--columns={all.len().div_ceil(ROWS)} role="group" aria-label="All of them"
            on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".comb-one", [&[Key::Left, Key::Up], &[Key::Right, Key::Down]])}>
            for (i, it) in all.iter().enumerate(), key = i {
                <button class="comb-one" class:rests={rests(it.fares)} style={format!("--column: {}; --row: {}; --who: {}", (i / ROWS) as f32 + if i % ROWS == 1 { 0.5 } else { 0.0 }, i % ROWS, match it.fares {
                    Fares::Needs => "var(--ask)".into(),
                    Fares::Stopped { failed: true } => "var(--stopped)".into(),
                    Fares::Done => "var(--good)".into(),
                    _ => signs::ink(it.who),
                })} title={it.says.clone()} aria-label={it.says.clone()} disabled={it.to.is_none()} on:click={opens({ let to = it.to; move |n| if let Some(to) = to { helpers::shows(n, thing, to) } })}><i:cell/></button>
            }
        </div>
    )
}

/// It is not at work now: it waits, nothing was heard of it, or somebody stopped it.
fn rests(it: Fares) -> bool {
    matches!(it, Fares::Quiet | Fares::Waits | Fares::Aside | Fares::Stopped { failed: false })
}

/// How one that helps is ended alone.
#[derive(Clone, Copy, PartialEq)]
enum Stops {
    /// It has a turn of its own.
    Turn(ThingId),
    /// It is a call within the program of this one.
    Call(ThingId, ItemId),
}

impl Stops {
    fn does(self, desk: &mut nova_desk::Desk) {
        match self {
            Self::Turn(thing) => desk.stop(thing),
            Self::Call(of, call) => desk.stop_call(of, call),
        };
    }
}

fn stops(nova: &Nova, from: ThingId, it: &Helper) -> Option<Stops> {
    if it.away.is_some() {
        return None;
    }
    let id = it.thing.filter(|_| it.took.is_none())?;
    if nova.desk.thing(id)?.inside {
        nova.desk.stops_helper(id).map(|call| Stops::Call(from, call))
    } else {
        nova.desk.can_stop(id).then_some(Stops::Turn(id))
    }
}

/// The ways on for one that did not get to its end, on its own page: see `Desk::next_of`. Its session starts it again, so one
/// goes there.
pub fn ways(doc: &mut Document, at: NodeId, id: ThingId, from: Option<ThingId>, next: &[&'static str]) -> NodeId {
    let (again, without) = (next[0], next.get(1).copied());
    ui!(retain doc, at =>
        <div class="looks-ways">
            <button class="act bare" data-does="again" title={nova_desk::then(again)} on:click={opens(move |n| again_at(n, id, from))}>{again}</button>
            if let Some(says) = without { <button class="act bare" data-does="without" title={nova_desk::then(says)} on:click={press(move |n| n.act_then_type(|d| d.go_without(id)))}>{says}</button> }
        </div>
    )
}

fn again_at(nova: &mut Nova, id: ThingId, from: Option<ThingId>) {
    nova.act_then_type(|d| {
        d.again(id);
        if let Some(from) = from {
            d.go(View::Thing(from));
        }
    });
}

/// What now with one that failed, that the person stopped, or whose computer is away.
fn goes_on(
    doc: &mut Document,
    at: NodeId,
    id: ThingId,
    next: &[&'static str],
    elsewhere: Option<&super::relay::Way>,
    name: &str,
) -> NodeId {
    let (again, without) = (next.first().copied(), next.get(1).copied());
    ui!(retain doc, at =>
        <div class="helper-acts goes-on">
            if let Some(again) = again { <button class="act" class:main={without.is_some()} data-does="again" title={nova_desk::then(again)} aria-label={format!("{again}: {name}")} on:click={press(move |n| n.act_then_type(|d| d.again(id)))}>{again}</button> }
            if let Some(says) = without { <button class="act bare or-sign" data-does="without" title={nova_desk::then(says)} aria-label={format!("{says}: {name}")} on:click={press(move |n| n.act_then_type(|d| d.settle(id, true)))}><i:x/><span>{says}</span></button> }
            if let Some(way) = elsewhere { {|doc: &mut Document, at| super::relay::button(doc, at, id, way, false, "card", name)} }
        </div>
    )
}

/// What it changed is nowhere else, and does not come back.
fn throws(nova: &mut Nova, of: ThingId, under: String) {
    let sure = item(Icon::Trash, "Throw away what it changed", move |n| n.act_then_type(|d| d.take_copy(of, false)));
    nova.menu(Under::Node(under), "Throw away", vec![sure, item(Icon::Undo, "Keep it", |_| ())]);
}

/// What comes of the changes in its own copy, or takes them back.
fn take_over(doc: &mut Document, at: NodeId, of: ThingId, name: &str, copy: &Copied) -> NodeId {
    let (away, folder) = (format!("copy-{of}"), copy.folder.clone());
    if copy.undoes() {
        return ui!(retain doc, at => <div class="helper-acts">
            <button class="act" aria-label={format!("Take what {name} changed out of the project again")} on:click={press(move |n| n.act_then_type(|d| d.take_copy(of, false)))}>"Undo"</button>
        </div>);
    }
    let changed = copy.changed > 0 || copy.stuck.is_some();
    // Also what cannot go along lies nowhere else.
    let asks = changed || !copy.left.is_empty();
    ui!(retain doc, at =>
        <div class="helper-acts">
            if changed {
                <button class="act" aria-label={format!("Take over what {name} changed")} on:click={press(move |n| n.act_then_type(|d| d.take_copy(of, true)))}>"Take over"</button>
                <button class="act bare or-sign" title="Look" aria-label={format!("Look at what {name} changed")} on:click={press(move |n| n.act(|d| d.go(View::Changes(of))))}><i:{Icon::Diff}/><span>"Look"</span></button>
            } else {
                <button class="act bare" aria-label={format!("Open the copy of {name}")} on:click={press(move |n| n.file(folder.clone().into(), false))}>"Open its folder"</button>
            }
            <button id={away.clone()} class="act bare or-sign" title="Throw away" aria-label={format!("Throw away the copy of {name}")} aria-haspopup={asks.then_some("menu")}
                on:click={press(move |n| if asks { throws(n, of, away.clone()) } else { n.act_then_type(|d| d.take_copy(of, false)) })}><i:{Icon::Trash}/><span>"Throw away"</span></button>
        </div>
    )
}
