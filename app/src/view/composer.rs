//! The chat box, with what a session is doing built into its top: the plan, the agents, or what it changed.

use nova_model::{Agent, Id, Phase, Status, Step, Tool};
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use super::{
    chat::{counts, finished},
    icons::Icon,
    left::files,
};
use crate::{
    rows::clock,
    state::{Drawer, Input, Menu, Pane, State, engine_name, how_name},
};

pub fn field_id(pane: u64) -> String {
    format!("say-{pane}")
}

pub fn draw(doc: &mut Document, parent: NodeId, state: &State, pane: &Pane, now_ms: i64) -> NodeId {
    let session = pane.show.chat();
    let new = session.is_none();
    let working = session.is_some_and(|id| state.is_working(id));
    let draft = state.draft(&pane.show);
    let stop = state.stops(&pane.show);
    let key = pane.key;
    let hint = match session {
        None => "Start something new",
        Some(id) if state.asks.iter().any(|a| a.session == *id) => "Or tell it what you want",
        Some(_) => "What next?",
    };
    let memory = session.and_then(|id| state.talk(id)?.memory).map(|used| format!("{:.0}%", used * 100.0));
    let mut field = NodeId::default();
    let node = ui!(retain doc, parent =>
        <div class="comp">
            if new {
                {|doc: &mut Document, at| runs(doc, at, state, key)}
            } else if let Some(id) = session {
                {|doc: &mut Document, at| strip(doc, at, state, key, id, now_ms)}
            }
            <div class="say">
                if working { <i class="ring"></i> }
                <button id={format!("menu-Add-{key}")} class="ic" title="Add" aria-label="Add" aria-haspopup="menu"
                    on:click={Input::Menu { menu: Menu::Add, pane: key }}><i:plus/></button>
                <input ref={&mut field} id={field_id(key)} placeholder={hint} aria-label="Message"
                    on:input={move |doc: &mut Document, ev: &mut Event| {
                        let text = doc.input_value(ev.current).to_owned();
                        doc.emit(ev.current, Input::Typed { pane: key, text });
                    }}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        if ev.key == Some(Key::Enter) {
                            ev.prevent();
                            doc.emit(ev.current, Input::Send(key));
                        }
                    }}/>
                <button id={format!("menu-Model-{key}")} class="mod hm" title="Model" aria-haspopup="menu"
                    on:click={Input::Menu { menu: Menu::Model, pane: key }}>
                    if let Some(used) = &memory { <small title="Memory used">{used}</small> }
                    <span>{state.model_name(session.map(String::as_str))}</span>
                </button>
                <button class="go" class:y={stop || !draft.trim().is_empty()} title={if stop { "Stop" } else { "Send" }}
                    aria-label={if stop { "Stop" } else { "Send" }} on:click={Input::Send(key)}>
                    <i:{if stop { Icon::Stop } else { Icon::Up }}/>
                </button>
            </div>
        </div>
    );
    doc.sync_input_value(field, key, draft);
    node
}

/// Where the next session starts and with what.
fn runs(doc: &mut Document, parent: NodeId, state: &State, pane: u64) -> NodeId {
    let engine = state.run.engine.as_deref().map_or_else(|| "Automatic".into(), engine_name);
    let choices = [
        (Menu::Engine, engine),
        (Menu::Computer, state.computer_name(state.run.computer.as_deref()).to_owned()),
        (Menu::How, how_name(state.run.how).to_owned()),
    ];
    ui!(retain doc, parent =>
        <div class="strip"><div class="hx">
            for (i, (menu, name)) in choices.into_iter().enumerate(), key = i {
                <button id={format!("menu-{menu:?}-{pane}")} class="k" class:first={i == 0} aria-haspopup="menu"
                    on:click={Input::Menu { menu, pane }}><span>{name}</span><i:down/></button>
            }
        </div></div>
    )
}

fn strip(doc: &mut Document, parent: NodeId, state: &State, pane: u64, id: &Id, now_ms: i64) -> NodeId {
    let talk = state.talk(id);
    let agents = talk.map_or(&[][..], |t| &t.agents);
    let plan = talk.map_or(&[][..], |t| &t.plan);
    let working = state.is_working(id);
    let changed = state.changes(id).filter(|_| finished(state, id));
    let progress = state.progress(id).filter(|_| changed.is_none());
    let step = progress.map(|(step, ..)| if working { step } else { "Stopped" });
    let open = state.drawer.filter(|(p, _)| *p == pane && changed.is_none()).map(|d| d.1);
    if changed.is_none() && progress.is_none() && agents.is_empty() {
        return ui!(retain doc, parent => <div class="gone"></div>);
    }
    ui!(retain doc, parent =>
        <div class="strip">
            if let Some(c) = changed {
                <div class="hx">
                    <button class="m" on:click={Input::Side(Tool::Changes)}>
                        <span>{format!("{} changed", files(c.files))}</span><small>{counts(c.added, c.removed)}</small>
                    </button>
                    <button class="k" on:click={Input::Add { pane, text: "Open a pull request".into() }}>
                        "Open a pull request"
                    </button>
                </div>
            } else {
                <div class="hx">
                    if let Some((_, done, of)) = progress {
                        <button class="m" aria-expanded={(open == Some(Drawer::Plan)).to_string()}
                            on:click={Input::Drawer { pane, drawer: Drawer::Plan }}>
                            <span>{step}</span><small>{format!("{done} of {of}")}</small>
                        </button>
                    } else {
                        <div class="m"></div>
                    }
                    if !agents.is_empty() {
                        <button class="k" class:on={open == Some(Drawer::Agents)}
                            aria-expanded={(open == Some(Drawer::Agents)).to_string()}
                            on:click={Input::Drawer { pane, drawer: Drawer::Agents }}>
                            {if agents.len() == 1 { "1 agent".into() } else { format!("{} agents", agents.len()) }}
                        </button>
                    }
                </div>
            }
            if let Some(open) = open {
                <div class="gr grow" exit={ExitTransition::class("c")}><div>
                    if open == Drawer::Plan {
                        {|doc: &mut Document, at| steps(doc, at, plan, working)}
                    } else {
                        {|doc: &mut Document, at| cards(doc, at, id, agents, now_ms)}
                    }
                </div></div>
            }
        </div>
    )
}

/// The plan, a phase at a time; finished phases are one line.
pub fn steps(doc: &mut Document, parent: NodeId, plan: &[Phase], working: bool) -> NodeId {
    ui!(retain doc, parent =>
        <div class="plan">
            for (i, phase) in plan.iter().enumerate(), key = i {
                <div class="pg">{|doc: &mut Document, at| {
                    let done = phase.steps.iter().filter(|s| s.1 == Step::Done).count();
                    let over = done == phase.steps.len();
                    ui!(retain doc, at => <div>
                        <div class="ph" class:d={over}>
                            <span>{&phase.name}</span><small>{format!("{done} of {}", phase.steps.len())}</small>
                        </div>
                        if !over {
                            <div>
                                for (i, (name, step)) in phase.steps.iter().enumerate(), key = i {
                                    <div class="sx" class:d={*step == Step::Done}>
                                        <i:{if *step == Step::Done { Icon::Check } else { Icon::Todo }}/>
                                        <span class:sh={*step == Step::Now && working}>{name}</span>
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
fn cards(doc: &mut Document, parent: NodeId, session: &Id, agents: &[Agent], now_ms: i64) -> NodeId {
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
                    <div>{&agent.name}</div>
                    <div class="t"><span class:sh={agent.status == Status::Working}>{&agent.now}</span></div>
                </button>
            }
        </div>
    )
}

fn time(agent: &Agent, now_ms: i64) -> Option<String> {
    let started = agent.started_at_ms.filter(|_| agent.status == Status::Working)?;
    Some(format!("Working for {}", clock((now_ms - started).max(0) as u64 / 1000)))
}
