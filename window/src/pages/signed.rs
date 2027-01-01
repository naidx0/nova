//! Where the person is signed in. The window knows the sites, and who signs in there by name; the passwords go from the
//! page into the key store of the system and back, and never through here, but for one that is typed anew.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use nova_desk::{DOORS, SignIns, Strip, View};
use nova_model::{Kind, Ms, Profile, SiteMay, ThingId, origin_of};
use nova_pages::{
    Agents, Form, Hello, Holder, Keys, Logins, May, Offer, Opened, Secret, Start, hello, scheme, site_of,
};
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, NodeId, ui};

use super::{fills, known, names, page, page_mut, seen, web, wishes};
use crate::control::{Entry, can, switch};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{item, press};
use crate::start::Icon;

pub const PIECE: &str = "signed-in";
const ANEW: &str = "site-password";
/// What is behind the three dots of the site that is open.
const MORE: &str = "vault-more";
/// So long names are read from the key store between two pictures. On a Mac each one opens its whole file.
const READS: Duration = Duration::from_millis(6);
const NOT_FILLED: &str = concat!(hello!(), " did not open, so nothing was filled in.");
const NOT_KEPT: &str = concat!(hello!(), " did not open, so nothing was kept.");
const ANOTHER: &str = concat!(
    hello!(),
    " was set up anew. What the old one sealed does not open any more: write those passwords once and keep them again."
);
const CHANGED: &str = concat!(
    "Something on this computer changed how the passwords are locked. It may know those that you kept since ",
    hello!(),
    " was last asked: change them at their sites, and keep them again."
);
/// Where they lie. A Mac ties its key store to programs that Apple signed for, so there it is a file of Nova's.
#[cfg(target_os = "macos")]
macro_rules! lie {
    () => {
        "The passwords lie in a file that only this Mac can read"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! lie {
    () => {
        "The passwords lie in the key store of this computer"
    };
}
/// Above the sites where nothing can seal what is kept. One that is open says it itself.
#[cfg(target_os = "macos")]
const NOTHING_SEALS: &str =
    "Give this Mac a password, and Nova locks yours with it. Until then any program you run can open them.";
#[cfg(not(target_os = "macos"))]
const NOTHING_SEALS: &str =
    "Set up Windows Hello, and Nova locks your passwords with it. Until then any program you run can open them.";
/// Said where agents are let in, and nowhere else.
const TERMS: &str = "Some sites close accounts for this";

/// A site where the person signed in with Nova's own browser. No name of theirs is in it: this lies in a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Site {
    /// `example.com`
    pub site: String,
    /// Where one was after the sign-in.
    pub address: String,
    /// The cookies that say that one still is. Their names, not what is in them.
    marks: Vec<String>,
    pub signed: bool,
    /// A yes from before what the person says of a site was the same in all windows (`Desk::signed`). It counts in this one,
    /// until they say anything of the site.
    #[serde(default)]
    pub agents: bool,
    /// The person does not want to be asked here.
    #[serde(default)]
    never: bool,
    /// Where the forms stand for which something is kept.
    #[serde(default)]
    doors: Vec<String>,
    /// The programs that it starts without a question: who, how its addresses begin, and what it is called.
    #[serde(default)]
    starts: Vec<(String, String, String)>,
    /// Where the form of the last sign-in stood.
    #[serde(default)]
    form: String,
    /// The person wants to be out there, and does not hear of it until they sign in again.
    #[serde(default)]
    quiet: bool,
}

impl Site {
    /// What the row says of it.
    fn says(&self, agents: Agents) -> &'static str {
        match (self.signed, agents) {
            (true, Agents::May) => "Signed in, agents may use it",
            (true, Agents::Ask) => "Signed in, agents ask first",
            (true, Agents::Never) => "Signed in, closed to agents",
            _ if !self.marks.is_empty() => "Signed out",
            _ if self.doors.is_empty() && !self.starts.is_empty() => "It may open a program",
            _ if self.doors.is_empty() => "Not signed in, but it asked you for something",
            _ => "A password is kept",
        }
    }

    #[cfg(test)]
    pub fn quiet_for_a_test(&mut self, on: bool) {
        self.quiet = on;
    }

    /// The person was signed in there and is not any more, and did not want that.
    fn is_out(&self) -> bool {
        !self.signed && !self.quiet && !self.marks.is_empty()
    }

    /// Where its form stood.
    fn way_in(&self) -> &str {
        if self.form.is_empty() { &self.address } else { &self.form }
    }

    /// The form for what is kept at this door, as far as Nova knows it.
    fn form_at(&self, door: &str) -> String {
        if origin_of(&self.form).as_deref() == Some(door) { &self.form } else { door }.to_owned()
    }

    /// Something is kept for it, and the person was never signed in there with Nova.
    fn only_kept(&self) -> bool {
        !self.signed && self.marks.is_empty() && !self.doors.is_empty()
    }
}

#[derive(Default)]
pub struct Signed {
    pub(super) all: Vec<Site>,
    /// Where any window of this computer kept something, see `DOORS`. Each has its own `all`, and more of them can be open.
    kept: BTreeSet<String>,
    /// Those that are on the disk.
    on_disk: BTreeSet<String>,
    /// The others heard of them as they are now.
    told: bool,
    /// What the setting said when the browser heard of it last.
    uses: Option<(SignIns, BTreeMap<String, bool>)>,
    pub(super) logins: Option<Logins>,
    /// Who signs in where, as it was read last.
    names: HashMap<String, Result<Vec<String>, String>>,
    /// What the person let a site do, until Nova is closed, and whether it still may.
    may: Vec<(String, May, bool)>,
    /// The agents that may go to a site as the person this time.
    once: Vec<(ThingId, String)>,
    /// Those that may because agents may do all, by the road to their computer.
    freely: HashMap<String, Vec<(ThingId, String)>>,
    /// Where the person pressed "Sign in", to which site that leads, and as whom when they said it: what is kept for it goes
    /// into its form.
    again: HashMap<ThingId, (String, Option<String>)>,
    /// The site that is open in the vault, and whose password is typed anew.
    open: Option<String>,
    anew: Option<(String, String)>,
    /// Windows Hello has its question on the screen.
    hello_asks: bool,
    has_hello: Has,
    /// What came out when it was asked last.
    opened: Opened,
    /// What is kept at the site that is open is sealed, as it was read last.
    sealed: bool,
    /// Hello was asked, and the store had no room to seal all of that site.
    full: bool,
    /// What Hello says in a test, one after the other, and how often it was asked.
    #[cfg(test)]
    pub hello: (std::collections::VecDeque<Hello>, u32),
    /// Its question stays on the screen until the test answers it.
    #[cfg(test)]
    pub hello_stands: Option<Vec<Box<dyn FnOnce(&mut Nova, Hello) + Send>>>,
    /// The sites that were asked whether one is still signed in.
    #[cfg(test)]
    pub asked: Vec<String>,
}

/// Whether this computer has Windows Hello.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Has {
    #[default]
    Unknown,
    None,
    /// One that signs in a way that nothing can be sealed with.
    Unfit,
    One,
}

impl Signed {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let all = kept.iter().find(|(name, _)| name == PIECE);
        let mut all: Vec<Site> = all.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default();
        // An earlier Nova took all that strangers have at one host for one site. A yes to that is a yes to none of them.
        for it in &mut all {
            if let Some(site) = site_of(&it.address).filter(|site| *site != it.site) {
                (it.site, it.agents, it.starts) = (site, false, vec![]);
            }
        }
        let kept = kept.iter().find(|(name, _)| name == DOORS);
        let mut kept: BTreeSet<_> = kept.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default();
        let on_disk = kept.clone();
        kept.extend(all.iter().flat_map(|it| it.doors.iter().cloned()));
        Self { all, kept, on_disk, ..Self::default() }
    }

    /// As the system says without asking anybody. What Hello said itself is more than that. None: it did not say, and that is
    /// no "there is none": the next one who needs to know asks again.
    #[cfg_attr(any(test, not(any(windows, target_os = "macos"))), allow(dead_code))]
    pub(super) fn has(&mut self, one: Option<bool>) {
        let Some(one) = one else { return };
        if self.has_hello != Has::Unfit || !one {
            self.has_hello = if one { Has::One } else { Has::None };
        }
    }

    fn nothing_seals(&self) -> bool {
        matches!(self.has_hello, Has::None | Has::Unfit)
    }

    fn at(&mut self, address: &str) -> Option<&mut Site> {
        let site = site_of(address)?;
        self.all.iter_mut().find(|it| it.site == site)
    }

    /// The key store says whether something is kept there. Where nothing is left the door goes, also from what this window knows
    /// of the site. One that cannot be read stays. Gives whether one went.
    fn settles(&mut self, all: &Logins, doors: impl IntoIterator<Item = String>) -> bool {
        let mut went = false;
        for door in doors {
            if all.names(&door).is_ok_and(|names| names.is_empty()) {
                self.all.iter_mut().for_each(|it| it.doors.retain(|its| *its != door));
                went |= self.kept.remove(&door);
            } else {
                self.told &= !self.kept.insert(door);
            }
        }
        self.told &= !went;
        went
    }

    fn of_door(&mut self, door: &str) -> Option<&mut Site> {
        let own = site_of(door);
        let at = self
            .all
            .iter()
            .position(|it| it.doors.iter().any(|d| d == door))
            .or_else(|| self.all.iter().position(|it| Some(&it.site) == own.as_ref()))?;
        self.all.get_mut(at)
    }
}

/// For a window that only pretends: gone with it.
#[derive(Default)]
pub(super) struct Memory(RefCell<HashMap<String, Vec<u8>>>);

impl Keys for Memory {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        Ok(self.0.borrow().get(of).cloned().map(zeroize::Zeroizing::new))
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().insert(of.into(), bytes.into());
        Ok(())
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.0.borrow_mut().remove(of);
        Ok(())
    }
}

/// Where the system keeps them. A walk over the real window has a name of its own there.
fn keys(nova: &Nova) -> Rc<dyn Keys> {
    #[cfg(all(windows, feature = "harness"))]
    if let Ok(name) = std::env::var("NOVA_SITES_KEYS") {
        return Rc::new(nova_pages::SystemKeys::new(&name, "".as_ref()));
    }
    #[cfg(any(windows, target_os = "macos"))]
    if !nova.pretend && !cfg!(test) {
        return Rc::new(nova_pages::SystemKeys::new(&crate::setup::sites(), &nova.data.join("pages")));
    }
    Rc::new(Memory::default())
}

pub fn logins(nova: &mut Nova) -> Logins {
    if let Some(all) = &seen(nova).signed.logins {
        return all.clone();
    }
    let all = Logins::new(keys(nova));
    web(nova).signed.logins.insert(all).clone()
}

// Windows Hello. What is kept is sealed with what only it can say.

/// Asks it. Only the program that people get asks the real one. A test and a walk have one that pretends, so that its
/// window never comes up in front of somebody who did not press.
fn hello(nova: &mut Nova, then: impl FnOnce(&mut Nova, Hello) + Send + 'static) {
    #[cfg(test)]
    {
        let one = &mut web(nova).signed.hello;
        one.1 += 1;
        if let Some(stands) = &mut web(nova).signed.hello_stands {
            return stands.push(Box::new(then));
        }
        let says = web(nova).signed.hello.0.pop_front().unwrap_or(Hello::NotThere);
        then(nova, says);
    }
    #[cfg(all(feature = "harness", not(test)))]
    {
        let says = match pretends(true).as_deref() {
            Some("closed") => Hello::Closed,
            Some("unfit") => Hello::Unfit,
            Some(it) if it != "none" => Hello::Signed(zeroize::Zeroizing::new(it.into())),
            _ => Hello::NotThere,
        };
        then(nova, says);
    }
    #[cfg(not(any(test, feature = "harness")))]
    {
        #[cfg(any(windows, target_os = "macos"))]
        if !nova.pretend {
            let post = nova.post();
            return logins(nova).asks(move |says| post.send(move |n: &mut Nova| then(n, says)));
        }
        then(nova, Hello::NotThere);
    }
}

/// What the file says that a walk names in `NOVA_HELLO`. Each question is written down beside it.
#[cfg(all(feature = "harness", not(test)))]
fn pretends(asked: bool) -> Option<String> {
    let file = std::env::var("NOVA_HELLO").ok()?;
    if asked {
        let beside = format!("{file}.asked");
        let before = std::fs::read_to_string(&beside).unwrap_or_default();
        _ = std::fs::write(beside, before + "asked\n");
    }
    std::fs::read_to_string(file).ok().map(|it| it.trim().to_owned())
}

/// Whether there is one, for the row that says how the passwords lie. Asks nobody.
#[cfg_attr(any(test, not(any(windows, target_os = "macos"))), allow(unused_variables))]
fn looks_for_hello(nova: &mut Nova) {
    #[cfg(all(feature = "harness", not(test)))]
    {
        web(nova).signed.has(Some(pretends(false).is_some_and(|it| it != "none")));
    }
    #[cfg(all(any(windows, target_os = "macos"), not(any(test, feature = "harness"))))]
    if !nova.pretend && matches!(seen(nova).signed.has_hello, Has::Unknown | Has::None) {
        let post = nova.post();
        nova_pages::hello_there(move |is| post.send(move |n: &mut Nova| web(n).signed.has(is)));
    }
}

/// How the passwords lie there, in one sentence.
fn lies(signed: &Signed) -> &'static str {
    match signed.has_hello {
        _ if signed.opened == Opened::Changed => CHANGED,
        _ if signed.full => concat!(
            lie!(),
            ". It has no room to seal all of them for this site, so some are open to any program that runs as you. Forget \
             those that you do not need."
        ),
        _ if signed.sealed => {
            concat!(
                lie!(),
                ", sealed. ",
                hello!(),
                " opens them until this computer locks, sleeps or turns its screen off."
            )
        }
        Has::One => concat!(
            lie!(),
            ", open to any program that runs as you. The next time you fill one in, Nova asks ",
            hello!(),
            " to seal them."
        ),
        Has::Unfit => {
            concat!(lie!(), ", open to any program that runs as you, because this ", hello!(), " cannot seal them.")
        }
        Has::None if cfg!(any(windows, target_os = "macos")) => {
            concat!(lie!(), ", open to any program that runs as you, because ", hello!(), " is not set up.")
        }
        _ => concat!(lie!(), " and nowhere else."),
    }
}

/// Goes on after Windows Hello was asked, or without it where there is none. When the person closed it, only that is said.
fn after_hello(nova: &mut Nova, then: impl FnOnce(&mut Nova) + Send + 'static) {
    // A second press while the question stands there is the same press.
    if !seen(nova).signed.hello_asks {
        says_hello(nova, NOT_FILLED, false, |n, says| match says {
            Ok(()) => then(n),
            Err(why) => n.tell(why),
        });
    }
}

/// Asks it each time, also when all is open already. `sure`: what goes on then leaves this computer, or comes to it and has to
/// be sealed. So a system that does not say whether it can ask counts as a no.
pub(super) fn says_hello(
    nova: &mut Nova,
    not: &'static str,
    sure: bool,
    then: impl FnOnce(&mut Nova, Result<(), String>) + Send + 'static,
) {
    web(nova).signed.hello_asks = true;
    if nova.note().is_some_and(|it| it == NOT_FILLED || it == NOT_KEPT) {
        nova.untell();
    }
    let closed = nova_pages::closings();
    hello(nova, move |n, says| {
        // The computer was locked since then, and nobody knows who sits there now.
        let says = if closed == nova_pages::closings() { says } else { Hello::Closed };
        let all = logins(n);
        let signed = &mut web(n).signed;
        signed.hello_asks = false;
        match says {
            Hello::Closed => return then(n, Err(not.into())),
            Hello::NoAnswer if sure => return then(n, Err(not.into())),
            Hello::NoAnswer => {}
            Hello::NotThere => signed.has_hello = Has::None,
            Hello::Unfit => signed.has_hello = Has::Unfit,
            Hello::Signed(it) => {
                signed.has_hello = Has::One;
                // Also what another window kept while nothing could seal.
                let doors: Vec<_> = signed.kept.iter().cloned().collect();
                match all.opens(&it, &doors) {
                    Ok(opened) => {
                        signed.opened = opened;
                        match opened {
                            Opened::Fine => {}
                            Opened::Another => n.tell(ANOTHER),
                            Opened::Changed => n.warn(CHANGED, true),
                        }
                    }
                    // Without the lock it would lie open there, and the word that it is kept would take the place of why.
                    Err(why) if not == NOT_KEPT => return then(n, Err(why)),
                    Err(why) => n.tell(why),
                }
            }
        }
        then(n, Ok(()));
    });
}

/// The same as `sealing` for what the person waits for: it also hears that nothing opened. Where Hello does not say whether
/// it is there nothing is kept, for it would lie open.
pub(super) fn seals(nova: &mut Nova, then: impl FnOnce(&mut Nova, Result<(), String>) + Send + 'static) {
    // One that was not set up can be there by now, and says at once when it is not.
    if seen(nova).signed.has_hello == Has::Unfit || logins(nova).can_seal() {
        then(nova, Ok(()));
    } else if seen(nova).signed.hello_asks {
        then(nova, Err(NOT_KEPT.into()));
    } else {
        says_hello(nova, NOT_KEPT, true, then);
    }
}

/// So that what is new can be sealed. Only the very first one has to ask for it.
pub(super) fn sealing(nova: &mut Nova, then: impl FnOnce(&mut Nova) + Send + 'static) {
    // A second press while the question stands there is the same press.
    let stands = seen(nova).signed.hello_asks;
    seals(nova, move |n, opened| match opened {
        Ok(()) => then(n),
        Err(_) if stands => {}
        Err(why) => n.tell(why),
    });
}

/// What the browser has to know of the sites where one is signed in.
pub fn open_to(nova: &Nova) -> Vec<(String, Agents)> {
    seen(nova).signed.all.iter().filter(|it| it.signed).map(|it| (it.site.clone(), agents_at(nova, &it.site))).collect()
}

/// What agents do at a site where the person is signed in.
fn agents_at(nova: &Nova, site: &str) -> Agents {
    let before = || seen(nova).signed.all.iter().any(|it| it.site == site && it.agents).then_some(true);
    match (nova.desk.signed().get(site).copied().or_else(before), nova.desk.sign_ins()) {
        (Some(true), _) | (None, SignIns::Everywhere) => Agents::May,
        (_, SignIns::Ask) => Agents::Ask,
        (_, SignIns::Everywhere | SignIns::Never) => Agents::Never,
    }
}

fn tells(nova: &mut Nova) {
    let sites = open_to(nova);
    // Where every agent may, or nobody is signed in any more, nothing is left to say of one.
    let says = |site: &str| sites.iter().any(|it| it.0 == site && it.1 != Agents::May);
    web(nova).signed.once.retain(|(_, site)| says(site));
    seen(nova).pages.iter().for_each(|pages| pages.sites(sites.clone()));
}

fn changed(nova: &mut Nova) {
    tells(nova);
    let signed = &mut web(nova).signed;
    let had = signed.kept.len();
    signed.kept.extend(signed.all.iter().flat_map(|it| it.doors.iter().cloned()));
    signed.told &= signed.kept.len() == had;
    tells_doors(nova);
    keeps_sites(nova);
}

fn keeps_sites(nova: &Nova) {
    nova.keep(PIECE, serde_json::to_vec(&seen(nova).signed.all).ok());
}

/// The setting and what counts for one site can change in any window.
pub fn follows(nova: &mut Nova) {
    let was = seen(nova).signed.uses.as_ref();
    let same = was.map(|it| (it.0 == nova.desk.sign_ins(), it.1 == *nova.desk.signed()));
    if same == Some((true, true)) {
        return;
    }
    let now = (nova.desk.sign_ins(), nova.desk.signed().clone());
    let signed = &mut web(nova).signed;
    // What they let an agent do since then stays.
    if now.0 == SignIns::Never && !same.is_some_and(|it| it.0) {
        signed.once.clear();
    }
    signed.uses = Some(now);
    tells(nova);
}

/// The person signed in.
pub fn came(nova: &mut Nova, address: &str, door: Option<String>, marks: Vec<String>) {
    let Some(site) = site_of(address) else { return };
    #[cfg(target_os = "macos")]
    if door.is_some() {
        super::sign_ins::is_theirs(&site);
    }
    let all = &mut web(nova).signed.all;
    let at = all.iter().position(|it| it.site == site).unwrap_or_else(|| {
        all.push(Site { site, ..Site::default() });
        all.len() - 1
    });
    let it = &mut all[at];
    (it.address, it.marks, it.signed) = (plain(address), marks, true);
    it.quiet = false;
    it.doors.extend(door.filter(|door| !it.doors.contains(door)));
    changed(nova);
}

/// Without what may say who somebody is.
fn plain(address: &str) -> String {
    address.split(['?', '#']).next().unwrap_or(address).into()
}

/// The form of that sign-in stood there.
pub fn stood(nova: &mut Nova, address: &str, form: Option<String>) {
    let Some(form) = form else { return };
    if web(nova).signed.at(address).is_some_and(|it| std::mem::replace(&mut it.form, form.clone()) != form) {
        changed(nova);
    }
}

/// A form for signing in stands in this page, or none does any more.
pub fn form(nova: &mut Nova, thing: ThingId, form: Option<Form>) {
    // Any form ends it, and only that of this site is meant.
    let to = form.as_ref().and_then(|_| web(nova).signed.again.remove(&thing));
    let Some(page) = page_mut(nova, thing) else { return };
    let mut name = None;
    if let Some(it) = &form {
        page.form_at = Some((plain(&page.address), true));
        // With more than one the person says who they are, and with none they type it.
        name = to.filter(|(site, _)| site_of(&it.origin).as_ref() == Some(site)).and_then(|(_, who)| {
            let one = || it.names.first().filter(|_| it.names.len() == 1).cloned();
            who.map_or_else(one, |who| it.names.contains(&who).then_some(who))
        });
    }
    page.form = form;
    if let Some(name) = name {
        fills(nova, thing, &name);
    }
}

/// A page is there. Who is somewhere else than "Sign in again" leads to went on by themselves.
pub fn went_on(nova: &mut Nova, thing: ThingId, address: &str) {
    let again = &mut web(nova).signed.again;
    if again.get(&thing).is_some_and(|to| site_of(address).as_ref() != Some(&to.0)) {
        again.remove(&thing);
    }
}

/// The site at which the person was signed in and is not any more, when this is a page of it. Not where they sign in just now.
fn is_out<'a>(nova: &'a Nova, thing: ThingId) -> Option<&'a Site> {
    let its = |p: &&super::Page| p.mine && !p.loading && p.trouble.is_none() && p.form_at.is_none();
    let page = page(nova, thing).filter(its).filter(|p| !matches!(p.held, Holder::Agent(_)))?;
    let site = site_of(&page.address)?;
    seen(nova).signed.all.iter().find(|it| it.site == site && it.is_out())
}

/// The same for its tab.
pub fn wants_sign_in(nova: &Nova, thing: ThingId) -> bool {
    is_out(nova, thing).is_some()
}

/// To where its form stood. What is kept for it goes in there with the same press.
fn signs_in_again(nova: &mut Nova, thing: ThingId) {
    let Some(it) = is_out(nova, thing) else { return };
    let to = it.way_in().to_owned();
    web(nova).signed.again.extend(site_of(&to).map(|site| (thing, (site, None))));
    #[cfg(test)]
    web(nova).did(thing, format_args!("go {to}"));
    seen(nova).with(thing, |pages, id| pages.go(id, &to));
    nova.focus_box();
}

/// The same from the vault, in a tab of its own.
pub(super) fn signs_in(nova: &mut Nova, to: &str, who: Option<String>) {
    let page = goes(nova, to);
    web(nova).signed.again.extend(site_of(to).map(|site| (page, (site, who))));
}

/// Where the forms stand for which something is kept, by any window of this computer.
pub(super) fn kept_doors(nova: &Nova) -> Vec<String> {
    seen(nova).signed.kept.iter().cloned().collect()
}

/// The other windows hear of them, once for each time that they are others.
pub(super) fn tells_doors(nova: &mut Nova) {
    if seen(nova).signed.told {
        return;
    }
    let signed = &mut web(nova).signed;
    signed.told = true;
    let kept = signed.kept.clone();
    let new = kept != std::mem::replace(&mut signed.on_disk, kept.clone());
    says_doors(nova, false, &kept);
    if new {
        nova.keep(DOORS, serde_json::to_vec(&kept).ok());
    }
}

/// `answers`: another window told of its own, and one that is an answer gets none.
fn says_doors(nova: &mut Nova, answers: bool, kept: &BTreeSet<String>) {
    let bytes = serde_json::to_vec(&(answers, kept)).unwrap_or_default();
    crate::over::shares(nova, DOORS, &bytes);
}

/// Another window of this computer knows of these. Where the two are not the same the key store decides, so nobody has to
/// know what was first. A window that did not know of all hears the rest. Gives what is on the disk with it.
pub fn kept_too(nova: &mut Nova, theirs: &[u8]) -> Vec<u8> {
    let all = logins(nova);
    let signed = &mut web(nova).signed;
    if let Ok((answers, theirs)) = serde_json::from_slice::<(bool, BTreeSet<String>)>(theirs) {
        let told = signed.told;
        let others: Vec<_> = signed.kept.symmetric_difference(&theirs).cloned().collect();
        let went = signed.settles(&all, others);
        signed.told = told;
        signed.on_disk = signed.kept.clone();
        let kept = signed.kept.clone();
        if !answers && !kept.is_subset(&theirs) {
            says_doors(nova, true, &kept);
        }
        if went {
            keeps_sites(nova);
        }
    }
    serde_json::to_vec(&seen(nova).signed.kept).unwrap_or_default()
}

/// They are signed in at these too, all of them at once.
#[cfg(target_os = "macos")]
pub(super) fn all_came(nova: &mut Nova, came: Vec<nova_pages::signins::Came>) {
    let all = &mut web(nova).signed.all;
    for new in came {
        let at = all.iter().position(|it| it.site == new.site).unwrap_or_else(|| {
            all.push(Site { site: new.site.clone(), ..Site::default() });
            all.len() - 1
        });
        (all[at].address, all[at].marks, all[at].signed) = (new.address, new.marks, true);
    }
    changed(nova);
}

/// What came was taken out again: the sign-ins at these sites, and what was kept at these doors.
#[cfg(target_os = "macos")]
pub(super) fn all_go(nova: &mut Nova, sites: &[String], doors: &[String]) {
    let logins = logins(nova);
    let signed = &mut web(nova).signed;
    signed.names.clear();
    for it in &mut signed.all {
        it.signed &= !sites.contains(&it.site);
    }
    signed.settles(&logins, doors.iter().cloned());
    changed(nova);
}

/// Something is kept there now, for these names.
pub(super) fn doors(nova: &mut Nova, new: &[(String, String)]) {
    let signed = &mut web(nova).signed;
    signed.names.clear();
    for (door, _) in new {
        let Some(site) = site_of(door) else { continue };
        match signed.all.iter_mut().find(|it| it.site == site) {
            Some(it) if it.doors.contains(door) => {}
            Some(it) => it.doors.push(door.clone()),
            None => signed.all.push(Site { site, address: door.clone(), doors: vec![door.clone()], ..Site::default() }),
        }
    }
    changed(nova);
}

pub fn offers(nova: &mut Nova, thing: ThingId, offer: Option<Offer>) {
    let never = offer.as_ref().is_some_and(|o| web(nova).signed.of_door(&o.origin).is_some_and(|it| it.never));
    if never {
        seen(nova).with(thing, |pages, id| _ = pages.keep(id, false));
    } else if let Some(page) = page_mut(nova, thing) {
        page.offer = offer;
    }
}

/// After the person was there again: they can have signed out.
pub fn looks_at(nova: &mut Nova, address: &str) {
    let Some(it) = web(nova).signed.at(address).map(|it| it.clone()) else { return };
    #[cfg(test)]
    web(nova).signed.asked.push(it.site.clone());
    let post = nova.post();
    seen(nova).pages.iter().for_each(|pages| {
        let (site, post) = (it.site.clone(), post.clone());
        pages.still_signed(&it.address, it.marks.clone(), move |still| {
            post.send(move |n: &mut Nova| {
                let Some(still) = still else { return };
                let it = web(n).signed.all.iter_mut().find(|it| it.site == site && it.signed != still);
                if let Some(it) = it {
                    it.signed = still;
                    changed(n);
                }
            });
        });
    });
}

/// A password lies here for somewhere.
pub fn keeps_any(nova: &Nova) -> bool {
    seen(nova).signed.all.iter().any(|it| !it.doors.is_empty())
}

/// All that the vault shows of them, by name. What the person left, keeps nothing and may nothing is no row.
pub fn sites(nova: &Nova) -> Vec<Site> {
    let signed = &seen(nova).signed;
    let mut all: Vec<_> = signed
        .all
        .iter()
        .filter(|it| it.signed || it.is_out() || !it.doors.is_empty() || !it.starts.is_empty())
        .cloned()
        .collect();
    for (origin, ..) in &signed.may {
        if let Some(site) = site_of(origin).filter(|site| !all.iter().any(|it| it.site == *site)) {
            all.push(Site { site, address: origin.clone(), ..Site::default() });
        }
    }
    all.sort_by(|a, b| a.site.cmp(&b.site));
    all
}

/// A site may do this without a question, or has to ask again. What runs with it ends.
pub fn lets(nova: &mut Nova, origin: &str, what: May, on: bool) {
    let may = &mut web(nova).signed.may;
    match may.iter_mut().find(|it| it.0 == origin && it.1 == what) {
        Some(it) => it.2 = on,
        None => may.push((origin.into(), what, on)),
    }
    #[cfg(test)]
    web(nova).did(ThingId(uuid::Uuid::nil()), format_args!("lets {origin} {what:?} {on}"));
    seen(nova).pages.iter().for_each(|pages| pages.lets(origin, what, on));
}

/// What the person let this site do or not, until Nova is closed.
pub fn may_of(nova: &Nova, site: Option<&str>) -> Vec<(String, May, bool)> {
    let all = seen(nova).signed.may.iter();
    all.filter(|(origin, ..)| site_of(origin).as_deref().is_some_and(|it| Some(it) == site)).cloned().collect()
}

/// Whether a site starts this one without a question.
pub fn may_start(nova: &Nova, it: &Start) -> bool {
    let its = |(who, begins, _): &(String, String, String)| *who == it.origin && *begins == scheme(&it.address);
    seen(nova).signed.all.iter().any(|site| site.starts.iter().any(its))
}

pub fn lets_start(nova: &mut Nova, it: &Start) {
    let (Some(site), Some(program)) = (site_of(&it.origin), &it.program) else { return };
    let all = &mut web(nova).signed.all;
    if !all.iter().any(|it| it.site == site) {
        all.push(Site { site: site.clone(), address: it.origin.clone(), ..Site::default() });
    }
    sets(nova, &site, |one| one.starts.push((it.origin.clone(), scheme(&it.address), program.clone())));
}

/// Something about a site is other than before, and is written down.
fn sets(nova: &mut Nova, site: &str, does: impl FnOnce(&mut Site)) {
    if let Some(it) = web(nova).signed.all.iter_mut().find(|it| it.site == site) {
        does(it);
        changed(nova);
    }
}

/// What the person answered to an agent that came to a site of theirs.
pub fn said(nova: &mut Nova, by: ThingId, site: &str, may: SiteMay) {
    match may {
        SiteMay::Everywhere => {
            nova.act(|d| {
                // They say it at this very site, so that one is open too.
                if d.signed().get(site) == Some(&false) {
                    d.say_signed(site, None);
                }
                d.set(nova_desk::SIGN_INS, "everywhere")
            });
            return follows(nova);
        }
        SiteMay::Always => return let_agents(nova, site, true),
        SiteMay::Once | SiteMay::No => {}
    }
    let yes = may == SiteMay::Once;
    let once = &mut web(nova).signed.once;
    once.retain(|(who, at)| (*who, &**at) != (by, site));
    once.extend(yes.then(|| (by, site.to_owned())));
    #[cfg(test)]
    web(nova).did(by, format_args!("uses {site} {yes}"));
    seen(nova).pages.iter().for_each(|pages| pages.may_use(by.0, site, yes));
}

/// Who has a sign-in without a question at the computer behind this road, all of it each time.
pub fn freely(nova: &mut Nova, road: &str, all: Vec<(ThingId, String)>) {
    let free = &mut web(nova).signed.freely;
    if all.is_empty() && !free.contains_key(road) {
        return;
    }
    free.insert(road.into(), all);
    let free = free_now(nova);
    seen(nova).pages.iter().for_each(|pages| pages.freely(free.clone()));
}

pub(super) fn free_now(nova: &Nova) -> Vec<(uuid::Uuid, String)> {
    seen(nova).signed.freely.values().flatten().map(|(by, site)| (by.0, site.clone())).collect()
}

pub fn let_agents(nova: &mut Nova, site: &str, on: bool) {
    web(nova).signed.once.retain(|(_, at)| on || at != site);
    nova.act(|d| d.say_signed(site, Some(on)));
    follows(nova);
}

/// What the browser would say of this agent at a site where the person is signed in.
#[cfg(test)]
pub fn may_be(nova: &Nova, by: ThingId, site: &str) -> Agents {
    let once = seen(nova).signed.once.iter().any(|(who, at)| (*who, &**at) == (by, site));
    let freely = free_now(nova).iter().any(|(who, at)| (*who, &**at) == (by.0, site));
    match agents_at(nova, site) {
        Agents::Ask if freely => Agents::May,
        _ if once => Agents::May,
        is => is,
    }
}

/// The agent that works at this page, or that opened it.
pub(super) fn agent_of(nova: &Nova, thing: ThingId) -> Option<ThingId> {
    super::hand::page_by(nova, thing).or_else(|| nova.desk.thing(thing).and_then(|it| it.from.or(it.with)))
}

/// The person's own press at the page of an agent: it goes on there as they are, until Nova is closed or they take it back.
fn gives(nova: &mut Nova, thing: ThingId, yes: bool) {
    let Some((address, by)) = page(nova, thing).map(|it| it.address.clone()).zip(agent_of(nova, thing)) else { return };
    let Some(site) = site_of(&address) else { return };
    // Nova was not sure that they are signed in there. Their press says so.
    if yes && !seen(nova).signed.all.iter().any(|it| it.site == site && it.signed) {
        came(nova, &address, None, vec![]);
    }
    seen(nova).with(thing, |pages, id| pages.as_person(id, by.0, yes));
    said(nova, by, &site, if yes { SiteMay::Once } else { SiteMay::No });
    // It asks for the very same right now.
    let whys = [false, true].map(|extended| nova_model::site_may(&site, extended));
    let same = |it: &nova_desk::Question| {
        it.text == nova_model::SIGN_INS
            && whys.iter().any(|why| it.why == why)
            && it.choices.iter().map(|it| &*it.label).eq(nova_model::SITE_MAY)
    };
    if let Some(ask) = nova.desk.questions(by).iter().find(|it| yes && same(it)).map(|it| it.id) {
        nova.act(|d| d.answer(by, ask, nova_model::Answer::Words(nova_model::JUST_THIS.into())));
    }
}

/// In the line of an agent's page: whose sign-in it has, and the person's own for a press.
pub fn whose(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let its = page(nova, thing).filter(|it| !it.mine && !it.types && agent_of(nova, thing).is_some());
    let site = its.and_then(|it| site_of(&it.address)).unwrap_or_default();
    let all = agents_at(nova, &site) == Agents::May;
    let has = its.filter(|it| it.as_person || it.has_mine).map(|it| it.as_person);
    ui!(retain doc, at =>
        <div class="page-mine">
            if let Some(has) = has {
                if has && all {
                    <span class="page-mine-is" title={format!("Every agent may use it on {site}")}>"Your sign-in"</span>
                } else if has {
                    <button class="act bare" title="It works as you. Press to stop that" on:click={press(move |n| gives(n, thing, false))}>"Your sign-in"</button>
                } else {
                    <button class="act bare" title={TERMS} on:click={press(move |n| gives(n, thing, true))}>"Use my sign-in"</button>
                }
            }
        </div>
    )
}

// Over a page.

/// The answer to whether it is to be kept. The question stays until Hello has opened.
fn keeps(nova: &mut Nova, thing: ThingId, yes: bool) {
    if yes { sealing(nova, move |n| answers(n, thing, true)) } else { answers(nova, thing, false) }
}

fn answers(nova: &mut Nova, thing: ThingId, yes: bool) {
    let Some(offer) = page_mut(nova, thing).and_then(|p| p.offer.take()) else { return };
    let done = seen(nova).pages.as_ref().zip(seen(nova).id(thing)).map_or(Ok(()), |(pages, id)| pages.keep(id, yes));
    if let Err(why) = done {
        nova.tell(why);
    }
    let signed = &mut web(nova).signed;
    signed.names.clear();
    if let Some(it) = signed.of_door(&offer.origin) {
        it.never = !yes;
    }
    changed(nova);
    nova.focus_box();
}

/// The first one after the person came asks Windows Hello.
fn fills(nova: &mut Nova, thing: ThingId, name: &str) {
    let (all, name) = (logins(nova), name.to_owned());
    // Without Hello nothing is sealed, unless it was there once.
    if all.is_open() || seen(nova).signed.nothing_seals() && !all.can_seal() {
        fills_in(nova, thing, &name);
    } else {
        after_hello(nova, move |n| fills_in(n, thing, &name));
    }
}

pub(super) fn fills_in(nova: &mut Nova, thing: ThingId, name: &str) {
    // They can have switched it off while Hello asked.
    if !page(nova, thing).is_some_and(|it| fills::may(nova, &it.address)) {
        return;
    }
    #[cfg(test)]
    web(nova).did(thing, format_args!("fill {name}"));
    let post = nova.post();
    seen(nova).with(thing, |pages, id| {
        pages.fill(id, name, move |done| {
            if let Err(why) = done {
                post.send(move |n: &mut Nova| n.tell(why));
            }
        });
    });
    hush(nova, thing);
}

/// Not now: until the next form.
fn hush(nova: &mut Nova, thing: ThingId) {
    if let Some(page) = page_mut(nova, thing) {
        page.form = None;
    }
    nova.focus_box();
}

pub fn escape(nova: &mut Nova, thing: ThingId) -> bool {
    let Some(page) = page_mut(nova, thing) else { return false };
    if page.offer.is_some() {
        keeps(nova, thing, false);
    } else if page.form.is_some() {
        hush(nova, thing);
    } else {
        return false;
    }
    true
}

/// The key for it: fills in where there is one, else the keys go to what is asked.
pub fn key(nova: &mut Nova, thing: ThingId) {
    if wishes::asks(nova, thing) {
        return nova.focus_on(wishes::no_id(thing), None);
    }
    let Some((offer, form)) = shows(nova, thing) else { return };
    if let (None, [name]) = (offer, form.map_or(&[][..], |f| &f.names)) {
        let name = name.clone();
        return fills(nova, thing, &name);
    }
    nova.focus_on(first_id(thing), None);
}

fn first_id(thing: ThingId) -> String {
    format!("sign-{thing}")
}

/// What stands over the page now.
fn shows(nova: &Nova, thing: ThingId) -> Option<(Option<&Offer>, Option<&Form>)> {
    // One pill at a time, and the site waits for its answer.
    let page = page(nova, thing).filter(|p| !matches!(p.held, Holder::Agent(_)))?;
    if wishes::stands(nova, thing) {
        return None;
    }
    let form = page.form.as_ref().filter(|f| !f.names.is_empty() && page.offer.is_none());
    let form = form.filter(|f| fills::may(nova, &f.origin));
    (page.offer.is_some() || form.is_some()).then_some((page.offer.as_ref(), form))
}

pub fn asks_now(nova: &Nova, thing: ThingId) -> bool {
    shows(nova, thing).is_some()
}

fn called(name: &str) -> &str {
    if name.is_empty() { "me" } else { name }
}

/// One quiet pill at the lower end of the page: whether a sign-in is to be kept, or with which one to fill in.
pub fn foot(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let it = shows(nova, thing);
    let out = is_out(nova, thing).filter(|_| it.is_none() && !wishes::stands(nova, thing)).map(|it| it.site.clone());
    let over = page(nova, thing).is_some_and(|p| p.hand.is_some());
    ui!(retain doc, at =>
        <div class="page-signs">
            if let Some((offer, form)) = it {
                <div class="page-sign" class:over-hand={over}>
                    if let Some(offer) = offer {
                        <div class="glass floats page-yours" role="group" aria-label="Keep the sign-in">
                            <p>{asks(offer)}</p>
                            <span class="page-sign-acts">
                                <button class="act page-way" title="And do not ask here again" on:click={press(move |n| keeps(n, thing, false))}>"No"</button>
                                <button id={first_id(thing)} class="act page-way main page-does" title="Into the key store of this computer" on:click={press(move |n| keeps(n, thing, true))}>"Keep"</button>
                            </span>
                        </div>
                    } else if let Some(form) = form {
                        <div class="glass floats page-yours" role="group" aria-label="Fill in a sign-in">
                            <p>"Sign in as"</p>
                            <span class="page-sign-acts">
                                for (n, name) in form.names.iter().enumerate(), key = name.clone() {
                                    <button id={if n == 0 { first_id(thing) } else { format!("{}-{n}", first_id(thing)) }} class="act page-way" title={if n == 0 { crate::keys::here("Ctrl+Shift+L") } else { String::new() }} aria-label={format!("Sign in as {}", called(name))}
                                        on:click={press({ let name = name.clone(); move |n| fills(n, thing, &name) })}><span class="fades">{called(name)}</span></button>
                                }
                                <button id={format!("{}-more", first_id(thing))} class="icon" title="More" aria-label="More" aria-haspopup="menu"
                                    on:click={press({ let origin = form.origin.clone(); move |n| fills::asks(n, &origin, Under::Node(format!("{}-more", first_id(thing)))) })}><i:more-horizontal/></button>
                                <button class="icon" title="Not now" aria-label="Not now" on:click={press(move |n| hush(n, thing))}><i:x/></button>
                            </span>
                        </div>
                    }
                </div>
            } else if let Some(site) = out {
                <div class="page-sign" class:over-hand={over}>
                    <div class="glass floats page-yours" role="group" aria-label="Signed out">
                        <p>{format!("You are signed out of {site}")}</p>
                        <span class="page-sign-acts">
                            <button id={first_id(thing)} class="act page-way main page-does" aria-label={format!("Sign in again to {site}")} on:click={press(move |n| signs_in_again(n, thing))}>"Sign in again"</button>
                            <button class="icon" title="Not now" aria-label="Not now" on:click={press(move |n| { sets(n, &site, |it| it.quiet = true); n.focus_box(); })}><i:x/></button>
                        </span>
                    </div>
                </div>
            }
        </div>
    )
}

fn asks(offer: &Offer) -> String {
    let site =
        offer.origin.split_once("://").map_or(&*offer.origin, |(_, site)| site.strip_prefix("www.").unwrap_or(site));
    match (offer.name.is_empty(), offer.other) {
        (true, _) => format!("Keep the password for {site}?"),
        (_, true) => format!("Keep the new password of {}?", offer.name),
        _ => format!("Keep the password of {} for {site}?", offer.name),
    }
}

// In the vault.

fn reads(nova: &mut Nova, site: &str) {
    let all = logins(nova);
    let signed = &mut web(nova).signed;
    let doors = signed.all.iter().find(|it| it.site == site).map_or(vec![], |it| it.doors.clone());
    let open = doors.iter().any(|door| all.lies_open(door));
    (signed.sealed, signed.full) = (all.can_seal() && !open, all.is_open() && open);
    signed.names.extend(doors.into_iter().map(|door| (door.clone(), all.names(&door))));
}

/// The list came in front.
pub fn look(nova: &mut Nova) {
    nova.heeds();
    looks_for_hello(nova);
    let all: Vec<_> = sites(nova).iter().filter(|it| !it.only_kept()).map(|it| it.address.clone()).collect();
    all.iter().for_each(|address| looks_at(nova, address));
}

/// This one is open from now on, or none is.
pub(super) fn opens(nova: &mut Nova, site: Option<&str>) {
    let signed = &mut web(nova).signed;
    (signed.anew, signed.open) = (None, site.map(Into::into));
    if let Some(site) = site {
        reads(nova, site);
        look(nova);
    }
}

pub(super) fn open_one(nova: &Nova) -> Option<&str> {
    seen(nova).signed.open.as_deref()
}

/// As people call the site, or its address.
pub(super) fn called_at(site: &str) -> &str {
    names::called(site).unwrap_or(site)
}

/// One site as the table of the vault has it.
pub(super) struct Line {
    pub site: String,
    /// As people call it.
    pub name: String,
    pub address: String,
    /// Who signs in there.
    pub who: String,
    /// Said only of one where agents do not ask first.
    pub may: &'static str,
    /// The same and whether one is signed in, for who hears it.
    pub heard: String,
    /// The person was thrown out there, and this leads to its form.
    pub out: Option<String>,
    /// When they were there last, where they signed in with Nova.
    pub last: Option<Ms>,
}

/// Those with these letters in them: first where one was signed out, then what was used last.
pub(super) fn lines(nova: &Nova, finds: &str) -> Vec<Line> {
    let (signed, lasts) = (&seen(nova).signed, seen(nova).known.lasts());
    let low = finds.trim().to_lowercase();
    let line = |it: Site| {
        let mut names: Vec<&str> = vec![];
        for name in it.doors.iter().filter_map(|door| signed.names.get(door)?.as_ref().ok()).flatten() {
            if !names.contains(&called(name)) {
                names.push(called(name));
            }
        }
        let name = called_at(&it.site).to_owned();
        let has = |words: &str| words.to_lowercase().contains(&low);
        if !has(&it.site) && !has(&name) && !names.iter().any(|it| has(it)) {
            return None;
        }
        let who = match &*names {
            [] => String::new(),
            [one] => (*one).to_owned(),
            [one, more @ ..] => format!("{one} and {} more", more.len()),
        };
        let agents = agents_at(nova, &it.site);
        let may = match agents {
            Agents::May => "Always",
            Agents::Ask => "",
            Agents::Never => "Never",
        };
        let heard = [&*name, &*who, it.says(agents)].into_iter().filter(|it| !it.is_empty());
        let heard = heard.collect::<Vec<_>>().join(", ");
        let last = (it.signed || !it.marks.is_empty()).then(|| lasts.get(&it.site).copied()).flatten();
        let out = it.is_out().then(|| it.way_in().to_owned());
        Some(Line { name, who, may, heard, out, last, site: it.site, address: it.address })
    };
    let mut all: Vec<_> = sites(nova).into_iter().filter_map(line).collect();
    all.sort_by_key(|it| (it.out.is_none(), Reverse(it.last)));
    all
}

/// Not all names of the vault were read yet.
pub(super) fn lacks_names(nova: &Nova) -> bool {
    let signed = &seen(nova).signed;
    signed.all.iter().flat_map(|it| &it.doors).any(|door| !signed.names.contains_key(door))
}

/// The next ones of them.
pub(super) fn reads_names(nova: &mut Nova) {
    let (all, began) = (logins(nova), Instant::now());
    let signed = &mut web(nova).signed;
    for door in signed.all.iter().flat_map(|it| &it.doors) {
        if !signed.names.contains_key(door) {
            signed.names.insert(door.clone(), all.names(door));
            if began.elapsed() > READS {
                break;
            }
        }
    }
}

/// Above the sites where nothing can seal what is kept. One that is open says it itself.
pub(super) fn care(nova: &Nova) -> Option<&'static str> {
    let signed = &seen(nova).signed;
    let open = cfg!(any(windows, target_os = "macos")) && signed.has_hello == Has::None && signed.open.is_none();
    (open && keeps_any(nova)).then_some(NOTHING_SEALS)
}

/// Whether a password is kept for this site.
pub(super) fn keeps_at(nova: &Nova, site: &str) -> bool {
    seen(nova).signed.all.iter().any(|it| it.site == site && !it.doors.is_empty())
}

/// Where the person does not want to be asked whether a password is to be kept.
pub(super) fn never(nova: &Nova) -> impl Iterator<Item = &str> {
    seen(nova).signed.all.iter().filter(|it| it.never).map(|it| &*it.site)
}

pub(super) fn asks_never(nova: &mut Nova, site: &str, never: bool) {
    sets(nova, site, |it| it.never = never);
}

pub(super) fn forget(nova: &mut Nova, door: &str, name: &str) {
    let all = logins(nova);
    if let Err(why) = all.forget(door, name) {
        return nova.tell(why);
    }
    let signed = &mut web(nova).signed;
    signed.settles(&all, [door.to_owned()]);
    signed.names.insert(door.into(), all.names(door));
    changed(nova);
}

/// The same for a test, which has no row to press.
#[cfg(test)]
pub(super) fn signs_out(nova: &mut Nova, site: &str) {
    sign_out(nova, site);
}

fn sign_out(nova: &mut Nova, site: &str) {
    #[cfg(target_os = "macos")]
    super::sign_ins::is_theirs(site);
    let (all, mut address) = (logins(nova), String::new());
    // A yes is for the sign-in that it was given for. A no stands.
    if nova.desk.signed().get(site) == Some(&true) {
        nova.act(|d| d.say_signed(site, None));
    }
    let doors = web(nova).signed.all.iter().find(|it| it.site == site).map_or(vec![], |it| it.doors.clone());
    web(nova).signed.settles(&all, doors);
    sets(nova, site, |it| {
        (it.signed, it.agents, it.quiet) = (false, false, true);
        address.clone_from(&it.address);
    });
    // Nobody may have opened a page since Nova started.
    super::start(nova);
    seen(nova).pages.iter().for_each(|pages| pages.sign_out(&address));
}

/// The address and the name of the site that these words are, when they are one.
fn place(words: &str) -> Option<(String, String)> {
    nova_desk::words::address(words.trim()).or_else(|| names::site(words).map(|it| (it.address, it.name)))
}

pub fn named(words: &str) -> Option<String> {
    place(words).map(|it| it.1)
}

/// What was typed or pasted where one adds a site: its page is there, and one signs in as anywhere. What is no site goes
/// nowhere: it can be the name of an account.
pub fn adds(nova: &mut Nova, words: &str) {
    if let Some((to, _)) = place(words) {
        goes(nova, &to);
    }
}

pub(super) fn goes(nova: &mut Nova, address: &str) -> ThingId {
    let (address, name) = (address.to_owned(), site_of(address).unwrap_or_default());
    let page = nova.act(|d| {
        let new = d.new_tab(Strip::Browser);
        d.start(new, Kind::Page { url: address, profile: Profile::Mine }, &name);
        new
    });
    nova.focus_box();
    page
}

/// Everything about one site in one place: whether agents may go there, who signs in with what, and what it may do.
pub(super) fn one(doc: &mut Document, at: NodeId, nova: &Nova, it: &Site) -> NodeId {
    let signed = &seen(nova).signed;
    let kept: Vec<(&String, &String)> = it
        .doors
        .iter()
        .filter_map(|door| Some((door, signed.names.get(door)?.as_ref().ok()?)))
        .flat_map(|(door, names)| names.iter().map(move |name| (door, name)))
        .collect();
    let trouble = it.doors.iter().find_map(|door| signed.names.get(door)?.as_ref().err());
    let agents = agents_at(nova, &it.site) == Agents::May;
    let knows = it.signed || !it.doors.is_empty();
    let enters = !it.signed && !(it.doors.is_empty() && it.marks.is_empty());
    let may = may_of(nova, Some(&it.site));
    let once = signed.once.iter().filter(|(_, site)| *site == it.site);
    let once: Vec<_> = once.map(|(by, _)| (*by, nova.desk.look(View::Thing(*by)).name)).collect();
    let site = || it.site.clone();
    ui!(retain doc, at =>
        <div class="vault-says">
            if let Some(why) = trouble { <p class="vault-quiet">{why}</p> }
            if enters && kept.is_empty() { <div class="vault-as"><b>"Signed out"</b>
                <button class="act main" aria-label={format!("Sign in to {}", it.site)} on:click={press({ let to = it.way_in().to_owned(); move |n| signs_in(n, &to, None) })}>"Sign in"</button>
            </div> }
            for (n, (door, name)) in kept.iter().copied().enumerate(), key = format!("{door} {name}") {
                <div class="site-kept">
                    <div class="vault-as"><b class="fades">{called(name)}</b>
                        if enters { <button class="act" class:main={n == 0} aria-label={format!("Sign in to {} as {}", it.site, called(name))}
                            on:click={press({ let (to, name) = (it.form_at(door), name.clone()); move |n| signs_in(n, &to, Some(name.clone())) })}>"Sign in"</button> }
                        <button id={format!("vault-as-{n}")} class="icon" title="More" aria-label={format!("More for {}", called(name))} aria-haspopup="menu"
                            on:click={press({ let (door, name) = (door.clone(), name.clone()); move |nova| of_name(nova, n, &door, &name) })}><i:more-horizontal/></button>
                    </div>
                    if signed.anew.as_ref().is_some_and(|(d, n)| d == door && n == name) {
                        <div>{|doc: &mut Document, at| {
                            let (door, name) = (door.clone(), name.clone());
                            let enter = Rc::new(move |n: &mut Nova, words: &str| writes(n, &door, &name, words));
                            Entry { id: ANEW, name: "The new password, then Enter", begins: "", secret: true, types: None, enter, leave: Some(|n| anew(n, None)) }.draw(doc, at)
                        }}</div>
                    }
                </div>
            }
            if !kept.is_empty() { <p class="vault-lies" class:vault-changed={signed.opened == Opened::Changed}>{lies(signed)}</p> }
            if knows {
                <div class="connected-line"><span>"Agents may use it as you"</span>
                    {|doc: &mut Document, at| { let site = site(); switch(doc, at, &format!("agents-{}", it.site), &format!("Agents may use {} as you", it.site), agents, move |n| let_agents(n, &site, !agents)) }}
                </div>
                if agents { <p class="connected-when">{TERMS}</p> } else if it.signed { <p class="connected-when">{it.says(agents_at(nova, &it.site))}</p> }
            }
            for (by, name) in once.iter(), key = by.0 {
                <div class="connected-line"><span>{format!("{name} may use it this time")}</span>
                    {|doc: &mut Document, at| { let (by, site) = (*by, site()); switch(doc, at, &format!("once-{by}"), &format!("{name} may use {} as you this time", it.site), true, move |n| said(n, by, &site, SiteMay::No)) }}
                </div>
            }
            for (origin, what, on) in may.iter(), key = format!("{origin} {what:?}") {
                <div class="connected-line"><span>{format!("{} may {}", known::site(origin), wishes::may(*what))}</span>
                    {|doc: &mut Document, at| { let (origin, what, on) = (origin.clone(), *what, *on); switch(doc, at, &format!("may-{what:?}-{}", known::site(&origin)), &format!("{} may {}", known::site(&origin), wishes::may(what)), on, move |n| lets(n, &origin, what, !on)) }}
                </div>
            }
            if !may.is_empty() { <p class="connected-when">"Until Nova is closed."</p> }
            for one in it.starts.iter(), key = format!("{} {}", one.0, one.1) {
                <div class="connected-line"><span>{format!("{} may open {}", known::site(&one.0), one.2)}</span>
                    {|doc: &mut Document, at| { let (site, one) = (site(), one.clone()); switch(doc, at, &format!("starts-{}-{}", one.1, one.0), &format!("{} may open {}", known::site(&one.0), one.2), true, move |n| sets(n, &site, |it| it.starts.retain(|had| *had != one))) }}
                </div>
            }
            <div class="vault-ends">
                <span>{|doc: &mut Document, at| { let address = it.address.clone(); can(doc, at, "open", "Open it", move |n| _ = goes(n, &address)) }}</span>
                if it.signed || it.is_out() || it.never { <button id={MORE} class="icon" title="More" aria-label="More" aria-haspopup="menu" on:click={press({ let site = site(); move |n| more(n, &site) })}><i:more-horizontal/></button> }
            </div>
        </div>
    )
}

/// What one does with one that is kept: behind the three dots beside its name.
fn of_name(nova: &mut Nova, n: usize, door: &str, name: &str) {
    let (whose, gone) = ((door.to_owned(), name.to_owned()), (door.to_owned(), name.to_owned()));
    let all = vec![
        item(Icon::Key, "Another password", move |n| anew(n, Some(whose.clone()))),
        item(Icon::X, "Forget", move |n| forget(n, &gone.0, &gone.1)),
    ];
    nova.menu(Under::Node(format!("vault-as-{n}")), "More", all);
}

/// What one does seldom there.
fn more(nova: &mut Nova, site: &str) {
    let Some(it) = seen(nova).signed.all.iter().find(|it| it.site == site) else { return };
    let (signed, out, never) = (it.signed, it.is_out(), it.never);
    let own = || site.to_owned();
    let mut all = vec![];
    if signed {
        let site = own();
        all.push(item(Icon::X, "Sign out", move |n| sign_out(n, &site)));
    }
    if out {
        let site = own();
        all.push(item(Icon::X, "Stay signed out", move |n| sets(n, &site, |it| it.quiet = true)));
    }
    if never {
        let site = own();
        all.push(item(Icon::Key, "Offer to keep the password again", move |n| sets(n, &site, |it| it.never = false)));
    }
    nova.menu(Under::Node(MORE.into()), "More", all);
}

fn anew(nova: &mut Nova, whose: Option<(String, String)>) {
    let begins = whose.is_some();
    web(nova).signed.anew = whose;
    nova.later(move |doc, _| match doc.get_element_by_id(ANEW).filter(|_| begins) {
        Some(field) => doc.focus(field),
        None => doc.blur(),
    });
}

fn writes(nova: &mut Nova, door: &str, name: &str, words: &str) {
    if words.is_empty() {
        return anew(nova, None);
    }
    let (door, name, words) = (door.to_owned(), name.to_owned(), Secret::new(words.into()));
    sealing(nova, move |n| {
        let done = logins(n).keep(&door, &name, words);
        n.tell(done.map_or_else(|why| why, |()| "The new password is kept.".into()));
        let site = web(n).signed.of_door(&door).map(|it| it.site.clone());
        site.iter().for_each(|site| reads(n, site));
    });
    anew(nova, None);
}
