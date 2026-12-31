//! Signing in: a person's sign-in is offered to be kept, filled in with a press, and lasts. An agent works with it only
//! where the person said so. Part of `win` and of `mac`, whose pages have the cookies and Nova's corner for it.

#[cfg(windows)]
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::both::Page;
use super::both::Timer;
use super::{Inner, Pages};
use crate::line::Job;
#[cfg(windows)]
use crate::signs::lasting;
use crate::signs::{Agents, OTHER, Sent, has_marks, list_of, signed_in};
use crate::{End, Form, Holder, Logins, Making, News, Offer, PageId, Profile, Secret, Uuid, origin_of, site_of};

/// A site has taken a sign-in when its form is gone for so long. Some take it away while they look.
const TAKEN: Duration = Duration::from_secs(3);
/// A page says at most every four seconds that it fetched something. So long after it, that is looked at too.
const FETCHED: Duration = Duration::from_millis(4200);
/// A form that still stands after this time took nothing, whatever becomes of the page later. One that is out of sight for
/// so long, with the password still in it, took it.
const DECIDED: Duration = Duration::from_secs(10);

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64())
}

impl Pages {
    /// Names and passwords of the person lie there. Without it nothing is offered.
    pub fn logins_in(&self, logins: Logins) {
        *self.0.logins.borrow_mut() = Some(logins);
    }

    /// The sites that the person is signed in to, and whether agents may go there as the person. An agent that is on one
    /// which is closed now goes on with its own sign-ins.
    pub fn sites(&self, sites: Vec<(String, impl Into<Agents>)>) {
        self.0.sites.borrow_mut().are(sites.into_iter().map(|(site, may)| (site, may.into())).collect());
        for page in self.0.pages.borrow().clone() {
            page.knows_account();
            self.0.turns(&page);
            self.0.at_the_door(&page);
        }
    }

    /// What agents do on every other site. With `May` the pages of the person's own agents are as the person's from the
    /// start. Never of one that works beside others: see `person`. `closed`: the sites that they closed to agents, also where
    /// nobody knows of a sign-in.
    pub fn rest(&self, may: Agents, closed: Vec<String>) {
        let pages: Vec<_> = self.0.pages.borrow().iter().map(|page| (page.clone(), page.lies_in())).collect();
        {
            let mut sites = self.0.sites.borrow_mut();
            (sites.rest, sites.closed) = (may, closed);
        }
        for (page, was) in pages {
            let person = page.as_person.get();
            self.0.turns(&page);
            // What was left with the agents is not there for one that may not have the person's.
            if !person && !page.as_person.get() && !page.away.get() && page.lies_in() != was {
                self.0.starts_again(&page);
            }
        }
    }

    /// Who has this page now, and whether that one may have the sign-ins of the person at all: not beside others, and not
    /// where nobody sits, whatever counts for all agents. Told before each of its programs.
    pub fn person(&self, id: PageId, by: Uuid, yes: bool) {
        let Some(page) = self.0.page(id).filter(|page| page.profile != Profile::Mine) else { return };
        let holder = page.shared.board().holder;
        if holder != Holder::Nobody && holder != Holder::Agent(by) {
            return;
        }
        page.by.set(Some(by));
        if page.person.replace(yes) != yes {
            self.0.turns(&page);
            // Nothing loads where it stays as it is, and their own sign-in can be offered there now.
            if yes && !page.as_person.get() {
                page.has_mine(&self.0);
            }
        }
    }

    /// The person's answer to this agent, where `End::Signed` said that they were not asked yet.
    pub fn may_use(&self, by: Uuid, site: &str, yes: bool) {
        self.0.sites.borrow_mut().says(by, site, yes);
        self.0.pages.borrow().clone().iter().for_each(|page| self.0.turns(page));
    }

    /// The agents that have the person's sign-in at a site without their answer, all of them each time.
    pub fn freely(&self, all: Vec<(Uuid, String)>) {
        self.0.sites.borrow_mut().freely = all;
        self.0.pages.borrow().clone().iter().for_each(|page| self.0.turns(page));
    }

    /// The person's own press at the page of an agent: it goes on with their sign-in there, and `false` takes that back.
    pub fn as_person(&self, id: PageId, by: Uuid, yes: bool) {
        let Some(page) = self.0.page(id).filter(|page| page.profile != Profile::Mine) else { return };
        if page.by.get().is_none() {
            page.by.set(Some(by));
        }
        let (site, by) = (site_of(&page.at()), page.by.get().unwrap_or(by));
        site.into_iter().for_each(|site| self.may_use(by, &site, yes));
    }

    /// The person's answer to `News::Offers`.
    pub fn keep(&self, id: PageId, yes: bool) -> Result<(), String> {
        let sent = self.0.page(id).and_then(|page| page.signing.borrow_mut().offered.take());
        self.with(id, |page| page.tell(News::Offers(None)));
        match (sent.filter(|_| yes), &*self.0.logins.borrow()) {
            (Some(Sent { origin, name, secret, .. }), Some(logins)) => logins.keep(&origin, &name, secret),
            _ => Ok(()),
        }
    }

    /// Writes one that is kept into the form of the page that the person has in front of them. Never while an agent has
    /// the page, and never into another site than the one it was kept for.
    pub fn fill(&self, id: PageId, name: &str, done: impl FnOnce(Result<(), String>) + 'static) {
        let Some(page) = self.0.page(id).filter(|page| !page.lent()) else {
            return done(Err("Nothing is filled in on a page that an agent has.".into()));
        };
        if page.uses() != Profile::Mine {
            return done(Err("This page works with an agent's own sign-ins. Open the site in a page of yours.".into()));
        }
        let origin = origin_of(&page.shared.board().address).unwrap_or_default();
        let secret = self.0.logins.borrow().as_ref().map_or(Ok(None), |all| all.secret(&origin, name));
        let secret = match secret {
            Ok(Some(secret)) => secret,
            Ok(None) => return done(Err("It is not kept any more.".into())),
            Err(why) => return done(Err(why)),
        };
        // What an agent reads later is without it, whatever the site does with it.
        page.hides(&secret);
        let ask = format!("nova.fill({}, {}, {})", json!(origin), json!(name), json!(secret.words()));
        page.corner(&ask, move |said| {
            done(match said.as_str() {
                Some("done") => Ok(()),
                Some("elsewhere") => Err("The page went to another site meanwhile.".into()),
                _ => Err("There is no form for it on this page any more.".into()),
            });
        });
    }

    /// A made-up maker, for a test.
    pub fn maker_is(&self, origin: &str) {
        *self.0.maker.borrow_mut() = origin.into();
    }

    /// Takes the password that the person just made out of their page, after their press in the window. Nothing for a page
    /// of an agent, for one that an agent has, and for every address but the maker's own.
    pub fn takes_made(&self, id: PageId, done: impl FnOnce(Option<Secret>) + 'static) {
        let page = self.0.page(id).filter(|it| it.profile == Profile::Mine && !it.lent() && self.0.makes(&it.at()));
        let Some(page) = page else { return done(None) };
        let ask = format!("nova.made({})", json!(*self.0.maker.borrow()));
        let from = page.clone();
        page.corner(&ask, move |said| {
            let words = said.as_str().filter(|it| it.len() == 16 && it.bytes().all(|b| b.is_ascii_lowercase()));
            let secret = words.map(|it| Secret::new(it.into()));
            secret.iter().for_each(|it| from.hides(it));
            done(secret);
        });
    }

    /// Whether one is still signed in at an address, by the marks of `News::Signed`. `None`: nobody can say now.
    pub fn still_signed(&self, address: &str, marks: Vec<String>, done: impl FnOnce(Option<bool>) + 'static) {
        let Some(page) = self.0.mine().filter(|_| !marks.is_empty()) else { return done(None) };
        page.cookies(address, move |all| done(Some(has_marks(&all, &marks))));
    }

    /// Signs out by taking away everything the site keeps in the engine for the person, also when no page is open.
    pub fn sign_out(&self, address: &str) {
        #[cfg(target_os = "macos")]
        self.0.forgets(address);
        #[cfg(windows)]
        if !self.0.forgets(address) {
            self.warm();
        }
    }
}

impl Inner {
    /// Any page with the person's own sign-ins, to ask the engine about them. One that sleeps may answer nobody.
    pub fn mine(&self) -> Option<Rc<Page>> {
        let pages = self.pages.borrow();
        let its = pages.iter().filter(|p| p.uses() == Profile::Mine && p.shared.board().open);
        its.min_by_key(|p| p.asleep.get().is_some()).cloned()
    }

    /// A window that a page opened was at a door to sign in. The answer goes to that page, often without another load.
    pub fn tells_opener(self: &Rc<Self>, page: &Page) {
        let way = page.shared.note(|board| (!board.log.way.is_quiet()).then(|| board.log.way.clone()));
        let from = page.opener_is.get().and_then(|id| self.page(id)).filter(|from| from.uses() == Profile::Mine);
        if let Some((way, from)) = way.zip(from.filter(|_| page.uses() == Profile::Mine)) {
            from.shared.note(|board| board.log.way.joins(&way));
            self.timer(from.id, Timer::Taken, TAKEN);
        }
    }

    /// Whether nobody said yet whose sign-in the agent of this page has where it is.
    pub fn unsaid(&self, page: &Page) -> bool {
        page.profile != Profile::Mine && self.sites.borrow().unsaid(&page.at(), page.who())
    }

    pub fn makes(&self, address: &str) -> bool {
        crate::signs::makes(&self.maker.borrow(), address)
    }

    /// A made-up maker stands for this one, too.
    fn is_app(&self, address: &str) -> bool {
        let maker = self.maker.borrow();
        crate::signs::is_app(if *maker == crate::signs::MAKER { crate::signs::APPS } else { &maker }, address)
    }

    /// Something was said of the sites or of the agent: the page goes over to the sign-ins that it is to have now.
    pub fn turns(self: &Rc<Self>, page: &Rc<Page>) {
        // What the person did there is theirs until its agent wants something of it.
        if page.theirs.get() && !page.busy() {
            return;
        }
        let was_theirs = page.theirs.replace(false);
        let address = page.at();
        let known = was_theirs || site_of(&address).is_some();
        if page.profile != Profile::Mine
            && known
            && self.sites.borrow().open(&address, page.who()) != page.as_person.get()
        {
            // One that begins on what was the person's has done nothing there yet.
            if page.as_person.get() && !was_theirs {
                self.finish(page, End::Cut);
            }
            self.starts_again(page);
        }
    }

    /// Where it is, with the sign-ins that it is to have now.
    fn starts_again(self: &Rc<Self>, page: &Rc<Page>) {
        // A paper that a page made (`blob:`, `data:`) is as much the person's as that page was.
        let address = Some(page.at()).filter(|it| origin_of(it).is_some());
        self.elsewhere(page, address.unwrap_or_else(|| "about:blank".into()));
    }

    /// It came to a site and nobody said yet whether its agent may use the person's sign-in there: the program ends here.
    pub fn at_the_door(self: &Rc<Self>, page: &Rc<Page>) {
        if page.busy() && self.unsaid(page) {
            self.finish(page, End::Signed);
        }
    }

    /// The person has the page of an agent, and it wants to know who they are. A sign-in of theirs is good for every page of
    /// theirs and is asked for once, so from here on the page has their sign-ins, and shows at once when they were signed in
    /// all the time. `asked`: the agent said that it is for this. `by_hand`: they pressed or typed there.
    pub fn signs_in_there(self: &Rc<Self>, page: &Rc<Page>, asked: bool, by_hand: bool) {
        // A code belongs to a sign-in that began already. Where the person has their hand on it, it goes on as it is.
        let form = match page.signing.borrow().form {
            Some(1 | 2) => true,
            Some(4) => !by_hand,
            _ => false,
        };
        let (address, from) = (page.at(), page.taken_at.borrow().clone());
        // What an agent wrote there stays as long as the person only looks.
        let waits = page.typed.get().0 && !by_hand;
        if page.uses() == Profile::Mine
            || page.moving.get()
            || page.shared.board().holder != Holder::Person
            || !(form || asked)
            || waits
            || site_of(&address).is_none()
        {
            return;
        }
        // A site that sent them elsewhere to sign in knows them by what it keeps itself, so it all begins there.
        let to = if site_of(&from).is_some() && site_of(&from) != site_of(&address) { from } else { address };
        page.theirs.set(true);
        page.moving.set(true);
        self.jobs.push(Job::Elsewhere { page: page.id, address: to });
    }

    /// The person is done on such a page. Whoever signed in there is asked whether its agent may use that, also after a no
    /// from before.
    pub fn gives_back(self: &Rc<Self>, page: &Rc<Page>) {
        if !page.theirs.get() {
            return;
        }
        let address = page.at();
        self.sites.borrow_mut().asks_again(page.by.get(), &address);
        let of = Rc::downgrade(page);
        page.cookies(&address.clone(), move |all| {
            let Some(page) = of.upgrade().filter(|page| page.uses() == Profile::Mine) else { return };
            let mut marks = signed_in(&all);
            if marks.is_empty() {
                marks = page.signing.borrow().marks(&all, now());
            }
            if !marks.is_empty() {
                page.tell(News::Signed { address, door: None, marks });
            }
        });
    }

    /// The page of an agent goes on at this address with the other sign-ins: the person's where agents may use them, else
    /// its own. The program that works on it does not notice more than a page that loads.
    pub fn elsewhere(self: &Rc<Self>, page: &Rc<Page>, address: String) {
        page.moving.set(false);
        page.moves_on(&address);
        page.closes(true);
        let as_person =
            page.profile != Profile::Mine && (page.theirs.get() || self.sites.borrow().open(&address, page.who()));
        if page.as_person.replace(as_person) != as_person {
            page.changed_profile();
        }
        page.shared.note(|board| {
            board.begun += 1;
            board.address.clone_from(&address);
            // Nobody answers these any more. What only touched the page did its work.
            for (call, touches) in std::mem::take(&mut board.waits) {
                let answer = if touches { Ok(Value::Null) } else { Err("The page went on.".into()) };
                board.answers.insert(call, answer);
            }
        });
        *page.address.borrow_mut() = Some(address);
        page.away.set(false);
        page.asleep.set(None);
        page.knows_account();
        page.tell(News::AsPerson(page.as_person.get()));
        self.start(page);
        if self.keyboard.get() == Some(page.id) && page.placed() {
            page.focus();
        }
    }
}

impl Page {
    /// Where it is, or where it goes first. Never the page to come, while another one is there.
    pub fn at(&self) -> String {
        let there = self.shared.board().address.clone();
        if there.is_empty() || there == "about:blank" {
            return self.address.borrow().clone().unwrap_or_default();
        }
        there
    }

    /// It starts again for the next address. What it came by stays to go back to.
    fn moves_on(&self, next: &str) {
        let (from, back) = (self.shared.board().address.clone(), self.steps_back.take());
        if !back && from.starts_with("http") && from != next {
            self.older.borrow_mut().push(from);
        }
        self.no_form();
    }

    /// A new document: nobody knows yet whether a form stands in it.
    pub fn no_form(&self) {
        let had = self.signing.borrow_mut().form.take();
        if had.is_some_and(|form| form > 0) {
            self.tell(News::SignIn(None));
        }
        // Its address can be the next one already.
        let made = std::mem::take(&mut self.signing.borrow_mut().makes);
        if made {
            self.tell(News::Makes(None));
        }
    }

    /// Whether an agent is in the person's own account here. There it goes at a person's pace.
    pub fn knows_account(&self) {
        let Some(inner) = self.up.upgrade() else { return };
        let address = self.at();
        let its = self.profile != Profile::Mine && self.as_person.get();
        let known = its && inner.sites.borrow().at(&address).is_some();
        self.shared.note(|board| {
            board.paced = known;
            board.theirs = site_of(&address).filter(|_| its).map(|site| (site, known));
            board.notes_account();
        });
    }

    /// The agent that has it, where that one may have the sign-ins of the person at all.
    pub fn who(&self) -> Option<Uuid> {
        self.by.get().filter(|_| self.person.get())
    }

    /// Whose sign-ins it works with now.
    pub fn uses(&self) -> Profile {
        if self.as_person.get() { Profile::Mine } else { self.profile }
    }

    /// Where its sign-ins lie. Where agents have the person's own, whoever may not gets a place in which the person never
    /// signed in: in the one from before there can be one of theirs, beside another that they had themselves.
    pub fn lies_in(&self) -> Profile {
        let apart = self.up.upgrade().is_some_and(|inner| inner.sites.borrow().rest == Agents::May);
        #[cfg(windows)]
        let apart = apart && !self.is_from_before.get();
        match self.uses() {
            Profile::Account(it) if apart => crate::signs::apart(it),
            it => it,
        }
    }

    /// The pages of the engine and of extensions are the person's alone, whatever leads an agent to them.
    pub fn is_for(&self, address: &str) -> bool {
        let web = ["http:", "https:", "about:", "blob:", "data:", "file:"];
        self.profile == Profile::Mine || web.iter().any(|it| address.starts_with(it))
    }

    /// Whether the engine may go there with the sign-ins that it has. If not, the page starts again with the others.
    pub fn may_go(&self, address: &str) -> bool {
        if !self.is_for(address) {
            return false;
        }
        let Some(inner) = self.up.upgrade().filter(|_| self.profile != Profile::Mine && !self.theirs.get()) else {
            return true;
        };
        if site_of(address).is_none() || inner.sites.borrow().open(address, self.who()) == self.as_person.get() {
            return true;
        }
        self.moving.set(true);
        self.shared.note(|board| {
            board.begun += 1;
            board.loading = true;
        });
        inner.jobs.push(Job::Elsewhere { page: self.id, address: address.into() });
        false
    }

    /// A frame of a site that is closed to agents shows nothing to one that is here as the person.
    pub fn may_hold(&self, address: &str) -> bool {
        if !self.is_for(address) {
            return false;
        }
        let Some(inner) = self.up.upgrade().filter(|_| self.as_person.get() && !self.theirs.get()) else {
            return true;
        };
        let sites = inner.sites.borrow();
        sites.at(address).is_none() && !sites.is_closed(address) || sites.open(address, self.who())
    }

    /// What an agent hears of whose sign-in it has here.
    pub fn whose(&self, address: &str) -> Option<String> {
        let inner = self.up.upgrade().filter(|_| self.profile != Profile::Mine)?;
        inner.sites.borrow().whose(address, self.who())
    }

    /// An agent that comes where passwords for programs are made ends there, before it sees anything.
    pub fn shuts_the_maker(self: &Rc<Self>) {
        if let Some(inner) = self.up.upgrade().filter(|inner| self.busy() && inner.makes(&self.at())) {
            inner.finish(self, End::Maker);
        }
    }

    pub fn hides(&self, secret: &Secret) {
        self.shared.note(|board| board.hides(secret.words().to_owned()));
    }

    /// The page fetched something by itself, and with that a site can renew a sign-in, or make one.
    pub fn fetched(self: &Rc<Self>) {
        if self.uses() == Profile::Mine {
            self.lasts(&self.shared.board().address.clone());
            self.came_in();
        }
    }

    /// What the scripts in the page say of a sign-in. Only the person's hand counts.
    pub fn signs(self: &Rc<Self>, what: &Value) {
        if let Some(form) = what["form"].as_u64() {
            return self.form(form as u8);
        }
        if let Some(far) = what["makes"].as_u64() {
            let there = self.profile == Profile::Mine && self.up.upgrade().is_some_and(|it| it.makes(&self.at()));
            let far = match far {
                1 => Some(Making::Form),
                2 => Some(Making::Nothing),
                3 => Some(Making::Made),
                _ => None,
            };
            let far = far.filter(|_| there);
            self.signing.borrow_mut().makes = far.is_some();
            return self.tell(News::Makes(far));
        }
        if let Some(app) = what["app"].as_str() {
            let there = self.profile == Profile::Mine && !self.lent();
            let there = there && self.up.upgrade().is_some_and(|it| it.is_app(&self.at()));
            if there && nova_model::servers::is_slack_app(app) {
                self.tell(News::App(app.into()));
            }
            return;
        }
        if what["fetched"] == true {
            if let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) {
                self.fetched();
                inner.timer(self.id, Timer::Fetched, FETCHED);
            }
            return;
        }
        if let Some(all) = what["writes"].as_array() {
            let mut all: Vec<_> = all.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect();
            all.sort_by_key(|it| std::cmp::Reverse(it.len()));
            return self.shared.note(|board| board.writes = all);
        }
        if let Some(all) = what["hides"].as_array() {
            return all.iter().filter_map(Value::as_str).for_each(|it| self.hides(&Secret::new(it.into())));
        }
        let name = what["name"].as_str().unwrap_or_default().trim().to_owned();
        let Some(words) = what["words"].as_str() else {
            self.signing.borrow_mut().name = name;
            return;
        };
        if self.lent() {
            return;
        }
        let secret = Secret::new(words.into());
        // On every page, whoever's: what an agent reads there later is without it.
        self.hides(&secret);
        let origin = origin_of(&self.shared.board().address);
        let mut it = self.signing.borrow_mut();
        let name = if name.is_empty() { it.name.clone() } else { name };
        it.sent = origin.filter(|_| self.uses() == Profile::Mine).map(|origin| Sent {
            origin,
            name,
            secret,
            at: Instant::now(),
        });
        drop(it);
        self.waits_for_site();
    }

    /// A form stands there, or none does.
    fn form(self: &Rc<Self>, form: u8) {
        if self.uses() != Profile::Mine {
            self.signing.borrow_mut().form = Some(form);
            if let Some(inner) = self.up.upgrade() {
                inner.signs_in_there(self, false, false);
            }
            return;
        }
        // A code is good for once and nothing to keep.
        let form = if form == 4 { 0 } else { form };
        let new = self.signing.borrow_mut().form.replace(form) != Some(2);
        let address = self.shared.board().address.clone();
        if form == 0 {
            self.lasts(&address);
        }
        let origin = origin_of(&address);
        if form == 2 {
            let mut it = self.signing.borrow_mut();
            // It is there again, so the site did not take what it was sent.
            if new {
                it.sent = None;
            }
            let same = it.offered.as_ref().is_some_and(|o| Some(&o.origin) == origin.as_ref());
            if same && it.offered.take().is_some() {
                drop(it);
                self.tell(News::Offers(None));
            }
            let page = Rc::downgrade(self);
            self.cookies(&address, move |all| {
                if let Some(page) = page.upgrade() {
                    let mut it = page.signing.borrow_mut();
                    it.before = it.cookies(&all);
                }
            });
        }
        let names = |origin: &str| self.up.upgrade()?.logins.borrow().as_ref()?.names(origin).ok();
        self.tell(News::SignIn(
            origin
                .filter(|_| matches!(form, 1 | 2))
                .map(|origin| Form { names: names(&origin).unwrap_or_default(), origin }),
        ));
        self.waits_for_site();
    }

    /// After something was sent: when the form stays away the site took it.
    pub fn waits_for_site(&self) {
        let it = self.signing.borrow();
        if let Some(inner) = self.up.upgrade().filter(|_| it.sent.is_some()) {
            inner.timer(self.id, Timer::Taken, TAKEN);
        }
    }

    /// The form was away for a while.
    pub fn stayed_away(self: &Rc<Self>) {
        self.came_in();
        let address = {
            let board = self.shared.board();
            if board.loading || self.signing.borrow().form.is_none() {
                drop(board);
                return self.waits_for_site();
            }
            board.address.clone()
        };
        let form = self.signing.borrow().form;
        let decided = self.signing.borrow_mut().sent.take_if(|sent| form == Some(0) || sent.at.elapsed() > DECIDED);
        let Some(sent) = decided.filter(|_| matches!(form, Some(0 | 3))) else { return self.waits_for_site() };
        self.lasts(&address);
        let (page, at) = (Rc::downgrade(self), address.clone());
        self.cookies(&address, move |all| {
            if let Some(page) = page.upgrade() {
                let marks = page.signing.borrow().marks(&all, now());
                page.tell(News::Signed { address: at, door: Some(sent.origin.clone()), marks });
                page.offers(sent);
            }
        });
    }

    /// Nothing is offered that is kept already, or that nobody could keep. Neither is what is sealed until Hello opens it:
    /// it is kept, and nobody can say yet whether it is another.
    fn offers(&self, sent: Sent) {
        let known = self.up.upgrade().and_then(|inner| {
            let logins = inner.logins.borrow();
            logins.as_ref().map(|all| all.secret(&sent.origin, &sent.name))
        });
        let other = match known {
            Some(Ok(None)) => false,
            Some(Ok(Some(kept))) if kept != sent.secret => true,
            // Nobody opens the one that is there any more.
            Some(Err(why)) if why == OTHER => true,
            _ => return,
        };
        let offer = Offer { origin: sent.origin.clone(), name: sent.name.clone(), other };
        self.signing.borrow_mut().offered = Some(sent);
        self.tell(News::Offers(Some(offer)));
    }

    /// What a site keeps only until the engine ends is to last: the person closes Nova and does not mean to sign out. Nobody
    /// says there when a site keeps something, so each page looks when it is there.
    #[cfg(windows)]
    pub fn lasts(self: &Rc<Self>, address: &str) {
        self.lasts_now(address, Rc::default());
    }

    /// `open`: how many answers of the engine are still to come.
    #[cfg(windows)]
    pub fn lasts_now(self: &Rc<Self>, address: &str, open: Rc<Cell<usize>>) {
        let (page, address) = (Rc::downgrade(self), address.to_owned());
        open.set(open.get() + 1);
        let mut all = self.ways.take();
        all.push(address.clone());
        self.cookies_of(&all, move |all| match page.upgrade() {
            Some(page) => page.make_last(&all, &address, open),
            None => open.set(open.get() - 1),
        });
    }

    #[cfg(windows)]
    pub fn make_last(&self, all: &Value, address: &str, open: Rc<Cell<usize>>) {
        let last = lasting(all, address, now());
        let done = move || open.set(open.get() - 1);
        if last.is_empty() {
            return done();
        }
        self.call("", "Network.setCookies", &json!({ "cookies": last }), Box::new(move |_| done()));
    }

    /// It stands at a site where nobody knows of a sign-in, and may have come there by a door elsewhere: then what the site
    /// keeps since then says that the person is signed in. Where it did not, that is remembered for the next time.
    pub fn came_in(self: &Rc<Self>) {
        let address = self.shared.board().address.clone();
        let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine && site_of(&address).is_some())
        else {
            return;
        };
        if inner.sites.borrow().at(&address).is_some() {
            return;
        }
        let way = self.shared.note(|board| (!board.log.way.is_quiet()).then(|| board.log.way.clone()));
        let page = Rc::downgrade(self);
        self.cookies(&address.clone(), move |all| {
            let Some(way) = way else { return inner.quiet.borrow_mut().stands(&address, &all) };
            let marks = inner.quiet.borrow().came(&address, &all, &way, now());
            if let Some(page) = page.upgrade().filter(|_| !marks.is_empty()) {
                page.shared.note(|board| board.log.way = Default::default());
                page.tell(News::Signed { address, door: None, marks });
            }
        });
    }

    /// Whether the person's own store has anything of the site where an agent is with its own.
    fn has_mine(self: &Rc<Self>, inner: &Inner) {
        let address = self.shared.board().address.clone();
        let Some(mine) = inner.mine().filter(|_| self.person.get() && site_of(&address).is_some()) else {
            return self.tell(News::HasMine(false));
        };
        let page = Rc::downgrade(self);
        mine.cookies(&address.clone(), move |all| {
            let page = page.upgrade().filter(|page| page.shared.board().address == address);
            page.into_iter().for_each(|page| page.tell(News::HasMine(list_of(&all).next().is_some())));
        });
    }

    /// It came to a site where the person is signed in, or where nobody knows that yet. Then their own cookies say it, also
    /// when an agent is the first who comes there.
    pub fn stays(self: &Rc<Self>) {
        let address = self.shared.board().address.clone();
        let Some(inner) = self.up.upgrade() else { return };
        let is_mine = self.uses() == Profile::Mine;
        if is_mine && site_of(&address).is_some() {
            self.lasts(&address);
        }
        if is_mine {
            inner.tells_opener(self);
            self.came_in();
        } else {
            self.has_mine(&inner);
        }
        if inner.sites.borrow().at(&address).is_some() {
            return;
        }
        let Some(mine) = (if is_mine { Some(self.clone()) } else { inner.mine() }) else { return };
        let page = Rc::downgrade(self);
        mine.cookies(&address.clone(), move |all| {
            let marks = signed_in(&all);
            if let Some(page) = page.upgrade().filter(|_| !marks.is_empty()) {
                page.tell(News::Signed { address, door: None, marks });
            }
        });
    }
}
