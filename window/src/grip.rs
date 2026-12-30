//! An edge that one pulls, with the hand or with the arrows: of the list, of two panes, of Nova. Two presses,
//! or Home, put it back.

use stencil_ui::{Document, Event, Key, NodeId, ui};

/// Where it was taken, and what `now` said then.
#[derive(Clone, Copy)]
struct Held(f32, (f32, f32));

/// The one that was taken last.
struct Last(NodeId);

/// Whether a hand holds one. Asked for in every picture of a pull, so nothing is searched.
pub fn held(doc: &Document) -> bool {
    doc.state::<Last>(doc.root()).is_some_and(|it| doc.is_attached(it.0) && doc.has_class(it.0, "held"))
}

/// `now`: how large it is, and how many points of the window one more of that is. Less than nothing where it grows to the
/// left or upwards. `make` gets how large it is to be, or nothing for what it was at first.
pub fn grip(
    doc: &mut Document,
    at: NodeId,
    (class, name, down, step): (&'static str, &'static str, bool, f32),
    now: impl Fn(&mut Document, NodeId) -> (f32, f32) + Copy + 'static,
    make: impl Fn(&mut Document, NodeId, Option<f32>) + Copy + 'static,
) -> NodeId {
    let along = move |ev: &Event| if down { ev.y } else { ev.x };
    ui!(retain doc, at =>
        <div class={class} class:down={down} role="separator" aria-orientation={if down { "horizontal" } else { "vertical" }} aria-label={name} tabindex="0"
            on:click={|_: &mut Document, ev: &mut Event| ev.stop()}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                ev.prevent();
                if ev.clicks > 1 {
                    return make(doc, ev.current, None);
                }
                let held = Held(along(ev), now(doc, ev.current));
                doc.set_state(ev.current, held);
                doc.set_state(doc.root(), Last(ev.current));
                doc.set_pointer_capture(ev.current);
                doc.add_class(ev.current, "held");
            }}
            on:pointermove={move |doc: &mut Document, ev: &mut Event| {
                if let Some(Held(from, (was, one))) = doc.state::<Held>(ev.current).copied().filter(|_| doc.has_class(ev.current, "held")) {
                    make(doc, ev.current, Some(was + (along(ev) - from) / one));
                }
            }}
            on:pointerup={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "held", false)}
            on:lostpointercapture={|doc: &mut Document, ev: &mut Event| doc.toggle_class(ev.current, "held", false)}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                let way = match ev.key {
                    Some(Key::Up) if down => -1.0,
                    Some(Key::Left) if !down => -1.0,
                    Some(Key::Down) if down => 1.0,
                    Some(Key::Right) if !down => 1.0,
                    Some(Key::Home) => 0.0,
                    _ => return,
                };
                ev.prevent();
                let (is, one) = now(doc, ev.current);
                make(doc, ev.current, (way != 0.0).then_some(is + way * step * one.signum()));
            }}><i></i></div>
    )
}
