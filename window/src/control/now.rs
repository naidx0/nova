//! What Nova uses this moment, on top of what stands beside its talk: the page, the window or the session of whoever works
//! for it, with what that shows. The pictures are those of the talks (`talk::sees`).

use nova_desk::{Shape, Sign, View};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::{Only, itself};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{self, press};
use crate::start::Icon;
use crate::talk::sees::{self, Sees};
use crate::{marks, pages, reach, signs, windows};

/// So many stand there, and the others in the Inbox.
const ROWS: usize = 3;

struct Use {
    by: ThingId,
    /// What a press opens beside the talk.
    to: View,
    sign: Icon,
    name: String,
    does: String,
    waits: bool,
}

pub fn changed(news: &News) -> bool {
    news.own::<Sees>()
}

/// Who works for Nova: itself first when it has something in its hand, then the newest first.
fn at_work(nova: &Nova) -> Vec<ThingId> {
    let d = &nova.desk;
    let Some(id) = d.nova() else { return vec![] };
    let mut all: Vec<_> = d
        .things()
        .filter(|it| it.busy() && it.is_thread() && (it.from == Some(id) || it.routine.is_some()))
        .map(|it| it.id)
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let own = d.thing(id).is_some_and(|it| it.busy())
        && (pages::page_of(nova, id).is_some() || windows::lent_last(nova, id).is_some());
    own.then_some(id).into_iter().chain(all).collect()
}

/// Its live picture can be seen there.
pub fn shows(nova: &Nova, by: ThingId) -> bool {
    reach::sees_does(nova) && !nova.desk.at_library() && at_work(nova).iter().take(ROWS).any(|it| *it == by)
}

fn uses(nova: &Nova, by: ThingId) -> Option<Use> {
    let it = nova.desk.entry(by)?;
    let page = pages::page_of(nova, by).and_then(|page| nova.desk.thing(page));
    let (to, sign, name) = match (page, windows::lent_last(nova, by)) {
        (Some(page), _) => (View::Thing(page.id), Icon::Globe, page.name.clone()),
        (_, Some((name, true))) => (View::Windows(by), Icon::Monitor, name.to_owned()),
        (_, Some((name, false))) => (View::Thing(by), Icon::Globe, name.to_owned()),
        _ if it.sign == Sign::Works(Shape::Run) => (View::Thing(by), Icon::Terminal, it.name.to_owned()),
        _ => (View::Thing(by), marks::of(nova, Some(by)), it.name.to_owned()),
    };
    let waits = sees::waits(nova, by);
    let does = if waits { "Needs you".into() } else { sees::doing(nova, by).map_or(it.line, str::to_owned) };
    Some(Use { by, to, sign, name, does, waits })
}

fn visit(nova: &mut Nova, to: View) {
    nova.shut();
    if let Some(id) = nova.desk.nova() {
        nova.act_then_type(|d| d.view_beside(id, to));
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = at_work(nova);
    let more = all.len().saturating_sub(ROWS);
    let uses: Vec<_> = all.into_iter().take(ROWS).filter_map(|by| uses(nova, by)).collect();
    let rests = nova.desk.nova().and_then(|id| nova.desk.entry(id)).filter(|_| uses.is_empty());
    ui!(retain doc, at =>
        <section aria-label="Now">
            <h3 class="head">"Now"</h3>
            <div class="side-plate">
                for it in uses.iter(), key = it.by.to_string() { <div>{|doc: &mut Document, at| one(doc, at, nova, it)}</div> }
                if more > 0 { <button id="now-more" class="head" on:click={press(|n| itself::inbox(n, Only::Works))}>{format!("{more} more")}</button> }
                if let Some(it) = &rests {
<<<<<<< the-base
                    <div class="now-rests">
                        if let Some(who) = &it.absent { <span class="now-gone fades">{|doc: &mut Document, at| signs::gone(doc, at, who, true)}</span> }
                        else { <i:{marks::computer(it.made)}/><span class="fades">{it.on}</span>
                            <span class="now-state">{if matches!(it.sign, Sign::Works(_)) { "Works" } else { "Rests" }}</span> }
                    </div>
||||||| b5c282f18e
                    <div class="now-rests"><i:{marks::computer(it.laptop)}/><span class="fades">{it.on}</span>
                        <span class="now-state">{if it.away { "Away" } else if matches!(it.sign, Sign::Works(_)) { "Works" } else { "Rests" }}</span></div>
=======
                    <div class="now-rests"><i:{marks::computer(it.made)}/><span class="fades">{it.on}</span>
                        <span class="now-state">{if it.away { "Away" } else if matches!(it.sign, Sign::Works(_)) { "Works" } else { "Rests" }}</span></div>
>>>>>>> as-it-was
                }
            </div>
        </section>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, it: &Use) -> NodeId {
    let mut live = NodeId::default();
    let (to, does) = (it.to, &it.does);
    let node = ui!(retain doc, at =>
        <button class="row now-one" aria-label={format!("Open {}, {does}", it.name)} title={&it.name} on:click={press::opens(move |n| visit(n, to))}>
            <span class="now-words"><span class="now-name fades">{&it.name}</span><span class="now-does" class:asks={it.waits}>{does}</span></span>
            // While the person has to do something there, nothing of it is shown elsewhere.
            <span class="now-picture"><i:{it.sign}/>if !it.waits { <span ref={&mut live} class="now-live"></span> }</span>
        </button>
    );
    if !it.waits {
        sees::small(doc, live, nova, it.by);
    }
    node
}
