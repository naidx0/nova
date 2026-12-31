//! The sign-ins and the passwords that the person has in another browser of this Mac come into Nova, when they press for it.
//! The system asks them once. Nothing here is in reach of an agent, and it can be undone until Nova closes.

use nova_pages::others::{Login, Other};
use nova_pages::signins::{Named, No, Person, SignIns, Took, Why};
use stencil_ui::{Document, NodeId, ui};

use super::brings::mine;
use super::{seen, signed, start};
use crate::float::{Ask, Yes};
use crate::nova::Nova;
use crate::press::press;

#[derive(Default)]
pub struct SignsIn {
    /// What came with the last press, without a value.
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

/// `yes`: the bookmarks came just now, and this is asked in the same place.
pub(super) fn asks(nova: &mut Nova, from: Other, yes: Option<Yes>) {
    let people = from.people();
    let ask = Ask {
        title: format!("Bring your sign-ins from {}?", from.name),
        line: "macOS asks you once. Agents can use them too.".into(),
        people: if people.len() > 1 { people.iter().map(|it| it.name.clone()).collect() } else { vec![] },
        along: Some("Passwords too"),
        yes: "Bring",
        does: Box::new(move |n, yes| match people.into_iter().nth(yes.which) {
            Some(person) => reads(n, from, person, yes),
            None => yes.ends(n, Err(says(from.name, Why::Strange))),
        }),
        ..Ask::default()
    };
    match yes {
        Some(yes) => yes.asks(nova, ask),
        None => _ = nova.yes_or_no(ask),
    }
}

/// Beside the window: the system waits there for the person.
fn reads(nova: &mut Nova, from: Other, person: Person, yes: Yes) {
    let (post, name) = (nova.post(), from.name);
    #[cfg(not(test))]
    let get = {
        let data = nova.data.clone();
        move || from.sign_ins(&person, &data, true)
    };
    #[cfg(test)]
    let get = {
        let signs = &mut mine(nova).signs;
        signs.whose.push(person.name);
        signs.theirs.take().expect("a test says what is there")
    };
    std::thread::spawn(move || {
        let it = get();
        post.send(move |n: &mut Nova| {
            // They closed it meanwhile, which is a no.
            if !n.asks_or_does(yes.id()) {
                return;
            }
            match it {
                Ok(it) => comes(n, name, it, yes),
                Err(why) => yes.ends(n, Err(says(name, why))),
            }
        });
    });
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
fn comes(nova: &mut Nova, from: &'static str, it: SignIns, yes: Yes) {
    let post = nova.post();
    let logins = if yes.along { it.logins } else { vec![] };
    let then = move |took: Result<Took, String>| {
        post.send(move |n: &mut Nova| match took {
            Ok(took) => came(n, from, took, logins, yes),
            Err(why) => yes.ends(n, Err(why)),
        });
    };
    #[cfg(test)]
    if let Some(took) = mine(nova).signs.took.take() {
        return then(Ok(took));
    }
    start(nova);
    match &seen(nova).pages {
        Some(pages) => pages.takes_in(it.cookies, then),
        None => then(Err("Web pages cannot be shown here, so nothing came.".into())),
    }
}

fn came(nova: &mut Nova, from: &'static str, took: Took, logins: Vec<Login>, yes: Yes) {
    let nothing = match took.kept.is_empty() {
        true => format!("There are no sign-ins in {from}."),
        false => "You are signed in here already.".into(),
    };
    let signs: Vec<_> = took.sites.into_iter().filter(|it| !it.marks.is_empty()).collect();
    let sites: Vec<_> = signs.iter().map(|it| it.site.clone()).collect();
    signed::all_came(nova, signs);
    // What was brought before can still be undone with this.
    let before = mine(nova).signs.came.take();
    let mut all = before.unwrap_or(Came { from, cookies: vec![], sites: vec![], kept: vec![] });
    all.cookies.extend(took.cookies);
    all.sites.extend(sites.iter().cloned());
    mine(nova).signs.came = Some(all);
    if logins.is_empty() {
        return ends(nova, sites.len(), 0, nothing, yes);
    }
    signed::seals(nova, move |n, opened| {
        let its = signed::logins(n);
        let new: Vec<_> = logins
            .iter()
            .filter(|it| !its.names(&it.origin).is_ok_and(|names| names.contains(&it.name)))
            .map(|it| (it.origin.clone(), it.name.clone()))
            .collect();
        match opened.and_then(|()| its.keep_all(logins)) {
            // The sign-ins are there all the same.
            Err(why) => yes.ends(n, Err(why)),
            Ok((doors, many)) => {
                signed::doors(n, doors);
                mine(n).signs.came.iter_mut().for_each(|it| it.kept.extend(new.iter().cloned()));
                ends(n, sites.len(), many, nothing, yes);
            }
        }
    });
}

/// `nothing`: why, if there is none of either.
fn ends(nova: &mut Nova, sites: usize, passwords: usize, nothing: String, yes: Yes) {
    let many = |many: usize, what: &str| format!("{many} {what}{}", if many == 1 { "" } else { "s" });
    let words = match (sites, passwords) {
        (0, 0) => return yes.ends(nova, Err(nothing)),
        (0, new) => format!("{} came", many(new, "password")),
        (sites, 0) => format!("Signed in at {}", many(sites, "site")),
        (sites, new) => format!("Signed in at {}, {}", many(sites, "site"), many(new, "password")),
    };
    yes.ends(nova, Ok(()));
    nova.tell_undo(words, undoes);
}

fn undoes(nova: &mut Nova) {
    let Some(it) = mine(nova).signs.came.take() else { return };
    signed::all_go(nova, &it.sites, &it.kept);
    seen(nova).pages.iter().for_each(|pages| pages.takes_out(it.cookies.clone()));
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
