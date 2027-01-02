//! What lies beside a page of another computer: its pictures, films, styles and scripts. The engine of the browser asks for
//! each of them, and it is fetched over the line a piece at a time, a few at once, so that a talk goes on meanwhile. What
//! has come stays for a while and is shown again without the line, once that computer says that nobody wrote it since.
//!
//! The page gets what lies in its folder and below. That computer says where a file really lies, and one that a link leads
//! out to is not handed on.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nova_desk::Reach;
use nova_model::files::FileKind;
use nova_model::{FilePiece, Get, Got as Answer, HostId, Ms, No, NoCode, ThingId, Up, far_page};
use nova_pages::{Lacks, PageId, Part, Uuid, Wants};

use super::far::{self, LARGE, LOOKS};
use super::{Files, kind, path};
use crate::lately::STAYS;
use crate::nova::Nova;
use crate::pages;

/// What one answer of that computer holds. Another number costs nothing but a question more.
const PIECE: u64 = 128 << 10;
/// The most that a film gets with one answer. It asks for the rest when it plays that.
const FILM: u64 = 1 << 20;
/// So many bytes stay.
const KEEPS: usize = 64 << 20;
/// So many pieces are on their way at once, and so many files.
const WIDE: usize = 8;
const FILES: usize = 8;
/// A line on which a piece takes longer has enough to do. Then fewer are asked for at once.
const SLOW: Duration = Duration::from_millis(300);
/// So many files beside a page are looked at at once, again and again. So many of these places stay for styles and scripts,
/// however many pictures there are.
const WATCHES: usize = 10;
const WORDS: usize = 8;
/// Whoever writes one of these changes how the page looks, whether it lies here or there. What is written most often comes
/// first, and from `PICTURES` on the pictures.
pub const ENDS: [&str; 8] = ["css", "js", "mjs", "json", "svg", "png", "jpg", "jpeg"];
const PICTURES: usize = 4;
/// So long something may be on its way before that is said, in seconds.
const SAYS: f64 = 0.5;
/// A file that is another one with each piece is being written all the time.
const TURNS: u32 = 20;

type Is = (Ms, u64);
/// A folder and what is called so in it.
type Key = (Uuid, String);

#[derive(Default)]
pub struct Beside {
    /// The folders of the pages that were here. A page can go to a site and come back.
    places: HashMap<Uuid, (HostId, String)>,
    /// Pages, styles and scripts stand before the rest.
    wants: Vec<Want>,
    /// A page that loads another one, and the last thing that it wanted before.
    leaves: HashMap<PageId, u64>,
    asked: HashMap<u64, Asked>,
    kept: HashMap<Key, Kept>,
    /// What each page has in it. It is loaded again when somebody writes one of these.
    has: HashMap<ThingId, HashMap<Key, Shown>>,
    /// Counts what was used and what was looked at, for the order among them.
    count: u64,
    /// So many pieces of one computer are on their way at once, where it is not the usual number.
    wide: HashMap<String, usize>,
    /// Since when a page waits, and what its line says of that.
    waits: HashMap<ThingId, (f64, bool)>,
    /// What each line says now.
    said: HashMap<ThingId, String>,
    #[cfg(test)]
    gave: Vec<(u64, Result<Part, Lacks>)>,
}

impl Beside {
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
            && self.has.is_empty()
            && self.waits.is_empty()
            && self.said.is_empty()
            && self.wants.is_empty()
    }

    /// Of how many files something is here, and how much that is together.
    pub fn weighs(&self) -> (usize, usize) {
        let all = self.kept.values().map(Kept::weighs).filter(|it| *it > 0);
        (all.clone().count(), all.sum())
    }

    fn on(&self, want: &Want) -> Option<HostId> {
        self.places.get(&want.it.place).map(|it| it.0)
    }

    /// The page has it in it like this now, or has none.
    fn shows(&mut self, thing: ThingId, key: Key, is: Option<Is>, at: f64) {
        if rank(&key.1).is_some() {
            self.has.entry(thing).or_default().insert(key, Shown { is, other: None, at, looked: 0 });
        }
    }
}

/// Which of them is looked at first.
fn rank(name: &str) -> Option<usize> {
    let end = name.rsplit_once('.')?.1.to_ascii_lowercase();
    ENDS.iter().position(|it| *it == end)
}

/// Without it one sees nothing of the page, or not as it is.
fn is_first(name: &str) -> bool {
    FileKind::of(name) == FileKind::Page || rank(name).is_some_and(|it| it < PICTURES)
}

struct Want {
    thing: ThingId,
    page: PageId,
    it: Wants,
}

struct Asked {
    road: String,
    key: Key,
    at: u64,
    since: Instant,
    /// Nobody waits for it: it is only looked at whether somebody wrote it, for these pages.
    looks: Vec<ThingId>,
}

#[derive(Default)]
struct Kept {
    is: Is,
    pieces: BTreeMap<u64, (Arc<Vec<u8>>, u64)>,
    /// When its computer said last that it is this one.
    sure: Option<Instant>,
    turns: u32,
    /// In seconds of the window.
    used: f64,
}

/// A file as a page has it in it. None: there is none.
struct Shown {
    is: Option<Is>,
    /// As what it was seen when it was looked at last, if that is another one.
    other: Option<Option<Is>>,
    /// Since when, in seconds of the window.
    at: f64,
    /// When it was looked at last, by the count of all.
    looked: u64,
}

/// What a page takes along into another window.
#[derive(Default)]
pub struct Goes {
    /// What it still waits for.
    pub wants: Vec<Wants>,
    /// The folders to which it can come back there.
    places: HashMap<Uuid, (HostId, String)>,
    has: HashMap<Key, Shown>,
}

#[derive(Debug, PartialEq)]
enum Next {
    Gives(Result<Part, Lacks>),
    /// From these places on. The first one also says how large all of it is.
    Asks(Vec<u64>),
}

impl Kept {
    fn weighs(&self) -> usize {
        self.pieces.values().map(|it| it.0.len()).sum()
    }

    fn is_now(&mut self, is: Is) {
        if self.is != is {
            (self.is, self.turns) = (is, self.turns + 1);
            self.pieces.clear();
        }
        self.sure = Some(Instant::now());
    }

    /// The first byte from `at` on that is not here.
    fn lacks(&self, at: u64) -> u64 {
        let mut at = at;
        while let Some((from, it)) = self.pieces.range(..=at).next_back() {
            let end = from + it.0.len() as u64;
            if end <= at {
                break;
            }
            at = end;
        }
        at
    }

    fn next(&self, part: Option<(u64, Option<u64>)>, now: Instant) -> Next {
        let from = part.map_or(0, |it| it.0);
        let first = from - from % PIECE;
        let Some(sure) = self.sure else { return Next::Asks(vec![first]) };
        if self.turns > TURNS {
            return Next::Gives(Err(Lacks::Gone));
        }
        let size = self.is.1;
        if part.is_none() && size > LARGE {
            return Next::Gives(Err(Lacks::TooLarge));
        }
        let end = match part {
            None => size,
            Some((_, Some(to))) => to.saturating_add(1).min(from.saturating_add(FILM)),
            // The first one says what kind of film it is, and is wanted soon.
            Some((0, None)) => PIECE,
            Some((_, None)) => from.saturating_add(4 * PIECE),
        };
        let end = end.min(size);
        let (mut at, mut asks) = (self.lacks(from), vec![]);
        while at < end {
            // Pieces lie side by side, wherever a film begins to read.
            let begins = at - at % PIECE;
            asks.push(if self.pieces.range(begins..=at).next().is_some() { at } else { begins });
            at = self.lacks(begins + PIECE);
        }
        if !asks.is_empty() {
            return Next::Asks(asks);
        }
        if now.saturating_duration_since(sure) > LOOKS {
            return Next::Asks(vec![u64::MAX]);
        }
        let mut bytes = Vec::with_capacity(end.saturating_sub(from) as usize);
        let mut at = from;
        while at < end {
            let Some((begins, it)) = self.pieces.range(..=at).next_back() else { break };
            let its = &it.0[(at - begins) as usize..];
            bytes.extend(&its[..its.len().min((end - at) as usize)]);
            at = from + bytes.len() as u64;
        }
        Next::Gives(Ok(Part { size, at: from, bytes }))
    }

    fn used(&mut self, part: Option<(u64, Option<u64>)>, count: u64) {
        let (from, to) = part.map_or((0, u64::MAX), |it| (it.0, it.1.unwrap_or(it.0.saturating_add(4 * PIECE))));
        self.pieces.iter_mut().filter(|it| *it.0 <= to && *it.0 + it.1.0.len() as u64 > from).for_each(|it| {
            it.1.1 = count;
        });
    }
}

/// The computer of this page, when it is one of the person's own and another one. A room is somebody else's.
fn host(nova: &Nova, thing: ThingId) -> Option<HostId> {
    let road = nova.desk.road_of(thing).filter(|_| !nova.desk.is_here(thing))?;
    nova.desk.computer_at(road).filter(|it| !it.room)?;
    nova.desk.host_on(road)
}

fn mine(nova: &mut Nova) -> &mut Beside {
    &mut nova.quiet::<Files>().far.beside
}

/// The folder of a file, and what the file is called in it.
fn parts(path: &str) -> Option<(&str, &str)> {
    path.rsplit_once('/').filter(|it| far_page::may(it.1))
}

/// Whether it can stand there as a page at all. One with a hidden name is shown as its words.
pub fn can(path: &str) -> bool {
    parts(&far_page::plain(path)).is_some()
}

/// The address at which the engine of the browser finds the page, once the page is here.
pub fn lies(nova: &Nova, thing: ThingId, path: &str) -> Option<String> {
    let path = far_page::plain(path);
    let (folder, name) = parts(&path)?;
    Some(far_page::address(far_page::place(host(nova, thing)?, folder), name))
}

/// The page itself came. The engine asks for it like for all the rest.
pub fn has(nova: &mut Nova, thing: ThingId, path: &str, is: Is, bytes: &[u8]) {
    let (path, clock) = (far_page::plain(path), nova.clock);
    let Some((host, (folder, name))) = host(nova, thing).zip(parts(&path)) else { return };
    let place = far_page::place(host, folder);
    let mine = mine(nova);
    mine.places.insert(place, (host, folder.into()));
    mine.count += 1;
    let count = mine.count;
    let kept = mine.kept.entry((place, name.into())).or_default();
    kept.is_now(is);
    (kept.used, kept.turns) = (clock, 0);
    let pieces = bytes.chunks(PIECE as usize).enumerate();
    kept.pieces = pieces.map(|(n, it)| (n as u64 * PIECE, (Arc::new(it.to_vec()), count))).collect();
}

/// The folder behind an address, when it is one of this page's computer. It is the one of its file or lies above that, for a
/// page leads to what lies below its own.
fn folder(nova: &Nova, thing: ThingId, place: Uuid) -> Option<String> {
    let host = host(nova, thing)?;
    let its = path(nova, thing).map(|it| far_page::plain(&it.to_string_lossy())).unwrap_or_default();
    let above = std::iter::successors(its.rsplit_once('/').map(|it| it.0), |it| it.rsplit_once('/').map(|it| it.0));
    let known = nova.see::<Files>().far.beside.places.get(&place).filter(|it| it.0 == host);
    let mut above = above.filter(|it| far_page::place(host, it) == place);
    above.next().map(Into::into).or_else(|| known.map(|it| it.1.clone()))
}

/// The path there of what the engine shows. None: it is not this page's computer, or no file of its folder.
pub fn named(nova: &Nova, thing: ThingId, address: &str) -> Option<String> {
    let far = far_page::of(address).filter(|it| far_page::may(&it.name))?;
    Some(format!("{}/{}", folder(nova, thing, far.place)?, far.name))
}

/// The engine wants this for a page.
pub fn wants(nova: &mut Nova, thing: ThingId, page: PageId, it: Wants) {
    let there = folder(nova, thing, it.place).filter(|_| far_page::may(&it.name));
    let Some((folder, host)) = there.zip(host(nova, thing)) else {
        return gives(nova, page, it.no, Err(Lacks::Shut));
    };
    let is_here =
        nova.desk.road_of(thing).and_then(|it| nova.desk.computer_at(it)).is_some_and(|it| it.reach == Reach::Here);
    let mine = mine(nova);
    mine.places.insert(it.place, (host, folder));
    // A picture that is another one each second. The one before is nobody's any more.
    let same = |old: &mut Want| {
        !is_here && old.page == page && (old.it.place, &old.it.name, old.it.part) == (it.place, &it.name, it.part)
    };
    let old: Vec<_> = mine.wants.extract_if(.., same).collect();
    let first = is_first(&it.name);
    let at = if first { mine.wants.partition_point(|it| is_first(&it.it.name)) } else { mine.wants.len() };
    mine.wants.insert(at, Want { thing, page, it });
    no_more(nova, old);
    goes_on(nova);
}

fn no_more(nova: &mut Nova, all: Vec<Want>) {
    all.into_iter().for_each(|it| gives(nova, it.page, it.it.no, Err(Lacks::Gone)));
}

/// The page begins to load something. It can still stay where it is.
pub fn loads(nova: &mut Nova, page: PageId) {
    if nova.see::<Files>().far.beside.wants.iter().any(|it| it.page == page) {
        let mine = mine(nova);
        let last = mine.wants.iter().filter(|it| it.page == page).map(|it| it.it.no).max();
        mine.leaves.extend(last.map(|it| (page, it)));
    }
}

/// And there it is now. What the one before waited for goes with that one.
pub fn goes(nova: &mut Nova, page: PageId, address: &str) {
    if !nova.see::<Files>().far.beside.leaves.contains_key(&page) {
        return;
    }
    let mine = mine(nova);
    let Some(last) = mine.leaves.remove(&page) else { return };
    let itself = far_page::of(address).map(|it| (it.place, it.name));
    let its = |it: &Want| itself.as_ref().is_some_and(|new| (new.0, &new.1) == (it.it.place, &it.it.name));
    let old = mine.wants.extract_if(.., |it| it.page == page && it.it.no <= last && !its(it)).collect();
    no_more(nova, old);
    goes_on(nova);
}

fn gives(nova: &mut Nova, page: PageId, no: u64, got: Result<Part, Lacks>) {
    #[cfg(test)]
    mine(nova).gave.push((no, got.clone()));
    pages::far_gives(nova, page, no, got);
}

/// Gives all that is here, and asks for what is not, for a few at once. A film and twenty pictures get theirs in turn, and a computer that is away
/// holds up nothing of another one.
fn goes_on(nova: &mut Nova) {
    let (now, clock) = (Instant::now(), nova.clock);
    let (mut asks, mut done) = (vec![], vec![]);
    let here = mine(nova);
    let (mut n, mut waits) = (0, HashMap::new());
    while n < here.wants.len() {
        let want = &here.wants[n];
        let waits = waits.entry(here.on(want)).or_insert(0);
        let kept = here.kept.entry((want.it.place, want.it.name.clone())).or_default();
        kept.used = clock;
        match kept.next(want.it.part, now) {
            Next::Gives(got) => {
                here.count += 1;
                kept.used(want.it.part, here.count);
                kept.turns = 0;
                let is = kept.is;
                done.push((here.wants.remove(n), is, got));
            }
            Next::Asks(all) => {
                if *waits < FILES {
                    asks.push((n, all.into_iter()));
                    *waits += 1;
                }
                n += 1;
            }
        }
    }
    let mut more = true;
    while std::mem::take(&mut more) {
        for (n, all) in &mut asks {
            let want = &nova.see::<Files>().far.beside.wants[*n];
            let Some(at) = all.next() else { continue };
            more = true;
            let (thing, key) = (want.thing, (want.it.place, want.it.name.clone()));
            asks_for(nova, thing, key, at, false);
        }
    }
    for (Want { thing, page, it }, is, got) in done {
        mine(nova).shows(thing, (it.place, it.name), Some(is), clock);
        gives(nova, page, it.no, got);
    }
    fits(nova);
}

/// `looks`: only whether somebody wrote it since this page has it in it.
fn asks_for(nova: &mut Nova, thing: ThingId, key: Key, at: u64, looks: bool) {
    let Some(road) = nova.desk.road_of(thing).map(str::to_owned) else { return };
    let here = nova.desk.computer_at(&road).is_some_and(|it| it.reach == Reach::Here && !it.room);
    let far = &mut nova.quiet::<Files>().far;
    let mine = &mut far.beside;
    if let Some(same) = mine.asked.values_mut().find(|it| it.key == key && it.at == at) {
        // One answer says it to all pages that look.
        if looks && !same.looks.is_empty() && !same.looks.contains(&thing) {
            same.looks.push(thing);
        }
        return;
    }
    // A look brings a few words only, so none has to wait for a piece.
    let many = mine.asked.values().filter(|it| it.road == road && it.looks.is_empty()).count();
    let free = here && (looks || many < mine.wide.get(&road).copied().unwrap_or(WIDE));
    let Some((_, folder)) = mine.places.get(&key.0).filter(|_| free) else { return };
    let name = format!("{folder}/{}", key.1);
    let looks = if looks { vec![thing] } else { vec![] };
    let id = far.next_id();
    far.beside.asked.insert(id, Asked { road: road.clone(), key, at, since: Instant::now(), looks });
    nova.ask_road(&road, Up::Get { id, get: Get::File { thing, name, at } });
}

/// Whether that was one of these questions.
pub fn hear(nova: &mut Nova, road: &str, id: u64, got: &Result<Answer, No>) -> bool {
    let clock = nova.clock;
    let mine = mine(nova);
    let Some(asked) = mine.asked.get(&id) else { return false };
    if asked.road != road {
        return true;
    }
    let Some(asked) = mine.asked.remove(&id) else { return true };
    let slow = asked.since.elapsed() > SLOW;
    let wide = mine.wide.entry(asked.road.clone()).or_insert(WIDE);
    *wide = if slow { (*wide / 2).max(2) } else { (*wide + 1).min(WIDE) };
    let took = match got {
        Ok(Answer::File(it)) => took(mine, &asked, it),
        Err(no) if no.code == NoCode::Forbidden => Err(Lacks::Shut),
        _ => Err(Lacks::Gone),
    };
    if !asked.looks.is_empty() {
        // Any other no says nothing of the file.
        if matches!(got, Ok(_) | Err(No { code: NoCode::Missing, .. })) {
            looked(nova, asked, took.ok());
        }
    } else if let Err(why) = took {
        // One that is not there breaks nothing: the page goes on with the rest.
        mine.kept.remove(&asked.key);
        let its = |it: &mut Want| (it.it.place, &it.it.name) == (asked.key.0, &asked.key.1);
        let all: Vec<_> = mine.wants.extract_if(.., its).collect();
        all.iter().for_each(|it| mine.shows(it.thing, asked.key.clone(), None, clock));
        all.into_iter().for_each(|it| gives(nova, it.page, it.it.no, Err(why)));
    }
    goes_on(nova);
    true
}

fn took(mine: &mut Beside, asked: &Asked, it: &FilePiece) -> Result<Is, Lacks> {
    // A link in the folder can lead out of it. Then what came goes nowhere.
    let folder = mine.places.get(&asked.key.0).map(|it| &it.1).ok_or(Lacks::Shut)?;
    far_page::below(folder, &it.path).ok_or(Lacks::Shut)?;
    let is = (it.written, it.size);
    if !asked.looks.is_empty() {
        return Ok(is);
    }
    let bytes = nova_pages::bytes(&it.piece);
    if bytes.is_empty() && it.at < it.size {
        return Err(Lacks::Gone);
    }
    mine.count += 1;
    let kept = mine.kept.entry(asked.key.clone()).or_default();
    kept.is_now(is);
    if !bytes.is_empty() {
        kept.pieces.insert(it.at, (Arc::new(bytes), mine.count));
    }
    Ok(is)
}

/// What was used longest ago goes, and nothing of a file that somebody waits for.
fn fits(nova: &mut Nova) {
    let mine = mine(nova);
    let mut weighs: usize = mine.kept.values().map(Kept::weighs).sum();
    if weighs <= KEEPS {
        return;
    }
    let mut many = HashMap::new();
    let waits = mine.wants.iter().filter(|it| {
        let many = many.entry(mine.on(it)).or_insert(0);
        *many += 1;
        *many <= FILES
    });
    let waits: HashSet<Key> = waits.map(|it| (it.it.place, it.it.name.clone())).collect();
    let old = mine.kept.iter().filter(|it| !waits.contains(it.0));
    let old = old.flat_map(|(key, it)| it.pieces.iter().map(move |(at, it)| (it.1, key.clone(), *at, it.0.len())));
    let mut old: Vec<_> = old.collect();
    old.sort_by_key(|it| it.0);
    for (_, key, at, long) in old {
        if weighs <= KEEPS {
            break;
        }
        weighs -= long;
        mine.kept.get_mut(&key).into_iter().for_each(|it| _ = it.pieces.remove(&at));
    }
}

/// Now and then while somebody sees the page: whether one of those that lie right beside it was written again.
pub fn looks(nova: &mut Nova, thing: ThingId) {
    let Some(at) = path(nova, thing).filter(|it| kind(nova, thing, it) == FileKind::Page) else { return };
    let (at, Some(host)) = (far_page::plain(&at.to_string_lossy()), host(nova, thing)) else { return };
    let (Some((folder, own)), here) = (parts(&at), &nova.see::<Files>().far.beside) else { return };
    let beside = |key: &Key| {
        here.places.get(&key.0).filter(|it| it.0 == host).is_some_and(|(_, there)| {
            let whole = format!("{there}/{}", key.1);
            whole.rsplit_once('/').is_some_and(|(its, name)| its == folder && name != own)
        })
    };
    let Some(has) = here.has.get(&thing) else { return };
    let mut all: Vec<_> = has.iter().filter(|it| beside(it.0)).map(|(key, it)| (rank(&key.1), it, key)).collect();
    // One that was another a moment ago first, for it may stand still now. Then who waited longest, so that each has its turn.
    all.sort_by(|a, b| {
        let turn = |it: &Shown| (it.other.is_none(), it.looked);
        let order = turn(a.1).cmp(&turn(b.1)).then(a.0.cmp(&b.0));
        order.then_with(|| b.1.at.total_cmp(&a.1.at)).then_with(|| a.2.1.cmp(&b.2.1))
    });
    let (words, pictures): (Vec<_>, Vec<_>) = all.into_iter().partition(|it| it.0 < Some(PICTURES));
    let many = WATCHES - pictures.len().min(WATCHES - WORDS);
    let all: Vec<_> = words.into_iter().take(many).chain(pictures).take(WATCHES).map(|it| it.2.clone()).collect();
    let mine = mine(nova);
    mine.count += 1;
    let now = mine.count;
    let has = mine.has.entry(thing).or_default();
    for key in &all {
        has.get_mut(key).into_iter().for_each(|it| it.looked = now);
    }
    all.into_iter().for_each(|key| asks_for(nova, thing, key, u64::MAX, true));
}

/// One that is being written counts when it has stood still for a moment, and one that is gone when it stays so. None: there
/// is none, or a link leads out.
fn looked(nova: &mut Nova, asked: Asked, is: Option<Is>) {
    let (mine, mut old) = (mine(nova), vec![]);
    for thing in asked.looks {
        let Some(it) = mine.has.get_mut(&thing).and_then(|it| it.get_mut(&asked.key)) else { continue };
        if it.is == is {
            it.other = None;
        } else if it.other.replace(is) == Some(is) {
            (it.is, it.other) = (is, None);
            old.push(thing);
        }
    }
    if old.is_empty() {
        return;
    }
    match (is, mine.kept.get_mut(&asked.key)) {
        (Some(is), Some(kept)) => kept.is_now(is),
        _ => _ = mine.kept.remove(&asked.key),
    }
    old.into_iter().for_each(|it| pages::again(nova, it));
}

/// The page goes into another window.
pub fn leaves(nova: &mut Nova, thing: ThingId, page: Option<PageId>) -> Goes {
    let mine = mine(nova);
    Goes {
        wants: mine.wants.extract_if(.., |it| Some(it.page) == page).map(|it| it.it).collect(),
        places: mine.places.clone(),
        has: mine.has.remove(&thing).unwrap_or_default(),
    }
}

/// And it is in this one now. What it waits for it says itself.
pub fn comes(nova: &mut Nova, thing: ThingId, mut it: Goes) {
    let (clock, mine) = (nova.clock, mine(nova));
    mine.places.extend(it.places);
    if !it.has.is_empty() {
        it.has.values_mut().for_each(|it| (it.at, it.looked) = (clock, 0));
        mine.has.insert(thing, it.has);
    }
}

/// This road leads there no more, or to another computer.
pub fn ended(nova: &mut Nova, road: &str) {
    let beside = mine(nova);
    beside.asked.retain(|_, it| it.road != road);
    beside.wide.remove(road);
    let its = |it: &Want| nova.desk.road_of(it.thing).is_none_or(|it| it == road);
    let gone: Vec<_> =
        nova.see::<Files>().far.beside.wants.iter().filter(|&it| its(it)).map(|it| (it.page, it.it.no)).collect();
    mine(nova).wants.retain(|it| !gone.contains(&(it.page, it.it.no)));
    gone.into_iter().for_each(|(page, no)| gives(nova, page, no, Err(Lacks::Away)));
}

/// Before each picture. `open`: the pages that are open. Gives when there is something to say though nothing happens.
pub fn turn(nova: &mut Nova, open: &HashMap<ThingId, Option<PageId>>) -> Option<f64> {
    let clock = nova.clock;
    if nova.see::<Files>().far.is_empty() {
        return None;
    }
    let beside = mine(nova);
    let waited = beside.wants.len();
    beside.wants.retain(|it| cfg!(test) || open.values().any(|id| *id == Some(it.page)));
    beside.leaves.retain(|it, _| beside.wants.iter().any(|want| want.page == *it));
    beside.has.retain(|it, _| open.contains_key(it));
    beside.kept.retain(|_, it| clock - it.used <= STAYS);
    // Its computer is back, or a page that went made room.
    if waited > 0 {
        goes_on(nova);
    }
    let far = &nova.see::<Files>().far;
    let mut busy: Vec<_> = far.beside.wants.iter().map(|it| it.thing).chain(far.first_waits()).collect();
    busy.retain(|it| path(nova, *it).is_some_and(|at| FileKind::of(&at.to_string_lossy()) == FileKind::Page));
    let mut now: HashMap<_, _> = HashMap::new();
    for thing in busy {
        let since = far.beside.waits.get(&thing).map_or(clock, |it| it.0);
        now.insert(thing, (since, clock - since >= SAYS));
    }
    let due = now.values().filter(|it| !it.1).map(|it| it.0 + SAYS).reduce(f64::min);
    mine(nova).waits = now;
    // Also when nothing came or went but the computer itself. Only what one sees is news.
    let lines = |it: ThingId| says(nova, it, true).map(|says| (it, says));
    let said: HashMap<_, _> = nova.see::<Files>().far.pages().filter_map(lines).collect();
    if said != nova.see::<Files>().far.beside.said {
        nova.my::<Files>().far.beside.said = said;
    }
    due
}

/// Where it lies, or what one waits for.
pub fn says(nova: &Nova, thing: ThingId, page: bool) -> Option<String> {
    let name = far::on(nova, thing)?;
    let gone = nova.desk.computer_for(thing).filter(|it| it.reach == Reach::Away).map(|it| it.is_gone());
    let comes = || nova.see::<Files>().far.beside.waits.get(&thing).is_some_and(|it| it.1);
    Some(match page {
        true if let Some(is) = gone => format!("{name} {is}"),
        true if comes() => format!("Loading from {name}"),
        _ => format!("on {name}"),
    })
}

/// The questions on their way there: each with the whole path and from where on.
#[cfg(test)]
pub fn asked(nova: &Nova, road: &str) -> Vec<(u64, String, u64)> {
    let mine = &nova.see::<Files>().far.beside;
    let whole = |it: &Asked| format!("{}/{}", mine.places[&it.key.0].1, it.key.1);
    let there = mine.asked.iter().filter(|it| it.1.road == road);
    let mut all: Vec<_> = there.map(|(id, it)| (*id, whole(it), it.at)).collect();
    all.sort();
    all
}

/// What the page got, by its own numbers.
#[cfg(test)]
pub fn gave(nova: &mut Nova) -> Vec<(u64, Result<Part, Lacks>)> {
    std::mem::take(&mut mine(nova).gave)
}

/// As if all that is on its way had been for a while.
#[cfg(test)]
pub fn takes_long(nova: &mut Nova) {
    let long = Instant::now().checked_sub(2 * SLOW).expect("this computer runs for longer than that");
    mine(nova).asked.values_mut().for_each(|it| it.since = long);
}

/// As if nobody had looked for a while.
#[cfg(test)]
pub fn grows_old(nova: &mut Nova) {
    let old = Instant::now().checked_sub(2 * LOOKS);
    mine(nova).kept.values_mut().for_each(|it| it.sure = old.filter(|_| it.sure.is_some()));
}
