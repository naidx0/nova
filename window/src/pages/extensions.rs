//! Extensions of Chrome in the person's own pages. Only the person adds one, switches it or removes it, here in Connections:
//! no message that an agent can send has a word for it, and no page of an agent has one (`nova_pages::extension`).

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use nova_desk::carry::Fits;
use nova_model::carry::{Carried, Carries, Ticked};
use nova_model::{Ms, ThingId};
use nova_pages::extension::{BY_SITE, Extension, OFFERS, Offer, covers, door, sign_in, unpack};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::{Pixels, icon, page, pixels, seen, start, web};
use crate::control::{can, connect, switch};
use crate::float::{self, Ask, Under};
use crate::nova::Nova;
use crate::press::{choice, item, press};
use crate::signs::boxed::{Of, boxed};
use crate::start::Icon;

const PIECE: &str = "extensions";
/// No file that was tried is half as large.
const MOST: u64 = 100 << 20;

#[derive(Default)]
pub(super) struct Extensions {
    /// Whether this computer can run them.
    pub there: bool,
    all: Vec<Extension>,
    /// Their own signs, by their keys.
    signs: HashMap<String, Pixels>,
    /// What is on its way: the name of one of the four, or nothing for a file.
    comes: Option<&'static str>,
    /// How many came until now. Each lies where the one before it lay.
    reads: u32,
    /// The person said yes to these for another computer of theirs, by its road, and whether each is on there. The first one
    /// is on its way while `carries`.
    next: VecDeque<(String, &'static Offer, bool)>,
    carries: bool,
    /// What comes from the web in a test.
    #[cfg(test)]
    pub web: Vec<u8>,
    /// Folders that stand for what the makers have, by the name of each.
    #[cfg(test)]
    pub makers: HashMap<&'static str, PathBuf>,
}

impl Extensions {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let all = kept.iter().find(|(name, _)| name == PIECE).and_then(|(_, bytes)| serde_json::from_slice(bytes).ok());
        Self { there: nova_pages::extends(), all: all.unwrap_or_default(), ..Self::default() }
    }

    fn on(&self) -> impl Iterator<Item = &Extension> {
        self.all.iter().filter(|it| it.on && self.there)
    }
}

fn mine(nova: &mut Nova) -> &mut Extensions {
    &mut web(nova).extensions
}

fn folder(nova: &Nova) -> PathBuf {
    nova.data.join("pages").join(PIECE)
}

/// The browser runs those that are on, and no others.
pub(super) fn tells(nova: &Nova) {
    let all: Vec<_> = seen(nova).extensions.on().map(|it| (it.key.clone(), folder(nova).join(&it.key))).collect();
    let post = nova.post();
    let failed = move |key: &str| {
        let key = key.to_owned();
        post.send(move |n: &mut Nova| {
            sets(n, &key, false);
            n.tell("An extension couldn't start and was turned off.");
        });
    };
    let off = seen(nova).extensions.all.iter().filter(|it| !it.off.is_empty());
    let off: HashMap<_, _> = off.map(|it| (it.key.clone(), it.off.clone())).collect();
    if let Some(pages) = &seen(nova).pages {
        pages.extensions_off(off);
        pages.extensions(&all, failed);
    }
}

/// Beside the window, for they lie in files.
pub(super) fn reads_signs(nova: &Nova) {
    let it = &seen(nova).extensions;
    let new: Vec<_> =
        it.all.iter().filter(|own| it.there && !it.signs.contains_key(&own.key)).map(|it| it.key.clone()).collect();
    if new.is_empty() {
        return;
    }
    let (folder, post) = (folder(nova), nova.post());
    std::thread::spawn(move || {
        let all = new.into_iter().filter_map(|key| Some((pixels(&sign_in(&folder.join(&key))?)?, key)));
        let all: Vec<_> = all.map(|(sign, key)| (key, sign)).collect();
        if !all.is_empty() {
            post.send(move |n: &mut Nova| mine(n).signs.extend(all));
        }
    });
}

fn changed(nova: &mut Nova) {
    nova.keep(PIECE, serde_json::to_vec(&seen(nova).extensions.all).ok());
    tells_others(nova);
    tells(nova);
    reads_signs(nova);
}

fn sets(nova: &mut Nova, key: &str, on: bool) {
    mine(nova).all.iter_mut().filter(|it| it.key == key).for_each(|it| it.on = on);
    changed(nova);
}

/// With what it kept.
fn removes(nova: &mut Nova, key: &str) {
    mine(nova).all.retain(|it| it.key != key);
    changed(nova);
    start(nova);
    seen(nova).pages.iter().for_each(|pages| pages.forget_extension(key));
    _ = fs::remove_dir_all(folder(nova).join(key));
}

/// Reads one beside the window, for that can take a while. One at a time.
fn reads(nova: &mut Nova, name: &'static str, get: impl FnOnce(&Path) -> Result<Extension, String> + Send + 'static) {
    if mine(nova).comes.is_some() {
        return;
    }
    let it = mine(nova);
    (it.comes, it.reads) = (Some(name), it.reads + 1);
    let (to, post, by) = (folder(nova).join("new"), nova.post(), nova.by());
    std::thread::spawn(move || {
        let it = get(&to);
        post.send(move |n: &mut Nova| {
            mine(n).comes = None;
            match it {
                it if std::mem::take(&mut mine(n).carries) => came_over(n, it),
                // Of these the person has read what they may do.
                Ok(it) if !name.is_empty() => adds(n, it),
                Ok(it) => n.as_pressed(by, |n| asks_file(n, it)),
                Err(why) => n.tell(why),
            }
            next(n);
        });
    });
}

/// This very file from its maker, or nothing.
fn fetches(nova: &mut Nova, offer: &'static Offer) {
    #[cfg(test)]
    if let Some(from) = mine(nova).makers.get(offer.name).cloned() {
        return reads(nova, offer.name, move |to| match from.is_dir() {
            true => unpack(&from, to),
            false => Err(format!("{} is no longer available from its developer.", offer.name)),
        });
    }
    #[cfg(test)]
    let web = std::io::Cursor::new(mine(nova).web.clone());
    reads(nova, offer.name, move |to| {
        // What is no longer at its place there was taken back.
        let gone = |why: &str| why.ends_with(" 404") || why.ends_with(" 410");
        let away = |why: String| match offer.name {
            name if gone(&why) => format!("{name} is no longer available from its developer."),
            name => format!("Couldn't download {name}: {why}."),
        };
        #[cfg(not(test))]
        let web = nova_setup::get(offer.from, None).map_err(away)?.body;
        let (mut bytes, file) = (vec![], to.with_extension("zip"));
        web.take(MOST).read_to_end(&mut bytes).map_err(|why| away(why.to_string()))?;
        if !offer.is(&bytes) {
            return Err(format!("The downloaded {} didn't match the tested version, so it wasn't added.", offer.name));
        }
        let lies = fs::create_dir_all(to.with_file_name("")).and_then(|()| fs::write(&file, bytes));
        let it = lies.map_err(|why| why.to_string()).and_then(|()| unpack(&file, to));
        _ = fs::remove_file(file);
        it
    });
}

pub fn chooses(nova: &mut Nova) {
    nova.choose(OpenDialog { pick: Pick::Both, ..OpenDialog::default() }, |n, all| {
        if let Some(from) = all.into_iter().next() {
            reads(n, "", move |to| unpack(&from, to));
        }
    });
}

fn adds(nova: &mut Nova, it: Extension) {
    let name = it.name.clone();
    if let Err(why) = puts(nova, it) {
        return nova.tell(why);
    }
    connect::came(nova);
    nova.tell(format!("{name} is on. Reload open pages to use it."));
}

fn puts(nova: &mut Nova, it: Extension) -> Result<(), String> {
    let all = folder(nova);
    fs::rename(all.join("new"), all.join(&it.key)).map_err(|why| why.to_string())?;
    mine(nova).all.push(it);
    changed(nova);
    Ok(())
}

// From one computer of the person to another. The files come from the maker each time, and what it kept stays there.

/// Which of them can come to this computer.
pub fn fits(nova: &Nova) -> Fits {
    Fits { extends: seen(nova).extensions.there, offers: OFFERS.iter().map(|it| it.name.to_owned()).collect() }
}

/// The engine tells the other computers what there is here, and cannot read our file.
pub fn tells_others(nova: &mut Nova) {
    let one = |it: &Extension| {
        let offer = OFFERS.iter().find(|offer| offer.name == it.name);
        let from = offer.and_then(|it| it.from.strip_prefix("https://")).map(|it| it.splitn(4, '/').take(3));
        // Its key says when it was added.
        let at = it.key.parse::<uuid::Uuid>().ok().and_then(|it| it.get_timestamp()).map(|at| at.to_unix());
        Carried {
            kind: Carries::Extension,
            key: it.name.clone(),
            name: it.name.clone(),
            about: offer.map(|it| it.what.to_owned()).unwrap_or_default(),
            from: from.map(|it| it.collect::<Vec<_>>().join("/")).unwrap_or_default(),
            does: vec![it.may.clone()],
            wants: vec![],
            signs_in: false,
            starts: vec![],
            files: 0,
            off: !it.on,
            value: None,
            at: at.and_then(|(s, ns)| Ms::try_from(s * 1_000 + u64::from(ns / 1_000_000)).ok()),
            stamp: uuid::Uuid::nil(),
            stays: offer.is_none().then(|| "It was added from a file. Add it here from that file.".into()),
        }
    };
    let all = seen(nova).extensions.all.iter().map(one).collect();
    nova.desk.carry_extensions(all);
}

/// The one press of the person: all that is new on that computer, or what they `picked` of it. The extensions among it come
/// one after the other.
pub fn brings_over(nova: &mut Nova, road: &str, picked: Option<&[Ticked]>) {
    let offer = |name: &str| OFFERS.iter().find(|it| it.name == name);
    let all = nova.desk.carry_bring(road, picked);
    mine(nova).next.extend(all.into_iter().filter_map(|(name, on)| Some((road.to_owned(), offer(&name)?, on))));
    next(nova);
}

/// Away again with one press, what came with the last one from that computer, and what the extensions kept here.
pub fn takes_back(nova: &mut Nova, road: &str) {
    let here: Vec<_> = seen(nova).extensions.all.iter().filter_map(|it| it.key.parse().ok()).collect();
    for key in nova.desk.carry_back(road, &here) {
        removes(nova, &key.to_string());
    }
}

fn next(nova: &mut Nova) {
    let it = mine(nova);
    if let (Some(offer), None) = (it.next.front().map(|it| it.1), it.comes) {
        it.carries = true;
        fetches(nova, offer);
    }
}

fn came_over(nova: &mut Nova, it: Result<Extension, String>) {
    let Some((road, offer, on)) = mine(nova).next.pop_front() else { return };
    let there = seen(nova).extensions.all.iter().any(|it| it.name == offer.name);
    let (id, why) = match it {
        Ok(_) if there => (None, Some("Already added".into())),
        Ok(it) => (it.key.parse().ok(), puts(nova, Extension { on, ..it }).err()),
        Err(why) => (None, Some(why)),
    };
    nova.desk.carry_came(&road, Carries::Extension, offer.name, id, why);
}

// On the line of a page.

pub(super) fn any(nova: &Nova) -> bool {
    seen(nova).extensions.on().next().is_some()
}

pub(super) fn sign_id(thing: ThingId) -> String {
    format!("extensions-{thing}")
}

/// So many show their own sign beside the address. All of them are behind the last one.
const SIGNS: usize = 3;

/// The site of this page as a person says it, and as the switch for it is kept.
fn here(nova: &Nova, thing: ThingId) -> Option<(String, String)> {
    let address = &page(nova, thing)?.address;
    Some((super::known::site(address).to_owned(), nova_pages::site_of(address)?)).filter(|_| BY_SITE)
}

fn is_off(it: &Extension, here: Option<&(String, String)>) -> bool {
    here.is_some_and(|(_, site)| it.off.iter().any(|off| covers(off, site)))
}

/// At the right of the address of the person's own page. A press on one opens its window, or asks when it is off here.
pub(super) fn signs(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let its = page(nova, thing).is_some_and(|it| it.mine);
    let all: Vec<_> = seen(nova).extensions.on().filter(|_| its).collect();
    let here = here(nova, thing);
    ui!(retain doc, at =>
        <div class="plug-signs">
            for (it, off) in all.iter().take(SIGNS).map(|it| (*it, is_off(it, here.as_ref()))), key = it.key.clone() {
                <div class="plug-sign" class:plug-off={off}>{|doc: &mut Document, at| sign(doc, at, nova, thing, it, off)}</div>
            }
            if !all.is_empty() {
                <button id={sign_id(thing)} class="icon" aria-haspopup="menu" title="Extensions" aria-label="Extensions" on:click={press(move |n| menu(n, thing))}><i:puzzle/></button>
            }
        </div>
    )
}

fn sign(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Extension, off: bool) -> NodeId {
    let picture = seen(nova).extensions.signs.get(&it.key);
    let says = if off { format!("{}, off on this site", it.name) } else { it.name.clone() };
    let (id, key, asked) = (format!("plug-{}-{thing}", it.key), it.key.clone(), it.key.clone());
    let under = Under::Node(id.clone());
    let mut place = NodeId::default();
    let node = ui!(retain doc, at =>
        <button id={id} class="icon" title={says.clone()} aria-label={says}
            // Not when it goes down, and not further: the line that it stands in asks about the page at the same press.
            on:pointerup={move |doc: &mut Document, ev: &mut Event| {
                let key = asked.clone();
                float::asks(doc, ev, move |n, at| about(n, thing, &key, at));
                ev.stop();
            }}
            on:click={press(move |n| if off { about(n, thing, &key, under.clone()) } else { opens(n, thing, &key) })}>
            if picture.is_some() { <i ref={&mut place} class="site-icon"></i> } else { <i:puzzle/> }
        </button>
    );
    if let Some(picture) = picture {
        icon::shows(doc, place, picture);
    }
    node
}

fn opens(nova: &mut Nova, thing: ThingId, key: &str) {
    #[cfg(test)]
    web(nova).did(thing, format_args!("extension {key}"));
    seen(nova).with(thing, |pages, id| pages.press_extension(id, key));
}

/// On or off on the site of this page, for one that is on.
fn by_site(nova: &Nova, thing: ThingId, it: &Extension, name: impl Fn(&str) -> String) -> Option<MenuItem> {
    let (says, site) = here(nova, thing)?;
    let (off, key) = (it.off.iter().any(|off| covers(off, &site)), it.key.clone());
    Some(choice(name(&says), !off, move |n| turns(n, &key, &says, &site, off)))
}

fn turns(nova: &mut Nova, key: &str, says: &str, site: &str, on: bool) {
    let Some(it) = mine(nova).all.iter_mut().find(|it| it.key == key) else { return };
    it.off.retain(|off| !covers(off, site));
    if !on {
        it.off.push(site.to_owned());
    }
    let name = it.name.clone();
    changed(nova);
    let how = if on { "on" } else { "off" };
    nova.tell(format!("{name} is {how} on {says} after you reload the page."));
}

/// What can be done with one of them.
fn about(nova: &mut Nova, thing: ThingId, key: &str, at: Under) {
    let Some(it) = seen(nova).extensions.on().find(|it| it.key == key) else { return };
    let (one, other) = (it.key.clone(), it.key.clone());
    let off = is_off(it, here(nova, thing).as_ref());
    let all = [
        (!off).then(|| item(Icon::Puzzle, "Open extension", move |n| opens(n, thing, &one))),
        by_site(nova, thing, it, |site| format!("On for {site}")),
        Some(item(Icon::X, "Turn off", move |n| {
            sets(n, &other, false);
            n.tell("Turned off. Turn it back on in Connections.");
        })),
    ];
    nova.menu(at, "Extension options", all.into_iter().flatten().collect());
}

/// This computer can run them, and they come from these folders instead of from their makers.
#[cfg(test)]
pub fn pretends(nova: &mut Nova, makers: HashMap<&'static str, PathBuf>) {
    (mine(nova).there, mine(nova).makers) = (true, makers);
}

#[cfg(test)]
pub fn names(nova: &Nova) -> Vec<(String, bool)> {
    seen(nova).extensions.all.iter().map(|it| (it.name.clone(), it.on)).collect()
}

/// Those that are on. A press on one opens its own small window over the page.
pub(super) fn menu(nova: &mut Nova, thing: ThingId) {
    let one = |it: &Extension| {
        let key = it.key.clone();
        item(Icon::Puzzle, &*it.name, move |n| opens(n, thing, &key))
    };
    let on = || seen(nova).extensions.on();
    let mut all: Vec<_> = on().map(one).collect();
    let sites: Vec<_> =
        on().filter_map(|it| by_site(nova, thing, it, |site| format!("{} on {site}", it.name))).collect();
    if !sites.is_empty() {
        all.push(MenuItem::separator());
        all.extend(sites);
    }
    nova.menu(Under::Node(sign_id(thing)), "Extensions", all);
}

/// Whose page this is, for its own address says nothing to a person.
pub(super) fn whose<'a>(nova: &'a Nova, address: &str) -> Option<&'a str> {
    seen(nova).extensions.all.iter().find(|it| address.starts_with(&door(&it.key))).map(|it| &*it.name)
}

// In Connections.

/// Those that the person has.
pub fn all(nova: &Nova) -> &[Extension] {
    let it = &seen(nova).extensions;
    if it.there { &it.all } else { &[] }
}

/// Its own sign as soon as that is read, and before that the one of its kind.
pub fn mark(doc: &mut Document, at: NodeId, nova: &Nova, key: &str) -> NodeId {
    let picture = seen(nova).extensions.signs.get(key);
    if picture.is_none() {
        return boxed(doc, at, Of::Agents, Icon::Puzzle);
    }
    let mut place = NodeId::default();
    let node = ui!(retain doc, at => <i ref={&mut place} class="site-icon"></i>);
    picture.into_iter().for_each(|it| icon::shows(doc, place, it));
    node
}

/// All that one can do with one of them.
pub fn more(doc: &mut Document, at: NodeId, it: &Extension) -> NodeId {
    let (Extension { key, name, may, not, .. }, on) = (it, it.on);
    let its = || key.clone();
    ui!(retain doc, at =>
        <div class="centre-says">
            <div class="connected-line"><span>"Enabled"</span>
                {|doc: &mut Document, at| { let key = its(); switch(doc, at, &format!("uses-{key}"), &format!("{name} enabled"), on, move |n| sets(n, &key, !on)) }}
            </div>
            if !may.is_empty() { <p>{may}</p> }
            if !not.is_empty() { <p class="connected-when">{not}</p> }
            <div class="centre-ways">{|doc: &mut Document, at| { let key = its(); can(doc, at, "remove", "Remove", move |n| removes(n, &key)) }}</div>
        </div>
    )
}

/// Those that one press brings and that are not here: the name, what it is for, and whether it is on its way.
pub fn offered(nova: &Nova) -> Vec<(&'static str, &'static str, bool)> {
    let it = &seen(nova).extensions;
    let free = OFFERS.iter().filter(|offer| it.there && !it.all.iter().any(|own| own.name == offer.name));
    free.map(|offer| (offer.name, offer.what.trim_end_matches('.'), it.comes == Some(offer.name))).collect()
}

/// What it may do is read before it comes.
pub fn asks(nova: &mut Nova, name: &str) {
    let Some(offer) = OFFERS.iter().find(|it| it.name == name) else { return };
    nova.yes_or_no(Ask {
        sign: Icon::Puzzle,
        title: format!("Add {name}?"),
        line: format!("{} {} {}", offer.what(), offer.may, offer.not()).trim().into(),
        yes: "Add",
        grave: true,
        does: Box::new(move |n, yes| {
            yes.leaves(n);
            fetches(n, offer);
        }),
        ..Ask::default()
    });
}

/// This computer can run them.
pub fn runs(nova: &Nova) -> bool {
    seen(nova).extensions.there
}

/// It came from a file. What it may do is read before it is added.
fn asks_file(nova: &mut Nova, it: Extension) {
    let reads = mine(nova).reads;
    nova.yes_or_no(Ask {
        sign: Icon::Puzzle,
        title: format!("Add {}?", it.name),
        line: format!("{} {}", it.may, it.not).trim().into(),
        yes: "Add",
        grave: true,
        by_itself: true,
        does: Box::new(move |n, yes| {
            yes.leaves(n);
            // Another one lies there by now, and this yes was not for it.
            if mine(n).reads != reads {
                return n.tell("Another extension was added in the meantime. Choose the file again.");
            }
            adds(n, it);
        }),
        ..Ask::default()
    });
}
