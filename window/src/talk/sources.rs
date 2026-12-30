//! The line under an answer that names its sources: how many pages were read for it, and one press shows which. Two that say
//! the opposite stand there without a press, for Nova does not know which of them is right.

use nova_desk::{RowId, sources};
use nova_model::{
    ThingId,
    sources::{Page, Read},
};
use stencil_ui::{Document, Event, NodeId, ui};

use super::rows::unfold;
use crate::nova::Nova;
use crate::start::Icon;

/// Where it was read, when that says something: "harbour.example, on Laptop, with a sign-in".
fn stands(page: &Page, before: bool) -> String {
    let on = page.on.as_ref().map(|it| format!("on {it}"));
    let signed = page.signed.then(|| "with a sign-in".into());
    let before = before.then(|| "read before".into());
    [Some(page.host().to_owned()), on, signed, before].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// A line that opens its page. `last`: its day, or why it is no source.
fn one(doc: &mut Document, at: NodeId, page: &Page, n: Option<u32>, before: bool, last: &str) -> NodeId {
    let no = page.no.is_some();
    // The title of a page that is not there says only that.
    let (name, site) = if no {
        (page.address.split_once("://").map_or(&*page.address, |it| it.1), String::new())
    } else {
        (sources::page_called(page), stands(page, before))
    };
    ui!(retain doc, at =>
        <button class="act bare read-one" class:read-copy={n.is_none()} class:read-no={no} data-go={&page.address} title={&page.address}
            aria-label={[n.map(|n| format!("Source {n}")).unwrap_or_default(), name.to_owned(), site.clone(), last.to_owned()].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ")}>
            <span class="read-n digits">if let Some(n) = n { <span class="cites" class:cites-not={no}>{n.to_string()}</span> }</span>
            <span class="read-name fades">{name}</span>
            if !site.is_empty() { <span class="read-site fades">{site}</span> }
            if !last.is_empty() { <span class="read-when">{last}</span> }
        </button>
    )
}

fn day(page: &Page) -> String {
    sources::day(&page.dated).unwrap_or_default()
}

/// Both of them, each with its day. Nobody says which is right.
fn against(doc: &mut Document, at: NodeId, read: &Read, two: [u32; 2]) -> NodeId {
    let both: Vec<_> = two.into_iter().filter_map(|n| read.page(n)).collect();
    ui!(retain doc, at =>
        <div class="read-against" role="group" aria-label="They say the opposite">
            <span class="read-head">"They say the opposite"</span>
            for it in &both, key = it.n {
                <div>{|doc: &mut Document, at| one(doc, at, it, Some(it.n), read.before.contains(&it.n), &sources::day(&it.dated).unwrap_or_else(|| "no date".into()))}</div>
            }
        </div>
    )
}

/// All of them: the sources, each with what has its text from it, what could not be read, and what Nova did not see.
fn all(doc: &mut Document, at: NodeId, read: &Read) -> NodeId {
    let unread: Vec<_> = read.unread().collect();
    ui!(retain doc, at =>
        <div class="read-all scrolls">
            for (it, copies) in &read.sources(), key = it.n {
                <div>
                    {|doc: &mut Document, at| one(doc, at, it, Some(it.n), read.before.contains(&it.n), &day(it))}
                    for copy in copies, key = copy.n { <div>{|doc: &mut Document, at| one(doc, at, copy, None, read.before.contains(&copy.n), "Same text")}</div> }
                </div>
            }
            if !unread.is_empty() {
                <span class="read-head">"Not read"</span>
                for (it, why) in &unread, key = it.address.clone() { <div>{|doc: &mut Document, at| one(doc, at, it, Some(it.n).filter(|n| *n > 0), false, why.words())}</div> }
            }
            if read.own.many > 0 {
                <span class="read-head">{sources::looked_up(read)}</span>
                for (i, it) in read.own.what.iter().enumerate(), key = i { <p class="read-own fades" title={it}>{it}</p> }
            }
        </div>
    )
}

pub fn draw(doc: &mut Document, node: NodeId, (thing, id): (ThingId, RowId), read: &Read, open: bool) -> NodeId {
    ui!(retain doc, node =>
        <div class="read-for">
            <button class="work-line read-line digits" aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                <i:{Icon::Globe}/><span class="fades">{sources::pages_read(read)}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            </button>
            for two in &read.against, key = *two { <div>{|doc: &mut Document, at| against(doc, at, read, *two)}</div> }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| all(doc, at, read))}
        </div>
    )
}

/// How high it is before it was laid out.
pub fn height(read: &Read) -> f32 {
    38.0 + read.against.len() as f32 * 92.0
}

/// What the pointer reads on the number of a source.
pub fn card(nova: &Nova, thing: ThingId, n: u32) -> Option<String> {
    let page = nova.desk.source(thing, n)?;
    let day = sources::day(&page.dated).map(|it| format!(", {it}")).unwrap_or_default();
    Some(format!("{}\n{}{day}", sources::page_called(page), stands(page, false)))
}
