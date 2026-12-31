//! Under the box of a new tab: one row of pictures, the bookmarks that the person made in Nova and then the sites where they
//! were last in it, the newest first. Of what another browser knew only bookmarks stand here,
//! behind all that, while there is room. What stands here, and which of them do not, the person says.

use std::collections::{BTreeSet, HashSet};

use nova_model::ThingId;
use serde::{Deserialize, Serialize};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};

use super::hits::{Hit, Is, named};
use super::known::{Visit, bare, site};
use super::{brings, fresh, icon, kept, near, seen, web};
use crate::float::{self, Under};
use crate::nova::Nova;
use crate::press::{choice, item, opens, press, soon};
use crate::start::Icon;

const PIECE: &str = "new-tab";
/// So many stand there, and so many of them are bookmarks while there are enough of the others.
const MOST: usize = 10;
const MARKS: usize = 6;
/// A smaller picture than this, or one with hardly a dot in it, is none.
const LEAST: u32 = 16;
const DOTS: usize = 20;

/// What does not stand on a new tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Without {
    bookmarks: bool,
    sites: bool,
    sessions: bool,
    /// Sites by their names, and bookmarks by their addresses.
    these: BTreeSet<String>,
}

impl Without {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let it = kept.iter().find(|(name, _)| name == PIECE);
        it.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default()
    }
}

fn change(nova: &mut Nova, does: impl FnOnce(&mut Without)) {
    let it = &mut web(nova).without;
    does(it);
    let bytes = serde_json::to_vec(it).ok();
    nova.keep(PIECE, bytes);
}

/// The sessions stand under the box of a new tab.
pub fn has_sessions(nova: &Nova) -> bool {
    !seen(nova).without.sessions
}

fn hit(it: &Visit, name: String) -> Hit {
    Hit { is: Is::Known, address: it.address.clone(), name }
}

/// The bookmarks of theirs used most, by their names, and the sites that are not among them. A bookmark that came over and
/// was never opened here has no picture yet: it only takes a place that is left.
fn all(nova: &Nova) -> Vec<Hit> {
    let (known, without) = (&seen(nova).known, &seen(nova).without);
    let hidden = |it: &str| without.these.contains(it);
    // What was looked for is offered nowhere.
    let fits = |it: &&Visit| !hidden(it.site()) && !nova.desk.looked_for(&it.address);
    let last: Vec<_> = if without.sites { vec![] } else { known.recent().filter(fits).take(2 * MOST).collect() };
    let all = if without.bookmarks { vec![] } else { known.marked_like("", crate::nova::now(), usize::MAX) };
    let (mut marks, mut came): (Vec<_>, Vec<_>) =
        all.into_iter().filter(|it| !hidden(&it.address)).partition(|it| known.is_theirs(it));
    let of = |all: &[&Visit]| all.iter().map(|it| it.site().to_owned()).collect::<HashSet<_>>();
    // A site keeps its place only when no bookmark of it is sure to stand here.
    let mut there = of(&marks[..marks.len().min(MARKS)]);
    let others = last.iter().filter(|it| !there.contains(it.site())).count();
    marks.truncate(MOST - others.min(MOST - MARKS));
    there = of(&marks);
    let last: Vec<_> = last.into_iter().filter(|it| !there.contains(it.site())).collect();
    // What only takes a place that is left repeats no site, and brings none back that is hidden.
    there.extend(of(&last));
    came.retain(|it| !hidden(it.site()) && there.insert(it.site().to_owned()));
    came.truncate(MOST);
    for some in [&mut marks, &mut came] {
        some.sort_by_cached_key(|it| named(&it.title, &it.address).to_lowercase());
    }
    let mark = |it: &&Visit| hit(it, named(&it.title, &it.address));
    let last = last.iter().map(|it| hit(it, it.site().to_owned()));
    marks.iter().map(mark).chain(last).chain(came.iter().map(mark)).take(MOST).collect()
}

/// Its own picture, when one can make out something on it.
fn good<'a>(nova: &'a Nova, address: &str) -> Option<&'a super::Pixels> {
    seen(nova).known.icon(address).filter(|it| {
        let dots = it.0.bytes.as_chunks::<4>().0;
        let there = dots.iter().filter(|dot| dot[3] > 127).count();
        it.0.width >= LEAST && it.0.height >= LEAST && there * DOTS >= dots.len()
    })
}

fn letter(address: &str) -> String {
    let first = site(address).chars().find(|it| it.is_alphanumeric());
    first.map_or_else(|| "?".into(), |it| it.to_uppercase().collect())
}

pub(super) fn has_any(nova: &Nova) -> bool {
    !all(nova).is_empty()
}

/// `side`: beside a talk, where nothing is offered but them.
pub fn row(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, side: bool) -> NodeId {
    let all = all(nova);
    // Who has one beside another is not setting up Nova.
    let alone = nova.desk.tab().is_none_or(|it| it.panes().len() == 1);
    let begins = !side && alone && brings::first(nova) && crate::first::minute(nova, thing).is_none();
    let adds = (!side && alone && !super::begins(nova, thing)).then(|| nova.desk.takes_more(thing)).flatten();
    // Without any there is nothing to choose from, unless that is what was chosen.
    let row = (!all.is_empty() || seen(nova).without != Without::default()) && !super::set_up::holds_sites(nova);
    let more = format!("sites-more-{thing}");
    ui!(retain doc, at =>
        <div class="sites">
            if row {
                <div class="sites-row" role="group" aria-label="Bookmarks and recent sites">
                    for it in all.iter(), key = it.address.clone() { <div class="site-one">{|doc: &mut Document, at| one(doc, at, nova, thing, it)}</div> }
                    <span class="sites-end"><button id={more.clone()} class="icon sites-more" title="What stands here" aria-label="What stands here" aria-haspopup="menu"
                        on:click={press(move |n| chooses(n, thing, Under::Node(more.clone())))}><i:more-horizontal/></button></span>
                </div>
            }
            if let Some(agent) = adds { {move |doc: &mut Document, at| crate::first::adds(doc, at, agent)} }
            if begins { {|doc: &mut Document, at| brings::line(doc, at, nova)} }
        </div>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, hit: &Hit) -> NodeId {
    let icon = good(nova, &hit.address);
    let mut place = NodeId::default();
    let (to, asked, address) = (hit.clone(), hit.clone(), hit.address.clone());
    let node = ui!(retain doc, at =>
        <button class="site" title={&hit.name} aria-label={&hit.name} on:click={opens(move |n| fresh::takes(n, thing, to.clone()))}
            // One who rests on it goes there next.
            on:pointermove={move |doc: &mut Document, _: &mut Event| { let to = address.clone(); soon(doc, move |n| near(n, &to)) }}
            // Not when it goes down: that brings the pane to the front, which closes every menu.
            on:pointerup={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Secondary {
                ev.stop();
                let it = asked.clone();
                float::asks(doc, ev, move |n, at| asks(n, &it, at));
            }}>
            if icon.is_some() { <i ref={&mut place} class="site-face"></i> } else { <b class="site-letter glass" aria-hidden="true">{letter(&hit.address)}</b> }
        </button>
    );
    if let Some(icon) = icon {
        icon::shows(doc, place, icon);
    }
    node
}

fn asks(nova: &mut Nova, it: &Hit, at: Under) {
    let (hides, marked) = (it.clone(), seen(nova).known.is_marked(&it.address));
    let mut all = vec![item(Icon::X, "Do not show", move |n| hide(n, &hides))];
    if marked {
        let address = it.address.clone();
        all.push(item(Icon::Starred, "Remove the bookmark", move |n| kept::removes(n, &address)));
    }
    nova.menu(at, "What to do with it", all);
}

fn hide(nova: &mut Nova, it: &Hit) {
    // Its site would only take the place of a bookmark.
    let marked = seen(nova).known.is_marked(&it.address);
    let these: Vec<_> =
        [site(&it.address)].into_iter().chain(marked.then_some(&*it.address)).map(str::to_owned).collect();
    let new: Vec<_> = these.into_iter().filter(|it| !seen(nova).without.these.contains(it)).collect();
    change(nova, |without| without.these.extend(new.iter().cloned()));
    nova.tell_with(format!("{} is hidden", it.name), nova_desk::words::UNDO, move |n| {
        change(n, |without| new.iter().for_each(|it| _ = without.these.remove(it)));
    });
}

fn chooses(nova: &mut Nova, thing: ThingId, at: Under) {
    let (known, now) = (&seen(nova).known, seen(nova).without.clone());
    let marks = known.has_marks();
    let mut all = vec![
        choice("Bookmarks", !now.bookmarks, |n| change(n, |it| it.bookmarks = !it.bookmarks)),
        choice("Recent sites", !now.sites, |n| change(n, |it| it.sites = !it.sites)),
        choice("Sessions", !now.sessions, |n| change(n, |it| it.sessions = !it.sessions)),
    ];
    if marks || !now.these.is_empty() {
        all.push(MenuItem::separator());
    }
    if marks {
        let under = at.clone();
        all.push(item(Icon::Star, "All bookmarks", move |n| kept::everything(n, thing, under.clone())));
    }
    if !now.these.is_empty() {
        all.push(item(Icon::Undo, "Show the hidden ones", |n| change(n, |it| it.these.clear())));
    }
    nova.menu(at, "What stands here", all);
}
