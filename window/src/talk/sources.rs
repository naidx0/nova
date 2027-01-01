//! Where an answer comes from, when it was looked up on the web: its last line says how many pages that was, and one press
//! lists them under that line.

use nova_desk::cites::{Cited, Cites, cited};
use nova_desk::{RowId, sources, words};
use nova_model::{ThingId, sources::Read};
use stencil_ui::{Document, Event, NodeId, ui};

use super::rows::unfold;
use crate::clock;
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

/// Where all of it is, when it is of, how it was read, and what has its text from it. For the pointer, and what else the answer
/// has from it.
fn more(read: &Read, it: &Cited) -> String {
    let how = it.page.page.map_or_else(
        || if it.only_named { String::new() } else { "Opened by the agent itself".to_owned() },
        |page| {
            let on = page.on.as_ref().map(|it| format!("on {it}"));
            let signed = page.signed.then(|| "with a sign-in".to_owned());
            let before = read.before.contains(&page.n).then(|| "read before".to_owned());
            [sources::day(&page.dated), on, signed, before].into_iter().flatten().collect::<Vec<_>>().join(", ")
        },
    );
    let copies = it.page.copies.iter().map(|it| format!("Same text: {}", it.address));
    let how = Some(how).filter(|it| !it.is_empty());
    let says = it.says.iter().skip(1).cloned();
    std::iter::once(it.page.address.to_owned()).chain(how).chain(copies).chain(says).collect::<Vec<_>>().join("\n")
}

/// One row of the list. Each part has its own column, so it stands under that of the row before, whatever those have: the number
/// of the answer where it uses any, a sign, the words, and at the end the site.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, read: &Read, (it, numbers): (&Cited, bool)) -> NodeId {
    let page = &it.page;
    // One that has only its address says that once.
    let site = if it.only_named {
        "Not opened"
    } else if page.name == sources::bare(page.address) {
        ""
    } else {
        page.site
    };
    let node = ui!(retain doc, at =>
        <button class="act bare read-line read-one" data-go={it.to}>
            if numbers { <span class="read-n digits">{it.n.to_string()}</span> }
            {|doc: &mut Document, at| sign(doc, at, nova, page.address)}
            <span class="read-about">
                <span class="read-name">{page.name}</span>
                if let Some(says) = it.says.first() { <span class="read-says">{says}</span> }
            </span>
            if !site.is_empty() { <span class="read-site fades">{site}</span> }
        </button>
    );
    let says = more(read, it);
    match page.page.map(|it| it.at).filter(|it| *it > 0) {
        Some(then) => clock::names(doc, node, "title", then, move |ms| format!("{says}\nRead {}", words::passed(ms))),
        None => clock::forgets(doc, node, "title", &says),
    }
    node
}

fn searches(doc: &mut Document, at: NodeId, read: &Read, numbers: bool) -> NodeId {
    ui!(retain doc, at =>
        <div>for (i, it) in sources::searches(read).enumerate(), key = i {
            <p class="read-line read-own" title={it}>
                if numbers { <span class="read-n"></span> }
                <i class="read-sign" aria-hidden="true"><i:{Icon::Search}/></i>
                <span class="read-about"><span class="read-name">{it}</span></span>
            </p>
        }</div>
    )
}

/// What could not be read and why, and what the agent searched for, in the same columns.
fn not(doc: &mut Document, at: NodeId, nova: &Nova, read: &Read, numbers: bool) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (i, (it, why)) in read.unread().enumerate(), key = i {
                <button class="act bare read-line read-no" data-go={&it.address} title={&it.address}>
                    if numbers { <span class="read-n"></span> }
                    {|doc: &mut Document, at| sign(doc, at, nova, &it.address)}
                    <span class="read-about"><span class="read-name">{sources::bare(&it.address)}</span></span>
                    <span class="read-site fades">{why.words()}</span>
                </button>
            }
            {|doc: &mut Document, at| searches(doc, at, read, numbers)}
        </div>
    )
}

fn all(doc: &mut Document, at: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), read: &Read, rest: bool) -> NodeId {
    let unread = RowId { part: nova_desk::Part::Unread, ..id };
    let cites = Cites::of(nova.desk.whole_answer(thing, id.item).unwrap_or_default());
    let list = cited(read, &cites);
    // Two are told from each other without one.
    let numbers = list.len() > 2 && list.iter().any(|it| it.numbered);
    let long = list.iter().any(|it| it.n > 99);
    // Then the searches are all there is, and one press is enough.
    let alone = list.is_empty() && read.unread().next().is_none();
    ui!(retain doc, at =>
        <div class="read-all scrolls" class:read-long={long}>
            for it in list, key = it.page.address.to_owned() { <div>{|doc: &mut Document, at| one(doc, at, nova, read, (&it, numbers))}</div> }
            if alone {
                <div>{|doc: &mut Document, at| searches(doc, at, read, false)}</div>
            } else if let Some(says) = sources::rest(read) {
                <button class="act bare read-rest" aria-expanded={rest.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, unread)}>{says}</button>
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, rest, |doc, at| not(doc, at, nova, read, numbers))}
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
