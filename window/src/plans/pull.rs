//! A step in the hand: its words go with the pointer, a line says where it would land, and there it is as soon as one lets
//! go. Escape leaves it where it was.

use nova_model::{
    StepId, ThingId,
    plans::{DoPlan, Set},
};
use stencil_kit::drag::{Arm, AutoScroll, Axis, edge_speed, scroll_axis};
use stencil_math::Vec2;
use stencil_ui::{Document, Event, Key, NodeId};

use super::{Plans, place, stands_past};
use crate::nova::Nova;
use crate::press::{drawn_in, hand, soon, taken};

/// So far the pointer goes before a press is no press any more.
const FAR: f32 = 6.0;
/// So near the ends of the page it scrolls, and so far in each picture.
const END: (f32, f32) = (36.0, 10.0);

#[derive(Clone, Copy, PartialEq)]
pub struct Held {
    pub thing: ThingId,
    pub step: StepId,
    /// Behind this one, or on top. Nothing: it stays.
    pub lands: Option<Option<StepId>>,
    /// It stood with what is done when one took it.
    pub past: bool,
}

/// Kept at the page while the button is down.
struct Grip {
    thing: ThingId,
    step: StepId,
    arm: Arm,
    at: (f32, f32),
    /// How large everything is drawn, of 1. What is measured is that large already.
    part: f32,
    scroll: AutoScroll,
}

/// The step in whose row this lies.
fn step_at(doc: &Document, node: NodeId) -> Option<(NodeId, StepId)> {
    let row = doc.closest(node, ".pl-step")?;
    Some((row, doc.attr(row, "data-step")?.text()?.parse().ok()?))
}

pub fn down(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    if doc.closest(ev.target, "textarea, button, .wished").is_some() {
        return;
    }
    if let Some((_, step)) = step_at(doc, ev.target) {
        let arm = Arm::new(Vec2::new(ev.x, ev.y), FAR, Axis::Vertical);
        doc.set_state(
            ev.current,
            Some(Grip { thing, step, arm, at: (ev.x, ev.y), part: 1.0, scroll: AutoScroll::default() }),
        );
    }
}

pub fn goes(doc: &mut Document, ev: &mut Event) {
    let page = ev.current;
    let Some(grip) = doc.state_mut::<Option<Grip>>(page).and_then(Option::as_mut) else { return };
    let was = grip.arm.active();
    if !grip.arm.advance(Vec2::new(ev.x, ev.y)) {
        return;
    }
    grip.at = (ev.x, ev.y);
    if !was {
        let (thing, step) = (grip.thing, grip.step);
        hand(doc, move |n| {
            let past = stands_past(n, thing, step);
            n.my::<Plans>().held = Some(Held { thing, step, lands: None, past });
        });
    }
    over(doc, page);
}

/// The pointer is somewhere else, or the page went on under it.
fn over(doc: &mut Document, page: NodeId) {
    let Some(grip) = doc.state::<Option<Grip>>(page).and_then(Option::as_ref) else { return };
    let (thing, step, (x, y)) = (grip.thing, grip.step, grip.at);
    let hit = doc.hit_test(x, y).and_then(|it| step_at(doc, it));
    let onto = hit.map(|(row, id)| {
        let r = doc.rect(row).raw();
        (id, y < r.y + r.h / 2.0)
    });
    soon(doc, move |n| {
        let lands = onto.and_then(|(id, upper)| {
            let it = n.desk.plan(thing)?;
            let at = it.steps.iter().position(|it| it.id == id)?;
            place(it, step, if upper { at.checked_sub(1).map(|at| it.steps[at].id) } else { Some(id) })
        });
        let was = n.see::<Plans>().held;
        let now = was.map(|it| Held { thing, step, lands, ..it });
        if was != now {
            n.my::<Plans>().held = now;
        }
    });
    carry(doc, page, None);
    let r = doc.rect(page).raw();
    let speed = edge_speed(y, r.y, r.h, 1.0, END.0, END.1);
    let mut grip = doc.state_mut::<Option<Grip>>(page).and_then(Option::take);
    if let Some(grip) = &mut grip {
        grip.scroll.update(doc, page, speed, move |doc| tick(doc, page));
    }
    doc.set_state(page, grip);
}

/// Its words are under the pointer in every picture, so nothing else is asked first.
pub fn carry(doc: &mut Document, page: NodeId, part: Option<f32>) {
    let Some(grip) = doc.state_mut::<Option<Grip>>(page).and_then(Option::as_mut) else { return };
    grip.part = part.unwrap_or(grip.part);
    let ((x, y), part) = (grip.at, grip.part);
    let Some(name) = drawn_in(doc, page, ".pl-held") else { return };
    let (r, wide, down) = (doc.rect(page).raw(), doc.rect(name).raw().w, doc.node(page).scroll.y);
    let x = ((x - r.x).min(r.w - wide - 20.0 * part).max(0.0)) / part + 12.0;
    doc.set_style(name, format!("transform: translate({x}px, {}px)", (y - r.y + down) / part + 10.0));
}

fn tick(doc: &mut Document, page: NodeId) {
    let speed = doc.state_mut::<Option<Grip>>(page).and_then(Option::as_mut).map(|it| it.scroll.tick());
    if let Some(speed) = speed
        && scroll_axis(doc, page, speed, Axis::Vertical)
    {
        over(doc, page);
    }
}

/// It was let go: it lands where the line is. Or it stays where it was.
pub fn ends(doc: &mut Document, page: NodeId, lands: bool) -> bool {
    let Some(mut grip) = doc.state_mut::<Option<Grip>>(page).and_then(Option::take) else { return false };
    grip.scroll.stop(doc);
    let active = grip.arm.active();
    if active {
        hand(doc, move |n| lets_go(n, lands));
    }
    active
}

fn lets_go(nova: &mut Nova, lands: bool) {
    let Some(held) = nova.my::<Plans>().held.take() else { return };
    if let Some(after) = held.lands.filter(|_| lands) {
        nova.act(|d| d.do_plan(DoPlan::Step { thing: held.thing, step: held.step, set: Set::After(after) }));
    }
}

pub fn escape(doc: &mut Document, ev: &mut Event) {
    if ev.key == Some(Key::Escape) && ends(doc, ev.current, false) {
        taken(ev);
    }
}
