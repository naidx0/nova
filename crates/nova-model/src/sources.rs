//! What agents read on the web, as Nova itself wrote it down: which pages, what their servers answered, when, and which of
//! them say the same. An answer names them by number, and whoever reads it can look.

use crate::{Ms, site::is_near};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeSet, HashSet},
    fmt,
    ops::Range,
    sync::Arc,
};

/// Why nothing of a page can be a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unread {
    NotThere,
    SignIn,
    Payment,
    NoAnswer,
    NotAllowed,
    /// Of a later version.
    #[serde(other)]
    Other,
}

impl Unread {
    /// What the server answered comes first, however much stands on the page. Nothing: it gave the page.
    pub fn of(status: u16) -> Option<Self> {
        Some(match status {
            ..=399 => return None,
            404 | 410 => Self::NotThere,
            401 | 407 => Self::SignIn,
            402 => Self::Payment,
            403 | 429 | 451 => Self::NotAllowed,
            _ => Self::NoAnswer,
        })
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::NotThere => "Not found",
            Self::SignIn => "Sign-in required",
            Self::Payment => "Payment required",
            Self::NoAnswer => "Not responding",
            Self::NotAllowed => "Not allowed",
            Self::Other => "Couldn't be read",
        }
    }
}

/// What the window that has a page says of it when an agent read there.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// All of it. It can have a key in it, so it is only passed on.
    pub address: String,
    #[serde(default)]
    pub title: String,
    /// Nothing: nobody told, or nothing came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no: Option<Unread>,
    /// It was read with a sign-in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub signed: bool,
    /// The day that the page gives itself, as 2026-05-14.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dated: String,
    /// The address that the page names as the first one with this text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first: String,
    #[serde(default, skip_serializing_if = "Print::is_empty")]
    pub print: Print,
}

/// Without the address and the words of the page, so that they get into no log.
impl fmt::Debug for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seen").field("status", &self.status).field("no", &self.no).finish_non_exhaustive()
    }
}

/// One page of those that were read for a session.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Its number in the session, by which an answer names it. One that could not be read has one too: an answer can say so.
    #[serde(default, skip_serializing_if = "none")]
    pub n: u32,
    /// Without what can be a key: see `shown`.
    pub address: String,
    /// By this the same page is known again: a number of its whole address.
    #[serde(default)]
    pub is: String,
    #[serde(default)]
    pub title: String,
    /// When it was read last.
    pub at: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no: Option<Unread>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub signed: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dated: String,
    /// The computer on which it was read, when that is another one than the session's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// It has the text of the page with this number, and counts with that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same: Option<u32>,
    /// `is` of the page that this one names as the first with its text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first: String,
    /// For the engine that has it alone. Nobody else gets it.
    #[serde(default, skip_serializing_if = "Print::is_empty")]
    pub print: Print,
}

impl fmt::Debug for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut page = f.debug_struct("Page");
        page.field("n", &self.n).field("status", &self.status).field("no", &self.no).field("same", &self.same);
        page.finish_non_exhaustive()
    }
}

fn none(n: &u32) -> bool {
    *n == 0
}

impl Page {
    /// The number under which it counts.
    pub fn counts_as(&self) -> u32 {
        self.same.unwrap_or(self.n)
    }

    /// Whose page it is: `harbour.example`.
    pub fn host(&self) -> &str {
        host(&self.address)
    }

    /// The day that it is of, as far as it says so.
    pub fn day(&self) -> Option<&str> {
        Some(&*self.dated).filter(|it| !it.is_empty())
    }
}

/// What was read for an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Read {
    pub pages: Vec<Page>,
    /// Two and two that say the opposite, as the agent found.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub against: Vec<[u32; 2]>,
    /// The numbers that the answer names: see `names_one`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<u32>,
    /// These are only in it because the answer names them: they were read for an earlier one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<u32>,
    /// What the agent looked up with a tool of its own. Nova did not see what came.
    #[serde(skip_serializing_if = "own_none")]
    pub own: Own,
    /// The answer says under itself where it comes from. The end of its turn decides that once, by what was done. Not so in
    /// what was kept before that was asked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stands: bool,
}

/// Lookups past Nova.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub many: u32,
    /// Its words or addresses, at most a few.
    pub what: Vec<String>,
}

impl fmt::Debug for Own {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Own").field("many", &self.many).finish_non_exhaustive()
    }
}

fn own_none(it: &Own) -> bool {
    it.many == 0
}

impl Read {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.own.many == 0
    }

    /// Those that were read for this answer.
    pub fn now(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().filter(|it| it.n == 0 || !self.before.contains(&it.n))
    }

    /// So many pages were read for this answer, and so many could not be.
    pub fn counts(&self) -> [usize; 2] {
        let no = self.now().filter(|it| it.no.is_some()).count();
        [self.now().count() - no, no]
    }

    /// The sources: each page that says something of its own, with those that have the same text behind it.
    pub fn sources(&self) -> Vec<(&Page, Vec<&Page>)> {
        let there = |n: u32| self.pages.iter().any(|it| it.n == n);
        let own = |it: &&Page| it.no.is_none() && it.n > 0 && !it.same.is_some_and(there);
        let copies = |of: &Page| self.pages.iter().filter(|it| it.same == Some(of.n)).collect();
        self.pages.iter().filter(own).map(|it| (it, copies(it))).collect()
    }

    pub fn unread(&self) -> impl Iterator<Item = (&Page, Unread)> {
        self.now().filter_map(|it| Some((it, it.no?)))
    }

    pub fn page(&self, n: u32) -> Option<&Page> {
        self.pages.iter().find(|it| n > 0 && it.n == n)
    }

    /// The answer names a source, and not only what could not be read.
    pub fn names_one(&self) -> bool {
        self.named.iter().any(|n| self.page(*n).is_some_and(|it| it.no.is_none()))
    }
}

/// All that was read for one session, as the engine keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<Page>,
    pub against: Vec<Against>,
    /// The highest number that was given.
    pub last: u32,
    /// These stand in an answer, so they are the last to go.
    pub named: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Against {
    pub two: [u32; 2],
    pub at: Ms,
}

/// More pages than that one session does not keep. The oldest goes first that no answer names.
pub const MOST: usize = 500;

impl Kept {
    pub fn page(&self, n: u32) -> Option<&Page> {
        self.pages.iter().find(|it| n > 0 && it.n == n)
    }

    /// One more page, or the same once more. Gives its place.
    pub fn takes(&mut self, mut new: Page) -> usize {
        if let Some(at) = self.pages.iter().position(|it| it.is == new.is) {
            let was = &self.pages[at];
            // What was read once stays read, also when it does not answer later on.
            if was.no.is_none() && new.no.is_some() {
                return at;
            }
            (new.n, new.same) = (was.n, was.same);
            if new.print.is_empty() {
                new.print = was.print.clone();
            }
            new.at = new.at.max(was.at);
            self.pages[at] = new;
            self.numbers(at);
            return at;
        }
        if self.pages.len() >= MOST {
            let old = self.pages.iter().position(|it| !self.named.contains(&it.n)).unwrap_or(0);
            let gone = self.pages.remove(old).n;
            self.against.retain(|it| !it.two.contains(&gone));
            self.pages.iter_mut().filter(|it| gone > 0 && it.same == Some(gone)).for_each(|it| it.same = None);
        }
        (new.n, new.same) = (0, None);
        self.pages.push(new);
        let at = self.pages.len() - 1;
        self.numbers(at);
        at
    }

    /// Each page gets a number, and one that was given stands with the one whose text it has.
    fn numbers(&mut self, at: usize) {
        if self.pages[at].n == 0 {
            self.last += 1;
            self.pages[at].n = self.last;
        }
        if self.pages[at].no.is_some() {
            return;
        }
        let it = self.pages[at].clone();
        if it.same.is_some() || self.pages.iter().any(|other| other.same == Some(it.n)) {
            return;
        }
        let twin = self.pages.iter().find(|other| {
            other.n != it.n
                && other.n > 0
                && other.no.is_none()
                && other.same.is_none()
                && other.print.is_like(&it.print)
                && !self.is_against(other.n, it.n)
        });
        let Some(twin) = twin.cloned() else { return };
        // Which of them was first the pages say themselves, then their days, then which was read first.
        let names = |a: &Page, b: &Page| !a.first.is_empty() && a.first == b.is && b.first != a.is;
        let older = |a: &Page, b: &Page| a.day().zip(b.day()).is_some_and(|(a, b)| a < b);
        let leads = names(&twin, &it) || !names(&it, &twin) && older(&it, &twin);
        let (copy, of) = if leads { (twin.n, it.n) } else { (it.n, twin.n) };
        self.is_copy(copy, of);
    }

    fn is_against(&self, a: u32, b: u32) -> bool {
        self.against.iter().any(|it| it.two == [a.min(b), a.max(b)])
    }

    /// One of them has the text of the other, and so have those that stand with it.
    pub fn is_copy(&mut self, copy: u32, of: u32) {
        let counts = |n: u32| self.page(n).map(Page::counts_as);
        let (Some(copy), Some(of)) = (counts(copy), counts(of)) else { return };
        if copy == of || self.is_against(copy, of) {
            return;
        }
        for page in &mut self.pages {
            if page.n == copy || page.same == Some(copy) {
                page.same = Some(of);
            }
        }
    }

    /// Two that say the opposite are two, whatever Nova thought of them before.
    pub fn stands_against(&mut self, a: u32, b: u32, at: Ms) {
        // What could not be read says nothing.
        if a == b || [a, b].iter().any(|n| self.page(*n).is_none_or(|it| it.no.is_some())) {
            return;
        }
        let two = [a.min(b), a.max(b)];
        match self.against.iter_mut().find(|it| it.two == two) {
            Some(it) => it.at = at,
            None => self.against.push(Against { two, at }),
        }
        let [one, other] = two.map(|n| self.page(n).map_or(n, Page::counts_as));
        if one == other {
            self.pages.iter_mut().filter(|it| two.contains(&it.n)).for_each(|it| it.same = None);
        }
    }

    /// What was read from then on, and what these words name of before.
    pub fn since(&self, at: Ms, cited: &BTreeSet<u32>) -> Read {
        let against: Vec<_> = self
            .against
            .iter()
            .filter(|it| it.at >= at || it.two.iter().all(|n| cited.contains(n)))
            .map(|it| it.two)
            .collect();
        let named = |n: u32| n > 0 && (cited.contains(&n) || against.iter().any(|it| it.contains(&n)));
        let leads: HashSet<u32> =
            self.pages.iter().filter(|it| it.at >= at || named(it.n)).filter_map(|it| it.same).collect();
        let is = |it: &&Page| it.at >= at || named(it.n) || leads.contains(&it.n);
        let bare = |it: &Page| Page { print: Print::default(), ..it.clone() };
        let pages: Vec<_> = self.pages.iter().filter(is).map(bare).collect();
        let before = pages.iter().filter(|it| it.at < at && it.n > 0).map(|it| it.n).collect();
        let named = cited.iter().copied().filter(|n| self.page(*n).is_some()).collect();
        Read { pages, against, named, before, ..Read::default() }
    }
}

/// How an answer names what it has from a page: `[s3]`, `[s1, s4]`, and `[s1 vs s3]` where they say the opposite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// All of it in the text, with the address that some write behind it.
    pub at: Range<usize>,
    pub sides: Vec<Vec<u32>>,
}

impl Mark {
    pub fn all(&self) -> impl Iterator<Item = u32> {
        self.sides.iter().flatten().copied()
    }

    /// Each with each of the other side.
    pub fn against(&self) -> Vec<[u32; 2]> {
        let mut all = vec![];
        for (n, one) in self.sides.iter().enumerate() {
            for other in &self.sides[n + 1..] {
                all.extend(one.iter().flat_map(|a| other.iter().map(|b| [*a, *b])));
            }
        }
        all
    }
}

/// In an example of code nothing is one.
pub fn marks(text: &str) -> Vec<Mark> {
    // It is asked for each answer in sight, and most name nothing.
    if !text.contains('[') {
        return vec![];
    }
    let (mut all, mut next, mut fence) = (vec![], 0, None);
    for line in text.split_inclusive('\n') {
        let from = next;
        next += line.len();
        let sign = ["```", "~~~"].into_iter().find(|it| line.trim_start().starts_with(it));
        if sign.is_some() && (fence.is_none() || fence == sign) {
            fence = if fence.is_none() { sign } else { None };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let mut at = 0;
        while let Some(found) = line[at..].find(['`', '[']) {
            let begin = at + found;
            let rest = &line[begin..];
            if rest.starts_with('`') {
                let long = rest.len() - rest.trim_start_matches('`').len();
                let ends = |it: &(usize, &str)| {
                    !rest[..it.0].ends_with('`') && !rest[it.0 + long..].starts_with('`') && it.0 >= long
                };
                // One that nothing ends is only a sign.
                let end = rest.match_indices(&rest[..long]).find(ends).map_or(0, |it| it.0);
                at = begin + long + end;
                continue;
            }
            at = begin + 1;
            if line[..begin].ends_with('\\') {
                continue;
            }
            let Some(len) = rest.bytes().take(120).position(|it| it == b']') else { continue };
            let Some(sides) = sides(&rest[1..len]) else { continue };
            at = begin + len + 1;
            // Some put the address behind it, as with any link.
            if let Some(link) = line[at..].strip_prefix('(')
                && let Some(to) = link.bytes().take(4_000).position(|it| it == b')')
            {
                at += to + 2;
            }
            all.push(Mark { at: from + begin..from + at, sides });
        }
    }
    all
}

fn sides(inner: &str) -> Option<Vec<Vec<u32>>> {
    let mut sides = vec![vec![]];
    let mut wants = true;
    for word in inner.split([',', ';', ' ', '\u{a0}']).filter(|it| !it.is_empty()) {
        if matches!(&*word.to_ascii_lowercase(), "vs" | "vs." | "against") {
            if wants {
                return None;
            }
            sides.push(vec![]);
            wants = true;
            continue;
        }
        if word == "and" || word == "&" {
            continue;
        }
        let n = word.strip_prefix(['s', 'S'])?;
        let n: u32 = n.parse().ok().filter(|it| n.len() <= 5 && *it > 0 && n.bytes().all(|b| b.is_ascii_digit()))?;
        sides.last_mut()?.push(n);
        wants = false;
    }
    (!wants).then_some(sides)
}

/// The same words with something else for each number, such as `s7`. What becomes nothing loses its mark: it would name
/// another page.
pub fn changed(text: &str, to: impl Fn(u32) -> Option<String>) -> Cow<'_, str> {
    let all = marks(text);
    if all.is_empty() {
        return Cow::Borrowed(text);
    }
    let (mut out, mut done) = (String::new(), 0);
    for mark in all {
        out += &text[done..mark.at.start];
        let side = |it: &Vec<u32>| {
            let all: Vec<_> = it.iter().filter_map(|n| to(*n)).collect();
            (!all.is_empty()).then(|| all.join(", "))
        };
        let sides: Vec<_> = mark.sides.iter().filter_map(side).collect();
        if sides.is_empty() {
            // No space is left alone before a full stop.
            out.truncate(out.trim_end_matches(' ').len());
        } else {
            out += &format!("[{}]", sides.join(" vs "));
        }
        done = mark.at.end;
    }
    Cow::Owned(out + &text[done..])
}

/// How many letters a sentence has at the least that says something for itself.
const LONG: usize = 30;
/// So many of them are enough to know a text.
const SAMPLE: usize = 96;
/// Under so many nobody can say that it is the same text.
const FEW: usize = 3;

/// What a text is known by again, and nothing of its words: two numbers for each long sentence, one of all of it and one that
/// stays the same when only a number or a short word in it is another. All that hold it share it, for hundreds are looked at
/// with each page that is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Print(Arc<[[u32; 2]]>);

impl Print {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn of(text: &str) -> Self {
        let mut all = vec![];
        let mut begin = 0;
        let mut takes = |sentence: &str| {
            if sentence.chars().filter(|c| c.is_alphanumeric()).take(LONG).count() < LONG {
                return;
            }
            let (mut whole, mut loose) = (Number::new(), Number::new());
            for word in sentence.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()) {
                let word = word.to_lowercase();
                whole.word(&word);
                let digits = |c: char| c.is_numeric();
                if word.chars().count() > 3 && !word.contains(digits) {
                    loose.word(&word);
                }
            }
            all.push([whole.short(), loose.short()]);
        };
        let mut letters = text.char_indices().peekable();
        while let Some((at, c)) = letters.next() {
            let ends = c == '\n'
                || "。！？".contains(c)
                || ".!?".contains(c) && letters.peek().is_none_or(|it| it.1.is_whitespace());
            if ends {
                takes(&text[begin..at]);
                begin = at + c.len_utf8();
            }
        }
        takes(&text[begin..]);
        // Of a long text always the same ones, so that two of them can be laid beside each other.
        all.sort_unstable_by_key(|it| [it[1], it[0]]);
        all.dedup();
        all.truncate(SAMPLE);
        Self(all.into())
    }

    /// Nearly all sentences of the one are those of the other, and none was changed. One that is alike but for a number or a
    /// "not" can be the very thing in which they differ.
    pub fn is_like(&self, other: &Self) -> bool {
        // Of a sample one knows only what lies below its end.
        let ends = |it: &Self| if it.0.len() < SAMPLE { u32::MAX } else { it.0[SAMPLE - 1][1] };
        let until = ends(self).min(ends(other));
        let [one, two] = [self, other].map(|it| &it.0[..it.0.partition_point(|it| it[1] <= until)]);
        if one.len().min(two.len()) < FEW {
            return false;
        }
        // Both are in order, so one walk along the two finds what they share, and the last sentence that each has for itself.
        let (mut a, mut b, mut both) = (0, 0, 0);
        let mut alone = [None, None];
        while a < one.len() || b < two.len() {
            let order = |it: &[u32; 2]| [it[1], it[0]];
            match one
                .get(a)
                .map_or(Ordering::Greater, |x| two.get(b).map_or(Ordering::Less, |y| order(x).cmp(&order(y))))
            {
                Ordering::Equal => (a, b, both) = (a + 1, b + 1, both + 1),
                Ordering::Less => (alone[0], a) = (Some(one[a][1]), a + 1),
                Ordering::Greater => (alone[1], b) = (Some(two[b][1]), b + 1),
            }
            if alone[0].is_some() && alone[0] == alone[1] {
                return false;
            }
        }
        both * 5 >= one.len().min(two.len()) * 4 && both * 2 >= one.len().max(two.len())
    }
}

impl Serialize for Print {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let all: String = self.0.iter().map(|[a, b]| format!("{a:08x}{b:08x}")).collect();
        to.serialize_str(&all)
    }
}

impl<'de> Deserialize<'de> for Print {
    /// What cannot be read is no print, and then nothing counts as a copy.
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let all = String::deserialize(from)?;
        let digits = |it: &[u8]| it.iter().try_fold(0, |n, c| Some(n << 4 | char::from(*c).to_digit(16)?));
        let one = |it: &[u8]| (it.len() == 16).then(|| Some([digits(&it[..8])?, digits(&it[8..])?]))?;
        let mut all: Vec<_> = all.as_bytes().chunks(16).take(SAMPLE).map_while(one).collect();
        all.sort_unstable_by_key(|it| [it[1], it[0]]);
        all.dedup();
        Ok(Self(all.into()))
    }
}

/// The same on every computer and in every version: 64 bits by FNV-1a.
struct Number(u64);

impl Number {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn word(&mut self, word: &str) {
        for byte in word.bytes().chain([b' ']) {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    const fn short(&self) -> u32 {
        (self.0 ^ self.0 >> 32) as u32
    }
}

/// A web address, taken apart: `https`, `shop.example`, `/a/b`, `q=1`, `top`.
fn parts(address: &str) -> Option<[&str; 5]> {
    let (scheme, rest) = address.trim().split_once("://")?;
    if !["http", "https"].iter().any(|it| scheme.eq_ignore_ascii_case(it)) {
        return None;
    }
    let (rest, place) = rest.split_once('#').unwrap_or((rest, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = rest.find(['/', '\\']).map_or((rest, ""), |at| rest.split_at(at));
    (!host.is_empty()).then_some([scheme, host, path, query, place])
}

/// `harbour.example` of `https://www.harbour.example/a`.
pub fn host(address: &str) -> &str {
    let host = parts(address).map_or(address, |it| it[1]);
    let host = host.rsplit('@').next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

/// Whether it is a page of the web: no file, and none of this computer or its own network. What one builds is no source.
pub fn is_far(address: &str) -> bool {
    parts(address).is_some() && !is_near(address)
}

/// These say only by which way somebody came.
fn is_way(name: &str) -> bool {
    name.starts_with("utm_") || ["fbclid", "gclid", "msclkid", "mc_cid", "mc_eid", "igshid"].contains(&name)
}

/// What stands behind these can open something.
const KEYS: [&str; 15] = [
    "token",
    "code",
    "session",
    "secret",
    "password",
    "passwd",
    "key",
    "sig",
    "auth",
    "state",
    "ticket",
    "jwt",
    "credential",
    "invite",
    "sid",
];

fn names_a_key(name: &str) -> bool {
    let name = name.to_lowercase();
    !name.starts_with("keyword") && KEYS.iter().any(|key| name.contains(key))
}

/// Letters and digits as only a machine mixes them.
fn is_key(part: &str) -> bool {
    if part.starts_with("eyJ") {
        return true;
    }
    let bare: String = part.chars().filter(|c| *c != '-').collect();
    if bare.len() >= 32 && bare.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    part.split(['-', '_', '~', '.', '=', '%']).any(|it| {
        let digits: Vec<bool> = it.bytes().map(|b| b.is_ascii_digit()).collect();
        it.len() >= 16 && digits.windows(2).filter(|it| it[0] != it[1]).count() >= 3
    })
}

/// The name that git gave a change, or two of them, where sites have it. It opens nothing that is shut.
fn is_change(behind: &str, part: &str) -> bool {
    ["commit", "commits", "blob", "tree", "raw", "compare"].contains(&behind)
        && part.split("...").all(|it| (7..=64).contains(&it.len()) && it.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The address as it is written down and shown: what can be a key is left out, and in the path all that is behind it.
pub fn shown(address: &str) -> String {
    let Some([scheme, host, path, query, place]) = parts(address) else { return String::new() };
    let host = host.rsplit('@').next().unwrap_or_default();
    let mut out = format!("{}://{}", scheme.to_ascii_lowercase(), host.to_lowercase());
    let mut behind = "";
    for (at, part) in path.split('/').enumerate() {
        if at > 0 {
            out.push('/');
        }
        let part = part.split(';').next().unwrap_or_default();
        if is_key(part) && !is_change(behind, part) {
            return out;
        }
        out += part;
        behind = part;
    }
    let mut first = true;
    for one in query.split('&').filter(|it| !it.is_empty()) {
        let (name, value) = one.split_once('=').unwrap_or((one, ""));
        if is_way(name) || names_a_key(name) || is_key(value) || is_key(name) {
            continue;
        }
        out.push(if first { '?' } else { '&' });
        first = false;
        out += one;
    }
    if !place.is_empty() && !place.contains('=') && !is_key(place) {
        out += &format!("#{place}");
    }
    out
}

/// By this the same page is known again, whatever stands before its name and behind its `#`.
pub fn is(address: &str) -> String {
    let Some([_, _, path, query, _]) = parts(address) else { return String::new() };
    let mut it = Number::new();
    it.word(&host(address).to_lowercase());
    it.word(path.trim_end_matches('/'));
    query.split('&').filter(|one| !one.is_empty() && !is_way(one.split('=').next().unwrap_or_default())).for_each(
        |one| {
            it.word(one);
        },
    );
    format!("{:016x}", it.0)
}

/// Longer names than this nobody reads.
const TITLE: usize = 160;

impl Page {
    /// As the engine writes it down.
    pub fn new(seen: &Seen, at: Ms) -> Self {
        let address = shown(&seen.address);
        let title = seen.title.split_whitespace().collect::<Vec<_>>().join(" ");
        // The server has the first word.
        let no = seen.status.and_then(Unread::of).or(seen.no);
        Self {
            n: 0,
            address,
            is: is(&seen.address),
            title: title.chars().take(TITLE).collect(),
            at,
            status: seen.status,
            no,
            signed: seen.signed,
            dated: day(&seen.dated),
            on: None,
            same: None,
            first: Some(is(&seen.first)).filter(|it| *it != is(&seen.address)).unwrap_or_default(),
            print: if no.is_some() { Print::default() } else { seen.print.clone() },
        }
    }
}

/// The day of a time as pages write it. Nothing for what is none.
fn day(written: &str) -> String {
    let day = written.trim().get(..10).unwrap_or_default();
    let is = day.bytes().enumerate().all(|(at, b)| if at == 4 || at == 7 { b == b'-' } else { b.is_ascii_digit() });
    let within = |from: usize, most: u32| day[from..from + 2].parse::<u32>().is_ok_and(|it| (1..=most).contains(&it));
    if day.len() == 10 && is && within(5, 12) && within(8, 31) { day.into() } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run \
        after eight in the evening.\nA ticket for one person costs 4 euros and is sold on board. Children under six \
        years of age travel with their parents for free.\nBicycles have a place at the end of the lower deck.";

    fn page(address: &str, text: &str) -> Page {
        let seen = Seen { address: address.into(), status: Some(200), print: Print::of(text), ..Seen::default() };
        Page::new(&seen, 1)
    }

    #[test]
    fn what_the_server_answered_comes_before_the_words_of_a_page() {
        for (status, is) in [
            (200, None),
            (304, None),
            (404, Some(Unread::NotThere)),
            (410, Some(Unread::NotThere)),
            (401, Some(Unread::SignIn)),
            (402, Some(Unread::Payment)),
            (403, Some(Unread::NotAllowed)),
            (429, Some(Unread::NotAllowed)),
            (500, Some(Unread::NoAnswer)),
            (503, Some(Unread::NoAnswer)),
        ] {
            assert_eq!(Unread::of(status), is, "{status}");
        }
        let gone = Seen { status: Some(404), print: Print::of(TEXT), ..Seen::default() };
        let gone = Page::new(&Seen { address: "https://a.example/old".into(), ..gone }, 1);
        let mut kept = Kept::default();
        kept.takes(gone);
        assert_eq!((kept.pages[0].n, kept.pages[0].no), (1, Some(Unread::NotThere)), "however much stands there");
        assert!(kept.pages[0].print.is_empty());
    }

    /// An answer can say by its number what could not be read. That makes no source of it.
    #[test]
    fn a_page_that_could_not_be_read_has_a_number_and_is_no_source() {
        let mut kept = Kept::default();
        let gone =
            |at| Page::new(&Seen { address: "https://a.example/old".into(), status: Some(404), ..Seen::default() }, at);
        kept.takes(gone(1));
        kept.takes(page("https://a.example/new", TEXT));
        kept.stands_against(1, 2, 1);
        assert!(kept.against.is_empty(), "it says nothing, so it says not the opposite");
        let read = kept.since(1, &[1, 9].into());
        assert_eq!((read.named.clone(), read.counts(), read.sources().len()), (vec![1], [1, 1], 1));
        assert!(!read.names_one(), "neither of them is a source, so nothing stands under the answer");
        assert!(kept.since(1, &[1, 2].into()).names_one());
    }

    #[test]
    fn an_address_is_shown_without_what_can_be_a_key() {
        for (address, is) in [
            (
                "https://a.example/2026/05/bridge-opens-after-20-years",
                "https://a.example/2026/05/bridge-opens-after-20-years",
            ),
            ("https://a.example/find?q=red+boats&page=2#top", "https://a.example/find?q=red+boats&page=2#top"),
            ("https://a.example/a?id=7&utm_source=letter", "https://a.example/a?id=7"),
            ("https://ada:word@a.example/a@b", "https://a.example/a@b"),
            ("https://a.example/a?id=7&token=abc", "https://a.example/a?id=7"),
            ("https://a.example/a?X-Amz-Signature=3f&x=1", "https://a.example/a?x=1"),
            ("https://a.example/share/3f9a77c1d2e84b60aa51/word", "https://a.example/share/"),
            ("https://a.example/d/6e6f7661-0000-8000-8000-000000000001", "https://a.example/d/"),
            ("https://a.example/in/eyJhbGciOi.eyJzdWIi.c2ln", "https://a.example/in/"),
            ("https://a.example/back#access_token=abc", "https://a.example/back"),
            ("https://a.example/list;jsessionid=12", "https://a.example/list"),
            // The name of a change in git is no key, and without it the address leads nowhere.
            (
                "https://git.example/ada/nova/commit/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8",
                "https://git.example/ada/nova/commit/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8",
            ),
            (
                "https://git.example/nova/blob/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8/src/a.rs?token=ab#L7",
                "https://git.example/nova/blob/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8/src/a.rs#L7",
            ),
            (
                "https://git.example/nova/pull/12/commits/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8",
                "https://git.example/nova/pull/12/commits/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8",
            ),
            (
                "https://git.example/nova/compare/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8...aedd3642f9a77c1d2e84b60aa513f9a77c1d2e81",
                "https://git.example/nova/compare/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8...aedd3642f9a77c1d2e84b60aa513f9a77c1d2e81",
            ),
            ("https://git.example/nova/raw/k7Qm2pXw9ZtR4vLs8a1b/a.rs", "https://git.example/nova/raw/"),
            ("https://a.example/share/06103c5e2f9a77c1d2e84b60aa513f9a77c1d2e8", "https://a.example/share/"),
            ("data:text/html,<p>secret", ""),
        ] {
            assert_eq!(shown(address), is, "{address}");
        }
    }

    #[test]
    fn the_same_page_is_one_however_its_address_is_written() {
        let one = is("https://www.a.example/ferry/?utm_source=x#times");
        assert_eq!(one, is("http://A.example/ferry"));
        assert_ne!(one, is("https://a.example/ferry?page=2"));
        // Two links to share have one address to look at and are two pages.
        assert_ne!(is("https://a.example/s/3f9a77c1d2e84b60aa51"), is("https://a.example/s/3f9a77c1d2e84b60aa52"));
    }

    /// Two lists laid beside each other in one walk say the same as two sets, which took room for each page of a long search.
    #[test]
    fn a_walk_along_two_prints_says_what_two_sets_say() {
        let sets = |one: &Print, two: &Print| {
            let ends = |it: &Print| it.0.get(SAMPLE - 1).map_or(u32::MAX, |it| it[1]);
            let until = ends(one).min(ends(two));
            let [one, two] =
                [one, two].map(|it| it.0.iter().copied().filter(|it| it[1] <= until).collect::<HashSet<_>>());
            let left = |a: &HashSet<[u32; 2]>, b| a.difference(b).map(|it| it[1]).collect::<HashSet<_>>();
            let (both, few, many) =
                (one.intersection(&two).count(), one.len().min(two.len()), one.len().max(two.len()));
            few >= FEW && left(&one, &two).is_disjoint(&left(&two, &one)) && both * 5 >= few * 4 && both * 2 >= many
        };
        let mut n = 7_u32;
        let mut next = |of: u32| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 8) % of
        };
        let mut alike = 0;
        for _ in 0..20_000 {
            let long = [2, 5, 20, 130][next(4) as usize];
            let one: Vec<[u32; 2]> = (0..long).map(|_| [next(4), next(200)]).collect();
            let mut two = one.clone();
            for _ in 0..next(4) {
                match next(3) {
                    0 => drop(two.pop()),
                    1 => two.push([next(4), next(200)]),
                    _ => two.iter_mut().take(1).for_each(|it| it[0] = next(4)),
                }
            }
            let [one, two] = [one, two].map(|mut all| {
                all.sort_unstable_by_key(|it| [it[1], it[0]]);
                all.dedup();
                all.truncate(SAMPLE);
                Print(all.into())
            });
            assert_eq!(one.is_like(&two), sets(&one, &two), "{one:?} {two:?}");
            alike += u32::from(one.is_like(&two));
        }
        assert!((2_000..18_000).contains(&alike), "{alike}");
    }

    #[test]
    fn a_copy_is_known_and_a_text_with_another_number_or_a_not_is_none() {
        let print = Print::of(TEXT);
        let around = format!("Home\nNews\n{TEXT}\nSubscribe to our letter and never miss any news again!");
        assert!(print.is_like(&Print::of(&around)), "what a mirror puts around it does not count");
        assert!(print.is_like(&Print::of(&TEXT.to_uppercase())));
        assert!(!print.is_like(&Print::of(&TEXT.replace("4 euros", "9 euros"))));
        assert!(!print.is_like(&Print::of(&TEXT.replace("does not run", "does run"))));
        assert!(!print.is_like(&Print::of("Another text of which each sentence is long enough. It says things of its own to whoever reads it. And there are three of them in it, as it needs.")));
        assert!(!Print::default().is_like(&Print::default()), "of nothing nobody knows");
        let quoted = format!(
            "{TEXT} {}",
            (0..20)
                .map(|n| format!("What one says about that in sentence {} is a thing of its own. ", "very ".repeat(n)))
                .collect::<String>()
        );
        assert!(!print.is_like(&Print::of(&quoted)), "who quotes it says more than that");
        // Of a long text not all is kept, and a copy is known all the same.
        let long: String = (0..400)
            .map(|n| {
                format!(
                    "Paragraph {} speaks of the harbour and of its boats. ",
                    "ab".repeat(n % 40) + &"c".repeat(n / 40)
                )
            })
            .collect();
        let more = format!("Something stands above it that is long enough to count. {long}");
        assert_eq!(Print::of(&long).0.len(), SAMPLE);
        assert!(Print::of(&long).is_like(&Print::of(&more)));
        let written = serde_json::to_string(&print).unwrap();
        assert_eq!(serde_json::from_str::<Print>(&written).unwrap(), print);
        assert!(!written.contains("ferry"));
        assert!(serde_json::from_str::<Print>("\"zz\"").unwrap().is_empty());
    }

    #[test]
    fn the_same_text_counts_once_and_stands_with_the_one_that_was_first() {
        let mut kept = Kept::default();
        kept.takes(page("https://mirror.example/ferry", TEXT));
        kept.takes(Page { dated: "2026-05-14".into(), ..page("https://harbour.example/ferry", TEXT) });
        assert_eq!(kept.pages[1].same, Some(1), "nobody says which was first, so the one that was read first");
        // One of them names the other.
        let mut kept = Kept::default();
        let names = is("https://harbour.example/ferry");
        kept.takes(Page { first: names, ..page("https://mirror.example/ferry", TEXT) });
        kept.takes(page("https://harbour.example/ferry", TEXT));
        kept.takes(page("https://third.example/ferry", TEXT));
        assert_eq!(
            kept.pages.iter().map(|it| (it.n, it.same)).collect::<Vec<_>>(),
            [(1, Some(2)), (2, None), (3, Some(2))]
        );
        let read = kept.since(0, &BTreeSet::new());
        let sources = read.sources();
        assert_eq!((sources.len(), sources[0].0.n, sources[0].1.len()), (1, 2, 2));
        assert_eq!(read.counts(), [3, 0]);
        // By their days.
        let mut kept = Kept::default();
        kept.takes(Page { dated: "2026-06-01".into(), ..page("https://mirror.example/ferry", TEXT) });
        kept.takes(Page { dated: "2026-05-14".into(), ..page("https://harbour.example/ferry", TEXT) });
        assert_eq!((kept.pages[0].same, kept.pages[1].same), (Some(2), None));
        // The agent saw that they say the opposite, and that counts for more.
        kept.stands_against(1, 2, 5);
        assert!(kept.pages.iter().all(|it| it.same.is_none()));
        kept.takes(page("https://harbour.example/ferry", TEXT));
        assert!(kept.pages.iter().all(|it| it.same.is_none()), "and stays so when one is read again");
    }

    #[test]
    fn a_page_that_was_read_keeps_its_number_and_one_that_was_not_gets_one_once_it_is() {
        let mut kept = Kept::default();
        kept.takes(page("https://a.example/", TEXT));
        let no = |status| {
            Page::new(&Seen { address: "https://b.example/".into(), status: Some(status), ..Seen::default() }, 2)
        };
        kept.takes(no(401));
        assert_eq!(kept.since(0, &BTreeSet::new()).counts(), [1, 1]);
        kept.takes(no(200));
        kept.takes(no(500));
        assert_eq!(kept.pages.iter().map(|it| (it.n, it.no)).collect::<Vec<_>>(), [(1, None), (2, None)]);
        // For a later answer only what that needed, and what it names of before.
        let read = kept.since(2, &[1].into());
        assert_eq!((read.counts(), read.before.clone(), read.pages.len()), ([1, 0], vec![1], 2));
    }

    #[test]
    fn an_answer_names_its_sources_and_a_footnote_is_none_of_them() {
        let text = "It runs daily.[s1][s2, S4] Of the price they say the opposite [s1 vs s3]. See [3], [s], a[s1x], [s0] \
                    and [s5](https://a.example/x).";
        let all = marks(text);
        let sides: Vec<_> = all.iter().map(|it| it.sides.clone()).collect();
        assert_eq!(sides, [vec![vec![1]], vec![vec![2, 4]], vec![vec![1], vec![3]], vec![vec![5]]]);
        assert_eq!(all[2].against(), [[1, 3]]);
        assert!(text[all[3].at.clone()].ends_with("/x)"));
        let to = |n: u32| (n != 2).then(|| format!("s{}", n + 10));
        assert_eq!(changed("A [s1, s2 vs s3], b [s2], c [s2 vs s4].", to), "A [s11 vs s13], b, c [s14].");
    }

    #[test]
    fn what_stands_in_an_example_of_code_is_no_source() {
        let text = "Take `rows[s1]` or ``a[`s1`][s2]``, as here [s3]:\n\n```rs\nlet a = [s4];\n~~~\nall[s5]\n```\n\
                    It's 5` long [s6].\n~~~\n[s7]\n";
        assert_eq!(marks(text).iter().flat_map(|it| it.all().collect::<Vec<_>>()).collect::<Vec<_>>(), [3, 6]);
        assert_eq!(changed("It is `rows[s1]` [s1].", |_| None), "It is `rows[s1]`.");
    }

    #[test]
    fn a_list_shows_an_answer_without_its_numbers() {
        assert_eq!(crate::plain_line("It runs **daily** [s1, s2]. See `a[s1]`."), "It runs daily. See a[s1].");
    }

    #[test]
    fn neither_an_address_nor_a_title_gets_into_what_is_written_for_whoever_looks_for_a_fault() {
        let seen =
            Seen { address: "https://a.example/x?token=abc".into(), title: "Letters of Ada".into(), ..Seen::default() };
        let page = Page::new(&seen, 1);
        let own = Own { many: 1, what: vec!["https://a.example".into()] };
        let read = Read { pages: vec![page], own, ..Read::default() };
        let all = format!("{seen:?} {read:?}");
        assert!(!all.contains("example") && !all.contains("Ada") && !all.contains("abc"), "{all}");
    }

    #[test]
    fn a_day_is_one_or_nothing() {
        assert_eq!(day("2026-05-14T10:00:00Z"), "2026-05-14");
        for it in ["", "May 14, 2026", "2026-13-01", "2026-05-00", "ä2026-05-1"] {
            assert_eq!(day(it), "", "{it}");
        }
    }
}
