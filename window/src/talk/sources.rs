//! Where an answer comes from, when it was looked up on the web: its last line says how many pages that was, and one press
//! lists them under that line.

use nova_desk::{RowId, sources};
use nova_model::{ThingId, sources::Read};
use stencil_ui::{Document, Event, NodeId, ui};

use super::rows::unfold;
use crate::nova::Nova;
use crate::start::Icon;

/// One site after the other, each once, by the address of its first page. Those whose sign is known come first, and of all
/// others there is one, for they look the same.
fn sites<'a>(nova: &Nova, read: &'a Read) -> Vec<&'a str> {
    let mut all: Vec<sources::Source> = vec![];
    for it in sources::list(read) {
        if all.iter().all(|was| was.site != it.site) {
            all.push(it);
        }
    }
    let known: Vec<_> = all.iter().filter(|it| crate::pages::has_sign(nova, it.address)).collect();
    let (known, most) = if known.is_empty() { (all.iter().collect(), 1) } else { (known, 3) };
    let known: Vec<_> = known.into_iter().take(most).map(|it| it.address).collect();
    // Of searches alone nobody knows a site.
    if known.is_empty() { vec![""] } else { known }
}

/// The sign of a site, or what stands for any.
fn sign(doc: &mut Document, at: NodeId, nova: &Nova, url: &str) -> NodeId {
    let node = ui!(retain doc, at => <i class="read-sign" aria-hidden="true"></i>);
    if !crate::pages::shows_sign(doc, nova, node, url) && doc.children(node).is_empty() {
        ui!(retain doc, node => <i:{Icon::Globe}/>);
    }
    node
}

/// In the line under an answer: "4 pages".
pub fn pages(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    thing: ThingId,
    (read, id, open): (&Read, RowId, bool),
) -> NodeId {
    ui!(retain doc, at =>
        <button class="act bare read-pages" aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="read-signs">for url in sites(nova, read), key = url.to_owned() { <span>{|doc: &mut Document, at| sign(doc, at, nova, url)}</span> }</span>
            {sources::says(read)}
        </button>
    )
}

/// Where all of it is, when it is of, how it was read, and what has its text from it. For the pointer.
fn more(read: &Read, it: &sources::Source) -> String {
    let how = it.page.map_or_else(
        || "Opened by the agent itself".to_owned(),
        |page| {
            let on = page.on.as_ref().map(|it| format!("on {it}"));
            let signed = page.signed.then(|| "with a sign-in".to_owned());
            let before = read.before.contains(&page.n).then(|| "read before".to_owned());
            [sources::day(&page.dated), on, signed, before].into_iter().flatten().collect::<Vec<_>>().join(", ")
        },
    );
    let copies = it.copies.iter().map(|it| format!("Same text: {}", it.address));
    let how = Some(how).filter(|it| !it.is_empty());
    std::iter::once(it.address.to_owned()).chain(how).chain(copies).collect::<Vec<_>>().join("\n")
}

/// Its sign, its title, its site. One that only has its address says that once.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, read: &Read, it: &sources::Source) -> NodeId {
    ui!(retain doc, at =>
        <button class="act bare read-line read-one" data-go={it.address} title={more(read, it)}>
            {|doc: &mut Document, at| sign(doc, at, nova, it.address)}
            <span class="read-name fades">{it.name}</span>
            if it.name != sources::bare(it.address) { <span class="read-site fades">{it.site}</span> }
        </button>
    )
}

fn searches(doc: &mut Document, at: NodeId, read: &Read) -> NodeId {
    ui!(retain doc, at =>
        <div>for (i, it) in sources::searches(read).enumerate(), key = i { <p class="read-own fades" title={it}>{it}</p> }</div>
    )
}

/// What could not be read and why, and what the agent searched for.
fn not(doc: &mut Document, at: NodeId, read: &Read) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (i, (it, why)) in read.unread().enumerate(), key = i {
                <button class="act bare read-line read-no" data-go={&it.address} title={&it.address}>
                    <span class="read-name fades">{sources::bare(&it.address)}</span><span class="read-site">{why.words()}</span>
                </button>
            }
            {|doc: &mut Document, at| searches(doc, at, read)}
        </div>
    )
}

fn all(doc: &mut Document, at: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), read: &Read, rest: bool) -> NodeId {
    let unread = RowId { part: nova_desk::Part::Unread, ..id };
    let list = sources::list(read);
    // Then the searches are all there is, and one press is enough.
    let alone = list.is_empty() && read.unread().next().is_none();
    ui!(retain doc, at =>
        <div class="read-all scrolls">
            for it in list, key = it.address.to_owned() { <div>{|doc: &mut Document, at| one(doc, at, nova, read, &it)}</div> }
            if alone {
                <div>{|doc: &mut Document, at| searches(doc, at, read)}</div>
            } else if let Some(says) = sources::rest(read) {
                <button class="act bare read-line read-rest" aria-expanded={rest.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, unread)}>{says}</button>
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, rest, |doc, at| not(doc, at, read))}
            }
        </div>
    )
}

/// The list under the line, which has no room while it is shut.
pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    of: (ThingId, RowId),
    read: &Read,
    [open, rest]: [bool; 2],
) -> NodeId {
    ui!(retain doc, node =>
        <div class="read-for" role="group" aria-label="What was read">
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| all(doc, at, nova, of, read, rest))}
        </div>
    )
}
