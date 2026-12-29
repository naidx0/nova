//! The person's bookmarks where one finds them: the star in the address line, a list on a new tab, and for those who want it
//! a bar under the address. They lie with the places where the person was (`known`), each in its folder.

use std::collections::HashSet;

use nova_model::ThingId;
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};

use super::brings::keeps;
use super::fresh::{self, leads, row};
use super::hits::{Hit, Is, named};
use super::known::Visit;
use super::{goes, icon, marked, marks, page, seen, web};
use crate::areas::Area;
use crate::float::{self, Under};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{Press, choice, ends, item, opens, press};
use crate::start::Icon;

/// So many without a folder show on a new tab before one asks for all.
const LOOSE: usize = 6;
/// So many stand in one menu.
const MENU: usize = 60;
#[cfg(test)]
const BAR: &str = "bookmarks-bar";

/// The folders that are open on a new tab. One without a name is for all that lie in none.
#[derive(Default)]
pub(super) struct Opened(HashSet<String>);

fn star_id(thing: ThingId) -> String {
    format!("star-{thing}")
}

fn hit(it: &Visit) -> Hit {
    Hit { is: Is::Known, address: it.address.clone(), name: named(&it.title, &it.address) }
}

/// In the line of a page that plays something, or that was silenced.
pub(super) fn sound(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    ui!(retain doc, at =>
        <span class="page-star">
            if let Some(silent) = super::silent(nova, thing) {
                <button class="icon page-sound" title={super::sounds(silent)} aria-label={super::sounds(silent)}
                    on:click={press(move |n| super::silence(n, thing, !silent))}><i:{if silent { Icon::Silent } else { Icon::Sound }}/></button>
            }
        </span>
    )
}

/// In the line of a page of the web. A press marks it, and on one that is marked it asks what to do with the bookmark.
pub(super) fn star(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let is = marked(nova, thing);
    let says = if is == Some(true) { "Bookmarked" } else { "Bookmark it" };
    ui!(retain doc, at =>
        <span class="page-star">
            if let Some(is) = is {
                <button id={star_id(thing)} class="icon" class:starred={is} title={says} aria-label={says} aria-pressed={is.to_string()}
                    on:click={press(move |n| if is { asks(n, thing) } else {
                        marks(n, thing, true);
                        n.tell("It is under Bookmarks on a new tab.");
                    })}><i:{if is { Icon::Starred } else { Icon::Star }}/></button>
            }
        </span>
    )
}

fn asks(nova: &mut Nova, thing: ThingId) {
    if let Some(address) = page(nova, thing).map(|it| it.address.clone()) {
        change(nova, address, Under::Node(star_id(thing)));
    }
}

/// What can be done with one of them.
fn change(nova: &mut Nova, address: String, at: Under) {
    let known = &seen(nova).known;
    let Some(is) = known.folder(&address).map(str::to_owned) else { return };
    let into = |folder: String, name: &str| {
        let (address, on) = (address.clone(), folder == is);
        choice(name.to_owned(), on, move |n| puts(n, &address, &folder))
    };
    let folders: Vec<String> = known.marked().take(MENU).map(|it| it.0.to_owned()).collect();
    let mut all = vec![into(String::new(), "In no folder")];
    all.extend(folders.iter().map(|it| into(it.clone(), it)));
    let (new, gone, under) = (address.clone(), address.clone(), at.clone());
    all.push(item(Icon::Plus, "New folder", move |n| {
        n.sheet(under.clone(), "New folder", {
            let address = new.clone();
            move |_, at, _| Box::new(Names { at, address: address.clone() })
        });
        n.focus_on(NAMES, Some(0));
    }));
    all.push(MenuItem::separator());
    all.push(item(Icon::Starred, "Remove the bookmark", move |n| {
        let files = web(n).known.marks(&gone, "", false);
        keeps(n, files);
    }));
    nova.menu(at, "What to do with the bookmark", all);
}

fn puts(nova: &mut Nova, address: &str, folder: &str) {
    let files = web(nova).known.puts(address, folder.trim());
    keeps(nova, files);
}

const NAMES: &str = "bookmark-folder";

/// The name of a new folder.
struct Names {
    at: NodeId,
    address: String,
}

impl Area for Names {
    fn draw(&mut self, doc: &mut Document, _: &Nova, _: &News) {
        let address = self.address.clone();
        ui!(retain doc, self.at =>
            <div class="renames"><input id={NAMES} class="naming" aria-label="Name of the folder" placeholder="Name of the folder"
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    let address = address.clone();
                    ends(doc, ev, move |n, name| {
                        name.filter(|it| !it.trim().is_empty()).into_iter().for_each(|name| puts(n, &address, &name));
                        n.shut();
                    });
                }}/></div>
        );
    }
}

/// On a new tab: the folders, and those that lie in none.
pub fn list(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let web = seen(nova);
    let known = &web.known;
    let loose = known.within("").count();
    let opened = &web.opened.0;
    let most = if opened.contains("") { loose } else { LOOSE };
    let goes = move |hit: Hit| opens(move |n: &mut Nova| fresh::takes(n, thing, hit.clone()));
    ui!(retain doc, at =>
        <div class="bookmarks">
            if super::brings::first(nova) && crate::first::minute(nova, thing).is_none() { {|doc: &mut Document, at| super::brings::line(doc, at, nova)} }
            if known.has_marks() {
                <div class="lasts" role="group" aria-label="Bookmarks">
                    <h3 class="head">"Bookmarks"</h3>
                    for (folder, many) in known.marked(), key = folder.to_string() {
                        <div>
                            {|doc: &mut Document, at| line(doc, at, folder, many, opened.contains(folder))}
                            if opened.contains(folder) {
                                <div class="bookmarks-in">
                                    for it in known.within(folder).map(hit), key = it.address.clone() { <div>{|doc: &mut Document, at| one(doc, at, nova, &it, goes(it.clone()))}</div> }
                                </div>
                            }
                        </div>
                    }
                    for it in known.within("").take(most).map(hit), key = it.address.clone() {
                        <div>{|doc: &mut Document, at| one(doc, at, nova, &it, goes(it.clone()))}</div>
                    }
                    if loose > most { <button class="act bare bookmarks-all" on:click={press(|n| turns(n, String::new()))}>{format!("{} more", loose - most)}</button> }
                </div>
            }
        </div>
    )
}

fn turns(nova: &mut Nova, folder: String) {
    let opened = &mut web(nova).opened.0;
    if !opened.remove(&folder) {
        opened.insert(folder);
    }
}

fn line(doc: &mut Document, at: NodeId, folder: &str, many: usize, open: bool) -> NodeId {
    let name = folder.to_owned();
    let icon = if open { Icon::ChevronDown12 } else { Icon::Folder };
    leads(
        doc,
        at,
        false,
        |doc, at| ui!(retain doc, at => <span class="goes-picture"><i:{icon}/></span>),
        [folder, ""],
        super::End::says(&many.to_string()),
        press(move |n| turns(n, name.clone())),
    )
}

/// The right button has what can be done with it.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, hit: &Hit, does: Press) -> NodeId {
    let address = hit.address.clone();
    ui!(retain doc, at =>
        <div on:pointerup={move |doc: &mut Document, ev: &mut Event| asked(doc, ev, &address)}>{|doc: &mut Document, at| row(doc, at, nova, hit, false, "", does)}</div>
    )
}

/// Not when it goes down: that brings the pane to the front, which closes every menu.
fn asked(doc: &mut Document, ev: &mut Event, address: &str) {
    if ev.button == PointerButton::Secondary {
        let address = address.to_owned();
        ev.stop();
        float::asks(doc, ev, move |n, at| change(n, address, at));
    }
}

/// Whether the bar stands under the address of this page.
pub(super) fn has_bar(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.has_marks_bar() && page(nova, thing).is_some_and(|it| it.mine) && seen(nova).known.has_marks()
}

/// Under the address: first the folders, then what lies in none, as many as there is room for. At its end stand all.
pub(super) fn bar(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let known = &seen(nova).known;
    let folders: Vec<String> = known.marked().map(|it| it.0.to_owned()).collect();
    let all_id = format!("bookmarks-{thing}");
    ui!(retain doc, at =>
        <div class="page-bar" role="group" aria-label="Bookmarks">
            <div class="page-bar-in">
                for (i, name) in folders.iter().enumerate(), key = name.clone() {
                    <button id={format!("bookmarks-{thing}-{i}")} class="act bare page-mark" aria-haspopup="menu" on:click={press({ let name = name.clone(); move |n| within(n, thing, &name, Under::Node(format!("bookmarks-{thing}-{i}"))) })}>
                        <i:folder/><span class="fades">{name}</span>
                    </button>
                }
                for it in known.within("").take(MENU).map(hit), key = it.address.clone() {
                    <div>{|doc: &mut Document, at| chip(doc, at, nova, thing, &it)}</div>
                }
            </div>
            <button id={all_id.clone()} class="icon" aria-haspopup="menu" title="All bookmarks" aria-label="All bookmarks" on:click={press(move |n| everything(n, thing, Under::Node(all_id.clone())))}><i:{Icon::ChevronDown12}/></button>
        </div>
    )
}

fn chip(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, hit: &Hit) -> NodeId {
    let known = seen(nova).known.icon(&hit.address);
    let mut place = NodeId::default();
    let (to, address) = (hit.clone(), hit.address.clone());
    let node = ui!(retain doc, at =>
        <button class="act bare page-mark" title={format!("{}\n{}", hit.name, hit.address)} on:click={opens(move |n| goes(n, thing, to.address.clone(), to.name.clone()))}
            on:pointerup={move |doc: &mut Document, ev: &mut Event| asked(doc, ev, &address)}>
            if known.is_some() { <i ref={&mut place} class="site-icon"></i> } else { <i:{Icon::Globe}/> }
            <span class="fades">{&hit.name}</span>
        </button>
    );
    if let Some(known) = known {
        icon::shows(doc, place, known);
    }
    node
}

fn lines(nova: &Nova, thing: ThingId, folder: &str) -> Vec<MenuItem> {
    let one =
        |it: Hit| item(Icon::Globe, it.name.clone(), move |n| goes(n, thing, it.address.clone(), it.name.clone()));
    seen(nova).known.within(folder).take(MENU).map(|it| one(hit(it))).collect()
}

fn within(nova: &mut Nova, thing: ThingId, folder: &str, at: Under) {
    let all = lines(nova, thing, folder);
    nova.menu(at, "Bookmarks", all);
}

fn everything(nova: &mut Nova, thing: ThingId, at: Under) {
    let folders: Vec<String> = seen(nova).known.marked().take(MENU).map(|it| it.0.to_owned()).collect();
    let folder = |name: String| {
        let under = at.clone();
        item(Icon::Folder, name.clone(), move |n| within(n, thing, &name, under.clone()))
    };
    let mut all: Vec<_> = folders.into_iter().map(folder).collect();
    all.extend(lines(nova, thing, ""));
    nova.menu(at, "All bookmarks", all);
}

#[cfg(test)]
mod tests;
