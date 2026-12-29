//! A diagram, large over the window: whole at first. The wheel and two fingers bring what is under the pointer nearer, a hand
//! or the arrows move it, a double press goes there and back, and Escape puts the pencil down and then closes it.

use stencil_ui::gfx::Size;
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, Event, EventKind, Key, NodeId, Tag, ui};

use crate::files::Near;
use crate::start::Icon;

pub fn open(doc: &mut Document, kind: &str, source: &str) {
    let (body, host, mut room) = (doc.body(), doc.create(Tag::Div), NodeId::default());
    doc.append(body, host);
    let over = ui!(retain doc, host =>
        <div class="seen-large" role="dialog" aria-label="The diagram, large" tabindex="-1">
            <div ref={&mut room} class="large-room answer"></div>
            if matches!(kind,"canvas"|"excalidraw") {
                <div class="canvas-tools digits" role="group" aria-label="Drawing tools">
                    <button class="icon canvas-pen" title="Draw on a copy" aria-label="Draw on a copy" aria-pressed="false" on:click={|doc:&mut Document,ev:&mut Event|super::ink::pen(doc,ev)}><i:pencil/></button>
                    <button class="icon canvas-undo" title="Undo stroke" aria-label="Undo stroke" disabled={true} on:click={|doc:&mut Document,ev:&mut Event|super::ink::undo(doc,ev)}><i:undo/></button>
                    <button class="icon canvas-copy" title="Copy drawing with marks" aria-label="Copy drawing with marks" on:click={|doc:&mut Document,ev:&mut Event|super::ink::copy(doc,ev)}><i:copy/></button>
                    <button class="icon canvas-out" title="Zoom out  −" aria-label="Zoom out" on:click={|doc:&mut Document,ev:&mut Event|zoom(doc,ev,0.8)}>"−"</button>
                    <button class="act bare canvas-fit" title="Fit drawing  0" aria-label="Fit drawing" on:click={|doc:&mut Document,ev:&mut Event|zoom(doc,ev,0.0)}>"100%"</button>
                    <button class="icon canvas-in" title="Zoom in  +" aria-label="Zoom in" on:click={|doc:&mut Document,ev:&mut Event|zoom(doc,ev,1.25)}><i:plus/></button>
                </div>
            }
            <button class="icon large-shut" title="Close" aria-label="Close" on:click={|doc: &mut Document, _: &mut Event| _ = doc.dismiss_top_layer()}><i:x/></button>
        </div>
    );
    // Keep the source literal, including any labels that resemble paths or numbers.
    let mut view = super::rows::view().mount(doc, room);
    view.set_source(doc, &format!("```{kind}\n{source}\n```"));
    super::rows::sets(doc, &view, 0, None);
    if matches!(kind, "canvas" | "excalidraw") {
        super::ink::attach(doc, over, source);
    }
    doc.set_state(over, Near::WHOLE);
    Near::listen(doc, over, move |doc, ev| moved(doc, ev, room));
    doc.show_top_layer(over, LayerTier::Modal, InputTrap::Modal);
    doc.on_layer_dismiss(over, move |doc| {
        super::ink::keep(doc, over);
        doc.retire_top_layer(over);
        doc.remove(host);
    });
    doc.focus(over);
}

fn moved(doc: &mut Document, ev: &mut Event, room: NodeId) {
    if doc.closest(ev.target, ".canvas-tools").is_some() && ev.kind != EventKind::KeyDown {
        return;
    }
    if super::ink::moved(doc, ev) {
        return;
    }
    if ev.kind == EventKind::KeyDown {
        let done = match ev.key {
            Some(Key::Escape) => super::ink::down(doc, ev.current),
            Some(Key::Char('z')) if ev.mods.primary => {
                super::ink::undo_in(doc, ev.current);
                true
            }
            _ => false,
        };
        if done {
            ev.prevent();
            return;
        }
    }
    let around = doc.rect(ev.current).raw();
    let Some(mut it) = doc.state::<Near>(ev.current).copied() else { return };
    if !it.moved(ev, around, Size::new(around.w, around.h), 8.0, 2.5) {
        return;
    }
    apply(doc, ev.current, room, it);
}

fn zoom(doc: &mut Document, ev: &mut Event, factor: f32) {
    let Some(over) = doc.closest(ev.current, ".seen-large") else { return };
    let Some(room) = doc.query_all_in(over, ".large-room").unwrap_or_default().first().copied() else { return };
    let mut it = doc.state::<Near>(over).copied().unwrap_or(Near::WHOLE);
    it.zoom_by(factor, doc.rect(over).raw(), 8.0);
    apply(doc, over, room, it);
}

fn apply(doc: &mut Document, over: NodeId, room: NodeId, it: Near) {
    let around = doc.rect(over).raw();
    let previous = doc.state::<Near>(over).copied().unwrap_or(Near::WHOLE);
    doc.set_state(over, it);
    if previous.by == it.by && previous.at == it.at {
        return;
    }
    if previous.by != it.by
        && let Some(node) = doc.query_all_in(over, ".canvas-fit").unwrap_or_default().first().copied()
        && let Some(text) = doc.children(node).first().copied()
    {
        doc.set_text(text, &format!("{:.0}%", it.by * 100.0));
    }
    let (x, y) = ((1.0 - it.by) / 2.0 + it.at.x / around.w.max(1.0), (1.0 - it.by) / 2.0 + it.at.y / around.h.max(1.0));
    doc.set_style(room, format!("transform: translate({}%, {}%) scale({})", x * 100.0, y * 100.0, it.by));
}
