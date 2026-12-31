//! What was read for an answer that names a source. In the answer stands nothing of it: its last line says how many pages it
//! was, and a statement shows its number while one points at it. One press on the pages lists them under that line, and the
//! numbers stand in the words as long.

use nova_desk::{Pages, RowId, sources};
use nova_model::{
    ThingId,
    sources::{Page, Read},
};
use stencil_ui::{Document, Event, EventKind, NodeId, Tag, TextPos, ui};

use super::rows::unfold;
use crate::nova::Nova;
use crate::start::Icon;

/// One site after the other, each once, by the address of its first page. Those whose sign is known come first, and of all
/// others there is one, for they look the same.
fn sites<'a>(nova: &Nova, read: &'a Read) -> Vec<&'a str> {
    let mut all: Vec<&Page> = vec![];
    for it in sources::list(read) {
        if all.iter().all(|was| was.host() != it.page.host()) {
            all.push(it.page);
        }
    }
    let known: Vec<_> = all.iter().filter(|it| crate::pages::has_sign(nova, &it.address)).collect();
    let (all, most) = if known.is_empty() { (all.iter().collect(), 1) } else { (known, 3) };
    all.into_iter().take(most).map(|it| &*it.address).collect()
}

/// The sign of a site, or what stands for any.
fn sign(doc: &mut Document, at: NodeId, nova: &Nova, url: &str) -> NodeId {
    let node = ui!(retain doc, at => <i class="read-sign" aria-hidden="true"></i>);
    if !crate::pages::shows_sign(doc, nova, node, url) && doc.children(node).is_empty() {
        ui!(retain doc, node => <i:{Icon::Globe}/>);
    }
    node
}

/// In the line under an answer: "3 pages, 2 disagree".
pub fn pages(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: Pages) -> NodeId {
    let (read, id) = (it.read, it.id);
    let open = nova.desk.shows_sources(thing, id.item);
    ui!(retain doc, at =>
        <button class="act bare read-pages" aria-expanded={open.to_string()} aria-label={sources::pages_read(read)}
            on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="read-signs">for url in sites(nova, read), key = url.to_owned() { <span>{|doc: &mut Document, at| sign(doc, at, nova, url)}</span> }</span>
            {sources::pages_read(read)}
        </button>
    )
}

/// Where all of it is, when it is of, how it was read, and what has its text from it. For the pointer.
fn more(read: &Read, page: &Page, copies: &[&Page]) -> String {
    let on = page.on.as_ref().map(|it| format!("on {it}"));
    let signed = page.signed.then(|| "with a sign-in".to_owned());
    let before = read.before.contains(&page.n).then(|| "read before".to_owned());
    let how: Vec<_> = [sources::day(&page.dated), on, signed, before].into_iter().flatten().collect();
    let copies = copies.iter().map(|it| format!("Same text: {}", it.address));
    let how = Some(how.join(", ")).filter(|it| !it.is_empty());
    std::iter::once(page.address.clone()).chain(how).chain(copies).collect::<Vec<_>>().join("\n")
}

/// Its sign, its title, its site. Beside one that says the opposite stands that and its day: Nova does not know which is right.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, read: &Read, it: &sources::Source) -> NodeId {
    let (page, name) = (it.page, sources::page_called(it.page));
    let against = it.against.then(|| sources::against(page));
    let (says, day) = against.as_deref().and_then(|it| it.split_once(", ")).unwrap_or_default();
    ui!(retain doc, at =>
        <button class="act bare read-line read-one" data-go={&page.address} title={more(read, page, &it.copies)} aria-label={format!("Source {}, {}", page.n, sources::is_called(read, page))}>
            {|doc: &mut Document, at| sign(doc, at, nova, &page.address)}
            <span class="read-name fades">{name}</span>
            <span class="read-n" aria-hidden="true">{page.n.to_string()}</span>
            <span class="read-site fades">{page.host()}</span>
            if it.against { <span class="read-against">{says}<span class="read-day">", "{day}</span></span> }
        </button>
    )
}

/// What could not be read and why, and what Nova did not see.
fn not(doc: &mut Document, at: NodeId, read: &Read) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (i, (it, why)) in read.unread().enumerate(), key = i {
                <button class="act bare read-line read-no" data-go={&it.address} title={&it.address}>
                    <span class="read-name fades">{sources::bare(&it.address)}</span><span class="read-site">{why.words()}</span>
                </button>
            }
            for (i, it) in read.own.what.iter().enumerate(), key = i { <p class="read-own fades" title={it}>{it}</p> }
        </div>
    )
}

fn all(doc: &mut Document, at: NodeId, nova: &Nova, (thing, id): (ThingId, RowId), read: &Read, rest: bool) -> NodeId {
    let unread = RowId { part: nova_desk::Part::Unread, ..id };
    ui!(retain doc, at =>
        <div class="read-all scrolls">
            for it in sources::list(read), key = it.page.n { <div>{|doc: &mut Document, at| one(doc, at, nova, read, &it)}</div> }
            if let Some(says) = sources::rest(read) {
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

/// The words that hold these numbers, and the numbers that stand together in them.
struct Told(Vec<Vec<NodeId>>);

/// Each number of this row says what it leads to, and lies behind the last word of its statement.
pub fn stand(doc: &mut Document, nova: &Nova, thing: ThingId, row: NodeId, item: nova_model::ItemId) {
    let all = doc.query_all_in(row, ".cites").unwrap_or_default();
    doc.toggle_class(row, "shows-sources", !all.is_empty() && nova.desk.shows_sources(thing, item));
    let read = nova.desk.read_for(thing, item);
    let mut blocks: Vec<(NodeId, Vec<NodeId>)> = vec![];
    for at in all {
        if let Some(page) = read
            .zip(doc.attr(at, "data-n").and_then(|it| it.text()?.parse().ok()))
            .and_then(|(read, n)| Some((read, read.page(n)?)))
            && page.1.no.is_none()
        {
            doc.set_attr(at, "aria-label", format!("Source {}, {}", page.1.n, sources::is_called(page.0, page.1)));
        }
        let block =
            std::iter::successors(doc.parent(at), |it| doc.parent(*it)).find(|it| is_block(doc, *it)).unwrap_or(row);
        match blocks.last_mut().filter(|it| it.0 == block) {
            Some(it) => it.1.push(at),
            None => blocks.push((block, vec![at])),
        }
    }
    for (block, all) in blocks {
        let mut told: Vec<Vec<NodeId>> = vec![];
        let (mut words, mut was) = (vec![], None);
        parts(doc, block, &mut words);
        for part in words {
            match part {
                Part::Number(at) if all.contains(&at) => {
                    if was.is_none() {
                        told.push(vec![])
                    }
                    told.last_mut().into_iter().for_each(|it| it.push(at));
                    was = Some(at);
                }
                Part::Words(_, it) if !it.is_empty() => was = None,
                _ => {}
            }
        }
        doc.add_class(block, "cites-in");
        doc.set_state(block, Told(told));
        doc.observe_size(block, |doc, block, _| lies(doc, block));
    }
}

fn is_block(doc: &Document, at: NodeId) -> bool {
    doc.has_class(at, "li-t")
        || !matches!(doc.node(at).tag(), Some(Tag::Span | Tag::A | Tag::Strong | Tag::Em | Tag::Code | Tag::Del))
}

enum Part {
    Words(NodeId, String),
    Number(NodeId),
    /// Something else stands there.
    Ends,
}

/// What stands in these words, one after the other.
fn parts(doc: &Document, at: NodeId, all: &mut Vec<Part>) {
    for it in doc.children(at).to_vec() {
        if doc.node(it).is_text() {
            all.push(Part::Words(it, doc.text_content(it)));
        } else if doc.has_class(it, "cites") {
            all.push(Part::Number(it));
        } else if is_block(doc, it) {
            all.push(Part::Ends);
        } else {
            parts(doc, it, all);
        }
    }
}

/// Numbers have no room in the line, so this says where they lie: behind the word before them, one beside the other.
fn lies(doc: &mut Document, block: NodeId) {
    let Some(told) = doc.state::<Told>(block).map(|it| it.0.clone()) else { return };
    let mut words = vec![];
    parts(doc, block, &mut words);
    let from = doc.rect(block).raw();
    for all in told {
        let Some(at) = words.iter().position(|it| matches!(it, Part::Number(it) if *it == all[0])) else { continue };
        let before = words[..at].iter().rev().find_map(|it| match it {
            Part::Words(node, it) if !it.is_empty() => Some((*node, it.len())),
            _ => None,
        });
        let behind =
            || words[at..].iter().find_map(|it| if let Part::Words(node, _) = it { Some((*node, 0)) } else { None });
        let caret = before.or_else(behind).and_then(|(node, at)| doc.caret_rect(TextPos::new(doc, node, at)));
        let Some(caret) = caret else { continue };
        let (mut left, larger) = (caret.x - from.x, doc.current_zoom(block));
        for it in all {
            doc.style(it)
                .var("--left", &format!("{}px", left / larger))
                .var("--top", &format!("{}px", (caret.y - from.y) / larger));
            left += doc.rect(it).raw().w;
        }
    }
}

/// The numbers of what the pointer says.
struct Shows(Vec<NodeId>);

fn shows(doc: &mut Document, scroll: NodeId, now: Vec<NodeId>) {
    if doc.state::<Shows>(scroll).map_or(now.is_empty(), |it| it.0 == now) {
        return;
    }
    let was = doc.take_state::<Shows>(scroll).map(|it| it.0).unwrap_or_default();
    was.into_iter().filter(|it| !now.contains(it)).for_each(|it| doc.remove_class(it, "shows"));
    now.iter().for_each(|it| doc.add_class(*it, "shows"));
    doc.set_state(scroll, Shows(now));
}

pub fn listen(doc: &mut Document, scroll: NodeId) {
    doc.on_capture_event(scroll, EventKind::PointerMove, move |doc, ev| {
        let now = pointed(doc, ev.target, ev.x, ev.y).unwrap_or_default();
        shows(doc, scroll, now);
    });
    doc.on_event(scroll, EventKind::PointerLeave, move |doc, _| shows(doc, scroll, vec![]));
}

/// The numbers of the statement under the pointer.
fn pointed(doc: &Document, target: NodeId, x: f32, y: f32) -> Option<Vec<NodeId>> {
    let block = doc.closest(target, ".cites-in")?;
    let told = &doc.state::<Told>(block)?.0;
    if let Some(at) = doc.closest(target, ".cites") {
        return told.iter().find(|it| it.contains(&at)).cloned();
    }
    let at = doc.text_position_at(stencil_ui::gfx::Vec2::new(x, y))?;
    let (mut all, mut words, mut marks, mut place) = (vec![], String::new(), vec![], None);
    parts(doc, block, &mut all);
    for part in all {
        match part {
            Part::Words(node, it) => {
                if node == at.node {
                    place = Some(words.len() + at.offset);
                }
                words += &it;
            }
            Part::Number(it) if told.iter().any(|all| all[0] == it) => marks.push(words.len()),
            Part::Number(_) => {}
            Part::Ends => words.push('\n'),
        }
    }
    told.get(sources::statement(&words, &marks, place?)?).cloned()
}

/// What the pointer reads on the number of a source.
pub fn card(nova: &Nova, thing: ThingId, n: u32) -> Option<String> {
    let page = nova.desk.source(thing, n)?;
    let day = sources::day(&page.dated).map(|it| format!(", {it}")).unwrap_or_default();
    Some(format!("{}\n{}{day}", sources::page_called(page), page.host()))
}
