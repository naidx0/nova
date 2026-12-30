//! What the system's engine keeps for a site, told and taken in the words that `signing.rs` has for it on every system.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::NSModalPanelRunLoopMode;
use objc2_foundation::*;
use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
use serde_json::{Value, json};

use super::Inner;
use super::both::{Page, Timer};
use crate::signs::LASTS;
use crate::{PageId, Profile, site_of};

/// Stands for the store itself among the pages.
const NOBODY: PageId = PageId(0);

/// So long after a page came, or its form went, it is looked at what the site keeps: it keeps several things in a row.
pub const SOON: Duration = Duration::from_millis(700);
/// And so long after a press: many a site signs in on the page that is there already.
pub const LATER: Duration = Duration::from_secs(5);
/// So long Nova waits for the engine when it closes.
const CLOSES: Duration = Duration::from_secs(1);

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

    /// What a site means to end with the browser lasts: the person closes Nova, their tabs come back, and they never meant to
    /// sign out. Every browser that opens its tabs again does the same. Says how many answers of the engine are still to come.
    pub fn makes_last(&self) -> Rc<Cell<usize>> {
        let open = Rc::new(Cell::new(0));
        let Some(cookies) = self.cookies.get() else { return open };
        let one = |open: &Rc<Cell<usize>>| {
            let open = open.clone();
            open.set(open.get() + 1);
            RcBlock::new(move || open.set(open.get() - 1))
        };
        let (to, waits, all_there) = (cookies.clone(), open.clone(), one(&open));
        let there = RcBlock::new(move |all: NonNull<NSArray<NSHTTPCookie>>| {
            // SAFETY: the engine hands over a live list.
            let all = unsafe { all.as_ref() };
            for cookie in all.iter().filter(|cookie| cookie.isSessionOnly()) {
                let Some(its) = cookie.properties() else { continue };
                let its = NSMutableDictionary::dictionaryWithDictionary(&its);
                // SAFETY: names of the system's and what it wants for them, on the main thread.
                unsafe {
                    its.removeObjectForKey(NSHTTPCookieDiscard);
                    its.insert(NSHTTPCookieExpires, &NSDate::dateWithTimeIntervalSinceNow(LASTS));
                    if let Some(cookie) = NSHTTPCookie::cookieWithProperties(&its) {
                        to.setCookie_completionHandler(&cookie, Some(&one(&waits)));
                    }
                }
            }
            all_there.call(());
        });
        // SAFETY: on the main thread, where the answer comes too.
        unsafe { cookies.getAllCookies(&there) };
        open
    }

    /// Nova closes, and what a site renewed a moment ago is to last too. The engine answers in milliseconds, or never.
    pub fn makes_last_now(&self) {
        let (open, end) = (self.makes_last(), Instant::now() + CLOSES);
        while open.get() > 0 && Instant::now() < end {
            let soon = NSDate::dateWithTimeIntervalSinceNow(0.01);
            // SAFETY: the name of a mode of the system's. In this one a window hears nothing of the person any more.
            NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSModalPanelRunLoopMode }, &soon);
        }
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

impl Page {
    fn store(&self) -> Option<Retained<WKWebsiteDataStore>> {
        // SAFETY: a live view on its own thread.
        self.view().map(|view| unsafe { view.configuration().websiteDataStore() })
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

    pub fn lasts(&self, _: &str) {
        if let Some((inner, store)) = self.up.upgrade().zip(self.store()) {
            // SAFETY: a live store, on the main thread.
            inner.cookies.get_or_init(|| unsafe { store.httpCookieStore() });
            inner.looks_in(SOON);
        }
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
