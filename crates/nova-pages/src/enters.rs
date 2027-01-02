//! Nova signs in for the person: it writes the name and the password that are kept for this very address, sends the form, and
//! says what came of it. It tries once. At a code, at a question for robots and at any other address it stops, and the rest is
//! the person's. For an agent it is the same, after the person's yes, and no program runs on the page before it is over. Part of `win` and of `mac`, as `signing`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::Pages;
use super::both::{Page, Timer};
use crate::line::Job;
use crate::signs::{Sent, Trying};
use crate::{Holder, PageId, Profile, Secret, SignedIn, Stop, Turn, Uuid, origin_of, site_of};

const LOOKS: Duration = Duration::from_secs(1);
/// After this time a question for robots or for a code stands there, where one comes at all.
const SETTLES: Duration = Duration::from_secs(2);
/// A form that shows the name alone for so long after the password was sent began again.
const AGAIN: Duration = Duration::from_secs(3);
/// A form that still stands then did not take it.
const DECIDED: Duration = Duration::from_secs(10);
const LIMIT: Duration = Duration::from_secs(30);
/// A page that began anew and shows no form for so long has none.
const COMES: Duration = Duration::from_secs(8);

/// What is sent from `origin` goes to nobody else, and not without the lock that it has there.
fn is_same(origin: &str, to: &str) -> bool {
    to.is_empty()
        || site_of(origin).is_some_and(|site| site_of(to) == Some(site))
            && (to.starts_with("https:") || !origin.starts_with("https:"))
}

impl Pages {
    /// Signs in with what is kept for this name at the very address where the page is, once. Only on a page that has the
    /// person's sign-ins and no agent. Where the page goes before that is over, nobody hears of it any more.
    pub fn sign_in(&self, id: PageId, name: &str, done: impl FnOnce(Result<SignedIn, Stop>) + 'static) {
        let Some(page) = self.0.page(id).filter(|page| !page.lent() && page.uses() == Profile::Mine) else {
            return done(Err(Stop::Closed));
        };
        let origin = origin_of(&page.shared.board().address).unwrap_or_default();
        let secret = match self.0.kept_for(&origin, name) {
            Ok(secret) => secret,
            Err(why) => return done(Err(why)),
        };
        // What an agent reads later is without it, whatever the site does with it.
        page.hides(&secret);
        page.tries(Trying::new(origin, name, secret, None, done));
        page.enters();
    }

    /// The same for the agent that has this page, after the person said yes to it. The page begins anew where it is, with the
    /// sign-ins of the person, so nothing that the agent did there counts. What only the person can go on with is handed to
    /// them, and after all else but `SignedIn::In` the agent has its own sign-ins again.
    pub fn sign_in_for(
        &self,
        id: PageId,
        by: Uuid,
        origin: &str,
        name: &str,
        done: impl FnOnce(Result<SignedIn, Stop>) + 'static,
    ) {
        let its = |page: &Rc<Page>| {
            let holder = page.shared.board().holder;
            page.profile != Profile::Mine
                && page.who() == Some(by)
                && !page.busy()
                && page.signing.borrow().trying.is_none()
                && (holder == Holder::Nobody || holder == Holder::Agent(by))
        };
        let Some(page) = self.0.page(id).filter(its) else { return done(Err(Stop::Closed)) };
        let address = page.at();
        // They said yes to the very address that they read.
        if origin_of(&address).as_deref() != Some(origin) {
            return done(Err(Stop::Elsewhere(origin_of(&address).unwrap_or_default())));
        }
        let secret = match self.0.kept_for(origin, name) {
            Ok(secret) => secret,
            Err(why) => return done(Err(why)),
        };
        // No page of an agent shows it, whatever the site does with it.
        self.0.pages.borrow().iter().filter(|it| it.profile != Profile::Mine).for_each(|it| it.hides(&secret));
        page.tries(Trying::new(origin.into(), name, secret, Some(by), done));
        page.theirs.set(true);
        page.moving.set(true);
        self.0.jobs.push(Job::Elsewhere { page: id, address });
        page.enters_soon();
    }

    /// Whoever asked for it does not wait any more.
    pub fn signs_in_no_more(&self, id: PageId) {
        if let Some(page) = self.0.page(id) {
            page.entered(Err(Stop::Closed));
        }
    }
}

impl super::Inner {
    fn kept_for(&self, origin: &str, name: &str) -> Result<Secret, Stop> {
        let secret = self.logins.borrow().as_ref().map_or(Ok(None), |all| all.secret(origin, name));
        secret.map_err(Stop::Locked)?.ok_or(Stop::Missing)
    }
}

impl Page {
    fn tries(self: &Rc<Self>, new: Trying) {
        let before = self.signing.borrow_mut().trying.replace(new);
        // A second press while the first one is on its way.
        if let Some(before) = before {
            (before.done)(Err(Stop::Closed));
        }
    }

    /// Nobody else has the page since then.
    fn still_for(&self, by: Option<Uuid>) -> bool {
        let holder = self.shared.board().holder;
        match by {
            None => !self.lent() && self.uses() == Profile::Mine,
            Some(by) => self.theirs.get() && (holder == Holder::Nobody || holder == Holder::Agent(by)),
        }
    }

    /// Writes what the form asks for now and sends it.
    fn enters(self: &Rc<Self>) {
        let (origin, by) = {
            let mut it = self.signing.borrow_mut();
            let Some(it) = &mut it.trying else { return };
            (it.sent, it.waits) = (None, false);
            (it.origin.clone(), it.by)
        };
        if !self.still_for(by) {
            return self.entered(Err(Stop::Closed));
        }
        let page = Rc::downgrade(self);
        self.corner(&format!("nova.door({})", json!(origin)), move |door| {
            let Some(page) = page.upgrade() else { return };
            let to = door["to"].as_str().unwrap_or_default().to_owned();
            match door["why"].as_str() {
                Some("more") => return page.entered(Err(Stop::More)),
                Some("elsewhere") => return page.entered(Err(Stop::Elsewhere(page.origin()))),
                None if door["words"].is_boolean() && is_same(&origin, &to) => {}
                None if door["words"].is_boolean() => {
                    return page.entered(Err(Stop::Elsewhere(origin_of(&to).unwrap_or_default())));
                }
                _ => return page.entered(Err(Stop::NoForm)),
            }
            let ask = {
                let it = page.signing.borrow();
                let Some(it) = it.trying.as_ref().filter(|it| it.origin == origin) else { return };
                let (name, words) = (json!(it.name), json!(it.secret.words()));
                zeroize::Zeroizing::new(format!("nova.enters({}, {}, {name}, {words})", json!(origin), json!(to)))
            };
            let of = Rc::downgrade(&page);
            page.corner(&ask, move |said| {
                let Some(page) = of.upgrade() else { return };
                match said.as_str() {
                    Some("words") => page.sent_for_them(true),
                    Some("name") => page.sent_for_them(false),
                    Some("more") => page.entered(Err(Stop::More)),
                    Some("none") => page.entered(Err(Stop::NoForm)),
                    _ => page.entered(Err(Stop::Elsewhere(page.origin()))),
                }
            });
        });
    }

    fn origin(&self) -> String {
        origin_of(&self.shared.board().address).unwrap_or_default()
    }

    fn sent_for_them(self: &Rc<Self>, words: bool) {
        {
            let mut it = self.signing.borrow_mut();
            let Some(at) = &mut it.trying else { return };
            (at.sent, at.step) = (Some(words), Instant::now());
            let sent = Sent {
                origin: at.origin.clone(),
                name: at.name.clone(),
                secret: at.secret.clone(),
                at: Instant::now(),
            };
            if words {
                it.sent = Some(sent);
            }
        }
        if words {
            self.waits_for_site();
        }
        self.enters_soon();
    }

    fn enters_soon(self: &Rc<Self>) {
        if let Some(inner) = self.up.upgrade().filter(|_| self.signing.borrow().trying.is_some()) {
            inner.timer(self.id, Timer::Enters, LOOKS);
        }
    }

    /// Another form stands there than a moment ago, see `Signing::form`. `new`: none for a password did before.
    pub fn enters_on(self: &Rc<Self>, form: u8, new: bool) {
        let (same, sent, waits) = match &self.signing.borrow().trying {
            Some(it) => (it.origin == self.origin(), it.sent, it.waits),
            None => return,
        };
        // The page that stood there before says its last words.
        if waits && self.moving.get() {
            return;
        }
        if waits && matches!(form, 1 | 2) {
            return if same { self.enters() } else { self.entered(Err(Stop::Elsewhere(self.origin()))) };
        }
        match (form, sent) {
            (4, None) if waits => self.entered(Ok(SignedIn::Code)),
            (_, None) => {}
            (4, _) => self.entered(Ok(SignedIn::Code)),
            (1 | 2, _) if !same => self.entered(Err(Stop::Elsewhere(self.origin()))),
            (2, Some(false)) => self.enters(),
            (2, Some(true)) if new => self.entered(Ok(SignedIn::Refused)),
            _ => {}
        }
    }

    /// The site took it, as far as its form says. It can want a code for all that.
    pub fn enters_done(self: &Rc<Self>) {
        if self.signing.borrow().trying.as_ref().is_none_or(|it| it.sent != Some(true)) {
            return;
        }
        let page = Rc::downgrade(self);
        self.corner("nova.asks()", move |asks| {
            let Some(page) = page.upgrade() else { return };
            page.entered(match asks.as_str() {
                Some("code") => Ok(SignedIn::Code),
                Some("robot") => Err(Stop::Robot),
                Some("words") => Ok(SignedIn::Refused),
                _ => Ok(SignedIn::In),
            });
        });
    }

    /// Each second until that is over.
    pub fn enters_still(self: &Rc<Self>) {
        let (sent, began, step, by, waits) = match &self.signing.borrow().trying {
            Some(it) => (it.sent, it.began.elapsed(), it.step.elapsed(), it.by, it.waits),
            None => return,
        };
        let form = self.signing.borrow().form;
        if !self.still_for(by) {
            return self.entered(Err(Stop::Closed));
        }
        match (form, sent) {
            (Some(0), None) if waits && step > COMES && !self.shared.board().loading => {
                return self.entered(Err(Stop::NoForm));
            }
            _ if began > LIMIT => return self.entered(Err(Stop::Silent)),
            (Some(2), Some(true)) if step > DECIDED => return self.entered(Ok(SignedIn::Refused)),
            (Some(1), Some(true)) if step > AGAIN => return self.entered(Ok(SignedIn::Refused)),
            _ => {}
        }
        self.enters_soon();
        if step < SETTLES || self.shared.board().loading {
            return;
        }
        let page = Rc::downgrade(self);
        self.corner("nova.asks()", move |asks| {
            let Some(page) = page.upgrade() else { return };
            match asks.as_str() {
                Some("code") => page.entered(Ok(SignedIn::Code)),
                Some("robot") => page.entered(Err(Stop::Robot)),
                _ => {}
            }
        });
    }

    /// It is over, one way or the other. A password that the site did not take stands nowhere on the page any more.
    fn entered(self: &Rc<Self>, how: Result<SignedIn, Stop>) {
        let Some(it) = self.signing.borrow_mut().trying.take() else { return };
        if let Some(inner) = self.up.upgrade() {
            inner.stop_timer(self.id, Timer::Enters);
        }
        if it.sent == Some(true) && how != Ok(SignedIn::In) {
            self.corner("nova.wipe()", |_| {});
        }
        if it.by.is_some() {
            self.goes_back_from(&how);
        }
        (it.done)(how);
    }

    /// What comes of it for the page of an agent. Where the person goes on it is theirs, and no agent reads there before they
    /// give it back.
    fn goes_back_from(self: &Rc<Self>, how: &Result<SignedIn, Stop>) {
        let Some(inner) = self.up.upgrade() else { return };
        let (reason, words) = match how {
            Ok(SignedIn::In) => return,
            Ok(SignedIn::Code) => (Turn::SignIn, "Enter the code to finish signing in."),
            Err(Stop::Robot) => (Turn::Captcha, "The site wants to check that you're not a robot."),
            Err(Stop::More) => (Turn::SignIn, "This form asks for more than a name and a password."),
            Err(Stop::Elsewhere(_)) => (Turn::SignIn, "The site asks at another address. Nothing was filled in there."),
            _ => {
                // The person can have it by now, and then it stays as it is.
                if self.shared.board().holder != Holder::Person {
                    self.theirs.set(false);
                    inner.turns(self);
                }
                return;
            }
        };
        inner.your_turn(self, reason, words.into());
    }
}

#[cfg(test)]
mod tests {
    use super::is_same;

    #[test]
    fn it_is_sent_to_the_same_site_alone_and_keeps_its_lock() {
        for to in ["", "https://shop.example/in", "https://login.shop.example/in"] {
            assert!(is_same("https://shop.example", to), "{to}");
        }
        for to in ["http://shop.example/in", "https://shop.example.net/in", "https://other.example", "about:blank", "x"]
        {
            assert!(!is_same("https://shop.example", to), "{to}");
        }
        assert!(is_same("http://127.0.0.1:80", "http://127.0.0.1:80/enter"));
    }
}
