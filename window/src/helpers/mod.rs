<<<<<<< the-base
//! All who help one session, beside its talk: a line for each. A press goes to the talk of that one, which comes over the list
//! as a talk like any other, and the arrow in its head goes back. Whatever leads to one of them leads here.

use std::collections::HashMap;

use nova_desk::{Helper, Show, View, words};
use nova_model::{Fares, Ms, ThingId};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, EventKind, ExitTransition, Key, NodeId, Sheet, sheet, ui};

use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, opens, press, soon, taken};
use crate::start::Icon;
use crate::talk::{Talk, crew};
use crate::{glide, marks, rove, signs};

#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("helpers.css");

/// Small in the box of one that hears only its session. Whether it was passed on nobody tells us with most programs, so
/// nothing says later that it was.
pub const PASSED_ON: &str = "passed on by the main agent";

/// What the person did in the list of one session.
#[derive(Default)]
struct State {
    /// The one that they went to last. The keyboard comes back to its line.
    last: Option<ThingId>,
    /// In which order they stood when the pointer came into the list. Nothing changes under it.
    held: Option<HashMap<ThingId, usize>>,
}

#[derive(Default)]
struct Mine(HashMap<ThingId, State>);

fn state(nova: &mut Nova, of: ThingId) -> &mut State {
    nova.my::<Mine>().0.entry(of).or_default()
}

fn page_id(of: ThingId) -> String {
    format!("helpers-{of}")
}

fn line_id(it: ThingId) -> String {
    format!("helper-line-{it}")
}

/// Whether the talk with this node came over a list. The way to its session stands over it then.
pub fn within(doc: &Document, at: NodeId) -> bool {
    doc.closest(at, ".helpers").is_some()
}

/// The list.
pub fn sees(nova: &mut Nova, of: ThingId) {
    looks(nova, of, None);
}

/// The talk of this one, in the place of the list.
pub fn goes(nova: &mut Nova, of: ThingId, to: ThingId) {
    state(nova, of).last = Some(to);
    looks(nova, of, Some(to));
}

fn looks(nova: &mut Nova, of: ThingId, to: Option<ThingId>) {
    nova.act_then_type(|d| {
        d.view_beside(of, View::Helpers(of));
        d.looks_at_helper(of, to);
    });
}

/// A press on somebody who helps, wherever it is: to its talk in the place of the list. With Cmd it gets a tab of its own, and
/// one that has a tab is gone to there, unless the list is in sight. Whom another session sent stands beside this one.
pub fn shows(nova: &mut Nova, of: ThingId, to: ThingId) {
    let d = &nova.desk;
    let its = d.thing(to).is_some_and(|it| it.from == Some(of));
    let list = d.tab().is_some_and(|it| it.pane_of(View::Helpers(of)).is_some());
    // What Nova has in hand are sessions of their own, and one goes there.
    let nova_has = d.nova() == Some(of);
    // The page of a plan lists its steps itself, so one goes to the page of the one that has a step.
    let stays = list || !d.has_tab(View::Thing(to)) && d.step_of(to).is_none();
    if its && !nova_has && d.in_a_tab().is_none() && stays {
        goes(nova, of, to);
    } else {
        nova.act_then_type(|d| d.look_beside(of, to));
    }
}

/// What one told who helps and took back: the box of one has it. What was for several is said to their session.
pub fn tells_again(nova: &mut Nova, of: ThingId, to: &[ThingId], words: &str) {
    if let [one] = to {
        return goes(nova, of, *one);
    }
    let all = format!("{words} {}", nova.desk.paper(of).text);
    nova.act_then_type(|d| {
        d.typed(of, all.trim_end());
        d.go(View::Thing(of));
    });
}

/// The keyboard goes into the box of the talk that stands there, and in the list to the line where one was last.
pub fn focus(doc: &mut Document, nova: &Nova, of: ThingId) {
    let Some(page) = doc.get_element_by_id(&page_id(of)) else { return };
    let to = match nova.desk.looked_at(of) {
        Some(_) => crate::press::drawn_in(doc, page, "div.helpers-talk:not(.bye) textarea.field:not([disabled])"),
        None => {
            let last = nova.see::<Mine>().0.get(&of).and_then(|it| it.last);
            let line = last.and_then(|it| doc.get_element_by_id(&line_id(it)));
            line.or_else(|| crate::press::drawn_in(doc, page, ".helpers-line"))
        }
    };
    doc.focus(to.unwrap_or(page));
}

/// One step back: from a talk to the list, and from there to the session.
fn back(nova: &mut Nova, of: ThingId) {
    if nova.desk.looked_at(of).is_some() {
        sees(nova, of);
    } else {
        nova.act_then_type(|d| d.shut_tool(View::Helpers(of)));
    }
}

/// All that one line says.
#[derive(Clone, PartialEq)]
struct Line {
    to: ThingId,
    it: Helper,
    /// It can go quiet, and nothing else in the line changes then.
    fares: Fares,
    word: &'static str,
    agent: String,
    model: String,
    /// Where it ran, and the short name of that, when one line over the list does not say it for all.
    on: Option<(String, String)>,
    /// As what, when that was more than one.
    ran: Option<String>,
}

pub struct Page {
    of: ThingId,
    at: NodeId,
    list: NodeId,
    talk: Option<(ThingId, Talk)>,
    /// The how many-th talk this is. One that comes back while it still leaves is another one.
    visit: usize,
    /// It came in over the list, which stood there before.
    slides: bool,
    /// Which, where it is drawn and how far down.
    lines: glide::Lines,
    /// The lines were drawn, and may stand elsewhere.
    drawn: bool,
    /// When the next one goes quiet. Nothing comes from its computer then.
    due: Option<Ms>,
}

/// Something lay over the window when the key went down.
#[derive(Default)]
struct Over(bool);

impl Page {
    pub fn new(doc: &mut Document, host: NodeId, of: ThingId) -> Self {
        let at = ui!(retain doc, host => <div id={page_id(of)} class="helpers" tabindex="-1" role="region" aria-label={words::HELPERS}></div>);
        doc.set_state(at, Over::default());
        doc.on_capture_event(at, EventKind::KeyDown, |doc, ev| {
            let over = doc.top_layer().is_some();
            doc.set_state(ev.current, Over(over));
        });
        doc.on(at, EventKind::KeyDown, move |doc, ev| {
            let over = doc.state::<Over>(ev.current).is_some_and(|it| it.0);
            if ev.key == Some(Key::Escape) && !over && !ev.is_prevented() {
                taken(ev);
                hand(doc, move |n| back(n, of));
            }
        });
        Self {
            of,
            at,
            list: NodeId::default(),
            talk: None,
            visit: 0,
            slides: false,
            lines: vec![],
            drawn: false,
            due: None,
        }
    }

    /// True: another talk stands there than before.
    fn draws(&mut self, doc: &mut Document, nova: &Nova) -> bool {
        let of = self.of;
        let place = nova.desk.all_ran_on(of);
        let mut all: Vec<_> = nova
            .desk
            .helpers_in_order(of)
            .into_iter()
            .filter_map(|it| {
                let to = it.thing?;
                let (agent, model) = nova.desk.agent_and_model(to).unwrap_or_default();
                let on = nova.desk.where_it_ran(to).filter(|_| place.is_none());
                let (fares, ran) = (it.fares(nova.desk.now()), nova.desk.ran_as(to));
                Some(Line { to, fares, word: nova.desk.word_of(&it), it, agent, model, on, ran })
            })
            .collect();
        let each = all.iter().any(|it| it.on.is_some());
        let due = all.iter().filter_map(|it| it.it.stands?.1);
        self.due = due.filter(|at| *at > nova.desk.now()).min();
        // One alone has the way in its own talk.
        let stops: Vec<_> = all.iter().map(|it| it.to).filter(|it| nova.desk.can_stop(*it)).collect();
        if let Some(held) = nova.see::<Mine>().0.get(&of).and_then(|it| it.held.as_ref()) {
            all.sort_by_key(|it| held.get(&it.to).copied().unwrap_or(usize::MAX));
        }
        let holds: HashMap<_, _> = all.iter().enumerate().map(|(n, it)| (it.to, n)).collect();
        let here = nova.desk.looked_at(of).and_then(|here| all.iter().find(|it| it.to == here));
        let was = self.talk.as_ref().map(|it| it.0);
        if here.is_some() && was.is_none() {
            self.slides = self.list != NodeId::default();
        }
        self.visit += usize::from(here.is_some_and(|it| was != Some(it.to)));
        let (mut list, mut talk) = <(NodeId, NodeId)>::default();
        ui!(retain doc, self.at =>
            <div class="helpers-in" class:one={here.is_some()}>
                <div class="helpers-all" inert={here.is_some()}>
                    <div ref={&mut list} class="helpers-list scrolls soft-end" class:says-where={each} role="group" aria-label={words::HELPERS}
                        on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".helpers-line", [&[Key::Up], &[Key::Down]])}
                        on:pointerenter={move |doc: &mut Document, _: &mut Event| { let holds = holds.clone(); soon(doc, move |n| state(n, of).held = Some(holds)); }}
                        on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| state(n, of).held = None)}>
                        if all.is_empty() { <p class="helpers-none">"Nobody helps here yet"</p> }
                        if let Some(place) = &place { <p class="helpers-where fades">{place}</p> }
                        for one in all.iter(), key = one.to.0 { <div class="helpers-row" data-of={one.to.to_string()} memo={one.clone()}>{|doc: &mut Document, at| line(doc, at, of, one)}</div> }
                        if stops.len() > 1 { <button id="helpers-stop" class="act bare" on:click={press(move |n| n.act_then_type(|d| stops.iter().for_each(|it| d.stop(*it))))}>"Stop all"</button> }
                    </div>
                </div>
                for one in here.into_iter(), key = self.visit {
                    <div class="helpers-talk" class:slides={self.slides} exit={ExitTransition::class("bye")}>
                        <div class="helpers-head">
                            <button class="icon mid helpers-back" title="Back to the list" aria-label="Back to the list" on:click={press(move |n| sees(n, of))}><i:arrow-left/></button>
                            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, &one.it)}</span>
                            <b class="fades">{&one.it.does}</b><span class="helpers-model fades">{one.ran.as_ref().unwrap_or(&one.model)}</span>
                        </div>
                        <div ref={&mut talk} class="helpers-its"></div>
                    </div>
                }
            </div>
        );
        (self.list, self.drawn) = (list, true);
        let here = here.map(|it| it.to);
        if was == here {
            return false;
        }
        self.talk = here.map(|to| (to, Talk::new(doc, talk, to, nova)));
        true
    }

    /// Those that changed places go from where they stood.
    fn moves(&mut self, doc: &mut Document) {
        let nodes: Vec<_> = doc.query_all_in(self.list, ".helpers-row:not(.bye)").into_iter().flatten().collect();
        let mut now: glide::Lines = vec![];
        for it in nodes {
            doc.rect(it);
            let y = doc.offset_in(it, self.list).y;
            let Some(key) = doc.attr(it, "data-of").and_then(|it| it.text()) else { continue };
            now.push((key.to_string(), it, y));
        }
        let was = std::mem::take(&mut self.lines);
        if !doc.reduced_motion {
            glide::passes(doc, &was, &now);
            for (key, node, y) in &now {
                if let Some((_, _, stood)) = was.iter().find(|it| it.0 == *key).filter(|it| (it.2 - y).abs() > 1.0) {
                    glide::goes(doc, *node, Vec2::new(0.0, stood - y), glide::SLIDES);
                }
            }
        }
        self.lines = now;
    }
}

/// Who it is, what it runs in, what it does in one word, and for how long.
fn line(doc: &mut Document, at: NodeId, of: ThingId, one: &Line) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let (to, it) = (one.to, &one.it);
    let class = match it.stands {
        _ if one.word == "Needs you" => "calls-you",
        Some((Fares::Stopped { failed: true }, _)) => "broke",
        _ => "",
    };
    let ran = one.ran.as_ref().unwrap_or(&one.model);
    // One that is away is its sign in the place of its computer's name, and no word beside it. While one line over the list
    // names the computer of all of them, the sign stands where the word is.
    let gone = it.away.as_ref().filter(|it| !it.engine && one.word == words::AWAY);
    let named = one.on.is_some();
    let word = if gone.is_some() { "" } else { one.word };
    let far = it.on.as_ref().filter(|_| gone.is_none());
    let (on, short) = one.on.as_ref().filter(|_| gone.is_none()).map_or(("", ""), |it| (&*it.0, &*it.1));
    let mut title = if it.whole.is_empty() { it.does.clone() } else { it.whole.clone() };
    if let Some(ran) = &one.ran {
        title = format!("{title}\n{ran}");
    }
    let node = ui!(retain doc, at =>
        <button id={line_id(to)} class={format!("helpers-line {class}")} title={title} on:click={opens(move |n| shows(n, of, to))}>
            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, it)}</span>
            <span class="helpers-name fades">{&it.does}</span>
            <span class="helpers-model"><i:{marks::agent(&one.agent)}/><span class="fades">{&one.model}</span>if let Some((made, name)) = far { <span class="helper-on helpers-far" title={name.clone()}><i:{marks::computer(*made)}/></span> }</span>
            <span class="helpers-on">if let Some(it) = gone.filter(|_| named) { {|doc: &mut Document, at| signs::gone(doc, at, it, true)} } else { <span class="wide-name fades">{on}</span><span class="short-name fades">{short}</span> }</span>
            <span class="helpers-word">if let Some(it) = gone.filter(|_| !named) { {|doc: &mut Document, at| signs::gone(doc, at, it, true)} } else { {word} }</span>
            <span class="helper-time">{|doc: &mut Document, at| crew::time(doc, at, it)}</span>
        </button>
    );
    signs::hears_gone(doc, node, marks::listed(&[&it.does, ran, on, word]), gone);
    node
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let of = self.of;
        let about = |show: &Show| match show {
            Show::Thing(it) => *it == of || nova.desk.thing(*it).is_none_or(|it| it.from == Some(of)),
            Show::Tabs | Show::Computers | Show::Models => true,
            _ => false,
        };
        let new = (news.any(about) || news.own::<Mine>()) && self.draws(doc, nova);
        if let Some((_, talk)) = &mut self.talk {
            if new { talk.draw(doc, nova, &News::first()) } else { talk.draw(doc, nova, news) }
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if self.due.is_some_and(|at| nova.desk.now() >= at) {
            self.due = None;
            let of = self.of;
            soon(doc, move |n| n.changed(Show::Thing(of)));
        }
        let due = self.due.map(|at| nova.clock + (at - nova.desk.now()).max(0) as f64 / 1_000.0);
        due.into_iter().chain(self.talk.as_mut().and_then(|it| it.1.beat(doc, nova))).reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if std::mem::take(&mut self.drawn) && doc.is_attached(self.list) {
            self.moves(doc);
        }
        if let Some((_, talk)) = &mut self.talk {
            talk.fit(doc, nova);
        }
    }

    fn leaves(&mut self, doc: &mut Document, _: &Nova) {
        let of = self.of;
        soon(doc, move |n| state(n, of).held = None);
    }
}
||||||| 993d694b1b
=======
//! All who help one session, beside its talk: a line for each, what matters most first, and below them the talk of the one
//! that is looked at, with its own box. Without one the list stands alone, and what one writes goes to all of them.

use std::collections::{HashMap, HashSet};

use nova_desk::{
    Desk, Helper, Show, View,
    words::{self, Ends, Stand},
};
use nova_model::{Fares, Mark, ThingId, tools::NAMED};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, EventKind, ExitTransition, Key, NodeId, ScrollBlock, Sheet, sheet, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::{Nova, box_id, now};
use crate::press::{hand, item, open, opens, press, soon, taken, typing};
use crate::start::Icon;
use crate::talk::{ByKey, Talk, crew, trace};
use crate::{clock, glide, marks};

#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("helpers.css");

/// With more than these they stand in groups, and so many of those that are done have a line.
const FEW: usize = 8;
/// More that wait for a place than this are one line together.
const PILE: usize = 3;
/// A pane as narrow as this has the list, or the one that is looked at. As in the sheets.
const NARROW: f32 = 560.0;
/// A talk of which one sees less than two lines is not read.
const READ: f32 = 48.0;

/// So long after a helper was sent its program has said more of it, or never does.
const SAID: nova_model::Ms = 5_000;

/// Small beside the box of one that hears only its session. Whether it was passed on nobody tells us with most programs, so
/// nothing says later that it was.
pub const PASSED_ON: &str = "passed on by the main agent";

const DONE: usize = 4;
const WAIT: usize = 3;
const GROUPS: [&str; 6] = ["Needs you", "Failed", "At work", "Wait for a place", "Done", "Stopped"];

fn group(it: &Helper) -> usize {
    match it.fares(now()) {
        Fares::Needs => 0,
        Fares::Stopped { failed: true } => 1,
        Fares::Quiet | Fares::Works => 2,
        Fares::Waits => WAIT,
        Fares::Done => DONE,
        Fares::Stopped { failed: false } => DONE + 1,
    }
}

/// What the person did in the list of one session.
#[derive(Default)]
struct State {
    /// They went to one. In a narrow pane that one lies over the list.
    went: bool,
    /// The words to all of them.
    words: String,
    /// Which group and which place each had when the pointer came into the list. Nothing changes under it.
    held: Option<HashMap<String, (usize, usize)>>,
    /// The groups that are open in full.
    whole: HashSet<usize>,
}

#[derive(Default)]
struct Mine(HashMap<ThingId, State>);

fn state(nova: &mut Nova, of: ThingId) -> &mut State {
    nova.my::<Mine>().0.entry(of).or_default()
}

fn page_id(of: ThingId) -> String {
    format!("helpers-{of}")
}

/// The box that speaks to all of them.
fn all_id(of: ThingId) -> String {
    format!("box-all-{of}")
}

/// Under the list of whose helpers this stands.
struct Below(ThingId);

/// Whose list the talk with this node stands below.
pub fn of(doc: &Document, at: NodeId) -> Option<ThingId> {
    let host = doc.closest(at, ".helpers-below")?;
    doc.state::<Below>(host).map(|it| it.0)
}

pub fn says_to(name: &str) -> String {
    format!("Say something to {name}")
}

/// The list, and this one below it.
pub fn goes(nova: &mut Nova, of: ThingId, to: ThingId) {
    state(nova, of).went = true;
    nova.act_then_type(|d| {
        d.view_beside(of, View::Helpers(of));
        d.looks_at_helper(of, Some(to));
    });
}

/// The list alone, and the keyboard in the box that speaks to all of them.
pub fn tells_all(nova: &mut Nova, of: ThingId) {
    state(nova, of).went = false;
    nova.act_then_type(|d| {
        d.view_beside(of, View::Helpers(of));
        d.looks_at_helper(of, None);
    });
}

/// What one told who helps and took back: the box of one has it, that for all has it before what is written there now.
pub fn tells_again(nova: &mut Nova, of: ThingId, to: Vec<ThingId>, words: String) {
    if let [one] = to[..] {
        return goes(nova, of, one);
    }
    let it = state(nova, of);
    it.words = format!("{words} {}", it.words).trim_end().to_owned();
    tells_all(nova, of);
}

/// The keyboard goes into the box that stands there now.
pub fn focus(doc: &mut Document, of: ThingId) {
    let Some(page) = doc.get_element_by_id(&page_id(of)) else { return };
    let field = ["div.helpers-below:not(.bye) textarea.field:not([disabled])", ".helpers-all textarea"]
        .into_iter()
        .find_map(|what| crate::press::drawn_in(doc, page, what));
    doc.focus(field.unwrap_or(page));
}

/// Who hears what is written to all: those at work, and when nobody works any more all of them.
fn hear(all: &[Helper]) -> Vec<ThingId> {
    let works: Vec<_> = all.iter().filter(|it| it.took.is_none()).filter_map(|it| it.thing).collect();
    if works.is_empty() { all.iter().filter_map(|it| it.thing).collect() } else { works }
}

fn sends(nova: &mut Nova, of: ThingId) {
    let words = std::mem::take(&mut state(nova, of).words);
    if words.trim().is_empty() {
        return;
    }
    let to = hear(&everybody(&nova.desk, of));
    nova.act(|d| d.say_to_all(&to, words.trim()));
    // Those within a program hear it through their session, and that has it.
    let inside = to.iter().all(|it| nova.desk.thing(*it).is_some_and(|it| it.inside));
    let name = nova.desk.thing(of).filter(|_| inside).map(|it| it.name.clone());
    nova.tell(match name {
        Some(name) => format!("{name} has your words"),
        None => format!("{} have your words", words::many(to.len(), "helper", "helpers")),
    });
}

/// Everybody whom this session sent, also those of whom its program says only that they were.
fn everybody(d: &Desk, of: ThingId) -> Vec<Helper> {
    let mut all = d.helpers_of(of);
    all.extend(d.helping(of).into_iter().filter(|it| it.thing.is_none() && it.runs.is_none()));
    for it in all.iter_mut().filter(|it| it.asks) {
        it.question = it.thing.and_then(|id| d.question_of_helper(id)).unwrap_or_default();
    }
    all
}

/// The name of all of them and how they stand, in the words that the head of their block in the talk has.
fn stands(all: &[Helper]) -> (String, String) {
    let stand = Stand::helpers(all, now());
    let ends = stand.ends;
    let from = all.iter().map(|it| it.since).min();
    let end = all.iter().filter_map(|it| Some(it.since + it.took?)).max();
    let took = from.zip(end).map_or(0, |(from, end)| end - from);
    let name = if stand.over() { ends.helped() } else { words::many(ends.all, "helper", "helpers") };
    (name, marks::listed(&[&stand.asks().unwrap_or_default(), &stand.rest(took)]))
}

/// What a key in the page has to know.
#[derive(Default)]
struct Keys {
    /// Those with a line, from top to bottom, and the one that is looked at.
    all: Vec<ThingId>,
    here: Option<ThingId>,
    asks: Option<ByKey>,
    /// Something was typed since it asks. Then a digit is a part of what one writes.
    typed: bool,
    /// Something lay over the window when the key went down.
    over: bool,
}

/// Before the box hears it. Keys that mean something here do so only while the box is empty.
fn key(doc: &mut Document, ev: &mut Event, of: ThingId) {
    let over = doc.top_layer().is_some();
    let page = ev.current;
    let Some(keys) = doc.state_mut::<Keys>(page) else { return };
    keys.over = over;
    let (here, asks, typed) = (keys.here, keys.asks, keys.typed);
    if over || ev.mods.shift || ev.mods.alt || ev.mods.primary || ev.mods.secondary {
        return;
    }
    let Some(at) = doc.focused() else { return };
    let field = doc.matches(at, "textarea.field");
    if !field && at != page && doc.closest(at, ".helpers-list").is_none() || field && !doc.input_value(at).is_empty() {
        return;
    }
    match ev.key {
        Some(it @ (Key::Up | Key::Down)) => {
            let Some(all) = doc.state::<Keys>(page).map(|it| &it.all) else { return };
            let now = here.and_then(|here| all.iter().position(|it| *it == here));
            let next = match (now, it == Key::Down) {
                (None, true) => all.first(),
                (None, false) => all.last(),
                (Some(at), true) => all.get(at + 1),
                (Some(at), false) => at.checked_sub(1).and_then(|at| all.get(at)),
            };
            let next = next.copied();
            taken(ev);
            if let Some(next) = next {
                hand(doc, move |n| goes(n, of, next));
            }
        }
        Some(Key::Enter) if field && let Some(to) = here => {
            taken(ev);
            open(doc, move |n| {
                if n.desk.paper(to).files.is_empty() {
                    n.act_then_type(|d| d.look_beside(of, to));
                } else {
                    crate::talk::send(n, to, None);
                }
            });
        }
        Some(Key::Char(nth @ '1'..='9')) if !typed && let Some(asks) = asks => {
            taken(ev);
            hand(doc, move |n| asks.gives(n, nth as usize - '1' as usize));
        }
        _ => {}
    }
}

/// One step back: to the list, and from there to the session.
fn back(nova: &mut Nova, of: ThingId, here: bool) {
    if here { tells_all(nova, of) } else { nova.act_then_type(|d| d.shut_tool(View::Helpers(of))) }
}

/// To whom the box speaks. `here`: to this one, and else to all.
pub fn to(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, here: Option<ThingId>) -> NodeId {
    let one = here.and_then(|it| nova.desk.thing(it)).map(|it| it.name.clone());
    let says = one.unwrap_or_else(|| format!("all {}", hear(&everybody(&nova.desk, of)).len()));
    let id = format!("to-{}-{of}", if here.is_some() { "one" } else { "all" });
    ui!(retain doc, at =>
        <button id={id.clone()} class="act bare helpers-to" aria-haspopup="menu" title="Who hears it" on:click={press(move |n| whom(n, of, here, id.clone()))}>
            <span class="fades">{format!("To {says}")}</span><i:{Icon::ChevronDown12} class="small"/>
        </button>
    )
}

fn whom(nova: &mut Nova, of: ThingId, here: Option<ThingId>, under: String) {
    let mut all = everybody(&nova.desk, of);
    let sign = |on: bool| if on { Icon::Check } else { Icon::MessageSquare };
    let hears = hear(&all).len();
    let mut lines = vec![item(sign(here.is_none()), format!("To all {hears}"), move |n| tells_all(n, of))];
    Helper::in_order(&mut all, now());
    lines.extend(all.into_iter().filter_map(|it| {
        let id = it.thing?;
        Some(item(sign(here == Some(id)), it.does, move |n| goes(n, of, id)))
    }));
    nova.menu(Under::Node(under), "Who hears it", lines);
}

/// One line of the list.
enum Line<'a> {
    Head(usize, usize),
    One(&'a Helper),
    /// All that wait for a place.
    Pile(Vec<&'a Helper>),
    /// So many more are done.
    More(usize, usize),
}

impl Line<'_> {
    fn key(&self) -> String {
        match self {
            Self::Head(at, _) => format!("head {at}"),
            Self::One(it) => it.key(),
            Self::Pile(_) => "pile".into(),
            Self::More(at, _) => format!("more {at}"),
        }
    }
}

pub struct Page {
    of: ThingId,
    at: NodeId,
    list: NodeId,
    /// The ground of the line that is looked at. It goes from one to the next.
    ground: NodeId,
    ground_at: Option<f32>,
    talk: Option<(ThingId, Talk)>,
    /// It came in over the list, and did not take the place of another one.
    slides: bool,
    narrow: bool,
    /// Which, where it is drawn and how far down.
    lines: glide::Lines,
    /// The lines were drawn, and may stand elsewhere.
    drawn: bool,
    /// By the wall clock: one is quiet from then on.
    due: Option<nova_model::Ms>,
    /// Whose talk the desk knows to be read here.
    reads: Option<Option<ThingId>>,
}

impl Page {
    pub fn new(doc: &mut Document, host: NodeId, of: ThingId) -> Self {
        let at = ui!(retain doc, host => <div id={page_id(of)} class="helpers" tabindex="-1" role="region" aria-label={words::HELPERS}></div>);
        doc.set_state(at, Keys::default());
        doc.on_capture_event(at, EventKind::KeyDown, move |doc, ev| key(doc, ev, of));
        doc.on(at, EventKind::KeyDown, move |doc, ev| {
            let Some((over, here)) = doc.state::<Keys>(ev.current).map(|it| (it.over, it.here)) else { return };
            if ev.key == Some(Key::Escape) && !over && !ev.is_prevented() {
                taken(ev);
                hand(doc, move |n| back(n, of, here.is_some()));
            }
        });
        doc.on(at, EventKind::Input, |doc, ev| {
            if let Some(keys) = doc.state_mut::<Keys>(ev.current) {
                keys.typed = true;
            }
        });
        let none = NodeId::default();
        Self {
            of,
            at,
            list: none,
            ground: none,
            ground_at: None,
            talk: None,
            slides: false,
            narrow: false,
            lines: vec![],
            drawn: false,
            due: None,
            reads: None,
        }
    }

    /// The one whose talk stands here.
    fn here(&self, nova: &Nova) -> Option<ThingId> {
        let went = nova.see::<Mine>().0.get(&self.of).is_some_and(|it| it.went);
        nova.desk.looked_at(self.of).filter(|_| went || !self.narrow)
    }

    /// True: another one stands below the list than before.
    fn draws(&mut self, doc: &mut Document, nova: &Nova) -> bool {
        let of = self.of;
        let mine = nova.see::<Mine>().0.get(&of);
        let mut all = everybody(&nova.desk, of);
        Helper::in_order(&mut all, now());
        let held = mine.and_then(|it| it.held.as_ref());
        let place = |it: &Helper| held.and_then(|held| held.get(&it.key()).copied()).unwrap_or((group(it), usize::MAX));
        all.sort_by_cached_key(place);
        // A moment goes by between the call and what its program says of it.
        let known = |it: &Helper| it.since + SAID;
        let alone = all.iter().filter(|it| it.thing.is_none());
        let silent = alone.clone().any(|it| known(it) <= nova.desk.now());
        let due = all.iter().filter_map(|it| it.stands?.1).chain(alone.map(known));
        self.due = due.filter(|at| *at > nova.desk.now()).min();
        let here = self.here(nova);
        let ends = Ends::helpers(&all);
        let over = !all.is_empty() && ends.over == ends.all;
        let report = over && here.is_none();
        let whole = |at: usize| mine.is_some_and(|it| it.whole.contains(&at));
        let lines = lines(&all, here, |it| place(it).0, whole);
        let has_line = lines.iter().filter_map(|it| if let Line::One(it) = it { it.thing } else { None }).collect();
        let was = self.talk.as_ref().map(|it| it.0);
        if here.is_some() && was != here {
            self.slides = self.narrow && was.is_none();
        }
        let asked = if report { nova.desk.asked_of_helpers(of) } else { HashMap::new() };
        let letters = all.iter().take(FEW * 4).map(|it| it.does.chars().count()).max().unwrap_or(0).min(28);
        let holds: HashMap<_, _> = all.iter().enumerate().map(|(n, it)| (it.key(), (place(it).0, n))).collect();
        // It lies over the list, so the head says whose talk this is.
        let alone = here.filter(|_| self.narrow).and_then(|here| all.iter().find(|it| it.thing == Some(here)));
        let (mut list, mut ground, mut below) = <(NodeId, NodeId, NodeId)>::default();
        ui!(retain doc, self.at =>
            <div class="helpers-in" class:one={here.is_some()} class:alone={here.is_none()}>
                {|doc: &mut Document, at| match alone { Some(it) => its_head(doc, at, of, it), None => head(doc, at, nova, of, &all, over) }}
                <div ref={&mut list} class="helpers-list scrolls soft-end who-helps" style:--letters={letters} inert={alone.is_some()} role="group" aria-label={words::HELPERS}
                    on:pointerenter={move |doc: &mut Document, _: &mut Event| { let holds = holds.clone(); soon(doc, move |n| state(n, of).held = Some(holds)); }}
                    on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| state(n, of).held = None)}>
                    <div ref={&mut ground} class="helpers-ground" class:there={here.is_some()}></div>
                    if all.is_empty() { <p class="helpers-none">"Nobody helps here yet"</p> }
                    if report {
                        for it in all.iter(), key = it.key() { <div class="helpers-line" data-of={it.key()}>{|doc: &mut Document, at| came(doc, at, of, it, it.thing.and_then(|id| asked.get(&id).copied()))}</div> }
                    } else {
                        for it in lines.iter(), key = it.key() { <div class="helpers-line crew-card" data-of={it.key()} class:on={matches!(it, Line::One(it) if it.thing.is_some() && it.thing == here)}>{|doc: &mut Document, at| line(doc, at, nova, of, it)}</div> }
                    }
                    if silent { <p class="helpers-none">{format!("{} does not say what this one does.", program(nova, of))}</p> }
                </div>
                <div class="helpers-slot">
                    for to in here.into_iter(), key = to.0 { <div ref={&mut below} class="helpers-below" class:slides={self.slides} exit={ExitTransition::class("bye")}></div> }
                </div>
                if here.is_none() && !all.is_empty() { {|doc: &mut Document, at| to_all(doc, at, nova, of, &all, over)} }
            </div>
        );
        (self.list, self.ground, self.drawn) = (list, ground, true);
        if let Some(keys) = doc.state_mut::<Keys>(self.at) {
            (keys.all, keys.here) = (has_line, here);
        }
        if was == here {
            return false;
        }
        self.talk = here.map(|to| {
            doc.set_state(below, Below(of));
            (to, Talk::new(doc, below, to, nova))
        });
        true
    }

    /// What a digit would answer. What was typed counts from the moment on in which this question stands there.
    fn asks(&self, doc: &mut Document, nova: &Nova, new: bool) {
        let asks = self.talk.as_ref().and_then(|it| it.1.by_key(nova));
        if let Some(keys) = doc.state_mut::<Keys>(self.at) {
            if new || keys.asks.map(ByKey::id) != asks.map(ByKey::id) {
                keys.typed = false;
            }
            keys.asks = asks;
        }
    }

    /// Those that changed places go from where they stood, and the ground goes with its line.
    fn moves(&mut self, doc: &mut Document, nova: &Nova) {
        if !doc.is_attached(self.list) {
            return;
        }
        let part = nova.larger();
        let nodes: Vec<_> = doc.query_all_in(self.list, ".helpers-line:not(.bye)").into_iter().flatten().collect();
        let stands = |doc: &mut Document, node: NodeId| {
            doc.rect(node);
            doc.offset_in(node, self.list).y
        };
        let here = nodes.iter().copied().find(|it| doc.has_class(*it, "on"));
        let to = here.map(|it| stands(doc, it));
        if let Some(to) = to
            && self.ground_at != Some(to)
        {
            let was = self.ground_at.replace(to);
            let high = here.map_or(0.0, |it| doc.box_size(it).h);
            doc.style(self.ground)
                .var("--at", &format!("{}px", to / part))
                .var("--high", &format!("{}px", high / part));
            if let Some(was) = was.filter(|_| !doc.reduced_motion) {
                glide::goes(doc, self.ground, Vec2::new(0.0, was - to), glide::SLIDES);
            }
            if let Some(it) = here.filter(|_| was.is_some()) {
                doc.scroll_into_view(it, ScrollBlock::Nearest);
            }
        } else if to.is_none() {
            self.ground_at = None;
        }
        let now: glide::Lines = nodes
            .into_iter()
            .filter_map(|it| Some((doc.attr(it, "data-of")?.text()?.to_string(), it, stands(doc, it))))
            .collect();
        let was = std::mem::take(&mut self.lines);
        if !doc.reduced_motion {
            glide::passes(doc, &was, &now);
            for (key, node, y) in &now {
                if let Some((_, _, stood)) = was.iter().find(|it| it.0 == *key).filter(|it| (it.2 - y).abs() > 1.0) {
                    glide::goes(doc, *node, Vec2::new(0.0, stood - y), glide::SLIDES);
                }
            }
        }
        self.lines = now;
    }
}

/// Up to eight stand under each other. More have groups, each with its number.
fn lines<'a>(
    all: &'a [Helper],
    here: Option<ThingId>,
    of: impl Fn(&Helper) -> usize,
    whole: impl Fn(usize) -> bool,
) -> Vec<Line<'a>> {
    if all.len() <= FEW {
        return all.iter().map(Line::One).collect();
    }
    let mut lines = vec![];
    for at in 0..GROUPS.len() {
        let its: Vec<_> = all.iter().filter(|it| of(it) == at).collect();
        if its.is_empty() {
            continue;
        }
        lines.push(Line::Head(at, its.len()));
        let whole = whole(at)
            || here
                .is_some_and(|here| its.iter().skip(if at == DONE { FEW } else { 0 }).any(|it| it.thing == Some(here)));
        let more = its.len().saturating_sub(FEW);
        if at == WAIT && its.len() > PILE && !whole {
            lines.push(Line::Pile(its));
        } else if at == DONE && more > 0 && !whole {
            lines.extend(its.into_iter().take(FEW).map(Line::One));
            lines.push(Line::More(at, more));
        } else {
            lines.extend(its.into_iter().map(Line::One));
        }
    }
    lines
}

/// The program that the session works with.
fn program(nova: &Nova, of: ThingId) -> String {
    let agent = nova.desk.pick_of(of).map(|it| it.agent.clone()).unwrap_or_default();
    nova.desk.agents(of).into_iter().flatten().find(|it| it.name == agent).map_or(agent, |it| it.label.clone())
}

/// The way back to the list, and who this is.
fn its_head(doc: &mut Document, at: NodeId, of: ThingId, it: &Helper) -> NodeId {
    ui!(retain doc, at =>
        <div class="helpers-head">
            <button class="icon mid helpers-back" title="Back to the list" aria-label="Back to the list" on:click={press(move |n| back(n, of, true))}><i:arrow-left/></button>
            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, it)}</span>
            <p class="helpers-many"><b class="fades">{&it.does}</b></p>
            <span class="helper-time">{|doc: &mut Document, at| crew::time(doc, at, it)}</span>
        </div>
    )
}

fn head(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, all: &[Helper], over: bool) -> NodeId {
    let (name, says) = stands(all);
    let stops: Vec<_> = all.iter().filter_map(|it| it.thing).filter(|it| nova.desk.can_stop(*it)).collect();
    let work = nova.desk.work_of(of);
    let letters = nova.desk.last_letter(of).map(|_| match nova.desk.trace(work).map(|it| (it.many(), it.older)) {
        Some((many @ 1.., older)) => format!(
            "{many}{} {}",
            if older { "+" } else { "" },
            if many == 1 && !older { "message" } else { "messages" }
        ),
        _ => words::THEIR_MESSAGES.into(),
    });
    let takes: Vec<_> = all.iter().filter_map(|it| it.thing).collect();
    ui!(retain doc, at =>
        <div class="helpers-head">
            <p class="helpers-many digits"><b>{name}</b><span class="fades">{says}</span></p>
            if let Some(letters) = letters { <button class="act bare digits helpers-letters" on:click={press(move |n| trace::of_all(n, of))}>{letters}</button> }
            if over { <button id="helpers-take" class="act main" title="Each of them goes along with your next message" on:click={press(move |n| takes_all(n, of, &takes))}>"Take all into the talk"</button> }
            if !stops.is_empty() { <button id="helpers-stop" class="act bare" on:click={press(move |n| n.act_then_type(|d| stops.iter().for_each(|it| d.stop(*it))))}>"Stop all"</button> }
        </div>
    )
}

/// They stand in the box of the session as what one named there. Nothing is sent.
fn takes_all(nova: &mut Nova, of: ThingId, all: &[ThingId]) {
    let mut files = nova.desk.paper(of).files.to_vec();
    let new: Vec<_> = all.iter().map(|it| format!("{NAMED}{it}")).filter(|it| !files.contains(it)).collect();
    files.extend(new);
    nova.act_then_type(|d| {
        d.attach(of, files);
        d.go(View::Thing(of));
    });
}

fn line(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, it: &Line) -> NodeId {
    match it {
        Line::Head(at_, many) => {
            let name = GROUPS[*at_];
            ui!(retain doc, at => <h3 class="helpers-group"><span>{name}</span><span class="digits">{many.to_string()}</span></h3>)
        }
        Line::One(it) => {
            ui!(retain doc, at => <div class="helpers-one" memo={crew::Shows::of(nova, of, it)}>{|doc: &mut Document, at| crew::helps(doc, at, nova, of, it, false)}</div>)
        }
        Line::Pile(all) => {
            let names: Vec<_> = all.iter().map(|it| &*it.does).collect();
            let names = marks::listed(&names);
            ui!(retain doc, at =>
                <button class="helpers-pile" title={names.clone()} on:click={press(move |n| _ = state(n, of).whole.insert(WAIT))}>
                    <span class="job-pile" style:--of={all.len().min(FEW)}>for it in all.iter().take(FEW), key = it.key() { <span>{|doc: &mut Document, at| crew::sign(doc, at, it)}</span> }</span>
                    <span class="fades">{names}</span>
                </button>
            )
        }
        Line::More(group, many) => {
            let group = *group;
            ui!(retain doc, at => <button class="act bare job-more digits" on:click={press(move |n| _ = state(n, of).whole.insert(group))}>{format!("{many} more")}</button>)
        }
    }
}

/// All are done, and it reads as a report: what one was asked, and under that what came of it.
fn came(doc: &mut Document, at: NodeId, of: ThingId, it: &Helper, asked: Option<&str>) -> NodeId {
    let says = crew::does(it, None);
    let to = it.thing;
    let heard = marks::listed(&[&it.does, asked.unwrap_or_default(), &says]);
    ui!(retain doc, at =>
        <button class="helpers-came" disabled={to.is_none()} aria-label={heard} on:click={opens(move |n| if let Some(to) = to {
            if n.desk.in_a_tab().is_some() { n.act_then_type(|d| d.look_beside(of, to)) } else { goes(n, of, to) }
        })}>
            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, it)}</span>
            <span class="helpers-found">if let Some(asked) = asked { <span class="helpers-asked fades">{asked}</span> }<span class="helpers-says">{says}</span></span>
            <span class="helpers-who"><span class="fades from-right">{&it.does}</span><span class="digits">{words::clock(clock::seconds(it.since, it.since + it.took.unwrap_or(0)))}</span></span>
        </button>
    )
}

fn to_all(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, all: &[Helper], over: bool) -> NodeId {
    let hears = hear(all);
    let inside = !hears.is_empty() && hears.iter().all(|it| nova.desk.thing(*it).is_some_and(|it| it.inside));
    let hint = if over { "Ask them something more".into() } else { says_to(&format!("all {}", hears.len())) };
    let text = nova.see::<Mine>().0.get(&of).map_or("", |it| &*it.words);
    let mut field = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="helpers-all"><div class="box">
            <div class="writes"><textarea ref={&mut field} id={all_id(of)} class="field" rows="1" placeholder={format!(" {hint}")} aria-label={hint} disabled={hears.is_empty()}
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| state(n, of).words = text)}
                on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) && !ev.mods.shift && !ev.mods.alt {
                    ev.prevent();
                    hand(doc, move |n| sends(n, of));
                }}></textarea></div>
            <div class="with">
                {|doc: &mut Document, at| to(doc, at, nova, of, None)}
                if inside { <span class="helpers-passed fades">{PASSED_ON}</span> }
                <span class="with-grows"></span>
                <button class="send" title={words::SEND} aria-label={words::SEND} disabled={text.trim().is_empty()} on:click={press(move |n| sends(n, of))}><i:arrow-up/></button>
            </div>
        </div></div>
    );
    doc.sync_input_value(field, stencil_ui::input::FieldIdentity::Stable, text);
    node
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let of = self.of;
        let about = |show: &Show| match show {
            Show::Thing(it) => *it == of || nova.desk.thing(*it).is_none_or(|it| it.from == Some(of)),
            // One that asks writes nothing meanwhile: only its question comes.
            Show::Chat(it) => {
                *it == of || nova.desk.thing(*it).is_some_and(|it| it.from == Some(of) && it.mark == Mark::Asks)
            }
            Show::Box(it) => *it == of,
            Show::Tabs | Show::Computers | Show::Models | Show::Trace(_) => true,
            _ => false,
        };
        let new = (news.any(about) || news.own::<Mine>()) && self.draws(doc, nova);
        if let Some((_, talk)) = &mut self.talk {
            if new { talk.draw(doc, nova, &News::first()) } else { talk.draw(doc, nova, news) }
        }
        self.asks(doc, nova, new);
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if self.due.is_some_and(|at| nova.desk.now() >= at) {
            self.due = None;
            let of = self.of;
            soon(doc, move |n| n.changed(Show::Box(of)));
        }
        let due = self.due.map(|at| nova.clock + (at - nova.desk.now()).max(0) as f64 / 1_000.0);
        due.into_iter().chain(self.talk.as_mut().and_then(|it| it.1.beat(doc, nova))).reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let wide = doc.rect(self.at).raw().w / nova.larger();
        if wide > 0.0 && std::mem::replace(&mut self.narrow, wide <= NARROW) != self.narrow {
            doc.toggle_class(self.at, "narrow", self.narrow);
            self.draw(doc, nova, &News::first());
        }
        if std::mem::take(&mut self.drawn) {
            self.moves(doc, nova);
        }
        if let Some((_, talk)) = &mut self.talk {
            talk.fit(doc, nova);
        }
        let part = nova.larger();
        let reads = self.talk.as_ref().filter(|it| it.1.in_sight(doc) >= READ * part).map(|it| it.0);
        if self.reads != Some(reads) {
            self.reads = Some(reads);
            let of = self.of;
            soon(doc, move |n| n.act(|d| d.draws_helper(of, reads)));
        }
    }

    fn leaves(&mut self, doc: &mut Document, _: &Nova) {
        let of = self.of;
        soon(doc, move |n| {
            n.act(|d| d.draws_helper(of, None));
            state(n, of).held = None;
        });
    }
}
>>>>>>> as-it-was
