//! Nova signs in for the person: it writes the name and the password that are kept for this very address, sends the form, and
//! says what came of it. It tries once. At a code, at a question for robots and at any other address it stops, and the rest is
//! the person's. Part of `win` and of `mac`, as `signing`.

use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::json;

use super::Pages;
use super::both::{Page, Timer};
use crate::signs::{Sent, Trying};
use crate::{PageId, Profile, SignedIn, Stop, origin_of, site_of};

const LOOKS: Duration = Duration::from_secs(1);
/// After this time a question for robots or for a code stands there, where one comes at all.
const SETTLES: Duration = Duration::from_secs(2);
/// A form that shows the name alone for so long after the password was sent began again.
const AGAIN: Duration = Duration::from_secs(3);
/// A form that still stands then did not take it.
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
        let new = Trying { origin, name: name.into(), secret, sent: None, began: now, step: now, done: Box::new(done) };
        let before = page.signing.borrow_mut().trying.replace(new);
        // A second press while the first one is on its way.
        if let Some(before) = before {
            (before.done)(Err(Stop::Closed));
        }
        page.enters();
    }
}

impl Page {
    /// Writes what the form asks for now and sends it.
    fn enters(self: &Rc<Self>) {
        let origin = {
            let mut it = self.signing.borrow_mut();
            let Some(it) = &mut it.trying else { return };
            it.sent = None;
            it.origin.clone()
        };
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
        let (same, sent) = match &self.signing.borrow().trying {
            Some(it) => (it.origin == self.origin(), it.sent),
            None => return,
        };
        match (form, sent) {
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
        let (sent, began, step) = match &self.signing.borrow().trying {
            Some(it) => (it.sent, it.began.elapsed(), it.step.elapsed()),
            None => return,
        };
        let form = self.signing.borrow().form;
        if self.lent() || self.uses() != Profile::Mine {
            return self.entered(Err(Stop::Closed));
        }
        match (form, sent) {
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
