//! One thing of a session that stays in sight: a pill over its box. Pointing at it shows the thing large, a press opens it
//! beside the session, and the cross takes it down.

use nova_model::ThingId;
use nova_model::files;
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};

use super::card::{self, Things};
use crate::gives;
use crate::nova::Nova;
use crate::press::{opens, press, soon};
use crate::start::Icon;
use crate::talk::follow;

/// Its name among what the window keeps.
const PIECE: &str = "in-sight";
/// Of so many sessions, the last ones.
const MOST: usize = 100;
/// So long the pointer rests on it before the thing comes large.
const RESTS: f64 = 600.0;
/// How large it is then, in points.
pub(super) const ROOM: [f32; 2] = [352.0, 224.0];

#[derive(Clone, Serialize, Deserialize)]
pub struct It {
    pub url: String,
    pub name: String,
}

#[derive(Default)]
pub struct Kept {
    all: Vec<(ThingId, It)>,
    /// The session whose thing is large.
    large: Option<ThingId>,
}

impl Kept {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        let all = kept.iter().find(|it| it.0 == PIECE).and_then(|it| serde_json::from_slice(&it.1).ok());
        self.all = all.unwrap_or_default();
    }
}

pub fn of(nova: &Nova, thing: ThingId) -> Option<&It> {
    nova.see::<Kept>().all.iter().find(|it| it.0 == thing).map(|it| &it.1)
}

pub fn word(kept: bool) -> &'static str {
    if kept { "Take down" } else { "Keep in sight" }
}

/// Puts it there in the place of what was there. The same one goes.
pub fn turn(nova: &mut Nova, thing: ThingId, it: It) {
    let same = of(nova, thing).is_some_and(|was| was.url == it.url);
    let mine = nova.my::<Kept>();
    mine.all.retain(|was| was.0 != thing);
    mine.large = None;
    if !same {
        mine.all.push((thing, it));
        let over = mine.all.len().saturating_sub(MOST);
        mine.all.drain(..over);
    }
    let bytes = serde_json::to_vec(&nova.see::<Kept>().all).ok();
    nova.keep(PIECE, bytes);
    nova.focus_box();
}

pub fn pill(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let Some(it) = of(nova, thing).cloned() else { return at };
    let here = nova.desk.is_here(thing);
    let gone = here && nova.see::<Things>().gone.contains(&it.url);
    let site = files::door(&it.url).is_some();
    let state = if gone {
        card::lost(&it.url)
    } else if site && here {
        "Runs"
    } else {
        ""
    };
    let large = nova.see::<Kept>().large == Some(thing) && !gone;
    // Written again it is another picture.
    let when = files::file_path(&it.url).filter(|_| large).and_then(|it| std::fs::metadata(it).ok()?.modified().ok());
    let id = format!("large-{thing}-{when:?}-{}", it.url);
    let (to, pulls, down, mut room) = (it.url.clone(), it.url.clone(), it.clone(), NodeId::default());
    let node = ui!(retain doc, at =>
        <div class="kept-place">
            if large {
                <div class="glass kept-large" aria-hidden="true"><span class="made-picture"><i:{card::sign(&it.url)}/><span ref={&mut room} id={&id} class="made-small"></span></span></div>
            }
            <div class="glass clear kept-pill" class:made-gone={gone}>
                <button class="kept-go" disabled={gone} aria-label={if gone { format!("{}, {state}", it.name) } else { format!("Open {}", it.name) }} on:click={opens(move |n| { large_is(n, thing, false); follow(n, thing, &to); })}
                    on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary && files::file_path(&pulls).is_some() { gives::files::takes(doc, ev, ev.current, thing, pulls.clone()) }}
                    on:pointerenter={move |doc: &mut Document, ev: &mut Event| rests(doc, ev.current, thing, true)}
                    on:pointerleave={move |doc: &mut Document, ev: &mut Event| rests(doc, ev.current, thing, false)}>
                    <span class="helper-sign"><i:{card::sign(&it.url)}/></span>
                    <span class="fades">{&it.name}</span>
                    if !state.is_empty() { <span class="helper-time">{state}</span> }
                </button>
                <button class="icon small kept-away" title={word(true)} aria-label={format!("{}: {}", word(true), it.name)} on:click={press(move |n| turn(n, thing, down.clone()))}><i:{Icon::X12} class="small"/></button>
            </div>
        </div>
    );
    if here {
        nova.see::<super::watch::Watch>().looks(nova, &it.url);
    }
    if large {
        card::picture_in(doc, room, nova, here, id, &it.url, ROOM);
    }
    node
}

/// One timer for both: who goes away in time sees nothing come.
fn rests(doc: &mut Document, at: NodeId, thing: ThingId, on: bool) {
    doc.debounce(at, if on { RESTS } else { 0.0 }, move |doc| soon(doc, move |n| large_is(n, thing, on)));
}

fn large_is(nova: &mut Nova, thing: ThingId, on: bool) {
    if (nova.see::<Kept>().large == Some(thing)) != on {
        nova.my::<Kept>().large = on.then_some(thing);
    }
}
