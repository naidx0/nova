//! How hard it thinks: a thick pill, lit up to a white knob, with a dot at each stop. Held, the knob is the pointer; let go,
//! pressed or by key it goes one way to its stop. Only the knob, the lit part and one name change while it moves.

use nova_desk::words;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use super::chart::Held;
use crate::press::{drawn_in, hand, soon, taken};

/// What a slider knows while nobody asks the desk.
struct Slider {
    name: NodeId,
    names: Vec<String>,
    step: usize,
    /// Where the knob is, from 0 to 1.
    at: f32,
    /// Where the press began, and whether it was moved since.
    held: Option<(f32, bool)>,
}

pub fn draw(doc: &mut Document, at: NodeId, efforts: &[String], step: usize) -> NodeId {
    let names: Vec<_> = efforts.iter().map(|it| words::effort(it)).collect();
    let last = names.len().saturating_sub(1).max(1);
    let said = names.get(step).cloned().unwrap_or_default();
    let (mut slider, mut name) = (None::<NodeId>, None::<NodeId>);
    let node = ui!(retain doc, at =>
        <div class="hard">
            if names.len() < 2 {
                <p class="hard-none">"Effort: set by the model"</p>
            } else {
                <span class="hard-says">"Effort"</span>
                <span ref={&mut name} class="hard-name">{&said}</span>
                <div ref={&mut slider} class="slider" role="slider" tabindex="0" aria-label="Effort" aria-valuemin="0"
                    aria-valuemax={last.to_string()} aria-valuenow={step.to_string()} aria-valuetext={&said} style:--at={part(step, last)}
                    on:pointerdown={|doc: &mut Document, ev: &mut Event| down(doc, ev)}
                    on:pointermove={|doc: &mut Document, ev: &mut Event| pull(doc, ev)} on:pointerup={|doc: &mut Document, ev: &mut Event| drop(doc, ev)}
                    on:pointercancel={|doc: &mut Document, ev: &mut Event| drop(doc, ev)} on:lostpointercapture={|doc: &mut Document, ev: &mut Event| drop(doc, ev)}
                    on:keydown={|doc: &mut Document, ev: &mut Event| key(doc, ev)}>
                    <div class="slider-pill">
                        <div class="slider-rail">for i in 0..names.len(), key = i { <i style:--stop={part(i, last)}></i> }</div>
                        <div class="slider-lit"><div class="slider-back"><div class="slider-rail">for i in 0..names.len(), key = i { <b style:--stop={part(i, last)}></b> }</div></div></div>
                    </div>
                    <div class="slider-rail"><div class="slider-way"><b class="slider-knob"></b></div></div>
                </div>
            }
        </div>
    );
    if let (Some(slider), Some(name)) = (slider, name) {
        match doc.state::<Slider>(slider).filter(|it| it.held.is_some()).map(|it| it.at) {
            // News while it is in a hand: it stays there.
            Some(at) => show(doc, slider, at, false),
            None => doc.set_state(slider, Slider { name, names, step, at: part(step, last), held: None }),
        }
    }
    node
}

fn part(step: usize, last: usize) -> f32 {
    step.min(last) as f32 / last as f32
}

/// How far along it the pointer is, from 0 to 1. The middle of the knob goes from one half of it to the other end less one half.
fn along(doc: &Document, slider: NodeId, x: f32) -> f32 {
    let r = doc.rect_now(slider).raw();
    // As it is drawn: everything can be larger.
    let knob = drawn_in(doc, slider, ".slider-knob");
    let knob = knob.map_or(0.0, |knob| doc.rect_now(knob).raw().w);
    ((x - r.x - knob / 2.0) / (r.w - knob).max(1.0)).clamp(0.0, 1.0)
}

/// The step nearest to there. Its name and colour are there at once, and the knob is at `at`, or on its way to the stop.
fn show(doc: &mut Document, slider: NodeId, at: f32, stays: bool) {
    let Some(it) = doc.state_mut::<Slider>(slider) else { return };
    let last = it.names.len() - 1;
    it.step = (at * last as f32).round() as usize;
    it.at = if stays { part(it.step, last) } else { at };
    let (at, name, said) = (it.at, it.name, it.names[it.step].clone());
    doc.style(slider).var("--at", at);
    if let Some(text) = doc.children(name).first().copied() {
        doc.set_text(text, &said);
    }
}

/// Held, only the chart hears where it is; the desk hears it when it is let go.
fn holds(doc: &mut Document, slider: NodeId, was: usize) {
    if let Some(step) = doc.state::<Slider>(slider).map(|it| it.step).filter(|it| *it != was) {
        soon(doc, move |n| n.my::<Held>().0 = Some(step));
    }
}

fn down(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    if ev.button != PointerButton::Primary {
        return;
    }
    taken(ev);
    doc.focus(slider);
    doc.set_pointer_capture(slider);
    if let Some(it) = doc.state_mut::<Slider>(slider) {
        it.held = Some((ev.x, false));
    }
    let at = along(doc, slider, ev.x);
    show(doc, slider, at, true);
}

fn pull(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    let Some(it) = doc.state_mut::<Slider>(slider) else { return };
    let was = it.step;
    let Some(held) = it.held.as_mut() else { return };
    held.1 |= (ev.x - held.0).abs() > 2.0;
    if held.1 {
        doc.add_class(slider, "slider-held");
        let at = along(doc, slider, ev.x);
        show(doc, slider, at, false);
        holds(doc, slider, was);
    }
}

fn drop(doc: &mut Document, ev: &mut Event) {
    let slider = ev.current;
    let Some(it) = doc.state_mut::<Slider>(slider).filter(|it| it.held.is_some()) else { return };
    it.held = None;
    let (step, last) = (it.step, it.names.len() - 1);
    doc.remove_class(slider, "slider-held");
    show(doc, slider, part(step, last), true);
    hand(doc, move |n| {
        n.my::<Held>().0 = None;
        n.act(|d| d.take_effort(step));
    });
}

fn key(doc: &mut Document, ev: &mut Event) {
    let Some((step, last)) = doc.state::<Slider>(ev.current).map(|it| (it.step, it.names.len() - 1)) else { return };
    let step = match ev.key {
        Some(Key::Left) => step.saturating_sub(1),
        Some(Key::Right) => (step + 1).min(last),
        Some(Key::Home) => 0,
        Some(Key::End) => last,
        _ => return,
    };
    taken(ev);
    show(doc, ev.current, part(step, last), true);
    hand(doc, move |n| n.act(|d| d.take_effort(step)));
}
