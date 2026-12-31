//! The passwords and the sign-ins that the person has in another browser of this Mac, straight out of that browser: the line of
//! the passwords in "Set up this computer". Nova asks once whose, and then the system asks the person in its own window. No
//! agent can begin it, ask for it or see it, and it can be undone until Nova closes.

use std::sync::Arc;

use nova_pages::others::Login;
use nova_pages::signins::{Named, No, Person, SignIns, Took, Why};
use stencil_ui::{Document, NodeId, ui};

use super::brings::{self, count};
use super::set_up::{self, End, Keys, by_file, its, mine, row};
use super::{seen, signed, start, web};
use crate::nova::Nova;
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

#[derive(Default)]
pub(super) struct SignsIn {
    /// What came, without a value of it.
    came: Option<Came>,
    /// What the other browser and Nova's own engine say, in a test. No test reaches the keychain.
    #[cfg(test)]
    pub theirs: Option<Box<dyn FnOnce() -> Result<SignIns, Why> + Send>>,
    #[cfg(test)]
    pub took: Option<Took>,
    /// Whose were asked for.
    #[cfg(test)]
    pub whose: Vec<String>,
}

struct Came {
    from: &'static str,
    cookies: Vec<Named>,
    sites: Vec<String>,
    /// Where and for whom a password is new.
    kept: Vec<(String, String)>,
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
    let all = mine(nova);
    let Keys::Straight(Is::Asks(people, which)) = &all.keys else { return };
    let person = people.get(*which).cloned();
    let (Some(person), Some(waits), Some(from)) = (person, &all.waits, all.from()) else { return };
    let (from, still, post) = (from.other.clone(), Arc::downgrade(waits), nova.post());
    mine(nova).keys = Keys::Straight(Is::Opens);
    let name = from.name;
    #[cfg(not(test))]
    let get = {
        let data = nova.data.clone();
        move || from.sign_ins(&person, &data, true)
    };
    #[cfg(test)]
    let get = {
        let signs = &mut web(nova).brings.signs;
        signs.whose.push(person.name);
        signs.theirs.take().expect("a test says what is there")
    };
    std::thread::spawn(move || {
        let it = get();
        post.send(move |n: &mut Nova| match it {
            _ if still.strong_count() == 0 => {}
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
        Why::Key(No::Denied) => "You said no, so nothing came.".into(),
        Why::Key(No::Shut) => "The keychain is locked, so nothing came.".into(),
        Why::Key(No::Missing) => format!("{name} has no key on this Mac, so nothing came."),
        Why::Key(No::Other(why)) => format!("macOS says {why}, so nothing came."),
        Why::WrongKey => format!("The key of {name} does not fit, so nothing came."),
        Why::Strange => format!("Nova cannot read this {name}, so nothing came."),
    }
}

/// Into the engine first. Only what it really has counts.
fn comes(nova: &mut Nova, from: &'static str, it: SignIns) {
    ends(nova, Is::Comes);
    let (post, logins) = (nova.post(), it.logins);
    let then = move |took: Result<Took, String>| {
        post.send(move |n: &mut Nova| match took {
            Ok(took) => came(n, from, took, logins),
            Err(why) => ends(n, Is::Wrong(why)),
        });
    };
    #[cfg(test)]
    if let Some(took) = web(nova).brings.signs.took.take() {
        return then(Ok(took));
    }
    start(nova);
    match &seen(nova).pages {
        Some(pages) => pages.takes_in(it.cookies, then),
        None => then(Err("Web pages cannot be shown here, so nothing came.".into())),
    }
}

fn came(nova: &mut Nova, from: &'static str, took: Took, logins: Vec<Login>) {
    let nothing = match took.kept.is_empty() {
        true => format!("There are no sign-ins in {from}."),
        false => "You are signed in here already.".into(),
    };
    let signs: Vec<_> = took.sites.into_iter().filter(|it| !it.marks.is_empty()).collect();
    let sites: Vec<_> = signs.iter().map(|it| it.site.clone()).collect();
    signed::all_came(nova, signs);
    let all = &mut web(nova).brings.signs.came;
    // What was brought before can still be undone with this.
    let all = all.get_or_insert(Came { from, cookies: vec![], sites: vec![], kept: vec![] });
    all.cookies.extend(took.cookies);
    all.sites.extend(sites.iter().cloned());
    signed::seals(nova, move |n, opened| {
        let its = signed::logins(n);
        let is_new = |it: &&Login| !its.names(&it.origin).is_ok_and(|names| names.contains(&it.name));
        let new: Vec<_> = logins.iter().filter(is_new).map(|it| (it.origin.clone(), it.name.clone())).collect();
        match opened.and_then(|()| its.keep_all(logins)) {
            // The sign-ins are there all the same.
            Err(why) => ends(n, Is::Wrong(why)),
            Ok((doors, many)) => {
                signed::doors(n, doors);
                web(n).brings.signs.came.iter_mut().for_each(|it| it.kept.extend(new.iter().cloned()));
                stands(n, &sites, many, nothing);
            }
        }
    });
}

/// `nothing`: why, if there is none of either.
fn stands(nova: &mut Nova, sites: &[String], passwords: usize, nothing: String) {
    let all = [(sites.len(), "sites"), (passwords, "passwords")];
    let all: Vec<_> = all.into_iter().filter(|it| it.0 > 0).map(|(many, what)| count(many, what)).collect();
    if all.is_empty() {
        return ends(nova, Is::Wrong(nothing));
    }
    brings::done(nova);
    let came = all.join(", ");
    nova.tell_undo(if sites.is_empty() { format!("{came} came") } else { format!("Signed in at {came}") }, undoes);
    // It ties a sign-in to the browser in which it was made.
    let google = sites.iter().any(|it| it == "google.com");
    ends(nova, Is::Came(if google { format!("{came}. Google may ask you again") } else { came }));
}

fn undoes(nova: &mut Nova) {
    let Some(it) = web(nova).brings.signs.came.take() else { return };
    signed::all_go(nova, &it.sites, &it.kept);
    seen(nova).pages.iter().for_each(|pages| pages.takes_out(it.cookies.clone()));
    if matches!(its(nova).keys, Keys::Straight(Is::Came(_))) {
        mine(nova).keys = Keys::Rests;
    }
}

/// The line of the passwords, as long as it is about this. None: they come over a file.
pub(super) fn line(doc: &mut Document, at: NodeId, nova: &Nova) -> Option<NodeId> {
    let all = its(nova);
    let from = all.from()?.other.name;
    let end = match &all.keys {
        Keys::Rests if set_up::straight(nova) => End::Says(format!("From {from}")),
        Keys::Straight(it) => match it {
            Is::Asks(..) => End::Says(format!("From {from}")),
            Is::Opens => End::Works("macOS asks you"),
            Is::Comes => End::Works("Comes in"),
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
                        rove::several(doc, at, "Whose", "several set-from set-who", each, *which, asks_whose)
                    }} }
                    <p class="set-under">"macOS asks you once. Your agents can use them too."</p>
                    <div class="set-ways">
                        <button id="set-by-file" class="act bare" on:click={press(by_file)}>"From a file"</button>
                        <button id="set-signs" class="act main" disabled={people.is_empty()} on:click={press(opens)}>"Bring in"</button>
                    </div>
                </div>
            }
        </div>
    ))
}

/// In the settings, as long as it can be undone.
pub(super) fn undo(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let came = seen(nova).brings.signs.came.as_ref();
    ui!(retain doc, at =>
        <div>if let Some(it) = came {
            <div class="settings-line"><span>{format!("Sign-ins from {}", it.from)}</span>
                <button id="undo-sign-ins" class="act" aria-label="Undo, Sign-ins from another browser" on:click={press(undoes)}>{nova_desk::words::UNDO}</button>
            </div>
        }</div>
    )
}
