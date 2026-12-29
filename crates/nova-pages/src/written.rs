//! What of an address may be written down. The words behind its `?` or `#` can be a password that somebody typed on the page
//! before, so they are left out, except where the person or an agent opened that address by itself, or where the page that
//! led there said as its last word for this one step that nothing ever stood in a password field of it. No word, a late one
//! and a broken one all mean no. One gap is known: what a script of the site writes into such a field and takes out again
//! within a moment, while nothing else happens on the page, nobody sees. All of this lives only as long as Nova runs, and no address is kept here, only its hash.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use crate::signs::ANSWERS;

/// More than anybody opens in a day. After that nothing new is written whole.
const MOST: usize = 100_000;
/// So many pages may go without a word before nobody can say any more which of them a word belongs to.
const SILENT: usize = 32;

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Whole,
    /// Only the step that led there first can still say otherwise.
    Cut(u64),
}

#[derive(Default)]
struct All {
    by: HashMap<u64, Is>,
    hasher: RandomState,
    steps: u64,
}

static ALL: LazyLock<Mutex<All>> = LazyLock::new(Mutex::default);

fn all() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

impl All {
    /// The engine puts a stroke behind a bare site.
    fn key(&self, address: &str) -> u64 {
        let end = address.find(['?', '#']).unwrap_or(address.len());
        self.hasher.hash_one((address[..end].trim_end_matches('/'), &address[end..]))
    }

    fn is_whole(&self, address: &str) -> bool {
        self.by.get(&self.key(address)) == Some(&Is::Whole)
    }

    fn begins(&mut self, address: &str, is: Is) -> bool {
        let key = self.key(address);
        if self.by.len() >= MOST || self.by.contains_key(&key) {
            return false;
        }
        self.by.insert(key, is);
        true
    }
}

fn has_end(address: &str) -> bool {
    address.contains(['?', '#'])
}

/// So much of it goes into the history, a bookmark, a tab that comes back, and to another computer.
pub fn written(address: &str) -> &str {
    let Some(end) = address.find(['?', '#']) else { return address };
    if !has_a_secret_name(address) && all().is_whole(address) { address } else { &address[..end] }
}

/// The person typed it or took it out of what is written down, another program sent it, or an agent opened it by itself. One
/// that was cut before stays so.
pub fn opened(address: &str) {
    if has_end(address) {
        all().begins(address, Is::Whole);
    }
}

fn plain(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::new(), 0);
    while let Some(byte) = bytes.get(at) {
        let code = bytes.get(at + 1..at + 3).filter(|_| *byte == b'%').and_then(|it| str::from_utf8(it).ok());
        let code = code.and_then(|it| u8::from_str_radix(it, 16).ok());
        out.push(code.unwrap_or(if *byte == b'+' { b' ' } else { *byte }));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parts(address: &str) -> impl Iterator<Item = &str> {
    let end = address.find(['?', '#']).map_or("", |at| &address[at..]);
    end.split(['?', '#', '&', ';', '/'])
}

/// A sign-in can hang on it, whoever opened it.
fn has_a_secret_name(address: &str) -> bool {
    parts(address).filter_map(|it| it.split_once('=')).any(|(name, _)| {
        let name = plain(name).trim().to_lowercase();
        name == "token" || ANSWERS.contains(&&*name)
    })
}

/// What stands behind the names.
fn values(address: &str) -> Vec<String> {
    let values = parts(address);
    values.map(|it| plain(it.split_once('=').map_or(it, |(_, value)| value))).filter(|it| !it.is_empty()).collect()
}

/// Something of a cut address goes on in this one.
fn carries(from: &str, next: &str) -> bool {
    if written(from) == from {
        return false;
    }
    // A whole address can stand in another one, and that in a third.
    let (its, once) = (values(next), plain(next));
    let twice = plain(&once);
    let all = [plain(&twice), twice, once];
    let has = |it: &String| all.iter().any(|all| all.contains(it.as_str()));
    values(from).iter().any(|it| its.contains(it) || it.chars().count() >= 4 && has(it))
}

/// A page led from one address to the next. Gives the number of the step when a word of that page can make the next one whole.
pub fn leads(from: &str, sent: Option<&str>, next: &str) -> Option<u64> {
    if !has_end(next) {
        return None;
    }
    let carried = carries(from, next) || sent.is_some_and(|it| carries(it, next));
    // Nothing was there before, so all depends on what was opened.
    let alone = !is_page(from) && !carried && sent.is_some_and(|it| written(it) == it);
    let mut all = all();
    all.steps += 1;
    let step = all.steps;
    let new = all.begins(next, if alone { Is::Whole } else { Is::Cut(step) });
    (new && !alone && !carried && is_page(from)).then_some(step)
}

pub fn is_clean(step: u64, address: &str) {
    let mut all = all();
    let key = all.key(address);
    if let Some(is) = all.by.get_mut(&key).filter(|it| **it == Is::Cut(step)) {
        *is = Is::Whole;
    }
}

fn is_page(address: &str) -> bool {
    !address.is_empty() && !address.starts_with("about:")
}

/// One page, and what the documents in it said when they went.
#[derive(Default)]
pub struct Led {
    /// The address of the document that is there.
    here: String,
    /// Where somebody sent it, until something is there.
    sent: Option<String>,
    /// The document that is there goes, and said this: whether it is clean.
    said: Option<bool>,
    /// One is gone, and its word is still to come.
    waits: Option<Gone>,
    /// Those that went before it without one.
    silent: Vec<String>,
    lost: bool,
    /// A frame in the document has a field for a password. What stands in it nobody asks.
    frame: bool,
}

struct Gone {
    from: String,
    next: String,
    step: Option<u64>,
    frame: bool,
}

impl Led {
    pub fn here(&self) -> &str {
        &self.here
    }

    pub fn sent(&mut self, address: &str) {
        self.sent = Some(address.into());
    }

    /// Its view is another one now.
    pub fn anew(&mut self, address: Option<String>) {
        *self = Self { sent: address, lost: self.lost, ..Self::default() };
    }

    /// Another document is there.
    pub fn arrives(&mut self, next: &str) {
        let from = std::mem::replace(&mut self.here, next.into());
        if let Some(gone) = self.waits.take() {
            self.owes(gone.from);
        }
        let step = leads(&from, self.sent.take().as_deref(), next);
        let gone = Gone { from, next: next.into(), step, frame: std::mem::take(&mut self.frame) };
        match self.said.take() {
            Some(clean) => self.decides(gone, clean),
            None if is_page(&gone.from) => self.waits = Some(gone),
            None => {}
        }
    }

    /// The address is another one, and as far as one knows the document stayed. It can be asked itself.
    pub fn turns(&mut self, next: &str) -> Option<u64> {
        let from = std::mem::replace(&mut self.here, next.into());
        leads(&from, None, next)
    }

    /// The document that is there answered that it is clean.
    pub fn answers(&self, step: u64, next: &str) {
        if !self.frame {
            is_clean(step, next);
        }
    }

    /// The last word of the document that was at this address.
    pub fn goodbye(&mut self, from: &str, clean: bool) {
        let gone = self.waits.take_if(|it| it.from == from);
        if let Some(at) = self.silent.iter().position(|it| it == from) {
            self.silent.remove(at);
            // Nobody can say which of them spoke, so the word of the other one is still to come and counts for nothing.
            if let Some(gone) = gone {
                self.owes(gone.from);
            }
        } else if let Some(gone) = gone {
            self.decides(gone, clean);
        } else if self.here == from {
            self.said = Some(clean);
        }
    }

    pub fn has_a_field_in_a_frame(&mut self) {
        self.frame = true;
        self.waits.iter_mut().for_each(|it| it.frame = true);
    }

    fn owes(&mut self, from: String) {
        self.silent.push(from);
        self.lost |= self.silent.len() > SILENT;
        self.silent.truncate(SILENT);
    }

    fn decides(&self, gone: Gone, clean: bool) {
        if let Some(step) = gone.step.filter(|_| clean && !gone.frame && !self.lost) {
            is_clean(step, &gone.next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each test has its own site, for what was once written stays so.
    fn at(test: &str, rest: &str) -> String {
        format!("https://{test}.example{rest}")
    }

    fn page(at: &str) -> Led {
        let mut led = Led::default();
        opened(at);
        led.sent(at);
        led.arrives(at);
        led
    }

    #[test]
    fn what_somebody_opened_is_whole_and_a_name_of_a_secret_cuts_it() {
        let it = |rest| at("opened", rest);
        for rest in ["/a?q=fish&page=2", "/a#inbox", "?x=1", "/a?decode=1&tokens=2"] {
            opened(&it(rest));
            assert_eq!(written(&it(rest)), it(rest));
        }
        // As the engine writes it.
        assert_eq!(written(&it("/?x=1")), it("/?x=1"));
        for rest in ["/a?q=1&code=5", "/a?TOKEN=5", "/a#access_token=5&x=1", "/a#/in?ticket=5", "/a?%63ode=5"] {
            opened(&it(rest));
            assert_eq!(written(&it(rest)), it("/a"), "{rest}");
        }
        assert_eq!((written(&it("/b?new=1")), written(&it("/b"))), (&*it("/b"), &*it("/b")), "nobody opened it");
    }

    #[test]
    fn only_the_last_word_of_the_page_that_led_there_makes_it_whole() {
        let it = |rest| at("word", rest);
        // Before the next one is there, and behind it.
        let mut led = page(&it("/"));
        led.goodbye(&it("/"), true);
        led.arrives(&it("/a?q=1"));
        assert_eq!(written(&it("/a?q=1")), it("/a?q=1"));
        led.arrives(&it("/b?q=1"));
        assert_eq!(written(&it("/b?q=1")), it("/b"));
        led.goodbye(&it("/a?q=1"), true);
        assert_eq!(written(&it("/b?q=1")), it("/b?q=1"));
        // One that had something, one that says nothing, and one that is another.
        led.goodbye(&it("/b?q=1"), false);
        led.arrives(&it("/c?q=1"));
        led.arrives(&it("/d?q=1"));
        led.goodbye(&it("/elsewhere"), true);
        assert_eq!((written(&it("/c?q=1")), written(&it("/d?q=1"))), (&*it("/c"), &*it("/d")));
        // Nor does it help later.
        opened(&it("/c?q=1"));
        let mut clean = page(&it("/"));
        clean.goodbye(&it("/"), true);
        clean.arrives(&it("/c?q=1"));
        assert_eq!(written(&it("/c?q=1")), it("/c"));
    }

    #[test]
    fn a_late_word_of_an_older_page_at_the_same_address_counts_for_nothing() {
        let it = |rest| at("late", rest);
        let mut led = page(&it("/"));
        // It loads itself again, and the first of the two says nothing yet.
        led.arrives(&it("/"));
        led.arrives(&it("/a?p=1"));
        led.goodbye(&it("/"), true);
        led.goodbye(&it("/"), false);
        assert_eq!(written(&it("/a?p=1")), it("/a"));
        led.goodbye(&it("/a?p=1"), true);
        led.arrives(&it("/b?q=1"));
        assert_eq!(written(&it("/b?q=1")), it("/b?q=1"), "the next one is sure again");
    }

    #[test]
    fn a_field_in_a_frame_means_no() {
        let it = |rest| at("frame", rest);
        let mut led = page(&it("/"));
        led.has_a_field_in_a_frame();
        led.goodbye(&it("/"), true);
        led.arrives(&it("/a?q=1"));
        assert_eq!(written(&it("/a?q=1")), it("/a"));
        let step = led.turns(&it("/b?q=1")).unwrap();
        led.has_a_field_in_a_frame();
        led.answers(step, &it("/b?q=1"));
        assert_eq!(written(&it("/b?q=1")), it("/b"));
    }

    #[test]
    fn what_was_cut_goes_on_nowhere() {
        let it = |rest| at("carried", rest);
        let mut led = page(&it("/in"));
        led.goodbye(&it("/in"), false);
        led.arrives(&it("/a?p=tiger%2047&x=1"));
        for next in ["/b?back=tiger+47", "/c?to=%2Fa%3Fp%3Dtiger%252047", "/d?x=1"] {
            let mut led = page(&it("/a?p=tiger%2047&x=1"));
            led.goodbye(&it("/a?p=tiger%2047&x=1"), true);
            led.arrives(&it(next));
            assert!(!written(&it(next)).contains('?'), "{next}");
        }
        // What does not have it is whole.
        led.goodbye(&it("/a?p=tiger%2047&x=1"), true);
        led.arrives(&it("/e?q=fish"));
        assert_eq!(written(&it("/e?q=fish")), it("/e?q=fish"));
        // In a tab of its own, and led on from there.
        let mut new = Led::default();
        new.sent(&it("/a?p=tiger%2047&x=1"));
        new.arrives(&it("/f?q=other"));
        assert_eq!(written(&it("/f?q=other")), it("/f"));
        // And by a code that opened a door.
        let mut led = page(&it("/a?code=sesame"));
        led.goodbye(&it("/a?code=sesame"), true);
        led.arrives(&it("/g?state=sesame"));
        assert_eq!(written(&it("/g?state=sesame")), it("/g"));
    }

    #[test]
    fn a_new_tab_goes_by_what_was_opened() {
        let it = |rest| at("tab", rest);
        let mut led = Led::default();
        opened(&it("/a?q=1"));
        led.sent(&it("/a?q=1"));
        led.arrives(&it("/b?q=1&more=2"));
        assert_eq!(written(&it("/b?q=1&more=2")), it("/b?q=1&more=2"), "led on at once");
        // Nobody knows where this one began.
        let mut led = Led::default();
        led.arrives("about:blank");
        led.arrives(&it("/c?q=1"));
        assert_eq!(written(&it("/c?q=1")), it("/c"));
    }
}
