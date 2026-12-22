//! The row above the chat box: how fast the work goes, what it does now, how far the plan is, who helps. Each part opens
//! upwards. When a turn ends the row offers what changed, and when a session asks, its question is here.

use std::rc::Rc;

use nova_model::{Agent, Ask, Call, Id, Kind, Phase, Status, Step, Tool};
use stencil_ui::{Document, Event, ExitTransition, ItemSelection, NodeId, ui};

use super::{
    Shared, chat,
    dots::{Graph, Turning, css},
    icons::Icon,
};
use crate::{
    rows::{clock, minutes, tokens},
    state::{Drawer, Input, Menu, State, engine_name, how_name},
};

/// A plan with more steps than this shares its ticks.
const TICKS: usize = 16;

pub fn graph_id(pane: u64) -> String {
    format!("graph-{pane}")
}

pub fn draw(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, state: &State, pane: u64, id: &Id) -> NodeId {
    let empty = Default::default();
    let talk = state.talk(id).unwrap_or(&empty);
    let ask = state.asks.iter().find(|a| a.session == *id);
    let working = state.is_working(id);
    let changed = state
        .changes(id)
        .filter(|_| state.session(id).is_some_and(|s| matches!(s.status, Status::Done | Status::Idle)));
    if ask.is_none() && !working && changed.is_none() && talk.pace.is_empty() {
        return ui!(retain doc, parent => <div class="gone"></div>);
    }
    if let Some(ask) = ask {
        return question(doc, parent, state, ask);
    }
    let open = state.drawer.filter(|(p, _)| *p == pane).map(|d| d.1);
    let time = state.turn_time(id).map(minutes);
    let plan = state.progress(id).filter(|p| changed.is_none() && p.2 > 0);
    let full = plan.map_or(0, |(_, done, of)| done * of.min(TICKS) / of);
    let colour = css(state.kind(id));
    let live = working.then(|| state.kind(id));
    let toggle = |drawer| Input::Drawer { pane, drawer };
    ui!(retain doc, parent =>
        <div class="deck">
            if let Some(open) = open {
                <div class="gr grow" exit={ExitTransition::class("c")}><div>
                    match open {
                        Drawer::Trace => <div>{|doc: &mut Document, at| trace(doc, at, shared, state, id)}</div>,
                        Drawer::Plan => <div>{|doc: &mut Document, at| steps(doc, at, &talk.plan, live)}</div>,
                        Drawer::Agents => <div>
                            {|doc: &mut Document, at| cards(doc, at, state, id, &talk.agents, state.now_ms)}
                        </div>,
                    }
                </div></div>
            }
            <div class="dk">
                <button class="do" class:on={open == Some(Drawer::Trace)} title="Every step it takes"
                    aria-expanded={(open == Some(Drawer::Trace)).to_string()} on:click={toggle(Drawer::Trace)}>
                    if !talk.pace.is_empty() {
                        <i id={graph_id(pane)}>{|doc: &mut Document, at| {
                            let graph = Graph::of(&talk.pace, working);
                            ui!(retain doc, at => <Graph props={graph}/>)
                        }}</i>
                    } else if working {
                        <Turning props={state.kind(id)}/>
                    } else {
                        <i class="mk done"><i:check/></i>
                    }
                    <span class="sm">{time}</span>
                    <span class="n" role="status">{state.doing(id)}</span>
                </button>
                if let Some(c) = changed {
                    <button class="k" on:click={Input::Side(Tool::Changes)}>
                        "Review"<span class="sm">{chat::counts(c.added, c.removed)}</span>
                    </button>
                    <button class="k" on:click={Input::Add { pane, text: "Open a pull request".into() }}>
                        "Open a pull request"
                    </button>
                }
                if let Some((_, done, of)) = plan {
                    <button class="k" class:on={open == Some(Drawer::Plan)} title="Plan" aria-label={format!("Plan, {done} of {of} done")}
                        aria-expanded={(open == Some(Drawer::Plan)).to_string()} on:click={toggle(Drawer::Plan)}>
                        <span class="ticks">
                            for i in 0..of.min(TICKS), key = i {
                                <i class:d={i < full} class:w={i == full && working}
                                    style:background-color={(i == full && working).then_some(colour.as_str())}></i>
                            }
                        </span>
                        <span class="sm">{format!("{done}/{of}")}</span>
                    </button>
                }
                if !talk.agents.is_empty() && changed.is_none() {
                    <button class="k ags" class:on={open == Some(Drawer::Agents)} title={agents(talk.agents.len())}
                        aria-label={agents(talk.agents.len())} aria-expanded={(open == Some(Drawer::Agents)).to_string()}
                        on:click={toggle(Drawer::Agents)}>
                        for a in talk.agents.iter().take(8), key = a.id.clone() {
                            <i>{|doc: &mut Document, at| agent_mark(doc, at, state, a)}</i>
                        }
                    </button>
                }
            </div>
        </div>
    )
}

fn agents(count: usize) -> String {
    if count == 1 { "1 agent".into() } else { format!("{count} agents") }
}

fn agent_mark(doc: &mut Document, at: NodeId, state: &State, agent: &Agent) -> NodeId {
    ui!(retain doc, at =>
        <span class="mark">
            match agent.status {
                Status::Working | Status::Queued => <Turning props={state.kind(&agent.id)}/>,
                Status::Asks => <i class="mk ask"><i:ask/></i>,
                Status::Done | Status::Idle => <i class="mk done"><i:check/></i>,
                Status::Stopped | Status::Failed => <i class="mk"><i:stop/></i>,
            }
        </span>
    )
}

fn question(doc: &mut Document, parent: NodeId, state: &State, ask: &Ask) -> NodeId {
    ui!(retain doc, parent =>
        <div class="deck"><div class="dk">
            <div class="do"><i class="mk ask"><i:ask/></i><span class="n" role="status">{&ask.text}</span></div>
            for (i, option) in ask.options.iter().enumerate(), key = i {
                <button class="k" class:y={!ask.many && i == 0} class:on={state.picked.contains(option)}
                    on:click={
                        if ask.many { Input::PickAnswer(option.clone()) }
                        else { Input::Answer { ask: ask.id.clone(), text: option.clone() } }
                    }>{option}</button>
            }
            if ask.many && !state.picked.is_empty() {
                <button class="k y" on:click={Input::Answer { ask: ask.id.clone(), text: state.picked.join("\n") }}>
                    "Answer"
                </button>
            }
        </div></div>
    )
}

/// Every call of this turn, then what it used.
fn trace(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, state: &State, id: &Id) -> NodeId {
    let calls: Rc<[(u64, Call)]> = state.trace(id).into_iter().map(|(at, c)| (at, c.clone())).collect();
    let usage = state.talk(id).and_then(|t| t.usage);
    let stamp =
        |(i, (_, c)): (usize, &(u64, Call))| (i as u64, stencil_hash::hash((&c.target, &c.result, c.took_ms, c.kind)));
    let stamps: Vec<_> = calls.iter().enumerate().map(stamp).collect();
    let mut list = NodeId::default();
    let of = Rc::clone(shared);
    let node = ui!(retain doc, parent =>
        <div class="tr">
            if calls.is_empty() { <p class="none">"No calls yet."</p> }
            <div ref={&mut list} class="trace sc" tabindex="0" role="log" aria-label="Every step it takes"
                on:scroll={move |doc: &mut Document, ev: &mut Event| chat::scrolled(doc, &of, ev.current)}>
                <VirtualList rows={stamps} selection={ItemSelection::Mount} estimate={|_, _| 22.0}>
                    |index, _key| <div>{|doc: &mut Document, at| chat::call(doc, at, &calls[index].1, Some(calls[index].0))}</div>
                </VirtualList>
            </div>
            if let Some(u) = usage {
                <div class="tot">
                    <span>{format!("{} read", tokens(u.read))}</span><span>{format!("{} written", tokens(u.written))}</span>
                    <span>{if u.plan { Some("on your plan".to_owned()) } else { u.usd.map(|c| format!("${c:.2}")) }}</span>
                </div>
            }
        </div>
    );
    chat::keep_end(doc, shared, list);
    node
}

/// Where the next session starts and with what.
pub fn runs(doc: &mut Document, parent: NodeId, state: &State, pane: u64) -> NodeId {
    let engine = state.run.engine.as_deref().map_or_else(|| "Automatic".into(), engine_name);
    let choices = [
        (Menu::Engine, engine),
        (Menu::Computer, state.computer_name(state.run.computer.as_deref()).to_owned()),
        (Menu::How, how_name(state.run.how).to_owned()),
    ];
    ui!(retain doc, parent =>
        <div class="deck"><div class="dk">
            for (i, (menu, name)) in choices.into_iter().enumerate(), key = i {
                <button id={format!("menu-{menu:?}-{pane}")} class="k" aria-haspopup="menu"
                    on:click={Input::Menu { menu, pane }}><span>{name}</span><i:down/></button>
            }
        </div></div>
    )
}

/// The plan, a phase at a time; finished phases are one line. While someone works on it, the step being done turns.
pub fn steps(doc: &mut Document, parent: NodeId, plan: &[Phase], live: Option<Kind>) -> NodeId {
    ui!(retain doc, parent =>
        <div class="plan">
            for (i, phase) in plan.iter().enumerate(), key = i {
                <div class="pg">{|doc: &mut Document, at| {
                    let done = phase.steps.iter().filter(|s| s.1 == Step::Done).count();
                    let over = done == phase.steps.len();
                    ui!(retain doc, at => <div>
                        <div class="ph" class:d={over}>
                            <span>{&phase.name}</span><span class="sm">{format!("{done} of {}", phase.steps.len())}</span>
                        </div>
                        if !over {
                            <div>
                                for (i, (name, step)) in phase.steps.iter().enumerate(), key = i {
                                    <div class="sx" class:d={*step == Step::Done} class:w={*step == Step::Now}>
                                        match (step, live) {
                                            (Step::Now, Some(kind)) => <span class="mark"><Turning props={kind}/></span>,
                                            (Step::Done, _) => <i:check/>,
                                            _ => <i:todo/>,
                                        }
                                        <span>{name}</span>
                                    </div>
                                }
                            </div>
                        }
                    </div>)
                }}</div>
            }
        </div>
    )
}

/// Where a drag of the agents began, and how far they were scrolled then.
struct Drag(Option<(f32, f32)>);

/// The agents a session sent out, in a row to drag sideways.
fn cards(doc: &mut Document, parent: NodeId, state: &State, session: &Id, agents: &[Agent], now_ms: i64) -> NodeId {
    ui!(retain doc, parent =>
        <div class="cards"
            on:pointerdown={|doc: &mut Document, ev: &mut Event| {
                doc.set_state(ev.current, Drag(Some((ev.x, doc.node(ev.current).scroll.x))));
            }}
            on:pointermove={|doc: &mut Document, ev: &mut Event| {
                let Some(&Drag(Some((from, at)))) = doc.state::<Drag>(ev.current) else { return };
                if !doc.has_class(ev.current, "drag") {
                    // Less than this is a click.
                    if (ev.x - from).abs() < 5.0 {
                        return;
                    }
                    doc.set_pointer_capture(ev.current);
                    doc.add_class(ev.current, "drag");
                }
                let left = (at - ev.x + from).clamp(0.0, doc.max_scroll(ev.current).x);
                doc.set_scroll(ev.current, left, 0.0);
            }}
            on:pointerup={|doc: &mut Document, ev: &mut Event| {
                doc.set_state(ev.current, Drag(None));
                doc.toggle_class(ev.current, "drag", false);
            }}
            on:wheel={|_: &mut Document, ev: &mut Event| {
                if ev.delta.y.abs() > ev.delta.x.abs() {
                    ev.delta = stencil_ui::gfx::Vec2::new(ev.delta.y, 0.0);
                }
            }}>
            for agent in agents, key = agent.id.clone() {
                <button class="cd" title={time(agent, now_ms)}
                    on:click={Input::Agent { session: session.clone(), id: agent.id.clone() }}>
                    <div class="t">{|doc: &mut Document, at| agent_mark(doc, at, state, agent)}{&agent.name}</div>
                    <div>{&agent.now}</div>
                </button>
            }
        </div>
    )
}

fn time(agent: &Agent, now_ms: i64) -> Option<String> {
    let started = agent.started_at_ms.filter(|_| agent.status == Status::Working)?;
    Some(format!("Working for {}", clock((now_ms - started).max(0) as u64 / 1000)))
}
