//! A press on a link in a talk. The kit only knows how to open those that lead out.

use std::rc::Rc;

use nova_desk::{
    sources::{self, Named},
    words,
};
use nova_model::files::{FileKind, file_path, local};
use nova_model::{Kind, Profile, ThingId, does};
use stencil_ui::{Document, EventKind, Key, NodeId, PointerButton, ui};

use crate::files::{self, kept};
use crate::float::{self, Under};
use crate::gives;
use crate::nova::Nova;
use crate::press::{hand, item, open, soon, taken};
use crate::start::Icon;
use crate::table::Taken;

const FAR: &str = "It opens only on its own computer";

pub fn address(doc: &Document, at: NodeId) -> Option<String> {
    ["data-href", "href", "data-go"].iter().find_map(|name| Some(doc.attr(at, name)?.text()?.into_owned()))
}

/// Behind the address of a helper that is named in the words stands which sign it has.
fn place(doc: &Document, link: NodeId) -> Option<usize> {
    address(doc, link)?.strip_prefix("nova:")?.split_once('?')?.1.parse().ok()
}

fn link(doc: &Document, at: NodeId) -> Option<String> {
    let link = address(doc, doc.closest(at, "[href],[data-href],[data-go]")?)?;
    Some(link.split_once('?').filter(|it| it.0.starts_with("nova:")).map(|it| it.0.to_owned()).unwrap_or(link))
}

/// The site that a link leads to, or the file.
fn leads(to: &str) -> (Option<String>, Option<String>) {
    // A sign or a hover must not look up a file URL on this computer.
    if let Some(path) = file_path(to) {
        return (None, Some(path));
    }
    match words::site(to) {
        Some((url, _)) => file_path(&url).map_or((Some(url), None), |path| (None, Some(path))),
        None if to.starts_with("mailto:") => (Some(to.into()), None),
        None => (None, Some(words::file_link(to).0)),
    }
}

/// Only the signs still waiting for a site, so a word need not search the whole answer.
struct Sites(Vec<(NodeId, String)>);

/// A site one was at has its own sign.
pub fn sites(doc: &mut Document, nova: &Nova, at: NodeId) {
    doc.with_node_state(at, |doc, sites: &mut Sites| {
        sites.0.retain(|(sign, url)| {
            if !doc.contains(*sign) {
                return false;
            }
            #[cfg(test)]
            super::tests::LOOKS.set(super::tests::LOOKS.get() + 1);
            if !crate::pages::shows_sign(doc, nova, *sign, url) {
                return true;
            }
            doc.children(*sign).to_vec().into_iter().for_each(|it| doc.remove(it));
            false
        })
    });
}

/// Where a link leads whose name comes and whose address nobody knows yet: see `words::on_its_way`.
pub const COMES: &str = "#";

/// A link has the sign of what it leads to before its name, once. While it comes there is only the room for it, or its name
/// would step aside for the sign.
pub fn signed(doc: &mut Document, at: NodeId) {
    let Some(to) = link(doc, at) else { return };
    if doc.has_class(at, "link-to") && (to == COMES || !doc.has_class(at, "link-comes")) {
        return;
    }
    doc.add_class(at, "link-to");
    if doc.has_class(at, "link-comes") {
        let sign = doc.children(at)[0];
        doc.remove(sign);
    }
    doc.toggle_class(at, "link-comes", to == COMES);
    if let Some(it) = sources::named(&to) {
        return cites(doc, at, it);
    }
    let first = doc.children(at).first().copied();
    if let Some(what) = to.strip_prefix(words::DID) {
        // It says what was done. Nothing opens, so nobody can press it.
        let icon = match what {
            "page" => Icon::Globe,
            "lacks" => Icon::MessageSquare,
            _ => Icon::GitBranch,
        };
        let sign = ui!(retain doc, at => <span class="link-sign" aria-hidden="true"><i class="link-pic"><i:{icon}/></i></span>);
        doc.insert_before(at, sign, first);
        doc.add_class(at, "did-line");
        return ["data-href", "href", "data-go"].into_iter().for_each(|it| doc.remove_attr(at, it));
    }
    if words::offered(&to).is_some() {
        doc.add_class(at, "offered");
        return doc.set_attr(at, "title", "Put it in the box");
    }
    if let Some(place) = place(doc, at) {
        doc.add_class(at, "helper-named");
        doc.set_attr(at, "title", "Go to its page");
        let sign = crate::signs::who(doc, at, place, false);
        doc.insert_before(at, sign, first);
    }
    if to == COMES {
        let sign = ui!(retain doc, at => <span class="link-sign" aria-hidden="true"><i class="link-pic"/></span>);
        doc.insert_before(at, sign, first);
        return;
    }
    if to.starts_with('#') || to.starts_with("nova:") {
        return;
    }
    // Where only the first part of an address stands, all of it is copied.
    if words::short_address(&to).is_some_and(|it| it == doc.text_content(at)) {
        doc.set_copy_text(at, Some(to.clone().into()));
    }
    let (site, path) = leads(&to);
    let icon = path.map_or(Icon::Globe, |it| if it.ends_with('/') { Icon::Folder } else { files::icon_of(&it) });
    let sign =
        ui!(retain doc, at => <span class="link-sign" aria-hidden="true"><i class="link-pic"><i:{icon}/></i></span>);
    doc.insert_before(at, sign, first);
    if let Some(site) = site
        && let Some(row) = doc.closest(at, ".row-answer")
    {
        let it = (doc.children(sign)[0], site);
        if let Some(sites) = doc.state_mut::<Sites>(row) {
            sites.0.push(it);
        } else {
            doc.set_state(row, Sites(vec![it]));
        }
    }
}

/// The small number of a source: see `sources::stand`. One that leads nowhere says why, and nobody can press it.
fn cites(doc: &mut Document, at: NodeId, it: Named) {
    let n = doc.text_content(at);
    doc.add_class(at, "cites");
    // It is drawn and no word: neither who chooses words nor a table that is sorted by them has it.
    doc.set_attr(at, "data-n", n.clone());
    doc.children(at).to_vec().into_iter().for_each(|it| doc.remove(it));
    let Named::No(why) = it else { return doc.set_attr(at, "tabindex", "0") };
    doc.add_class(at, "cites-not");
    doc.set_attr(at, "aria-label", format!("Source {n}, {why}"));
    doc.set_attr(at, "title", why);
    ["data-href", "href", "data-go"].into_iter().for_each(|it| doc.remove_attr(at, it));
}

/// Where a link leads: the number of a source to its page.
fn whole(nova: &Nova, thing: ThingId, link: String) -> String {
    let Some(Named::Source(n)) = sources::named(&link) else { return link };
    nova.desk.source(thing, n).map_or(link, |it| it.address.clone())
}

/// What the card of a link says: where a file lies and how it begins.
fn card(nova: &Nova, thing: ThingId, to: &str) -> Option<String> {
    if let Some(Named::Source(n)) = sources::named(to) {
        return super::sources::card(nova, thing, n);
    }
    let path = leads(to).1?;
    let there = files::find(nova, thing, &path);
    let begins = there
        .filter(|_| matches!(FileKind::of(&path), FileKind::Text | FileKind::Markdown | FileKind::Table))
        .map(|it| files::read::begins(&it));
    Some([words::short_path(&path)].into_iter().chain(begins.unwrap_or_default()).collect::<Vec<_>>().join("\n"))
}

/// The card is asked for when the pointer comes, and read once.
struct Told;

/// The step under the pointer.
struct Pointed(Option<NodeId>);

pub fn listen(doc: &mut Document, scroll: NodeId, thing: ThingId) {
    super::sources::listen(doc, scroll);
    // The kit presses only what is a button.
    doc.on_event(scroll, EventKind::KeyDown, move |doc, ev| {
        if ev.key == Some(Key::Enter)
            && doc.has_class(ev.target, "cites")
            && let Some(link) = link(doc, ev.target)
        {
            taken(ev);
            open(doc, move |n| {
                let link = whole(n, thing, link);
                follow(n, thing, &link)
            });
        }
    });
    doc.on_capture_event(scroll, EventKind::Click, move |doc, ev| {
        if crate::press::wants_tab(doc)
            && let Some(file) = doc.closest(ev.target, "[data-tab-file]")
            && let Some(path) = doc.attr(file, "data-tab-file").and_then(|it| it.text().map(|it| it.into_owned()))
        {
            taken(ev);
            open(doc, move |n| open_file(n, thing, &path, false));
        } else if let Some(link) = link(doc, ev.target) {
            taken(ev);
            open(doc, move |n| {
                let link = whole(n, thing, link);
                follow(n, thing, &link)
            });
        }
    });
    // What one can read has no tip that says it again: only words that are cut, and what is not to be seen.
    doc.on_capture_event(scroll, EventKind::PointerMove, move |doc, ev| {
        let line = doc.closest(ev.target, ".work-line:not(.job-head)");
        if doc.state::<Pointed>(scroll).is_some_and(|was| was.0 == line) {
            return;
        }
        doc.set_state(scroll, Pointed(line));
        let Some(line) = line else { return };
        let mut says: Vec<_> = doc.query_all_in(line, ".fades").unwrap_or_default();
        says.retain(|it| doc.scroll_size(*it).w > doc.box_size(*it).w + 0.5);
        let more = doc.attr(line, "data-more").and_then(|it| Some(it.text()?.into_owned()));
        let all: Vec<_> = says.into_iter().map(|it| doc.text_content(it)).chain(more).collect();
        if all.is_empty() { doc.remove_attr(line, "title") } else { doc.set_attr(line, "title", all.join("\n")) }
    });
    doc.on_capture_event(scroll, EventKind::PointerMove, move |doc, ev| {
        let Some(at) = doc.closest(ev.target, ".link-to").filter(|it| doc.state::<Told>(*it).is_none()) else { return };
        let Some(to) = link(doc, at) else { return };
        doc.set_state(at, Told);
        soon(doc, move |n| {
            if leads(&to).0.is_some_and(|it| it.starts_with("http")) {
                crate::pages::expects(n);
            }
            if let Some(says) = card(n, thing, &to) {
                n.later(move |doc, _| {
                    if doc.is_attached(at) {
                        doc.set_attr(at, "title", says)
                    }
                });
            }
        });
    });
    // What came out of it is taken by its card or its name under the answer. In the words one marks words.
    doc.on(scroll, EventKind::PointerDown, move |doc, ev| {
        if ev.button == PointerButton::Primary
            && let Some(card) = doc.closest(ev.target, ".made-go, .made-last")
            && let Some(path) = link(doc, card).and_then(|it| leads(&it).1)
        {
            gives::files::takes(doc, ev, card, thing, path);
        }
    });
    doc.on(scroll, EventKind::KeyDown, move |doc, ev| {
        if let Some(card) = doc.closest(ev.target, ".made-go, .made-last")
            && let Some(link) = link(doc, card)
        {
            float::asks_by_keys(doc, ev, card, move |n, at| menu(n, thing, at, link, None));
        }
    });
    doc.on_capture_event(scroll, EventKind::PointerDown, move |doc, ev| {
        if ev.button == PointerButton::Secondary
            && let Some(link) =
                link(doc, ev.target).filter(|it| does::chosen(it).is_none() && words::offered(it).is_none())
        {
            taken(ev);
            let at = Under::Point(ev.x, ev.y);
            let name = doc
                .closest(ev.target, "[data-name]")
                .and_then(|it| Some(doc.attr(it, "data-name")?.text()?.into_owned()));
            hand(doc, move |n| {
                let link = whole(n, thing, link);
                menu(n, thing, at, link, name)
            });
        }
    });
}

/// A thread is gone to, and an address or a file opens in the side of its session.
pub fn follow(nova: &mut Nova, thing: ThingId, link: &str) {
    if does::chosen(link).is_some() {
        return super::names::follow(nova, thing, link);
    }
    if link.starts_with(crate::devices::INVITES) {
        return crate::devices::pressed(nova, link);
    }
    // Somebody who helps this session, by the name in an answer of it.
    let named = Some(link).filter(|it| it.starts_with("nova:")).and_then(|it| nova.desk.named_by(thing, it));
    if let Some(to) = named.filter(|it| nova.desk.thing(*it).is_some_and(|it| it.from == Some(thing))) {
        return crate::helpers::shows(nova, thing, to);
    }
    if let Some(words) = words::offered(link) {
        // The person sends it, and what they were writing stays.
        return nova.act_then_type(|d| d.adds_words(thing, &words));
    }
    let far = !nova.desk.is_here(thing);
    if far && local(link).is_some() {
        return nova.tell(FAR);
    }
    // A file URL can exist on both computers. Only its own computer may resolve it.
    if far && link.starts_with("file://") {
        return open_file(nova, thing, link, false);
    }
    if nova.act(|d| d.follow(thing, link)) {
        return nova.focus_box();
    }
    open_file(nova, thing, link, false);
}

pub(crate) fn open_file(nova: &mut Nova, thing: ThingId, link: &str, alone: bool) {
    if !files::open(nova, thing, link, alone) {
        nova.tell(format!("{} is not there", words::short_path(&words::file_link(link).0)));
    }
}

/// The same as a tab in the row on top, for who wants it there.
fn alone_on_top(nova: &mut Nova, thing: ThingId, link: &str) {
    if link.starts_with("nova:") || !nova.desk.is_here(thing) && local(link).is_some() {
        return follow(nova, thing, link);
    }
    if !nova.desk.is_here(thing) && link.starts_with("file://") {
        return open_file(nova, thing, link, true);
    }
    match words::site(link) {
        Some((url, name)) => {
            nova.act_then_type(|d| d.page_as_tab(thing, Kind::Page { url, profile: Profile::Mine }, &name))
        }
        None => open_file(nova, thing, link, true),
    }
}

/// `name`: of a thing that came out of a turn.
fn menu(nova: &mut Nova, thing: ThingId, at: Under, link: String, name: Option<String>) {
    let out = link.contains("://") && !link.starts_with("file:") || local(&link).is_some();
    let what = if out { link.clone() } else { words::file_link(&link).0 };
    let file = (!out).then(|| link.clone());
    let copies = item(Icon::Copy, if out { "Copy the address" } else { "Copy the path" }, move |n| {
        n.tell(format!("Copied {}", words::short_path(&what)));
        n.copy(what.clone());
    });
    let keeps = name.map(|name| {
        let it = kept::It { url: link.clone(), name };
        let on = kept::of(nova, thing).is_some_and(|was| was.url == it.url);
        item(if on { Icon::Pinned } else { Icon::Pin }, kept::word(on), move |n| kept::turn(n, thing, it.clone()))
    });
    let same = link.clone();
    let opens = [
        item(Icon::ExternalLink, "Open", move |n| follow(n, thing, &link)),
        item(Icon::Plus, "Open as a tab", move |n| alone_on_top(n, thing, &same)),
    ];
    let given = file.and_then(|it| gives::files::Files::of(nova, thing, &it));
    let gives = gives::offers(nova, given.map(|it| Rc::new(it) as Rc<dyn Taken>), at.clone());
    nova.menu(at, "Link", opens.into_iter().chain(gives).chain(keeps).chain([copies]).collect());
}
