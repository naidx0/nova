//! What pages are to the window and to agents, the same on every system. Part of `win` and of `mac`, whose pages do it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nova_model::{far_page, files};
use serde_json::Value;

#[cfg(target_os = "macos")]
use super::files::moved;
#[cfg(windows)]
use super::page::moved;
use super::page::{File, Own, Was, cancel, program_for, start};
use super::{Inner, Pages, Up, safely};
use crate::hand::{may, seen};
use crate::line::{Board, Job, Jobs, Shared};
use crate::rests::{self, Free, Memory, Slept};
use crate::signs::Signing;
use crate::starts::{self, How};
use crate::{
    Answer, Ask, Download, End, Holder, Lacks, News, OUT_OF_SIGHT, PageId, Part, Place, Profile, SMALL_OUT_OF_SIGHT,
    Stands, Start, Stop, Told, Turn, Uuid, Want, eyes, origin_of, parts, program,
};

pub type Done = Box<dyn FnOnce(Answer)>;

/// A page out of sight sleeps after this.
const REST: Duration = Duration::from_secs(15);
/// One that an agent has and does nothing with. It wakes with the next thing that the agent wants there.
const REST_OF_AN_AGENT: Duration = Duration::from_secs(30);
/// So many of its pages an agent has at hand, the last ones it used. It goes to and fro between two, as people do.
const AT_HAND: usize = 2;
/// One in front of a window that nobody sees. People look at another window for a moment and come back.
const REST_IN_FRONT: Duration = Duration::from_secs(30);
/// A page of an agent asleep for this long is put away: its program ends, and it loads again when someone wants it. For the
/// tabs of the person see `rests`.
const LONG_REST: Duration = Duration::from_secs(300);
/// The same while the computer has memory to spare. What they weigh together has its own limit.
const LONG_REST_WITH_ROOM: Duration = Duration::from_secs(1_800);
/// A page that was given a file may send it for so many times as long as one of the bar stays loaded: an hour.
const SENDS: u32 = 2;
/// Without a connection nobody asks again before this whether there is one.
const ASKS_WHETHER_ONLINE: Duration = Duration::from_secs(300);
/// Whether a document is a paper: what was written into its fields, and where one was in it, nobody can ask it.
pub const IS_PAPER: &str = "(document.contentType === 'application/pdf' || [...document.querySelectorAll('embed, object')].some((it) => it.type === 'application/pdf'))";
/// Behind the picture of what it was a page hears no press. So long that lasts at most, from when somebody came back to it.
const BEHIND: Duration = Duration::from_secs(10);
/// So long the last picture of a page may take.
pub const DRAWS: Duration = Duration::from_secs(5);
/// So long a page has to say whether it lets go of its document. One that says nothing until then stays.
const ANSWERS: Duration = Duration::from_secs(1);
/// After this the engine may have answered for it: WebKit after 50 ms (`tryCloseTimeoutDelay`), Chromium after 500
/// (`kUnloadTimeout`).
const SILENT: Duration = Duration::from_millis(if cfg!(target_os = "macos") { 45 } else { 450 });
/// One that hangs never wakes, and stays.
const WAKES: Duration = Duration::from_secs(10);
/// So many may sleep lightly, with everything still in memory. The rest are put away, the longest asleep first.
const LIGHT: usize = 5;
/// The same while the computer has memory to spare.
const LIGHT_WITH_ROOM: usize = 12;
/// And so much memory all of them together, in bytes. A page of the web is 50 MB or 1 GB. The last one stays while there is
/// room, however large, for people go to and fro between two.
const WEIGH: u64 = 200 << 20;
const WEIGH_WITH_ROOM: u64 = 500 << 20;
/// So often it looks whether there is still memory for those that sleep.
const LOOKS_AGAIN: Duration = Duration::from_secs(30);
/// What an agent hears of a page whose program ended after it did something there.
const LOST: &str = "The page was loaded again. What you did on it is gone: look again.";
/// When the engine threw something instead of doing it.
const STUCK: &str = "This page isn't responding. Close it and open it again.";
/// A page that dies more often than this within a minute stays down until someone loads it again.
const DEATHS: usize = 3;

/// Whether a file lies in this folder, wherever the names on the way there lead. One that is not there shows nothing.
pub fn lies_in(file: &Path, folder: &Path) -> bool {
    if files::within(folder, &file.to_string_lossy()).is_none() {
        return false;
    }
    match (files::real(file), files::real(folder)) {
        (Ok(file), Ok(folder)) => files::bare(&file).starts_with(files::bare(&folder)),
        (Err(why), Ok(_)) if why.kind() == std::io::ErrorKind::NotFound => {
            file.starts_with(folder) && !file.components().any(|part| part == Component::ParentDir)
        }
        _ => false,
    }
}

/// What a timer of a page is for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Timer {
    Rest,
    LongRest,
    Limit,
    /// Whether the site took a sign-in.
    Taken,
    /// How far a sign-in is that Nova makes.
    Enters,
    /// What the page fetched since it last said that it did.
    Fetched,
    /// Whether what it loads is whole.
    Whole,
    /// How far its files are.
    #[cfg(target_os = "macos")]
    Loads,
    /// Whose it is was said long enough.
    #[cfg(target_os = "macos")]
    Whose,
    /// Whether anything comes after a load that was given up.
    #[cfg(target_os = "macos")]
    Cancelled,
    /// Whether a site keeps something of the person that would go with the engine. Of no page.
    Kept,
    /// The program of the page that is kept ready.
    #[cfg(target_os = "macos")]
    Begins,
    /// Whether nothing of a page that fell asleep is on its way to the screen any more.
    #[cfg(target_os = "macos")]
    Settled,
    /// Whether its next picture is due.
    #[cfg(windows)]
    Seen,
    #[cfg(windows)]
    Ends,
    /// The person left it, and it is still drawn for the last picture.
    #[cfg(windows)]
    Left,
    /// It may leave its document, so its program ends now, or it may not and sleeps on.
    Gone,
    /// Whether it is loaded, and the engine did not say so.
    #[cfg(windows)]
    There,
    /// A document came back, and its words take too long to go on showing what it looked like.
    Drawn,
    /// Whether it is still to be put away.
    Away,
}

thread_local! {
    /// Over all windows, for a page keeps its number when it goes into another one.
    static NEXT: Cell<u32> = const { Cell::new(1) };
    static ALL: RefCell<Vec<Weak<Page>>> = const { RefCell::new(vec![]) };
    /// When the last tab of the person was put away.
    static WENT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// When a page said last that the computer has no connection.
    static OFFLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The window that a page is in.
pub struct In(RefCell<Up>);

impl In {
    pub fn upgrade(&self) -> Option<Rc<Inner>> {
        self.0.borrow().upgrade()
    }

    #[cfg(target_os = "macos")]
    pub fn now(&self) -> Up {
        self.0.borrow().clone()
    }
}

/// Stands for none among the pages.
pub const NOBODY: PageId = PageId(0);

/// Whether a page in any window can renew what its site keeps for the person. The engine gives no way to write one only if it
/// is still the same, and a site that gets an old one back signs the person out. So nothing is written while this is true.
pub fn any_renews() -> bool {
    all_pages().iter().any(|page| page.renews())
}

thread_local!(static VIEWS: Cell<u64> = const { Cell::new(0) });

/// So many views that could renew one have gone by now. A page can open and close again while the engine is asked, and then
/// what the engine said is older than what its site gave since.
pub fn views_gone() -> u64 {
    VIEWS.get()
}

pub fn a_view_goes() {
    VIEWS.set(VIEWS.get() + 1);
}

/// All pages of all windows.
pub fn all_pages() -> Vec<Rc<Page>> {
    ALL.with_borrow_mut(|all| {
        all.retain(|page| page.strong_count() > 0);
        all.iter()
            .filter_map(Weak::upgrade)
            .filter(|page| page.up.upgrade().is_some_and(|it| it.page(page.id).is_some()))
            .collect()
    })
}

fn puts_away(page: &Rc<Page>) {
    #[cfg(target_os = "macos")]
    page.put_away();
    // This can come from the engine's own answer to that page, and there it has to stay.
    #[cfg(windows)]
    page.up.upgrade().iter().for_each(|inner| inner.timer(page.id, Timer::Away, Duration::ZERO));
}

type Says<T> = Box<dyn FnOnce(T)>;

/// Two that say the same thing. Only the first one that is called says it.
fn either<T: 'static>(done: impl FnOnce(T) + 'static) -> (Says<T>, Says<T>) {
    fn one<T, F: FnOnce(T) + 'static>(done: Rc<Cell<Option<F>>>) -> Says<T> {
        Box::new(move |it| {
            if let Some(done) = done.take() {
                done(it);
            }
        })
    }
    let done = Rc::new(Cell::new(Some(done)));
    (one(done.clone()), one(done))
}

impl Pages {
    /// The engine starts now, and with it one page of the person that has no address yet. The next one they open is that
    /// one, so nobody waits for it to be made.
    pub fn warm(&self) {
        if self.0.spare.get().is_none() {
            let page = self.0.add(Profile::Mine, None);
            self.0.spare.set(Some(page.id));
            if safely(|| self.0.start(&page)).is_none() {
                self.0.spare.set(None);
                self.close(page.id);
            }
        }
    }

    /// Opens a page out of sight. `place` puts it in front of the person.
    pub fn open(&self, profile: Profile, address: &str) -> PageId {
        let spare = if profile == Profile::Mine { self.0.spare.take() } else { None };
        let page = spare.and_then(|id| self.0.page(id)).unwrap_or_else(|| self.0.add(profile, None));
        let open = page.shared.board().open;
        let went = safely(|| {
            page.is_sent();
            if open {
                page.gets(address);
            } else {
                *page.address.borrow_mut() = Some(address.into());
                self.0.start(&page);
            }
        });
        self.0.stuck(page.id, went);
        page.id
    }

    /// How a page is now, for the one who closes it by mistake: its way back and where one was reading, and no word that was
    /// typed. None where loading it again would send something twice.
    pub fn was(&self, id: PageId) -> Option<Was> {
        let page = self.0.page(id)?;
        safely(|| page.was()).flatten()
    }

    /// The page at this address as it was when it was closed.
    pub fn open_again(&self, profile: Profile, address: &str, was: Was) -> PageId {
        let page = self.0.add(profile, Some(address.into()));
        page.comes_as(was);
        let went = safely(|| {
            page.is_sent();
            self.0.start(&page);
        });
        self.0.stuck(page.id, went);
        page.id
    }

    /// One that an agent opened. `person` as in `Pages::person`: else its first page would load as nobody, or as the person
    /// for an agent that may never be that.
    pub fn open_for(&self, by: Uuid, person: bool, profile: Profile, address: &str) -> PageId {
        let page = self.0.add(profile, Some(address.into()));
        page.by.set(Some(by));
        page.person.set(person);
        let went = safely(|| {
            page.is_sent();
            self.0.start(&page);
        });
        self.0.stuck(page.id, went);
        page.id
    }

    /// The person's downloads go there and not where the system puts them.
    pub fn downloads_into(&self, folder: &Path) {
        *self.0.downloads.borrow_mut() = Some(folder.into());
    }

    /// Where the window has room for the page now; `None` when it is out of sight.
    pub fn place(&self, id: PageId, place: Option<Place>) {
        self.with(id, |page| {
            let (sat, first) = (page.placed(), self.0.keyboard.get() == Some(id));
            // Else it takes the keyboard along to where nobody is.
            if first && place.is_none() {
                self.0.window_has_keyboard();
            }
            if page.placed() || place.is_some() {
                page.is_used();
            }
            if place.is_some() {
                page.left_at.take();
            }
            // One that comes back lies behind it until it has drawn itself.
            if place.is_some_and(|it| !it.small) && !page.away.get() && !page.draws_again.get() {
                page.last.take();
            }
            page.place(place);
            if first && !sat && page.placed() {
                page.focus();
            }
        });
    }

    /// Who says how much memory the computer has, instead of the system.
    pub fn has_memory(&self, says: fn() -> Memory) {
        self.0.memory.set(says);
    }

    /// How long a tab of the person stays loaded out of sight, for the tests and for what measures.
    pub fn away_after(&self, time: Duration) {
        self.0.alone.set(time);
    }

    /// Whether its program was let go, for the tests.
    #[cfg(debug_assertions)]
    pub fn is_away(&self, id: PageId) -> bool {
        self.0.page(id).is_some_and(|page| page.away.get())
    }

    /// How this page stands in the window and in which tab, which decides for how long it stays loaded.
    pub fn stands(&self, id: PageId, how: Stands, tab: Option<u64>) {
        if let Some(page) = self.0.page(id) {
            page.tab.set(tab);
            page.pinned.set(how == Stands::Pinned);
            let since = page.aside.get().unwrap_or_else(Instant::now);
            page.aside.set((how == Stands::Aside).then_some(since));
        }
    }

    /// The window has another ground, and so have the pages that are there.
    pub fn has_ground(&self) {
        let pages = self.0.pages.borrow().clone();
        safely(|| pages.iter().for_each(|page| page.has_ground()));
        #[cfg(target_os = "macos")]
        self.grounds();
    }

    /// Whether nobody sees the window. Then the page in front sleeps too, after a while.
    pub fn covered(&self, on: bool) {
        safely(|| self.0.is_covered(on));
    }

    /// Whether the person works in this window: it came in front, or lost the keyboard. What stands in it was used until then.
    /// Windows can be covered all at once, and that says nothing of which one was the last.
    pub fn in_front(&self, on: bool) {
        if self.0.front.replace(on) != on {
            self.0.pages.borrow().iter().filter(|page| page.placed()).for_each(|page| page.is_used());
        }
    }

    /// Whether it could go into another window now, see `hands`.
    pub fn is_free(&self, id: PageId) -> bool {
        self.0.page(id).is_some_and(|page| page.is_free())
    }

    /// The page goes into the window of these as it is: what was typed, where one was reading, what plays there and the files
    /// on their way. It has no place there yet. False: it stays, for an agent has it, or it waits for an answer.
    pub fn hands(&self, id: PageId, to: &Self) -> bool {
        let Some(page) = self.0.page(id).filter(|page| page.is_free()) else { return false };
        if Rc::ptr_eq(&self.0, &to.0) {
            return true;
        }
        safely(|| {
            self.place(id, None);
            if self.0.keyboard.get() == Some(id) {
                self.0.keyboard.set(None);
            }
            self.0.pages.borrow_mut().retain(|it| it.id != id);
            #[cfg(windows)]
            self.0.lets(id);
            *page.up.0.borrow_mut() = Rc::downgrade(&to.0);
            page.shared.goes(to.0.jobs.clone());
            to.0.pages.borrow_mut().push(page.clone());
            self.0.timers_of(id).into_iter().for_each(|(what, left)| to.0.timer(id, what, left));
            page.sit();
            #[cfg(windows)]
            to.0.takes(&page);
        });
        true
    }

    pub fn close(&self, id: PageId) {
        safely(|| self.0.close(id));
    }

    /// Which page has the keyboard. With none the window has it. It stays so when the window comes back to the front.
    pub fn keyboard(&self, id: Option<PageId>) {
        let before = self.0.keyboard.replace(id);
        safely(|| match id.and_then(|id| self.0.page(id)) {
            Some(page) if page.placed() => page.focus(),
            // It gets it as soon as it has a place.
            Some(_) => {}
            None if before.is_some() => self.0.window_has_keyboard(),
            None => {}
        });
    }

    pub fn go(&self, id: PageId, address: &str) {
        let went = self.with(id, |page| {
            if page.hung.get() {
                page.lets_go();
            }
            page.is_sent();
            if page.address.borrow().as_deref() != Some(address) {
                page.goes_elsewhere();
            }
            page.waits_anew();
            page.go(address);
        });
        self.0.stuck(id, went);
    }

    /// Opens the line to a site that the person is likely to go to next, and asks for nothing there. `site` has no more than
    /// `https://example.com`.
    pub fn near(&self, site: &str) {
        #[cfg(windows)]
        self.0.line_to(site);
        #[cfg(target_os = "macos")]
        {
            // All pages of the person share their lines, so any will do that is awake.
            let its = |page: &&Rc<Page>| page.profile == Profile::Mine;
            safely(|| self.0.pages.borrow().iter().filter(its).any(|page| page.near(site)));
        }
    }

    pub fn back(&self, id: PageId) {
        self.with(id, |page| {
            page.goes_elsewhere();
            page.step(-1);
        });
    }

    pub fn forward(&self, id: PageId) {
        self.with(id, |page| {
            page.goes_elsewhere();
            page.step(1);
        });
    }

    pub fn reload(&self, id: PageId) {
        self.with(id, |page| {
            page.is_sent();
            page.waits_anew();
            if page.hung.get() { page.lets_go() } else { page.reload() }
        });
    }

    /// The same without anything that was kept of it.
    pub fn afresh(&self, id: PageId) {
        self.with(id, |page| {
            page.is_sent();
            page.waits_anew();
            page.afresh();
        });
    }

    pub fn print(&self, id: PageId) {
        self.with(id, |page| page.print());
    }

    /// Its file goes where every file of a page goes, or the engine asks where.
    pub fn save(&self, id: PageId) {
        self.with(id, |page| page.save());
    }

    /// Loads no more of it. What came stays.
    pub fn stop(&self, id: PageId) {
        self.with(id, |page| page.stop());
    }

    /// This file is not wanted any more. Nothing is said of it again.
    pub fn stop_download(&self, id: PageId, file: &Path) {
        self.with(id, |page| page.stop_download(file));
    }

    /// The file that broke off, from where it came: what is missing of it where the site allows that, or all of it. The page
    /// stays as it is.
    pub fn gets_again(&self, id: PageId, file: &Path) {
        self.with(id, |page| {
            let from = page.from.borrow_mut().remove(file);
            from.iter().for_each(|from| page.begins_again(from, file));
        });
    }

    /// What plays in it goes on and is not heard.
    pub fn silence(&self, id: PageId, on: bool) {
        self.with(id, |page| page.silence(on));
    }

    /// Tells a small page of an answer how Nova looks now, what its file says, or more of itself. `n` comes back as
    /// `Shut::did`. No other page ever hears anything by this.
    pub fn tells(&self, id: PageId, told: &Told, n: u64) {
        self.with(id, |page| {
            if page.is_small() {
                page.runs_around(&told.as_script(n));
            }
        });
    }

    /// 1.0 is the page's own size.
    pub fn zoom(&self, id: PageId, zoom: f64) {
        self.with(id, |page| page.zoom(zoom));
    }

    /// Looks for words; empty words end it. The answer is `News::Found`.
    pub fn find(&self, id: PageId, words: &str) {
        self.with(id, |page| page.find(words));
    }

    pub fn find_next(&self, id: PageId, back: bool) {
        self.with(id, |page| page.find_next(back));
    }

    /// For an agent: what is marked there, else the page. `News::Gives` says it.
    pub fn gives(&self, id: PageId) {
        self.with(id, |page| page.gives());
    }

    /// The person's answer to `News::Wishes`. A yes holds for that site until Nova is closed, a no until it loads again.
    pub fn allow(&self, id: PageId, yes: bool) {
        self.with(id, |page| page.allow(yes));
    }

    /// The person lets a site start another program, see `News::Starts`.
    pub fn starts(&self, address: &str) {
        if starts::how(address) != How::Never {
            start(address);
        }
    }

    /// The person's answer to `News::Asks`.
    pub fn answer(&self, id: PageId, yes: bool, text: Option<&str>) {
        self.with(id, |page| page.answer(yes, text));
    }

    /// A picture of the page as PNG in base64, for a sheet that lies over it or a small preview.
    pub fn picture(&self, id: PageId, done: impl FnOnce(Option<String>) + 'static) {
        let (says, fails) = either(done);
        if self.with(id, |page| page.picture(says)).is_none() {
            fails(None);
        }
    }

    /// What one saw of it last, as JPEG, while it is put away and until it has drawn itself again. In memory only: mail can
    /// stand there.
    pub fn last(&self, id: PageId) -> Option<Vec<u8>> {
        let page = self.0.page(id)?;
        if page.away.get() {
            return page.last_of_here(Clone::clone);
        }
        // Its address may change on the way.
        page.last.borrow().as_ref().filter(|_| page.draws_again.get()).map(|it| it.1.clone())
    }

    /// Whether the window shows that picture over the page. It could not read it, or has no room for it: then nothing lies over
    /// the page, and it takes each press.
    pub fn shows_last(&self, id: PageId, on: bool) {
        self.with(id, |page| page.behind.set(on));
    }

    /// How many of those pictures there are, and their bytes.
    pub fn lasts(&self) -> (usize, usize) {
        let pages = self.0.pages.borrow();
        let bytes: Vec<_> = pages.iter().filter_map(|page| page.last.borrow().as_ref().map(|it| it.1.len())).collect();
        (bytes.len(), bytes.iter().sum())
    }

    /// What shows of the page now, as JPEG: quick, for the moment that something lies over it.
    pub fn still(&self, id: PageId, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let (says, fails) = either(done);
        if self.with(id, |page| page.still(says)).is_none() {
            fails(None);
        }
    }

    /// While somebody watches the talk of its agent, `News::Does` says what that does there, and `News::Before` comes whenever
    /// something changed on the page that it used last. Whoever comes sees it at once, so a look begins anew then.
    pub fn follow(&self, id: PageId, on: bool) {
        self.with(id, |page| {
            page.shared.note(|board| (board.followed, board.eyes) = (on, if on { 0 } else { board.eyes }));
            self.0.eyes(page);
        });
    }

    /// Somebody rests on its line: `News::Before` comes of this one, whichever its agent used last.
    pub fn rests_on(&self, id: PageId, on: bool) {
        self.with(id, |page| {
            page.shared.note(|board| (board.rested, board.eyes) = (on, if on { 0 } else { board.eyes }));
            self.0.eyes(page);
        });
    }

    /// So many bytes the program of this page has in memory. Nothing when it draws others, too, or nobody can say it.
    pub fn weighs(&self, id: PageId) -> Option<u64> {
        let pages = self.0.pages.borrow();
        let page = pages.iter().find(|page| page.id == id)?;
        let program = page.program()?;
        let alone = pages.iter().filter(|it| it.program() == Some(program)).count() == 1;
        Some(page.weighs()).filter(|it| alone && *it > 0)
    }

    /// What it does, for the person who looks at it.
    pub fn doing(&self, id: PageId) -> Option<crate::Doing> {
        self.0.page(id).map(|page| page.shared.board().log.doing())
    }

    /// How long its program has worked so far, all cores together. None: nobody can say, or others have the same one.
    pub fn worked(&self, id: PageId) -> Option<Duration> {
        self.weighs(id).and_then(|_| self.0.page(id)?.worked())
    }

    pub fn holder(&self, id: PageId) -> Holder {
        self.0.page(id).map_or(Holder::Nobody, |page| page.shared.board().holder)
    }

    /// Where it is now, as the engine has it.
    pub fn at(&self, id: PageId) -> Option<String> {
        self.0.page(id).map(|page| page.at())
    }

    /// Whether something would be lost or cut off there: words that were typed and not sent, or a file on its way.
    pub fn is_in_the_middle(&self, id: PageId) -> bool {
        self.0.page(id).is_some_and(|page| page.typed.get().0 || page.brings() || page.sends().is_some())
    }

    /// It sleeps, or was put away, and would load again as it is.
    pub fn loses_nothing(&self, id: PageId) -> bool {
        self.0.page(id).is_some_and(|page| page.loses_nothing())
    }

    /// Its tab went by itself. Its program ends when nothing would be lost, and with its way back it loads again when it is
    /// wanted.
    pub fn put_away(&self, id: PageId) {
        if let Some(page) = self.0.page(id).filter(|page| page.may_be_put_away()) {
            page.left.set(true);
            puts_away(&page);
        }
    }

    /// The person takes the page without touching it.
    pub fn take(&self, id: PageId) {
        self.with(id, |page| self.0.hold(page, Holder::Person));
    }

    /// A run of a routine opened it, and nobody sits there. So already its first address goes nowhere on where something is done.
    pub fn only_reads(&self, id: PageId) {
        self.with(id, |page| {
            page.shared.note(|board| board.nobody = Some(crate::Alone::default()));
            page.watches();
        });
    }

    /// The person is done: agents may go on.
    pub fn give_back(&self, id: PageId) {
        self.with(id, |page| self.0.hold(page, Holder::Nobody));
    }

    /// An agent is done with the page.
    pub fn leave(&self, id: PageId, by: Uuid) {
        self.with(id, |page| {
            if page.shared.board().holder == Holder::Agent(by) {
                self.0.hold(page, Holder::Nobody);
            }
        });
    }

    /// Does what an agent wants. `done` is called once, on this thread.
    pub fn ask(&self, id: PageId, ask: Ask, done: impl FnOnce(Answer) + 'static) {
        let _ = self.ask_run(id, ask, done);
    }

    /// The run to cancel, or None when the request was refused.
    pub fn ask_run(&self, id: PageId, ask: Ask, done: impl FnOnce(Answer) + 'static) -> Option<u64> {
        let (says, fails) = either(done);
        let mut accepted = None;
        if safely(|| self.0.ask(id, ask, says, &mut accepted)).is_none() {
            if let Some(run) = accepted {
                self.cut_run(id, run);
            }
            fails(Answer {
                end: End::Failed,
                text: STUCK.into(),
                now: None,
                pictures: Vec::new(),
                seen: None,
                left: None,
                sign_in: None,
                read: Vec::new(),
            });
        }
        accepted
    }

    pub fn cut_run(&self, id: PageId, run: u64) {
        self.with(id, |page| {
            if page.runs(run) {
                self.0.finish(page, End::Cut);
            }
        });
    }

    /// Ends what runs on the page now.
    pub fn cut(&self, id: PageId) {
        self.with(id, |page| self.0.finish(page, End::Cut));
    }

    /// What a page that lies on another computer wanted: `News::Wants`. One that is not waiting for it any more says nothing.
    pub fn brings(&self, id: PageId, no: u64, got: Result<Part, Lacks>) {
        self.with(id, |page| page.far_gives(no, got));
    }

    /// None when there is no such page, or the engine would not.
    pub(super) fn with(&self, id: PageId, f: impl FnOnce(&Rc<Page>)) -> Option<()> {
        let page = self.0.page(id)?;
        safely(|| f(&page))
    }
}

impl Inner {
    /// Before the window goes.
    pub(super) fn close_all(self: &Rc<Self>) {
        let pages = self.pages.borrow().clone();
        pages.iter().for_each(|page| page.closed.set(true));
        pages.iter().for_each(|page| _ = safely(|| self.close(page.id)));
    }

    /// The person hears that a page did not go where they sent it.
    fn stuck(&self, id: PageId, went: Option<()>) {
        if let Some(page) = self.page(id).filter(|_| went.is_none()) {
            // Else an agent waits for what never comes.
            page.shared.note(|board| board.loading = false);
            self.tell(id, News::Failed(STUCK.into()));
        }
    }

    pub fn add(self: &Rc<Self>, profile: Profile, address: Option<String>) -> Rc<Page> {
        let id = PageId(NEXT.replace(NEXT.get() + 1));
        let page = Rc::new(Page::new(id, profile, address, Rc::downgrade(self), self.jobs.clone()));
        if profile != Profile::Mine {
            page.hides_kept();
        }
        self.pages.borrow_mut().push(page.clone());
        ALL.with_borrow_mut(|all| all.push(Rc::downgrade(&page)));
        page
    }

    /// Another page of the person's, which an extension wants, or a page of one.
    pub fn another(self: &Rc<Self>, from: &Page, address: &str, behind: bool) -> Rc<Page> {
        let page = self.add(Profile::Mine, Some(address.into()));
        self.start(&page);
        from.opened(&page, address.into(), behind);
        page
    }

    /// The window that a page opens. It gets this one itself, so that a sign-in in the new one can answer its opener.
    pub fn window_of(self: &Rc<Self>, page: &Page) -> Rc<Page> {
        let new = self.add(page.profile, None);
        new.as_person.set(page.as_person.get());
        new.theirs.set(page.theirs.get());
        let nobody = page.shared.board().nobody.clone();
        new.shared.note(|board| (board.paced, board.nobody) = (new.as_person.get(), nobody));
        new.by.set(page.by.get());
        new.person.set(page.person.get());
        new.opener_is.set(Some(page.id));
        new
    }

    pub fn page(&self, id: PageId) -> Option<Rc<Page>> {
        self.pages.borrow().iter().find(|p| p.id == id).cloned()
    }

    pub fn tell(&self, id: PageId, news: News) {
        (self.hear)(id, news);
    }

    pub fn hold(self: &Rc<Self>, page: &Rc<Page>, holder: Holder) {
        let before = page.shared.note(|board| {
            board.nobody = None;
            std::mem::replace(&mut board.holder, holder)
        });
        if holder == Holder::Person {
            self.finish(page, End::Taken);
            if before != holder {
                *page.taken_at.borrow_mut() = page.at();
            }
            self.signs_in_there(page, false, false);
        } else if holder == Holder::Nobody {
            self.finish(page, End::Cut);
            self.gives_back(page);
        } else {
            // From here on it stands where the agent leads it.
            page.left_at.take();
        }
        if before != holder {
            self.held(page, holder);
            // One that nobody has any more may sleep.
            page.rest();
            self.eyes(page);
        }
    }

    pub fn ask(self: &Rc<Self>, id: PageId, mut ask: Ask, done: Done, accepted: &mut Option<u64>) {
        let refuse = |end, words: &str| Answer {
            end,
            text: words.into(),
            now: None,
            pictures: Vec::new(),
            seen: None,
            left: None,
            sign_in: None,
            read: Vec::new(),
        };
        let Some(page) = self.page(id) else { return done(refuse(End::Gone, "This page is closed.")) };
        // Whatever the window thinks: no agent meets an extension, nor what one writes into a page.
        if page.has_extensions() {
            return done(refuse(End::Failed, "This page is the person's own."));
        }
        let holder = page.shared.board().holder;
        if let Err(why) = may(holder, ask.by) {
            return done(refuse(if holder == Holder::Person { End::Taken } else { End::Failed }, why));
        }
        if page.busy() {
            return done(refuse(End::Failed, "A program is still running on this page."));
        }
        // Where the person signs in themselves and an agent comes, that ends with it.
        if page.signing.borrow().trying.as_ref().is_some_and(|it| it.by.is_some()) {
            return done(refuse(End::Failed, "Nova signs in on this page now. Wait until you hear what came of it."));
        }
        page.by.set(Some(ask.by));
        page.hides_kept();
        let looks = matches!(ask.want, Want::Look { .. });
        if self.makes(&page.at()) {
            return done(refuse(End::Maker, crate::signs::MAKER_IS_THEIRS));
        }
        if self.unsaid(&page) {
            return done(refuse(End::Signed, ""));
        }
        let run = self.runs.get();
        self.runs.set(run + 1);
        page.only_read.set(Some(looks && page.only_read.get() != Some(false)));
        if let Some(alone) = ask.alone.as_mut() {
            alone.only.as_mut().unwrap_or(&mut alone.then).extend(self.sites.borrow().open_to(page.who()));
        }
        let fresh = page.shared.note(|board| {
            // It was held back from an address while no program ran, so this one ends with that.
            let left = board.left.take().filter(|_| ask.alone.is_some());
            let fresh = board.begin(run, Holder::Agent(ask.by));
            if page.lost.take() && !fresh {
                board.say(LOST.into());
            }
            board.nobody.clone_from(&ask.alone);
            board.cut = left.is_some().then_some(End::Left);
            board.left = left;
            fresh
        });
        if ask.alone.is_some() {
            page.watches();
        }
        *page.asked.borrow_mut() = Some((run, done));
        *accepted = Some(run);
        // Of no site: nobody can say what of the person stands there, so its agent begins as itself.
        if page.as_person.get() && crate::site_of(&page.at()).is_none() {
            page.theirs.set(true);
        }
        self.turns(&page);
        if fresh {
            self.held(&page, Holder::Agent(ask.by));
        }
        self.works(&page);
        page.wake();
        self.stop_timer(id, Timer::Rest);
        // The program looks at the clock itself; this is for one that cannot.
        self.timer(id, Timer::Limit, ask.limit + Duration::from_millis(20));

        if !program::start(page.shared.clone(), run, ask) {
            self.finish(&page, End::Failed);
        }
    }

    /// The pages that the same agent has, the one it used last first.
    fn of_one(&self, page: &Page) -> Vec<Rc<Page>> {
        let holder = page.shared.board().holder;
        let mut all = self.pages.borrow().clone();
        all.retain(|it| it.lent() && it.shared.board().holder == holder);
        all.sort_by_key(|it| std::cmp::Reverse(it.worked.get()));
        all
    }

    /// An agent does something there now. When it did not have this page at hand, another one is not any more.
    fn works(&self, page: &Page) {
        let other = self.of_one(page).into_iter().take(AT_HAND).filter(|it| it.id != page.id).nth(AT_HAND - 1);
        page.worked.set(Some(Instant::now()));
        if let Some(other) = other {
            other.rest();
        }
        self.eyes(page);
    }

    /// Who watches an agent sees the page that it used last, and who rests on a line that one. Not while it sleeps: then it
    /// shows what it showed.
    fn eyes(&self, page: &Page) {
        let set = |it: &Page, last: bool| {
            let run = self.runs.get();
            let begins = it.shared.note(|board| {
                let on = it.asleep.get().is_none()
                    && matches!(board.holder, Holder::Agent(_))
                    && (board.rested || board.followed && last);
                if on == (board.eyes != 0) {
                    return false;
                }
                board.eyes = if on { run } else { 0 };
                on
            });
            if begins {
                self.runs.set(run + 1);
                if !eyes::start(it.shared.clone(), run) {
                    it.shared.note(|board| board.eyes = 0);
                }
            }
        };
        if !page.lent() {
            let covers = {
                let board = page.shared.board();
                board.eyes != 0 && board.pictured
            };
            set(page, false);
            // Whoever covered the passwords for a picture was stopped in the middle, and the person goes on there.
            if covers && let Some(page) = self.page(page.id) {
                page.corner("nova.cover(false)", |_| {});
            }
            return;
        }
        self.of_one(page).iter().enumerate().for_each(|(n, it)| set(it, n == 0));
    }

    /// Ends what runs on a page and gives the answer, whatever its thread is doing. Nothing it still asks for is done.
    pub fn finish(self: &Rc<Self>, page: &Rc<Page>, end: End) {
        let Some((_, done)) = page.asked.take() else { return };
        self.stop_timer(page.id, Timer::Limit);
        let answer = program::answer(&page.shared, end);
        self.works(page);
        page.rest();
        done(answer);
    }

    pub fn work(self: &Rc<Self>, job: Job) {
        match job {
            Job::Call { page, run, call, session, method, params } => {
                if let Some(page) = self.live(page, run) {
                    if let Some(news) = seen(method, &params) {
                        self.tell(page.id, news);
                    }
                    let fails = page.shared.waits(run, call, method);
                    if safely(|| page.call(&session, method, &params, page.shared.waits(run, call, method))).is_none() {
                        fails(Err(STUCK.into()));
                    }
                }
            }
            Job::Reply { page, run, yes, text } => {
                if let Some(page) = self.live(page, run) {
                    page.answer(yes, text.as_deref());
                }
            }
            Job::Go { page, run, address } => {
                if let Some(page) = self.live(page, run) {
                    match address {
                        Some(address) => page.go(&address),
                        None => page.step(-1),
                    }
                }
            }
            Job::Elsewhere { page, address } => {
                if let Some(page) = self.page(page) {
                    self.elsewhere(&page, address);
                }
            }
            Job::SignIn { page, run } => {
                if let Some(page) = self.live(page, run) {
                    self.finish(&page, End::SignIn);
                }
            }
            Job::YourTurn { page, run, reason, words } => {
                if let Some(page) = self.live(page, run) {
                    self.your_turn(&page, reason, words);
                }
            }
            Job::Tell { page, run, news } => {
                // The person can have taken it since that was pictured.
                let shows =
                    |page: &Rc<Page>| !matches!(news, News::Before { .. }) || eyes::may_see(&page.shared.board());
                if let Some(page) = self.live(page, run).filter(shows) {
                    self.tell(page.id, news);
                }
            }
            Job::Over { page, run, end } => {
                if let Some(page) = self.page(page).filter(|p| p.runs(run)) {
                    self.finish(&page, end);
                }
            }
            Job::Taken { page, run } => {
                let Some(page) = self.page(page) else { return };
                if run != 0 && page.runs(run) {
                    self.finish(&page, End::Taken);
                }
                self.held(&page, Holder::Person);
                self.signs_in_there(&page, false, true);
            }
        }
    }

    /// The page, as long as this program may still touch it.
    pub fn live(&self, page: PageId, run: u64) -> Option<Rc<Page>> {
        self.page(page).filter(|page| {
            let board = page.shared.board();
            board.lets(run)
        })
    }

    pub fn your_turn(self: &Rc<Self>, page: &Rc<Page>, reason: Turn, words: String) {
        page.shared.note(|board| board.holder = Holder::Person);
        self.finish(page, End::YourTurn);
        self.held(page, Holder::Person);
        *page.taken_at.borrow_mut() = page.at();
        self.signs_in_there(page, reason == Turn::SignIn || crate::signs::means_sign_in(&words), false);
        self.tell(page.id, News::YourTurn { reason, words });
    }

    pub fn close(self: &Rc<Self>, id: PageId) {
        let Some(page) = self.page(id) else { return };
        page.shared.note(Board::unwatched);
        // Whoever waits for a sign-in there hears it now.
        let tried = page.signing.borrow_mut().trying.take();
        if let Some(it) = tried {
            (it.done)(Err(Stop::Closed));
        }
        self.finish(&page, End::Gone);
        self.tells_opener(&page);
        if self.keyboard.get() == Some(id) {
            self.keyboard.set(None);
            self.window_has_keyboard();
        }
        if !self.leaves(&page) {
            [
                Timer::Rest,
                Timer::LongRest,
                Timer::Gone,
                Timer::Away,
                Timer::Taken,
                Timer::Enters,
                Timer::Fetched,
                Timer::Whole,
            ]
            .into_iter()
            .for_each(|what| self.stop_timer(id, what));
            self.pages.borrow_mut().retain(|p| p.id != id);
            page.shut();
        }
        self.gone(id);
    }

    pub fn is_covered(&self, on: bool) {
        if self.covered.replace(on) == on {
            return;
        }
        let pages = self.pages.borrow().clone();
        pages.iter().filter(|page| page.placed()).for_each(|page| if on { page.rest() } else { page.wake() });
    }

    /// Whether a quarter of the memory is free.
    fn has_room(&self) -> bool {
        (self.memory.get())().free == Free::Enough
    }

    /// The tab of the person that goes next, of those in all windows, for they share one memory. And how long it still waits.
    fn next(&self) -> Option<(Rc<Page>, Duration)> {
        // Who sits in an aeroplane reads what they opened before.
        if OFFLINE.get().is_some_and(|at| at.elapsed() < ASKS_WHETHER_ONLINE) {
            return None;
        }
        let all = all_pages();
        let programs: Vec<_> = all.iter().filter_map(|page| page.program()).collect();
        let mut tabs = all;
        // Also those that are awake: they are among the ones used last.
        tabs.retain(|page| page.is_persons() && page.loads_again() && !page.closed.get() && !page.away.get());
        let (memory, now) = ((self.memory.get())(), Instant::now());
        let stand: Vec<_> = tabs.iter().map(|page| page.stands(&programs, now)).collect();
        rests::goes(&stand, memory, self.alone.get(), now)
            .map(|at| (tabs.swap_remove(at), rests::waits(memory, WENT.get())))
    }

    /// Nothing goes at once: this can come from the engine's own answer to that page.
    fn one_goes(&self) {
        if let Some((page, wait)) = self.next() {
            page.up.upgrade().iter().for_each(|inner| inner.timer(page.id, Timer::Away, wait));
        }
    }

    /// Its time has come. Meanwhile there may be memory again, or another one was left alone for longer.
    fn goes_if_next(&self, page: &Rc<Page>) {
        if self.next().is_some_and(|(next, wait)| next.id == page.id && wait.is_zero()) {
            page.put_away();
            WENT.set(Some(Instant::now()));
        }
        self.one_goes();
    }

    /// One more page fell asleep, or it is time to look again.
    pub fn slept(&self) {
        self.one_goes();
        let its = |page: &&Rc<Page>| !page.is_persons() && page.may_be_put_away();
        let of_agents: Vec<_> = self.pages.borrow().iter().filter(its).cloned().collect();
        // Its agent has the words, and comes back to few of them: waiting for one is a second, and keeping one is 50 to 200 MB.
        let (read, mut light): (Vec<_>, Vec<_>) = of_agents.into_iter().partition(|page| page.was_only_read());
        read.iter().for_each(puts_away);
        let memory = (self.memory.get())();
        light.sort_by_key(|p| p.asleep.get());
        let room = memory.free == Free::Enough;
        let (most, heavy) = if room { (LIGHT_WITH_ROOM, WEIGH_WITH_ROOM) } else { (LIGHT, WEIGH) };
        let (mut left, mut weigh) = (light.len(), light.iter().map(|page| page.weighs()).sum::<u64>());
        for page in light {
            if left <= most && (weigh <= heavy || room && left == 1) {
                break;
            }
            (left, weigh) = (left - 1, weigh.saturating_sub(page.weighs()));
            puts_away(&page);
        }
    }

    /// The person is done with a page. What it still brings down goes on to its end, out of sight, as in every browser.
    /// False when nothing holds it here.
    fn leaves(self: &Rc<Self>, page: &Rc<Page>) -> bool {
        if !page.brings() || page.closed.replace(true) {
            return false;
        }
        self.hold(page, Holder::Nobody);
        page.place(None);
        page.go("about:blank");
        true
    }

    pub fn rang(self: &Rc<Self>, id: PageId, what: Timer) {
        safely(|| self.rings(id, what));
    }

    fn rings(self: &Rc<Self>, id: PageId, what: Timer) {
        self.stop_timer(id, what);
        if what == Timer::Kept {
            return self.makes_last();
        }
        let Some(page) = self.page(id) else { return };
        match what {
            Timer::Rest if page.closed.get() && !page.brings() => self.close(id),
            Timer::Rest => page.sleep(),
            Timer::LongRest => {
                let most = if self.has_room() { LONG_REST_WITH_ROOM } else { LONG_REST };
                if !page.is_persons() && page.asleep.get().is_some_and(|at| at.elapsed() >= most) {
                    page.put_away();
                }
                if page.asleep.get().is_some() && !page.away.get() {
                    self.slept();
                    self.timer(id, Timer::LongRest, LOOKS_AGAIN);
                }
            }
            Timer::Limit => self.finish(&page, End::TimeOver),
            Timer::Taken => page.stayed_away(),
            Timer::Enters => page.enters_still(),
            Timer::Fetched => page.fetched(),
            Timer::Whole => page.load_looks(),
            #[cfg(target_os = "macos")]
            Timer::Loads => page.says_how_far(),
            #[cfg(target_os = "macos")]
            Timer::Whose => page.said_whose(),
            #[cfg(target_os = "macos")]
            Timer::Cancelled => page.did_not_come(),
            Timer::Kept => {}
            // The engine starts it with the first question. An empty address would stay behind as a way back.
            #[cfg(target_os = "macos")]
            Timer::Begins => page.evaluate("0", |_| {}),
            #[cfg(target_os = "macos")]
            Timer::Settled => page.settled(),
            #[cfg(windows)]
            Timer::Seen => page.rang(),
            #[cfg(windows)]
            Timer::Ends => page.ends(),
            #[cfg(windows)]
            Timer::Left => page.goes_out_of_sight(),
            Timer::Gone => page.has_answered(),
            // Until its server answers there is nothing else to see.
            Timer::Drawn if page.there.get() && page.shared.board().trouble.is_none() => page.has_drawn(),
            Timer::Drawn => {}
            #[cfg(windows)]
            Timer::There => page.asks_whether_there(),
            Timer::Away if page.is_persons() && !page.left.take() => self.goes_if_next(&page),
            Timer::Away => page.put_away(),
        }
    }
}

/// One page, with what it has on every system. What only one has is its `Own`.
pub struct Page {
    pub id: PageId,
    pub shared: Arc<Shared>,
    pub profile: Profile,
    pub up: In,
    /// The page of an agent that works with the person's sign-in, on a site where it may.
    pub as_person: Cell<bool>,
    /// The page of an agent on which the person signs in: theirs from then on, until its agent wants something of it again.
    pub theirs: Cell<bool>,
    /// Where it was when the person took it.
    pub taken_at: RefCell<String>,
    /// The agent that worked on it last.
    pub by: Cell<Option<Uuid>>,
    /// That one may have the sign-ins of the person, where they let agents use them.
    pub person: Cell<bool>,
    /// When an agent began or ended something there last.
    worked: Cell<Option<Instant>>,
    /// Its agent looked at it and did nothing there. None: it did not even look.
    only_read: Cell<Option<bool>>,
    /// It was told to go on with the other sign-ins, so what loads now does not count.
    pub moving: Cell<bool>,
    /// It goes back, and where it was is not to be gone back to.
    pub steps_back: Cell<bool>,
    pub signing: RefCell<Signing>,
    /// The page that opened this window.
    pub opener_is: Cell<Option<PageId>>,
    pub address: RefCell<Option<String>>,
    pub place: Cell<Option<Place>>,
    pub zoom: Cell<f64>,
    /// The program of an agent that runs on it, and who waits for its end.
    pub asked: RefCell<Option<(u64, Done)>>,
    /// The person closed it. It is only here until its files are down.
    pub closed: Cell<bool>,
    pub asleep: Cell<Option<Instant>>,
    /// When the person had it in front of them last, or it was opened, and whether they ever had.
    used_by_hand: Cell<(Instant, bool)>,
    /// Its tab went by itself: its program ends, however much memory there is.
    left: Cell<bool>,
    pinned: Cell<bool>,
    /// The tab of its window in which it stands.
    tab: Cell<Option<u64>>,
    /// Since when the talk beside which it stands is out of sight.
    aside: Cell<Option<Instant>>,
    /// Something was typed into this document, or into the one that sent it. Loading it again would lose that, or
    /// send it twice.
    pub typed: Cell<(bool, bool)>,
    /// Its engine is asked whether it lets go of its document, and has not answered yet. A site can ask back, for something that nobody typed: a
    /// drawing that is not saved.
    pub asks_to_go: Cell<bool>,
    asked_at: Cell<Option<Instant>>,
    /// It asked back or said nothing, so it stays until somebody was there again.
    pub holds_on: Cell<bool>,
    /// Something was typed into a frame of it.
    pub typed_inside: Cell<bool>,
    /// When this document was given a file last, by hand or by an agent.
    given: Cell<Option<Instant>>,
    /// Somebody pressed or typed in it, and that led to no other page.
    did: Cell<bool>,
    /// The program of the page ended after its agent did something there, and no program of the agent ran that hears it.
    lost: Cell<bool>,
    /// It came as the answer to something that was sent. Its address alone brings another one, or sends that twice.
    answer: Cell<bool>,
    /// See `IS_PAPER`, also of a part of it.
    pub paper: Cell<bool>,
    /// Its view is gone while it sleeps.
    pub away: Cell<bool>,
    pub deaths: RefCell<Vec<Instant>>,
    /// It does not answer the person.
    hung: Cell<bool>,
    /// The files that are on their way.
    pub loads: RefCell<Vec<(PathBuf, File)>>,
    /// Where those came from that are not here whole.
    pub from: RefCell<HashMap<PathBuf, String>>,
    /// The addresses it came by that its view does not know, or not any more, the last one first to go back to.
    pub older: RefCell<Vec<String>>,
    /// What one saw of it last, and at which address.
    last: RefCell<Option<(String, Vec<u8>, Instant)>>,
    /// How often that was asked for.
    #[cfg(windows)]
    pub looks: Cell<u32>,
    /// Whether that was asked for since it woke.
    #[cfg(target_os = "macos")]
    looked: Cell<bool>,
    /// How large it was when the person had it in the window last, wide and high.
    #[cfg(target_os = "macos")]
    pub sat: Cell<Option<(f64, f64)>>,
    /// It loads again after it was put away, and has not drawn itself yet.
    draws_again: Cell<bool>,
    /// The window says that it shows what it looked like for so long.
    behind: Cell<bool>,
    /// When somebody came back to it, and whether its document is there since then.
    came: Cell<Option<Instant>>,
    there: Cell<bool>,
    /// Where the person stood on it when they left, while it was as wide as they had it. Out of sight its lines run otherwise.
    left_at: RefCell<Option<Value>>,
    /// Where one stood on it, in the words of Nova's corner.
    pub stood: Cell<Option<Value>>,
    /// What the site keeps for as long as this page lives, while the page may be put away.
    pub storage: RefCell<Option<Value>>,
    /// The same, on its way back to the first document after it was put away.
    giving: RefCell<Option<Value>>,
    /// How often all of that was let go of. An answer that was asked for before that is none any more.
    pub let_go: Cell<u32>,
    /// Whether what stands there is from before the person signed out of its site, and whether what comes next is. Of that no
    /// picture is kept, and nothing that it kept for itself.
    from_before: Cell<[bool; 2]>,
    profile_epoch: Cell<u64>,
    /// Its view has a store of its own, and nothing of the person: see `shut`.
    pub apart: Cell<bool>,
    own: Own,
}

impl std::ops::Deref for Page {
    type Target = Own;

    fn deref(&self) -> &Own {
        &self.own
    }
}

impl Page {
    pub fn new(id: PageId, profile: Profile, address: Option<String>, up: Up, jobs: Arc<Jobs>) -> Self {
        Self {
            id,
            shared: Arc::new(Shared::new(id, jobs)),
            profile,
            up: In(RefCell::new(up)),
            as_person: Default::default(),
            theirs: Default::default(),
            taken_at: Default::default(),
            by: Default::default(),
            person: Default::default(),
            worked: Default::default(),
            only_read: Default::default(),
            moving: Default::default(),
            steps_back: Default::default(),
            signing: Default::default(),
            opener_is: Cell::default(),
            address: RefCell::new(address),
            place: Default::default(),
            zoom: Cell::new(1.0),
            asked: Default::default(),
            closed: Default::default(),
            asleep: Default::default(),
            used_by_hand: Cell::new((Instant::now(), false)),
            left: Cell::new(false),
            pinned: Default::default(),
            tab: Default::default(),
            aside: Default::default(),
            typed: Default::default(),
            asks_to_go: Default::default(),
            asked_at: Default::default(),
            holds_on: Default::default(),
            typed_inside: Default::default(),
            given: Default::default(),
            did: Default::default(),
            lost: Default::default(),
            answer: Default::default(),
            paper: Default::default(),
            away: Default::default(),
            deaths: Default::default(),
            hung: Default::default(),
            loads: Default::default(),
            from: Default::default(),
            older: Default::default(),
            last: Default::default(),
            #[cfg(windows)]
            looks: Default::default(),
            #[cfg(target_os = "macos")]
            looked: Default::default(),
            #[cfg(target_os = "macos")]
            sat: Default::default(),
            draws_again: Default::default(),
            behind: Default::default(),
            came: Default::default(),
            there: Default::default(),
            left_at: Default::default(),
            stood: Default::default(),
            storage: Default::default(),
            giving: Default::default(),
            let_go: Default::default(),
            from_before: Default::default(),
            profile_epoch: Cell::new(0),
            apart: Default::default(),
            own: Own::default(),
        }
    }

    pub fn tell(&self, news: News) {
        #[cfg(target_os = "macos")]
        self.tab_changes(&news);
        match &news {
            News::Asks(is) => self.load_asks(is.is_some()),
            News::Wishes(is) => self.load_asks(is.is_some()),
            News::Loaded { ok } => {
                let page = self.up.upgrade().and_then(|inner| inner.page(self.id));
                page.into_iter().for_each(|page| page.load_says(*ok));
            }
            _ => {}
        }
        // The window takes the picture away for these, for there is something to press.
        if let News::Died { .. } | News::Asks(Some(_)) | News::Wishes(Some(_)) | News::Hangs(true) = &news {
            self.draws_again.set(false);
            self.behind.set(false);
        }
        // It became a download, or something else loads instead. With a trouble its picture stays under the line that says so.
        let nothing = news == News::Loaded { ok: false } && self.shared.board().trouble.is_none();
        if let Some(inner) = self.up.upgrade() {
            inner.tell(self.id, news);
        }
        if nothing {
            self.has_drawn();
        }
    }

    /// It is a page that an agent wrote into its answer.
    pub fn is_small(&self) -> bool {
        self.address.borrow().as_deref().is_some_and(crate::shut::is_shut)
    }

    pub fn out_of_sight(&self) -> (i32, i32) {
        if self.is_small() { SMALL_OUT_OF_SIGHT } else { OUT_OF_SIGHT }
    }

    pub fn placed(&self) -> bool {
        self.place.get().is_some()
    }

    /// An agent has it.
    pub fn lent(&self) -> bool {
        matches!(self.shared.board().holder, Holder::Agent(_))
    }

    /// An agent works on it, or did so last. The others that it has sleep like those of the person.
    pub fn at_hand(&self) -> bool {
        self.busy()
            || self.lent()
                && !self.was_only_read()
                && self
                    .up
                    .upgrade()
                    .is_some_and(|inner| inner.of_one(self).iter().take(AT_HAND).any(|it| it.id == self.id))
    }

    /// All that its agent wanted of it are its words, and those it has. It is let go as soon as it sleeps.
    fn was_only_read(&self) -> bool {
        self.only_read.get() == Some(true) && !self.used_by_hand.get().1
    }

    /// Its view goes. The page itself stays and can start again.
    pub fn shut(&self) {
        self.closes(false);
    }

    /// Nothing is there any more of what stood in its view. `loading`: another one comes in its place at once, so a program
    /// that waits for the next page waits on.
    pub fn empties(&self, loading: bool) {
        self.shared.note(|board| {
            board.open = false;
            board.loading = loading;
            board.focused = false;
            board.dialog = None;
            board.sessions.clear();
            board.document += 1;
        });
    }

    // What the engine tells.

    pub fn is_called(&self, title: String) {
        let told = self.shared.note(|board| {
            board.title.clone_from(&title);
            board.clean(&title)
        });
        self.tell(News::Title(told));
    }

    pub fn is_at(self: &Rc<Self>, address: String) {
        let whose = self.whose(&address);
        // A careless site puts a password into its address. The window writes addresses down.
        let told = self.shared.note(|board| {
            board.address.clone_from(&address);
            board.whose = whose;
            board.clean(&address)
        });
        if origin_of(&address) != self.address.borrow().as_deref().and_then(origin_of)
            && (self.profile != Profile::Mine || self.lent())
        {
            self.hides_kept();
        }
        // Windows has no word for an address as long as that of a small page. It goes nowhere else, so it stays one.
        let before = self.address.borrow().clone();
        let known = address.is_empty() && self.is_small()
            || self.address.replace(Some(address.clone())).as_ref() == Some(&address);
        // Many a site goes from page to page in one document. What was done on the one before went with it.
        let page_of = |it: &str| it.split('#').next().map(str::to_owned);
        if before.as_deref().and_then(page_of) != page_of(&address) {
            self.did.set(false);
            self.left_at.take();
        }
        self.shuts_the_maker();
        // The engine of a Mac says it also when it is the same one.
        if cfg!(windows) || !known || self.shared.board().loading {
            #[cfg(windows)]
            let told = self.after_a_form(address, told);
            #[cfg(target_os = "macos")]
            let told = Some(told);
            told.into_iter().for_each(|it| self.tell(News::Address(it)));
            // Many a site signs one in without loading a new page.
            self.stays();
        }
    }

    /// The person pressed, and that is to start another program.
    pub fn starts(&self, origin: String, address: String) {
        match starts::how(&address) {
            How::Never => {
                self.shared.board().log.blocks(&address, "a page never reaches for files and other computers");
            }
            How::AtOnce => start(&address),
            How::Asks => {
                let program = program_for(&address);
                let what = format!("to open {}", program.as_deref().unwrap_or("another program"));
                self.shared.board().log.asks(&what, "the person decides");
                self.tell(News::Starts(Start { origin, address, program }));
            }
        }
    }

    pub fn starts_to_load(self: &Rc<Self>) {
        // What comes next is asked for now.
        self.from_before.set([self.is_from_before(), false]);
        self.load_begins();
        self.steps_back.set(false);
        self.shared.note(|board| {
            board.begun += 1;
            board.loading = true;
            board.trouble = None;
            board.acted = Some(Instant::now());
        });
        self.tell(News::Loading);
    }

    /// The window opens a web link of the person's. A page of an agent keeps its own profile and opener.
    pub fn link(&self, address: &str, front: bool) -> bool {
        let web = ["http://", "https://"].iter().any(|it| address.starts_with(it)) || far_page::is(address);
        if self.profile != Profile::Mine || !web {
            return false;
        }
        self.tell(News::Link { address: address.into(), front });
        true
    }

    pub fn opened(&self, page: &Page, address: String, behind: bool) {
        self.shared.happened(format!("Another page was opened: {address}"));
        self.tell(News::Opened { page: page.id, address, behind });
        // The window only knows the new id after Opened. A same-site child never switches profiles.
        if page.as_person.get() {
            page.tell(News::AsPerson(true));
        }
    }

    /// By the window or by the person's hand.
    pub fn zoomed(&self, zoom: f64) {
        if self.zoom.replace(zoom) != zoom {
            self.tell(News::Zoom(zoom));
        }
    }

    // Files.

    pub fn wants_a_file(&self) {
        self.shared.happened("The page asks for a file: upload(\"css=input[type=file]\", \"path\").".into());
    }

    /// The folder that its files go to: an agent's into one of its own, the person's where they want them or, with none,
    /// where the system puts them.
    pub fn downloads(&self) -> Option<PathBuf> {
        self.up.upgrade().and_then(|inner| match self.profile {
            Profile::Mine => inner.downloads.borrow().clone(),
            Profile::Account(account) => Some(inner.data.join("downloads").join(account.to_string())),
        })
    }

    /// The same name with a number, when there is a file of that name already.
    pub fn free_name(&self, file: PathBuf) -> PathBuf {
        let part = |p: Option<&std::ffi::OsStr>| p.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let (name, kind) = (part(file.file_stem()), part(file.extension()));
        let mut free = file.clone();
        for n in 2.. {
            let busy = self.up.upgrade().is_some_and(|inner| {
                inner.pages.borrow().iter().any(|page| page.loads.borrow().iter().any(|(path, _)| *path == free))
            });
            if !busy && !free.exists() {
                break;
            }
            free = file.with_file_name(if kind.is_empty() {
                format!("{name} ({n})")
            } else {
                format!("{name} ({n}).{kind}")
            });
        }
        free
    }

    /// One that is not in the list has ended, or nobody wants it any more.
    pub fn no_more(&self, is: impl Fn(&(PathBuf, File)) -> bool) -> Option<(PathBuf, File)> {
        let at = self.loads.borrow().iter().position(is)?;
        Some(self.loads.borrow_mut().remove(at))
    }

    pub fn came_down(&self, is: impl Fn(&(PathBuf, File)) -> bool, state: Download) {
        let Some((file, load)) = self.no_more(is) else { return };
        #[cfg(target_os = "macos")]
        let part = load.2;
        #[cfg(windows)]
        let part = load.1;
        let named = (state == Download::Done).then(|| self.gets_name(&part, &file)).flatten();
        let (file, state) = match named {
            Some(named) => {
                self.from.borrow_mut().remove(&file);
                (named, Download::Done)
            }
            None => {
                let _ = std::fs::remove_file(part);
                (file, Download::Stopped)
            }
        };
        let words = if state == Download::Done { "Downloaded" } else { "The download stopped" };
        self.shared.happened(format!("{words}: {}", file.display()));
        self.tell(News::Download { file, state });
        self.rest();
    }

    /// All of it came down, so it is kept: beside a file that took its name meanwhile under the next one, and where no name
    /// can be had under the one that it came down with. `None`: somebody took it away.
    fn gets_name(&self, part: &Path, file: &Path) -> Option<PathBuf> {
        for _ in 0..5 {
            let free = self.free_name(file.into());
            if moved(part, &free) {
                return Some(free);
            }
            // Another program can look through it for a moment.
            std::thread::sleep(Duration::from_millis(20));
        }
        // Where nobody can say whether it is there, it is not taken for gone: that would delete it.
        if parts::is_gone(part) {
            return None;
        }
        self.up.upgrade().into_iter().for_each(|inner| inner.parts.keeps(part));
        Some(part.into())
    }

    /// Where it comes down until it is whole.
    pub fn part(&self, file: &Path, kind: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
        Some(self.up.upgrade()?.parts.part(file, kind))
    }

    /// It is not in the list any more when the engine says that it ended, so nobody hears of it.
    fn stop_download(&self, file: &Path) {
        if let Some((file, it)) = self.no_more(|(it, _)| it == file) {
            cancel(it, file);
            self.rest();
        }
    }

    // What a page would lose when it is put away.

    /// The address before the first one that its view knows.
    #[cfg(target_os = "macos")]
    pub fn goes_older(&self) -> Option<String> {
        let address = self.older.borrow_mut().pop()?;
        self.steps_back.set(true);
        Some(address)
    }

    /// Closing a view need not cancel its callbacks. Even switching back starts a new session.
    pub fn same_profile(self: &Rc<Self>) -> impl Fn() -> Option<Rc<Self>> + use<> {
        let (page, epoch) = (Rc::downgrade(self), self.profile_epoch.get());
        move || page.upgrade().filter(|page| page.profile_epoch.get() == epoch)
    }

    pub fn changed_profile(&self) {
        self.profile_epoch.set(self.profile_epoch.get() + 1);
        self.lets_go_of_what_it_kept();
        #[cfg(windows)]
        self.forget_position();
    }

    /// Nothing that Nova kept of it for its way back is its own any more.
    pub fn lets_go_of_what_it_kept(&self) {
        self.let_go.set(self.let_go.get() + 1);
        self.storage.take();
        self.stood.take();
        self.left_at.take();
        self.last.take();
        #[cfg(target_os = "macos")]
        self.state.take();
        self.gave_back();
        self.has_drawn();
    }

    pub fn signed_out(&self) {
        self.lets_go_of_what_it_kept();
        self.from_before.set([true; 2]);
    }

    pub fn is_from_before(&self) -> bool {
        self.from_before.get()[0]
    }

    /// `found`: `origin` and `all`, as the page has them.
    pub fn keeps(&self, found: Value) {
        // It never came back, so what it had before is still what counts.
        if self.giving.borrow().is_some() || self.is_from_before() {
            return;
        }
        let any = found["all"].as_object().is_some_and(|all| !all.is_empty());
        *self.storage.borrow_mut() = any.then_some(found);
    }

    /// The script that gives it back to the site. It goes when the first document has it: from then on what stands there is the
    /// site's alone, also when that is nothing.
    pub fn storage_back(&self) -> Option<String> {
        let kept = self.storage.take()?;
        *self.giving.borrow_mut() = Some(kept.clone());
        Some(format!(
            "(({{ origin, all }}) => {{ if (origin === location.origin && !sessionStorage.length) \
             for (const [k, v] of Object.entries(all)) sessionStorage.setItem(k, v) }})({kept})"
        ))
    }

    /// What the person saw of it is worth keeping: it can be put away and come back.
    #[cfg(windows)]
    pub fn has_last_look(&self) -> bool {
        let worth = self.is_persons() && !self.lent() && !self.closed.get() && self.loads_again();
        worth && !self.draws_again.get() && !self.is_from_before()
    }

    /// The person leaves it, and what they saw is kept. Now, while it is drawn: later the engine draws it only when it is shown
    /// again, and the site hears that and takes it for somebody who looks.
    #[cfg(windows)]
    pub fn looks_once_more(self: &Rc<Self>) {
        let (page, at, kept) = (self.same_profile(), self.address.borrow().clone(), self.let_go.get());
        let turn = self.looks.get() + 1;
        self.looks.set(turn);
        // One that came back and left again meanwhile has another on its way.
        let page = move || page().filter(|page| page.looks.get() == turn && !page.placed());
        self.corner("nova.place()", move |place| {
            let Some(it) = page() else { return };
            it.leaves_at(kept, place);
            it.last_look(Box::new(move |picture| {
                if let Some(page) = page() {
                    page.looked_like(at.zip(picture).filter(|_| page.let_go.get() == kept));
                    page.goes_out_of_sight();
                }
            }));
        });
    }

    /// The last thing before it ends, once: what one saw of it, for when it comes back. Its picture goes through the thread that
    /// draws the window, so not each time that somebody goes to another tab. Nothing is shown for that, so the site hears nothing.
    /// True: it ends when that is there, or when it takes too long.
    #[cfg(target_os = "macos")]
    fn looks_once_more(self: &Rc<Self>) -> bool {
        let worth = self.is_persons() && self.may_be_put_away() && !self.draws_again.get() && !self.is_from_before();
        if !worth || self.looked.replace(true) {
            return false;
        }
        self.answers_within(DRAWS);
        let (page, at, kept) = (self.same_profile(), self.address.borrow().clone(), self.let_go.get());
        self.last_look(Box::new(move |picture| {
            if let Some(page) = page().filter(|page| page.may_be_put_away()) {
                page.looked_like(at.zip(picture).filter(|_| page.let_go.get() == kept));
                page.answers_within(Duration::ZERO);
            }
        }));
        true
    }

    /// The first document has it.
    pub fn gave_back(&self) {
        if self.giving.take().is_some() {
            self.gives_no_more();
        }
    }

    /// Its view goes, and none came there that it could be given to.
    pub fn takes_back(&self) {
        if let Some(it) = self.giving.take() {
            *self.storage.borrow_mut() = Some(it);
        }
    }

    /// The first words of its document are there. It says itself when it stands where it stood.
    pub fn has_first_words(self: &Rc<Self>) {
        let Some(back) = self.stands_again() else { return self.has_drawn() };
        let page = self.same_profile();
        let hears = move |said: Value| {
            // Nothing in it could be asked, so nothing in it will say so.
            page().filter(|_| said.is_null()).iter().for_each(|page| page.has_drawn());
        };
        #[cfg(windows)]
        self.corner(&back, hears);
        #[cfg(target_os = "macos")]
        self.evaluate(&back, hears);
    }

    /// The window need not show any more what it looked like.
    pub fn has_drawn(&self) {
        if !self.draws_again.take() {
            return;
        }
        self.behind.set(false);
        if self.placed() {
            self.last.take();
        }
        self.tell(News::Drawn);
        let Some(inner) = self.up.upgrade().filter(|inner| inner.keyboard.get() == Some(self.id)) else { return };
        inner.page(self.id).filter(|page| page.placed()).iter().for_each(|page| page.focus());
    }

    fn last_of_here<T>(&self, does: impl FnOnce(&Vec<u8>) -> T) -> Option<T> {
        let last = self.last.borrow();
        last.as_ref().filter(|(at, ..)| self.address.borrow().as_ref() == Some(at)).map(|it| does(&it.1))
    }

    /// The person sees what it was, not what is there now. A press or a key would go to something that they do not see.
    pub fn is_behind_its_picture(&self) -> bool {
        // With a trouble a line of the window says so, and what lies below it is the engine's own page of a failure.
        let waits = || self.came.get().is_some_and(|at| at.elapsed() < BEHIND) || self.shared.board().trouble.is_some();
        self.draws_again.get() && self.behind.get() && waits()
    }

    /// What it looks like as the person leaves it. All tabs together keep only so much of that.
    fn looked_like(&self, look: Option<(String, Vec<u8>)>) {
        *self.last.borrow_mut() = look.map(|(at, picture)| (at, picture, Instant::now()));
        let mut all = all_pages();
        all.retain(|page| page.last.borrow().is_some());
        let sizes: Vec<_> =
            all.iter().filter_map(|page| page.last.borrow().as_ref().map(|it| (it.2, it.1.len()))).collect();
        for at in rests::too_many(&sizes) {
            all[at].last.take();
        }
    }

    /// Somebody comes back to one that was put away, or tries it once more.
    fn waits_anew(&self) {
        if !self.draws_again.get() {
            return;
        }
        self.came.set(Some(Instant::now()));
        self.there.set(false);
        self.up.upgrade().iter().for_each(|inner| inner.timer(self.id, Timer::Drawn, BEHIND));
    }

    /// Its server answered. After so long nobody waits for its first words as well.
    pub fn has_document(&self) {
        self.there.set(true);
        if self.came.get().is_some_and(|at| at.elapsed() >= BEHIND) {
            self.has_drawn();
        }
    }

    /// The person wants another page here, so nothing of the one before comes back.
    fn goes_elsewhere(&self) {
        self.stood.take();
        self.left_at.take();
        self.has_drawn();
    }

    /// `kept`: what `let_go` was when that was asked.
    pub fn leaves_at(&self, kept: u32, place: Value) {
        if self.let_go.get() == kept && !self.placed() && !self.lent() && !self.draws_again.get() {
            *self.left_at.borrow_mut() = Some(place).filter(|it| it["path"].is_array());
        }
    }

    /// It falls asleep, and stands there now. One that never came back still has its place from before.
    pub fn sleeps_at(&self, now: Value) {
        if !self.draws_again.get() {
            self.stood.set(Some(self.left_at.borrow().clone().unwrap_or(now)));
        }
    }

    /// What brings somebody back to where they stood, once.
    pub fn stands_again(&self) -> Option<String> {
        self.stood.take().filter(|it| it["path"].is_array()).map(|it| format!("nova.returns({it}) && 0"))
    }

    pub fn wake(self: &Rc<Self>) {
        let Some(inner) = self.up.upgrade() else { return };
        inner.stop_timer(self.id, Timer::Rest);
        inner.stop_timer(self.id, Timer::LongRest);
        inner.stop_timer(self.id, Timer::Gone);
        inner.stop_timer(self.id, Timer::Away);
        self.holds_on.set(false);
        self.left.set(false);
        let (slept, away) = (self.asleep.take().is_some(), self.away.replace(false));
        if slept || away {
            self.tell(News::Asleep(false));
        }
        #[cfg(target_os = "macos")]
        self.looked.set(false);
        if away {
            if self.last_of_here(|_| ()).is_none() {
                self.last.take();
            }
            self.draws_again.set(true);
            self.waits_anew();
            return inner.start(self);
        }
        if slept {
            // Nothing was lost.
            self.storage.take();
            if !self.draws_again.get() {
                self.stood.take();
            }
        }
        self.wakes(slept);
    }

    /// Nobody needs it now. It sleeps when that stays so, and one that is closed goes at once.
    pub fn rest(&self) {
        if !self.needed()
            && let Some(inner) = self.up.upgrade()
        {
            let rest = if self.placed() { REST_IN_FRONT } else { REST };
            let idle =
                self.worked.get().filter(|_| self.lent()).map(|at| REST_OF_AN_AGENT.saturating_sub(at.elapsed()));
            let rest = rest.max(idle.unwrap_or_default()).max(self.sends().unwrap_or_default());
            inner.timer(self.id, Timer::Rest, if self.closed.get() { Duration::ZERO } else { rest });
        }
    }

    /// Somebody needs it, or it may still be sending a file.
    pub fn awake(&self) -> bool {
        self.needed() || !self.closed.get() && self.sends().is_some()
    }

    pub fn given(&self) {
        self.given.set(Some(Instant::now()));
        self.rest();
    }

    /// From Nova's corner of this document or of a frame in it.
    pub fn hears_of_words(&self, what: &str) {
        let before = self.typed.get().1;
        match what {
            "given" => self.given(),
            "drawn" => self.has_drawn(),
            "back" => self.gave_back(),
            "did" => self.did.set(true),
            "paper" => self.paper.set(true),
            // The hand that wrote took all of it out again.
            "none" => self.typed.set((self.typed_inside.get(), before)),
            _ => {
                self.typed_inside.set(self.typed_inside.get() || what == "inside");
                self.typed.set((true, before));
            }
        }
    }

    /// Another document is here, and with the one before went what a hand did there and what it sent. `answer`: to something
    /// that was sent.
    pub fn begins_anew(&self, answer: bool) {
        self.typed_inside.set(false);
        self.given.set(None);
        self.did.set(false);
        self.paper.set(false);
        self.answer.set(answer);
        self.left_at.take();
        self.from_before.set([self.from_before.get()[1]; 2]);
    }

    /// For how long a file that it was given keeps it awake.
    fn sends(&self) -> Option<Duration> {
        (self.up.upgrade()?.alone.get() * SENDS).checked_sub(self.given.get()?.elapsed())
    }

    /// A file is on its way down.
    pub fn brings(&self) -> bool {
        !self.loads.borrow().is_empty()
    }

    pub fn busy(&self) -> bool {
        self.asked.borrow().is_some()
    }

    /// Someone looks at it in the window.
    pub fn in_sight(&self) -> bool {
        self.placed() && !self.up.upgrade().is_some_and(|inner| inner.covered.get())
    }

    /// One without an address waits for the person, and has nothing that it could load again. A small page of an answer
    /// would begin anew, and it stands where the person left it.
    pub fn loads_again(&self) -> bool {
        self.address.borrow().as_deref().is_some_and(rests::loads_again)
    }

    /// A page of the person is about to be put away. Both engines take silence for a yes, so it wakes first, with something that
    /// means nothing to it. Nobody waits for that.
    pub fn asks_to_go(self: &Rc<Self>) {
        self.asks_to_go.set(true);
        self.answers_within(WAKES);
        let (page, since) = (self.same_profile(), self.asleep.get());
        self.stirs(move |online| {
            let Some(page) = page().filter(|page| page.asks_to_go.get()) else { return };
            if page.holds_on.get() || page.awake() || page.asleep.get() != since {
                // Too late, or somebody is there, or was.
                page.asks_to_go.set(false);
                return;
            }
            if !online {
                OFFLINE.set(Some(Instant::now()));
                page.asks_to_go.set(false);
                page.up.upgrade().iter().for_each(|inner| inner.stop_timer(page.id, Timer::Gone));
                return page.sleeps_on();
            }
            page.asked_at.set(Some(Instant::now()));
            page.answers_within(ANSWERS);
            if !page.asks_its_site() {
                page.answers_to_go(true);
            }
        });
    }

    fn answers_within(&self, time: Duration) {
        self.up.upgrade().iter().for_each(|inner| inner.timer(self.id, Timer::Gone, time));
    }

    /// Its time to answer is over, or what it answered is done with.
    fn has_answered(self: &Rc<Self>) {
        if self.asks_to_go.get() {
            self.holds_on.set(true);
        }
        #[cfg(target_os = "macos")]
        if self.looks_once_more() {
            return;
        }
        self.gone();
    }

    /// Its engine was asked, and this is the answer. One that comes too late changes nothing any more, and a yes that took so long
    /// that the engine itself may have said it is none. What follows waits until the engine is done with it. `yes`: the site lets
    /// go of its document. False: nobody asked.
    pub fn answers_to_go(&self, yes: bool) -> bool {
        let asked = self.asks_to_go.take();
        let quick = self.asked_at.take().is_some_and(|at| at.elapsed() < SILENT);
        if asked && !self.holds_on.get() {
            self.holds_on.set(!(yes && quick));
            self.answers_within(Duration::ZERO);
        }
        asked
    }

    /// Its program ends. An agent that runs one there hears it at once, any other with the next one.
    pub fn loses(&self) {
        let did = self.lent() && (self.did.get() || self.typed.get().0);
        self.lost.set(self.asked.borrow().is_none() && (self.lost.get() || did));
    }

    fn loses_nothing(&self) -> bool {
        self.loads_again()
            && self.asleep.get().is_some()
            && self.typed.get() == (false, false)
            // As long as that document stands, also when it was sent long ago: nobody can tell whether all of it was.
            && self.given.get().is_none()
            && !self.answer.get()
            && !self.paper.get()
            && !self.holds_on.get()
            && !self.awake()
    }

    pub fn may_be_put_away(&self) -> bool {
        self.loses_nothing()
            && !self.away.get()
            && !self.asks_to_go.get()
            // Whoever comes back to the window finds the one in front as it was, as long as there is memory for that.
            && (self.is_persons() || !(self.placed() && self.up.upgrade().is_some_and(|inner| inner.has_room())))
    }

    fn is_used(&self) {
        self.used_by_hand.set((Instant::now(), true));
    }

    /// The person opened it, or looked at what an agent left. All others are pages of agents.
    pub fn is_persons(&self) -> bool {
        self.profile == Profile::Mine || self.used_by_hand.get().1 && !self.lent()
    }

    /// `programs`: one for each page there is. Those that share one weigh as much as it does together. The engine of Windows has
    /// done that sum already.
    fn stands(&self, programs: &[i32], now: Instant) -> Slept {
        let since = self.asleep.get();
        let asleep = since.map(|at| now.saturating_duration_since(at)).unwrap_or_default();
        let share = programs.iter().filter(|it| Some(**it) == self.program()).count() as u64;
        Slept {
            used: if self.placed() && (self.in_sight() || self.up.upgrade().is_some_and(|inner| inner.front.get())) {
                now
            } else {
                self.used_by_hand.get().0
            },
            asleep: since.filter(|_| self.may_be_put_away()),
            // Each window counts its tabs for itself.
            tab: self.tab.get().map(|tab| (self.up.0.borrow().as_ptr() as usize, tab)),
            weighs: rests::weight(self.weighs(), asleep).map(|it| it / share.max(1)),
            stays: self.pinned.get() || self.placed(),
            did: self.did.get(),
            aside: self.aside.get(),
        }
    }

    pub fn sleeps(&self) {
        self.asleep.set(Some(Instant::now()));
        self.tell(News::Asleep(true));
        if let Some(inner) = self.up.upgrade() {
            inner.eyes(self);
            if self.loads_again() {
                inner.timer(self.id, Timer::LongRest, LOOKS_AGAIN);
            }
            inner.slept();
        }
    }

    pub fn hangs(&self, on: bool) {
        if self.hung.replace(on) != on {
            self.tell(News::Hangs(on));
        }
    }

    /// Ends the program of a page that hangs, and it loads again. The person wants that, so it is no death of its own.
    fn lets_go(self: &Rc<Self>) {
        self.hangs(false);
        self.deaths.borrow_mut().clear();
        self.ends();
    }

    /// Its program ended. It comes back by itself, but not again and again.
    pub fn comes_back(self: &Rc<Self>, words: &str) {
        self.hangs(false);
        let now = Instant::now();
        let back = {
            let mut deaths = self.deaths.borrow_mut();
            deaths.retain(|at| now - *at < Duration::from_secs(60));
            deaths.push(now);
            deaths.len() < DEATHS
        };
        self.tell(News::Died { words: words.into(), back });
        if back {
            self.reload();
        }
    }

    pub fn runs(&self, run: u64) -> bool {
        self.asked.borrow().as_ref().is_some_and(|(r, _)| *r == run)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Both files are there, so only the way the second link is written can be the reason: it names another computer.
    #[test]
    fn a_link_to_another_computer_is_not_beside_a_page() {
        let room = tempfile::tempdir().expect("a folder");
        std::fs::write(room.path().join("a.png"), "").expect("a file");
        let far = if cfg!(windows) {
            "//nobody.invalid/a.png".to_owned()
        } else {
            format!("/{}/a.png", room.path().display())
        };
        for (name, to) in [("near.png", "a.png"), ("far.png", &*far)] {
            std::os::unix::fs::symlink(to, room.path().join(name)).expect("a name for it");
        }
        assert!(lies_in(&room.path().join("near.png"), room.path()));
        assert!(!lies_in(&room.path().join("far.png"), room.path()));
    }
}
