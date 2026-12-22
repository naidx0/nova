//! The cards of the open tab: the main one, up to two beside it, and the gaps you drag.

use std::rc::Rc;

use nova_model::{Id, Link, Tool};
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, ui};

use super::{
    Shared, chat, composer, deck,
    icons::{Icon, STAR},
    shell,
};
use crate::state::{Input, Pane, Show, State, Talk, tool_name};

pub fn draw(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let state = &*shared.state.borrow();
    let panes = state.panes();
    let (x, y) = state.split;
    let share = |s: f32| format!("{:.3}fr", s / (1.0 - s));
    // What a pane shows, as one word: another one is drawn afresh and moves in.
    let shown: Vec<(u64, String)> = panes.iter().map(|p| (p.key, format!("{:?}", p.show))).collect();
    let mut nodes = vec![(NodeId::default(), NodeId::default()); panes.len()];
    let had = doc.focused();
    ui!(retain doc, root =>
        <main class="panes">
            <div class="grid" class:two={panes.len() > 1} class:tri={panes.len() > 2} style:--w={share(x).as_str()}
                style:--h={share(y).as_str()} style:--x={x} style:--y={y}>
                for ((pane, (node, inside)), now) in panes.iter().zip(&mut nodes).zip(&shown), key = pane.key {
                    <section ref={node} class="pane" class:tool={!matches!(pane.show, Show::Session(_) | Show::New { .. } | Show::Starting { .. })}
                        aria-label={state.name(&pane.show)}>
                        {|doc: &mut Document, at| bar(doc, at, state, pane, pane.key == panes[0].key)}
                        for what in [&now.1], key = what.clone() {
                            <div ref={&mut *inside} class="fx">
                                {|doc: &mut Document, at| inside_of(doc, at, state, shared, pane)}
                            </div>
                        }
                    </section>
                }
                if panes.len() > 1 { {|doc: &mut Document, at| grab(doc, at, true, x)} }
                if panes.len() > 2 { {|doc: &mut Document, at| grab(doc, at, false, y)} }
            </div>
        </main>
    );
    let lost = had.is_some_and(|n| !doc.contains(n)) && state.float.is_none();
    if lost {
        focus(doc, shared, &panes[0]);
    }
    let before = shared.drawn.replace(shown.clone());
    let same_tab = before.first().map(|p| p.0) == shown.first().map(|p| p.0);
    for (i, (now, (pane, inside))) in shown.iter().zip(nodes).enumerate() {
        if state.went == 0 && before.is_empty() || before.contains(now) {
            continue;
        }
        let replaced = before.iter().any(|b| b.0 == now.0);
        if i > 0 && same_tab && !replaced {
            doc.add_class(pane, "in");
        } else if i == 0 || replaced {
            doc.add_class(inside, if state.went < 0 { "pv" } else { "nx" });
        }
        if i == 0 || same_tab {
            focus(doc, shared, &panes[i]);
        }
    }
}

/// Gives a pane the keyboard, when it has something to type in.
fn focus(doc: &mut Document, shared: &Shared, pane: &Pane) {
    if let Some(field) = doc.get_element_by_id(&composer::field_id(pane.key)) {
        doc.focus(field);
    } else if let Some(id) = pane.show.shell() {
        shared.shells.focus(doc, id);
    }
}

fn bar(doc: &mut Document, parent: NodeId, state: &State, pane: &Pane, main: bool) -> NodeId {
    let changes = |id: &Id| state.changes(id).and_then(chat::changed);
    if main && matches!(pane.show, Show::New { .. } | Show::Starting { .. }) {
        return ui!(retain doc, parent => <div class="gone"></div>);
    }
    if main && let Show::Session(id) = &pane.show {
        let project = state.project_of(id);
        return ui!(retain doc, parent =>
            <header class="bar m" data-drag={format!("p:{}", pane.key)}>
                <span>{project.map(|p| &p.name)}</span><span class="sm">{project.and_then(|p| p.branch.as_deref())}</span>
                <div class="gap"></div><span class="sm">{changes(id)}</span>
            </header>
        );
    }
    let note = match &pane.show {
        Show::Session(id) => state.project_of(id).map(|p| p.name.clone()),
        Show::Tool { tool: Tool::Changes, session: Some(id) } => changes(id),
        Show::Tool { tool: Tool::Files, session: Some(id) } => {
            state.changes(id).and_then(|c| c.files).map(|n| format!("{n} changed"))
        }
        Show::Shell { session, .. } => state.project_of(session).map(|p| p.name.clone()),
        _ => None,
    };
    ui!(retain doc, parent =>
        <header class="bar" data-drag={format!("p:{}", pane.key)}>
            <span>{state.name(&pane.show)}</span><span class="sm">{note}</span><div class="gap"></div>
            if pane.show.shell().is_some() {
                <button class="ic" title="Another terminal" aria-label="Another terminal"
                    on:click={Input::Side(Tool::Terminal)}><i:plus/></button>
            }
            if !main {
                <button class="ic" title="Make it a tab" aria-label="Make it a tab"
                    on:click={Input::ToTab(pane.key)}><i:tab/></button>
                <button class="ic" title="Close" aria-label="Close"
                    on:click={Input::Close(pane.key)}><i:x/></button>
            }
        </header>
    )
}

fn inside_of(doc: &mut Document, parent: NodeId, state: &State, shared: &Rc<Shared>, pane: &Pane) -> NodeId {
    match &pane.show {
        Show::New { .. } => ui!(retain doc, parent =>
            <div class="fill">
                {|doc: &mut Document, at| page(doc, at, state, pane.key)}
                {|doc: &mut Document, at| composer::draw(doc, at, shared, state, pane)}
            </div>
        ),
        Show::Starting { text } => chat::starting(doc, parent, text),
        Show::Session(id) => ui!(retain doc, parent =>
            <div class="fill">
                {|doc: &mut Document, at| chat::draw(doc, at, shared, id)}
                {|doc: &mut Document, at| composer::draw(doc, at, shared, state, pane)}
            </div>
        ),
        Show::Agent { id, .. } => ui!(retain doc, parent =>
            <div class="fill">{|doc: &mut Document, at| chat::draw(doc, at, shared, id)}</div>
        ),
        Show::Shell { id, .. } => shell::draw(doc, parent, shared, state, id),
        Show::Tool { tool, session } => {
            let empty = Talk::default();
            let talk = session.as_ref().and_then(|id| state.talk(id)).unwrap_or(&empty);
            match (tool, session) {
                (Tool::Browser, _) => note(doc, parent, "Not built yet."),
                (_, None) | (Tool::Terminal, _) => note(doc, parent, "Open a session first."),
                (Tool::Changes, Some(_)) => changes(doc, parent, talk),
                (Tool::Files, Some(id)) => folders(doc, parent, state, talk, id),
                (Tool::Plan, Some(_)) if talk.plan.is_empty() => note(doc, parent, "No plan yet."),
                (Tool::Plan, Some(id)) => ui!(retain doc, parent =>
                    <div class="body sc" tabindex="0">
                        {|doc: &mut Document, at| deck::steps(doc, at, &talk.plan, state.is_working(id).then(|| state.kind(id)))}
                    </div>
                ),
            }
        }
    }
}

fn note(doc: &mut Document, parent: NodeId, words: &str) -> NodeId {
    ui!(retain doc, parent => <div class="body"><p class="none">{words}</p></div>)
}

/// Every changed file, one line after the other.
fn changes(doc: &mut Document, parent: NodeId, talk: &Talk) -> NodeId {
    let Some(diffs) = &talk.diffs else { return note(doc, parent, "Reading the changes.") };
    if diffs.is_empty() {
        return note(doc, parent, "Nothing has changed.");
    }
    let diffs = Rc::new(diffs.clone());
    let rows: Rc<[(usize, Option<usize>)]> = diffs
        .iter()
        .enumerate()
        .flat_map(|(f, d)| std::iter::once((f, None)).chain((0..d.lines.len()).map(move |l| (f, Some(l)))))
        .collect();
    let stamps: Vec<(u64, u64)> = rows
        .iter()
        .map(|&(f, l)| {
            let file = &diffs[f];
            let line = l.map(|l| (&file.lines[l].text, file.lines[l].number, file.lines[l].side as u8));
            let key = (f as u64) << 33 | l.map_or(0, |l| (l as u64) << 1 | 1);
            (key, stencil_hash::hash((&file.path, file.added, file.removed, line)))
        })
        .collect();
    let heads = Rc::clone(&rows);
    ui!(retain doc, parent =>
        <div class="body sc" tabindex="0">
            <VirtualList class="diffs" rows={stamps} selection={ItemSelection::Mount}
                estimate={move |index: usize, _: &u64| if heads[index].1.is_some() { 20.0 } else { 34.0 }}>
                |index, _key| match rows[index] {
                    (f, None) => <div class="f" class:nx={f > 0}><span>{&diffs[f].path}</span>
                        <span>{chat::counts(diffs[f].added, diffs[f].removed)}</span></div>,
                    (f, Some(l)) => <div>{|doc: &mut Document, at| chat::line(doc, at, &diffs[f].lines[l])}</div>,
                }
            </VirtualList>
        </div>
    )
}

/// One row of the folders.
struct Entry {
    path: String,
    name: String,
    deep: usize,
    folder: bool,
    open: bool,
}

fn folders(doc: &mut Document, parent: NodeId, state: &State, talk: &Talk, session: &Id) -> NodeId {
    fn walk(state: &State, talk: &Talk, session: &Id, folder: &str, deep: usize, into: &mut Vec<Entry>) {
        for (name, is_folder) in talk.folders.get(folder).into_iter().flatten() {
            let path = if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") };
            let open = *is_folder && state.open_folders.contains(&(session.clone(), path.clone()));
            into.push(Entry { path: path.clone(), name: name.clone(), deep, folder: *is_folder, open });
            if open {
                walk(state, talk, session, &path, deep + 1, into);
            }
        }
    }
    let mut entries = Vec::new();
    walk(state, talk, session, "", 0, &mut entries);
    if entries.is_empty() {
        let words = if talk.folders.contains_key("") { "This folder is empty." } else { "Reading the folder." };
        return note(doc, parent, words);
    }
    let changed = |path: &str| talk.diffs.iter().flatten().any(|d| d.path == path);
    let entries: Rc<[(Entry, bool)]> =
        entries.into_iter().map(|e| (changed(&e.path), e)).map(|(c, e)| (e, c)).collect();
    let session = session.clone();
    ui!(retain doc, parent =>
        <div class="body sc" tabindex="0">
            <VirtualList class="fs" selection={ItemSelection::Mount} estimate={|_, _| 28.0}
                rows={entries.iter().map(|(e, c)| (stencil_hash::hash((&e.path, e.folder)), u64::from(e.open) << 1 | u64::from(*c)))}>
                |index, _key| match entries[index].0.folder {
                    true => <button class="r" class:op={entries[index].0.open} style:padding-left={indent(entries[index].0.deep)}
                        aria-expanded={entries[index].0.open.to_string()}
                        on:click={Input::Folder { session: session.clone(), folder: entries[index].0.path.clone() }}>
                        <i:right/><span class="n">{&entries[index].0.name}</span></button>,
                    false => <button class="r file" style:padding-left={indent(entries[index].0.deep)}
                        on:click={Input::Side(Tool::Changes)}>
                        <span class="n">{&entries[index].0.name}</span>
                        <span class="sm">{entries[index].1.then_some("Changed")}</span></button>,
                }
            </VirtualList>
        </div>
    )
}

fn indent(deep: usize) -> f32 {
    9.0 + 16.0 * deep as f32
}

/// The gap between two panes. It is dragged, or moved with the arrow keys.
fn grab(doc: &mut Document, parent: NodeId, across: bool, at: f32) -> NodeId {
    let split = move |to: f32| {
        if across { Input::Split { x: Some(to), y: None } } else { Input::Split { x: None, y: Some(to) } }
    };
    ui!(retain doc, parent =>
        <div class={if across { "grab x" } else { "grab y" }} role="separator" tabindex="0" aria-label="Resize"
            aria-orientation={if across { "vertical" } else { "horizontal" }} aria-valuenow={format!("{:.0}", at * 100.0)}
            on:pointerdown={|doc: &mut Document, ev: &mut Event| {
                doc.set_pointer_capture(ev.current);
                doc.add_class(ev.current, "drag");
                ev.prevent();
            }}
            on:pointermove={move |doc: &mut Document, ev: &mut Event| {
                if doc.has_class(ev.current, "drag")
                    && let Some(grid) = doc.parent(ev.current)
                {
                    let all = doc.rect(grid).raw();
                    let to = if across { (ev.x - all.x) / all.w } else { (ev.y - all.y) / all.h };
                    doc.emit(ev.current, split(to));
                }
            }}
            on:pointerup={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "drag", false)}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                let by = match ev.key {
                    Some(Key::Left) if across => -0.02,
                    Some(Key::Right) if across => 0.02,
                    Some(Key::Up) if !across => -0.02,
                    Some(Key::Down) if !across => 0.02,
                    _ => return,
                };
                ev.prevent();
                doc.emit(ev.current, split(at + by));
            }}></div>
    )
}

/// The page a pane opens on.
fn page(doc: &mut Document, parent: NodeId, state: &State, pane: u64) -> NodeId {
    let tools = [
        (Tool::Browser, Icon::Browser),
        (Tool::Terminal, Icon::Terminal),
        (Tool::Files, Icon::Files),
        (Tool::Changes, Icon::Changes),
        (Tool::Plan, Icon::Plan),
    ];
    let word = match &state.link {
        None => Some("Nothing is connected yet.".to_owned()),
        Some(Link::Starting) => Some("Starting".to_owned()),
        Some(Link::Ready) => state.here().next().is_none().then(|| "No projects yet.".to_owned()),
        // Said at the bottom of the window, whatever is open.
        Some(Link::Lost { .. }) => None,
    };
    ui!(retain doc, parent =>
        <div class="body sc"><div class="nw">
            <svg class="lg" viewBox="0 0 100 100" aria-hidden="true"><path d={STAR}/></svg>
            <div class="tl">
                for (tool, icon) in tools, key = icon as usize {
                    <button on:click={Input::Here { pane, show: Show::Tool { tool, session: None } }}>
                        <i:{icon}/>{tool_name(tool)}
                    </button>
                }
            </div>
            <div class="rc">
                if let Some(word) = &word { <p class="none" role="status">{word}</p> }
                for s in state.recent(), key = s.id.clone() {
                    <button class="r" on:click={Input::Here { pane, show: Show::Session(s.id.clone()) }}>
                        <span class="n">{&s.title}</span><span class="sm">{state.project_of(&s.id).map(|p| &p.name)}</span>
                    </button>
                }
            </div>
        </div></div>
    )
}
