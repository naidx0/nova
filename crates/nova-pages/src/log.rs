//! What a page does: what it asks for, what went wrong in it, what it wanted of the person. The last lines of it, in
//! memory, gone with the page. Never what stands in a cookie, a header, a body or a field.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::signs::Way;
use crate::site_of;
use crate::times::Loading;

/// So many lines a page keeps.
const MOST: usize = 200;
/// So many an agent gets at once, the newest.
const TOLD: usize = 60;
/// So many other sites of one page are counted.
const SITES: usize = 200;
const LONG: usize = 200;
/// What stands behind these is a key to something, on this computer too.
const KEYS: [&str; 9] = ["token", "code", "session", "secret", "password", "key", "sig", "auth", "state"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Page,
    Frame,
    Script,
    Style,
    Picture,
    Font,
    Media,
    Fetch,
    Beacon,
    Other,
}

impl Sort {
    fn word(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Frame => "frame",
            Self::Script => "script",
            Self::Style => "style",
            Self::Picture => "picture",
            Self::Font => "font",
            Self::Media => "media",
            Self::Fetch => "fetch",
            Self::Beacon => "beacon",
            Self::Other => "file",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The engine's number for it.
    id: u64,
    sort: Sort,
    method: String,
    address: String,
    /// Where it was sent on from.
    from: Option<String>,
    status: Option<u16>,
    size: Option<u64>,
    cached: bool,
    /// It is over, and nobody measured it.
    listed: bool,
    began: Instant,
    took: Option<Duration>,
    /// Why nothing came.
    trouble: Option<String>,
}

impl Request {
    fn failed(&self) -> bool {
        self.trouble.is_some() || self.status.is_some_and(|it| it >= 400)
    }

    fn words(&self) -> String {
        let how = match (&self.trouble, self.status) {
            (Some(_), _) => "failed".to_owned(),
            (None, Some(status)) => status.to_string(),
            (None, None) if self.listed || self.took.is_some() => "done".into(),
            (None, None) => "waits".into(),
        };
        let mut words = format!("{how} {}", self.sort.word());
        if self.method != "GET" {
            words += &format!(" {}", self.method);
        }
        words += &format!(" {}", self.address);
        if let Some(from) = &self.from {
            words += &format!(" (sent on from {from})");
        }
        if let Some(took) = self.took {
            words += &format!(", {} ms", took.as_millis());
        }
        if self.cached {
            words += ", kept from before";
        } else if let Some(size) = self.size {
            words += &format!(", {}", weight(size));
        }
        if let Some(why) = &self.trouble {
            words += &format!(": {why}");
        }
        words
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Request(Request),
    /// A script threw it, and where.
    Error {
        words: String,
        at: String,
    },
    /// The page, Nova or the engine did not let this through, and why.
    Blocked {
        what: String,
        why: String,
    },
    /// It wanted something of the person, and what came of it.
    Asked {
        what: String,
        said: String,
    },
    /// Only a page of this computer.
    Console(String),
}

impl What {
    fn wrong(&self) -> bool {
        if let Self::Request(it) = self { it.failed() } else { true }
    }

    fn words(&self) -> String {
        match self {
            Self::Request(it) => it.words(),
            Self::Error { words, at } if at.is_empty() => format!("error {words}"),
            Self::Error { words, at } => format!("error {words} ({at})"),
            Self::Blocked { what, why } => format!("blocked {what}: {why}"),
            Self::Asked { what, said } => format!("asked {what}: {said}"),
            Self::Console(words) => format!("console {words}"),
        }
    }
}

/// What a page does now, for the person who has it in front of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doing {
    /// The sites of others that it talks to and how often, the most first.
    pub talks: Vec<(String, u32)>,
    /// What did not get through, why, and how often, the newest first.
    pub kept_out: Vec<(String, String, u32)>,
    /// Whether the engine tells of every request. If not, nobody knows with whom it talks.
    pub hears: bool,
}

struct Entry {
    /// When it was new, counted.
    born: u64,
    /// When it became other.
    at: u64,
    times: u32,
    what: What,
}

/// A request that is open for longer is a line that the site keeps.
#[cfg(target_os = "macos")]
const STAYS_OPEN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Log {
    entries: VecDeque<Entry>,
    last: u64,
    /// Where the document begins that the page shows.
    document: u64,
    /// What the agent that has the page may know begins here.
    from: u64,
    /// So far it was told.
    told: u64,
    /// The engine tells of every request.
    pub hears: bool,
    /// Whose document it is, and whom that asked since it began. The lines of a page that asks much are gone long before.
    own: Option<String>,
    talks: Vec<(String, u32)>,
    /// What the server answered for the document, by the number of its request. Its line is gone long before the page is.
    came: Option<(u64, String, Option<u16>)>,
    /// Whether it came by a door where one signs in.
    pub way: Way,
    /// How the load goes that is on its way.
    pub load: Option<Loading>,
}

impl Log {
    fn notes(&mut self, what: What) {
        self.last += 1;
        if let Some(it) = self.entries.back_mut().filter(|it| it.what == what) {
            (it.at, it.times) = (self.last, it.times + 1);
            return;
        }
        if self.entries.len() == MOST {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry { born: self.last, at: self.last, times: 1, what });
    }

    pub fn sends(&mut self, id: u64, sort: Sort, method: &str, address: &str) {
        if sort == Sort::Page {
            self.document = self.last;
            self.came = Some((id, address.into(), None));
            self.own = site_of(address);
            self.way.goes(address);
            self.talks.clear();
        } else if address.starts_with("data:") {
            // It stands in the page itself, and nobody is asked for it.
            return;
        } else {
            self.meets(address);
        }
        // What plays or counts goes on without an end, and nobody waits for it.
        if let Some(load) = self.load.as_mut().filter(|_| !matches!(sort, Sort::Media | Sort::Beacon)) {
            load.sends(id, Instant::now());
        }
        self.notes(What::Request(Request {
            id,
            sort,
            method: method.to_uppercase(),
            address: bare(address),
            from: None,
            status: None,
            size: None,
            cached: false,
            listed: false,
            began: Instant::now(),
            took: None,
            trouble: None,
        }));
    }

    /// One more request to whom this address belongs.
    fn meets(&mut self, address: &str) {
        let Some(site) = site_of(address).filter(|site| Some(site) != self.own.as_ref()) else { return };
        if let Some(it) = self.talks.iter_mut().find(|it| it.0 == site) {
            it.1 += 1;
        } else if self.talks.len() < SITES {
            self.talks.push((site, 1));
        }
    }

    pub fn doing(&self) -> Doing {
        let mut talks = self.talks.clone();
        talks.sort_by_key(|it| std::cmp::Reverse(it.1));
        let blocked = self.entries.iter().rev().filter(|it| it.born > self.document);
        let blocked = blocked.filter_map(|it| match &it.what {
            What::Blocked { what, why } => Some((what.clone(), why.clone(), it.times)),
            _ => None,
        });
        Doing { talks, kept_out: blocked.collect(), hears: self.hears }
    }

    /// From the page's own list, which knows less.
    pub fn lists(&mut self, kind: &str, address: &str, status: Option<u16>) {
        let sort = match kind {
            "script" => Sort::Script,
            "link" | "css" => Sort::Style,
            "img" | "image" => Sort::Picture,
            "iframe" => Sort::Frame,
            "fetch" | "xmlhttprequest" => Sort::Fetch,
            "beacon" => Sort::Beacon,
            _ => Sort::Other,
        };
        let id = self.last + 1;
        self.sends(id, sort, "GET", address);
        self.request(id, |it| (it.status, it.listed) = (status, true));
        // It was over before the page told of it.
        self.load.iter_mut().for_each(|load| load.ends(id, Instant::now()));
    }

    fn request(&mut self, id: u64, does: impl FnOnce(&mut Request)) {
        let its = |it: &Entry| matches!(&it.what, What::Request(one) if one.id == id);
        if let Some(entry) = self.entries.iter_mut().rev().find(|it| its(it))
            && let What::Request(it) = &mut entry.what
        {
            self.last += 1;
            entry.at = self.last;
            does(it);
        }
    }

    pub fn moves(&mut self, id: u64, address: &str) {
        let mut page = false;
        self.request(id, |it| {
            page = it.sort == Sort::Page;
            let was = std::mem::replace(&mut it.address, bare(address));
            it.from.get_or_insert(was);
        });
        if page {
            self.came = Some((id, address.into(), None));
            self.own = site_of(address);
            self.way.goes(address);
        } else {
            self.meets(address);
        }
    }

    pub fn answers(&mut self, id: u64, status: Option<u16>, size: Option<u64>, cached: bool) {
        self.request(id, |it| (it.status, it.size, it.cached) = (status, size, cached));
        self.came.iter_mut().filter(|it| it.0 == id).for_each(|it| it.2 = status);
        let bytes = size.filter(|_| !cached).unwrap_or_default();
        self.load.iter_mut().for_each(|load| load.answers(bytes, Instant::now()));
    }

    /// What the server answered for this address. Nothing: nobody asked it, as when a page goes on by itself without a load.
    pub fn status(&self, address: &str) -> Option<u16> {
        let place = |it: &str| it.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').to_owned();
        self.came.as_ref().filter(|it| place(&it.1) == place(address))?.2
    }

    /// `trouble`: why it did not come.
    pub fn ends(&mut self, id: u64, trouble: Option<&str>) {
        self.load.iter_mut().for_each(|load| load.ends(id, Instant::now()));
        self.request(id, |it| {
            it.took = Some(it.began.elapsed());
            it.trouble = trouble.map(plain);
        });
    }

    /// The document that is there asked for something and has no whole answer yet. What stays open for long is a line that a
    /// site keeps, and what plays, counts or is only looked at does not hold it up.
    #[cfg(target_os = "macos")]
    pub fn waits(&self) -> bool {
        self.entries.iter().rev().take_while(|it| it.born > self.document).any(|it| match &it.what {
            What::Request(it) => {
                let held_up = !matches!(it.sort, Sort::Media | Sort::Beacon | Sort::Picture);
                held_up && !it.listed && it.took.is_none() && it.began.elapsed() < STAYS_OPEN
            }
            _ => false,
        })
    }

    pub fn errs(&mut self, words: &str, at: &str) {
        self.notes(What::Error { words: plain(words), at: place(at) });
    }

    pub fn blocks(&mut self, what: &str, why: &str) {
        self.notes(What::Blocked { what: bare(what), why: plain(why) });
    }

    /// What `log.js` says.
    pub fn hears_of(&mut self, said: &Value) {
        let its = |name: &str| said[name].as_str();
        match (its("error"), its("blocked"), its("console")) {
            (Some(words), ..) => self.errs(words, its("at").unwrap_or_default()),
            (_, Some(what), _) => self.blocks(what, its("why").unwrap_or_default()),
            (_, _, Some(words)) => self.writes(words),
            _ => {}
        }
    }

    pub fn asks(&mut self, what: &str, said: &str) {
        self.notes(What::Asked { what: what.into(), said: said.into() });
    }

    pub fn writes(&mut self, words: &str) {
        self.notes(What::Console(cut(words)));
    }

    /// Another one has the page now. What was there before the document that it shows is not theirs to know.
    pub fn is_given(&mut self) {
        (self.from, self.told) = (self.document, self.document);
    }

    /// The newest first: what is new since the last time, and with `all` everything since the page is theirs.
    pub fn tells(&mut self, all: bool) -> String {
        let since = if all { self.from } else { self.told };
        self.told = self.last;
        // One of before that comes to its end only now is as little theirs.
        let new: Vec<_> = self.entries.iter().filter(|it| it.at > since && it.born > self.from).collect();
        let when = if all { "in all" } else { "since you last looked" };
        if new.is_empty() {
            return format!("Nothing {when}.");
        }
        let requests = new.iter().filter(|it| matches!(it.what, What::Request(_))).count();
        let failed = new.iter().filter(|it| matches!(&it.what, What::Request(it) if it.failed())).count();
        let errors: u32 = new.iter().filter(|it| matches!(it.what, What::Error { .. })).map(|it| it.times).sum();
        let mut text =
            format!("{} {when}, {failed} failed, {}", many(requests, "request"), many(errors as usize, "error"));
        let shown: Vec<_> = new.iter().rev().filter(|it| all || it.what.wrong()).collect();
        for it in shown.iter().take(TOLD) {
            text += &format!("\n{}", it.what.words());
            if it.times > 1 {
                text += &format!(", {} times", it.times);
            }
        }
        if shown.len() > TOLD {
            text += &format!("\n({} older ones are left out)", shown.len() - TOLD);
        }
        text
    }
}

fn many(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn weight(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

fn cut(words: &str) -> String {
    let words = crate::look::one_line(words);
    match words.char_indices().nth(LONG) {
        Some((at, _)) => format!("{}...", &words[..at]),
        None => words,
    }
}

/// Words of a page or of the engine. An address in them says no more than one that stands alone.
fn plain(words: &str) -> String {
    let one = |word: &str| {
        let from = ["http://", "https://", "ws://", "wss://"].iter().filter_map(|it| word.find(it)).min();
        from.map_or_else(|| word.to_owned(), |at| format!("{}{}", &word[..at], bare(&word[at..])))
    };
    cut(&words.split_whitespace().map(one).collect::<Vec<_>>().join(" "))
}

/// `https://shop.example/js/app.js?v=3:12` is `app.js:12`.
fn place(at: &str) -> String {
    let (file, line) = at.rsplit_once(':').unwrap_or((at, ""));
    let file = file.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let name = file.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || line.is_empty() { cut(name) } else { format!("{}:{line}", cut(name)) }
}

/// Whether it is a page of this computer, which somebody builds here.
pub fn is_here(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once("://") else { return false };
    let host = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default();
    let name = if host.starts_with('[') { host.split(']').next() } else { host.split(':').next() }.unwrap_or_default();
    let four = || name.parse::<std::net::Ipv4Addr>().is_ok_and(|it| it.is_loopback());
    scheme == "file" || matches!(name, "localhost" | "[::1") || name.ends_with(".localhost") || four()
}

/// An address without what somebody was told in it: of `?q=boats` only `q` stays. On this computer all of it stays but keys.
pub fn bare(address: &str) -> String {
    let scheme = |it: &str| it.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.:".contains(&c));
    let Some((scheme, rest)) = address.split_once("://").filter(|it| scheme(it.0)) else {
        return address.split([':', ',', ';']).next().unwrap_or_default().chars().take(LONG).collect::<String>();
    };
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').map_or((rest, None), |(path, query)| (path, Some(query)));
    let host = path.find(['/', '\\']).unwrap_or(path.len());
    let path = &path[path[..host].rfind('@').map_or(0, |at| at + 1)..];
    let here = is_here(address);
    // Whoever has the link behind a letter "Your new password" has the account. Such a word stands in the path.
    let key = |part: &str| {
        let has = |what: fn(&char) -> bool| part.chars().any(|it| what(&it));
        let long =
            part.len() >= 20 && !part.contains('.') && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic);
        long || part.starts_with("eyJ")
    };
    let part = |(at, part): (usize, &'_ str)| if at > 0 && !here && key(part) { "…".into() } else { part.to_owned() };
    let path = path.split('/').enumerate().map(part).collect::<Vec<_>>().join("/");
    let mut address_is = cut(&format!("{scheme}://{path}"));
    if let Some(query) = query.filter(|it| !it.is_empty()) {
        let one = |part: &str| {
            let name = part.split('=').next().unwrap_or_default();
            let key = KEYS.iter().any(|key| name.to_lowercase().contains(key));
            match part.contains('=') && name.len() <= 32 {
                _ if here && !key => part.to_owned(),
                true => format!("{name}=…"),
                false => "…".into(),
            }
        };
        let parts: Vec<_> = query.split('&').collect();
        let mut shown: Vec<_> = parts.iter().take(8).map(|it| one(it)).collect();
        if parts.len() > 8 {
            shown.push("…".into());
        }
        address_is += &cut(&format!("?{}", shown.join("&")));
    }
    address_is
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_page_waits_for_what_it_asked_and_not_for_a_line_that_stays_open() {
        let mut log = Log::default();
        log.sends(1, Sort::Page, "GET", "https://shop.example/");
        log.ends(1, None);
        assert!(!log.waits());
        for sort in [Sort::Media, Sort::Beacon, Sort::Picture] {
            log.sends(2, sort, "GET", "https://shop.example/a");
        }
        assert!(!log.waits(), "nobody is held up by that");
        log.sends(3, Sort::Fetch, "GET", "https://shop.example/list");
        assert!(log.waits());
        log.ends(3, None);
        assert!(!log.waits());
        log.sends(4, Sort::Fetch, "GET", "https://shop.example/line");
        log.request(4, |it| it.began = it.began.checked_sub(STAYS_OPEN).expect("a clock that runs for a minute"));
        assert!(!log.waits());
        log.sends(5, Sort::Fetch, "GET", "https://shop.example/list");
        log.sends(6, Sort::Page, "GET", "https://shop.example/next");
        log.ends(6, None);
        assert!(!log.waits(), "that was the document before");
    }

    #[test]
    fn an_address_in_the_log_says_where_and_never_what_was_told_there() {
        for (address, is) in [
            ("https://shop.example/find?q=red+boats&page=2#top", "https://shop.example/find?q=…&page=…"),
            ("https://ada:word@shop.example/a@b", "https://shop.example/a@b"),
            ("https://shop.example/?c2VjcmV0", "https://shop.example/?…"),
            ("https://shop.example/?0123456789012345678901234567890123=1", "https://shop.example/?…"),
            ("https://shop.example/", "https://shop.example/"),
            ("https://shop.example/new/3f9a77c1d2e84b60aa51/word", "https://shop.example/new/…/word"),
            ("https://shop.example/in/eyJhbGciOi.eyJzdWIi.c2ln", "https://shop.example/in/…"),
            ("https://shop.example/js/3f9a77c1d2e84b60aa51.js", "https://shop.example/js/3f9a77c1d2e84b60aa51.js"),
            ("http://localhost:3000/new/3f9a77c1d2e84b60aa51", "http://localhost:3000/new/3f9a77c1d2e84b60aa51"),
            ("http://localhost:3000/api?id=7&token=abc", "http://localhost:3000/api?id=7&token=…"),
            ("http://127.0.0.1:3000/back?code=abc&at=1", "http://127.0.0.1:3000/back?code=…&at=1"),
            ("http://localhost.evil.example/?id=7", "http://localhost.evil.example/?id=…"),
            ("http://127.evil.example/?id=7", "http://127.evil.example/?id=…"),
            ("data:text/html,<p>secret", "data"),
            ("data:text/html,<a href=https://shop.example/>secret", "data"),
            ("blob:https://shop.example/0b1c", "blob:https://shop.example/0b1c"),
        ] {
            assert_eq!(bare(address), is, "{address}");
        }
        assert_eq!(
            plain("No answer from https://a.example/x?q=boats now"),
            "No answer from https://a.example/x?q=… now"
        );
    }

    #[test]
    fn an_agent_hears_what_broke_since_it_last_looked_and_all_when_it_asks() {
        let mut log = Log::default();
        // Before the page was theirs.
        log.sends(1, Sort::Page, "GET", "https://mail.example/letters");
        log.errs("theirs", "");
        log.sends(9, Sort::Fetch, "GET", "https://mail.example/news");
        log.sends(2, Sort::Page, "GET", "https://shop.example/");
        log.is_given();
        // What the person's page still waited for comes only now.
        log.ends(9, Some("the site does not answer"));
        log.answers(2, Some(200), Some(5_120), false);
        log.ends(2, None);
        log.sends(3, Sort::Fetch, "post", "https://shop.example/cart?id=7");
        assert_eq!(log.tells(false), "2 requests since you last looked, 0 failed, 0 errors");
        assert_eq!(log.tells(false), "Nothing since you last looked.");
        // One that was on its way then has come to its end.
        log.answers(3, Some(500), None, false);
        log.ends(3, None);
        for _ in 0..3 {
            log.errs("x is not a function", "https://shop.example/js/app.js?v=3:12");
        }
        log.sends(4, Sort::Script, "GET", "https://cdn.example/a.js");
        log.moves(4, "https://gone.example/a.js");
        log.ends(4, Some("there is no site by that name"));
        let new = log.tells(false);
        let lines: Vec<_> = new.lines().collect();
        assert_eq!(lines[0], "2 requests since you last looked, 2 failed, 3 errors");
        assert!(
            lines[1].starts_with("failed script https://gone.example/a.js (sent on from https://cdn.example/a.js), ")
        );
        assert!(lines[1].ends_with(": there is no site by that name"), "the newest first: {new}");
        assert_eq!(lines[2], "error x is not a function (app.js:12), 3 times");
        assert!(lines[3].starts_with("500 fetch POST https://shop.example/cart?id=…, "), "{new}");
        let all = log.tells(true);
        assert!(all.contains("200 page https://shop.example/, ") && all.contains(", 5 KB"), "{all}");
        assert!(!all.contains("mail.example") && !all.contains("theirs"), "what the person did there before: {all}");
    }

    #[test]
    fn a_page_that_never_stops_keeps_its_last_lines() {
        let mut log = Log::default();
        for id in 0..2_000 {
            log.sends(id, Sort::Picture, "GET", &format!("https://shop.example/{id}.png"));
        }
        assert_eq!(log.entries.len(), MOST);
        log.sends(2_000, Sort::Picture, "GET", "data:image/png;base64,iVBORw0KGgo=");
        log.answers(3, Some(200), None, false);
        let all = log.tells(true);
        assert_eq!(all.lines().nth(1), Some("waits picture https://shop.example/1999.png"));
        assert!(all.ends_with("\n(140 older ones are left out)"), "{all}");
        assert!(all.len() < 12_000, "{}", all.len());
    }

    #[test]
    fn a_person_sees_whom_a_page_talks_to_and_what_was_kept_out_and_nothing_of_the_page_before() {
        let mut log = Log::default();
        log.sends(1, Sort::Page, "GET", "https://mail.example/");
        log.sends(2, Sort::Picture, "GET", "https://before.example/a.png");
        log.blocks("https://before.example/", "x");
        log.sends(3, Sort::Page, "GET", "http://news.example/");
        log.moves(3, "https://www.paper.example/");
        log.sends(4, Sort::Script, "GET", "https://cdn.paper.example/a.js");
        log.sends(5, Sort::Script, "GET", "https://one.ads.example/a.js");
        log.moves(5, "https://counts.example/a.js?who=ada");
        // More than there is room for lines, and all of them count.
        (10..510).for_each(|id| log.sends(id, Sort::Picture, "GET", "https://two.ads.example/b.png"));
        log.blocks("https://bank.example/?id=7", "the page's own rule img-src");
        log.blocks("https://bank.example/?id=8", "the page's own rule img-src");
        let doing = log.doing();
        assert_eq!(doing.talks, [("ads.example".to_owned(), 501), ("counts.example".to_owned(), 1)]);
        let kept_out = [("https://bank.example/?id=…".to_owned(), "the page's own rule img-src".to_owned(), 2)];
        assert_eq!(doing.kept_out, kept_out);
    }
}
