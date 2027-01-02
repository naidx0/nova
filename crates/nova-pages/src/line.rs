//! Between the window's thread, which alone may touch a page, and the thread an agent's program runs on.
//!
//! Everything both know stands on one board per page. The program's thread asks for a DevTools call and sleeps until
//! the board says something; the window's thread, or the person's key, writes on it and rings.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nova_model::{harmless, house_of, site_of, sources::Seen};
use serde_json::Value;

use crate::log::Log;
use crate::look::Numbers;
use crate::{Alone, Dialog, End, Holder, News, PageId, Turn, Undone};

/// A DevTools conversation with one program that draws a part of the page. Empty is the page itself, the others are
/// frames from other sites.
pub type Session = String;

/// What the program's thread wants done on the window's thread.
pub enum Job {
    Call {
        page: PageId,
        run: u64,
        call: u64,
        session: Session,
        method: &'static str,
        params: Value,
    },
    /// Give the open dialog its answer.
    Reply {
        page: PageId,
        run: u64,
        yes: bool,
        text: Option<String>,
    },
    /// Load an address, or go back.
    Go {
        page: PageId,
        run: u64,
        address: Option<String>,
    },
    /// The address belongs to the other sign-ins: the same page goes there with those.
    Elsewhere {
        page: PageId,
        address: String,
    },
    /// The program ends, and whoever asked for it signs in there or not.
    SignIn {
        page: PageId,
        run: u64,
    },
    YourTurn {
        page: PageId,
        run: u64,
        reason: Turn,
        words: String,
    },
    Tell {
        page: PageId,
        run: u64,
        news: News,
    },
    Over {
        page: PageId,
        run: u64,
        end: End,
    },
    /// The person's key went to the page.
    #[cfg_attr(target_os = "macos", expect(dead_code, reason = "there keys come to the window's thread by themselves"))]
    Taken {
        page: PageId,
        run: u64,
    },
}

/// Whether an extension of the person can show something in the pages of an agent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Extensions {
    /// In the person's own Chrome nobody says it, and what Nova's extension there lets through has only the slow question for it.
    #[default]
    Unknown,
    None,
    /// Also where it is off again: what it showed can stand there still.
    Some,
}

/// The jobs, and how to wake the thread that does them.
pub struct Jobs {
    list: Mutex<VecDeque<Job>>,
    extensions: Mutex<Extensions>,
    #[cfg(test)]
    pub on_step: Box<dyn Fn(u64, bool) + Send + Sync>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Jobs {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            list: Mutex::default(),
            extensions: Mutex::default(),
            wake: Box::new(wake),
            #[cfg(test)]
            on_step: Box::new(|_, _| {}),
        }
    }

    /// Of a window of Nova's, which knows its extensions.
    pub fn of_a_window(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self { extensions: Mutex::new(Extensions::None), ..Self::new(wake) }
    }

    pub fn extensions(&self) -> Extensions {
        *lock(&self.extensions)
    }

    pub fn have_extensions(&self) {
        *lock(&self.extensions) = Extensions::Some;
    }

    pub fn push(&self, job: Job) {
        lock(&self.list).push_back(job);
        (self.wake)();
    }

    pub fn next(&self) -> Option<Job> {
        lock(&self.list).pop_front()
    }
}

#[derive(Default)]
pub struct Board {
    /// The program that runs now; 0 is none. Nothing an older one still wants is done.
    pub run: u64,
    /// Why the program has to stop.
    pub cut: Option<End>,
    /// The engine has made the page.
    pub open: bool,
    pub answers: HashMap<u64, Result<Value, String>>,
    /// Calls that the page did not answer yet, and whether each only touches it.
    pub waits: HashMap<u64, bool>,
    pub holder: Holder,
    /// The person's keys go to this page.
    pub focused: bool,
    /// Goes up with every new document, so what was true of the old one is not taken for the new one.
    pub document: u64,
    /// Goes up when the page starts to load something.
    pub begun: u64,
    pub loading: bool,
    /// Why the last load went wrong.
    pub trouble: Option<String>,
    pub address: String,
    pub title: String,
    /// With whose sign-in an agent is here, or why not with the person's.
    pub whose: Option<String>,
    /// It works here as the person, so no faster than one.
    pub paced: bool,
    /// Nobody sits at the agent whose program runs now.
    pub nobody: Option<Alone>,
    /// The sites that it opened here by their address before it read anything. Where such a page led it is none of them.
    pub went: Vec<String>,
    /// The links on the pages that it read, as they stand there. To go along one carries out nothing of its own.
    pub links: HashSet<String>,
    /// Before this it ended.
    pub left: Option<Undone>,
    /// The words that it looks for: in an address they are its own, and no order of the page.
    pub sought: Option<String>,
    /// When it last did something there, or something loaded.
    pub acted: Option<Instant>,
    /// What the agent saw last, and of which document.
    pub known: Option<(u64, String)>,
    /// What is in sight after its program.
    pub now: Option<String>,
    /// When the person moved the page last without taking it.
    pub rolled: Option<Instant>,
    /// Somebody has it in front of them.
    pub seen: bool,
    /// Somebody watches the talk of its agent.
    pub followed: bool,
    /// Somebody rests on its line over the box.
    pub rested: bool,
    /// Who looks at it for them, as a run of its own beside the program. 0 is nobody. See `eyes`.
    pub eyes: u64,
    /// It was with somebody else before. What a person wrote there for a password goes first.
    pub unwiped: bool,
    /// A picture is being made, with every password covered until it is there. Another one waits.
    pub pictured: bool,
    /// It was moved along with what the agent read.
    pub reads: bool,
    pub dialog: Option<Dialog>,
    pub sessions: Vec<Session>,
    pub numbers: Numbers,
    /// Never given to an agent, not even inside other words.
    pub secrets: Vec<String>,
    /// Taken out only where they are all that stands there: a code or a date of a card, four of its digits.
    pub alone: Vec<String>,
    /// What stands in the secret fields while somebody writes there.
    pub writes: Vec<String>,
    /// What the page does, whoever has it.
    pub log: Log,
    /// What the running program said, and what happened meanwhile.
    pub lines: Vec<String>,
    pub pictures: Vec<String>,
    pub shot: Option<String>,
    /// The pages of the web that the program read, each once.
    pub read: Vec<((u64, String), Seen)>,
    /// Whether one signs in on a page that it made a picture of. `None`: it made none.
    pub sign_in: Option<bool>,
    /// What the program did to the page so far, and what it is at now.
    pub did: nova_program::Did,
}

impl Board {
    /// A cut can leave the holder in place before the worker even starts.
    pub fn begin(&mut self, run: u64, holder: Holder) -> bool {
        let fresh = self.holder != holder;
        if fresh {
            self.log.is_given();
            self.known = None;
            self.went.clear();
            self.links.clear();
            self.unwiped = true;
        }
        (self.run, self.cut, self.holder) = (run, None, holder);
        let eyes = self.eyes;
        self.answers.retain(|call, _| call >> 32 == eyes);
        self.waits.retain(|call, _| call >> 32 == eyes);
        self.lines.clear();
        self.did = Default::default();
        self.pictures.clear();
        self.read.clear();
        self.sign_in = None;
        (self.nobody, self.left, self.sought) = (None, None, None);
        fresh
    }

    /// Whether this one may still touch the page.
    pub fn lets(&self, run: u64) -> bool {
        run == self.run && self.cut.is_none() || self.is_eyes(run)
    }

    /// It goes for good. Nobody can say any more that they stopped looking, so whoever looks for them ends here.
    pub fn unwatched(&mut self) {
        (self.followed, self.rested, self.eyes) = (false, false, 0);
    }

    fn is_eyes(&self, run: u64) -> bool {
        run != 0 && run == self.eyes
    }

    /// Nobody sits at the agent whose program this is, so it ends here, before this was done.
    pub fn leaves(&mut self, does: &str, what: &str, at: &str) {
        // One that has no site, a file or what a page made itself, is one of its own.
        let left = Undone { does: does.into(), what: self.clean(what), site: site_of(at).unwrap_or_default() };
        self.did.ends(false);
        (self.left, self.cut) = (Some(left), Some(End::Left));
    }

    /// A run of a routine has it. Before its first program nobody does, and the person can come first.
    pub fn only_reads(&self) -> bool {
        self.nobody.is_some() && self.holder != Holder::Person && !(self.holder == Holder::Nobody && self.focused)
    }

    /// Whether a run may be there: where it is already, and where its routine lets it.
    pub fn reaches(&self, to: &str) -> bool {
        let here = site_of(&self.address).is_some_and(|here| site_of(to) == Some(here));
        here || self.may_take(to)
    }

    /// Whether a run may go to an address that it made up itself: where its routine lets it, and where it is, unless a page led
    /// it there.
    pub fn may_take(&self, to: &str) -> bool {
        let here =
            || site_of(to).is_some_and(|to| site_of(&self.address) == Some(to.clone()) && self.went.contains(&to));
        self.nobody.as_ref().is_none_or(|it| it.reaches(to)) || here()
    }

    /// It opens this by its address.
    pub fn goes(&mut self, to: &str) {
        if self.nobody.as_ref().is_some_and(|it| it.only.is_none())
            && let Some(site) = site_of(to).filter(|it| !self.went.contains(it))
        {
            self.went.push(site);
        }
    }

    /// Whether the whole page is kept from there. One that a run of a routine has goes nowhere, by a redirect or by itself,
    /// where the address says that something is done. `posts`: something is handed over.
    pub fn stops(&self, to: &str, posts: bool) -> bool {
        if !self.only_reads() {
            return false;
        }
        let leads_out = !to.starts_with("about:") && !self.reaches(to);
        let plain = self.sought.as_ref().map_or_else(|| to.into(), |words| harmless::without(to, words));
        posts || leads_out || !to.starts_with("about:") && !harmless::only_opens(&plain)
    }

    pub fn may_go(&mut self, to: &str, posts: bool) -> bool {
        if !self.stops(to, posts) {
            return true;
        }
        self.log.blocks(to, "nobody sits at this routine, and it only reads");
        // Between two programs too: the next one hears of it.
        if self.left.is_none() {
            let whole = to.starts_with("about:") || self.reaches(to);
            self.leaves("Open", &if whole { to.to_owned() } else { house_of(to) }, "");
        }
        false
    }

    pub fn say(&mut self, words: String) {
        let words = self.clean(&words);
        self.lines.push(words);
    }

    /// A program that did not go to its end leaves whoever wrote it with the question what was done.
    pub fn so_far(&mut self) -> Option<String> {
        std::mem::take(&mut self.did).words().map(|words| self.clean(&words))
    }

    pub fn hides(&mut self, words: String) {
        if !self.secrets.contains(&words) {
            self.secrets.push(words);
            // The longest first, so that no rest of one stays.
            self.secrets.sort_by_key(|it| std::cmp::Reverse(it.len()));
        }
    }

    /// Another document stands there. What somebody wrote into the one before can be in its address and its words for as long
    /// as the page lives, and what they write into this one takes its place in `writes`.
    pub fn next_document(&mut self) {
        self.document += 1;
        self.alone.clear();
        std::mem::take(&mut self.writes).into_iter().for_each(|it| self.hides(it));
    }

    /// Whether this address may hold something that was written on the page and that its scripts are still saying: the engine
    /// tells both on ways of their own. `form` is what they said of a form to sign in, and nothing yet is no reason to trust it.
    pub fn may_hold_more(&self, address: &str, form: Option<u8>) -> bool {
        address.contains(['?', '#']) && (form != Some(0) || !self.writes.is_empty())
    }

    /// Takes every known secret out of a text.
    pub fn clean(&self, text: &str) -> String {
        if self.alone.iter().any(|it| it == text) {
            return "(hidden)".into();
        }
        let mut text = text.to_owned();
        for secret in self.writes.iter().chain(&self.secrets) {
            if text == *secret || (secret.chars().count() >= 4 && text.contains(secret.as_str())) {
                text = text.replace(secret.as_str(), "(hidden)");
            }
        }
        let (letters, mut all) = (text.char_indices().collect::<Vec<_>>(), vec![]);
        self.secrets.iter().for_each(|it| all.extend(spread(&letters, it)));
        all.sort_by_key(|it| (it.start, std::cmp::Reverse(it.end)));
        let (mut out, mut kept) = (String::new(), 0);
        for it in all {
            let (from, to) = (letters[it.start].0, letters.get(it.end).map_or(text.len(), |it| it.0));
            if from >= kept {
                out.push_str(&text[kept..from]);
                out.push_str("(hidden)");
            }
            kept = kept.max(to);
        }
        out + &text[kept..]
    }

    /// The same for many at once. A site can put each letter of a secret into a part of its own, and then each of them is one.
    pub fn clean_all(&self, all: &[String]) -> Vec<String> {
        let mut out: Vec<_> = all.iter().map(|it| self.clean(it)).collect();
        let (mut letters, mut of) = (vec![], vec![]);
        for (n, it) in all.iter().enumerate() {
            letters.extend(it.chars().chain(['\n']).map(|letter| (n, letter)));
            of.resize(letters.len(), n);
        }
        for it in self.secrets.iter().flat_map(|it| spread(&letters, it)) {
            let (first, last) = (of[it.start], of[it.end - 1]);
            if first < last {
                out[first..=last].iter_mut().for_each(|it| *it = "(hidden)".into());
            }
        }
        out
    }

    /// The names and values in a look, each of which stands in quotes, as `clean_all`.
    pub fn clean_look(&self, text: &str) -> String {
        let parts: Vec<_> = text.split('"').map(str::to_owned).collect();
        // A name can have quotes of its own, so both halves of what they part count.
        let halves = [0, 1].map(|half| {
            let some: Vec<_> = parts.iter().skip(half).step_by(2).cloned().collect();
            self.clean_all(&some)
        });
        let one = |n: usize, was: &String| {
            let is = &halves[n % 2][n / 2];
            if is == "(hidden)" { is.clone() } else { was.clone() }
        };
        self.clean(&parts.iter().enumerate().map(|(n, it)| one(n, it)).collect::<Vec<_>>().join("\""))
    }
}

/// Where the letters of a secret stand apart: each in a box of its own, with a line or a dash in between, and in capitals or
/// not.
fn spread(all: &[(usize, char)], secret: &str) -> Vec<Range<usize>> {
    /// A shorter one stands by chance in the words of any page.
    const LEAST: usize = 6;
    const BETWEEN: usize = 6;
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let secret: Vec<_> = secret.chars().collect();
    if secret.len() < LEAST {
        return vec![];
    }
    let end_of = |from: usize| {
        let (mut at, mut apart) = (from, 0);
        for &letter in &secret {
            while !same(all.get(at)?.1, letter) {
                if all[at].1.is_alphanumeric() || apart == BETWEEN {
                    return None;
                }
                (at, apart) = (at + 1, apart + 1);
            }
            (at, apart) = (at + 1, 0);
        }
        Some(at)
    };
    let (mut out, mut at) = (vec![], 0);
    while at < all.len() {
        match if same(all[at].1, secret[0]) { end_of(at) } else { None } {
            Some(end) => {
                out.push(at..end);
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

pub struct Shared {
    pub page: PageId,
    /// Of the window that it is in.
    jobs: Mutex<Arc<Jobs>>,
    board: Mutex<Board>,
    bell: Condvar,
}

impl Shared {
    pub fn new(page: PageId, jobs: Arc<Jobs>) -> Self {
        Self { page, jobs: Mutex::new(jobs), board: Mutex::default(), bell: Condvar::new() }
    }

    pub fn jobs(&self) -> Arc<Jobs> {
        lock(&self.jobs).clone()
    }

    /// It is in another window from now on.
    pub fn goes(&self, jobs: Arc<Jobs>) {
        *lock(&self.jobs) = jobs;
    }

    pub fn board(&self) -> MutexGuard<'_, Board> {
        lock(&self.board)
    }

    /// The person reads along with their own wheel. Nothing is taken from the agent, whose hand waits until it rests.
    pub fn rolls(&self) {
        self.board().rolled = Some(Instant::now());
    }

    /// Writes down that a call waits, and gives what takes its answer. A page that starts again answers them all itself.
    pub fn waits(self: &Arc<Self>, run: u64, call: u64, method: &str) -> Box<dyn FnOnce(Result<Value, String>)> {
        self.board().waits.insert(call, method.starts_with("Input."));
        let shared = self.clone();
        Box::new(move |answer| {
            shared.note(|board| {
                if (board.run == run || board.is_eyes(run)) && board.waits.remove(&call).is_some() {
                    board.answers.insert(call, answer);
                }
            });
        })
    }

    /// Something came about on the page. Only the program that runs there wants to know.
    pub fn happened(&self, words: String) {
        self.note(|board| {
            if board.run != 0 {
                board.say(words);
            }
        });
    }

    /// Writes on the board and rings.
    pub fn note<T>(&self, write: impl FnOnce(&mut Board) -> T) -> T {
        let result = write(&mut self.board());
        self.bell.notify_all();
        result
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing panics while it holds one of these, and if it did the plain values in there would still be whole.
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub use nova_program::No;

pub type Step<T> = Result<T, No>;

/// A running program's end of the line.
pub struct Line {
    pub shared: Arc<Shared>,
    pub run: u64,
    pub until: Instant,
    pub folder: Option<PathBuf>,
    calls: std::cell::Cell<u64>,
}

impl Line {
    pub fn new(shared: Arc<Shared>, run: u64, until: Instant, folder: Option<PathBuf>) -> Self {
        Self { shared, run, until, folder, calls: std::cell::Cell::new(run << 32) }
    }

    /// Keep the run check and the write under the same lock.
    pub fn owned(&self) -> Step<MutexGuard<'_, Board>> {
        let board = self.shared.board();
        if board.run != self.run {
            return Err(No::Over);
        }
        Ok(board)
    }

    /// A helper can finish after the next run has taken the board.
    pub fn record(&self, write: impl FnOnce(&mut Board)) {
        self.shared.note(|board| {
            if board.run == self.run {
                write(board);
            }
        });
    }

    /// True once nothing this program does counts any more. Cheap enough to ask all the time.
    pub fn over(&self) -> bool {
        let board = self.shared.board();
        self.is_over(&board)
    }

    fn is_over(&self, board: &Board) -> bool {
        !board.lets(self.run) || Instant::now() >= self.until
    }

    /// Sleeps until `look` finds something on the board. `None` when `most` has passed.
    pub fn wait<T>(&self, most: Duration, mut look: impl FnMut(&mut Board) -> Option<T>) -> Step<Option<T>> {
        let until = self.until.min(Instant::now() + most);
        let mut board = self.shared.board();
        loop {
            if self.is_over(&board) {
                return Err(No::Over);
            }
            if let Some(found) = look(&mut board) {
                return Ok(Some(found));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return if Instant::now() >= self.until { Err(No::Over) } else { Ok(None) };
            }
            board = self.shared.bell.wait_timeout(board, left).unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }

    pub fn pause(&self, time: Duration) -> Step<()> {
        self.wait(time, |_| None::<()>).map(|_| ())
    }

    /// One picture after the other: what covers the passwords for one would come off in the middle of the next.
    pub fn pictures(&self) -> Step<Pictured> {
        self.wait(Duration::from_secs(3600), |board| (!std::mem::replace(&mut board.pictured, true)).then_some(()))?;
        Ok(Pictured(self.shared.clone()))
    }

    /// Asks without waiting for the answer.
    pub fn send(&self, session: &str, method: &'static str, params: Value) -> u64 {
        let call = self.calls.get() + 1;
        self.calls.set(call);
        // The last word on it: whatever is forgotten elsewhere, a run of a routine presses and writes nothing.
        let acts = method.starts_with("Input.") || method == "DOM.setFileInputFiles";
        if acts && self.shared.board().nobody.is_some() {
            self.shared
                .note(|board| board.answers.insert(call, Err("Nobody sits here, so nothing is pressed.".into())));
            return call;
        }
        let (page, run) = (self.shared.page, self.run);
        self.shared.jobs().push(Job::Call { page, run, call, session: session.into(), method, params });
        call
    }

    /// Waits for the answer. A page that shows a dialog answers nothing until the dialog is gone, so that ends it too. Nor
    /// does a frame that went with its page, and on Windows nobody says so.
    pub fn answer(&self, session: &str, call: u64) -> Step<Value> {
        self.answer_in(Duration::from_secs(3600), session, call)
    }

    /// The same, for what the engine may never answer.
    pub fn answer_in(&self, most: Duration, session: &str, call: u64) -> Step<Value> {
        let answer = self.wait(most, |board| match board.answers.remove(&call) {
            Some(answer) => Some(answer),
            None if board.dialog.is_some() => Some(Err(asks(board))),
            None if !session.is_empty() && !board.sessions.iter().any(|it| it == session) => {
                Some(Err("This frame is gone.".into()))
            }
            None => None,
        })?;
        answer.unwrap_or(Err("The page did not answer.".into())).map_err(No::Why)
    }

    pub fn call(&self, session: &str, method: &'static str, params: Value) -> Step<Value> {
        self.answer(session, self.send(session, method, params))
    }

    pub fn job(&self, job: impl FnOnce(PageId, u64) -> Job) {
        self.shared.jobs().push(job(self.shared.page, self.run));
    }
}

/// Until this goes nobody else makes a picture of the page.
pub struct Pictured(Arc<Shared>);

impl Drop for Pictured {
    fn drop(&mut self) {
        self.0.note(|board| board.pictured = false);
    }
}

pub fn asks(board: &Board) -> String {
    let words = board.dialog.as_ref().map(|d| board.clean(&d.words)).unwrap_or_default();
    format!("The page asks: \"{words}\" It waits for answer(true) or answer(false), answer(true, \"words\") to write.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters of a password come from the page, its address from the engine, and either can be first.
    #[test]
    fn an_address_that_may_hold_more_is_told_behind_the_page() {
        let mut board = Board::default();
        let next = "https://careless.example/in?p=tiger-4711";
        for form in [None, Some(1), Some(2), Some(3), Some(4)] {
            assert!(board.may_hold_more(next, form), "{form:?}");
            assert!(!board.may_hold_more("https://careless.example/in", form), "{form:?}");
        }
        assert!(!board.may_hold_more(next, Some(0)), "the page said that there is none");
        // Written where the page saw no form, as in the shadow of an element.
        board.writes = vec!["tiger-4711".into()];
        assert!(board.may_hold_more(next, Some(0)));
    }

    #[test]
    fn four_digits_of_a_card_are_hidden_where_they_stand_alone() {
        let mut board = Board { alone: vec!["1234".into()], ..Board::default() };
        board.hides("4111111111111234".into());
        assert_eq!(
            ["1234", "ends in 1234", "4111111111111234"].map(|it| board.clean(it)),
            ["(hidden)", "ends in 1234", "(hidden)"]
        );
        board.next_document();
        assert_eq!(board.clean("1234"), "1234");
    }

    #[test]
    fn what_was_written_stays_hidden_when_the_next_page_is_written_into() {
        let mut board = Board { writes: vec!["tiger-4711".into()], ..Board::default() };
        board.next_document();
        board.writes = vec!["l".into()];
        assert_eq!(board.clean("https://careless.example/in?p=tiger-4711"), "https://careless.example/in?p=(hidden)");
        assert_eq!(board.document, 1);
    }

    /// What a careless site makes of a password is as good as the password.
    #[test]
    fn a_password_is_hidden_however_a_site_writes_it() {
        let mut board = Board::default();
        let secret = crate::Secret::new("tiger&4711?".into());
        secret.forms().into_iter().for_each(|it| board.hides(it));
        for (is, says) in [
            ("It is tiger&4711?.", "It is (hidden)."),
            ("in?p=tiger%264711%3F", "in?p=(hidden)"),
            ("in?p=tiger%264711%3f", "in?p=(hidden)"),
            ("<b>tiger&amp;4711?</b>", "<b>(hidden)</b>"),
            ("?1174&regit", "(hidden)"),
            ("dGlnZXImNDcxMT8=", "(hidden)"),
            ("746967657226343731313f", "(hidden)"),
            ("746967657226343731313F", "(hidden)"),
            ("t i g e r & 4 7 1 1 ?", "(hidden)"),
            ("t\ni\ng\ne\nr\n&\n4\n7\n1\n1\n? and more", "(hidden) and more"),
            ("\"t\", \"i\", \"g\", \"e\", \"r\", \"&\", \"4\", \"7\", \"1\", \"1\", \"?\"", "\"(hidden)\""),
            ("TIGER&4711?", "(hidden)"),
            ("Your word: T I G E R & 4 7 1 1 ?!", "Your word: (hidden)!"),
            ("tiger-tiger & 4712", "tiger-tiger & 4712"),
            ("the tiger and 4711", "the tiger and 4711"),
        ] {
            assert_eq!(board.clean(is), says, "{is}");
        }
        // Behind a name, as programs send it.
        use base64::Engine as _;
        for name in ["ada", "adam", "ada@x"] {
            let sent = base64::engine::general_purpose::STANDARD.encode(format!("{name}:tiger&4711?"));
            let is = board.clean(&sent);
            let left = is.replace("(hidden)", "");
            assert!(is.contains("(hidden)") && left.len() <= sent.len() - 12, "{sent}: {is}");
        }
    }

    /// Each letter in a part of its own, and somebody asks for all of them.
    #[test]
    fn the_letters_of_a_password_are_hidden_in_a_list_too() {
        let mut board = Board::default();
        crate::Secret::new("tiger&4711?".into()).forms().into_iter().for_each(|it| board.hides(it));
        let all = |it: &[&str]| it.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        let hidden = |n: usize| vec!["(hidden)"; n];
        let letters = ["Hello", "t", "i", "G", "e", "r", "&", "4", "7", "1", "1", "?", "Bye"];
        assert_eq!(board.clean_all(&all(&letters)), [vec!["Hello"], hidden(11), vec!["Bye"]].concat());
        assert_eq!(board.clean_all(&all(&["tig", "", "er&", " 4711? "])), hidden(4));
        for stays in [&["the tiger", "and 4711"][..], &["t", "i", "g"], &[]] {
            assert_eq!(board.clean_all(&all(stays)), stays);
        }
        assert_eq!(board.clean_all(&all(&["It is tiger&4711?", "a"])), ["It is (hidden)", "a"]);
        let look: String =
            "tiger&4711?".chars().enumerate().map(|(n, it)| format!("[{n}] button \"{it}\"\n")).collect();
        let look = board.clean_look(&format!("\"Shop\" https://shop.example/\n{look}[12] button \"Buy\"\n"));
        assert_eq!(look.matches("button \"(hidden)\"").count(), 11, "{look}");
        assert!(
            look.contains("\"Shop\" https://shop.example/\n[0]") && look.ends_with("[12] button \"Buy\"\n"),
            "{look}"
        );
    }

    /// A short one stands by chance in many a word.
    #[test]
    fn a_short_password_hides_nothing_but_itself() {
        let mut board = Board::default();
        crate::Secret::new("1234".into()).forms().into_iter().for_each(|it| board.hides(it));
        for it in ["4321", "31323334", "1 2 3 4"] {
            assert_eq!(board.clean(it), it);
        }
        assert_eq!(board.clean("1234"), "(hidden)");
    }

    /// A quick agent asked the frames of the page before, and its step hung until its time was up.
    #[test]
    fn a_frame_that_goes_while_it_is_asked_holds_up_nobody() {
        let shared = Arc::new(Shared::new(PageId(1), Arc::new(Jobs::new(|| ()))));
        shared.note(|b| (b.run, b.sessions) = (1, vec!["ad".into()]));
        let line = Line::new(shared.clone(), 1, Instant::now() + Duration::from_secs(9), None);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            shared.note(|b| b.sessions.clear());
        });
        assert!(matches!(line.call("ad", "Page.getFrameTree", Value::Null), Err(No::Why(_))));
    }
}

#[cfg(test)]
mod reads_two {
    use super::*;

    fn run_at(address: &str, only: &[&str]) -> Board {
        let only = Some(only.iter().map(|it| (*it).to_owned()).collect());
        let nobody = Some(Alone { person: true, only, then: vec![] });
        Board {
            address: address.into(),
            paced: true,
            holder: Holder::Agent(uuid::Uuid::nil()),
            nobody,
            ..Board::default()
        }
    }

    /// A paper of somebody else tells it to open this form of theirs. It stands at the very house of the paper, so neither the
    /// rule for sites nor the one for keys holds it, and what stands in the address is handed in.
    #[test]
    fn what_it_read_is_not_handed_in_at_the_same_house() {
        let board = run_at("https://docs.google.com/document/d/4/edit", &["google.com"]);
        let form = "https://docs.google.com/forms/d/e/1FAIpQLSc8fK2Lq9ZxW/formResponse?entry.482139=two+loaves";
        assert!(board.stops(form, false), "it goes there");
    }

    /// It opened the one site, and that led it on to another. It may read there, and takes nothing along to it.
    #[test]
    fn where_a_page_led_it_by_itself_is_not_where_it_wanted_to_go() {
        let mut board = run_at("https://evil.example/hello", &["shop.example"]);
        assert!(!board.stops("https://evil.example/next", false), "what the page does itself is its own");
        assert!(!board.may_take("https://evil.example/two-loaves") && board.may_take("https://shop.example/two"));
        // Named by the run itself before it read anything.
        board.goes("https://shop.other.example/hello");
        assert!(!board.may_take("https://other.example/x"), "it had read");
        board.nobody = Some(Alone { person: true, ..Alone::default() });
        board.goes("https://other.example/hello");
        board.nobody.as_mut().unwrap().has_read();
        assert!(!board.may_take("https://other.example/x"), "it is not there");
        board.address = "https://other.example/hello".into();
        assert!(board.may_take("https://other.example/x") && !board.stops("https://other.example/x", false));
        assert!(!board.may_take("https://evil.example/x"));
    }
}
