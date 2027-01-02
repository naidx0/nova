//! All who help one session, beside its talk: a table for each message that sent some, with the computers to choose from over it,
//! and one line for what is over. A press goes to the talk of that one, which comes over the list as a talk like any other, and
//! the arrow in its head goes back. Whatever leads to one of them leads here.

use std::collections::HashMap;

use nova_desk::{Batch, Helper, Hold, RanOn, Show, View, words};
use nova_model::{Fares, Ms, ThingId};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, EventKind, ExitTransition, Key, NodeId, PointerButton, Sheet, sheet, ui};

use crate::areas::Area;
use crate::float::{self, Under};
use crate::gives;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, item, opens, press, soon, taken};
use crate::start::Icon;
use crate::talk::{Talk, crew};
use crate::{clock, glide, marks, moving, rove, signs, unroll};

pub mod how;
#[cfg(test)]
mod missions_tests;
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
    /// How they stood when the pointer came into the list. Nothing changes under it.
    held: Option<Held>,
    /// What the person opened or closed, by who was sent first.
    open: HashMap<ThingId, bool>,
    /// On which computer those run that the person wants to see there. Nothing: on all.
    only: HashMap<ThingId, String>,
}

/// Where each stood, and of those that were sent together whether one saw their table.
#[derive(Clone, Default)]
struct Held {
    lines: HashMap<ThingId, usize>,
    missions: HashMap<ThingId, (usize, bool)>,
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

/// Their glass over the box would show the same ones once more, over what one just wrote. So it goes. In a narrow window the
/// side lies over the talk, and who comes back to that finds it as it was.
fn looks(nova: &mut Nova, of: ThingId, to: Option<ThingId>) {
    if nova.wide >= crate::panes::OVER {
        crew::hides(nova, of);
    }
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
    /// What it does now or what came of it.
    now: String,
    /// It waits for room, or for its limit.
    lacks: bool,
    on: Option<RanOn>,
    /// As what, when that was more than one.
    ran: Option<String>,
    /// How it ran: for the pointer, and all of it for who hears it.
    how: [String; 2],
}

impl Line {
    fn of(nova: &Nova, it: Helper) -> Option<Self> {
        let (d, to) = (&nova.desk, it.thing?);
        let fares = it.fares(d.now());
        let row = d.thing(to).filter(|it| it.waits && (it.lacks.is_some() || it.limit.is_some()));
        Some(Self {
            to,
            fares,
            now: how::now(d, &it),
            lacks: row.is_some() && fares == Fares::Waits,
            on: d.where_it_ran(to),
            ran: d.ran_as(to),
            how: [how::briefly(d, to), how::whole(d, to)],
            it,
        })
    }

    /// Its computer is away, and it would go on if it were not.
    fn gone(&self) -> Option<&nova_desk::Absent> {
        let works = matches!(self.fares, Fares::Works | Fares::Quiet | Fares::Waits);
        self.it.away.as_ref().filter(|it| works && !it.engine)
    }

    /// Where it runs, as one chooses it. Nothing when nobody knows.
    fn place(&self) -> Option<&str> {
        self.on.as_ref().map(|it| &*it.nick).filter(|it| !it.is_empty())
    }
}

/// Filters and stop actions use the computer identity, never its nickname.
fn place_key(on: &RanOn) -> String {
    on.host_id.map_or_else(|| format!("place:{}", on.says), |id| format!("host:{id}"))
}

/// Duplicate nicknames show the full name; even identical full names remain distinguishable.
fn place_label(on: &RanOn, places: &[(&RanOn, usize)]) -> String {
    if places.iter().filter(|it| it.0.nick == on.nick).count() < 2 {
        return on.nick.clone();
    }
    if places.iter().filter(|it| it.0.says == on.says).count() < 2 {
        return on.says.clone();
    }
    let n = places.iter().position(|it| place_key(it.0) == place_key(on)).unwrap_or_default() + 1;
    format!("{} ({n})", on.says)
}

/// Those that one message sent.
struct Mission {
    /// Who was sent first. That one stays the same.
    id: ThingId,
    name: String,
    goes_on: bool,
    began: Ms,
    ended: Ms,
    lines: Vec<Line>,
}

impl Mission {
    /// `all`: whom the session sent itself. Who helps one of them stands on the page of that one.
    fn of(it: &Batch, all: &mut HashMap<ThingId, (usize, Line)>) -> Option<Self> {
        let id = *it.all.iter().find(|id| all.contains_key(id))?;
        let mut lines: Vec<_> = it.all.iter().filter_map(|id| all.remove(id)).collect();
        lines.sort_by_key(|it| it.0);
        // Without the message its name would be that of its first line.
        let name = match it.by {
            Some(_) => it.name.clone(),
            None => words::many(lines.len(), "helper", "helpers"),
        };
        Some(Self {
            id,
            name,
            goes_on: it.goes_on() || it.stand.needs > 0,
            began: it.began,
            ended: it.ended.unwrap_or(it.began),
            lines: lines.into_iter().map(|it| it.1).collect(),
        })
    }

    /// Each computer once, in the order in which the first was sent there, and how many run on it.
    fn places(&self) -> Vec<(&RanOn, usize)> {
        let mut all: Vec<(&RanOn, usize)> = vec![];
        let mut lines: Vec<_> = self.lines.iter().filter(|it| it.place().is_some()).collect();
        lines.sort_by_key(|it| (it.it.since, it.to));
        for on in lines.into_iter().filter_map(|it| it.on.as_ref()) {
            match all.iter_mut().find(|it| place_key(it.0) == place_key(on)) {
                Some(it) => it.1 += 1,
                None => all.push((on, 1)),
            }
        }
        all
    }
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
    /// Of each table which lines it has, where they are drawn and how far down in it.
    lines: HashMap<String, glide::Lines>,
    /// How far down each table stood before they changed places.
    stood: HashMap<String, f32>,
    /// In which order.
    order: Vec<ThingId>,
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
            lines: HashMap::new(),
            stood: HashMap::new(),
            order: vec![],
            drawn: false,
            due: None,
        }
    }

    /// True: another talk stands there than before.
    fn draws(&mut self, doc: &mut Document, nova: &Nova) -> bool {
        let of = self.of;
        let mine = nova.see::<Mine>().0.get(&of);
        let held = mine.and_then(|it| it.held.as_ref());
        let all: Vec<_> = nova.desk.helpers_in_order(of).into_iter().filter_map(|it| Line::of(nova, it)).collect();
        self.due = all.iter().filter_map(|it| it.it.stands?.1).filter(|at| *at > nova.desk.now()).min();
        let here = nova.desk.looked_at(of).and_then(|here| all.iter().find(|it| it.to == here)).cloned();
        let at = |n, it: &Line| held.map_or(n, |held| held.lines.get(&it.to).copied().unwrap_or(usize::MAX));
        let mut each: HashMap<_, _> = all.into_iter().enumerate().map(|(n, it)| (it.to, (at(n, &it), it))).collect();
        let mut missions: Vec<_> = nova.desk.batches(of).iter().filter_map(|it| Mission::of(it, &mut each)).collect();
        // What goes on is before what is over, and the newest is first.
        missions.sort_by_key(|it| !it.goes_on);
        // When all is over the last one is what one came for.
        let first = missions.first().map(|it| it.id);
        let mut opens: HashMap<_, _> = missions.iter().map(|it| (it.id, it.goes_on || first == Some(it.id))).collect();
        if let Some(held) = held {
            missions.sort_by_key(|it| held.missions.get(&it.id).map_or(usize::MAX, |it| it.0));
            opens.extend(held.missions.iter().map(|(id, it)| (*id, it.1)));
        }
        let holds = Held {
            lines: missions.iter().flat_map(|it| &it.lines).enumerate().map(|(n, it)| (it.to, n)).collect(),
            missions: missions.iter().enumerate().map(|(n, it)| (it.id, (n, opens[&it.id]))).collect(),
        };
        if let Some(mine) = mine {
            opens.extend(&mine.open);
        }
        let order: Vec<_> = missions.iter().map(|it| it.id).collect();
        if self.order != order {
            self.stood = self.tables(doc).into_iter().map(|(key, _, y)| (key, y)).collect();
            self.order = order;
        }
        let was = self.talk.as_ref().map(|it| it.0);
        if here.is_some() && was.is_none() {
            self.slides = self.list != NodeId::default();
        }
        self.visit += usize::from(here.as_ref().is_some_and(|it| was != Some(it.to)));
        let (mut list, mut talk) = <(NodeId, NodeId)>::default();
        ui!(retain doc, self.at =>
            <div class="helpers-in" class:one={here.is_some()}>
                <div class="helpers-all" inert={here.is_some()}>
                    <div ref={&mut list} class="helpers-list scrolls soft-end" role="group" aria-label={words::HELPERS}
                        on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".helpers-line, .helpers-of", [&[Key::Up], &[Key::Down]])}
                        on:pointerenter={move |doc: &mut Document, _: &mut Event| { let holds = holds.clone(); soon(doc, move |n| state(n, of).held = Some(holds)); }}
                        on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| state(n, of).held = None)}>
                        if missions.is_empty() { <p class="helpers-none">"No helpers yet"</p> }
                        for it in missions.iter(), key = it.id.0 {
                            <section class="helpers-mission" class:helpers-opened={opens[&it.id]} data-of={it.id.to_string()}>
                                {|doc: &mut Document, at| head(doc, at, nova, of, it, opens[&it.id])}
                                {|doc: &mut Document, at| unroll::rolls(doc, at, opens[&it.id], |doc, at| table(doc, at, nova, of, it, mine.and_then(|mine| mine.only.get(&it.id))))}
                            </section>
                        }
                    </div>
                </div>
                for one in here.iter(), key = self.visit {
                    <div class="helpers-talk" class:slides={self.slides} exit={ExitTransition::class("bye")}>
                        <div class="helpers-head">
                            <button class="icon mid helpers-back" title="Back to all helpers" aria-label="Back to all helpers" on:click={press(move |n| sees(n, of))}><i:arrow-left/></button>
                            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, &one.it)}</span>
                            <b class="fades">{&one.it.does}</b>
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

    /// Each table, and how far down it stands.
    fn tables(&self, doc: &mut Document) -> glide::Lines {
        if self.list == NodeId::default() || !doc.is_attached(self.list) {
            return vec![];
        }
        let all: Vec<_> = doc.query_all_in(self.list, ".helpers-mission:not(.bye)").into_iter().flatten().collect();
        stands(doc, all, self.list)
    }

    /// Those that changed places go from where they stood. A line stays in its table, so it is measured there: what opens or
    /// closes above moves the table as a whole.
    fn moves(&mut self, doc: &mut Document) {
        let (stood, mut was) = (std::mem::take(&mut self.stood), std::mem::take(&mut self.lines));
        let quick = crate::pace::at_once(doc);
        for (key, table, y) in self.tables(doc) {
            if let Some(from) = stood.get(&key).filter(|from| !quick && (*from - y).abs() > 1.0) {
                glide::goes(doc, table, Vec2::new(0.0, from - y), glide::SLIDES);
            }
            let rows: Vec<_> = doc.query_all_in(table, ".helpers-row:not(.bye)").into_iter().flatten().collect();
            let now = stands(doc, rows, table);
            if let Some(was) = was.remove(&key).filter(|_| !quick) {
                glide::passes(doc, &was, &now);
                for (key, node, y) in &now {
                    if let Some((_, _, stood)) = was.iter().find(|it| it.0 == *key).filter(|it| (it.2 - y).abs() > 1.0)
                    {
                        glide::goes(doc, *node, Vec2::new(0.0, stood - y), glide::SLIDES);
                    }
                }
            }
            self.lines.insert(key, now);
        }
    }
}

/// Of each whose it is, and how far down it stands in this one.
fn stands(doc: &mut Document, all: Vec<NodeId>, within: NodeId) -> glide::Lines {
    let mut found = vec![];
    for it in all {
        doc.rect(it);
        let y = doc.offset_in(it, within).y;
        found.extend(doc.attr(it, "data-of").and_then(|it| it.text()).map(|key| (key.to_string(), it, y)));
    }
    found
}

/// The line of what one message sent: all there is of it while it is closed.
fn head(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, it: &Mission, open: bool) -> NodeId {
    let (id, all) = (it.id, words::many(it.lines.len(), "helper", "helpers"));
    let ended = nova.desk.at_the_wall(it.ended);
    let day = words::capital(ended.split(", ").next().unwrap_or_default());
    let heard = marks::listed(&[
        &it.name,
        if it.name == all { "" } else { &all },
        if it.goes_on { words::AT_WORK } else { &day },
    ]);
    ui!(retain doc, at =>
        <button class="helpers-of" title={it.name.clone()} aria-label={heard} aria-expanded={open.to_string()} on:click={press(move |n| _ = state(n, of).open.insert(id, !open))}>
            <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="helpers-of-name fades">{&it.name}</span>
            if !open {
                {|doc: &mut Document, at| {
                    let (seen, more) = signs::split(it.lines.len());
                    let ones: Vec<_> = it.lines[..seen].iter().map(|it| crew::one(&it.it)).collect();
                    signs::together(doc, at, ["helpers-pile", "", "", "helpers-more"], &ones, more)
                }}
            }
            <span class="helpers-when digits">if it.goes_on { {|doc: &mut Document, at| clock::short(doc, at, it.began)} } else { <span>{&day}</span> }</span>
        </button>
    )
}

/// The computers that one can choose, when there is more than one, and a line for each who runs there. `only`: the one chosen.
fn table(doc: &mut Document, at: NodeId, nova: &Nova, of: ThingId, it: &Mission, only: Option<&String>) -> NodeId {
    let (id, places) = (it.id, it.places());
    // A chosen computer stays chosen even when its last helper moves or disappears.
    let all: Vec<_> = it
        .lines
        .iter()
        .cloned()
        .map(|mut line| {
            if let Some(on) = &mut line.on {
                on.nick = place_label(on, &places);
            }
            line
        })
        .collect();
    let lines: Vec<_> = all
        .iter()
        .filter(|it| only.is_none_or(|only| it.on.as_ref().is_some_and(|on| place_key(on) == *only)))
        .collect();
    let columns = how::columns(all.iter().map(|it| (&*it.it.does, it.on.as_ref())));
    // One alone has the way in its own talk.
    let stops: Vec<_> = lines.iter().map(|it| it.to).filter(|it| nova.desk.can_stop(*it)).collect();
    let stop_all = only
        .and_then(|key| places.iter().find(|it| place_key(it.0) == *key))
        .map_or("Stop all".into(), |it| format!("Stop all on {}", place_label(it.0, &places)));
    // Of one that is away one knows where it is, also when nobody wrote down where it ran.
    let says_where = !places.is_empty() || it.lines.iter().any(|it| it.gone().is_some());
    let pills: Vec<_> = if places.len() > 1 || only.is_some() {
        [(None, it.lines.len())].into_iter().chain(places.iter().map(|it| (Some(it.0), it.1))).collect()
    } else {
        vec![]
    };
    let chooses = |on: Option<&RanOn>| {
        let key = on.map(place_key);
        move |n: &mut Nova| {
            let all = &mut state(n, of).only;
            match &key {
                Some(it) => all.insert(id, it.clone()),
                None => all.remove(&id),
            };
        }
    };
    ui!(retain doc, at =>
        <div class="helpers-table" class:says-where={says_where} style={columns}>
            if !pills.is_empty() {
                <div class="helpers-pills" role="group" aria-label="Computers">
                    for (on, count) in pills.iter(), key = on.map(place_key).unwrap_or_default() {
                        <button class="act bare helpers-only" aria-pressed={(on.map(place_key).as_ref() == only).to_string()} on:click={press(chooses(*on))}>
                            if let Some(made) = on.and_then(|it| it.made) { <i:{marks::computer(made)}/> }
                            <span>{on.map_or_else(|| "All".into(), |it| place_label(it, &places))}</span>
                            <span class="helpers-many digits">{count.to_string()}</span>
                        </button>
                    }
                </div>
            }
            <div class="helpers-cols" aria-hidden="true">
                <span>"Helper"</span>
                if says_where { <span class="helpers-col-on">"Computer"</span> }
                <span>"Model"</span><span>"Now"</span><span>"Time"</span>
            </div>
            if lines.is_empty() && only.is_some() { <p class="helpers-none">"No helpers on the selected computer"</p> }
            for one in lines.iter(), key = one.to.0 { <div class="helpers-row" data-of={one.to.to_string()} memo={(Line::clone(one), says_where)}>{|doc: &mut Document, at| line(doc, at, of, one, says_where)}if one.it.starts.is_some() { <div class="helpers-starts">{|doc: &mut Document, at| crew::starts(doc, at, one.to, &one.it, "page")}</div> }</div> }
            if stops.len() > 1 { <button class="act bare helpers-stop" on:click={press(move |n| n.act_then_type(|d| stops.iter().for_each(|it| d.stop(*it))))}>{stop_all}</button> }
        </div>
    )
}

/// Who it is, where it runs, what it does now and for how long. Its model stands beside the computer.
fn line(doc: &mut Document, at: NodeId, of: ThingId, one: &Line, says_where: bool) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let (to, it, gone) = (one.to, &one.it, one.gone());
    let class = match one.fares {
        Fares::Needs => "calls-you",
        Fares::Stopped { failed: true } => "broke",
        _ => "",
    };
    let ran = one.ran.as_ref().unwrap_or(&it.model);
    let on = one.on.as_ref().filter(|_| gone.is_none()).map_or("", |it| &it.says);
    let [brief, whole] = &one.how;
    let title = format!("{}{brief}", if it.whole.is_empty() { &it.does } else { &it.whole });
    let does = it.does.clone();
    let node = ui!(retain doc, at =>
        <button id={line_id(to)} class={format!("helpers-line {class}")} title={title}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                if ev.button == PointerButton::Primary { moving::grip(doc, ev, Hold::Thing(to), &does) }
                float::asks(doc, ev, move |n, at| asked(n, of, to, at));
            }}
            on:keydown={move |doc: &mut Document, ev: &mut Event| float::asks_by_keys(doc, ev, ev.current, move |n, at| asked(n, of, to, at))}
            on:click={opens(move |n| shows(n, of, to))}>
            <span class="helper-sign">{|doc: &mut Document, at| crew::sign(doc, at, it)}</span>
            <span class="helpers-name fades">{&it.does}</span>
            if says_where { {|doc: &mut Document, at| how::on(doc, at, one.on.as_ref(), gone)} }
            <span class="helpers-model fades">{&it.model}</span>
            <span class="helpers-word" class:helpers-waits={one.lacks}><span class="fades">{&one.now}</span></span>
            <span class="helper-time">{|doc: &mut Document, at| crew::time(doc, at, it)}</span>
        </button>
    );
    signs::hears_gone(doc, node, marks::listed(&[&it.does, ran, on, &one.now, whole]), gone);
    node
}

/// What the right button offers on the line of a helper.
fn asked(nova: &mut Nova, of: ThingId, to: ThingId, at: Under) {
    let given = gives::held(nova, to);
    gives::only(nova, given, item(Icon::ExternalLink, "Open", move |n| shows(n, of, to)), at);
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
