//! What lies beside a page of another computer: its pictures, films, styles and scripts. The engine of the browser asks for
//! each of them, and it is fetched over the line a piece at a time, a few at once, so that a talk goes on meanwhile. What
//! has come stays for a while and is shown again without the line, once that computer says that nobody wrote it since.
//!
//! The page gets what lies in its folder and below. That computer says where a file really lies, and one that a link leads
//! out to is not handed on.

use std::collections::{BTreeMap, HashMap};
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
/// So many files beside a page are looked at again and again.
const WATCHES: usize = 10;
/// Whoever writes one of these changes how the page looks: as for one that lies here.
const ENDS: [&str; 7] = ["css", "js", "png", "jpg", "jpeg", "svg", "json"];
/// So long something may be on its way before that is said, in seconds.
const SAYS: f64 = 0.5;
/// A file that is another one with each piece is being written all the time.
const TURNS: u32 = 20;

type Is = (Ms, u64);
/// A folder and what is called so in it.
type Key = (Uuid, String);

pub struct Beside {
    /// The folders of the pages that were here. A page can go to a site and come back.
    places: HashMap<Uuid, (HostId, String)>,
    wants: Vec<Want>,
    asked: HashMap<u64, Asked>,
    kept: HashMap<Key, Kept>,
    /// How often a piece was used, for the order among them.
    count: u64,
    wide: usize,
    /// Since when a page waits, and what its line says of that.
    waits: HashMap<ThingId, (f64, bool)>,
    /// What each line says now.
    said: HashMap<ThingId, String>,
    #[cfg(test)]
    gave: Vec<(u64, Result<Part, Lacks>)>,
}

impl Default for Beside {
    fn default() -> Self {
        Self {
            places: HashMap::new(),
            wants: vec![],
            asked: HashMap::new(),
            kept: HashMap::new(),
            count: 0,
            wide: WIDE,
            waits: HashMap::new(),
            said: HashMap::new(),
            #[cfg(test)]
            gave: vec![],
        }
    }
}

impl Beside {
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.waits.is_empty() && self.said.is_empty() && self.wants.is_empty()
    }

    /// Of how many files something is here, and how much that is together.
    pub fn weighs(&self) -> (usize, usize) {
        let all = self.kept.values().map(Kept::weighs).filter(|it| *it > 0);
        (all.clone().count(), all.sum())
    }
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
    /// Nobody waits for it: it is only looked at whether somebody wrote it, for this page.
    looks: Option<ThingId>,
}

#[derive(Default)]
struct Kept {
    is: Is,
    pieces: BTreeMap<u64, (Arc<Vec<u8>>, u64)>,
    /// When its computer said last that it is this one.
    sure: Option<Instant>,
    /// As what it was seen when it was looked at last, if that is another one.
    other: Option<Is>,
    turns: u32,
    /// In seconds of the window.
    used: f64,
    /// A page has it in it, and is loaded again when somebody writes it.
    looked: bool,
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
        (self.sure, self.other) = (Some(Instant::now()), None);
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
        let (from, to) = part.map_or((0, u64::MAX), |it| (it.0, it.1.unwrap_or(it.0 + 4 * PIECE)));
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
    let mine = mine(nova);
    mine.places.insert(it.place, (host, folder));
    mine.wants.push(Want { thing, page, it });
    goes_on(nova);
}

fn gives(nova: &mut Nova, page: PageId, no: u64, got: Result<Part, Lacks>) {
    #[cfg(test)]
    mine(nova).gave.push((no, got.clone()));
    pages::far_gives(nova, page, no, got);
}

/// Gives what is here, and asks for what is not. A film and twenty pictures get theirs in turn.
fn goes_on(nova: &mut Nova) {
    let (now, clock) = (Instant::now(), nova.clock);
    let (mut asks, mut done) = (vec![], vec![]);
    let mine = mine(nova);
    let mut n = 0;
    while n < mine.wants.len().min(FILES) {
        let want = &mine.wants[n];
        let kept = mine.kept.entry((want.it.place, want.it.name.clone())).or_default();
        kept.used = clock;
        match kept.next(want.it.part, now) {
            Next::Gives(got) => {
                mine.count += 1;
                kept.used(want.it.part, mine.count);
                kept.turns = 0;
                let want = mine.wants.remove(n);
                done.push((want.page, want.it.no, got));
            }
            Next::Asks(all) => {
                asks.push((n, all.into_iter()));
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
            asks_for(nova, thing, key, at, None);
        }
    }
    done.into_iter().for_each(|(page, no, got)| gives(nova, page, no, got));
    fits(nova);
}

fn asks_for(nova: &mut Nova, thing: ThingId, key: Key, at: u64, looks: Option<ThingId>) {
    let Some(road) = nova.desk.road_of(thing).map(str::to_owned) else { return };
    let here = nova.desk.computer_at(&road).is_some_and(|it| it.reach == Reach::Here && !it.room);
    let far = &mut nova.quiet::<Files>().far;
    let mine = &mut far.beside;
    let busy = mine.asked.len() >= mine.wide || mine.asked.values().any(|it| it.key == key && it.at == at);
    let Some((_, folder)) = mine.places.get(&key.0).filter(|_| here && !busy) else { return };
    let name = format!("{folder}/{}", key.1);
    let id = far.next_id();
    far.beside.asked.insert(id, Asked { road: road.clone(), key, at, since: Instant::now(), looks });
    nova.ask_road(&road, Up::Get { id, get: Get::File { thing, name, at } });
}

/// Whether that was one of these questions.
pub fn hear(nova: &mut Nova, road: &str, id: u64, got: &Result<Answer, No>) -> bool {
    let mine = mine(nova);
    let Some(asked) = mine.asked.get(&id) else { return false };
    if asked.road != road {
        return true;
    }
    let Some(asked) = mine.asked.remove(&id) else { return true };
    let slow = asked.since.elapsed() > SLOW;
    mine.wide = if slow { (mine.wide / 2).max(2) } else { (mine.wide + 1).min(WIDE) };
    let lacks = match got {
        Ok(Answer::File(it)) => took(mine, &asked, it).err(),
        Err(no) if no.code == NoCode::Forbidden => Some(Lacks::Shut),
        _ => Some(Lacks::Gone),
    };
    if let Some(thing) = asked.looks {
        let is = if let Ok(Answer::File(it)) = got { (it.written, it.size) } else { Is::default() };
        looked(nova, thing, asked.key, is);
    } else if let Some(why) = lacks {
        // One that is not there breaks nothing: the page goes on with the rest.
        mine.kept.remove(&asked.key);
        let its = |it: &mut Want| (it.it.place, &it.it.name) == (asked.key.0, &asked.key.1);
        let all: Vec<_> = mine.wants.extract_if(.., its).collect();
        all.into_iter().for_each(|it| gives(nova, it.page, it.it.no, Err(why)));
    }
    goes_on(nova);
    true
}

fn took(mine: &mut Beside, asked: &Asked, it: &FilePiece) -> Result<(), Lacks> {
    // A link in the folder can lead out of it. Then what came goes nowhere.
    let folder = mine.places.get(&asked.key.0).map(|it| &it.1).ok_or(Lacks::Shut)?;
    far_page::below(folder, &it.path).ok_or(Lacks::Shut)?;
    if asked.looks.is_some() {
        return Ok(());
    }
    let bytes = nova_pages::bytes(&it.piece);
    if bytes.is_empty() && it.at < it.size {
        return Err(Lacks::Gone);
    }
    mine.count += 1;
    let kept = mine.kept.entry(asked.key.clone()).or_default();
    kept.is_now((it.written, it.size));
    if !bytes.is_empty() {
        kept.pieces.insert(it.at, (Arc::new(bytes), mine.count));
    }
    Ok(())
}

/// What was used longest ago goes, and nothing of a file that somebody waits for.
fn fits(nova: &mut Nova) {
    let mine = mine(nova);
    let mut weighs: usize = mine.kept.values().map(Kept::weighs).sum();
    if weighs <= KEEPS {
        return;
    }
    let waits = |key: &Key| mine.wants.iter().take(FILES).any(|it| (it.it.place, &it.it.name) == (key.0, &key.1));
    let old = mine.kept.iter().filter(|it| !waits(it.0));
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
        let (_, there) = here.places.get(&key.0).filter(|it| it.0 == host)?;
        let whole = format!("{there}/{}", key.1);
        let (its, name) = whole.rsplit_once('/')?;
        let end = name.rsplit_once('.').map(|it| it.1.to_ascii_lowercase());
        (its == folder && name != own && end.is_some_and(|it| ENDS.contains(&&*it))).then_some(())
    };
    let mut all: Vec<_> = here.kept.iter().filter(|it| it.1.sure.is_some() && beside(it.0).is_some()).collect();
    all.sort_by(|a, b| b.1.used.total_cmp(&a.1.used).then_with(|| a.0.1.cmp(&b.0.1)));
    let all: Vec<_> = all.into_iter().map(|it| it.0.clone()).collect();
    for (n, key) in all.into_iter().enumerate() {
        mine(nova).kept.get_mut(&key).into_iter().for_each(|it| it.looked = n < WATCHES);
        if n < WATCHES {
            asks_for(nova, thing, key, u64::MAX, Some(thing));
        }
    }
}

/// One that is being written counts when it has stood still for a moment.
fn looked(nova: &mut Nova, thing: ThingId, key: Key, is: Is) {
    let Some(kept) = mine(nova).kept.get_mut(&key).filter(|it| it.sure.is_some()) else { return };
    if kept.is == is {
        kept.other = None;
    } else if kept.other.replace(is) == Some(is) {
        kept.is_now(is);
        pages::again(nova, thing);
    }
}

/// The page goes into another window, and what it still waits for with it.
pub fn leaves(nova: &mut Nova, page: PageId) -> Vec<Wants> {
    mine(nova).wants.extract_if(.., |it| it.page == page).map(|it| it.it).collect()
}

/// This road leads there no more, or to another computer.
pub fn ended(nova: &mut Nova, road: &str) {
    mine(nova).asked.retain(|_, it| it.road != road);
    let its = |it: &Want| nova.desk.road_of(it.thing).is_none_or(|it| it == road);
    let gone: Vec<_> =
        nova.see::<Files>().far.beside.wants.iter().filter(|&it| its(it)).map(|it| (it.page, it.it.no)).collect();
    mine(nova).wants.retain(|it| !gone.contains(&(it.page, it.it.no)));
    gone.into_iter().for_each(|(page, no)| gives(nova, page, no, Err(Lacks::Away)));
}

/// Before each picture. `there`: the pages that are open. Gives when there is something to say though nothing happens.
pub fn turn(nova: &mut Nova, there: impl Fn(PageId) -> bool) -> Option<f64> {
    let clock = nova.clock;
    let far = &nova.see::<Files>().far;
    if far.is_empty() {
        return None;
    }
    let stands = far.pages().next().is_some();
    let beside = mine(nova);
    let waited = beside.wants.len();
    beside.wants.retain(|it| cfg!(test) || there(it.page));
    beside.kept.retain(|_, it| {
        let old = clock - it.used > STAYS;
        if old {
            it.pieces.clear();
        }
        // A page can stand there for hours, and is still loaded again when one of these is written.
        !old || stands && it.looked
    });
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
    let away = || nova.desk.computer_for(thing).is_some_and(|it| it.reach == Reach::Away);
    let comes = || nova.see::<Files>().far.beside.waits.get(&thing).is_some_and(|it| it.1);
    Some(match page {
        true if away() => format!("{name} is away"),
        true if comes() => format!("Coming from {name}"),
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
