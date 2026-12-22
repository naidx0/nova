//! The left side: this space's sessions by project, the question waiting for an answer, and the card beside a session
//! you point at.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use nova_model::{Id, Session, Status};
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, ui};

use super::{
    Shared,
    dots::Turning,
    icons::{Icon, STAR},
};
use crate::{
    rows::ago,
    state::{Held, Input, Land, Menu, State},
};

/// Resting on a session this long shows its card; with a card up already, the next comes at once.
const REST: f64 = 380.0;

/// The pointer or the keyboard came to a session, or left it.
#[derive(Clone)]
enum Point {
    At(Id),
    Away,
    Press(Id),
}

/// The card's session. It keeps the last one while it fades.
#[derive(Default)]
pub struct Tip {
    session: RefCell<Option<Id>>,
    shown: Cell<bool>,
    /// Clicked, so its card stays away until another session is pointed at.
    hushed: RefCell<Option<Id>>,
}

pub fn listen(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let to = Rc::clone(shared);
    doc.on_action::<Point>(root, move |doc, point| {
        let shared = Rc::clone(&to);
        let session = match point {
            Point::At(id) if shared.tip.hushed.borrow().as_ref() == Some(id) => return true,
            Point::At(id) => Some(id.clone()),
            Point::Away | Point::Press(_) => None,
        };
        match point {
            Point::At(_) => _ = shared.tip.hushed.take(),
            Point::Press(id) => _ = shared.tip.hushed.replace(Some(id.clone())),
            Point::Away => {}
        }
        let wait = match (&session, shared.tip.shown.get()) {
            (None, _) => 60.0,
            (Some(_), true) => 20.0,
            (Some(_), false) => REST,
        };
        doc.debounce(root, wait, move |doc| {
            shared.tip.shown.set(session.is_some() && !shared.state.borrow().slim);
            if session.is_some() {
                shared.tip.session.replace(session);
            }
            card(doc, root, &shared);
        });
        true
    });
}

pub fn draw(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    {
        let state = &*shared.state.borrow();
        list(doc, root, state);
        question(doc, root, state);
    }
    card(doc, root, shared);
}

fn list(doc: &mut Document, root: NodeId, state: &State) {
    let space = state.spaces.iter().find(|s| s.id == state.space).map_or("Nova", |s| &s.name);
    let old: Vec<_> = state.listed(true).collect();
    let mut list = NodeId::default();
    ui!(retain doc, root =>
        <nav class="left" aria-label="Sessions">
            <div class="sp">
                <button id="menu-Space-0" class="nm" aria-haspopup="menu"
                    on:click={Input::Menu { menu: Menu::Space, pane: 0 }}>
                    <svg viewBox="0 0 100 100" aria-hidden="true"><path d={STAR}/></svg>{space}
                </button>
            </div>
            <button class="r neo" on:click={Input::NewTab(None)}>
                <i:pen/><span class="n">"New session"</span><span class="sm">"Ctrl T"</span>
            </button>
            for id in [&state.space], key = id.clone() {
                <div ref={&mut list} class="list sc" class:asks={state.ask().is_some()}>
                    for project in state.here(), key = project.id.clone() {
                        <section class="pj">
                            <button class="h" title={format!("New session in {}", project.name)}
                                on:click={Input::NewTab(Some(project.id.clone()))}>
                                <span>{&project.name}</span><span>{project.branch.as_deref()}</span>
                            </button>
                            <div class="rows">
                                for s in state.listed(false).filter(|s| s.project == project.id), key = s.id.clone() {
                                    <div class="ro" exit={ExitTransition::class("bye")}>
                                        {|doc: &mut Document, at| row(doc, at, state, s)}
                                    </div>
                                }
                            </div>
                        </section>
                    }
                    if !old.is_empty() {
                        <div>
                            <button class="r stl" class:op={state.old_open} on:click={Input::Settled}
                                aria-expanded={state.old_open.to_string()}>
                                <span>"Settled"</span><i:right/>
                            </button>
                            if state.old_open {
                                <div class="rows old">
                                    for s in old.iter().copied(), key = s.id.clone() {
                                        <div class="ro" exit={ExitTransition::class("bye")}>
                                            {|doc: &mut Document, at| row(doc, at, state, s)}
                                        </div>
                                    }
                                </div>
                            }
                        </div>
                    }
                </div>
            }
        </nav>
    );
    // Rows that come after the first drawing grow into place.
    if !doc.has_class(list, "live") {
        doc.after_for(list, 1.0, move |doc| doc.add_class(list, "live"));
    }
}

fn row(doc: &mut Document, at: NodeId, state: &State, s: &Session) -> NodeId {
    let on = state.panes().iter().any(|p| p.show.chat() == Some(&s.id));
    let can_settle = !matches!(s.status, Status::Working | Status::Asks | Status::Queued);
    let settle = if s.settled { "Bring back" } else { "Settle" };
    ui!(retain doc, at =>
        <div class="rw" on:pointerenter={Point::At(s.id.clone())} on:pointerleave={Point::Away}
            on:focusin={Point::At(s.id.clone())} on:focusout={Point::Away} on:pointerdown={Point::Press(s.id.clone())}>
            <button id={format!("row-{}", s.id)} class="r" data-drag={format!("s:{}", s.id)} class:on={on} class:ask={s.status == Status::Asks}
                class:can={can_settle} aria-current={on.then_some("page")}
                on:keydown={open_with(s.id.clone())} on:click={Input::Go(s.id.clone())}>
                <span class="n">{&s.title}</span>
                {|doc: &mut Document, at| mark(doc, at, state, s)}
            </button>
            if can_settle {
                <button class="se" title={settle} aria-label={format!("{settle} {}", s.title)}
                    on:click={Input::Settle { session: s.id.clone(), on: !s.settled }}>
                    <i:{if s.settled { Icon::Up } else { Icon::Check }}/>
                </button>
            }
        </div>
    )
}

/// Ctrl and Enter opens a session in a tab of its own, Shift and Enter beside what is open.
fn open_with(id: Id) -> impl Fn(&mut Document, &mut Event) + Clone + 'static {
    move |doc, ev| {
        let input = match ev.key {
            Some(Key::Enter) if ev.mods.primary => Input::OpenTab(id.clone()),
            Some(Key::Enter) if ev.mods.shift => Input::Drop { held: Held::Session(id.clone()), land: Land::In(1) },
            _ => return,
        };
        ev.prevent();
        doc.emit(ev.current, input);
    }
}

/// The one mark of a session: turning while it works, a warning when it asks.
pub fn mark(doc: &mut Document, at: NodeId, state: &State, s: &Session) -> NodeId {
    ui!(retain doc, at =>
        <span class="mark">
            match s.status {
                Status::Working => <Turning props={state.kind(&s.id)}/>,
                Status::Asks => <i class="mk ask" title="Asks you"><i:ask/></i>,
                Status::Queued => <span class="sm">"Waiting"</span>,
                Status::Failed => <span class="sm">"Failed"</span>,
                _ => <i class="gone"></i>,
            }
        </span>
    )
}

fn question(doc: &mut Document, root: NodeId, state: &State) {
    ui!(retain doc, root =>
        <div class="need" role="status">
            for ask in state.ask().into_iter(), key = ask.id.clone() {
                <div class="c" exit={ExitTransition::class("bye")}>
                    <button class="w" on:click={Input::Go(ask.session.clone())}>
                        {state.session(&ask.session).map(|s| &s.title)}
                    </button>
                    <p>{&ask.text}</p>
                    <div class="bt">
                        for (i, option) in ask.options.iter().enumerate(), key = i {
                            <button class="b" class:p={i == 0}
                                on:click={Input::Answer { ask: ask.id.clone(), text: option.clone() }}>{option}</button>
                        }
                        if ask.options.is_empty() {
                            <button class="b p" on:click={Input::Go(ask.session.clone())}>"Answer"</button>
                        }
                    </div>
                </div>
            }
        </div>
    );
}

fn card(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let state = &*shared.state.borrow();
    let id = shared.tip.session.borrow();
    let session = id.as_ref().and_then(|id| state.session(id));
    let row = id.as_ref().and_then(|id| doc.get_element_by_id(&format!("row-{id}")));
    let shown = shared.tip.shown.get() && session.is_some() && row.is_some();
    let Some(s) = session else { return };
    let mut card = NodeId::default();
    ui!(retain doc, root =>
        <div ref={&mut card} class="tipc" class:v={shown} role="tooltip">
            <p>{&s.now}</p>
            <div>
                for (name, value) in facts(state, s), key = name {
                    <div class="kv"><span>{name}</span><span>{value}</span></div>
                }
            </div>
        </div>
    );
    if let Some(row) = row.filter(|_| shown) {
        let top = doc.rect(row).raw().y - 6.0;
        let most = doc.viewport.h - doc.box_size(card).h - 10.0;
        doc.set_style(card, format!("top: {}px", top.min(most)));
    }
}

/// What is worth knowing about a session before opening it.
fn facts(state: &State, s: &Session) -> Vec<(&'static str, String)> {
    let mut facts = Vec::new();
    if s.settled {
        facts.extend(state.project(&s.project).map(|p| ("Project", p.name.clone())));
        return facts;
    }
    let working = s.status == Status::Working;
    if let Some((done, of)) = s.steps.filter(|_| working) {
        facts.push(("Plan", format!("{done} of {of}")));
    }
    if s.agents > 0 && working {
        facts.push(("Agents", s.agents.to_string()));
    }
    if let Some(c) = s.changes.and_then(|c| c.files).filter(|n| *n > 0 && !working) {
        facts.push(("Changed", files(c)));
    }
    if working || s.status == Status::Asks {
        facts.push(("Runs on", state.computer_name(s.computer.as_deref()).into()));
    } else {
        facts.push(("Finished", ago(state.now_ms - s.last_at_ms)));
    }
    facts
}

fn files(count: u32) -> String {
    if count == 1 { "1 file".into() } else { format!("{count} files") }
}
