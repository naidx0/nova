//! How long a page took to come, and what that was waited for. Of the page only the name of its site is in it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Looked at so often once the page says that it is there: many go on for long behind that.
pub const LOOKS: Duration = Duration::from_millis(500);
/// Nothing on its way and little work for so long: it is whole.
const QUIET: Duration = Duration::from_millis(1_500);
/// Who never rests is a page that plays or counts, and was whole when it said so.
const LONGEST: Duration = Duration::from_mins(1);
/// Who keeps a request open for so long waits for news there, and not for a part of the page.
const NEWS: Duration = Duration::from_secs(20);
/// It works when its program takes more than this part of one core.
const WORKS: f64 = 0.4;

/// In the page's own words: thousandths of a second from the beginning of its document on.
pub const FIRST_SEEN: &str = "performance.getEntriesByName('first-contentful-paint')[0]?.startTime ?? null";

/// How one load went. All times are from the press on.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    /// `outlook.example`, and nothing behind it.
    pub site: String,
    /// The program that draws the page had to be started for it.
    pub cold: bool,
    /// That program was there and began.
    pub engine: Duration,
    /// The first word of the site.
    pub answer: Option<Duration>,
    /// The first thing one could see.
    pub seen: Option<Duration>,
    pub whole: Duration,
    /// Where the time went. Together they are `whole`.
    pub spent: Spent,
    pub requests: u32,
    /// As far as the site says how much it sends.
    pub bytes: u64,
    /// How much of what it can do this computer did meanwhile, by whomever: 1 is all.
    pub busy: Option<f32>,
    /// It was given up on the way and never came. `whole` is until then.
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    /// Until the engine began.
    pub nova: Duration,
    /// Something was on its way and the page had nothing to do.
    pub net: Duration,
    /// The page's own programs, and what it waited for by itself.
    pub page: Duration,
    /// The page asked something, and nobody had answered.
    pub person: Duration,
}

/// What a program had used of the processor, in all its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Worked {
    pub program: u32,
    pub time: Duration,
}

/// What the programs that drew the page have worked since it began. A page that goes on to another site gets another one.
#[derive(Debug, Default)]
struct Work {
    first: Option<Worked>,
    last: Worked,
    before: Duration,
    looked: Option<Instant>,
}

impl Work {
    fn until(&mut self, it: Worked, now: Instant) -> Duration {
        let since = self.looked.replace(now).map_or(Duration::ZERO, |then| now - then);
        let first = self.first.get_or_insert(it);
        if it.program != first.program || it.time < self.last.time {
            self.before += self.last.time - first.time;
            // It may have drawn another page before, and has not worked longer for this one than nobody looked.
            *first = Worked { time: it.time.saturating_sub(since), ..it };
        }
        self.last = it;
        self.before + (it.time - first.time)
    }
}

/// A load on its way.
#[derive(Debug)]
pub struct Loading {
    cold: bool,
    pressed: Instant,
    engine: Option<Instant>,
    /// The document that is there now began. A site can send one on by itself.
    document: Option<Instant>,
    /// The person did something in the page meanwhile: what begins after that is theirs, and no part of this one.
    pub touched: bool,
    site: Option<String>,
    /// How much this computer did and could do until then.
    pub could: Option<[u64; 2]>,
    answer: Option<Instant>,
    /// Since when something is on its way, or a question stands there, and how long that was before.
    flies: Span,
    asks: Span,
    out: HashMap<u64, Instant>,
    requests: u32,
    bytes: u64,
    work: Work,
    pub said: Option<Said>,
}

/// The page said that it is there.
#[derive(Debug)]
pub struct Said {
    at: Instant,
    /// When it was looked at last, and what its program had used then.
    looked: Instant,
    used: Duration,
    /// It did something until here.
    end: Instant,
    end_used: Duration,
    flies: Duration,
    asks: Duration,
}

#[derive(Debug, Default)]
struct Span {
    since: Option<Instant>,
    all: Duration,
}

impl Span {
    fn is(&mut self, on: bool, now: Instant) {
        match self.since {
            None if on => self.since = Some(now),
            Some(since) if !on => (self.since, self.all) = (None, self.all + (now - since)),
            _ => {}
        }
    }

    fn until(&self, now: Instant) -> Duration {
        self.all + self.since.map_or(Duration::ZERO, |it| now - it)
    }
}

impl Loading {
    /// `could`: what this computer did since it was started, and what it could have done.
    pub fn new(cold: bool, could: Option<[u64; 2]>, now: Instant) -> Self {
        Self {
            cold,
            pressed: now,
            engine: None,
            document: None,
            touched: false,
            site: None,
            could,
            answer: None,
            flies: Span::default(),
            asks: Span::default(),
            out: HashMap::new(),
            requests: 0,
            bytes: 0,
            work: Work::default(),
            said: None,
        }
    }

    /// Whether a document that begins now belongs to it: the site itself sends one on until it is whole.
    pub fn goes_on(&self, now: Instant) -> bool {
        !self.touched && now - self.pressed < LONGEST
    }

    pub fn begins(&mut self, now: Instant) {
        self.engine.get_or_insert(now);
        self.document = Some(now);
        self.said = None;
    }

    pub fn works(&mut self, it: Worked, now: Instant) {
        self.work.until(it, now);
    }

    pub fn sends(&mut self, id: u64, now: Instant) {
        if self.touched {
            return;
        }
        if self.out.insert(id, now).is_none() {
            self.requests += 1;
        }
        self.flies.is(true, now);
    }

    pub fn answers(&mut self, bytes: u64, now: Instant) {
        self.answer.get_or_insert(now);
        self.bytes += bytes;
    }

    pub fn ends(&mut self, id: u64, now: Instant) {
        if self.out.remove(&id).is_none() {
            return;
        }
        if self.out.is_empty() {
            self.flies.is(false, now);
        }
        if let Some(said) = &mut self.said {
            (said.end, said.end_used) = (now, said.used);
            (said.flies, said.asks) = (self.flies.until(now), self.asks.until(now));
        }
    }

    /// A question of the page stands there, or not any more.
    pub fn asks(&mut self, on: bool, now: Instant) {
        self.asks.is(on, now);
    }

    /// The page says that it is there.
    pub fn says(&mut self, site: Option<String>, it: Worked, now: Instant) {
        let used = self.work.until(it, now);
        self.site = site;
        self.said.get_or_insert(Said {
            at: now,
            looked: now,
            used,
            end: now,
            end_used: used,
            flies: self.flies.until(now),
            asks: self.asks.until(now),
        });
    }

    /// Every `LOOKS` from then on. True: it is whole, or never will be.
    pub fn rests(&mut self, it: Worked, now: Instant) -> bool {
        let used = self.work.until(it, now);
        let Some(said) = &mut self.said else { return false };
        let share = used.saturating_sub(said.used).as_secs_f64() / (now - said.looked).as_secs_f64().max(0.001);
        (said.looked, said.used) = (now, used);
        if share > WORKS && !self.touched {
            (said.end, said.end_used) = (now, used);
            (said.flies, said.asks) = (self.flies.until(now), self.asks.until(now));
        }
        let waits = self.out.values().any(|since| now - *since < NEWS);
        !waits && now - said.end >= QUIET || now - said.at >= LONGEST
    }

    /// `seen`: from its beginning on, as the engine says it. None: it never came.
    pub fn whole(self, seen: Option<Duration>, busy: Option<f32>) -> Option<Load> {
        let (said, site) = (self.said?, self.site?);
        // One that never rests has no end, and was there when it said so.
        let restless = said.looked - said.at >= LONGEST;
        let end = if restless { said.at } else { said.end };
        let whole = end - self.pressed;
        let engine = self.engine.map_or(whole, |it| it - self.pressed);
        // Who works does not wait, though something is on its way: what the page did not work it waited.
        let person = said.asks.min(whole - engine);
        let rest = whole - engine - person;
        let worked = said.end_used.min(rest);
        let net = said.flies.min(rest - worked);
        Some(Load {
            site,
            cold: self.cold,
            engine,
            answer: self.answer.map(|it| it - self.pressed),
            seen: seen.zip(self.document).map(|(it, document)| document - self.pressed + it),
            whole,
            spent: Spent { nova: engine, net, page: rest - net, person },
            requests: self.requests,
            bytes: self.bytes,
            busy,
            cancelled: false,
        })
    }

    #[cfg(target_os = "macos")]
    pub fn cancelled(self, site: String, now: Instant) -> Load {
        let whole = now - self.pressed;
        let engine = self.engine.map_or(whole, |it| it - self.pressed);
        Load {
            site,
            cold: self.cold,
            engine,
            answer: self.answer.map(|it| it - self.pressed),
            seen: None,
            whole,
            spent: Spent { nova: engine, net: whole - engine, ..Spent::default() },
            requests: self.requests,
            bytes: self.bytes,
            busy: None,
            cancelled: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// What one program has worked by then.
    const fn worked(n: u64) -> Worked {
        Worked { program: 1, time: ms(n) }
    }

    fn mail() -> Option<String> {
        Some("mail.example".into())
    }

    /// The site answers after 0.7 s, and the program of the page had worked 0.5 s before.
    fn begins(start: Instant) -> Loading {
        let at = |n: u64| start + ms(n);
        let mut it = Loading::new(true, None, start);
        it.begins(at(300));
        it.works(worked(500), at(300));
        it.sends(1, at(300));
        it.answers(1_000, at(700));
        it.ends(1, at(800));
        it
    }

    /// It is there at `n`, has used so much by then, and nothing comes after it.
    fn ends(mut it: Loading, start: Instant, n: u64, used: u64) -> Load {
        it.says(mail(), worked(used), start + ms(n));
        assert!(!it.rests(worked(used), start + ms(n + 500)));
        assert!(it.rests(worked(used), start + ms(n + 1_500)));
        it.whole(None, None).unwrap()
    }

    #[test]
    fn it_says_what_was_waited_for() {
        let start = Instant::now();
        let at = |n: u64| start + ms(n);
        // A page that works long, while something is on its way nearly all the time.
        let mut busy = begins(start);
        busy.sends(2, at(900));
        busy.sends(3, at(1_000));
        busy.ends(2, at(5_000));
        busy.answers(2_000_000, at(5_000));
        busy.ends(3, at(14_000));
        let it = ends(busy, start, 14_800, 11_700);
        assert_eq!(it.spent, Spent { nova: ms(300), net: ms(3_300), page: ms(11_200), person: ms(0) });
        assert_eq!((it.engine, it.answer, it.whole), (ms(300), Some(ms(700)), ms(14_800)));
        assert_eq!((it.requests, it.bytes, it.cold), (3, 2_001_000, true));
        // The net is slow and the page does nothing.
        let mut slow = begins(start);
        slow.sends(2, at(800));
        slow.ends(2, at(10_000));
        let it = ends(slow, start, 10_000, 700);
        assert_eq!(it.spent, Spent { nova: ms(300), net: ms(9_500), page: ms(200), person: ms(0) });
        // It asks for the camera, and nobody looks.
        let mut asks = begins(start);
        asks.asks(true, at(1_000));
        asks.asks(false, at(9_000));
        let it = ends(asks, start, 9_500, 600).spent;
        assert_eq!(it, Spent { nova: ms(300), net: ms(500), page: ms(700), person: ms(8_000) });
        assert_eq!(it.nova + it.net + it.page + it.person, ms(9_500));
        assert_eq!(Loading::new(true, None, start).whole(None, None), None, "it never came");
    }

    /// A mail program says after a second that it is there, and shows a sign for ten more.
    #[test]
    fn a_page_that_goes_on_behind_its_own_word_is_whole_when_it_rests() {
        let start = Instant::now();
        let at = |n: u64| start + ms(n);
        let mut it = begins(start);
        it.says(mail(), worked(600), at(1_000));
        // It works until 6 s, and then waits for the net until 11 s.
        for n in 1..=10 {
            assert!(!it.rests(worked(600 + n * 500), at(1_000 + n * 500)));
        }
        it.sends(2, at(6_000));
        for n in 1..=10 {
            assert!(!it.rests(worked(5_600), at(6_000 + n * 500)), "{n}");
        }
        it.ends(2, at(11_000));
        assert!(!it.rests(worked(5_600), at(11_500)));
        assert!(it.rests(worked(5_600), at(12_500)));
        let it = it.whole(Some(ms(200)), Some(0.9)).unwrap();
        assert_eq!((it.whole, it.seen), (ms(11_000), Some(ms(500))));
        assert_eq!(it.spent, Spent { nova: ms(300), net: ms(5_500), page: ms(5_200), person: ms(0) });
        // One that plays without an end was there when it said so.
        let mut plays = begins(start);
        plays.says(mail(), worked(600), at(1_000));
        let mut n = 0;
        while !plays.rests(worked(600 + n * 500), at(1_500 + n * 500)) {
            n += 1;
        }
        assert_eq!(plays.whole(None, None).unwrap().whole, ms(1_000));
    }

    /// A mail program sends one to its door and from there on, each with a program of its own. For who waits it is one load.
    #[test]
    fn a_site_that_sends_one_on_is_one_load_until_the_person_does_something() {
        let start = Instant::now();
        let at = |n: u64| start + ms(n);
        let mut it = begins(start);
        it.says(Some("door.example".into()), worked(700), at(1_000));
        assert!(it.goes_on(at(1_200)));
        it.begins(at(1_200));
        it.sends(2, at(1_200));
        // The next program drew something else long before.
        it.says(mail(), Worked { program: 2, time: ms(90_000) }, at(3_000));
        it.ends(2, at(4_000));
        assert!(it.rests(Worked { program: 2, time: ms(90_100) }, at(5_600)));
        it.touched = true;
        assert!(!it.goes_on(at(5_700)));
        let it = it.whole(Some(ms(300)), None).unwrap();
        assert_eq!((&*it.site, it.whole, it.engine, it.seen), ("mail.example", ms(4_000), ms(300), Some(ms(1_500))));
        assert_eq!(it.spent.page + it.spent.net, ms(3_700));
        assert!(it.spent.page >= ms(1_900), "0.2 of the first and 1.7 or more of the second: {:?}", it.spent);
    }

    /// Who writes a letter there already does not wait, though each word is sent and drawn.
    #[test]
    fn what_the_person_does_in_a_page_is_no_part_of_its_load() {
        let start = Instant::now();
        let at = |n: u64| start + ms(n);
        let mut it = begins(start);
        it.sends(2, at(900));
        it.says(mail(), worked(600), at(1_000));
        it.touched = true;
        it.ends(2, at(2_000));
        for n in 0..3 {
            it.sends(10 + n, at(2_100 + n * 400));
            it.ends(10 + n, at(2_300 + n * 400));
        }
        assert!(it.rests(worked(2_600), at(3_500)));
        let it = it.whole(None, None).unwrap();
        assert_eq!((it.whole, it.requests), (ms(2_000), 2));
    }

    /// A request that stays open for news holds nothing up, and one that is only slow does.
    #[test]
    fn a_line_for_news_is_not_waited_for() {
        let start = Instant::now();
        let at = |n: u64| start + ms(n);
        let mut it = begins(start);
        it.sends(2, at(900));
        it.says(mail(), worked(600), at(1_000));
        assert!(!it.rests(worked(600), at(20_000)), "it may still come");
        assert!(it.rests(worked(600), at(21_000)));
        assert_eq!(it.whole(None, None).unwrap().whole, ms(1_000));
    }
}
