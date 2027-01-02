//! Nova signs in for the person: it writes the name and the password that are kept for this very address, sends the form, and
//! says what came of it. It tries once. At a code, at a question for robots and at any other address it stops, and the rest is
//! the person's. For an agent it is the same, after the person's yes, and no program runs on the page before it is over. Part of `win` and of `mac`, as `signing`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Pages;
use super::both::{Page, Timer, all_pages};
use crate::line::Job;
use crate::signs::{Sent, Trying};
use crate::{Holder, PageId, Profile, Secret, SignedIn, Stop, Turn, Uuid, origin_of, site_of};

const LOOKS: Duration = Duration::from_secs(1);
/// After this time a question for robots or for a code stands there, where one comes at all.
const SETTLES: Duration = Duration::from_secs(2);
/// A form that shows the name alone for so long after the password was sent began again.
const AGAIN: Duration = Duration::from_secs(3);
/// So long a form can stand there until it counts whether anything beside it is other than before.
const DECIDED: Duration = Duration::from_secs(10);
const LIMIT: Duration = Duration::from_secs(30);
/// A page that began anew and shows no form for so long has none.
const COMES: Duration = Duration::from_secs(8);

thread_local! {
    /// What Nova signed in with for an agent in this run, and at which address. No page of an agent shows it from then on, in
    /// whichever window and whenever it opens. It goes when the person signs out there.
    static GIVEN: RefCell<Vec<(String, Secret)>> = const { RefCell::new(vec![]) };
}

/// The person signed out at this site.
pub fn given_no_more(address: &str) {
    let site = site_of(address);
    GIVEN.with_borrow_mut(|all| all.retain(|(origin, _)| site_of(origin) != site));
}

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
            return done(Err(Stop::Moved(origin_of(&address).unwrap_or_default())));
        }
        let secret = match self.0.kept_for(origin, name) {
            Ok(secret) => secret,
            Err(why) => return done(Err(why)),
        };
        // No page of an agent shows it, whatever the site does with it.
        GIVEN.with_borrow_mut(|all| {
            all.retain(|it| it.0 != origin || it.1.words() != secret.words());
            all.push((origin.into(), secret.clone()));
        });
        all_pages().iter().filter(|it| it.profile != Profile::Mine || it.lent()).for_each(|it| it.hides(&secret));
        let mut new = Trying::new(origin.into(), name, secret, Some(by), done);
        new.from.clone_from(&address);
        page.tries(new);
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
    /// What an agent never reads here: what Nova signed in with for one, and where the page is as the person what is kept for
    /// its address, as far as that is open.
    pub fn hides_kept(&self) {
        GIVEN.with_borrow(|all| all.iter().for_each(|(_, secret)| self.hides(secret)));
        let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) else { return };
        let Some(origin) = origin_of(&self.at()) else { return };
        let logins = inner.logins.borrow();
        let Some(all) = logins.as_ref() else { return };
        for name in all.offered(&origin).unwrap_or_default() {
            if let Ok(Some(secret)) = all.secret(&origin, &name) {
                self.hides(&secret);
            }
        }
    }

    /// Where the site only hides its form the password still stands in there.
    pub fn wipes(self: &Rc<Self>) {
        self.corner("nova.wipe()", |_| {});
    }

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

    /// Writes what the form asks for now and sends it. What came of that says `enters_says`.
    fn enters(self: &Rc<Self>) {
        let (origin, turn, by) = {
            let mut it = self.signing.borrow_mut();
            let Some(it) = &mut it.trying else { return };
            (it.sent, it.waits, it.turn, it.step) = (None, false, it.turn + 1, Instant::now());
            (it.origin.clone(), it.turn, it.by)
        };
        // Somebody else can have it since the step before.
        if !self.still_for(by) {
            return self.entered(Err(Stop::Closed));
        }
        self.enters_soon();
        // Who is signed in there already is asked for the password for something else, too.
        let address = self.shared.board().address.clone();
        let sure = self.up.upgrade().is_some_and(|it| it.sites.borrow().at(&address).is_some());
        let page = Rc::downgrade(self);
        self.corner(&format!("nova.door({}, {sure})", json!(origin)), move |door| {
            let Some(page) = page.upgrade() else { return };
            if !page.still_for(by) {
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
        let (same, sent, waits, changed) = match &self.signing.borrow().trying {
            Some(it) => (it.origin == self.origin(), it.sent, it.waits, it.changed),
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
        let (sent, began, step, by, waits) = match &self.signing.borrow().trying {
            Some(it) => (it.sent, it.began.elapsed(), it.step.elapsed(), it.by, it.waits),
            None => return,
        };
        let form = self.signing.borrow().form;
        if !self.still_for(by) {
            return self.entered(Err(Stop::Closed));
        }
        if waits && form == Some(0) && step > COMES && !self.shared.board().loading {
            // Somebody signed in there in the meantime, as another agent with a yes of its own.
            let address = self.at();
            let is_in = self.up.upgrade().is_some_and(|it| it.sites.borrow().at(&address).is_some());
            return self.entered(if is_in { Ok(SignedIn::In) } else { Err(Stop::NoForm) });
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

    /// It is over, one way or the other. A password that the site did not take stands nowhere on the page any more, and for an
    /// agent none does. Else what was written stays, and where the form still stands the person can go on from there.
    fn entered(self: &Rc<Self>, how: Result<SignedIn, Stop>) {
        let Some(it) = self.signing.borrow_mut().trying.take() else { return };
        if let Some(inner) = self.up.upgrade() {
            inner.stop_timer(self.id, Timer::Enters);
        }
        match how {
            // An agent can have the page again after that, and no press of its own sends what Nova wrote. As whom it was goes
            // too, but where the site went on with it.
            _ if it.by.is_some() => match how {
                Ok(SignedIn::In | SignedIn::Code | SignedIn::Sent) => self.wipes(),
                _ => self.corner(&format!("nova.wipe({})", json!(it.name)), |_| {}),
            },
            Ok(SignedIn::Refused) => self.wipes(),
            // Nothing of it is written from here on.
            Err(_) if it.sent.is_none() => self.corner("nova.turn = 0", |_| {}),
            _ => {}
        }
        if !matches!(how, Ok(SignedIn::In | SignedIn::Code | SignedIn::Sent) | Err(Stop::Closed)) {
            self.says_form();
        }
        if it.by.is_some() {
            self.goes_back_from(&how, it.from);
        }
        (it.done)(how);
    }

    /// What comes of it for the page of an agent. Where the person goes on it is theirs, and no agent reads there before they
    /// give it back.
    fn goes_back_from(self: &Rc<Self>, how: &Result<SignedIn, Stop>, from: String) {
        let Some(inner) = self.up.upgrade() else { return };
        let (reason, words) = match how {
            Ok(SignedIn::In) => return,
            Ok(SignedIn::Code) => (Turn::SignIn, "Enter the code to finish signing in."),
            Err(Stop::Robot) => (Turn::Captcha, "The site wants to check that you're not a robot."),
            Err(Stop::More) => (Turn::SignIn, "This form asks for more than a name and a password."),
            Err(Stop::Elsewhere(_) | Stop::Goes(_)) => {
                (Turn::SignIn, "The site asks at another address. Nothing was filled in there.")
            }
            Err(Stop::Press) => (Turn::SignIn, "Nova doesn't know which button signs in here. Sign in yourself."),
            Ok(SignedIn::Sent) => (Turn::SignIn, "Nova can't tell if you're signed in. Check the page."),
            _ => {
                // The person can have it by now, and then it stays as it is.
                if self.shared.board().holder == Holder::Person {
                    return;
                }
                self.theirs.set(false);
                // As `turns`, but never at once: the page itself is still telling us this, and would be closed in the middle.
                // And where it stands now the site can have written down as whom that was.
                self.moves(&from);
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
