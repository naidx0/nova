//! Picking up a tab, a session or a pane with the pointer, and the short hint beside a button you rest on.

use std::{cell::RefCell, rc::Rc};

use stencil_ui::{Document, Event, EventKind, Key, NodeId, ui};

use super::Shared;
use crate::state::{Area, Held, Input, Land};

/// Closer than this is a click.
const FAR: f32 = 6.0;
/// A button says what it does after this long.
const WAIT: f64 = 450.0;

struct Hand {
    held: Held,
    from: (f32, f32),
    moving: bool,
    land: Option<Land>,
}

#[derive(Default)]
struct Now {
    hand: Option<Hand>,
    /// The click that ends a drag is not a click.
    dropped: bool,
    /// The button whose hint is waited for or shown.
    over: Option<NodeId>,
}

pub fn listen(doc: &mut Document, root: NodeId, shared: &Rc<Shared>) {
    let now = Rc::new(RefCell::new(Now::default()));

    let to = Rc::clone(&now);
    doc.on_capture_event(root, EventKind::PointerDown, move |doc, ev| {
        hint(doc, root, None);
        let mut now = to.borrow_mut();
        now.dropped = false;
        now.hand = held(doc, ev.target).map(|held| Hand { held, from: (ev.x, ev.y), moving: false, land: None });
    });

    let (to, of) = (Rc::clone(&now), Rc::clone(shared));
    doc.on_event(root, EventKind::PointerMove, move |doc, ev| {
        let now = &mut *to.borrow_mut();
        if now.hand.is_some() {
            moved(doc, root, &of, now, ev);
        } else {
            rest(doc, root, &to, now, ev.target);
        }
    });

    let to_up = Rc::clone(&now);
    doc.on_event(root, EventKind::PointerUp, move |doc, _| {
        let hand = to_up.borrow_mut().hand.take();
        if let Some(Hand { held, moving: true, land, .. }) = hand {
            to_up.borrow_mut().dropped = true;
            // Not every drop ends in a click; the next one is meant.
            let to = Rc::clone(&to_up);
            doc.after_for(root, 1.0, move |_| to.borrow_mut().dropped = false);
            let_go(doc, root);
            if let Some(land) = land {
                doc.emit(root, Input::Drop { held, land });
            }
        }
    });

    let to = Rc::clone(&now);
    doc.on_capture_event(root, EventKind::Click, move |_, ev| {
        if std::mem::take(&mut to.borrow_mut().dropped) {
            ev.prevent();
            ev.stop();
        }
    });

    let to = Rc::clone(&now);
    doc.on_capture_event(root, EventKind::KeyDown, move |doc, ev| {
        if ev.key == Some(Key::Escape) && to.borrow_mut().hand.take().is_some_and(|h| h.moving) {
            let_go(doc, root);
            ev.stop();
        }
    });
    let to = Rc::clone(&now);
    doc.on_event(root, EventKind::PointerCancel, move |doc, _| {
        to.borrow_mut().hand = None;
        let_go(doc, root);
    });
}

/// What the pointer is on, if it can be picked up. Buttons inside it are not handles.
fn held(doc: &Document, target: NodeId) -> Option<Held> {
    if doc.closest(target, ".x, .se, .bar button").is_some() {
        return None;
    }
    let node = doc.closest(target, "[data-drag]")?;
    let name = doc.attr(node, "data-drag")?.text()?;
    let (kind, id) = name.split_once(':')?;
    match kind {
        "s" => Some(Held::Session(id.into())),
        "t" => id.parse().ok().map(Held::Tab),
        _ => id.parse().ok().map(Held::Pane),
    }
}

fn area(doc: &mut Document, node: NodeId) -> Area {
    let r = doc.rect(node).raw();
    Area { x: r.x, y: r.y, w: r.w, h: r.h }
}

/// Where a node rests: laid out, without the slide it may still be in.
fn at_rest(doc: &mut Document, node: NodeId) -> Area {
    let mut area = area(doc, node);
    let own = doc.node(node).layout;
    (area.x, area.y) = (own.x, own.y);
    let mut next = doc.parent(node);
    while let Some(parent) = next {
        let node = doc.node(parent);
        area.x += node.layout.x - node.scroll.x;
        area.y += node.layout.y - node.scroll.y;
        next = doc.parent(parent);
    }
    area
}

/// The nodes with a class, in reading order.
pub fn all(doc: &Document, under: NodeId, class: &str) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut next = vec![under];
    while let Some(node) = next.pop() {
        if doc.has_class(node, class) {
            found.push(node);
        } else {
            next.extend(doc.children(node).iter().rev());
        }
    }
    found
}

fn moved(doc: &mut Document, root: NodeId, shared: &Shared, now: &mut Now, ev: &Event) {
    let Some(hand) = &mut now.hand else { return };
    if !hand.moving {
        if (ev.x - hand.from.0).hypot(ev.y - hand.from.1) < FAR {
            return;
        }
        hand.moving = true;
        doc.set_pointer_capture(root);
        doc.add_class(root, "dragging");
    }
    let state = shared.state.borrow();
    if ev.y < 40.0 {
        let tabs: Vec<Area> = all(doc, root, "tab").into_iter().map(|n| at_rest(doc, n)).collect();
        if let Some((tab, to)) = state.passes(&hand.held, ev.x, &tabs) {
            doc.emit(root, Input::Swap { tab, to });
        }
    }
    let strip = all(doc, root, "tabs").first().map(|n| area(doc, *n)).unwrap_or_default();
    let strip = Area { x: strip.x - 10.0, y: 0.0, w: doc.viewport.w - strip.x, h: 42.0 };
    let panes: Vec<Area> = all(doc, root, "pane").into_iter().map(|n| at_rest(doc, n)).collect();
    let place = state.landing(&hand.held, (ev.x, ev.y), strip, &panes);
    hand.land = place.map(|p| p.0);
    let name = match &hand.held {
        Held::Session(id) => state.session(id).map(|s| s.title.clone()),
        Held::Tab(key) => state.desk().tabs.iter().find(|t| t[0].key == *key).map(|t| state.name(&t[0].show)),
        Held::Pane(key) => state.pane(*key).map(|p| state.name(&p.show)),
    };
    let shown = place.and_then(|p| p.1);
    let mut nodes = [NodeId::default(); 2];
    let [zone, ghost] = &mut nodes;
    ui!(retain doc, root =>
        <div class="hands" aria-hidden="true">
            <div ref={zone} class="zone" class:gone={shown.is_none()}>{shown.map(|s| s.1)}</div>
            <div ref={ghost} class="ghost">{name}</div>
        </div>
    );
    if let Some((a, _)) = shown {
        doc.set_style(nodes[0], format!("left:{}px;top:{}px;width:{}px;height:{}px", a.x, a.y, a.w, a.h));
    }
    doc.set_style(nodes[1], format!("transform:translate({}px,{}px)", ev.x + 10.0, ev.y + 8.0));
}

fn let_go(doc: &mut Document, root: NodeId) {
    doc.toggle_class(root, "dragging", false);
    for node in all(doc, root, "hands") {
        for child in doc.children(node).to_vec() {
            doc.set_style(child, "display:none");
        }
    }
}

/// Resting on a button shows its name, or its key.
fn rest(doc: &mut Document, root: NodeId, all: &Rc<RefCell<Now>>, now: &mut Now, target: NodeId) {
    let over = doc.closest(target, "[title]");
    if now.over == over {
        return;
    }
    now.over = over;
    hint(doc, root, None);
    let all = Rc::clone(all);
    doc.debounce(root, WAIT, move |doc| {
        if let Some(node) =
            over.filter(|n| doc.contains(*n) && all.borrow().over == Some(*n) && all.borrow().hand.is_none())
        {
            hint(doc, root, Some(node));
        }
    });
}

fn hint(doc: &mut Document, root: NodeId, of: Option<NodeId>) {
    let words = of.and_then(|n| doc.attr(n, "title")?.text().map(|t| t.into_owned()));
    let mut node = NodeId::default();
    ui!(retain doc, root => <div ref={&mut node} class="hint" class:gone={words.is_none()} role="tooltip">{words}</div>);
    let Some(of) = of else { return };
    let at = area(doc, of);
    doc.rect(node);
    let (w, h) = (doc.node(node).layout.width, doc.node(node).layout.height);
    let left = (at.x + at.w / 2.0 - w / 2.0).min(doc.viewport.w - w - 6.0).max(6.0);
    let top = if at.y > doc.viewport.h / 2.0 { at.y - h - 6.0 } else { at.y + at.h + 6.0 };
    doc.set_style(node, format!("left:{left}px;top:{top}px"));
}
