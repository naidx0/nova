//! The empty half of a split view offers the tabs that are open, over its box. One press puts one there.

use std::collections::HashSet;

use nova_desk::{CanCome, View};
use nova_model::{Kind, ThingId};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use crate::nova::{Nova, box_id};
use crate::pages::{self, End};
use crate::press::{focus, opens, press};
use crate::rove;
use crate::top;

use super::ROW;

/// So many stand there at first. The rest is one press away, and the box finds them all.
const FIRST: usize = 6;

/// The halves in which all of them show.
#[derive(Default)]
pub struct All(HashSet<ThingId>);

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId) -> NodeId {
    let all = nova.desk.offered(new);
    let (many, shown) = (all.len(), shown(nova, new, &all).len());
    // As high as they stand there, so that the box keeps its place for as many as fit over it.
    if let Some(dock) = doc.closest(at, ".dock") {
        let high = 48.0 + ROW * shown.min(10) as f32 + if shown < many { 32.0 } else { 0.0 };
        let (high, least) = if many > 0 { (high, 48.0) } else { (0.0, 12.0) };
        doc.style(dock).var("--offers", &format!("{high}px")).var("--over-least", &format!("{least}px"));
    }
    ui!(retain doc, at =>
        <div>
            if many > 0 {
                <div class="lasts open-here" role="group" aria-label="Open tabs" on:keydown={move |doc: &mut Document, ev: &mut Event| walks(doc, ev, new)}>
                    <h3 class="head">"Open tabs"</h3>
                    <div class="open-here-rows">
                        for it in all.iter().take(shown), key = it.id {
                            <div>{|doc: &mut Document, at| row(doc, at, nova, new, it)}</div>
                        }
                    </div>
                    if shown < many {
                        <button class="act bare now-on-more digits" on:click={press(move |n| _ = n.my::<All>().0.insert(new))}><span>{format!("{} more", many - shown)}</span></button>
                    }
                </div>
            }
        </div>
    )
}

pub fn shown<'a>(nova: &Nova, new: ThingId, all: &'a [CanCome]) -> &'a [CanCome] {
    if nova.see::<All>().0.contains(&new) { all } else { &all[..all.len().min(FIRST)] }
}

fn row(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &CanCome) -> NodeId {
    let (tab, main) = (it.id, it.main);
    let entry = main.thing().filter(|_| matches!(main, View::Thing(_))).and_then(|id| nova.desk.entry(id));
    let name = nova.desk.look(main).name;
    let site = match main.thing().and_then(|id| nova.desk.thing(id)).map(|it| &it.kind) {
        Some(kind @ Kind::Page { url, .. }) if kind.file().is_none() => {
            pages::bare(url).split('/').next().unwrap_or("")
        }
        _ => entry.as_ref().map(|it| it.project).filter(|it| *it != nova_desk::words::NO_PROJECT).unwrap_or(""),
    };
    let second = if site == name { "" } else { site };
    pages::leads(
        doc,
        at,
        false,
        |doc, at| ui!(retain doc, at => <span class="goes-picture">{|doc: &mut Document, at| top::sign(doc, at, nova, main, false)}</span>),
        [name, second],
        it.used.map_or(End::says(""), End::Ago),
        opens(move |n| n.act_then_type(|d| d.comes_into(new, tab))),
    )
}

/// Up out of the empty box: to the one nearest to it.
pub fn enters(doc: &mut Document, field: NodeId) -> bool {
    let Some(page) = doc.closest(field, ".dock") else { return false };
    let last = doc.query_all_in(page, ".open-here .goes").unwrap_or_default().last().copied();
    last.map(|it| rove::goes(doc, it)).is_some()
}

/// The keys go from line to line, and past the last one or with Escape back into the box.
fn walks(doc: &mut Document, ev: &mut Event, new: ThingId) {
    let all = doc.query_all_in(ev.current, ".goes").unwrap_or_default();
    let now = doc.closest(ev.target, ".goes").and_then(|it| all.iter().position(|node| *node == it));
    let to = match ev.key {
        Some(Key::Up) => now.map_or(all.len().checked_sub(1), |now| Some(now.saturating_sub(1))),
        Some(Key::Down) => now.map(|now| now + 1),
        Some(Key::Escape) => None,
        _ => return,
    };
    ev.prevent();
    match to.and_then(|to| all.get(to)) {
        Some(row) => rove::goes(doc, *row),
        None => _ = focus(doc, &box_id(new)),
    }
}
