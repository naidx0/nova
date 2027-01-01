//! What the system's engine keeps for a site, told and taken in the words that `signing.rs` has for it on every system.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSModalPanelRunLoopMode;
use objc2_foundation::*;
use objc2_web_kit::{WKHTTPCookieStore, WKWebsiteDataRecord, WKWebsiteDataStore};
use serde_json::{Value, json};

use super::both::{Page, Timer};
use super::{Inner, Pages, later};
use crate::signins::{Came, Cookie, Named, SameSite, Took, site_at};
use crate::signs::{ASIDE, Does, KEEPS, KNOWN, LASTS, Secret, Stands, TURNS, signed_in, stand_by};
use crate::{PageId, Profile, site_of};

/// Stands for the store itself among the pages.
const NOBODY: PageId = PageId(0);

/// So long after a page came, or its form went, it is looked at what the site keeps: it keeps several things in a row.
pub const SOON: Duration = Duration::from_millis(700);
/// And so long after a press: many a site signs in on the page that is there already.
pub const LATER: Duration = Duration::from_secs(5);
/// So long Nova waits for the engine when it closes, and a page for what the engine is to have before it loads.
const CLOSES: Duration = Duration::from_secs(1);
/// So long what a closed page had asked for may still come.
const ON_ITS_WAY: Duration = Duration::from_millis(50);

impl Inner {
    /// The engine can say when a site keeps something, but stops saying it after a few seconds. So it is looked at when
    /// something happened that can be a sign-in.
    pub fn looks_in(self: &Rc<Self>, time: Duration) {
        let left = |timer: &Retained<NSTimer>| timer.fireDate().timeIntervalSinceNow();
        let sooner = self.timers.borrow().get(&(NOBODY, Timer::Kept)).is_some_and(|it| left(it) <= time.as_secs_f64());
        if !sooner {
            self.timer(NOBODY, Timer::Kept, time);
        }
    }

    /// A copy of each of the person's that goes with the engine stands beside it, and comes back into a new one: see
    /// `signs::stand_by`. `may`: whether it is still wanted when the engine has answered. `done` once all of it is in.
    fn stands_by(&self, last: bool, may: impl Fn() -> bool + 'static, done: impl FnOnce() + 'static) {
        let Some(store) = self.cookies.get().cloned() else { return done() };
        let to = store.clone();
        every(&store, move |all| {
            if !may() {
                return;
            }
            let now = NSDate::now().timeIntervalSince1970() as i64;
            let does = stand_by(&all.iter().map(|it| stands(it)).collect::<Vec<_>>(), now, last);
            let one = after(does.len() + 1, done);
            for what in does {
                let new = match what {
                    Does::Goes(at) => {
                        // SAFETY: on the main thread, where the answer comes too, here and below.
                        unsafe { to.deleteCookie_completionHandler(&all[at], Some(&one)) };
                        continue;
                    }
                    Does::Copies(at, before) => copy_of(&all[at], before),
                    Does::Back(at) => {
                        let own = own_of(&all[at]);
                        #[cfg(debug_assertions)]
                        own.iter().for_each(|it| crate::writes_back(&it.name().to_string(), &it.value().to_string()));
                        own
                    }
                    Does::Knows => known(),
                };
                match new {
                    Some(new) => unsafe { to.setCookie_completionHandler(&new, Some(&one)) },
                    None => one.call(()),
                }
            }
            one.call(());
        });
    }

    pub fn makes_last(&self) {
        self.stands_by(false, || true, || {});
    }

    /// Nova closes, and what a site renewed a moment ago is to last too. Every page is closed, so after what was still on its
    /// way nothing renews one any more. The engine answers in milliseconds, or never.
    pub fn makes_last_now(&self) {
        if self.cookies.get().is_none() {
            return;
        }
        let open = Rc::new(Cell::new(true));
        let waits = |time: Duration| {
            let end = Instant::now() + time;
            while open.get() && Instant::now() < end {
                let soon = NSDate::dateWithTimeIntervalSinceNow(0.01);
                // SAFETY: the name of a mode of the system's. In this one a window hears nothing of the person any more.
                NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSModalPanelRunLoopMode }, &soon);
            }
        };
        waits(ON_ITS_WAY);
        let all = open.clone();
        self.stands_by(true, || true, move || all.set(false));
        waits(CLOSES);
    }

    /// Takes away everything that the site of this address keeps for the person.
    pub fn forgets(&self, address: &str) {
        let (Ok(store), Some(site)) = (self.store(Profile::Mine), site_of(address)) else { return };
        // The engine calls it by its name alone.
        let site = site.split(':').next().unwrap_or_default().to_owned();
        // SAFETY: on the main thread, where the answers come too; the engine hands over a live list.
        unsafe {
            let (kinds, from) = (WKWebsiteDataStore::allWebsiteDataTypes(self.main), store.clone());
            let what = kinds.clone();
            let there = RcBlock::new(move |all: NonNull<NSArray<WKWebsiteDataRecord>>| {
                let its: Vec<_> = all.as_ref().iter().filter(|it| it.displayName().to_string() == site).collect();
                let its = NSArray::from_retained_slice(&its);
                from.removeDataOfTypes_forDataRecords_completionHandler(&what, &its, &RcBlock::new(|| {}));
            });
            store.fetchDataRecordsOfTypes_completionHandler(&kinds, &there);
        }
    }
}

impl Pages {
    /// Takes in what the person has in another browser. A site where they are signed in here stays as it is. The answer comes
    /// when the engine was asked for all of them again.
    pub fn takes_in(&self, new: Vec<Cookie>, done: impl FnOnce(Result<Took, String>) + 'static) {
        let Some(alone) = alone() else { return done(Err("Sign-ins come in already.".into())) };
        let done = move |it| {
            drop(alone);
            done(it);
        };
        let inner = self.0.clone();
        let store = match inner.store(Profile::Mine) {
            // SAFETY: a live store, on the main thread.
            Ok(store) => unsafe { store.httpCookieStore() },
            Err(why) => return done(Err(why)),
        };
        let to = store.clone();
        has(&store, move |all| {
            let own = by_site(all.iter().map(|it| (it.domain().to_string(), told(it))));
            let is_in = |site: &str| {
                let known = inner.sites.borrow().at(&format!("https://{site}")).is_some();
                known || own.get(site).is_some_and(|its| !signed_in(&json!({ "cookies": its })).is_empty())
            };
            let there = all.iter().map(|it| named(it)).collect();
            let (goes, kept) = parts(new, is_in, &there);
            let takes: HashSet<_> = goes.iter().map(Cookie::named).collect();
            let before = all.iter().filter(|it| takes.contains(&named(it))).map(|it| held(it)).collect();
            puts(to, goes, vec![], Took { kept, before, ..Took::default() }, true, done);
        });
    }

    /// Takes them out again, whatever is in them by now, and puts back what stood in their place. Says which are still there.
    pub fn takes_out(&self, all: Vec<Named>, before: Vec<Cookie>, done: impl FnOnce(Vec<Named>) + 'static) {
        // SAFETY: a live store, on the main thread.
        let store = match self.0.store(Profile::Mine) {
            Ok(store) => unsafe { store.httpCookieStore() },
            Err(_) => return done(all),
        };
        let from = store.clone();
        has(&store, move |there| {
            // Another one in its place takes the first one out.
            let comes: HashSet<_> = before.iter().map(Cookie::named).collect();
            let goes: HashSet<_> = all.into_iter().filter(|it| !comes.contains(it)).collect();
            let old: Vec<_> = there.iter().filter(|it| goes.contains(&named(it))).collect();
            let new: Vec<_> = before.iter().filter_map(made).collect();
            let to = from.clone();
            let one = after(old.len() + new.len() + 1, move || {
                has(&to, move |there| done(there.iter().map(|it| named(it)).filter(|it| goes.contains(it)).collect()));
            });
            // SAFETY: as above, where each answer comes too.
            unsafe {
                old.iter().for_each(|it| from.deleteCookie_completionHandler(it, Some(&one)));
                new.iter().for_each(|it| from.setCookie_completionHandler(it, Some(&one)));
            }
            one.call(());
        });
    }
}

/// Calls it once it was called so many times itself.
fn after(many: usize, then: impl FnOnce() + 'static) -> RcBlock<dyn Fn()> {
    let (open, then) = (Cell::new(many), Cell::new(Some(then)));
    RcBlock::new(move || {
        open.set(open.get() - 1);
        if open.get() == 0 {
            then.take().into_iter().for_each(|then| then());
        }
    })
}

/// Held by whoever takes some in. Two windows at once would both find a site free, and the later one would take it.
fn alone() -> Option<Rc<()>> {
    thread_local!(static NOW: RefCell<Weak<()>> = const { RefCell::new(Weak::new()) });
    NOW.with_borrow_mut(|now| {
        let it = now.upgrade().is_none().then(Rc::default)?;
        *now = Rc::downgrade(&it);
        Some(it)
    })
}

/// Those that go in, and the sites that stay as they are: where one is signed in here, and where one of them would take the
/// place of what is there and nothing says whether that is a sign-in.
fn parts(new: Vec<Cookie>, is_in: impl Fn(&str) -> bool, there: &HashSet<Named>) -> (Vec<Cookie>, Vec<String>) {
    let mut each: BTreeMap<_, Vec<Cookie>> = BTreeMap::new();
    for it in new {
        each.entry(site_at(&it.host)).or_default().push(it);
    }
    let (mut goes, mut kept) = (vec![], vec![]);
    for (site, its) in each {
        let told = |it: &Cookie| json!({ "name": it.name, "value": it.value.words(), "httpOnly": it.http_only });
        let unknown = || signed_in(&json!({ "cookies": its.iter().map(told).collect::<Vec<_>>() })).is_empty();
        let takes = its.iter().any(|it| there.contains(&it.named()));
        match site.filter(|site| is_in(site) || takes && unknown()) {
            Some(site) => kept.push(site),
            None => goes.extend(its),
        }
    }
    (goes, kept)
}

fn named(it: &NSHTTPCookie) -> Named {
    [it.domain(), it.path(), it.name()].map(|it| it.to_string())
}

fn by_site(all: impl Iterator<Item = (String, Value)>) -> BTreeMap<String, Vec<Value>> {
    let mut each: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (host, mut it) in all {
        it["domain"] = json!(host);
        if let Some(site) = site_at(&host) {
            each.entry(site).or_default().push(it);
        }
    }
    each
}

/// Where one is signed in at a site, by what came of it. The marks have to go to that very address: it is asked for them
/// later, and without one of them it would say that one is signed out.
fn came_at(site: String, its: &[Value]) -> Came {
    let host = |it: &Value| it["domain"].as_str().unwrap_or_default().trim_start_matches('.').to_owned();
    let says = |its: &[&Value]| signed_in(&json!({ "cookies": its }));
    let Some(at) = its.iter().find(|it| !says(&[it]).is_empty()).map(host) else {
        return Came { address: format!("https://{site}"), site, marks: vec![] };
    };
    let goes = |it: &&Value| {
        let own = host(it);
        own == at || it["domain"].as_str().is_some_and(|it| it.starts_with('.')) && at.ends_with(&format!(".{own}"))
    };
    let mut marks = says(&its.iter().filter(goes).collect::<Vec<_>>());
    marks.sort();
    marks.dedup();
    Came { site, address: format!("https://{at}"), marks }
}

/// All that the engine has of the sites. What Nova set beside them is none of theirs.
fn has(store: &WKHTTPCookieStore, then: impl FnOnce(Vec<Retained<NSHTTPCookie>>) + 'static) {
    every(store, |mut all| {
        all.retain(|it| it.domain().to_string() != KNOWN && !it.path().to_string().starts_with(ASIDE));
        then(all);
    });
}

/// How the system calls the page around one, where the engine keeps those apart.
const AROUND: &str = "StoragePartition";

fn stands(it: &NSHTTPCookie) -> Stands {
    let [host, path, name] = named(it);
    let around = it.properties().and_then(|its| its.objectForKey(&*NSString::from_str(AROUND)));
    let around = around.and_then(|it| it.downcast::<NSString>().ok()).map(|it| it.to_string()).unwrap_or_default();
    let ends = it.expiresDate().filter(|_| !it.isSessionOnly()).map(|it| it.timeIntervalSince1970() as i64);
    Stands { host, path, name, around, value: it.value().to_string(), ends }
}

/// The same with another name and place, and with days or without.
fn as_it_is(it: &NSHTTPCookie, name: &str, path: &str, days: bool) -> Option<Retained<NSHTTPCookie>> {
    let its = NSMutableDictionary::dictionaryWithDictionary(&*it.properties()?);
    // SAFETY: names of the system's and what it wants for them.
    unsafe {
        its.removeObjectForKey(NSHTTPCookieDiscard);
        its.removeObjectForKey(NSHTTPCookieExpires);
        its.removeObjectForKey(NSHTTPCookieMaximumAge);
        its.insert(NSHTTPCookieName, &NSString::from_str(name));
        its.insert(NSHTTPCookiePath, &NSString::from_str(path));
        if days {
            its.insert(NSHTTPCookieExpires, &NSDate::dateWithTimeIntervalSinceNow(LASTS));
        } else {
            its.insert(NSHTTPCookieDiscard, &NSString::from_str("TRUE"));
        }
        NSHTTPCookie::cookieWithProperties(&its)
    }
}

fn copy_of(it: &NSHTTPCookie, before: &str) -> Option<Retained<NSHTTPCookie>> {
    as_it_is(it, &format!("{before}{}", it.name()), &format!("{ASIDE}{}", it.path()), true)
}

fn own_of(copy: &NSHTTPCookie) -> Option<Retained<NSHTTPCookie>> {
    let (name, path) = (copy.name().to_string(), copy.path().to_string());
    let name = [KEEPS, TURNS].into_iter().find_map(|before| name.strip_prefix(before))?;
    as_it_is(copy, name, path.strip_prefix(ASIDE)?, false)
}

fn known() -> Option<Retained<NSHTTPCookie>> {
    let its = NSMutableDictionary::<NSHTTPCookiePropertyKey, AnyObject>::new();
    let words = NSString::from_str;
    // SAFETY: as above.
    unsafe {
        its.insert(NSHTTPCookieDomain, &words(KNOWN));
        its.insert(NSHTTPCookiePath, &words("/"));
        its.insert(NSHTTPCookieName, &words("here"));
        its.insert(NSHTTPCookieValue, &words("1"));
        its.insert(NSHTTPCookieDiscard, &words("TRUE"));
        NSHTTPCookie::cookieWithProperties(&its)
    }
}

/// All that the engine has.
fn every(store: &WKHTTPCookieStore, then: impl FnOnce(Vec<Retained<NSHTTPCookie>>) + 'static) {
    let then = Cell::new(Some(then));
    let there = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
        // SAFETY: the engine hands over a live list.
        then.take().into_iter().for_each(|then| then(unsafe { all.as_ref() }.to_vec()));
    });
    // SAFETY: on the main thread, where the answer comes too.
    unsafe { store.getAllCookies(&there) };
}

/// Whether one came, by what is in its place now and what was there before. A site that is open can have renewed it already.
fn has_come(new: &str, now: Option<&str>, before: Option<&str>) -> bool {
    now.is_some_and(|now| now == new || before != Some(now))
}

/// Puts them in and looks what is there. What is missing gets one more try.
fn puts(
    store: Retained<WKHTTPCookieStore>,
    new: Vec<Cookie>,
    mut came: Vec<(String, Value)>,
    mut took: Took,
    again: bool,
    done: impl FnOnce(Result<Took, String>) + 'static,
) {
    let made: Vec<_> = new.iter().filter_map(made).collect();
    let to = store.clone();
    let one = after(made.len() + 1, move || {
        let from = to.clone();
        has(&from, move |all| {
            let there: BTreeMap<_, _> = all.iter().map(|it| (named(it), it)).collect();
            let before: BTreeMap<_, _> = took.before.iter().map(|it| (it.named(), it.value.words())).collect();
            let (here, left): (Vec<_>, Vec<_>) = new.into_iter().partition(|it| {
                let now = there.get(&it.named()).map(|it| it.value().to_string());
                has_come(it.value.words(), now.as_deref(), before.get(&it.named()).copied())
            });
            for it in here {
                came.push((it.host.clone(), told(there[&it.named()])));
                took.cookies.push(it.named());
            }
            if again && !left.is_empty() {
                return puts(to, left, came, took, false, done);
            }
            // Those stand where they stood.
            let gone: HashSet<_> = left.iter().map(Cookie::named).collect();
            took.before.retain(|it| !gone.contains(&it.named()));
            took.missing = left.len();
            took.sites = by_site(came.into_iter()).into_iter().map(|(site, its)| came_at(site, &its)).collect();
            done(Ok(took));
        });
    });
    // SAFETY: on the main thread, where each answer comes too.
    made.iter().for_each(|it| unsafe { store.setCookie_completionHandler(it, Some(&one)) });
    // Also without any there is an answer.
    one.call(());
}

/// One that the engine has, so that it can have it again.
fn held(it: &NSHTTPCookie) -> Cookie {
    let [host, path, name] = named(it);
    let same_site = it.sameSitePolicy().and_then(|it| match &*it.to_string() {
        "lax" => Some(SameSite::Lax),
        "strict" => Some(SameSite::Strict),
        _ => None,
    });
    let ends = it.expiresDate().map(|it| it.timeIntervalSince1970() as i64);
    let value = Secret::new(it.value().to_string());
    Cookie { host, path, name, value, ends, secure: it.isSecure(), http_only: it.isHTTPOnly(), same_site }
}

/// As the engine has them. One that goes with the browser lasts as long as a copy of Nova's does.
fn made(it: &Cookie) -> Option<Retained<NSHTTPCookie>> {
    let its = NSMutableDictionary::<NSHTTPCookiePropertyKey, AnyObject>::new();
    let ends = match it.ends {
        Some(ends) => NSDate::dateWithTimeIntervalSince1970(ends as f64),
        None => NSDate::dateWithTimeIntervalSinceNow(LASTS),
    };
    let words = NSString::from_str;
    // SAFETY: names of the system's and what it wants for them.
    unsafe {
        its.insert(NSHTTPCookieDomain, &words(&it.host));
        its.insert(NSHTTPCookiePath, &words(&it.path));
        its.insert(NSHTTPCookieName, &words(&it.name));
        its.insert(NSHTTPCookieValue, &words(it.value.words()));
        its.insert(NSHTTPCookieExpires, &ends);
        if it.secure {
            its.insert(NSHTTPCookieSecure, &words("TRUE"));
        }
        // The system has no name for this one, and knows it.
        if it.http_only {
            its.insert(&*words("HttpOnly"), &words("TRUE"));
        }
        // To this engine one that says nothing goes everywhere, as one that says so.
        match it.same_site {
            Some(SameSite::Lax) => its.insert(NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteLax),
            Some(SameSite::Strict) => its.insert(NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict),
            Some(SameSite::None) | None => {}
        }
        NSHTTPCookie::cookieWithProperties(&its)
    }
}

impl Page {
    fn store(&self) -> Option<Retained<WKWebsiteDataStore>> {
        self.view().map(|view| view.store())
    }

    /// The cookies that go to this address.
    pub fn cookies(&self, address: &str, done: impl FnOnce(Value) + 'static) {
        let url = NSURL::URLWithString(&NSString::from_str(address));
        let (Some(store), Some(url)) = (self.store(), url) else { return done(Value::Null) };
        let done = Cell::new(Some(done));
        let there = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
            // SAFETY: the engine hands over a live list.
            let all = unsafe { all.as_ref() };
            let its: Vec<_> = all.iter().filter(|cookie| goes_to(cookie, &url)).map(|cookie| told(&cookie)).collect();
            done.take().into_iter().for_each(|done| done(json!({ "cookies": its })));
        });
        // SAFETY: on the main thread, where the answer comes too.
        unsafe { store.httpCookieStore().getAllCookies(&there) };
    }

    pub fn lasts(&self) {
        if let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) {
            inner.looks_in(SOON);
        }
    }

    /// True when it has to wait for what comes back into a new engine. It loads when that is there.
    pub fn waits_for_keys(self: &Rc<Self>, address: &str) -> bool {
        let Some(inner) = self.up.upgrade().filter(|_| self.uses() == Profile::Mine) else { return false };
        if inner.cookies.get().is_none() {
            let Some(store) = self.store() else { return false };
            // SAFETY: a live store, on the main thread.
            inner.cookies.get_or_init(|| unsafe { store.httpCookieStore() });
            *inner.waits.borrow_mut() = Some(vec![]);
            let (up, still) = (Rc::downgrade(&inner), Rc::downgrade(&inner));
            let goes = move || {
                let waits = up.upgrade().and_then(|inner| inner.waits.take());
                for (page, address) in waits.into_iter().flatten() {
                    page.upgrade().iter().for_each(|page| page.go(&address));
                }
            };
            // One that hears nothing goes on without, and then nothing comes back behind it any more.
            let anyway = goes.clone();
            later(CLOSES, &RcBlock::new(move |_: NonNull<NSTimer>| anyway()));
            inner.stands_by(false, move || still.upgrade().is_some_and(|it| it.waits.borrow().is_some()), goes);
        }
        let mut waits = inner.waits.borrow_mut();
        let Some(waits) = waits.as_mut() else { return false };
        waits.retain(|it| !it.0.ptr_eq(&Rc::downgrade(self)));
        waits.push((Rc::downgrade(self), address.into()));
        true
    }

    /// Asks Nova's corner of the page itself.
    pub fn corner(self: &Rc<Self>, ask: &str, done: impl FnOnce(Value) + 'static) {
        let done = Cell::new(Some(done));
        self.evaluate(&crate::signs::asks(ask), move |said| {
            if let Some(done) = done.take() {
                done(said);
            }
        });
    }
}

/// Whether the engine sends it there. With a dot before its name it is for everything below that name.
fn goes_to(cookie: &NSHTTPCookie, url: &NSURL) -> bool {
    let words = |it: Option<Retained<NSString>>| it.map(|it| it.to_string().to_lowercase()).unwrap_or_default();
    let (host, domain) = (words(url.host()), cookie.domain().to_string().to_lowercase());
    let its = host == domain.trim_start_matches('.') || domain.starts_with('.') && host.ends_with(&domain);
    let path = url.path().map(|path| path.to_string()).unwrap_or_default();
    let safe = !cookie.isSecure() || words(url.scheme()) == "https";
    its && safe && format!("{path}/").starts_with(&cookie.path().to_string())
}

fn told(cookie: &NSHTTPCookie) -> Value {
    json!({
        "name": cookie.name().to_string(),
        "value": cookie.value().to_string(),
        "httpOnly": cookie.isHTTPOnly(),
        "session": cookie.isSessionOnly(),
        "expires": cookie.expiresDate().map(|ends| ends.timeIntervalSince1970()),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn cookie(host: &str, name: &str) -> Cookie {
        Cookie {
            host: host.into(),
            path: "/".into(),
            name: name.into(),
            value: Secret::new("made up".into()),
            ends: None,
            secure: true,
            http_only: true,
            same_site: None,
        }
    }

    /// "sid" can be a sign-in or the number that every visitor gets. With another one in its place the person could be out, and
    /// nothing brings theirs back.
    #[test]
    fn what_can_be_a_sign_in_of_mine_is_never_replaced() {
        let new = vec![
            cookie("in.example", "auth_token"),
            cookie("doubt.example", "sid"),
            cookie(".doubt.example", "wide"),
            cookie("known.example", "auth_token"),
            cookie("known.example", "sid"),
            cookie("free.example", "sid"),
        ];
        let there = ["doubt.example", "known.example"].map(|host| [host, "/", "sid"].map(String::from)).into();
        let (goes, kept) = parts(new, |site| site == "in.example", &there);
        assert_eq!(kept, ["doubt.example", "in.example"]);
        let goes: Vec<_> = goes.iter().map(|it| (&*it.host, &*it.name)).collect();
        // Here its own mark says that nobody is signed in, so its number of a visitor may go.
        assert_eq!(goes, [("free.example", "sid"), ("known.example", "auth_token"), ("known.example", "sid")]);
    }

    /// The page of a site stood open and renewed one at once. It was in, and Undo knew nothing of it.
    #[test]
    fn one_that_the_site_renewed_at_once_came_too() {
        assert!(has_come("new", Some("new"), None) && has_come("new", Some("new"), Some("old")));
        assert!(has_come("new", Some("renewed"), None) && has_come("new", Some("renewed"), Some("old")));
        assert!(has_come("same", Some("same"), Some("same")));
        assert!(!has_come("new", None, None) && !has_come("new", None, Some("old")));
        assert!(!has_come("new", Some("old"), Some("old")), "the engine did not take it");
    }

    #[test]
    fn two_windows_never_take_some_in_at_once() {
        let first = alone();
        assert!(first.is_some() && alone().is_none());
        drop(first);
        assert!(alone().is_some(), "also when it broke off");
    }
}
