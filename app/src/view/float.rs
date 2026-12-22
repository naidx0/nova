//! What floats over the window: menus, the model list with its chart, the search, the switcher, and a short word when
//! something did not work. Also every key that works anywhere.

use std::rc::Rc;

use stencil_ui::{Document, Event, EventKind, Key, NodeId, ui};

use super::{Shared, all, icons::Icon};
use crate::{
    rows::tokens,
    state::{Float, Held, Input, Land, Menu, State},
};

pub fn draw(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let state = &*shared.state.borrow();
    let before = doc.focused();
    let was_open = doc.get_element_by_id("float").is_some();
    let mut field = None;
    let mut pop = None;
    ui!(retain doc, root =>
        <div class="over">
            if let Some(why) = &state.failed {
                <div class="oops" role="alert"><span>{why}</span>
                    <button class="ic" title="Close" aria-label="Close" on:click={Input::Dismiss}><i:x/></button></div>
            } else if let Some(why) = state.lost() {
                <div class="oops lost" role="status"><span>{why}</span></div>
            }
            match &state.float {
                Some(Float::Menu { menu, at, pane }) => <div>
                    <div class="veil" on:click={Input::Escape}></div>
                    <div ref={&mut pop} id="float" class="pop" class:mp={*menu == Menu::Model} role="menu" tabindex="-1"
                        aria-activedescendant={format!("choice-{at}")}>
                        if *menu == Menu::Memory {
                            {|doc: &mut Document, to| memory(doc, to, state, *pane)}
                        } else {
                            {|doc: &mut Document, to| menu_rows(doc, to, state, *at)}
                        }
                        if *menu == Menu::Model { {|doc: &mut Document, to| chart(doc, to, state)} }
                    </div>
                </div>,
                Some(Float::Find { at, .. }) => <div>
                    <div class="veil" on:click={Input::Escape}></div>
                    <div id="float" class="pop srch" role="dialog" aria-label="Search">
                        <input ref={&mut field} placeholder="Search" aria-label="Search" role="combobox"
                            aria-expanded="true" aria-activedescendant={format!("hit-{at}")}
                            on:input={|doc: &mut Document, ev: &mut Event| {
                                let text = doc.input_value(ev.current).to_owned();
                                doc.emit(ev.current, Input::Query(text));
                            }}/>
                        <div role="listbox">
                            for (i, hit) in state.hits().into_iter().enumerate(), key = i {
                                <button id={format!("hit-{i}")} class="r" class:hi={i == *at} role="option" tabindex="-1"
                                    aria-selected={(i == *at).to_string()} on:click={hit.input}>
                                    <span class="n">{hit.label}</span><span class="sm">{hit.note}</span>
                                </button>
                            }
                        </div>
                        if state.hits().is_empty() { <p>"Nothing by that name."</p> }
                    </div>
                </div>,
                Some(Float::Switch(at)) => <div id="float" class="pop swi" role="listbox" aria-label="Tabs">
                    for (i, tab) in state.desk().tabs.iter().enumerate(), key = i {
                        <button class="r" class:hi={i == *at} role="option" aria-selected={(i == *at).to_string()}
                            on:click={Input::Tab(i)}><span class="n">{state.name(&tab[0].show)}</span></button>
                    }
                </div>,
                None => <div class="gone"></div>,
            }
        </div>
    );
    if let (Some(pop), Some(Float::Menu { menu, pane, .. })) = (pop, &state.float) {
        place(doc, pop, &format!("menu-{menu:?}-{pane}"));
    }
    let open = matches!(state.float, Some(Float::Menu { .. } | Float::Find { .. }));
    if open && !was_open {
        shared.before.set(before);
        if let Some(node) = field.or(pop) {
            doc.focus(node);
        }
    } else if state.float.is_none()
        && was_open
        && let Some(node) = shared.before.take().filter(|n| doc.contains(*n))
        && doc.focused().is_none_or(|n| !doc.contains(n) || doc.closest(n, "#float").is_some())
    {
        doc.focus(node);
    }
}

fn menu_rows(doc: &mut Document, to: NodeId, state: &State, at: usize) -> NodeId {
    ui!(retain doc, to =>
        <div class="menu">
            for (i, choice) in state.choices().into_iter().enumerate(), key = i {
                <button id={format!("choice-{i}")} class="r" class:hi={i == at} role="menuitemradio" tabindex="-1"
                    aria-checked={choice.on.to_string()} on:click={choice.input}>
                    <span class="n">{choice.label}</span>
                    if choice.on { <i:check/> }
                </button>
            }
        </div>
    )
}

/// Where each model sits: dearer to the right, smarter to the top.
fn chart(doc: &mut Document, to: NodeId, state: &State) -> NodeId {
    let session = state.menu_session();
    let picked = state.pick_for(session.as_deref());
    ui!(retain doc, to =>
        <div class="rt" aria-hidden="true">
            <span>"Smarter"</span>
            <div class="plot">
                for m in state.models_for(session.as_deref()), key = (m.provider.clone(), m.id.clone()) {
                    <i class:on={picked.is_some_and(|p| p.provider == m.provider && p.model == m.id)}
                        class:gone={m.cost.is_none() || m.smart.is_none()}
                        style:left={format!("{:.1}%", 8.0 + 84.0 * m.cost.unwrap_or(0.0)).as_str()}
                        style:top={format!("{:.1}%", 92.0 - 84.0 * m.smart.unwrap_or(0.0)).as_str()}></i>
                }
            </div>
            <span class="end">"Costs more"</span>
        </div>
    )
}

/// What fills the model's memory, largest first.
fn memory(doc: &mut Document, to: NodeId, state: &State, pane: u64) -> NodeId {
    const GREYS: [&str; 4] = ["#e6e6e6", "#a0a0a0", "#6e6e6e", "#474747"];
    let session = state.menu_session();
    let full = session.and_then(|id| state.talk(&id)?.memory.clone()).unwrap_or_default();
    ui!(retain doc, to =>
        <div class="mem">
            if full.parts.is_empty() {
                <div>
                    <div class="mr">"In use"<span class="sm">{tokens(full.used)}</span></div>
                    <div class="mr">"Room for"<span class="sm">{tokens(full.limit)}</span></div>
                </div>
            } else {
                <div>
                    <div class="sg">
                        for (i, part) in full.parts.iter().enumerate(), key = i {
                            <i style:flex-grow={part.1 as f32} style:background-color={GREYS[i.min(3)]}></i>
                        }
                    </div>
                    for (i, (name, count)) in full.parts.iter().enumerate(), key = i {
                        <div class="mr"><i style:background-color={GREYS[i.min(3)]}></i>{name}<span class="sm">{tokens(*count)}</span></div>
                    }
                </div>
            }
            <button class="b" on:click={Input::Tidy(pane)}>"Free up room"</button>
        </div>
    )
}

/// Beside the button that opened it, on the side with more room. From a chat box it stands above the row there too, and
/// above the memory number on the box's edge, so that nothing is half covered.
fn place(doc: &mut Document, pop: NodeId, button: &str) {
    let Some(button) = doc.get_element_by_id(button) else { return };
    let at = doc.rect(button).raw();
    let mut top = at.y;
    if let Some(chat_box) = doc.closest(button, ".comp") {
        for class in ["dk", "n1"] {
            for node in all(doc, chat_box, class) {
                top = top.min(doc.rect(node).raw().y);
            }
        }
    }
    let (width, window) = (doc.box_size(pop).w, doc.viewport);
    let left = if at.x + at.w > window.w * 0.62 { at.x + at.w - width } else { at.x };
    let left = left.min(window.w - width - 8.0).max(8.0);
    doc.set_style(
        pop,
        if at.y > window.h / 2.0 {
            format!("left: {left}px; bottom: {}px", window.h - top + 8.0)
        } else {
            format!("left: {left}px; top: {}px", at.y + at.h + 6.0)
        },
    );
}

/// Keys that work wherever the keyboard is.
pub fn listen(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let of = Rc::clone(shared);
    let window = doc.root();
    doc.on_capture_event(window, EventKind::KeyDown, move |doc, ev| {
        let Some(input) = pressed(&of.state.borrow(), ev) else { return };
        ev.prevent();
        ev.stop();
        if matches!(input, Input::Find(_)) {
            // At once, so that no letter typed right after it lands in the chat box.
            of.state.borrow_mut().on(input);
            draw(doc, root, &of);
        } else {
            doc.emit(root, input);
        }
    });
    let of = Rc::clone(shared);
    doc.on_event(window, EventKind::KeyUp, move |doc, ev| {
        if !ev.mods.primary && matches!(of.state.borrow().float, Some(Float::Switch(_))) {
            doc.emit(root, Input::Release);
        }
    });
}

fn pressed(state: &State, ev: &Event) -> Option<Input> {
    let key = ev.key?.lowercase();
    if ev.mods.primary && !ev.mods.alt {
        let cur = state.desk().cur;
        let tab = state.panes()[0].key;
        return match key {
            Key::Tab => Some(Input::Switch(if ev.mods.shift { -1 } else { 1 })),
            Key::Char('k') => Some(Input::Find(None)),
            Key::Char('t') => Some(Input::NewTab(None)),
            Key::Char('w') => Some(Input::Shut(state.desk().cur)),
            Key::Char('\\') => Some(Input::Beside),
            Key::Char('b') => Some(Input::Slim),
            // What a hand does with a tab or a pane.
            Key::PageUp if ev.mods.shift && cur > 0 => Some(Input::Swap { tab, to: cur - 1 }),
            Key::PageDown if ev.mods.shift => Some(Input::Swap { tab, to: cur + 1 }),
            Key::Right | Key::Left if ev.mods.shift && state.panes().len() > 1 => {
                Some(Input::Drop { held: Held::Pane(state.panes()[0].key), land: Land::Swap(1) })
            }
            _ => None,
        };
    }
    let list = matches!(state.float, Some(Float::Menu { .. } | Float::Find { .. }));
    match key {
        Key::Escape => Some(Input::Escape),
        Key::Down | Key::Tab if list && !ev.mods.shift => Some(Input::Move(1)),
        Key::Up | Key::Tab if list => Some(Input::Move(-1)),
        Key::Enter if list => Some(Input::Take),
        Key::Space if matches!(state.float, Some(Float::Menu { .. })) => Some(Input::Take),
        _ => None,
    }
}
