//! The chat box: one line in an outline whose top edge is the model's memory.

use std::rc::Rc;

use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{Shared, deck, icons::Icon};
use crate::{
    rows::tokens,
    state::{Input, Menu, Pane, State},
};

/// Holding Stop this long stops every agent too.
const HOLD: f64 = 650.0;
/// One effort bar and the gap after it, and the room before the first.
const BAR: f32 = 5.5;
const BEFORE: f32 = 6.0;

pub fn field_id(pane: u64) -> String {
    format!("say-{pane}")
}

pub fn draw(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, state: &State, pane: &Pane) -> NodeId {
    let session = pane.show.chat();
    let draft = state.draft(&pane.show);
    let stop = state.stops(&pane.show);
    let key = pane.key;
    let hint = match session {
        None => "Start something new",
        Some(id) if state.asks.iter().any(|a| a.session == *id) => "Or tell it what you want",
        Some(_) => "What next?",
    };
    let memory = session.and_then(|id| state.talk(id)?.memory.as_ref());
    let (efforts, effort) = state.efforts(session.map(String::as_str));
    let model = match efforts.get(effort).filter(|_| state.naming == Some(key)) {
        Some(name) => effort_name(name),
        None => state.model_name(session.map(String::as_str)).into(),
    };
    let last = efforts.len().saturating_sub(1);
    let act = if stop { "Stop. Hold to stop every agent" } else { "Send" };
    let mut field = NodeId::default();
    let node = ui!(retain doc, parent =>
        <div class="comp">
            if let Some(id) = session {
                {|doc: &mut Document, at| deck::draw(doc, at, shared, state, key, id)}
            } else {
                {|doc: &mut Document, at| deck::runs(doc, at, state, key)}
            }
            <div class="say">
                if let Some(m) = memory {
                    <div class="edge" style:--m={m.used.clamp(0.0, 1.0)}>
                        <i></i>
                        <button id={format!("menu-Memory-{key}")} class="n1" title="Memory used" aria-haspopup="dialog"
                            on:click={Input::Menu { menu: Menu::Memory, pane: key }}>{format!("{:.0}%", m.used * 100.0)}</button>
                        <small class="n2">{m.limit.map(tokens)}</small>
                    </div>
                }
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
                    on:click={Input::Menu { menu: Menu::Model, pane: key }}>{model}</button>
                if efforts.len() > 1 {
                    <div class="efw hm" title="Effort. Drag or scroll to change" role="slider" tabindex="0"
                        aria-label="Effort" aria-valuetext={efforts[effort].clone()}
                        aria-valuenow={effort.to_string()} aria-valuemax={last.to_string()}
                        on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                            doc.set_pointer_capture(ev.current);
                            doc.add_class(ev.current, "drag");
                            pull(doc, ev, key, last);
                        }}
                        on:pointermove={move |doc: &mut Document, ev: &mut Event| {
                            if doc.has_class(ev.current, "drag") {
                                pull(doc, ev, key, last);
                            }
                        }}
                        on:pointerup={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "drag", false)}
                        on:wheel={move |doc: &mut Document, ev: &mut Event| {
                            ev.prevent();
                            let to = if ev.delta.y < 0.0 { (effort + 1).min(last) } else { effort.saturating_sub(1) };
                            doc.emit(ev.current, Input::Effort { pane: key, to });
                        }}
                        on:keydown={move |doc: &mut Document, ev: &mut Event| {
                            let to = match ev.key {
                                Some(Key::Right | Key::Up) => (effort + 1).min(last),
                                Some(Key::Left | Key::Down) => effort.saturating_sub(1),
                                _ => return,
                            };
                            ev.prevent();
                            doc.emit(ev.current, Input::Effort { pane: key, to });
                        }}>
                        <div class="ef">
                            for i in 0..efforts.len(), key = i {
                                <i class:f={i <= effort} style:height={4.0 + 9.0 * i as f32 / last as f32}></i>
                            }
                        </div>
                    </div>
                }
                <button class="go" class:y={stop || !draft.trim().is_empty()} class:stop={stop} title={act} aria-label={act}
                    on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                        let button = ev.current;
                        if !stop {
                            return;
                        }
                        doc.add_class(button, "held");
                        doc.debounce(button, HOLD, move |doc| {
                            if doc.has_class(button, "held") {
                                doc.toggle_class(button, "held", false);
                                doc.emit(button, Input::StopAll(key));
                            }
                        });
                    }}
                    on:pointerup={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "held", false)}
                    on:pointerleave={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "held", false)}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        if stop && ev.key == Some(Key::Enter) && ev.mods.shift {
                            ev.prevent();
                            doc.emit(ev.current, Input::StopAll(key));
                        }
                    }}
                    on:click={Input::Send(key)}>
                    <svg class="hold" viewBox="0 0 32 32" aria-hidden="true"><circle cx="16" cy="16" r="15"/></svg>
                    <i:{if stop { Icon::Stop } else { Icon::Up }}/>
                </button>
            </div>
        </div>
    );
    doc.sync_input_value(field, key, draft);
    node
}

/// Sets the effort to the bar under the pointer.
fn pull(doc: &mut Document, ev: &Event, pane: u64, last: usize) {
    let left = doc.rect(ev.current).raw().x + BEFORE;
    let to = ((ev.x - left) / BAR).floor().clamp(0.0, last as f32) as usize;
    doc.emit(ev.current, Input::Effort { pane, to });
}

fn effort_name(effort: &str) -> String {
    let mut letters = effort.chars();
    let first = letters.next().map(char::to_uppercase);
    format!("{}{} effort", first.into_iter().flatten().collect::<String>(), letters.as_str())
}
