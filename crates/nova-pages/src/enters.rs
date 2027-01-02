//! Nova signs in for the person: it writes the name and the password that are kept for this very address, sends the form, and
//! says what came of it. It tries once. At a code, at a question for robots and at any other address it stops, and the rest is
//! the person's. Part of `win` and of `mac`, as `signing`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Pages;
use super::both::{Page, Timer};
use crate::signs::{Sent, Trying};
use crate::{PageId, Profile, SignedIn, Stop, origin_of, site_of};

const LOOKS: Duration = Duration::from_secs(1);
/// After this time a question for robots or for a code stands there, where one comes at all.
const SETTLES: Duration = Duration::from_secs(2);
/// A form that shows the name alone for so long after the password was sent began again.
const AGAIN: Duration = Duration::from_secs(3);
/// So long a form can stand there until it counts whether anything beside it is other than before.
const DECIDED: Duration = Duration::from_secs(10);
const LIMIT: Duration = Duration::from_secs(30);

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
        let secret = self.0.logins.borrow().as_ref().map_or(Ok(None), |all| all.secret(&origin, name));
        let secret = match secret {
            Ok(Some(secret)) => secret,
            Ok(None) => return done(Err(Stop::Missing)),
            Err(why) => return done(Err(Stop::Locked(why))),
        };
        // What an agent reads later is without it, whatever the site does with it.
        page.hides(&secret);
        let now = Instant::now();
        let new = Trying {
            origin,
            name: name.into(),
            secret,
            turn: 0,
            sent: None,
            changed: false,
            began: now,
            step: now,
            done: Box::new(done),
        };
        let before = page.signing.borrow_mut().trying.replace(new);
        // A second press while the first one is on its way.
        if let Some(before) = before {
            (before.done)(Err(Stop::Closed));
        }
        page.enters();
    }
}

impl Page {
    /// Writes what the form asks for now and sends it. What came of that says `enters_says`.
    fn enters(self: &Rc<Self>) {
        // Somebody else can have it since the step before.
        if self.lent() || self.uses() != Profile::Mine {
            return self.entered(Err(Stop::Closed));
        }
        let (origin, turn) = {
            let mut it = self.signing.borrow_mut();
            let Some(it) = &mut it.trying else { return };
            (it.sent, it.turn, it.step) = (None, it.turn + 1, Instant::now());
            (it.origin.clone(), it.turn)
        };
        self.enters_soon();
        // Who is signed in there already is asked for the password for something else, too.
        let address = self.shared.board().address.clone();
        let sure = self.up.upgrade().is_some_and(|it| it.sites.borrow().at(&address).is_some());
        let page = Rc::downgrade(self);
        self.corner(&format!("nova.door({}, {sure})", json!(origin)), move |door| {
            let Some(page) = page.upgrade() else { return };
            if page.lent() || page.uses() != Profile::Mine {
                return page.entered(Err(Stop::Closed));
            }
            let to: Vec<_> = door["to"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            match door["why"].as_str() {
                Some("more") => return page.entered(Err(Stop::More)),
                Some("elsewhere") => return page.entered(Err(Stop::Elsewhere(page.origin()))),
                None if door["words"].is_boolean() => {}
                _ => return page.entered(Err(Stop::NoForm)),
            }
            if let Some(to) = to.iter().find(|to| !is_same(&origin, to)) {
                return page.entered(Err(Stop::Goes(origin_of(to).unwrap_or_default())));
            }
            let ask = {
                let it = page.signing.borrow();
                let Some(it) = it.trying.as_ref().filter(|it| it.turn == turn) else { return };
                let ask = format!("nova.enters({}, {}, {sure}, {turn}, {}, ", json!(origin), json!(to), json!(it.name));
                it.secret.goes_into(&ask)
            };
            page.corner(&ask, |_| {});
        });
    }

    /// What Nova's corner says of the step that it was told to do.
    pub fn enters_says(self: &Rc<Self>, what: &str, turn: u64) {
        if self.signing.borrow().trying.as_ref().is_none_or(|it| it.turn != turn) {
            return;
        }
        match what {
            "words" => self.sent_for_them(true),
            "name" => self.sent_for_them(false),
            // It is written there, and the rest is the person's.
            "press" => self.entered(Err(Stop::Press)),
            "more" => self.entered(Err(Stop::More)),
            "none" => self.entered(Err(Stop::NoForm)),
            _ => self.entered(Err(Stop::Goes(String::new()))),
        }
    }

    fn origin(&self) -> String {
        origin_of(&self.shared.board().address).unwrap_or_default()
    }

    fn sent_for_them(self: &Rc<Self>, words: bool) {
        {
            let mut it = self.signing.borrow_mut();
            let Some(at) = &mut it.trying else { return };
            (at.sent, at.step, at.changed) = (Some(words), Instant::now(), false);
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
        let (same, sent, changed) = match &self.signing.borrow().trying {
            Some(it) => (it.origin == self.origin(), it.sent, it.changed),
            None => return,
        };
        match (form, sent) {
            (4, Some(_)) => self.entered(Ok(SignedIn::Code)),
            (1 | 2, _) if !same => self.entered(Err(Stop::Elsewhere(self.origin()))),
            // The page began anew before anything was written there.
            (1 | 2, None) if changed => {
                self.signing.borrow_mut().trying.iter_mut().for_each(|it| it.changed = false);
                self.enters();
            }
            (2, Some(false)) => self.enters(),
            (2, Some(true)) if new => self.entered(Ok(SignedIn::Refused)),
            // It asks for the name once more: nobody is known by this one.
            (1, Some(false)) if changed => self.entered(Ok(SignedIn::Unknown)),
            _ => {}
        }
    }

    /// The site took it, as far as its form says. It can want a code for all that. `marks`: since then it keeps something by
    /// which it knows the person.
    pub fn enters_done(self: &Rc<Self>, marks: bool) {
        if self.signing.borrow().trying.as_ref().is_none_or(|it| it.sent != Some(true)) {
            return;
        }
        let page = Rc::downgrade(self);
        self.corner("nova.asks()", move |asks| {
            let Some(page) = page.upgrade() else { return };
            page.entered(match asks.as_str() {
                Some("code") => Ok(SignedIn::Code),
                Some("robot") => Err(Stop::Robot),
                Some("words" | "no") => Ok(SignedIn::Refused),
                _ if marks => Ok(SignedIn::In),
                _ => Ok(SignedIn::Sent),
            });
        });
    }

    /// Each second until that is over.
    pub fn enters_still(self: &Rc<Self>) {
        let (sent, began, step) = match &self.signing.borrow().trying {
            Some(it) => (it.sent, it.began.elapsed(), it.step.elapsed()),
            None => return,
        };
        let form = self.signing.borrow().form;
        if self.lent() || self.uses() != Profile::Mine {
            return self.entered(Err(Stop::Closed));
        }
        if began > LIMIT {
            return self.entered(Err(Stop::Silent));
        }
        if form == Some(1) && sent == Some(true) && step > AGAIN {
            return self.entered(Ok(SignedIn::Refused));
        }
        self.enters_soon();
        let Some(words) = sent.filter(|_| step >= SETTLES && !self.shared.board().loading) else { return };
        let refused = if words { SignedIn::Refused } else { SignedIn::Unknown };
        let stands = form == Some(if words { 2 } else { 1 });
        let page = Rc::downgrade(self);
        self.corner("[nova.asks(), nova.answered()]", move |said| {
            let Some(page) = page.upgrade() else { return };
            match said[0].as_str() {
                Some("code") => page.entered(Ok(SignedIn::Code)),
                Some("robot") => page.entered(Err(Stop::Robot)),
                Some("no") if stands => page.entered(Ok(refused)),
                // The form is the same as before, and only what stands beside it can say why.
                _ if stands && step > DECIDED => {
                    page.entered(if said[1] == true { Ok(refused) } else { Err(Stop::Silent) });
                }
                _ => {}
            }
        });
    }

    /// It is over, one way or the other. A password that the site did not take stands nowhere on the page any more. Else what
    /// was written stays, and where the form still stands the person can go on from there.
    fn entered(self: &Rc<Self>, how: Result<SignedIn, Stop>) {
        let Some(it) = self.signing.borrow_mut().trying.take() else { return };
        if let Some(inner) = self.up.upgrade() {
            inner.stop_timer(self.id, Timer::Enters);
        }
        match how {
            Ok(SignedIn::Refused) => self.corner("nova.wipe()", |_| {}),
            // Nothing of it is written from here on.
            Err(_) if it.sent.is_none() => self.corner("nova.turn = 0", |_| {}),
            _ => {}
        }
        if !matches!(how, Ok(SignedIn::In | SignedIn::Code | SignedIn::Sent) | Err(Stop::Closed)) {
            self.says_form();
        }
        (it.done)(how);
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
