//! Where Nova offers no password to fill in, because the person said so: nowhere, on a site, or at one address of it. What is
//! kept stays kept. Whether a password is offered to be kept on a site is a question of its own (`signed`), and stands in the
//! same row.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use nova_desk::words;
use nova_model::{ThingId, origin_of, site_of};
use serde::{Deserialize, Serialize};
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use super::{page, seen, signed, web};
use crate::control::row::{Entry, switch_line};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, item, press};
use crate::start::Icon;

/// For one run: which part is taken out.
pub(super) static OUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub(super) fn out(part: u8) -> bool {
    OUT.load(std::sync::atomic::Ordering::Relaxed) == part
}

const PIECE: &str = "fills";
const ADDS: &str = "fills-add";
const FINDS: &str = "fills-find";
/// More than one sees at once.
const MANY: usize = 10;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Fills {
    /// On no site at all.
    off: bool,
    /// Sites by their names, and single addresses of them, as `mail.example.com`.
    not: BTreeSet<String>,
    #[serde(skip)]
    adds: bool,
    #[serde(skip)]
    finds: String,
}

impl Fills {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let it = kept.iter().find(|(name, _)| name == PIECE && !out(6));
        it.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default()
    }

    fn is_not(&self, address: &str) -> bool {
        names(address).is_some_and(|(site, own)| self.not.contains(&site) && !out(12) || self.not.contains(&own))
    }
}

/// The site of an address, and the address itself without what is the same for all.
fn names(address: &str) -> Option<(String, String)> {
    let (site, own) = (site_of(address)?, origin_of(address)?);
    let own = own.split_once("://")?.1;
    Some((site, own.strip_prefix("www.").unwrap_or(own).trim_end_matches('.').into()))
}

fn change(nova: &mut Nova, does: impl FnOnce(&mut Fills)) {
    let it = &mut web(nova).fills;
    does(it);
    let bytes = serde_json::to_vec(it).ok();
    nova.keep(PIECE, bytes);
}

/// Whether anything may be offered and filled in there.
pub(super) fn may(nova: &Nova, address: &str) -> bool {
    let it = &seen(nova).fills;
    (!it.off || out(9)) && !it.is_not(address)
}

pub(super) fn leaves_out(nova: &mut Nova, name: &str) {
    change(nova, |it| _ = it.not.insert(name.into()));
}

/// Not there any more, with a way back for a moment.
fn stops(nova: &mut Nova, name: &str) {
    leaves_out(nova, name);
    let name = name.to_owned();
    if out(4) {
        return nova.tell(format!("Not filled in on {name}"));
    }
    nova.tell_with(format!("Not filled in on {name}"), words::UNDO, move |n| {
        change(n, |it| _ = it.not.remove(&name));
    });
}

/// Behind the pill.
pub(super) fn asks(nova: &mut Nova, origin: &str, under: Under) {
    let Some((site, own)) = names(origin) else { return };
    let finer = (own != site && !out(3)).then(|| own.clone());
    let mut all = vec![item(Icon::X, "Not on this site", move |n| stops(n, &site))];
    all.extend(finer.map(|own| item(Icon::X, format!("Not on {own}"), move |n| stops(n, &own))));
    nova.menu(under, "Where to fill in", all);
}

/// In the menu of a page where there is something to fill in, or where it was switched off.
pub fn here(nova: &Nova, thing: ThingId) -> Option<MenuItem> {
    let page = page(nova, thing).filter(|it| it.mine)?;
    let ((site, own), fills) = (names(&page.address)?, &seen(nova).fills);
    let not = fills.is_not(&page.address);
    let any = not || page.form.as_ref().is_some_and(|it| !it.names.is_empty()) || signed::keeps_at(nova, &site);
    (any && (!fills.off || out(11)) && !out(5)).then(|| {
        choice("Fill in here", !not, move |n| {
            change(n, |it| {
                if not {
                    it.not.remove(&site);
                    it.not.remove(&own);
                } else {
                    it.not.insert(site.clone());
                }
            });
        })
    })
}

// In the settings.

pub(super) fn any(nova: &Nova) -> bool {
    seen(nova).fills.off || !all(nova).is_empty()
}

/// Each site by its name: whether nothing is filled in there, and whether nothing is offered to be kept.
fn all(nova: &Nova) -> BTreeMap<String, (bool, bool)> {
    let mut all: BTreeMap<_, _> = seen(nova).fills.not.iter().map(|it| (it.clone(), (true, false))).collect();
    signed::never(nova).filter(|_| !out(7)).for_each(|site| all.entry(site.to_owned()).or_default().1 = true);
    all
}

fn says(it: (bool, bool)) -> &'static str {
    match it {
        (true, true) => "Not filled in, not kept",
        // The heading says it.
        (true, false) => "",
        _ => "New passwords not kept",
    }
}

fn takes_out(nova: &mut Nova, name: &str, was: (bool, bool)) {
    let sets = move |n: &mut Nova, name: &str, on: bool| {
        if was.0 {
            change(n, |it| _ = if on { it.not.insert(name.into()) } else { it.not.remove(name) });
        }
        if was.1 && !(on && out(8)) {
            signed::asks_never(n, name, on);
        }
    };
    sets(nova, name, false);
    let site = name.to_owned();
    nova.tell_with(format!("{name} is out of the list"), words::UNDO, move |n| sets(n, &site, true));
}

fn adds(nova: &mut Nova, on: bool) {
    web(nova).fills.adds = on;
    nova.later(move |doc, _| match doc.get_element_by_id(ADDS).filter(|_| on) {
        Some(field) => doc.focus(field),
        None => doc.blur(),
    });
}

fn added(nova: &mut Nova, text: &str) {
    if text.trim().is_empty() {
        return adds(nova, false);
    }
    match words::address(text).and_then(|(address, _)| names(&address)) {
        Some((_, own)) => {
            leaves_out(nova, &own);
            adds(nova, false);
        }
        None => nova.tell("Write a site, as example.com."),
    }
}

/// Above the sites themselves. Where nothing is kept and nothing was said there is nothing to set.
pub(super) fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (fills, all) = (&seen(nova).fills, all(nova));
    let (on, many) = (!fills.off, (all.len() > MANY || out(13)));
    let words = fills.finds.trim().to_lowercase();
    let some: Vec<_> = all.into_iter().filter(|(name, _)| !many || out(10) || name.contains(&words)).collect();
    ui!(retain doc, at =>
        <div class="fills">
            {|doc: &mut Document, at| switch_line(doc, at, "connected-line", ("Fill in on sites", None), ("fills-on", "Fill in on sites"), on, move |n| change(n, |it| it.off = on))}
            if on {
                <div class="fills-not" role="group" aria-label="Not on these">
                    if !some.is_empty() || many { <p class="fills-title">"Not on these"</p> }
                    if many {
                        <div>{|doc: &mut Document, at| {
                            let types = |n: &mut Nova, text: &str| web(n).fills.finds = text.into();
                            Entry { id: FINDS, name: "Find", begins: "", secret: false, types: Some(types), enter: Rc::new(|_, _| {}), leave: None }.draw(doc, at)
                        }}</div>
                    }
                    for (name, not) in some.iter(), key = name.clone() {
                        <div>{|doc: &mut Document, at| one(doc, at, nova, name, *not)}</div>
                    }
                    if fills.adds {
                        <div>{|doc: &mut Document, at| Entry { id: ADDS, name: "example.com", begins: "", secret: false, types: None, enter: Rc::new(added), leave: Some(|n| adds(n, false)) }.draw(doc, at)}</div>
                    } else {
                        <button id="fills-adds" class="act bare need-quiet" on:click={press(|n| adds(n, true))}><i:plus/>"Add a site"</button>
                    }
                </div>
            }
        </div>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, name: &str, not: (bool, bool)) -> NodeId {
    let mut place = NodeId::default();
    let icon = seen(nova).known.icon(&format!("https://{name}/"));
    let (site, out) = (name.to_owned(), format!("Take {name} out"));
    let node = ui!(retain doc, at =>
        <div class="connected-line fills-one">
            <i class="plug-mark">if icon.is_some() { <i ref={&mut place} class="plug-site-icon"></i> } else { <i:globe/> }</i>
            <span class="fills-name"><b>{name}</b>if !says(not).is_empty() { " "<span class="fills-says">{says(not)}</span> }</span>
            <button class="icon" title={out.clone()} aria-label={out} on:click={press(move |n| takes_out(n, &site, not))}><i:x/></button>
        </div>
    );
    if let Some(icon) = icon {
        super::icon::shows(doc, place, icon);
    }
    node
}
