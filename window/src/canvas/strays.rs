//! An agent is kept to a frame by Nova's own tool. One that writes the file itself is not, so its talk says what became of the
//! rest, and one press brings that back.

use std::collections::HashMap;

use nova_desk::View;
use nova_model::ThingId;
use stencil_canvas::doc::Doc;
use stencil_canvas::model::{Change, Id, Op, Snapshot};
use stencil_ui::{Document, NodeId, ui};

use super::{agent, by_name, frames, hand_of};
use crate::nova::Nova;
use crate::press::{hand, press};

/// By its talk.
#[derive(Default)]
pub struct Strays(HashMap<ThingId, Stray>);

struct Stray {
    drawing: ThingId,
    /// How it was outside of the frame before the first of them.
    back: Vec<Op>,
}

fn id_of(op: &Op) -> Option<Id> {
    match op {
        Op::Put(it) => Some(it.id),
        Op::Remove(id) => Some(*id),
        _ => None,
    }
}

/// The file is another one, and nobody drew that here. Whose agent is at rest did not do it.
pub fn sees(doc: &mut Document, nova: &Nova, drawing: ThingId, was: Snapshot, is: &Snapshot, change: &Change) {
    let kept = nova.desk.things().filter(|it| it.busy()).find_map(|it| {
        let only = it.only.as_ref().filter(|only| only.from == drawing)?;
        Some((it.id, only.shapes.iter().filter_map(|it| it.parse().ok()).collect::<Vec<Id>>()))
    });
    let Some((talk, only)) = kept else { return };
    let (was, is) = (Doc::new(was), Doc::new(is.clone()));
    // A frame that was not there holds nobody.
    let only: Vec<_> = only.into_iter().filter(|it| frames::of(&was, *it).is_some()).collect();
    if only.is_empty() {
        return;
    }
    let outside = |doc: &Doc, id: Id| {
        let root = std::iter::successors(Some(id), |it| doc.parent(*it)).last().unwrap_or(id);
        doc.shape(id).is_some() && !agent::reach(doc, &only).contains(&root)
    };
    let back: Vec<_> = change
        .ops
        .iter()
        .filter_map(id_of)
        .filter(|id| outside(&was, *id) || outside(&is, *id))
        .map(|id| was.shape(id).cloned().map_or(Op::Remove(id), Op::Put))
        .collect();
    if back.is_empty() {
        return;
    }
    hand(doc, move |n| {
        let it = n.my::<Strays>().0.entry(talk).or_insert(Stray { drawing, back: vec![] });
        if it.drawing != drawing {
            *it = Stray { drawing, back: vec![] };
        }
        let known: Vec<_> = it.back.iter().filter_map(id_of).collect();
        it.back.extend(back.into_iter().filter(|op| id_of(op).is_some_and(|id| !known.contains(&id))));
    });
}

fn undoes(nova: &mut Nova, talk: ThingId) {
    let Some(it) = nova.my::<Strays>().0.remove(&talk) else { return };
    nova.later(move |doc, _| {
        let Some(view) = by_name(doc, it.drawing) else { return };
        let change = Change { ops: it.back };
        view.receive(doc, &change);
        if let Some(its) = hand_of(doc, &view) {
            its.changed(&change);
            its.drew(doc.now);
        }
    });
}

pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, talk: ThingId) -> NodeId {
    let it = nova.see::<Strays>().0.get(&talk);
    let it = it.and_then(|it| Some((it.drawing, nova.desk.thing(it.drawing)?.name.clone())));
    let seen = |id| nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(id)).is_some());
    ui!(retain doc, at =>
        <div>
            if let Some((drawing, name)) = it {
                <div class="also" role="status">
                    <span class="also-on">"Changed outside of the frame"</span>
                    <span class="also-says fades" title="Its agent wrote the file by itself">{name}</span>
                    if seen(drawing) {
                        <button id={format!("stray-undo-{talk}")} class="act bare" on:click={press(move |n| { undoes(n, talk); n.focus_box(); })}>{nova_desk::words::UNDO}</button>
                    } else {
                        <button class="act bare" on:click={press(move |n| n.act(|d| d.view_beside(talk, View::Thing(drawing))))}>"Show"</button>
                    }
                    <button id={format!("stray-keep-{talk}")} class="act bare" on:click={press(move |n| { n.my::<Strays>().0.remove(&talk); n.focus_box(); })}>"Keep"</button>
                </div>
            }
        </div>
    )
}
