//! The sheets of glass of a plan: what stands behind a step, how many are at work at the same time, and the list that an
//! agent keeps for itself.

use nova_desk::{Doing, Far, Show, Sign, words};
use nova_model::{
    StepId, ThingId,
    plans::{By, DoPlan, MOST_AT_ONCE, Plan, Set, State, Step, Then},
};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::view::{field, who_id};
use super::{Caret, Field, Plans, hand_on_all, moved, take_list, to};
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, press, taken};
use crate::rove::several;
use crate::start::Icon;

pub const STEP: &str = "Step";
const RULES: &str = "At a time";
/// So many models that were used lately are offered for a helper.
const LATELY: usize = 3;

pub fn rules_id(thing: ThingId) -> String {
    format!("rules-{thing}")
}

/// What stands behind a step: who does it, when it begins, where, and what else one can do with it.
pub fn step(nova: &mut Nova, thing: ThingId, id: StepId) {
    hand_on_all(nova);
    let plans = nova.my::<Plans>();
    (plans.glass, plans.others, plans.back) = (Some((thing, id)), false, Some(who_id(id)));
    nova.sheet(Under::Below(who_id(id)), STEP, move |_, at, _| {
        Box::new(Glass { at, what: What::Step(thing, id), first: true })
    });
}

pub fn rules(nova: &mut Nova, thing: ThingId) {
    nova.my::<Plans>().back = Some(rules_id(thing));
    nova.sheet(Under::Node(rules_id(thing)), RULES, move |_, at, _| {
        Box::new(Glass { at, what: What::Rules(thing), first: true })
    });
}

/// All of the agent's own list, out of the box.
pub fn list(nova: &mut Nova, thing: ThingId, pressed: String) {
    nova.sheet(Under::Box(thing, pressed), words::OWN_LIST, move |_, at, _| {
        Box::new(Glass { at, what: What::List(thing), first: true })
    });
}

#[derive(Clone, Copy)]
enum What {
    Step(ThingId, StepId),
    Rules(ThingId),
    List(ThingId),
}

struct Glass {
    at: NodeId,
    what: What,
    first: bool,
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let (What::Step(thing, _) | What::Rules(thing) | What::List(thing)) = self.what;
        let mine = |show: &Show| match show {
            Show::Plan(it) | Show::Chat(it) | Show::Thing(it) => *it == thing,
            Show::Models | Show::Computers => true,
            _ => false,
        };
        if !news.any(mine) && !news.own::<Plans>() {
            return;
        }
        let it = nova.desk.plan(thing);
        ui!(retain doc, self.at =>
            <div class="plan-glass" class:of-rules={matches!(self.what, What::Rules(_))} on:keydown={|doc: &mut Document, ev: &mut Event| arrows(doc, ev)}>
                match self.what {
                    What::Step(_, id) => <div class="plan-items scrolls">if let Some(it) = it && let Some(step) = it.step(id) {
                        <div>{|doc: &mut Document, at| of_step(doc, at, nova, it, step)}</div>
                    }</div>,
                    What::Rules(_) => <div class="plan-items">if let Some(it) = it { <div>{|doc: &mut Document, at| of_rules(doc, at, it)}</div> }</div>,
                    What::List(_) => <div class="plan-list-all">
                        // How far it is stands right below, in the line that it was opened from.
                        if nova.desk.doing(thing).is_some_and(|it| !it.page) { {|doc: &mut Document, at| crate::talk::head::named(doc, at, thing, words::OWN_LIST, "")} }
                        <div class="plan-items scrolls"><div>{|doc: &mut Document, at| of_list(doc, at, nova, thing)}</div></div></div>,
                }
            </div>
        );
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        if std::mem::take(&mut self.first)
            && let Some(first) = doc.tab_stops(self.at).first().copied()
        {
            doc.focus(first);
        }
    }
}

/// Up and down go from one to the next.
fn arrows(doc: &mut Document, ev: &mut Event) {
    let down = match ev.key {
        Some(Key::Down) => true,
        Some(Key::Up) => false,
        _ => return,
    };
    let all = doc.tab_stops(ev.current);
    let at = all.iter().position(|it| Some(*it) == doc.focused());
    let next = match at {
        Some(at) if down => (at + 1) % all.len(),
        Some(at) => (at + all.len() - 1) % all.len(),
        None => 0,
    };
    if let Some(next) = all.get(next) {
        doc.focus(*next);
        taken(ev);
    }
}

/// One of several, with a tick when it is so.
struct Choice {
    key: String,
    name: String,
    on: bool,
    to: Set,
    /// One ticks several of them, so then the glass stays.
    stays: bool,
}

fn choice(doc: &mut Document, at: NodeId, thing: ThingId, step: StepId, it: &Choice) -> NodeId {
    ui!(retain doc, at =>
        <button id={it.key.clone()} class="row" role="menuitemradio" aria-checked={it.on.to_string()} on:click={press({
            let (to, stays) = (it.to.clone(), it.stays);
            move |n| {
                n.act(|d| d.do_plan(DoPlan::Step { thing, step, set: to.clone() }));
                if !stays { n.shut(); }
            }
        })}>
            <span class="ticks">if it.on { <i:check/> }</span>
            <span class="fades">{&it.name}</span>
        </button>
    )
}

fn quoted(it: &Plan, id: &StepId) -> Option<String> {
    Some(format!("“{}”", nova_model::called(&it.step(*id)?.words)))
}

/// Who does it.
fn hands(nova: &Nova, thing: ThingId, step: &Step) -> Vec<Choice> {
    let one =
        |key: String, name: String, by: By| Choice { key, name, on: step.by == by, to: Set::By(by), stays: false };
    let mut picks = nova.desk.picks_lately(thing);
    picks.truncate(LATELY);
    if let By::Helper(Some(own)) = &step.by
        && !picks.contains(own)
    {
        picks.insert(0, own.clone());
    }
    let mut all = vec![
        one("by-here".into(), "This session".into(), By::Here),
        one("by-helper".into(), "A helper, in a session of its own".into(), By::Helper(None)),
    ];
    all.extend(picks.into_iter().enumerate().map(|(at, pick)| {
        let name = format!("A helper with {}", nova.desk.pick_name(thing, &pick).0);
        one(format!("by-{at}"), name, By::Helper(Some(pick)))
    }));
    all
}

/// The others that it could come after: not one that waits for it.
fn could<'a>(it: &'a Plan, step: &Step) -> Vec<&'a Step> {
    let (thing, id) = (it.thing, step.id);
    let fits = |other: &&Step| {
        let set = Set::Needs(Some(vec![other.id]));
        other.id != id && it.clone().does(&DoPlan::Step { thing, step: id, set }).is_ok()
    };
    it.real().filter(fits).collect()
}

/// When it begins, and which others it waits for when one wants to choose them.
fn begins(it: &Plan, step: &Step, open: bool) -> (Vec<Choice>, Vec<Choice>) {
    let above = it.steps.first().is_some_and(|first| first.id != step.id);
    let needs = step.needs.as_deref();
    let one = |key: String, name: String, on: bool, needs: Option<Vec<StepId>>, stays: bool| Choice {
        key,
        name,
        on,
        to: Set::Needs(needs),
        stays,
    };
    let mut all = vec![];
    if above {
        all.push(one("after-above".into(), "After the step above".into(), needs.is_none(), None, false));
    }
    let free = needs.map_or(!above, <[StepId]>::is_empty) && !open;
    all.push(one("at-once".into(), "At once".into(), free, Some(vec![]), false));
    if !open {
        return (all, vec![]);
    }
    let others = could(it, step).into_iter().map(|other| {
        let on = needs.is_some_and(|needs| needs.contains(&other.id));
        let mut to = needs.unwrap_or_default().to_vec();
        if on {
            to.retain(|need| *need != other.id)
        } else {
            to.push(other.id)
        }
        one(format!("after-{}", other.id), format!("After “{}”", nova_model::called(&other.words)), on, Some(to), true)
    });
    (all, others.collect())
}

fn of_step(doc: &mut Document, at: NodeId, nova: &Nova, it: &Plan, step: &Step) -> NodeId {
    let (thing, id) = (it.thing, step.id);
    let open = nova.see::<Plans>().others;
    // Settled while it is at work.
    let settles = !step.at_work();
    let (when, others) = begins(it, step, open);
    let after: Vec<String> = step.needs.iter().flatten().filter_map(|id| quoted(it, id)).collect();
    let some = !after.is_empty();
    let after = if some { format!("After {}", words::and(after)) } else { "After other steps".into() };
    let choose = settles && !open && !could(it, step).is_empty();
    let does = does(it, step);
    ui!(retain doc, at =>
        <div>
            if settles {
                <h3 class="head">"Who does it"</h3>
                for one in hands(nova, thing, step).iter(), key = one.key.clone() { <div>{|doc: &mut Document, at| choice(doc, at, thing, id, one)}</div> }
                <h3 class="head">"It begins"</h3>
                for one in when.iter().chain(&others), key = one.key.clone() { <div>{|doc: &mut Document, at| choice(doc, at, thing, id, one)}</div> }
                if choose {
                    <button id="after-others" class="row" aria-expanded="false" on:click={press(move |n| {
                        n.my::<Plans>().others = true;
                        // The line that was pressed is gone, and they stand in its place.
                        n.later(|doc, _| if let Some(first) = drawn(doc, ".plan-glass [id^=\"after-\"]:not(#after-above)") { doc.focus(first) });
                    })}>
                        <span class="ticks">if some { <i:check/> }</span>
                        <span class="fades">{&after}</span>
                    </button>
                }
                <h3 class="head">"Where it works"</h3>
                <div class="plan-folder">{|doc: &mut Document, at| field(doc, at, nova, thing, Field::Folder(id), "Folder", "Anywhere in the project")}</div>
                <div class="plan-gap"></div>
            }
            for one in does.iter(), key = one.key {
                <button id={one.key} class="row" on:click={press({
                    let act = one.act.clone();
                    move |n| {
                        n.shut();
                        match &act {
                            Act::SaysDone => to(n, thing, Field::Done(id), Caret::End),
                            Act::Again => n.act(|d| d.step_again(thing, id)),
                            Act::Moves(down) => moved(n, thing, id, *down),
                            Act::Plan(act) => n.act(|d| d.do_plan(act.clone())),
                        }
                    }
                })}><span class="fades">{one.name}</span>if !one.keys.is_empty() { <kbd>{one.keys}</kbd> }</button>
            }
        </div>
    )
}

#[derive(Clone)]
enum Act {
    SaysDone,
    Again,
    Moves(bool),
    Plan(DoPlan),
}

struct Does {
    key: &'static str,
    name: &'static str,
    keys: &'static str,
    act: Act,
}

/// What one can do with it now.
fn does(it: &Plan, step: &Step) -> Vec<Does> {
    let (thing, id) = (it.thing, step.id);
    let set = |set| Act::Plan(DoPlan::Step { thing, step: id, set });
    let mut all = vec![];
    let mut add = |could: bool, key, name, keys, act| {
        if could {
            all.push(Does { key, name, keys, act });
        }
    };
    let (up, down) = if cfg!(target_os = "macos") { ("Option+Up", "Option+Down") } else { ("Alt+Up", "Alt+Down") };
    let rests = !step.at_work();
    let done = step.state == State::Done;
    add(step.done_when.is_empty() && !done, "say-done", "Say what tells that it is done", "", Act::SaysDone);
    let stops = (step.at_work() && step.then.is_none()) || step.due;
    add(stops, "stop-step", "Stop this step", "", Act::Plan(DoPlan::Stop { thing, step: Some(id), seen: None }));
    add(step.state != State::Todo && step.then != Some(Then::Again), "again-step", "Do it again", "", Act::Again);
    add(it.steps.first().is_some_and(|it| it.id != id), "move-up", "Move up", up, Act::Moves(false));
    add(it.steps.last().is_some_and(|it| it.id != id), "move-down", "Move down", down, Act::Moves(true));
    add(rests && !done, "mark-done", "Mark as done", "", set(Set::Done));
    add(rests, "remove-step", "Remove this step", "", set(Set::Gone));
    all
}

/// How many steps are at work at the same time.
fn of_rules(doc: &mut Document, at: NodeId, it: &Plan) -> NodeId {
    let (thing, now, together) = (it.thing, it.at_once, it.together);
    let set = move |n: &mut Nova, at_once: u32, together: bool| {
        n.act(|d| d.do_plan(DoPlan::Rules { thing, at_once, together }))
    };
    ui!(retain doc, at =>
        <div>
            <h3 class="head">"At most so many steps at a time"</h3>
            {|doc: &mut Document, at| several(doc, at, "Steps at a time", "several plan-counts",
                (1..=MOST_AT_ONCE).map(|n| (format!("at-a-time-{n}"), n.to_string(), n)), now, move |nova, n| set(nova, n, together))}
            <button id="together" class="row" role="menuitemcheckbox" aria-checked={together.to_string()} on:click={press(move |n| set(n, now, !together))}>
                <span class="ticks">if together { <i:check/> }</span>
                <span class="fades">"Also steps in the same folder"</span>
            </button>
        </div>
    )
}

/// The name of the part that begins with this step, and how much of it is done.
fn part<'a>(it: &Doing<'a>, step: usize) -> Option<(&'a str, String)> {
    let nth = it.parts.iter().position(|(from, _)| *from == step)?;
    let end = it.parts.get(nth + 1).map_or(it.steps.len(), |(from, _)| *from);
    let done = it.steps[step..end].iter().filter(|(far, _)| *far == Far::Done).count();
    Some((it.parts[nth].1, format!("{done}/{}", end - step)))
}

/// The list that the agent keeps for itself, also when all of it is done. Nobody is at a step while no turn runs.
pub fn of_list(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let it = nova.desk.list_of(thing);
    let at_step = nova.desk.doing(thing).filter(|it| !it.page).map(|it| it.at);
    let limit = nova.desk.waits_for_plan(thing).is_some();
    let guest = nova.desk.is_guest(thing);
    ui!(retain doc, at =>
        <div>
            if let Some(it) = &it {
                <ol class="plan-list">
                    for (i, (far, words)) in it.steps.iter().enumerate(), key = i {
                        <li>
                            if let Some((name, count)) = part(it, i) { <p class="plan-part"><span class="fades">{name}</span><span class="digits">{|doc: &mut Document, at| crate::count::bare(doc, at, &count)}</span></p> }
                            <div class="plan-of-list" class:past={*far == Far::Done} class:now={Some(i) == at_step}>
                                <span class="plan-tick">if *far == Far::Done { <i:check/> } else if Some(i) == at_step && limit { {|doc: &mut Document, at| crate::marks::draw(doc, at, Sign::Limit, Icon::Limit)} } else if Some(i) == at_step { {|doc: &mut Document, at| crate::signs::work(doc, at, crate::signs::does(nova, thing))} } else { <i class="pl-nth digits">{(i + 1).to_string()}</i> }</span>
                                <span>{words}</span>
                            </div>
                        </li>
                    }
                </ol>
                // Then one can change it, and it goes on step by step.
                if !guest && !it.over() { <button id="make-plan" class="row" on:click={press(move |n| { n.shut(); take_list(n, thing); })}><span class="fades">{words::MAKE_PLAN}</span></button> }
            }
        </div>
    )
}
