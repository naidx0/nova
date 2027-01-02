//! The passwords and the sign-ins that the person has in another browser of this Mac, straight out of that browser: the line of
//! the passwords in "Set up this computer". Nova asks once whose, and then the system asks the person in its own window. No
//! agent can begin it, ask for it or see it, and it can be undone until Nova closes.

use std::cell::RefCell;
use std::collections::HashSet;
use std::mem::take;
use std::sync::Arc;

use nova_desk::SignIns as SignInsFor;
use nova_pages::Logins;
use nova_pages::others::Login;
use nova_pages::signins::{Cookie, Named, No, Person, SignIns, Took, Why, site_at};
use stencil_ui::{Document, NodeId, ui};

use super::brings::{self, count};
use super::set_up::{self, End, Keys, by_file, its, mine, row};
#[cfg(test)]
use super::web;
use super::{seen, signed, start};
use crate::nova::{Nova, Post};
use crate::press::press;
use crate::rove;
use crate::signs::boxed::{Of, boxed};
use crate::start::Icon;

/// Where the line is with it.
pub(super) enum Is {
    /// The one question of Nova, with the one of these people whose they are. Nobody until it is known who shares that browser.
    Asks(Vec<Person>, usize),
    /// The system asks the person. Whoever closes the line now says no.
    Opens,
    /// Both heard a yes. This goes on when the menu is closed.
    Comes,
    Came(String),
    Wrong(String),
}

/// What the other browser and Nova's own engine say, in a test. No test reaches the keychain.
#[cfg(test)]
#[derive(Default)]
pub(super) struct SignsIn {
    pub theirs: Option<Box<dyn FnOnce() -> Result<SignIns, Why> + Send>>,
    pub took: Option<Took>,
    /// The engine takes its time: what comes then lies here until the test says it.
    pub slow: Option<Box<dyn FnOnce() + Send>>,
    pub is_slow: bool,
    /// Whose were asked for.
    pub whose: Vec<String>,
    /// What was to go out again, and what did not go.
    pub out: Vec<Named>,
    pub stuck: Vec<Named>,
}

/// What came, without a value that came.
#[derive(Default)]
struct Came {
    from: Vec<&'static str>,
    cookies: Vec<Named>,
    /// What stood in the place of some of them.
    before: Vec<Cookie>,
    sites: Vec<String>,
    /// The windows that have these sites in their list.
    lists: Vec<Post>,
}

thread_local! {
    /// One for all windows, until Nova closes.
    static CAME: RefCell<Came> = RefCell::default();
}

impl Came {
    /// Something can still be undone.
    fn is_left(&self) -> bool {
        !self.cookies.is_empty() || !Logins::came_at().is_empty()
    }
}

/// The person signed in or out at this site themself, in any window. What is there now is theirs, and no Undo takes it.
pub(super) fn is_theirs(site: &str) {
    let others = |host: &str| site_at(host).as_deref() != Some(site);
    CAME.with_borrow_mut(|came| {
        came.cookies.retain(|it| others(&it[0]));
        came.before.retain(|it| others(&it.host));
        came.sites.retain(|it| it != site);
    });
}

/// Turned off in another window meanwhile. A yes to what is off brings nothing.
fn is_off(nova: &mut Nova) -> bool {
    let off = !set_up::straight(nova);
    if off {
        let all = mine(nova);
        (all.keys, all.waits) = (Keys::Rests, None);
    }
    off
}

/// The line opens with the question of Nova.
pub(super) fn asks(nova: &mut Nova) {
    let Some(from) = its(nova).from().map(|it| it.other.clone()) else { return };
    let (alive, post) = (Arc::new(()), nova.post());
    let still = Arc::downgrade(&alive);
    let all = mine(nova);
    (all.keys, all.waits) = (Keys::Straight(Is::Asks(vec![], 0)), Some(alive));
    std::thread::spawn(move || {
        let people = from.people();
        post.send(move |n: &mut Nova| {
            if still.strong_count() > 0 {
                mine(n).keys = Keys::Straight(Is::Asks(people, 0));
            }
        });
    });
}

fn asks_of(nova: &mut Nova, at: usize) {
    if mine(nova).turns_to(at) {
        asks(nova);
    }
}

fn asks_whose(nova: &mut Nova, at: usize) {
    if let Keys::Straight(Is::Asks(_, which)) = &mut mine(nova).keys {
        *which = at;
    }
}

/// Beside the window: the system waits there for the person.
fn opens(nova: &mut Nova) {
    if is_off(nova) {
        return;
    }
    let all = mine(nova);
    let Keys::Straight(Is::Asks(people, which)) = &all.keys else { return };
    let person = people.get(*which).cloned();
    let (Some(person), Some(waits), Some(from)) = (person, &all.waits, all.from()) else { return };
    let (from, still, post) = (from.other.clone(), Arc::downgrade(waits), nova.post());
    mine(nova).keys = Keys::Straight(Is::Opens);
    let name = from.name;
    #[cfg(not(test))]
    let get = move || from.sign_ins(&person, true);
    #[cfg(test)]
    let get = {
        let signs = &mut web(nova).brings.signs;
        signs.whose.push(person.name);
        signs.theirs.take().expect("a test says what is there")
    };
    std::thread::spawn(move || {
        let it = get();
        post.send(move |n: &mut Nova| match it {
            _ if still.strong_count() == 0 || is_off(n) => {}
            Ok(it) => comes(n, name, it),
            Err(why) => ends(n, Is::Wrong(says(name, why))),
        });
    });
}

fn ends(nova: &mut Nova, it: Is) {
    let all = mine(nova);
    (all.keys, all.waits) = (Keys::Straight(it), None);
}

fn says(name: &str, why: Why) -> String {
    match why {
        Why::Key(No::Denied) => "You declined, so nothing was imported.".into(),
        Why::Key(No::Shut) => "The keychain is locked, so nothing was imported.".into(),
        Why::Key(No::Missing) => format!("{name} has no key on this Mac, so nothing was imported."),
        Why::Key(No::Other(why)) => format!("macOS said {why}, so nothing was imported."),
        Why::WrongKey => format!("The key for {name} didn't work, so nothing was imported."),
        Why::Strange => format!("Nova can't read this version of {name}, so nothing was imported."),
    }
}

/// Who has to say that passwords may be sealed is asked first. After a no there nothing came, as after the other two.
fn comes(nova: &mut Nova, from: &'static str, it: SignIns) {
    ends(nova, Is::Comes);
    if it.logins.is_empty() {
        return goes_in(nova, from, it);
    }
    signed::seals(nova, false, move |n, opened| match opened {
        Ok(()) if is_off(n) => {}
        Ok(()) => goes_in(n, from, it),
        Err(why) => ends(n, Is::Wrong(why)),
    });
}

/// Into the engine first. Only what it really has counts.
fn goes_in(nova: &mut Nova, from: &'static str, it: SignIns) {
    let (post, logins, left) = (nova.post(), it.logins, it.left);
    let then = move |took: Result<Took, String>| {
        post.send(move |n: &mut Nova| match took {
            Ok(took) => came(n, from, took, logins, left),
            Err(why) => ends(n, Is::Wrong(why)),
        });
    };
    #[cfg(test)]
    {
        let signs = &mut web(nova).brings.signs;
        if let Some(took) = signs.took.take() {
            if signs.is_slow {
                signs.slow = Some(Box::new(move || then(Ok(took))));
                return;
            }
            return then(Ok(took));
        }
    }
    start(nova);
    match &seen(nova).pages {
        Some(pages) => pages.takes_in(it.cookies, then),
        None => then(Err("Web pages can't be shown here, so nothing was imported.".into())),
    }
}

/// `left`: so many did not open.
fn came(nova: &mut Nova, from: &'static str, took: Took, logins: Vec<Login>, left: usize) {
    if logins.is_empty() {
        return all_came(nova, from, took, Ok(nova_pages::Took::default()), left);
    }
    signed::takes_in(nova, logins, move |n, kept| all_came(n, from, took, kept, left));
}

fn all_came(nova: &mut Nova, from: &'static str, took: Took, kept: Result<nova_pages::Took, String>, left: usize) {
    // A Mac has one file for all, so there none is left out.
    let (new, lost, coded) = kept.map_or_else(|why| (vec![], Some(why), 0), |it| (it.new, None, it.coded.len()));
    let passwords = new.len();
    // Of the others nothing says whether one is signed in there. They came all the same.
    let (signs, others): (Vec<_>, Vec<_>) = took.sites.into_iter().partition(|it| !it.marks.is_empty());
    let sites: Vec<_> = signs.iter().map(|it| it.site.clone()).collect();
    signed::all_came(nova, signs);
    let any = !took.cookies.is_empty() || passwords > 0;
    if any {
        let list = nova.post();
        CAME.with_borrow_mut(|all| {
            // What was brought before can still be undone with this.
            if !all.is_left() {
                *all = Came::default();
            }
            // Of one that comes once more, what was there before the first one is what comes back.
            let again: HashSet<_> = all.cookies.iter().cloned().collect();
            all.before.extend(took.before.into_iter().filter(|it| !again.contains(&it.named())));
            all.cookies.extend(took.cookies.into_iter().filter(|it| !again.contains(it)));
            all.sites.extend(sites.iter().cloned());
            all.lists.push(list);
            if !all.from.contains(&from) {
                all.from.push(from);
            }
        });
        Logins::came(new);
    }
    let all = [(sites.len(), "sites"), (passwords, "passwords")];
    let all: Vec<_> = all.into_iter().filter(|it| it.0 > 0).map(|(many, what)| count(many, what)).collect();
    let (says, tells) = match all.join(", ") {
        all if !sites.is_empty() => (all.clone(), format!("Signed in to {all}")),
        all if !all.is_empty() => (all.clone(), format!("Imported {all}")),
        _ if any && !others.is_empty() => {
            let all = count(others.len(), "sites");
            (format!("{all}. Check that you're signed in there"), format!("Imported {all}"))
        }
        _ => {
            let why = match (lost, took.kept.is_empty()) {
                (Some(why), _) => why,
                (None, _) if coded > 0 => format!("{}. Enter it first.", brings::coded_says(coded)),
                (None, true) => format!("No sign-ins found in {from}."),
                (None, false) => "You're already signed in here.".into(),
            };
            return ends(nova, Is::Wrong(why));
        }
    };
    brings::done(nova);
    nova.tell_undo(tells, undoes);
    // Google ties a sign-in to the browser in which it was made.
    let more = match lost {
        Some(why) => format!(". Passwords weren't imported: {why}"),
        None if coded > 0 => format!(". {}", brings::coded_says(coded)),
        None if left + took.missing > 0 => ". Some sites may ask you to sign in again".into(),
        None if sites.iter().any(|it| it == "google.com") => ". Google may ask you to sign in again".into(),
        None => String::new(),
    };
    ends(nova, Is::Came(says + &more));
}

/// But for what the person made theirs since then. What does not go now can be pressed again.
fn undoes(nova: &mut Nova) {
    let doors = Logins::came_at();
    let why = signed::logins(nova).takes_back().err();
    let (cookies, before, sites, lists) =
        CAME.with_borrow_mut(|it| (take(&mut it.cookies), take(&mut it.before), it.sites.clone(), it.lists.clone()));
    for list in lists {
        let (sites, doors) = (sites.clone(), doors.clone());
        list.send(move |n: &mut Nova| {
            signed::all_go(n, &sites, &doors);
            if matches!(its(n).keys, Keys::Straight(Is::Came(_))) {
                mine(n).keys = Keys::Rests;
            }
        });
    }
    takes_out(nova, cookies, before);
    why.into_iter().for_each(|why| nova.tell(why));
}

/// Out of the engine, which says what is still there.
fn takes_out(nova: &mut Nova, cookies: Vec<Named>, before: Vec<Cookie>) {
    if cookies.is_empty() {
        return;
    }
    let post = nova.post();
    let then = move |left: Vec<Named>| {
        if !left.is_empty() {
            post.send(move |n: &mut Nova| {
                CAME.with_borrow_mut(|it| it.cookies.extend(left));
                n.tell_undo("Some sign-ins couldn't be removed", undoes);
            });
        }
    };
    #[cfg(test)]
    {
        let signs = &mut web(nova).brings.signs;
        signs.out.extend(cookies);
        drop(before);
        then(take(&mut signs.stuck));
    }
    #[cfg(not(test))]
    {
        start(nova);
        match &seen(nova).pages {
            Some(pages) => pages.takes_out(cookies, before, then),
            None => then(cookies),
        }
    }
}

/// What a yes means, in the question of Nova.
fn means(nova: &Nova, from: &str) -> String {
    let agents = match nova.desk.sign_ins() {
        SignInsFor::Everywhere => "Agents can use them too.",
        SignInsFor::Ask => "An agent asks you before it uses one.",
        SignInsFor::Never => "Agents can't use them.",
    };
    format!("macOS asks you once. Passkeys stay in {from}, and your current sign-ins here don't change. {agents}")
}

/// The line of the passwords, as long as it is about this. None: they come over a file.
pub(super) fn line(doc: &mut Document, at: NodeId, nova: &Nova) -> Option<NodeId> {
    let all = its(nova);
    let from = all.from()?.other.name;
    let end = match &all.keys {
        Keys::Rests if set_up::straight(nova) => End::Says(format!("From {from}")),
        Keys::Straight(it) => match it {
            Is::Asks(..) => End::Says(format!("From {from}")),
            Is::Opens => End::Works("Waiting for macOS"),
            Is::Comes => End::Works("Importing"),
            Is::Came(says) => End::Tick(String::new(), Some(says.clone())),
            Is::Wrong(why) => End::More(vec![why.clone()], "Try again"),
        },
        _ => return None,
    };
    let sign = |doc: &mut Document, at| boxed(doc, at, Of::Keys, Icon::Key);
    Some(ui!(retain doc, at =>
        <div class="set-more">
            {|doc: &mut Document, at| row(doc, at, "set-passwords", sign, "Passwords and sign-ins", end, set_up::asks)}
            if let Keys::Straight(Is::Asks(people, which)) = &all.keys {
                <div id="set-passwords-part" class="set-part">
                    if all.several() { {|doc: &mut Document, at| set_up::which(doc, at, all, asks_of)} }
                    if people.len() > 1 { {|doc: &mut Document, at| {
                        let each = people.iter().enumerate().map(|(n, it)| (format!("set-who-{n}"), it.name.clone(), n));
                        rove::several(doc, at, "Which profile", "several set-from set-who", each, *which, asks_whose)
                    }} }
                    <p class="set-under">{means(nova, from)}</p>
                    <div class="set-ways">
                        <button id="set-by-file" class="act bare" on:click={press(by_file)}>"From a file"</button>
                        <button id="set-signs" class="act main" disabled={people.is_empty()} on:click={press(opens)}>"Import"</button>
                    </div>
                </div>
            }
        </div>
    ))
}

/// In the settings, as long as something of it can be undone.
pub(super) fn undo(doc: &mut Document, at: NodeId) -> NodeId {
    let from = CAME.with_borrow(|it| it.is_left().then(|| it.from.join(" and ")));
    ui!(retain doc, at =>
        <div>if let Some(from) = from {
            <div class="settings-line"><span>{format!("You can undo the import from {from} until you quit Nova")}</span>
                <button id="undo-sign-ins" class="act" aria-label="Undo, Sign-ins from another browser" on:click={press(undoes)}>{nova_desk::words::UNDO}</button>
            </div>
        }</div>
    )
}
