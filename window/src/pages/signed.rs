//! Where the person is signed in. The window knows the sites, and who signs in there by name; the passwords go from the
//! page into the key store of the system and back, and never through here, but for one that is typed anew.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use nova_desk::{DOORS, SignIns, Strip, View, signed::What};
use nova_model::{
    Kind, Mark, Ms, OnItsWay, OutOf, PageAnswer, Profile, SignOut, SignedSite, SiteMay, ThingId, Up, WantsIn,
};
use nova_pages::{
    Agents, Code, Form, HELLO, Hello, Holder, Keys, Logins, May, Offer, Opened, Secret, SignedIn, Start, Stop, hello,
    scheme, site_of,
};
use serde::{Deserialize, Serialize};
use stencil_ui::{Document, NodeId, ui};
use uuid::Uuid;

use super::{brings, fills, known, locks, names, page, page_mut, seen, web, wishes};
use crate::control::out::{self, Out};
use crate::control::{Entry, can, switch};
use crate::float::Under;
use crate::nova::{HERE, Nova, now};
use crate::press::press;
use crate::start::Icon;

pub const PIECE: &str = "signed-in";
/// So many with only a password stand among the others.
const FEW: usize = 8;
/// So many seconds later the browser is asked once more to take away what a site keeps.
const AGAIN: f64 = 30.0;
const ANEW: &str = "site-password";
const ADDS: &str = "site-adds";
const NOT_FILLED: &str = concat!(hello!(), " didn't confirm, so nothing was filled in.");
const NOT_KEPT: &str = concat!(hello!(), " didn't confirm, so nothing was saved.");
pub(super) const CHANGED: &str = concat!(
    "Something on this computer changed how passwords are protected. It may have read those you saved since ",
    hello!(),
    " last asked you. Change them on their sites and save them again."
);
/// Where they lie. A Mac ties its key store to programs that Apple signed for, so there it is a file of Nova's.
#[cfg(target_os = "macos")]
macro_rules! lie {
    () => {
        "Passwords are stored in a file only this Mac can read"
    };
}
#[cfg(windows)]
macro_rules! lie {
    () => {
        "Passwords are stored in Windows Credential Manager"
    };
}
#[cfg(not(any(target_os = "macos", windows)))]
macro_rules! lie {
    () => {
        "Passwords are stored in this computer's credential store"
    };
}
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
    /// Where the person lets agents sign in without a question, and as whom: "Always here".
    #[serde(default)]
    always_as: Vec<(String, String)>,
    /// Since when they are signed in, or out. An earlier Nova did not say.
    #[serde(default)]
    at: Ms,
    /// The browser still has to take away what it keeps of them there. Until it says that it did they are not out, and as this
    /// lies on the disk, that is so after Nova was closed too.
    #[serde(default)]
    clears: bool,
    /// When it is asked for that the next time.
    #[serde(skip)]
    asks: f64,
}

impl Site {
    /// What the row says of it.
    fn says(&self, agents: Agents) -> &'static str {
        match (self.signed, agents) {
            (true, Agents::May) => "Signed in, agents can use it",
            (true, Agents::Ask) => "Signed in, agents ask first",
            (true, Agents::Never) => "Signed in, agents can't use it",
            _ if self.clears => "Signing out",
            _ if !self.marks.is_empty() => "Signed out",
            _ if self.doors.is_empty() && !self.starts.is_empty() => "Can open an app",
            _ if self.doors.is_empty() => "Not signed in, asked for a permission",
            _ => "Password saved",
        }
    }

    #[cfg(test)]
    pub fn quiet_for_a_test(&mut self, on: bool) {
        self.quiet = on;
    }

    #[cfg(test)]
    pub fn at_for_a_test(&mut self, at: Ms) {
        self.at = at;
    }

    /// The person was signed in there and is not any more, and did not want that.
    fn is_out(&self) -> bool {
        !self.signed && !self.quiet && !self.marks.is_empty()
    }

    /// Where its form stood.
    fn way_in(&self) -> &str {
        if self.form.is_empty() { &self.address } else { &self.form }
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
    /// What the engine here said of it is taken over up to there, see `Desk::signed_here`.
    heard: u64,
    /// Something is other than the engine knows it.
    news: bool,
    /// The person signed out of something, and another window has it to do.
    waits: bool,
    /// What the setting said when the browser heard of it last.
    uses: Option<(SignIns, BTreeMap<String, bool>)>,
    pub(super) logins: Option<Logins>,
    /// Who signs in where, as it was read last.
    names: HashMap<String, Result<Vec<String>, String>>,
    /// What the person let a site do, until Nova is closed, and whether it still may.
    may: Vec<(String, May, bool)>,
    /// Where the last sign-in for an agent came to nothing. "Always here" asks there, until one came to something.
    failed: BTreeSet<String>,
    /// The agents that may go to a site as the person this time.
    once: Vec<(ThingId, String)>,
    /// Those that may because agents may do all, by the road to their computer.
    freely: HashMap<String, Vec<(ThingId, String)>>,
    /// All that one has only a password for are listed.
    all_kept: bool,
    /// Where the person pressed "Sign in again", and to which site that leads: what is kept for it goes into its form.
    again: HashMap<ThingId, String>,
    /// All at which one is signed in are listed.
    all_on: bool,
    /// The row that is open in Connections, and whose password is typed anew.
    open: Option<String>,
    anew: Option<(String, String)>,
    /// Windows Hello has its question on the screen.
    hello_asks: bool,
    /// What else goes on once it is answered.
    after_hello: Vec<Box<dyn FnOnce(&mut Nova, Result<(), String>) + Send>>,
    /// The sign-ins for agents that are on their way, by their pages.
    tries: HashMap<ThingId, Trying>,
    has_hello: Has,
    /// What came out when it was asked last.
    opened: Opened,
    /// So many times passwords come in now from elsewhere.
    comes: usize,
    /// The question which password is right, that stands between the person and a sign-in, and about whom it is.
    first: Option<(u64, String, String)>,
    /// What is kept at the site that is open is sealed, as it was read last.
    sealed: bool,
    /// What Hello says in a test, one after the other, and how often it was asked.
    #[cfg(test)]
    pub hello: (std::collections::VecDeque<Hello>, u32),
    /// Its question stays on the screen until the test answers it.
    #[cfg(test)]
    pub hello_stands: Option<Vec<Box<dyn FnOnce(&mut Nova, Hello) + Send>>>,
    /// What comes of the next sign-ins that Nova makes in a test.
    #[cfg(test)]
    pub came: std::collections::VecDeque<Result<SignedIn, Stop>>,
    /// Whether the key of Hello is still there in a test. Nothing said: it is.
    #[cfg(test)]
    pub hello_holds: Option<Option<bool>>,
    /// The sites that were asked whether one is still signed in.
    #[cfg(test)]
    pub asked: Vec<String>,
    /// The sites at which the browser signed one out.
    #[cfg(test)]
    pub left: Vec<String>,
    /// What becomes of that in a test.
    #[cfg(test)]
    pub browser: Browser,
}

/// A browser in a test that is told to sign one out.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Browser {
    #[default]
    Does,
    Fails,
    /// It has no page yet, or is not done.
    Silent,
}

/// Whether this computer has Windows Hello.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Has {
    #[default]
    Unknown,
    None,
    /// The system did not say, so there can be one.
    Silent,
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
        let Some(one) = one else {
            if self.has_hello == Has::Unknown {
                self.has_hello = Has::Silent;
            }
            return;
        };
        if self.has_hello != Has::Unfit || !one {
            self.has_hello = if one { Has::One } else { Has::None };
        }
    }

    pub(super) fn has_hello(&self) -> Has {
        self.has_hello
    }

    /// Hello has its question on the screen.
    pub(super) fn asks(&self) -> bool {
        self.hello_asks
    }

    pub(super) fn opened(&self) -> Opened {
        self.opened
    }

    fn nothing_seals(&self) -> bool {
        matches!(self.has_hello, Has::None | Has::Unfit)
    }

    fn at(&mut self, address: &str) -> Option<&mut Site> {
        let site = site_of(address)?;
        self.all.iter_mut().find(|it| it.site == site)
    }

    /// "Always here" was for the password that went.
    fn asks_again(&mut self, door: &str) {
        self.all.iter_mut().for_each(|it| it.always_as.retain(|its| its.0 != door));
    }

    /// The key store says whether something is kept there. Where nothing is left the door goes, also from what this window knows
    /// of the site. One that cannot be read stays. Gives whether one went.
    fn settles(&mut self, all: &Logins, doors: impl IntoIterator<Item = String>) -> bool {
        let mut went = false;
        for door in doors {
            // What comes in now is on the list before it is there.
            if self.comes == 0 && all.names(&door).is_ok_and(|names| names.is_empty()) {
                self.asks_again(&door);
                self.all.iter_mut().for_each(|it| it.doors.retain(|its| *its != door));
                went |= self.kept.remove(&door);
            } else {
                self.told &= !self.kept.insert(door);
            }
        }
        self.told &= !went;
        went
    }

    /// What another window saw later than this one. Gives whether that is news. These the person signed out of here.
    fn takes_over(&mut self, all: &[SignedSite], outs: &[&SignOut], now: Ms) -> bool {
        let mut new = false;
        // A time that is still to come was written down while the clock was wrong. Nobody knows when it was, and then whoever is in
        // there has not come later than what the person says.
        self.all.iter_mut().filter(|it| it.at > now).for_each(|it| it.at = if it.signed { 0 } else { now });
        let mut own: HashMap<String, &mut Site> = self.all.iter_mut().map(|it| (it.site.clone(), it)).collect();
        let mut more = vec![];
        for it in all.iter().filter(|it| it.at <= now) {
            let Some(had) = own.get_mut(&it.site) else {
                let (site, address) = (it.site.clone(), it.address.clone());
                more.extend(it.on.then(|| Site { site, address, signed: true, at: it.at, ..Site::default() }));
                continue;
            };
            // A report cannot recall a deletion already queued in a browser that has not become ready yet.
            if had.clears {
                continue;
            }
            if it.at > had.at || it.at == had.at && it.on != had.signed {
                had.quiet = !it.on && (had.quiet || outs.iter().any(|out| is_of(out, &it.site) && out.at >= had.at));
                had.clears &= !it.on;
                (had.signed, had.at, new) = (it.on, it.at, true);
            }
        }
        new |= !more.is_empty();
        self.all.extend(more);
        new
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
pub(super) struct Memory(Mutex<HashMap<String, Vec<u8>>>);

impl Memory {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Keys for Memory {
    fn read(&self, of: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
        Ok(self.all().get(of).cloned().map(zeroize::Zeroizing::new))
    }
    fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
        self.all().insert(of.into(), bytes.into());
        Ok(())
    }
    fn remove(&self, of: &str) -> Result<(), String> {
        self.all().remove(of);
        Ok(())
    }
}

/// Where the system keeps them. A walk over the real window has a name of its own there.
fn keys(nova: &Nova) -> Arc<dyn Keys> {
    #[cfg(all(windows, feature = "harness"))]
    if let Ok(name) = std::env::var("NOVA_SITES_KEYS") {
        return Arc::new(nova_pages::SystemKeys::new(&name, "".as_ref()));
    }
    #[cfg(any(windows, target_os = "macos"))]
    if !nova.pretend && !cfg!(test) {
        return Arc::new(nova_pages::SystemKeys::new(&crate::setup::sites(), &nova.data.join("pages")));
    }
    Arc::new(Memory::default())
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

/// Whether the key with which it signs is still on this computer. Asks nobody. Where it is gone, or nobody knows, nothing new
/// is locked for it.
pub(super) fn holds(nova: &mut Nova, then: impl FnOnce(&mut Nova, Option<bool>) + Send + 'static) {
    let signs = seen(nova).locks.signs;
    let says = move |n: &mut Nova, there: Option<bool>| {
        // It signed since this was asked, perhaps with a new one.
        let there = if seen(n).locks.signs == signs { there } else { Some(true) };
        logins(n).locks(there);
        web(n).locks.holds = there;
        then(n, there);
    };
    #[cfg(test)]
    {
        let there = seen(nova).signed.hello_holds.unwrap_or(Some(true));
        says(nova, there);
    }
    #[cfg(all(feature = "harness", not(test)))]
    says(nova, pretends(false).filter(|it| it != "none").map(|_| true));
    #[cfg(not(any(test, feature = "harness")))]
    {
        #[cfg(any(windows, target_os = "macos"))]
        if !nova.pretend {
            // There Windows says that there is none, and it is at the computer itself all the same.
            if nova_first::remote() {
                return says(nova, None);
            }
            let post = nova.post();
            return logins(nova).hello_holds(move |there| post.send(move |n: &mut Nova| says(n, there)));
        }
        says(nova, None);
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
pub(super) fn looks_for_hello(nova: &mut Nova) {
    #[cfg(all(feature = "harness", not(test)))]
    {
        web(nova).signed.has(Some(pretends(false).is_some_and(|it| it != "none")));
    }
    #[cfg(all(any(windows, target_os = "macos"), not(any(test, feature = "harness"))))]
    if !nova.pretend && seen(nova).signed.has_hello != Has::Unfit {
        let post = nova.post();
        nova_pages::hello_there(move |is| post.send(move |n: &mut Nova| web(n).signed.has(is)));
    }
}

/// How those of one site lie there. What one can do about it stands above all sites.
fn lies(signed: &Signed) -> &'static str {
    if signed.sealed {
        concat!(lie!(), ", locked. ", hello!(), " opens them until this computer locks or sleeps.")
    } else {
        concat!(lie!(), ", not locked.")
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

/// Asks it each time, also when all is open already. `sure`: what goes on then leaves this computer, or comes from another one,
/// or is nothing without it. So a system that does not say whether it can ask counts as a no. What lies open is locked
/// afterwards: the person came for something else.
pub(super) fn says_hello(
    nova: &mut Nova,
    not: &'static str,
    sure: bool,
    then: impl FnOnce(&mut Nova, Result<(), String>) + Send + 'static,
) {
    web(nova).signed.hello_asks = true;
    let then = move |n: &mut Nova, done: Result<(), String>| {
        then(n, done.clone());
        for it in std::mem::take(&mut web(n).signed.after_hello) {
            it(n, done.clone());
        }
    };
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
        let mut opens = false;
        match says {
            Hello::Closed => return then(n, Err(not.into())),
            Hello::NoAnswer if sure => return then(n, Err(not.into())),
            Hello::NoAnswer => {}
            Hello::NotThere => signed.has_hello = Has::None,
            Hello::Unfit => signed.has_hello = Has::Unfit,
            Hello::Signed(it) => {
                signed.has_hello = Has::One;
                let doors: Vec<_> = signed.kept.iter().cloned().collect();
                match all.opens_since(&it, &doors, closed) {
                    Ok(opened) => {
                        (signed.opened, opens) = (opened, true);
                        let locks = &mut web(n).locks;
                        (locks.holds, locks.signs) = (Some(true), locks.signs + 1);
                        match opened {
                            Opened::Fine => {}
                            Opened::Reset => locks.reset = true,
                            Opened::Changed => n.warn(CHANGED, true),
                        }
                    }
                    // What is open can be filled in all the same. All else would go on as if it were locked.
                    Err(why) if not == NOT_FILLED => n.tell(why),
                    Err(why) => return then(n, Err(why)),
                }
            }
        }
        then(n, Ok(()));
        if opens {
            locks::looks(n);
            locks::asks_lately(n);
        }
    });
}

/// What it was opened for is done. Where the system does not say when the person goes it closes with that.
pub(super) fn was_used(nova: &mut Nova) {
    if seen(nova).signed.comes == 0 {
        logins(nova).was_used();
    }
}

/// So that what comes in can be compared with what is here. Goes on without Hello where there is none.
pub(super) fn opens(nova: &mut Nova, then: impl FnOnce(&mut Nova, Result<(), String>) + Send + 'static) {
    let signed = &seen(nova).signed;
    let (asks, unfit) = (signed.hello_asks, signed.has_hello == Has::Unfit);
    if logins(nova).is_open() || unfit {
        then(nova, Ok(()));
    } else if asks {
        then(nova, Err(NOT_KEPT.into()));
    } else {
        says_hello(nova, NOT_KEPT, false, then);
    }
}

/// Passwords from elsewhere go into the key store, on a thread of its own. Where they are for is on the disk before them: when
/// Nova ends midway none lies there that nobody finds.
pub(super) fn takes_in(
    nova: &mut Nova,
    all: Vec<nova_pages::others::Login>,
    then: impl FnOnce(&mut Nova, Result<nova_pages::Took, String>) + Send + 'static,
) {
    let names: Vec<_> = all.iter().map(|it| (it.origin.clone(), it.name.clone())).collect();
    web(nova).signed.comes += 1;
    doors(nova, &names);
    let kept = serde_json::to_vec(&seen(nova).signed.kept).unwrap_or_default();
    let ends = move |n: &mut Nova, took: Result<nova_pages::Took, String>| {
        let logins = logins(n);
        let signed = &mut web(n).signed;
        signed.comes -= 1;
        match &took {
            Ok(it) if it.lost == 0 => {}
            _ => _ = signed.settles(&logins, names.iter().map(|it| it.0.clone())),
        }
        let here = took.as_ref().map_or(vec![], |it| it.new.iter().chain(&it.here).cloned().collect());
        doors(n, &here);
        then(n, took);
        was_used(n);
    };
    nova.keep_now(DOORS, kept, move |n, written| {
        if !written {
            return ends(n, Err("This computer can't write to its disk, so nothing was imported.".into()));
        }
        let (logins, post) = (logins(n), n.post());
        std::thread::spawn(move || {
            let took = logins.keep_all(all, false);
            post.send(move |n: &mut Nova| ends(n, took));
        });
    });
}

/// The same as `sealing` for what the person waits for: it also hears that nothing opened. Where Hello does not say whether
/// it is there, what the person typed or brought is kept open and locked the next time. `sure`: what comes from another
/// computer is not.
pub(super) fn seals(nova: &mut Nova, sure: bool, then: impl FnOnce(&mut Nova, Result<(), String>) + Send + 'static) {
    let all = logins(nova);
    if all.is_open() {
        then(nova, Ok(()));
    } else if seen(nova).signed.hello_asks {
        then(nova, Err(NOT_KEPT.into()));
    } else if all.code() == Code::NoVault && !all.can_seal() {
        // One that was not set up can be there by now, and says at once when it is not.
        if seen(nova).signed.has_hello == Has::Unfit {
            return then(nova, Ok(()));
        }
        says_hello(nova, NOT_KEPT, sure, then);
    } else {
        holds(nova, move |n, there| match there {
            Some(true) => then(n, Ok(())),
            Some(false) => says_hello(n, NOT_KEPT, sure, then),
            None if sure => then(n, Err(NOT_KEPT.into())),
            None => then(n, Ok(())),
        });
    }
}

/// So that what is new can be sealed. Only the very first one has to ask for it.
pub(super) fn sealing(nova: &mut Nova, then: impl FnOnce(&mut Nova) + Send + 'static) {
    // A second press while the question stands there is the same press.
    let stands = seen(nova).signed.hello_asks;
    seals(nova, false, move |n, opened| match opened {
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
    signed.news = true;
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
    // "Always here" went with what they said of the site, in whichever window they took it back.
    let before = signed.uses.iter().flat_map(|it| &it.1);
    let back: Vec<_> = before.filter(|it| *it.1 && now.1.get(it.0) != Some(&true)).map(|it| it.0.clone()).collect();
    let back: Vec<_> = signed.all.iter_mut().filter(|it| !it.always_as.is_empty() && back.contains(&it.site)).collect();
    let less = !back.is_empty();
    back.into_iter().for_each(|it| it.always_as.clear());
    // What they let an agent do since then stays.
    if now.0 == SignIns::Never && !same.is_some_and(|it| it.0) {
        signed.once.clear();
    }
    signed.uses = Some(now);
    if less {
        keeps_sites(nova);
    }
    tells(nova);
}

/// Whether the person said this of the site.
fn is_of(out: &SignOut, site: &str) -> bool {
    match &out.of {
        OutOf::All => true,
        OutOf::Site(it) => it == site,
        _ => false,
    }
}

/// What this window knows and what the engine here keeps for all computers become one. And what the person signed out of, on
/// whichever computer, is done here, for the browser is in the windows: one of them does it, and without one it waits.
pub fn joins(nova: &mut Nova) {
    let Some((said, here, known)) = nova.desk.signed_here() else { return };
    let signed = &seen(nova).signed;
    if signed.heard == said && !signed.news && !(signed.waits && crate::over::calls(nova)) {
        return;
    }
    let (now, known, calls) = (now(), known.clone(), crate::over::calls(nova));
    let outs: Vec<_> = known.outs.iter().filter(|it| it.on == here && !it.stays).collect();
    if web(nova).signed.takes_over(&known.sites, &outs, now) {
        changed(nova);
    }
    let of_sites = |it: &&SignOut| it.waits() && matches!(it.of, OutOf::All | OutOf::Site(_));
    let waits: Vec<_> = outs.iter().copied().filter(of_sites).collect();
    // Who signed in after that stays.
    let leaves = |it: &&Site, out: &SignOut| (it.signed || !it.quiet) && it.at <= out.at && is_of(out, &it.site);
    if calls {
        let all = seen(nova).signed.all.iter().filter(|it| waits.iter().any(|out| leaves(it, out)));
        let all: Vec<_> = all.map(|it| it.site.clone()).collect();
        if !all.is_empty() && (super::start(nova) || cfg!(test)) {
            sign_out(nova, &all);
        }
    }
    let signed = &seen(nova).signed;
    let had: HashMap<_, _> = known.sites.iter().map(|it| (&it.site, it)).collect();
    let is_news = |it: &&Site| !it.clears && had.get(&it.site).map_or(it.signed, |had| it.at > had.at || had.at > now);
    let says =
        |it: &Site| SignedSite { site: it.site.clone(), address: it.address.clone(), on: it.signed, at: it.at }.plain();
    let new: Vec<_> = signed.all.iter().filter(is_news).filter_map(says).collect();
    // It is done once the browser has done it and the engine has heard of each, so that nobody is said to be in there for a
    // moment more.
    let stands = |out: &SignOut| known.sites.iter().any(|it| it.on && it.at <= out.at && is_of(out, &it.site));
    let open = |it: &Site, out: &SignOut| leaves(&it, out) || it.clears && is_of(out, &it.site);
    let is_done = |out: &&&SignOut| calls && !stands(out) && !signed.all.iter().any(|it| open(it, out));
    let done: Vec<_> = waits.iter().filter(is_done).map(|it| (*it).clone()).collect();
    if !new.is_empty() {
        nova.act(|d| d.say_sites(new));
    }
    if !done.is_empty() {
        nova.act(|d| d.say_done(done));
    }
    let signed = &mut web(nova).signed;
    (signed.heard, signed.news, signed.waits) = (said, false, !calls && !waits.is_empty());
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
    if it.clears {
        return;
    }
    (it.address, it.marks, it.signed, it.at) = (plain(address), marks, true, now());
    (it.quiet, it.clears) = (false, false);
    web(nova).signed.failed.retain(|at| site_of(at) != site_of(address));
    let it = &mut web(nova).signed.all[at];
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
        name = it.names.first().filter(|_| it.names.len() == 1 && to.is_some() && site_of(&it.origin) == to).cloned();
    }
    page.form = form;
    if let Some(name) = name {
        fills(nova, thing, &name);
    }
}

/// A page is there. Who is somewhere else than "Sign in again" leads to went on by themselves.
pub fn went_on(nova: &mut Nova, thing: ThingId, address: &str) {
    let again = &mut web(nova).signed.again;
    if again.get(&thing).is_some_and(|to| site_of(address).as_ref() != Some(to)) {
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
    web(nova).signed.again.extend(site_of(&to).map(|site| (thing, site)));
    #[cfg(test)]
    web(nova).did(thing, format_args!("go {to}"));
    seen(nova).with(thing, |pages, id| pages.go(id, &to));
    nova.focus_box();
}

/// The same from the list, in a tab of its own.
fn signs_in(nova: &mut Nova, to: &str) {
    let page = goes(nova, to);
    web(nova).signed.again.extend(site_of(to).map(|site| (page, site)));
}

/// At so many sites the person was signed in and is not any more.
pub fn out(nova: &Nova) -> usize {
    seen(nova).signed.all.iter().filter(|it| it.is_out()).count()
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
        (all[at].address, all[at].marks, all[at].signed, all[at].at) = (new.address, new.marks, true, now());
        all[at].clears = false;
    }
    changed(nova);
}

/// What came was taken out again: the sign-ins at these sites, and what was kept at these doors.
#[cfg(target_os = "macos")]
pub(super) fn all_go(nova: &mut Nova, sites: &[String], doors: &[String]) {
    let logins = logins(nova);
    let signed = &mut web(nova).signed;
    signed.names.clear();
    for it in signed.all.iter_mut().filter(|it| it.signed && sites.contains(&it.site)) {
        (it.signed, it.at) = (false, now());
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
    locks::recounts(nova);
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
            post.send(move |n: &mut Nova| still.iter().for_each(|still| stands(n, &site, *still)));
        });
    });
}

/// The browser says whether the person is signed in there. What it has still to take away says nothing of that.
pub(super) fn stands(nova: &mut Nova, site: &str, on: bool) {
    let all = &mut web(nova).signed.all;
    if let Some(it) = all.iter_mut().find(|it| it.site == site && it.signed != on && !it.clears) {
        (it.signed, it.at) = (on, now());
        changed(nova);
    }
}

/// A password lies here for somewhere.
pub fn keeps_any(nova: &Nova) -> bool {
    seen(nova).signed.all.iter().any(|it| !it.doors.is_empty())
}

/// All that Connections shows of them, by name. What the person left, keeps nothing and may nothing is no row.
pub fn sites(nova: &Nova) -> Vec<Site> {
    let signed = &seen(nova).signed;
    let mut all: Vec<_> = signed
        .all
        .iter()
        .filter(|it| {
            let is_row = it.signed || it.is_out() || it.clears || !it.doors.is_empty() || !it.starts.is_empty();
            is_row || says_later(nova, &it.site).is_some()
        })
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
    if !on {
        web(nova).signed.all.iter_mut().filter(|it| it.site == site).for_each(|it| it.always_as.clear());
        keeps_sites(nova);
    }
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
                    <span class="page-mine-is" title={format!("All agents can use your account on {site}")}>"Using your account"</span>
                } else if has {
                    <button class="act bare" title="The agent uses your account here. Click to stop" on:click={press(move |n| gives(n, thing, false))}>"Using your account"</button>
                } else {
                    <button class="act bare" title={TERMS} on:click={press(move |n| gives(n, thing, true))}>"Use my account"</button>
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
    locks::recounts(nova);
    nova.focus_box();
}

/// Their press on a name signs in with it.
fn fills(nova: &mut Nova, thing: ThingId, name: &str) {
    // Where the site leads afterwards can be another one.
    let at = page(nova, thing).map(|it| it.form.as_ref().map_or(&it.address, |form| &form.origin));
    let site = at.map(|at| known::site(at).to_owned()).unwrap_or_default();
    let of = name.to_owned();
    sign_in(nova, thing, name, move |n, came| says_came(n, thing, &site, &of, came));
}

/// Nova signs in on this page with what is kept for its very address, once: see `nova_pages::Pages::sign_in`. The first one
/// after the person came asks Windows Hello. `then` hears what came of it, and nothing where the page goes before or the
/// person said no to Hello, which is said to them.
pub fn sign_in(
    nova: &mut Nova,
    thing: ThingId,
    name: &str,
    then: impl FnOnce(&mut Nova, Result<SignedIn, Stop>) + Send + 'static,
) {
    let (all, name, at) = (logins(nova), name.to_owned(), door_of(nova, thing));
    let goes = move |n: &mut Nova| {
        // The page went somewhere else while Hello asked.
        if at != door_of(n, thing) {
            return;
        }
        let offer = all.lately().into_iter().find(|it| Some(&it.origin) == at.as_ref() && it.name == name);
        match offer {
            Some(offer) => asks_first(n, thing, offer, then),
            None => enters(n, thing, &name, then),
        }
    };
    once_open(nova, goes);
}

/// Without Hello nothing is sealed, unless it was there once.
fn once_open(nova: &mut Nova, then: impl FnOnce(&mut Nova) + Send + 'static) {
    let all = logins(nova);
    if all.is_open() || seen(nova).signed.nothing_seals() && !all.can_seal() {
        then(nova);
    } else {
        after_hello(nova, then);
    }
}

/// The very address of the form that stands there.
fn door_of(nova: &Nova, thing: ThingId) -> Option<String> {
    let page = page(nova, thing)?;
    let at = page.form.as_ref().map_or(&page.address, |it| &it.origin);
    let (scheme, rest) = at.split_once("://")?;
    Some(format!("{scheme}://{}", rest.split(['/', '?', '#']).next()?))
}

/// They typed another password there while all was closed. Which one is right is their word, and that one is sent. Without an
/// answer none is.
fn asks_first(
    nova: &mut Nova,
    thing: ThingId,
    offer: Offer,
    then: impl FnOnce(&mut Nova, Result<SignedIn, Stop>) + Send + 'static,
) {
    let (door, name) = (offer.origin.clone(), offer.name.clone());
    let goes = {
        let name = name.clone();
        move |n: &mut Nova| {
            web(n).signed.first = None;
            sign_in(n, thing, &name, then);
        }
    };
    let id = nova.yes_or_no(locks::asks_which(offer, Some(Box::new(goes))));
    web(nova).signed.first = Some((id, door, name));
}

/// That question stands there now.
pub(super) fn asks_it(nova: &Nova, offer: &Offer) -> bool {
    let first = seen(nova).signed.first.as_ref();
    first.is_some_and(|(id, door, name)| *door == offer.origin && *name == offer.name && nova.asks_or_does(*id))
}

fn enters(
    nova: &mut Nova,
    thing: ThingId,
    name: &str,
    then: impl FnOnce(&mut Nova, Result<SignedIn, Stop>) + Send + 'static,
) {
    // They can have switched it off while Hello asked.
    if !page(nova, thing).is_some_and(|it| fills::may(nova, &it.address)) {
        return;
    }
    #[cfg(test)]
    {
        web(nova).did(thing, format_args!("fill {name}"));
        if let Some(came) = web(nova).signed.came.pop_front() {
            hush(nova, thing);
            return then(nova, came);
        }
    }
    let post = nova.post();
    seen(nova).with(thing, |pages, id| {
        pages.sign_in(id, name, move |came| post.send(move |n: &mut Nova| then(n, came)));
    });
    hush(nova, thing);
}

// For an agent.

const CLOSED: &str = "The person doesn't let agents sign in there. Continue without it.";
const NOT_KEPT_THERE: &str = "Nova has no sign-in for this very address. If the work needs one, the person signs in here \
                              themself: yourTurn(\"why\").";
const STILL: &str = "The person said yes, and first has to open their passwords. You are still being signed in. Look at this \
                     page again shortly.";
const THEIRS_NOW: &str =
    "The person takes over here. End your turn: you hear when they give the page back. Then look again.";

/// Its program stopped at a form. What the person is asked, or why they are not.
pub(super) fn wants_in(nova: &mut Nova, thing: ThingId) -> Result<WantsIn, &'static str> {
    let address = page(nova, thing).map(|it| it.address.clone()).unwrap_or_default();
    let Some((origin, site)) = nova_pages::origin_of(&address).zip(site_of(&address)) else {
        return Err(NOT_KEPT_THERE);
    };
    if agents_at(nova, &site) == Agents::Never || !fills::may(nova, &address) {
        return Err(CLOSED);
    }
    let names = logins(nova).names(&origin).unwrap_or_default();
    if names.is_empty() {
        return Err(NOT_KEPT_THERE);
    }
    let all = &seen(nova).signed;
    let free = names.len() == 1
        && agents_at(nova, &site) == Agents::May
        && all.all.iter().any(|it| {
            it.site == site && !it.quiet && it.always_as.iter().any(|(at, as_whom)| *at == origin && *as_whom == names[0])
        })
        && !all.failed.contains(&origin)
        // Hello would ask somebody who may not sit there.
        && all.logins.as_ref().is_some_and(Logins::is_open);
    Ok(WantsIn { origin, names, free })
}

/// Who wants to be signed in where: the question of the engine, and how long it waits for an answer, in milliseconds.
#[derive(Clone, Copy)]
pub(super) struct For {
    pub page: ThingId,
    pub by: ThingId,
    pub ask: Uuid,
    pub limit: u32,
}

/// A sign-in for an agent that is on its way. The person can need longer for Hello than an agent can wait.
pub(super) struct Trying {
    of: Uuid,
    by: ThingId,
    waits: Option<Uuid>,
    /// It ended, and its agent has not heard that yet.
    heard: Option<PageAnswer>,
}

/// The person said yes, and no program runs on that page.
pub(super) fn signs_in_for(nova: &mut Nova, who: For, (origin, name): (&str, String), always: bool) {
    let For { page: thing, by, ask: of, .. } = who;
    web(nova).signed.tries.insert(thing, Trying { of, by, waits: None, heard: None });
    waits_for_it(nova, who);
    let Some(site) = site_of(origin) else { return ends(nova, thing, of, hears(&Err(Stop::Closed))) };
    let origin = origin.to_owned();
    let goes = move |n: &mut Nova, opened: Result<(), String>| {
        if !goes_on(n, thing, of) {
            return ends(n, thing, of, hears(&Err(Stop::Closed)));
        }
        if let Err(why) = opened {
            n.tell(why);
            return ends(n, thing, of, hears(&Err(Stop::Closed)));
        }
        let door = (origin.clone(), name.clone());
        enters_for(n, thing, by, &door, move |n, came| {
            came_for(n, (thing, by), &site, &origin, &name, always, &came);
            ends(n, thing, of, hears(&came));
        });
    };
    let all = logins(nova);
    if all.is_open() || seen(nova).signed.nothing_seals() && !all.can_seal() {
        return goes(nova, Ok(()));
    }
    // Whoever said yes may sit elsewhere, and hears where somebody has to go.
    says_where(nova, thing);
    if seen(nova).signed.hello_asks {
        // It has its question on the screen already, and one yes is enough.
        web(nova).signed.after_hello.push(Box::new(goes));
    } else {
        says_hello(nova, NOT_FILLED, false, goes);
    }
}

/// Its passwords are locked, and the talk says at which computer they are opened.
pub(super) fn says_where(nova: &mut Nova, page: ThingId) {
    let all = nova.desk.computers();
    let Some(here) = all.into_iter().find(|it| it.road == Some(HERE)).map(|it| it.name.to_owned()) else { return };
    let tells = Some(OnItsWay { page, opens: Some(format!("{HELLO} on {here}")), signed_in: false });
    nova.ask(page, Up::Paged { id: Uuid::new_v4(), answer: PageAnswer { tells, ..Default::default() } });
}

/// So long as this one can. Then it hears that it goes on.
fn waits_for_it(nova: &mut Nova, who: For) {
    let For { page, ask, limit, .. } = who;
    web(nova).signed.tries.get_mut(&page).into_iter().for_each(|it| it.waits = Some(ask));
    let post = nova.post();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(limit.into()));
        post.send(move |n: &mut Nova| {
            if let Some(it) = web(n).signed.tries.get_mut(&page).filter(|it| it.waits == Some(ask)) {
                it.waits = None;
                web(n).asked.remove(&ask);
                let answer = PageAnswer { text: STILL.into(), signs_in_still: true, ..Default::default() };
                n.ask(page, Up::Paged { id: ask, answer });
            }
        });
    });
}

/// Whether its agent still wants it. Who can wait no longer wants it all the same, but for one that the person stopped.
fn goes_on(nova: &Nova, page: ThingId, of: Uuid) -> bool {
    let Some(it) = seen(nova).signed.tries.get(&page).filter(|it| it.of == of) else { return false };
    it.waits.is_some() || nova.desk.thing(it.by).is_some_and(|it| it.mark != Mark::Stopped)
}

/// It is over. Where nobody waits now the talk hears it, and its agent when it looks again.
fn ends(nova: &mut Nova, page: ThingId, of: Uuid, answer: PageAnswer) {
    let Some(it) = web(nova).signed.tries.get_mut(&page).filter(|it| it.of == of) else { return };
    let waited = it.waits.take();
    it.heard = Some(answer);
    match waited {
        Some(ask) => says(nova, page, ask),
        None => tells_end(nova, page),
    }
}

fn says(nova: &mut Nova, page: ThingId, ask: Uuid) {
    let Some(answer) = web(nova).signed.tries.remove(&page).and_then(|it| it.heard) else { return };
    if web(nova).asked.remove(&ask).is_some() {
        nova.ask(page, Up::Paged { id: ask, answer });
    }
}

fn tells_end(nova: &mut Nova, page: ThingId) {
    let heard = seen(nova).signed.tries.get(&page).and_then(|it| it.heard.as_ref());
    let signed_in = heard.is_some_and(|it| it.signed_in);
    let tells = Some(OnItsWay { page, opens: None, signed_in });
    nova.ask(page, Up::Paged { id: Uuid::new_v4(), answer: PageAnswer { tells, ..Default::default() } });
}

/// The next program of the same agent on that page waits for the same sign-in. False: there is none.
pub(super) fn signs_in_still(nova: &mut Nova, who: For) -> bool {
    let is = seen(nova).signed.tries.get(&who.page).is_some_and(|it| it.by == who.by);
    if is {
        waits_for_it(nova, who);
    }
    is
}

/// It can be over already.
pub(super) fn says_how(nova: &mut Nova, page: ThingId) {
    let it = seen(nova).signed.tries.get(&page).filter(|it| it.heard.is_some());
    if let Some(ask) = it.and_then(|it| it.waits) {
        says(nova, page, ask);
    }
}

/// The person stopped the agent that waits for it.
pub(super) fn signs_in_no_more(nova: &mut Nova, ask: Uuid) {
    web(nova).signed.tries.retain(|_, it| it.waits != Some(ask));
}

/// Its agent is done there, or the person was there since then: what came of it is old by now.
pub(super) fn was_heard(nova: &mut Nova, page: ThingId) {
    web(nova).signed.tries.retain(|at, it| *at != page || it.heard.is_none());
}

fn enters_for(
    nova: &mut Nova,
    thing: ThingId,
    by: ThingId,
    (origin, name): &(String, String),
    then: impl FnOnce(&mut Nova, Result<SignedIn, Stop>) + Send + 'static,
) {
    #[cfg(test)]
    {
        web(nova).did(thing, format_args!("fill {name} at {origin} for {by:?}"));
        if let Some(came) = web(nova).signed.came.pop_front() {
            return then(nova, came);
        }
    }
    if seen(nova).id(thing).is_none() {
        return then(nova, Err(Stop::Closed));
    }
    let post = nova.post();
    seen(nova).with(thing, |pages, id| {
        pages.sign_in_for(id, by.0, origin, name, move |came| post.send(move |n: &mut Nova| then(n, came)));
    });
}

fn came_for(
    nova: &mut Nova,
    (thing, by): (ThingId, ThingId),
    site: &str,
    origin: &str,
    name: &str,
    always: bool,
    came: &Result<SignedIn, Stop>,
) {
    // Only what was filled in and sent shows that they meant it for this one.
    let always = always && matches!(came, Ok(SignedIn::In | SignedIn::Sent | SignedIn::Code | SignedIn::Unknown));
    if always {
        always_at(nova, site, (origin, name));
    }
    let always = always || agents_at(nova, site) == Agents::May;
    match came {
        Ok(SignedIn::In) => {
            web(nova).signed.failed.remove(origin);
            // The site kept nothing that Nova knows for a sign-in, and yet it took one.
            if !seen(nova).signed.all.iter().any(|it| it.site == site && it.signed) {
                self::came(nova, origin, Some(origin.into()), vec![]);
            }
            if !always {
                said(nova, by, site, SiteMay::Once);
            }
            return;
        }
        // It counts as signed in by now, and the person looks at it before this agent does.
        Ok(SignedIn::Sent) if !always => said(nova, by, site, SiteMay::Once),
        Ok(SignedIn::Code) | Err(Stop::Robot | Stop::More | Stop::Elsewhere(_) | Stop::Goes(_) | Stop::Press) => {
            if let Some(page) = page_mut(nova, thing).filter(|_| !always) {
                page.agreed = Some((by, site.to_owned()));
            }
        }
        Ok(SignedIn::Refused | SignedIn::Unknown) => {
            says_came(nova, thing, known::site(origin), name, came.clone());
        }
        // Nothing was tried there.
        Err(Stop::Moved(_)) => return,
        Ok(SignedIn::Sent) | Err(_) => {}
    }
    web(nova).signed.failed.insert(origin.into());
}

/// "Always here" is for this very address and this name, and for every agent.
fn always_at(nova: &mut Nova, site: &str, (origin, name): (&str, &str)) {
    let all = &mut web(nova).signed.all;
    if !all.iter().any(|it| it.site == site) {
        all.push(Site { site: site.into(), address: origin.into(), ..Site::default() });
    }
    sets(nova, site, |it| {
        it.always_as.retain(|it| it.0 != origin);
        it.always_as.push((origin.into(), name.into()));
    });
    let_agents(nova, site, true);
}

/// One of three things, or why it did not come so far. No name is in it, and no address but that of the page.
fn hears(came: &Result<SignedIn, Stop>) -> PageAnswer {
    let text = match came {
        Ok(SignedIn::In) => {
            "You are signed in, with the person's own sign-in. Change and send only what they asked for. Look at the page \
             first."
                .into()
        }
        Ok(SignedIn::Refused | SignedIn::Unknown) => {
            "The site said no to the sign-in. Nova won't try it again, and you don't either. If the work needs \
             it, hand the person this page once: yourTurn(\"why\")."
                .into()
        }
        Ok(SignedIn::Code) => format!("A code is needed. {THEIRS_NOW}"),
        Ok(SignedIn::Sent) => format!("It was sent, but Nova can't tell whether the site took it. {THEIRS_NOW}"),
        Err(Stop::Robot | Stop::More | Stop::Elsewhere(_) | Stop::Goes(_) | Stop::Press) => {
            format!("You aren't signed in yet: the site wants something that only the person can do. {THEIRS_NOW}")
        }
        Err(Stop::Moved(_)) => "You aren't signed in: the page is at another address now. Look at the page again.".into(),
        Err(Stop::NoForm) => "You aren't signed in: the form is gone. Look at the page again.".into(),
        Err(Stop::Silent) => "You aren't signed in: the site didn't respond.".into(),
        Err(Stop::Missing | Stop::Locked(_) | Stop::Closed) => {
            "You aren't signed in. Continue without it, and say at the end what it was for.".into()
        }
    };
    let signed_in = *came == Ok(SignedIn::In);
    PageAnswer { ok: signed_in, text, signed_in, ..Default::default() }
}

/// What the person reads of it, at the page where they pressed.
fn says_came(nova: &mut Nova, thing: ThingId, site: &str, name: &str, came: Result<SignedIn, Stop>) {
    nova.tell_at(
        thing,
        match came {
            Ok(SignedIn::In) if name.is_empty() => format!("Signed in to {site}."),
            Ok(SignedIn::In) => format!("Signed in to {site} as {name}."),
            Ok(SignedIn::Sent) => "Sent. Check the page.".into(),
            Ok(SignedIn::Refused) => format!("{site} didn't accept this password."),
            Ok(SignedIn::Unknown) => {
                format!("{site} doesn't know {}.", if name.is_empty() { "this name" } else { name })
            }
            Ok(SignedIn::Code) => format!("{site} asks for a code. Enter it to finish signing in."),
            // They know it, for they did it.
            Err(Stop::Closed) => return,
            // What Nova knows of it is written there, and the rest is theirs.
            Err(Stop::More) => return fills_in(nova, thing, name),
            Err(Stop::Goes(to)) if !to.is_empty() => return asks_anyway(nova, thing, name, &to),
            Err(Stop::Locked(why)) => locks::far(nova).map_or(why, Into::into),
            Err(why) => why.to_string(),
        },
    );
}

/// What is sent there goes to somebody else, and only the person can know whether that is theirs.
fn asks_anyway(nova: &mut Nova, thing: ThingId, name: &str, to: &str) {
    let (name, at) = (name.to_owned(), door_of(nova, thing));
    nova.yes_or_no(crate::float::Ask {
        sign: Icon::Key,
        title: format!("This form goes to {}.", said_site(to)),
        line: "Fill in anyway? Nova doesn't send it.".into(),
        yes: "Fill in",
        grave: true,
        does: Box::new(move |n, yes| {
            if at == door_of(n, thing) {
                fills_in(n, thing, &name);
            }
            yes.leaves(n);
        }),
        ..crate::float::Ask::default()
    });
}

/// Only writes it there. What is sent, and when, is the person's.
fn fills_in(nova: &mut Nova, thing: ThingId, name: &str) {
    let (name, at) = (name.to_owned(), door_of(nova, thing));
    once_open(nova, move |nova| {
        if at != door_of(nova, thing) {
            return;
        }
        #[cfg(test)]
        web(nova).did(thing, format_args!("write {name}"));
        let post = nova.post();
        seen(nova).with(thing, |pages, id| {
            pages.fill(id, &name, move |done| {
                if let Err(why) = done {
                    post.send(move |n: &mut Nova| n.tell(why));
                }
            });
        });
    });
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
    let others = out.as_ref().zip(nova_desk::connected::here(&nova.desk));
    let others = others.is_some_and(|(site, at)| !nova.desk.in_too(&What::Site(site.clone()), at).is_empty());
    let over = page(nova, thing).is_some_and(|p| p.hand.is_some());
    ui!(retain doc, at =>
        <div class="page-signs">
            if let Some((offer, form)) = it {
                <div class="page-sign" class:over-hand={over}>
                    if let Some(offer) = offer {
                        <div class="glass floats page-yours" role="group" aria-label="Save password">
                            <p>{asks(offer)}</p>
                            <span class="page-sign-acts">
                                <button class="act page-way" title="Never for this site" on:click={press(move |n| keeps(n, thing, false))}>"No"</button>
                                <button id={first_id(thing)} class="act page-way main page-does" title={format!("Saves it in {}", nova_pages::PLACE)} on:click={press(move |n| keeps(n, thing, true))}>"Save"</button>
                            </span>
                        </div>
                    } else if let Some(form) = form {
                        <div class="glass floats page-yours" role="group" aria-label="Fill in password">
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
                        <p>{format!("You're signed out of {site}")}</p>
                        <span class="page-sign-acts">
                            // Nova cannot tell who signed out from a sign-in that ran out, so it does nothing by itself.
                            if others { <button class="act page-way" data-does="everywhere" title="On all of your computers" on:click={press({ let site = site.clone(); move |n| asks_out(n, &site) })}>"Sign out everywhere"</button> }
                            <button id={first_id(thing)} class="act page-way main page-does" aria-label={format!("Sign in to {site} again")} on:click={press(move |n| signs_in_again(n, thing))}>"Sign in again"</button>
                            <button class="icon" title="Not now" aria-label="Not now" on:click={press(move |n| { sets(n, &site, |it| it.quiet = true); n.focus_box(); })}><i:x/></button>
                        </span>
                    </div>
                </div>
            }
        </div>
    )
}

/// An origin as one says it.
pub(super) fn said_site(origin: &str) -> &str {
    origin.split_once("://").map_or(origin, |(_, site)| site.strip_prefix("www.").unwrap_or(site))
}

fn asks(offer: &Offer) -> String {
    let site = said_site(&offer.origin);
    match (offer.name.is_empty(), offer.other) {
        (true, _) => format!("Save password for {site}?"),
        (_, true) => format!("Update password for {}?", offer.name),
        _ => format!("Save password for {} on {site}?", offer.name),
    }
}

// In Connections.

fn reads(nova: &mut Nova, site: &str) {
    let all = logins(nova);
    let signed = &mut web(nova).signed;
    let doors = signed.all.iter().find(|it| it.site == site).map_or(vec![], |it| it.doors.clone());
    signed.sealed = !doors.iter().any(|door| all.lies_open(door));
    signed.names.extend(doors.into_iter().map(|door| (door.clone(), all.names(&door))));
}

/// The site that is open, once more.
pub(super) fn reads_open(nova: &mut Nova) {
    if let Some(site) = seen(nova).signed.open.clone() {
        reads(nova, &site);
    }
}

/// Something of these was removed.
pub(super) fn went(nova: &mut Nova, doors: Vec<String>) {
    let all = logins(nova);
    let signed = &mut web(nova).signed;
    signed.names.clear();
    signed.settles(&all, doors);
    reads_open(nova);
    changed(nova);
    locks::looks(nova);
}

/// At these nothing lies.
pub(super) fn empty(nova: &mut Nova, doors: Vec<String>) {
    let all = logins(nova);
    if !doors.is_empty() && web(nova).signed.settles(&all, doors) {
        changed(nova);
    }
}

/// The list came in front.
pub fn look(nova: &mut Nova) {
    nova.heeds();
    locks::looks_in(nova);
    let all: Vec<_> = sites(nova).iter().filter(|it| !it.only_kept()).map(|it| it.address.clone()).collect();
    all.iter().for_each(|address| looks_at(nova, address));
}

fn toggle(nova: &mut Nova, site: &str) {
    let signed = &mut web(nova).signed;
    signed.anew = None;
    signed.open = if signed.open.as_deref() == Some(site) { None } else { Some(site.into()) };
    reads(nova, site);
    look(nova);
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
    signed.asks_again(door);
    signed.settles(&all, [door.to_owned()]);
    signed.names.insert(door.into(), all.names(door));
    // What agents may there was for this one, too, and so every window hears it.
    if let Some(site) = site_of(door).filter(|site| nova.desk.signed().get(site) == Some(&true)) {
        nova.act(|d| d.say_signed(&site, None));
        follows(nova);
    }
    changed(nova);
    locks::recounts(nova);
}

/// Another computer has still to sign out of it.
fn says_later(nova: &Nova, site: &str) -> Option<String> {
    nova.desk.says_later(&What::Site(site.into()))
}

/// The person presses it in the list or at its page.
fn asks_out(nova: &mut Nova, site: &str) {
    let Some(at) = nova_desk::connected::here(&nova.desk) else { return signs_out(nova, site) };
    let (what, name) = (What::Site(site.into()), site.to_owned());
    let it = Out { at, what, sign: Icon::Globe, name: name.clone(), line: String::new(), always: false };
    out::asks(nova, it, move |n, said| {
        said.goes(n);
        signs_out(n, &name);
    });
}

/// The person signs out of it on this computer.
pub(super) fn signs_out(nova: &mut Nova, site: &str) {
    let all = logins(nova);
    let signed = &mut web(nova).signed;
    let doors = signed.all.iter().find(|it| it.site == site).map_or(vec![], |it| it.doors.clone());
    signed.settles(&all, doors);
    // So its other windows hear that it was the person, and the other computers that it counts for no later sign-in.
    if let Some(here) = nova_desk::connected::here(&nova.desk).filter(|_| nova.desk.signed_here().is_some()) {
        nova.act(|d| d.sign_out(&What::Site(site.into()), &[here]));
    }
    sign_out(nova, &[site.to_owned()]);
}

fn sign_out(nova: &mut Nova, sites: &[String]) {
    for site in sites {
        #[cfg(target_os = "macos")]
        super::sign_ins::is_theirs(site);
        // A yes is for the sign-in that it was given for. A no stands.
        if nova.desk.signed().get(site) == Some(&true) {
            nova.act(|d| d.say_signed(site, None));
        }
    }
    for it in web(nova).signed.all.iter_mut().filter(|it| sites.contains(&it.site)) {
        (it.signed, it.agents, it.quiet, it.at) = (false, false, true, now());
        (it.clears, it.asks) = (true, 0.0);
        it.always_as.clear();
    }
    changed(nova);
    clears(nova);
}

/// The browser takes away what it keeps of the sites that the person signed out of. It can fail, or Nova is closed before it
/// did, so it is asked until it says that it is done. Gives when the next time is.
pub(super) fn clears(nova: &mut Nova) -> Option<f64> {
    let clock = nova.clock;
    let waits = |nova: &Nova| {
        let all = seen(nova).signed.all.iter().filter(|it| it.clears);
        all.map(|it| (it.asks, it.site.clone(), it.address.clone())).collect::<Vec<_>>()
    };
    let due: Vec<_> = waits(nova).into_iter().filter(|it| it.0 <= clock).collect();
    // Nobody may have opened a page since Nova started. Where there is no browser nothing is taken away.
    if !due.is_empty() && !super::start(nova) && !cfg!(test) {
        return None;
    }
    let asks = clock + AGAIN;
    let mut batch: Vec<(String, Box<dyn FnOnce() + 'static>)> = Vec::new();
    for (_, site, address) in due {
        web(nova).signed.all.iter_mut().filter(|it| it.site == site).for_each(|it| it.asks = asks);
        #[cfg(test)]
        if seen(nova).signed.browser == Browser::Does {
            web(nova).signed.left.push(site.clone());
            cleared(nova, &site, asks);
        }
        let post = nova.post();
        batch.push((address, Box::new(move || post.send(move |n: &mut Nova| cleared(n, &site, asks)))));
    }
    if !batch.is_empty()
        && let Some(pages) = seen(nova).pages.as_ref()
    {
        pages.sign_out_all(batch);
    }
    waits(nova).into_iter().map(|it| it.0).reduce(f64::min)
}

/// It did. What it was asked before they were in there once more does not count.
fn cleared(nova: &mut Nova, site: &str, asks: f64) {
    let all = &mut web(nova).signed.all;
    if let Some(it) = all.iter_mut().find(|it| it.site == site && it.clears && it.asks == asks) {
        it.clears = false;
        it.at = now();
        changed(nova);
    }
}

/// Which site these words are, by its address or its name, when they are one.
pub fn named(words: &str) -> Option<String> {
    nova_desk::words::address(words).map(|it| it.1).or_else(|| names::site(words).map(|it| it.name))
}

/// What was typed or pasted where one adds a site: its page is there, and one signs in as anywhere. What is no site is
/// looked for.
pub fn adds(nova: &mut Nova, words: &str) {
    let (words, known) = (words.trim(), &seen(nova).known);
    if words.is_empty() {
        return;
    }
    let to = nova_desk::words::address(words).map(|it| it.0);
    let to = to.or_else(|| names::site(words).map(|it| it.address));
    let to = to.or_else(|| known.meant(words, now()).map(|it| it.address.clone()));
    if let Some(to) = to.or_else(|| nova.desk.search(words).map(|it| it.0)) {
        goes(nova, &to);
    }
    nova.later(|doc, _| {
        if let Some(field) = doc.get_element_by_id(ADDS) {
            doc.set_input_value(field, "");
        }
    });
}

/// There is something to say about websites.
pub fn has_any(nova: &Nova) -> bool {
    !sites(nova).is_empty() || fills::any(nova)
}

/// A row for each site.
pub fn rows(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let mut all = sites(nova);
    let any = !all.is_empty();
    let signed = &seen(nova).signed;
    let open = signed.open.as_deref();
    // Hundreds can come over from another browser. Those where one is signed in are not lost among them.
    let kept = all.iter().filter(|it| it.only_kept()).count();
    let folds = kept > FEW && !signed.all_kept;
    all.retain(|it| !folds || !it.only_kept());
    let (out, all): (Vec<_>, Vec<_>) = all.into_iter().partition(Site::is_out);
    let (on, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.signed);
    let more = if out.is_empty() { "" } else { " more" };
    let (many_on, all_on) = (format!("{}{more} are on", on.len()), signed.all_on);
    let list = |doc: &mut Document, at: NodeId, all: &[Site]| {
        ui!(retain doc, at =>
            <div>
                for it in all.iter(), key = it.site.clone() {
                    <div>{|doc: &mut Document, at| row(doc, at, nova, it, open == Some(&it.site))}</div>
                }
            </div>
        )
    };
    ui!(retain doc, at =>
        <div class="plug-sites" role="group" aria-label="Websites">
            <div class="site-adds">{|doc: &mut Document, at| Entry { id: ADDS, name: "Website address or name", begins: "", secret: false, types: None, enter: Rc::new(adds), leave: None }.draw(doc, at)}</div>
            if any {
                <div class="plug-kind">{|doc: &mut Document, at| brings::button(doc, at, nova)}</div>
            }
            <div>{|doc: &mut Document, at| locks::draw(doc, at, nova)}</div>
            <div>{|doc: &mut Document, at| list(doc, at, &out)}</div>
            // A line for one alone would be as long as its row.
            if on.len() > 1 {
                <div class="row-of plug-row">
                    <div class="plug-line">
                        <button id="all-on" class="entry plug-entry" aria-expanded={all_on.to_string()} on:click={press(|n| { let it = &mut web(n).signed; it.all_on = !it.all_on; })}>
                            <i class="plug-mark all-on"><i:{if all_on { Icon::ChevronDown12 } else { Icon::ChevronRight12 }}/></i>
                            <span class="plug-what"><b>{many_on}</b></span>
                            <span class="plug-end good"><i:check/></span>
                        </button>
                    </div>
                </div>
                <div>{|doc: &mut Document, at| crate::unroll::rolls(doc, at, all_on, |doc, at| list(doc, at, &on))}</div>
            } else {
                <div>{|doc: &mut Document, at| list(doc, at, &on)}</div>
            }
            <div>{|doc: &mut Document, at| list(doc, at, &rest)}</div>
            if folds {
                <div class="centre-ends"><button id="all-kept" class="act bare need-quiet" on:click={press(|n| web(n).signed.all_kept = true)}>{format!("Show {kept} websites with saved passwords")}</button></div>
            }
            if any || fills::any(nova) { <div>{|doc: &mut Document, at| fills::draw(doc, at, nova)}</div> }
        </div>
    )
}

fn row(doc: &mut Document, at: NodeId, nova: &Nova, it: &Site, open: bool) -> NodeId {
    let later = says_later(nova, &it.site);
    let (tick, says) = (it.signed && later.is_none(), it.says(agents_at(nova, &it.site)));
    let says = later.unwrap_or_else(|| says.into());
    let heard = format!("{}, {says}", it.site);
    let icon = seen(nova).known.icon(&it.address);
    let site = || it.site.clone();
    let can = !it.signed && !it.clears && !(it.doors.is_empty() && it.marks.is_empty());
    ui!(retain doc, at =>
        <div id={format!("site-{}", it.site)} class="row-of plug-row" class:open={open} role="group" aria-label={heard.clone()}>
            <div class="plug-line">
                <button class="entry plug-entry" aria-expanded={open.to_string()} aria-label={heard} on:click={press({ let site = site(); move |n| toggle(n, &site) })}>
                    <i class="plug-mark">{|doc: &mut Document, at| super::icon::boxes(doc, at, icon)}</i>
                    <span class="plug-what"><b class:fades={!open}>{&it.site}</b>if !tick { <span class:fades={!open}>{says}</span> }</span>
                    if it.signed { <span class="plug-end good"><i:check/></span> }
                </button>
                if can {
                    <button class="act bare plug-no" aria-label={format!("Sign in to {}", it.site)} on:click={press({ let to = it.way_in().to_owned(); move |n| signs_in(n, &to) })}>"Sign in"</button>
                }
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="entry-more plug-more">{|doc: &mut Document, at| more(doc, at, nova, it)}</div>))}
        </div>
    )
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
fn more(doc: &mut Document, at: NodeId, nova: &Nova, it: &Site) -> NodeId {
    let signed = &seen(nova).signed;
    let kept: Vec<(&String, &String)> = it
        .doors
        .iter()
        .filter_map(|door| Some((door, signed.names.get(door)?.as_ref().ok()?)))
        .flat_map(|(door, names)| names.iter().map(move |name| (door, name)))
        .collect();
    let trouble = it.doors.iter().find_map(|door| signed.names.get(door)?.as_ref().err());
    let agents = agents_at(nova, &it.site) == Agents::May;
    let (never, knows) = (it.never, it.signed || !it.doors.is_empty());
    let may = may_of(nova, Some(&it.site));
    let once = signed.once.iter().filter(|(_, site)| *site == it.site);
    let once: Vec<_> = once.map(|(by, _)| (*by, nova.desk.look(View::Thing(*by)).name)).collect();
    let site = || it.site.clone();
    ui!(retain doc, at =>
        <div class="centre-says">
            if knows {
                <div class="connected-line"><span>"Agents can use your account"</span>
                    {|doc: &mut Document, at| { let site = site(); switch(doc, at, &format!("agents-{}", it.site), &format!("Agents can use your account on {}", it.site), agents, move |n| let_agents(n, &site, !agents)) }}
                </div>
                if agents { <p class="connected-when">{TERMS}</p> } else if it.signed { <p class="connected-when">{it.says(agents_at(nova, &it.site))}</p> }
            }
            for (by, name) in once.iter(), key = by.0 {
                <div class="connected-line"><span>{format!("{name} can use it this time")}</span>
                    {|doc: &mut Document, at| { let (by, site) = (*by, site()); switch(doc, at, &format!("once-{by}"), &format!("{name} can use your account on {} this time", it.site), true, move |n| said(n, by, &site, SiteMay::No)) }}
                </div>
            }
            if let Some(why) = trouble { <p>{why}</p> }
            for (door, name) in kept.iter().copied(), key = format!("{door} {name}") {
                <div class="site-kept">
                    <div class="connected-line"><span>{called(name)}</span>
                        <span>{|doc: &mut Document, at| { let whose = (door.clone(), name.clone()); can(doc, at, "anew", "Change password", move |n| anew(n, Some(whose.clone()))) }}</span>
                        <span>{|doc: &mut Document, at| { let (door, name) = (door.clone(), name.clone()); can(doc, at, "forget", "Delete password", move |n| forget(n, &door, &name)) }}</span>
                    </div>
                    if signed.anew.as_ref().is_some_and(|(d, n)| d == door && n == name) {
                        <div>{|doc: &mut Document, at| {
                            let (door, name) = (door.clone(), name.clone());
                            let enter = Rc::new(move |n: &mut Nova, words: &str| writes(n, &door, &name, words));
                            Entry { id: ANEW, name: "New password", begins: "", secret: true, types: None, enter, leave: Some(|n| anew(n, None)) }.draw(doc, at)
                        }}</div>
                    }
                </div>
            }
            if !kept.is_empty() { <p class="connected-when">{lies(signed)}</p> }
            for (origin, what, on) in may.iter(), key = format!("{origin} {what:?}") {
                <div class="connected-line"><span>{format!("{} can {}", known::site(origin), wishes::may(*what))}</span>
                    {|doc: &mut Document, at| { let (origin, what, on) = (origin.clone(), *what, *on); switch(doc, at, &format!("may-{what:?}-{}", known::site(&origin)), &format!("{} can {}", known::site(&origin), wishes::may(what)), on, move |n| lets(n, &origin, what, !on)) }}
                </div>
            }
            if !may.is_empty() { <p class="connected-when">"Until you quit Nova"</p> }
            for one in it.starts.iter(), key = format!("{} {}", one.0, one.1) {
                <div class="connected-line"><span>{format!("{} can open {}", known::site(&one.0), one.2)}</span>
                    {|doc: &mut Document, at| { let (site, one) = (site(), one.clone()); switch(doc, at, &format!("starts-{}-{}", one.1, one.0), &format!("{} can open {}", known::site(&one.0), one.2), true, move |n| sets(n, &site, |it| it.starts.retain(|had| *had != one))) }}
                </div>
            }
            <div class="centre-ways">
                <span>{|doc: &mut Document, at| { let address = it.address.clone(); can(doc, at, "open", "Open", move |n| _ = goes(n, &address)) }}</span>
                if it.signed { <span>{|doc: &mut Document, at| { let site = site(); can(doc, at, "sign-out", "Sign out", move |n| asks_out(n, &site)) }}</span> }
                if it.is_out() { <span>{|doc: &mut Document, at| { let site = site(); can(doc, at, "stays-out", "Stay signed out", move |n| sets(n, &site, |it| it.quiet = true)) }}</span> }
                if never { <span>{|doc: &mut Document, at| { let site = site(); can(doc, at, "ask-again", "Offer to save the password again", move |n| sets(n, &site, |it| it.never = false)) }}</span> }
            </div>
        </div>
    )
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
        n.tell(done.map_or_else(|why| why, |()| "Password updated".into()));
        let site = web(n).signed.of_door(&door).map(|it| it.site.clone());
        site.iter().for_each(|site| reads(n, site));
    });
    anew(nova, None);
}

#[cfg(test)]
mod pending_signed_tests {
    use super::*;

    #[test]
    fn signed_a_later_window_report_does_not_cancel_queued_cookie_deletion() {
        let mut signed = Signed::default();
        signed.all.push(Site {
            site: "shop.example".into(),
            address: "https://shop.example".into(),
            clears: true,
            at: 10,
            ..Site::default()
        });
        let reported =
            SignedSite { site: "shop.example".into(), address: "https://shop.example".into(), on: true, at: 20 };
        signed.takes_over(&[reported.clone()], &[], 30);
        assert!(signed.all[0].clears, "no browser has acknowledged deletion");
        assert!(!signed.all[0].signed, "the queued deletion still owns the old cookies");
        // Once deletion finishes at t=25, the earlier report (t=20) still cannot flip it back to signed in.
        signed.all[0].clears = false;
        signed.all[0].at = 25;
        signed.takes_over(&[reported], &[], 30);
        assert!(!signed.all[0].signed, "an earlier report never outranks finished cookie deletion");
    }
}
