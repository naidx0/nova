//! A number that one types, steps or pulls: its field and its rail, the same in a card of questions, in a tile and in the middle
//! of a sentence.

use nova_model::parts::Number;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use crate::press::{drawn_in, taken};

/// Only its digits: the unit stands beside the field, and nobody has to type it.
pub fn bare(all: &Number, is: f64) -> String {
    Number { before: String::new(), after: String::new(), ..all.clone() }.says(is)
}

/// How wide digits are in their own letters, with room for the caret. What parts them is narrow.
fn wide(digits: &str) -> f32 {
    let of = |it: char| if it.is_ascii_digit() { 0.61 } else { 0.32 };
    digits.chars().map(of).sum::<f32>().max(0.61) + 0.06
}

/// How far along its way it stands, from 0 to 1.
pub fn far(all: &Number, is: f64) -> f32 {
    ((is - all.low) / (all.high - all.low)) as f32
}

/// `shown`: what stands in it, and `is` the number that this is, when it is one. `slides`: it is heard as a slider, and is as
/// wide as what stands in it, because its unit stands close behind. In an answer it looks as `sums.css` says.
pub fn field(
    doc: &mut Document,
    at: NodeId,
    all: &Number,
    (name, shown, is): (&str, &str, Option<f64>),
    slides: bool,
    types: impl Fn(&mut Document, &mut Event) + Clone + 'static,
) -> NodeId {
    let long = [all.low, all.high].iter().map(|it| bare(all, *it).chars().count()).max().unwrap_or(1).max(3);
    let mut field = NodeId::default();
    let node = ui!(retain doc, at =>
        <label class="ask-of" class:sum-of={slides}>if !all.before.is_empty() { <span>{&all.before}</span> }
            <input ref={&mut field} class="ask-number digits" class:sum-number={slides} inputmode="decimal" role={if slides { "slider" } else { "spinbutton" }} aria-label={name} aria-valuemin={all.low.to_string()} aria-valuemax={all.high.to_string()}
                on:input={move |doc: &mut Document, ev: &mut Event| types(doc, ev)}/>
        if !all.after.is_empty() { <span>{&all.after}</span> }</label>
    );
    if slides {
        doc.style(field).var("--wide", &format!("{:.2}em", wide(shown)));
    } else {
        doc.style(field).var("--long", long as f32);
    }
    match is {
        Some(is) => {
            doc.set_attr(field, "aria-valuenow", is.to_string());
            doc.set_attr(field, "aria-valuetext", all.says(is));
        }
        None => ["aria-valuenow", "aria-valuetext"].into_iter().for_each(|it| doc.remove_attr(field, it)),
    }
    doc.sync_input_value(field, FieldIdentity::Stable, shown);
    node
}

/// `pulls` hears each place where a hand has it, and whether that is the first one: `pulled` says which number that is.
pub fn rail(
    doc: &mut Document,
    at: NodeId,
    all: &Number,
    is: Option<f64>,
    pulls: impl Fn(&mut Document, &mut Event, bool) + Copy + 'static,
) -> NodeId {
    let node = ui!(retain doc, at =>
        <div class="ask-pull" class:is-nothing={is.is_none()} aria-hidden="true" on:pointerdown={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev, true)}
            on:pointermove={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev, false)} on:pointerup={|doc: &mut Document, ev: &mut Event| let_go(doc, ev.current)} on:pointercancel={|doc: &mut Document, ev: &mut Event| let_go(doc, ev.current)}>
            <div class="ask-rail"><div class="ask-lit"></div></div>
            <div class="ask-run"><div class="ask-way"><i class="ask-knob"></i></div></div>
            <div class="ask-ends digits"><span>{all.says(all.low)}</span><span>{all.says(all.high)}</span></div>
        </div>
    );
    doc.style(node).var("--at", is.map_or(0.0, |it| far(all, it)));
    node
}

fn let_go(doc: &mut Document, rail: NodeId) {
    doc.remove_class(rail, "is-held");
}

/// The hand has the rail, and this is the number where it is. `down`: it takes it now, and the keyboard goes to `field`.
pub fn pulled(doc: &mut Document, ev: &mut Event, down: bool, field: Option<NodeId>, all: &Number) -> Option<f64> {
    let rail = ev.current;
    if down {
        if ev.button != PointerButton::Primary {
            return None;
        }
        taken(ev);
        doc.set_pointer_capture(rail);
        doc.add_class(rail, "is-held");
        field.into_iter().for_each(|it| doc.focus(it));
    } else if !doc.has_class(rail, "is-held") {
        return None;
    }
    let run = doc.rect_now(drawn_in(doc, rail, ".ask-run")?).raw();
    let far = f64::from(((ev.x - run.x) / run.w.max(1.0)).clamp(0.0, 1.0));
    Some(all.near(all.low + (all.high - all.low) * far))
}

/// Up and down go a step, and with Page a tenth of the whole way. Nothing: the key means something else.
pub fn stepped(all: &Number, is: Option<f64>, key: Option<Key>) -> Option<f64> {
    let (by, tenth) = match key? {
        Key::Up => (1, false),
        Key::Down => (-1, false),
        Key::PageUp => (1, true),
        Key::PageDown => (-1, true),
        _ => return None,
    };
    let by = if tenth { by * ((all.high - all.low) / all.by / 10.0).clamp(1.0, 1e6) as i32 } else { by };
    Some(is.map_or(all.low, |it| all.step(it, by)))
}
