//! How full the context of the agent is, on the upper edge of the box: a line for what is used and circles for what is free.
//! Where the agent makes room by itself stands a mark. While it works a light runs along the line now and then. Its numbers
//! come with the pointer; the short one stands in the foot, and what the agent does now over the box.

use nova_desk::words;
use nova_model::ThingId;
use stencil_ui::{Document, Event, NodeId, ui};

use crate::clock::{self, Light};
use crate::nova::Nova;

/// From here on it is red.
const FULL: f32 = 0.85;
/// Less than this is a dash that says nothing.
const LITTLE: f32 = 0.03;

/// How far the line went in this place, and in whose talk.
struct Stood(ThingId, f32);

pub fn draw(doc: &mut Document, place: NodeId, nova: &Nova, thing: ThingId) {
    let it = nova.desk.memory(thing);
    // Somebody else works here now and has not said its number: the line stays where it was, quiet, and goes on from there.
    let before = doc.state::<Stood>(place).filter(|was| was.0 == thing).map(|was| was.1);
    let quiet = it.is_none() && before.is_some_and(|part| part > 0.0);
    let part = it.map(|it| it.part()).or(before).unwrap_or(0.0);
    let says = it.map(|it| format!("Context {:.0}%, {}", part * 100.0, words::context(&it)));
    // A message that waits for its plan can do so for hours, and nothing works then.
    let works = nova.desk.paper(thing).works && nova.desk.waits_for_plan(thing).is_none();
    // Before the first reading there are no marks, only the running light.
    let hidden = part > 0.0 && part < LITTLE;
    let mut light = None;
    ui!(retain doc, place =>
        <div>
            // When the marks are hidden, their opacity must not hide the system light.
            <div class="edge" class:edge-quiet={quiet} class:edge-full={part >= FULL && !quiet} class:edge-little={part < LITTLE} class:edge-hidden={hidden} style:--part={part} role="img" title={says.clone()}
                aria-label={says.unwrap_or_else(|| "Context: not known yet".into())}
                // A press on it leaves the keyboard in the box.
                on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}>
                <i class="edge-free" retain="fragment"></i>
                <i class="edge-used"></i>
                if let Some(at) = it.and_then(|it| it.mark()) { <i class="edge-shortens" style:--at={at}></i> }
                if works && !hidden { <i ref={&mut light} class="edge-light"></i> }
            </div>
            if works && hidden { <i ref={&mut light} class="edge-light"></i> }
        </div>
    );
    clock::shine(doc, light, Light::Line);
    if let Some(light) = light {
        crate::signs::lent::offers(doc, light);
    }
    doc.set_state(place, Stood(thing, part));
}
