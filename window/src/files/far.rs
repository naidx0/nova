//! A file that lies on another computer. It is read over the line for as long as somebody looks at it, a piece after the
//! other, so that what has come stays when the line breaks. Nothing of it stays here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, UNIX_EPOCH};

use nova_desk::{Reach, View};
use nova_model::files::{self, FileKind};
use nova_model::{FilePiece, Get, Got as Answer, ItemId, Kind, Ms, No, NoCode, STOP_WAITS, ThingId, Up, far_page};

use super::read::{self, Got, Reading, SIDE, Seen, Stamps};
use super::{Files, beside, came, kind, path, shots};
use crate::lately::{Kept, Lately};
use crate::nova::{Nova, Post, now};
use crate::shown::pictures::{self, Wants};
use crate::talk::sees;

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 44;
/// How often it is asked whether somebody wrote it again.
pub const LOOKS: Duration = Duration::from_secs(2);
/// The largest file that comes from another computer.
pub const LARGE: u64 = 32 << 20;
/// So many bytes of whole pictures stay for who goes to and fro among them.
const KEEPS: usize = 64 << 20;
/// And the largest that comes only for its place in an answer, from an engine that does not make it small.
const SHOT: u64 = 8 << 20;
const NO_PICTURE: &str = "Can't show this as a picture";
/// So many small ones are on their way from one computer at once.
const TWO: usize = 2;

#[derive(Default)]
pub struct Far {
    asked: u64,
    /// The last file requested in each talk, by request id until its computer answers.
    opens: HashMap<u64, Opening>,
    all: HashMap<ThingId, It>,
    /// Small ones by their question: from which road, and what they are.
    small: HashMap<u64, (String, Small)>,
    /// Those that do not know the question yet, until they come back.
    old: HashSet<String>,
    /// And those from which the pictures of an answer come as whole files.
    whole: HashSet<String>,
    /// Whole pictures that an agent saw. Nobody writes them again.
    seen: Lately<String, Whole, { usize::MAX }, KEEPS>,
    /// What the pages want that lies beside them.
    pub beside: beside::Beside,
}

impl Far {
    pub fn next_id(&mut self) -> u64 {
        self.asked += 1;
        MINE + self.asked
    }

    /// The files of which nothing is there yet.
    pub fn first_waits(&self) -> impl Iterator<Item = ThingId> {
        self.all.iter().filter(|(_, it)| it.waits.is_some() && it.shown.is_none()).map(|it| *it.0)
    }

    /// Nothing of another computer is open, and nothing of one is kept.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.beside.is_empty()
    }

    /// The files that are pages, also one that is on its way.
    pub fn pages(&self) -> impl Iterator<Item = ThingId> {
        self.all.iter().filter(|(_, it)| FileKind::of(&it.name) == FileKind::Page).map(|it| *it.0)
    }
}

impl Far {
    /// How many files of other computers are here, and how large they are together.
    pub fn weighs(&self) -> (usize, usize) {
        let ((many, bytes), (more, theirs)) = (self.seen.weighs(), self.beside.weighs());
        let open = self.all.values().map(|it| it.bytes.len()).filter(|it| *it > 0);
        (many + more + open.clone().count(), bytes + theirs + open.sum::<usize>())
    }
}

/// When it was written and how large it is, and what is in it.
type Whole = ((Ms, u64), Arc<Vec<u8>>);

impl Kept for Whole {}

#[derive(Clone)]
enum Small {
    /// What an agent there saw, and for which place.
    Step((String, usize)),
    /// A picture that an answer names, made for its place there.
    Shot(Wants),
    /// The same as a file: when it was written and how large it is, and what has come of it.
    Whole(Wants, (Ms, u64), Vec<u8>),
}

struct Opening {
    /// When it was pressed.
    at: Ms,
    road: String,
    from: ThingId,
    front: View,
    apart: Option<bool>,
}

#[derive(Default)]
struct It {
    /// The file that this page shows now. The one before it is not this one.
    name: String,
    /// The question that has no answer yet.
    waits: Option<u64>,
    is: (Ms, u64),
    bytes: Arc<Vec<u8>>,
    /// As what it was shown last, or why it was not.
    shown: Option<(FileKind, (Ms, u64))>,
    no: Option<String>,
    lies: Option<Lies>,
    /// It is being read from what came.
    reads: bool,
    /// Where it really lies there.
    real: Option<String>,
    /// It stands there as a page.
    page: bool,
}

/// The engine of the browser reads files only. It has this one until the tab goes.
struct Lies(PathBuf);

impl Drop for Lies {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap_or(&self.0));
    }
}

/// The name of the computer this lies on, when that is another one.
pub fn on(nova: &Nova, thing: ThingId) -> Option<&str> {
    nova.desk.computer_for(thing).filter(|_| !nova.desk.is_here(thing)).map(|it| it.name)
}

/// What a file needs of the disk while it is read. Each window has its own.
fn folder(data: &Path, small: bool, no: u32) -> PathBuf {
    data.join(match no {
        _ if small => "far-over".into(),
        ..=1 => "far".into(),
        _ => format!("far-{no}"),
    })
}

/// A window that was killed could not take away what lay there.
pub fn clear(data: &Path, small: bool, no: u32) {
    let _ = std::fs::remove_dir_all(folder(data, small, no));
}

/// Where the engine of the browser finds it.
pub fn lies(nova: &Nova, thing: ThingId) -> Option<String> {
    let it = nova.see::<Files>().far.all.get(&thing)?;
    if let Some(it) = &it.lies {
        return Some(files::file_url(&it.0.to_string_lossy()));
    }
    // A page is no copy: what lies beside it belongs to it. And it comes back to where it was in itself.
    let at = path(nova, thing).filter(|at| it.page && Path::new(&it.name) == at)?;
    let Kind::Page { url, .. } = &nova.desk.thing(thing)?.kind else { return None };
    let own =
        (kind(nova, thing, &at) == FileKind::Page).then(|| beside::lies(nova, thing, it.real.as_ref()?)).flatten()?;
    Some(own + behind(url))
}

/// What an address says behind the name of its file: `?tab=2`, `#prices`.
fn behind(address: &str) -> &str {
    address.find(['?', '#']).map_or("", |at| &address[at..])
}

pub use beside::{Goes, comes, goes, leaves, loads, named, turn, wants};

/// The page wrote this address itself, `/about` say. It is still the file that it was, for each file has a host of its own.
pub fn is_written(address: &str) -> bool {
    far_page::of(address).is_some_and(|it| it.right.is_some() || it.name.is_empty())
}

/// What a page is called that the engine has at this address: by its file there.
pub fn at(nova: &Nova, thing: ThingId, address: &str) -> Option<String> {
    named(nova, thing, address).map(|it| files::file_url(&it) + behind(address))
}

/// A copy of it lies here for the engine, and where that lies is nobody's business.
pub fn is_copy(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Files>().far.all.get(&thing).is_some_and(|it| it.lies.is_some())
}

fn ask(nova: &mut Nova, thing: ThingId, name: String, at: u64) -> Option<u64> {
    let road = nova.desk.road_to(thing)?;
    let computer = nova.desk.computer_at(road)?;
    // While a line is being made the question waits for it, and goes once.
    if computer.room || computer.reach == Reach::Away || nova.desk.is_here(thing) {
        return None;
    }
    let road = road.to_owned();
    let id = nova.my::<Files>().far.next_id();
    nova.ask_road(&road, Up::Get { id, get: Get::File { thing, name, at } });
    Some(id)
}

/// A press on a name in a talk. Only its computer knows which file that is, and whether it is there.
pub fn open(nova: &mut Nova, from: ThingId, name: String, alone: bool) {
    if nova.desk.computer_for(from).is_some_and(|it| it.room) {
        return nova.tell(OWNER);
    }
    match ask(nova, from, name, u64::MAX) {
        Some(id) => {
            let apart = nova.desk.in_a_tab().or(alone.then_some(true));
            let front = nova.desk.front();
            let Some(road) = nova.desk.road_to(from).map(str::to_owned) else { return };
            // Following a link keeps a sidebar visit open while its file is on the way.
            nova.act(|d| d.keep_tab(View::Thing(from)));
            let opens = &mut nova.my::<Files>().far.opens;
            opens.retain(|_, pending| pending.from != from);
            opens.insert(id, Opening { at: now(), road, from, front, apart });
        }
        None => {
            let name = on(nova, from).unwrap_or("The other computer").to_owned();
            let is = nova.desk.computer_for(from).map_or("is offline", |it| it.is_gone());
            nova.tell(if nova.desk.road_to(from).is_some() {
                format!("{name} {is}")
            } else {
                format!("Its files are on {name}. Open it there")
            });
        }
    }
}

/// That computer is away after all. What was pressed there is over, also once it is back.
pub fn away(nova: &mut Nova, road: &str) {
    drops(nova, |it| it.road == road, "is offline");
}

/// A press counts for half a minute. Hours later its file would come in front of what one does then, and take the keyboard.
/// Gives when the next one is over.
pub fn gives_up(nova: &mut Nova) -> Option<f64> {
    let now = now();
    let late = |it: &Opening| it.at + STOP_WAITS <= now;
    if nova.see::<Files>().far.opens.values().any(late) {
        drops(nova, late, "isn't responding");
    }
    let next = nova.see::<Files>().far.opens.values().map(|it| it.at + STOP_WAITS).min()?;
    Some(nova.clock + (next - now) as f64 / 1_000.0)
}

fn drops(nova: &mut Nova, which: impl Fn(&Opening) -> bool, is: &str) {
    let over: Vec<_> = nova.quiet::<Files>().far.opens.extract_if(|_, it| which(it)).map(|it| it.1.from).collect();
    if let Some(from) = over.first() {
        let name = on(nova, *from).unwrap_or("The other computer").to_owned();
        nova.tell(format!("{name} {is}"));
    }
}

/// What an agent on that computer saw can be asked for: it is the person's own, and new enough.
pub fn sends(nova: &Nova, thing: ThingId) -> bool {
    let old = &nova.see::<Files>().far.old;
    nova.desk.computer_for(thing).is_some_and(|it| !it.room && !it.road.is_some_and(|road| old.contains(road)))
}

/// So many small ones can be asked for now.
pub fn free(nova: &Nova, thing: ThingId) -> usize {
    let there = |road: &&str| nova.desk.computer_at(road).is_some_and(|it| it.reach == Reach::Here);
    let Some(road) = nova.desk.road_of(thing).filter(there).filter(|_| sends(nova, thing)) else { return 0 };
    left(nova, road)
}

fn left(nova: &Nova, road: &str) -> usize {
    TWO.saturating_sub(nova.see::<Files>().far.small.values().filter(|it| it.0 == road).count())
}

/// The road to a computer of the person that is here now, for what an answer names.
fn road_for_shots(nova: &Nova, thing: ThingId) -> Option<&str> {
    let road = nova.desk.road_to(thing).filter(|_| !nova.desk.is_here(thing))?;
    nova.desk.computer_at(road).filter(|it| !it.room && it.reach == Reach::Here).map(|_| road)
}

/// So many pictures of its answers can be asked for now, beside all else that is small.
pub fn free_for_shots(nova: &Nova, thing: ThingId) -> usize {
    road_for_shots(nova, thing).map_or(0, |road| left(nova, road))
}

/// Why the pictures of its answers cannot come now. Nothing while a link is being made.
pub fn keeps_shots(nova: &Nova, thing: ThingId) -> Option<String> {
    let computer = nova.desk.computer_for(thing)?;
    if computer.room {
        return Some(OWNER.into());
    }
    let away = computer.reach == Reach::Away || nova.desk.road_to(thing).is_none();
    away.then(|| format!("On {}, which {}", computer.name, computer.is_gone()))
}

/// The picture that an answer names, for its place.
pub fn asks_shot(nova: &mut Nova, wants: Wants) {
    let road = road_for_shots(nova, wants.talk()).filter(|road| left(nova, road) > 0).map(str::to_owned);
    let Some(road) = road else { return pictures::not_yet(nova, &wants) };
    let is = if nova.see::<Files>().far.whole.contains(&road) {
        Small::Whole(wants, (0, 0), vec![])
    } else {
        Small::Shot(wants)
    };
    asks(nova, road, is);
}

fn asks(nova: &mut Nova, road: String, is: Small) {
    let (wants, at) = match &is {
        Small::Step(_) => return,
        Small::Shot(it) => (it, None),
        Small::Whole(it, _, bytes) => (it, Some(bytes.len() as u64)),
    };
    let (thing, name) = (wants.talk(), wants.name());
    let get = match at {
        None => Get::Picture { thing, name, dots: wants.dots },
        Some(at) => Get::File { thing, name, at },
    };
    let far = &mut nova.quiet::<Files>().far;
    let id = far.next_id();
    far.small.insert(id, (road.clone(), is));
    nova.ask_road(&road, Up::Get { id, get });
}

/// What came of a picture that an answer names.
fn shot_came(nova: &mut Nova, road: &str, is: Small, got: Result<Answer, No>) {
    let (wants, whole) = match is {
        Small::Step(place) => return small_came(nova, road, place, got),
        Small::Shot(wants) => (wants, None),
        Small::Whole(wants, is, bytes) => (wants, Some((is, bytes))),
    };
    let piece = match got {
        Ok(Answer::File(it)) => it,
        Err(no) if no.code == NoCode::Missing => return pictures::is_gone(nova, wants),
        // An engine from before this question. From now on it is asked for the files.
        Err(no) if no.code == NoCode::Invalid && whole.is_none() => {
            nova.quiet::<Files>().far.whole.insert(road.into());
            return asks(nova, road.into(), Small::Whole(wants, (0, 0), vec![]));
        }
        _ => return pictures::is_not(nova, wants, NO_PICTURE),
    };
    let bytes = nova_pages::bytes(&piece.piece);
    let Some((is, mut all)) = whole else {
        if bytes.is_empty() {
            return asks(nova, road.into(), Small::Whole(wants, (0, 0), vec![]));
        }
        return pictures::is_there(nova, wants, bytes);
    };
    let now = (piece.written, piece.size);
    if !all.is_empty() && now != is {
        // Somebody wrote it again meanwhile, so it is asked for anew.
        return pictures::not_yet(nova, &wants);
    }
    all.extend(&bytes);
    if pictures::kind(&all).is_none() || bytes.is_empty() {
        pictures::is_not(nova, wants, NO_PICTURE);
    } else if piece.size > SHOT {
        pictures::is_not(nova, wants, "Large file. Click to load");
    } else if (all.len() as u64) < piece.size {
        asks(nova, road.into(), Small::Whole(wants, now, all));
    } else {
        pictures::is_there(nova, wants, all);
    }
}

/// The small one of this step, for this place.
pub fn asks_small(nova: &mut Nova, thing: ThingId, item: ItemId, place: (String, usize)) {
    let road = nova.desk.road_of(thing).filter(|_| free(nova, thing) > 0).map(str::to_owned);
    let Some(road) = road else { return sees::not_yet(nova, &place) };
    let far = &mut nova.quiet::<Files>().far;
    let id = far.next_id();
    far.small.insert(id, (road.clone(), Small::Step(place)));
    nova.ask_road(&road, Up::Get { id, get: Get::Seen { thing, item } });
}

fn small_came(nova: &mut Nova, road: &str, place: (String, usize), got: Result<Answer, No>) {
    match got {
        Ok(Answer::File(it)) => sees::came_small(nova, place, nova_pages::bytes(&it.piece)),
        Err(no) if no.code == NoCode::Missing => sees::was_read(nova, place, None),
        // An engine from before this question. The lines stand alone, as they did.
        Err(no) if no.code == NoCode::Invalid => {
            nova.my::<Files>().far.old.insert(road.into());
            sees::not_yet(nova, &place);
        }
        _ => sees::only_large(nova, place.0),
    }
}

/// The small ones that are on their way, in the order in which they were asked for.
#[cfg(test)]
pub fn asked(nova: &Nova) -> Vec<(u64, String)> {
    let step = |it: &Small| if let Small::Step(place) = it { Some(place.0.clone()) } else { None };
    let small = nova.see::<Files>().far.small.iter();
    let mut all: Vec<_> = small.filter_map(|(id, it)| Some((*id, step(&it.1)?))).collect();
    all.sort();
    all
}

/// The question for the file of this page.
#[cfg(test)]
pub fn waits(nova: &Nova, page: ThingId) -> Option<u64> {
    nova.see::<Files>().far.all.get(&page)?.waits
}

#[cfg(test)]
pub fn looks(nova: &mut Nova, page: ThingId) {
    look(nova, page);
}

/// Before each picture. Whoever was too old may be a newer one when it comes back.
pub fn rests(nova: &mut Nova) {
    let now = nova.clock;
    nova.quiet::<Files>().far.seen.rests(now, |_| false);
    let here = |road: &String| nova.desk.computer_at(road).is_some_and(|it| it.reach == Reach::Here);
    let far = &nova.see::<Files>().far;
    let gone: Vec<_> = far.old.union(&far.whole).filter(|it| !here(it)).cloned().collect();
    for road in gone {
        let far = &mut nova.my::<Files>().far;
        far.old.remove(&road);
        far.whole.remove(&road);
    }
}

/// A temporary break retries the same requests. An unlinked or replaced computer cannot answer them.
pub fn cancel_opens(nova: &mut Nova, road: &str) {
    beside::ended(nova, road);
    let small = nova.see::<Files>().far.small.iter().filter(|it| it.1.0 == road);
    for (id, is) in small.map(|(id, it)| (*id, it.1.clone())).collect::<Vec<_>>() {
        nova.quiet::<Files>().far.small.remove(&id);
        match is {
            Small::Step(place) => sees::not_yet(nova, &place),
            Small::Shot(wants) | Small::Whole(wants, ..) => pictures::not_yet(nova, &wants),
        }
    }
    nova.quiet::<Files>().far.opens.retain(|_, pending| pending.road != road);
}

/// A link that only broke asks again by itself. This one is taken away, and nobody answers any more what was asked on it.
pub fn ended(nova: &mut Nova, road: &str) {
    let far = &nova.see::<Files>().far;
    let large: Vec<_> = far.all.keys().copied().filter(|it| nova.desk.road_of(*it) == Some(road)).collect();
    cancel_opens(nova, road);
    let far = &mut nova.quiet::<Files>().far;
    far.all.iter_mut().filter(|it| large.contains(it.0)).for_each(|it| it.1.waits = None);
}

/// Looks now and then for as long as somebody holds `alive`.
pub fn start(thing: ThingId, alive: Weak<()>, post: Post) {
    std::thread::spawn(move || {
        while alive.strong_count() > 0 {
            post.send(move |n| look(n, thing));
            std::thread::sleep(LOOKS);
        }
    });
}

fn look(nova: &mut Nova, thing: ThingId) {
    beside::looks(nova, thing);
    let there: Vec<_> = nova
        .see::<Files>()
        .far
        .all
        .keys()
        .copied()
        .filter(|it| nova.desk.thing(*it).is_some_and(|t| !t.settled))
        .collect();
    let Some(at) = path(nova, thing) else { return };
    let (name, now) = (at.to_string_lossy().into_owned(), nova.clock);
    let there_yet = shots::among(nova, thing).map(|(talk, at, all)| sees::is_there(nova, talk, &all[at]));
    let has_it = has(nova, thing);
    let far = &mut nova.my::<Files>().far;
    far.all.retain(|it, _| there.contains(it) || *it == thing);
    let it = far.all.entry(thing).or_default();
    if it.name != name {
        let kept = far.seen.get(&name, now).cloned();
        let has = kept.is_some();
        let (is, bytes) = kept.unwrap_or_default();
        *it = It { name, is, bytes, ..It::default() };
        if has {
            return show(nova, thing);
        }
        if there_yet.is_some() {
            // The one before it does not stand under the name of this one.
            blank(nova, thing, COMES);
        }
    } else if it.shown.is_some() && !has_it && it.bytes.len() as u64 == it.is.1 {
        // Nobody saw it for a while, so it was let go. What came is still here.
        return show(nova, thing);
    } else if there_yet.is_some() && it.shown.is_some() {
        // Nobody writes it again.
        return;
    }
    if there_yet == Some(false) {
        return not(nova, thing, GONE.into(), GONE);
    }
    let Some(it) = nova.see::<Files>().far.all.get(&thing) else { return };
    // Nobody brings it now: the page says so, and asks anew once its computer is back.
    let gone = || nova.desk.computer_for(thing).is_some_and(|it| it.reach == Reach::Away);
    if it.waits.is_none() || gone() {
        let at = it.bytes.len() as u64;
        goes_on(nova, thing, at);
    }
}

fn goes_on(nova: &mut Nova, thing: ThingId, at: u64) {
    let Some(name) = path(nova, thing).map(|it| it.to_string_lossy().into_owned()) else { return };
    let id = ask(nova, thing, name, at);
    // A page that is there stays, also when it went on to one that is not here yet.
    let stands = matches!(nova.see::<Files>().open.get(&thing).and_then(|it| it.got.as_ref()), Some(Got::Page));
    let none = nova.see::<Files>().far.all.get(&thing).is_some_and(|it| it.shown.is_none());
    let why = match nova.desk.computer_for(thing).filter(|_| none && !stands) {
        // At the start of a window its line is not there yet, and an empty page would say nothing.
        Some(it) if id.is_some() && it.reach == Reach::Coming => {
            Some((nova_desk::words::connects(it.name), "Connecting"))
        }
        _ if id.is_some() || !none || stands => None,
        Some(it) if it.room => Some((OWNER.into(), nova.desk.away_from(thing))),
        Some(it) => Some((format!("{} {}", it.name, it.is_gone()), nova.desk.away_from(thing))),
        None => Some(("The other computer is offline".into(), nova.desk.away_from(thing))),
    };
    if let Some((why, short)) = why {
        not(nova, thing, why, short);
    }
    if let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) {
        it.waits = id;
    }
}

/// Why there is no file. An engine from before this question calls it invalid.
fn why(nova: &Nova, thing: ThingId, got: Result<Answer, No>) -> String {
    match got {
        Err(no) if no.code != NoCode::Invalid => no.words,
        _ => format!("Update Nova on {} first", on(nova, thing).unwrap_or("the other computer")),
    }
}

pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Answer, No>) {
    if beside::hear(nova, road, id, &got) {
        return;
    }
    if let Some(asked) = nova.see::<Files>().far.small.get(&id) {
        if asked.0 == road
            && let Some((_, is)) = nova.quiet::<Files>().far.small.remove(&id)
        {
            shot_came(nova, road, is, got);
        }
        return;
    }
    // One that comes too late is that also before the next picture says so.
    gives_up(nova);
    let far = &nova.see::<Files>().far;
    if let Some(pending) = far.opens.get(&id) {
        if pending.road != road {
            return;
        }
        let Some(Opening { from, front, apart, .. }) = nova.my::<Files>().far.opens.remove(&id) else { return };
        if nova.desk.road_to(from) != Some(road) {
            return;
        }
        return match got {
            Ok(Answer::File(it)) => {
                if nova.act(|d| d.file_arrived(from, &it.path, front, apart)) {
                    nova.focus_box();
                }
            }
            no if nova.desk.front() == front => nova.tell(why(nova, from, no)),
            _ => {}
        };
    }
    let Some((&thing, _)) = far.all.iter().find(|(_, it)| it.waits == Some(id)) else { return };
    if nova.desk.road_of(thing) != Some(road) {
        return;
    }
    let now = path(nova, thing);
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    it.waits = None;
    if now.is_none_or(|now| now != Path::new(&it.name)) {
        // It is about the one before. The next look asks for the one that the page shows by now.
        return;
    }
    match got {
        Ok(Answer::File(piece)) => takes(nova, thing, &piece),
        no => {
            it.shown = None;
            let short = match &no {
                Err(no) if no.code == NoCode::Missing => GONE,
                Err(no) if no.code == NoCode::Invalid => "Update Nova there",
                _ => "Can't read this file",
            };
            // The arrows go past it from now on, and nobody asks again.
            let kept = shots::among(nova, thing).filter(|_| short == GONE).map(|(_, at, all)| all[at].kept.to_owned());
            kept.into_iter().for_each(|it| sees::gone(nova, it));
            not(nova, thing, why(nova, thing, no), short);
        }
    }
}

fn takes(nova: &mut Nova, thing: ThingId, piece: &FilePiece) {
    // One that nobody looks at any more is not read to its end.
    let seen = nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|it| it.view.thing() == Some(thing)));
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    let is = (piece.written, piece.size);
    if piece.size > LARGE {
        return not(nova, thing, "Too large. Open it on its computer".into(), "Too large");
    }
    // A page has what lies in its folder, and that is the one in which it was opened.
    let was = it.real.as_deref().filter(|_| it.page).map(far_page::plain);
    let folder = was.as_deref().and_then(|it| it.rsplit_once('/')).map(|it| it.0);
    if folder.is_some_and(|it| far_page::below(it, &piece.path).is_none()) {
        it.shown = None;
        return not(nova, thing, "This file moved out of its folder. Open it at its new place".into(), "Not here");
    }
    it.real = Some(piece.path.clone());
    if it.is != is {
        // Somebody wrote it since the last piece.
        (it.is, it.bytes) = (is, Arc::default());
    }
    let have = it.bytes.len() as u64;
    if piece.at == have {
        Arc::make_mut(&mut it.bytes).extend(nova_pages::bytes(&piece.piece));
    }
    let (now, all) = (it.bytes.len() as u64, piece.size);
    if now >= all {
        return show(nova, thing);
    }
    if seen && (now > have || piece.at != have) {
        if have == 0 && it.shown.is_none() && all > 1 << 20 {
            not(nova, thing, format!("Loading {} MB", (all >> 20).max(1)), COMES);
        }
        goes_on(nova, thing, now);
    }
}

/// What was read of it is there, or will be in a moment.
fn has(nova: &Nova, thing: ThingId) -> bool {
    let files = nova.see::<Files>();
    files.far.all.get(&thing).is_some_and(|it| it.reads)
        || files.open.get(&thing).is_some_and(|it| it.got.as_ref().is_some_and(|it| !it.is_tiny()))
}

/// How it stood there, as one keeps that of a file here.
fn known(at: &Path, (written, size): (Ms, u64)) -> Stamps {
    let written = u64::try_from(written).ok().and_then(|it| UNIX_EPOCH.checked_add(Duration::from_millis(it)));
    Stamps::from([(at.to_owned(), Some((written.unwrap_or(UNIX_EPOCH), size)))])
}

/// Once for each state of it, and again when it is to be shown as something else or was let go.
pub fn show(nova: &mut Nova, thing: ThingId) {
    let Some(at) = path(nova, thing) else { return };
    let (kind, folder) = (kind(nova, thing, &at), folder(&nova.data, nova.small, nova.no));
    let (post, now, seen) = (nova.post(), nova.clock, shots::among(nova, thing).is_some());
    let has = has(nova, thing);
    let far = &mut nova.my::<Files>().far;
    far.asked += 1;
    // Who goes on quickly reads two at once, and the first one takes its folder with it. What an engine shows keeps its
    // address.
    let folder =
        folder.join(if kind == FileKind::Picture { format!("{thing}-{}", far.asked) } else { thing.to_string() });
    let Some(it) = far.all.get_mut(&thing).filter(|it| Path::new(&it.name) == at) else { return };
    if it.bytes.len() as u64 != it.is.1 || it.is == Default::default() || has && it.shown == Some((kind, it.is)) {
        return;
    }
    (it.shown, it.no, it.reads) = (Some((kind, it.is)), None, kind != FileKind::Page);
    let (began, bytes, known) = (Instant::now(), it.bytes.clone(), known(&at, it.is));
    if kind == FileKind::Page {
        it.page = true;
        let (is, real) = (it.is, it.real.clone().unwrap_or_else(|| it.name.clone()));
        beside::has(nova, thing, &real, is, &bytes);
        return came(nova, thing, &at, kind, Reading { began, known, got: Got::Page });
    }
    if seen {
        far.seen.put(it.name.clone(), (it.is, it.bytes.clone()), it.bytes.len(), now);
    }
    std::thread::spawn(move || {
        // Its ending says how it is read.
        let name = Path::new("file").with_extension(at.extension().unwrap_or_default());
        let lies = Lies(folder.join(name));
        let wrote = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&lies.0, &*bytes));
        let got = wrote
            .map_err(|why| format!("Can't show the file: {why}"))
            .and_then(|()| read::read(&lies.0, kind, LARGE, SIDE));
        let keeps = matches!(got, Ok(Got::Page)).then_some(lies);
        post.send(move |n| {
            if let Some(it) = n.my::<Files>().far.all.get_mut(&thing).filter(|it| Path::new(&it.name) == at) {
                it.reads = false;
                // The same file: the one that goes must not take the new one with it.
                match (&it.lies, keeps) {
                    (Some(_), Some(new)) => std::mem::forget(new),
                    (_, new) => it.lies = new,
                }
            }
            // Nobody saw it, because the page went on in that moment. So it does not count as shown when one comes back to it.
            if path(n, thing).is_none_or(|now| now != at) {
                n.my::<Files>().far.all.retain(|id, it| *id != thing || Path::new(&it.name) != at);
            }
            let got = got.unwrap_or_else(Got::Not);
            came(n, thing, &at, kind, Reading { began, known, got });
        });
    });
}

/// Under a picture until it is there.
const COMES: &str = "Loading";
const GONE: &str = "This picture is no longer available";
const OWNER: &str = "The owner needs to share it";

/// Nothing stands there, and why is said under it. The stage stays, and with it the keys that go on to the next one.
fn blank(nova: &mut Nova, thing: ThingId, says: &'static str) {
    let Some(at) = path(nova, thing) else { return };
    let (kind, got) = (kind(nova, thing, &at), Got::Picture(Seen { says: Some(says), ..Seen::nothing() }));
    came(nova, thing, &at, kind, Reading { began: Instant::now(), known: HashMap::new(), got });
}

/// Why there is nothing to see, said once. `short`: under the place of a picture that an agent saw.
fn not(nova: &mut Nova, thing: ThingId, why: String, short: &'static str) {
    let (seen, has) = (shots::among(nova, thing).is_some(), has(nova, thing));
    let Some(at) = path(nova, thing) else { return };
    let kind = kind(nova, thing, &at);
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    if !has || it.no.as_ref() != Some(&why) {
        it.no = Some(why.clone());
        if seen {
            return blank(nova, thing, short);
        }
        came(nova, thing, &at, kind, Reading { began: Instant::now(), known: HashMap::new(), got: Got::Not(why) });
    }
}

#[cfg(test)]
pub mod tests {
    use nova_model::{Down, Host, HostId, Kind, PROTOCOL, Row, StartId, Thing, Workspace, WorkspaceId};

    use super::*;
    use crate::press::in_a_tab;
    use crate::tests::Screen;

    const SIZE: u64 = 25;
    const AT: &str = "/home/ada/shop/notes.md";

    fn hear(nova: &mut Nova, id: u64, got: Result<Answer, No>) {
        super::hear(nova, "other", id, got);
    }

    fn piece(at: u64, size: u64, written: Ms, piece: &str) -> Result<Answer, No> {
        Ok(Answer::File(FilePiece { path: AT.into(), written, size, at, piece: piece.into() }))
    }

    /// A session of another computer, and nobody at the end of that road but the test.
    pub fn far() -> (Screen, ThingId) {
        there(ThingId::new(), ThingId::new())
    }

    pub fn there(id: ThingId, nova: ThingId) -> (Screen, ThingId) {
        let mut s = Screen::new();
        let space = WorkspaceId::new();
        let workspace = if id == nova { WorkspaceId(Default::default()) } else { space };
        let thread = Thing { rev: 1, ..Thing::new(id, workspace, Kind::Thread { pick: None }, "Review".into(), 1) };
        let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
        links(&mut s, ("other", "Studio", HostId::new()), nova, vec![Row::Workspace(project), Row::Thing(thread)]);
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(id)));
        s.run(48.0);
        (s, id)
    }

    /// One more computer on this road, with this in its list.
    pub fn links(s: &mut Screen, (road, name, id): (&str, &str, HostId), nova: ThingId, rows: Vec<Row>) {
        let (name, system) = (name.into(), "macos".into());
        let host = Host { id, name, system, laptop: false, made: None, version: "1".into() };
        s.window.nova.act(|d| {
            d.link(road);
            d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova });
            d.hear(road, Down::Rows { rev: 1, rows, anew: true });
            // Its list is whole once the question behind it has an answer.
            let no = || No { code: NoCode::Missing, words: String::new() };
            (1..99).for_each(|id| d.hear(road, Down::Got { id, got: Err(no()) }));
        });
    }

    pub fn opening(s: &Screen) -> u64 {
        let opens = &s.window.nova.see::<Files>().far.opens;
        assert_eq!(opens.len(), 1);
        *opens.keys().next().unwrap()
    }

    /// The question that waits now for this file.
    fn waits(s: &Screen) -> Option<u64> {
        s.window.nova.see::<Files>().far.all.values().find_map(|it| it.waits)
    }

    #[test]
    fn a_file_of_another_computer_opens_as_one_and_says_where_it_lies() {
        let (mut s, talk) = far();
        assert!(super::super::open(&mut s.window.nova, talk, "notes.md", false));
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        s.until("it asks for what is in it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(0, SIZE, 7, "IyBUZWEKCkdyZWVuIA=="));
        // Only the rest is asked for.
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(13, SIZE, 7, "c2VsbHMgYmVzdC4K"));
        s.until("its words", |s| s.says(".file-room").contains("Green sells best."));
        assert!(s.says(".file-line").contains("on Studio"), "{}", s.says(".file-line"));
        assert!(s.all("[aria-label=\"Show in its folder\"]").is_empty());
        let left = std::fs::read_dir(s.window.nova.data.join("far")).map_or(0, |it| it.count());
        assert_eq!(left, 0, "something of it stays here");
        // Somebody writes it there.
        s.until("it is looked at again", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(SIZE, 7, 8, ""));
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(0, 7, 8, "IyBNaWxrCg=="));
        s.until("the new words", |s| s.says(".file-room").contains("Milk") && !s.says(".file-room").contains("Tea"));
    }

    /// Its code only when one asks for that, as with a page that lies here.
    #[test]
    fn a_page_of_another_computer_opens_as_a_page_and_not_as_its_code() {
        let (mut s, talk) = far();
        let gives = |s: &mut Screen, id: u64, at: u64, piece: &str| {
            let path = "/home/ada/shop/index.html".into();
            let it = FilePiece { path, written: 7, size: 14, at, piece: piece.into() };
            hear(&mut s.window.nova, id, Ok(Answer::File(it)));
        };
        assert!(super::super::open(&mut s.window.nova, talk, "index.html", false));
        let id = opening(&s);
        gives(&mut s, id, u64::MAX, "");
        s.until("it asks for it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        gives(&mut s, id, 0, "PGgxPkJvYXRzPC9oMT4=");
        s.run(600.0);
        assert!(!s.says(".file-room").contains("<h1>"), "its code: {}", s.says(".file-room"));
        s.press(".file-turns");
        s.until("its code, when one wants that", |s| s.says(".file-room").contains("<h1>Boats</h1>"));
        s.press(".file-turns");
        s.until("the page again", |s| !s.says(".file-room").contains("<h1>"));
    }

    /// Written again, half of it came, and then nobody looked for a while. The rest is asked for, and no empty pane stays.
    #[test]
    fn a_picture_that_came_by_half_goes_on_after_a_while() {
        let (mut s, talk) = far();
        let mut dots = vec![];
        let ink = vec![stencil_ui::color::Rgba8([200, 100, 0, 255]); 160_000];
        stencil_image::encode_png(400, 400, &ink, &mut dots).unwrap();
        let (all, half) = (dots.len() as u64, dots.len() / 2);
        let gives = |s: &mut Screen, id: u64, written: Ms, at: usize, to: usize| {
            use base64::prelude::{BASE64_STANDARD, Engine};
            let piece = BASE64_STANDARD.encode(&dots[at..to]);
            let path = "/home/ada/shop/chart.png".into();
            hear(
                &mut s.window.nova,
                id,
                Ok(Answer::File(FilePiece { path, written, size: all, at: at as u64, piece })),
            );
        };
        super::super::open(&mut s.window.nova, talk, "chart.png", false);
        let id = opening(&s);
        gives(&mut s, id, 7, 0, 0);
        s.until("it asks for it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        gives(&mut s, id, 7, 0, dots.len());
        s.until("it shows", |s| s.says(".file-size") == "400 by 400");
        s.until("it is looked at again", |s| waits(s).is_some());
        // Nobody looks any more when the half of the new one comes.
        s.press("#new-tab");
        s.run(400.0);
        let id = waits(&s).unwrap();
        gives(&mut s, id, 8, 0, half);
        assert_eq!(waits(&s), None);
        s.jump(601.0);
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        s.until("the rest is asked for", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        gives(&mut s, id, 8, half, dots.len());
        s.until("the new one", |s| s.says(".file-size") == "400 by 400");
    }

    #[test]
    fn a_remote_nova_workbook_does_not_open_the_local_copy() {
        let id = ThingId::new();
        let (mut s, talk) = there(id, id);
        let local = s.folder().join("May totals.xlsx");
        std::fs::write(&local, b"Local copy").unwrap();
        let path = local.to_string_lossy().replace('\\', "/");
        assert!(super::super::open(&mut s.window.nova, talk, &path, false));
        let id = opening(&s);
        let book = |at, piece: &str| {
            Ok(Answer::File(FilePiece { path: path.clone(), written: 7, size: 5, at, piece: piece.into() }))
        };
        hear(&mut s.window.nova, id, book(u64::MAX, ""));
        let file = s.window.nova.here().unwrap();
        assert_ne!(file, talk);
        assert_eq!(s.window.nova.desk.road_of(file), Some("other"));
        s.until("it asks Studio for the workbook", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, book(0, "UEsDBAA="));
        s.until("the workbook", |s| !s.all(".file-not").is_empty());
        assert!(s.says(".file-line").contains("on Studio"));
        assert!(!s.text().contains("Local copy"));
        assert!(!s.says(".file-not").contains(super::super::PROGRAM));
        assert!(s.all("[aria-label='Show in its folder']").is_empty());
        assert!(s.window.nova.went.is_empty());
        s.still("workbook-on-studio");
    }

    #[test]
    fn a_remote_file_url_asks_its_own_host_even_if_the_path_exists_here() {
        let (mut s, talk) = far();
        let local = s.folder().join("orders.md");
        std::fs::write(&local, "Local copy").unwrap();
        let url = files::file_url(&local.to_string_lossy());
        crate::talk::follow(&mut s.window.nova, talk, &url);
        assert!(!s.window.nova.see::<Files>().far.opens.is_empty(), "only the remote host may resolve this path");
        assert_eq!(s.window.nova.here(), Some(talk));
        assert!(super::super::find(&s.window.nova, talk, &url).is_none());
    }

    #[test]
    fn an_invited_guest_cannot_open_a_local_file_with_a_room_link() {
        let (mut s, talk) = there(ThingId::new(), ThingId(Default::default()));
        assert!(s.window.nova.desk.computer_for(talk).unwrap().room);
        let local = s.folder().join("orders.md");
        std::fs::write(&local, "Local copy").unwrap();
        crate::talk::follow(&mut s.window.nova, talk, &files::file_url(&local.to_string_lossy()));
        assert_eq!(s.window.nova.here(), Some(talk));
        assert!(s.window.nova.see::<Files>().far.opens.is_empty());
        assert!(s.window.nova.note().is_some_and(|it| it.contains("The owner needs to share it")));
        s.run(300.0);
        assert!(s.all(".file-line").is_empty());
        assert!(s.window.nova.went.is_empty());
    }

    #[test]
    fn open_as_a_tab_still_means_a_tab_when_studio_answers() {
        let (mut s, talk) = far();
        let tabs = s.window.nova.desk.tabs().len();
        super::super::open(&mut s.window.nova, talk, "notes.md", true);
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        let d = &s.window.nova.desk;
        assert_eq!((d.tabs().len(), d.tab().unwrap().panes().len()), (tabs + 1, 1));
        assert_eq!(d.road_of(d.front().thing().unwrap()), Some("other"));
    }

    #[test]
    fn remote_files_from_two_talks_can_arrive_in_reverse_order() {
        two_files(Layout::Tabs, true);
    }

    #[test]
    fn remote_files_from_two_talks_can_arrive_in_order() {
        two_files(Layout::Tabs, false);
    }

    #[test]
    fn remote_files_in_split_panes_keep_their_own_sides() {
        two_files(Layout::Split, false);
        two_files(Layout::Split, true);
    }

    #[test]
    fn remote_files_in_sidebar_visits_keep_both_sessions() {
        two_files(Layout::Sidebar, false);
        two_files(Layout::Sidebar, true);
    }

    // The link resends unanswered Gets after a break. Removal and a different host cancel an open, and so does a computer that
    // says that it goes. This said "Asleep" here, from before a break had a word of its own.
    #[test]
    fn a_remote_file_survives_a_break_only_with_the_same_computer() {
        for same in [false, true] {
            let home = ThingId::new();
            let (mut s, talk) = there(ThingId::new(), home);
            let n = &mut s.window.nova;
            let old = n.desk.host_on("other").unwrap();
            super::open(n, talk, "notes.md".into(), false);
            let request = MINE + n.see::<Files>().far.asked;
            assert_eq!(n.see::<Files>().far.opens.len(), 1);
            n.hear("other", vec![Down::Bye { words: nova_model::COMING.into() }]);
            let host = Host {
                id: if same { old } else { HostId::new() },
                name: "Studio".into(),
                system: "macos".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            };
            n.hear("other", vec![Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: home }]);
            assert_eq!(n.see::<Files>().far.opens.contains_key(&request), same);
            hear(n, request, piece(u64::MAX, SIZE, 7, ""));
            assert!(n.see::<Files>().far.opens.is_empty());
            assert_eq!(n.desk.things().any(|it| it.kind.file().as_deref() == Some(AT)), same);
        }
    }

    #[test]
    fn remote_files_respect_a_pane_that_fills_the_room() {
        two_files(Layout::Filled, false);
        two_files(Layout::Filled, true);
    }

    enum Layout {
        Tabs,
        Sidebar,
        Split,
        Filled,
    }

    fn two_files(layout: Layout, reverse: bool) {
        use nova_desk::{Hold, Onto, Side};
        let (mut s, original) = far();
        let (first, second) = (ThingId::new(), ThingId::new());
        let n = &mut s.window.nova;
        n.act(|d| {
            let space = d.thing(original).unwrap().workspace;
            let task = |id, name: &str| {
                Row::Thing(Thing { rev: 2, ..Thing::new(id, space, Kind::Thread { pick: None }, name.into(), 2) })
            };
            d.hear(
                "other",
                Down::Rows { rev: 2, rows: vec![task(first, "Read"), task(second, "Compare")], anew: false },
            );
            if matches!(layout, Layout::Sidebar) {
                d.visit(View::Thing(first));
            } else {
                d.go(View::Thing(first));
            }
            if matches!(layout, Layout::Split | Layout::Filled) {
                let pane = d.tab().unwrap().pane_of(View::Thing(first)).unwrap();
                d.put_down(Hold::Thing(second), Onto::Pane(pane, Side::Right));
                d.focus_pane(pane);
            }
        });
        assert_eq!(n.desk.front(), View::Thing(first));
        super::open(n, first, "notes.md".into(), false);
        let a = MINE + n.see::<Files>().far.asked;
        n.act(|d| match layout {
            Layout::Split | Layout::Filled => d.focus_pane(d.tab().unwrap().pane_of(View::Thing(second)).unwrap()),
            Layout::Sidebar => d.visit(View::Thing(second)),
            Layout::Tabs => d.go(View::Thing(second)),
        });
        assert!(n.desk.has_tab(View::Thing(first)));
        assert_eq!(n.desk.front(), View::Thing(second));
        super::open(n, second, "table.md".into(), false);
        let b = MINE + n.see::<Files>().far.asked;
        assert_ne!(a, b);
        let table = "/home/ada/shop/table.md";
        let reply = FilePiece { path: table.into(), written: 7, size: SIZE, at: u64::MAX, piece: String::new() };
        let first_arrives = |n: &mut Nova| {
            if matches!(layout, Layout::Filled) {
                n.act(|d| {
                    let tab = d.tab().unwrap();
                    if tab.full != Some(tab.at) {
                        d.fill(tab.at);
                    }
                });
            }
            let now = n.desk.front();
            let filled = n.desk.tab().unwrap().full;
            hear(n, a, piece(u64::MAX, SIZE, 7, ""));
            assert_eq!(n.desk.tab().unwrap().full, filled, "which pane fills the room changed");
            assert_eq!(n.desk.front(), now, "the earlier file must not take focus");
            if matches!(layout, Layout::Filled) {
                n.act(|d| d.unfill());
            }
        };
        ended(n, "unrelated");
        if !reverse {
            first_arrives(n);
        }
        hear(n, b, Ok(Answer::File(reply)));
        let now = n.desk.front();
        assert_eq!(n.desk.thing(now.thing().unwrap()).unwrap().kind.file().as_deref(), Some(table));
        assert_eq!(n.desk.talk_of(n.desk.tab().unwrap().at), Some(second));
        if reverse {
            first_arrives(n);
        }
        n.act(|d| d.go(View::Thing(first)));
        assert!(
            n.desk.tab().unwrap().panes().iter().any(|pane| {
                n.desk.talk_of(pane.id) == Some(first)
                    && pane.view.thing().and_then(|id| n.desk.thing(id)).and_then(|t| t.kind.file()).as_deref()
                        == Some(AT)
            }),
            "the first talk lost its file"
        );
        if matches!(layout, Layout::Split) && reverse && std::env::var_os("NOVA_PICTURES").is_some() {
            s.window.ui.set_viewport(1720., 960., 1.);
            s.run(300.);
            let requests: Vec<_> = s
                .window
                .nova
                .see::<Files>()
                .far
                .all
                .values()
                .filter_map(|it| Some((it.waits?, it.name.clone())))
                .collect();
            for (id, path) in requests {
                let text = if path == AT { "IyBNaWxrCg==" } else { "IyBTYWxlCg==" };
                let file = FilePiece { path, written: 7, size: 7, at: 0, piece: text.into() };
                hear(&mut s.window.nova, id, Ok(Answer::File(file)));
            }
            for look in ["dusk", "night"] {
                s.window.nova.act(|d| _ = d.set("frame", look));
                s.still(&format!("two-files-{look}"));
            }
        }
    }

    #[test]
    fn a_newer_file_in_the_same_talk_still_replaces_the_pending_one() {
        let (mut s, talk) = far();
        let n = &mut s.window.nova;
        super::open(n, talk, "old.md".into(), false);
        let old = MINE + n.see::<Files>().far.asked;
        super::open(n, talk, "notes.md".into(), false);
        let current = MINE + n.see::<Files>().far.asked;
        assert_ne!(old, current);
        hear(n, old, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(n.desk.front(), View::Thing(talk));
        hear(n, current, piece(u64::MAX, SIZE, 7, ""));
        assert_ne!(n.desk.front(), View::Thing(talk));
    }

    #[test]
    fn removing_a_computer_cancels_its_pending_file_open() {
        let (mut s, talk) = far();
        let n = &mut s.window.nova;
        super::open(n, talk, "notes.md".into(), false);
        let id = MINE + n.see::<Files>().far.asked;
        ended(n, "other");
        hear(n, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(n.desk.front(), View::Thing(talk));
    }

    #[test]
    fn a_late_file_opens_beside_its_talk_without_taking_the_new_tab() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().unwrap().id;
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        s.press("#new-tab");
        let now = s.window.nova.desk.front();
        assert_ne!(now.thing(), Some(talk));
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(s.window.nova.desk.front(), now);
        s.types("keep writing");
        assert_eq!(s.window.nova.desk.paper(now.thing().unwrap()).text, "keep writing");
        s.window.nova.act(|d| d.go_tab(was));
        assert_eq!(s.window.nova.desk.tab().unwrap().panes().len(), 2);
        assert_eq!(s.window.nova.desk.road_of(s.window.nova.here().unwrap()), Some("other"));
    }

    /// A file there leads to a further file there. It opens in the side of the same session, also when the person went to
    /// another one while it was on its way, and then the keyboard stays where they are.
    #[test]
    fn a_link_in_a_remote_file_opens_the_next_one_in_the_side_of_its_session() {
        use nova_desk::{Hold, Onto, Side};
        for goes in [false, true] {
            let (mut s, talk) = far();
            let n = &mut s.window.nova;
            let other = ThingId::new();
            n.act(|d| {
                let space = d.thing(talk).unwrap().workspace;
                let it = Thing::new(other, space, Kind::Thread { pick: None }, "Compare".into(), 2);
                d.hear("other", Down::Rows { rev: 2, rows: vec![Row::Thing(Thing { rev: 2, ..it })], anew: false });
                let pane = d.tab().unwrap().pane_of(View::Thing(talk)).unwrap();
                d.put_down(Hold::Thing(other), Onto::Pane(pane, Side::Right));
                d.focus_pane(pane);
            });
            super::super::open(n, talk, "notes.md", false);
            let id = MINE + n.see::<Files>().far.asked;
            hear(n, id, piece(u64::MAX, SIZE, 7, ""));
            let first = n.desk.front().thing().unwrap();
            s.run(48.0);
            s.window.nova.asked.clear();
            super::super::open(&mut s.window.nova, first, "prices.md", false);
            let id = opening(&s);
            let asks = |up: &&Up| matches!(up, Up::Get { get: Get::File { name, .. }, .. } if name == "prices.md");
            // It goes out once what stood before it is on the disk.
            s.until("it is asked for", |s| s.window.nova.asked.iter().any(|up| asks(&up)));
            let n = &mut s.window.nova;
            let asked: Vec<_> = n.asked.iter().filter(asks).collect();
            assert!(
                matches!(asked[..], [Up::Get { get: Get::File { thing, .. }, .. }] if *thing == first),
                "that computer looks beside the first file: {:?}",
                n.asked
            );
            if goes {
                n.act(|d| d.focus_pane(d.tab().unwrap().pane_of(View::Thing(other)).unwrap()));
            }
            let (now, path) = (n.desk.front(), "/home/ada/shop/prices.md");
            let reply = FilePiece { path: path.into(), written: 7, size: SIZE, at: u64::MAX, piece: String::new() };
            hear(n, id, Ok(Answer::File(reply)));
            let next = n.desk.things().find(|it| it.kind.file().as_deref() == Some(path)).map(|it| it.id);
            let next = next.expect("the further file got lost");
            assert_eq!((n.desk.road_of(next), n.desk.carrier(next)), (Some("other"), Some(talk)));
            assert_eq!(n.desk.front(), if goes { now } else { View::Thing(next) });
        }
    }

    /// The same beside a page of the browser that belongs to no session.
    #[test]
    fn a_remote_file_opens_beside_a_page_that_belongs_to_nobody() {
        use nova_desk::{Hold, Onto, Side, Strip};
        let (mut s, talk) = far();
        let n = &mut s.window.nova;
        let page = n.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(
                new,
                Kind::Page { url: "https://harbour.example/".into(), profile: nova_model::Profile::Mine },
                "Harbour",
            );
            new
        });
        s.until("the page", |s| s.window.nova.desk.thing(page).is_some());
        let n = &mut s.window.nova;
        n.act(|d| {
            let pane = d.tab().unwrap().pane_of(View::Thing(page)).unwrap();
            d.put_down(Hold::Thing(talk), Onto::Pane(pane, Side::Right));
            d.focus_pane(d.tab().unwrap().pane_of(View::Thing(talk)).unwrap());
        });
        assert_eq!(n.desk.carrier(page), None);
        super::super::open(n, talk, "notes.md", false);
        let id = opening(&s);
        let n = &mut s.window.nova;
        n.act(|d| d.focus_pane(d.tab().unwrap().pane_of(View::Thing(page)).unwrap()));
        hear(n, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(n.desk.front(), View::Thing(page), "one reads on there");
        let file = n.desk.things().find(|it| it.kind.file().as_deref() == Some(AT)).map(|it| it.id).expect("lost");
        assert_eq!((n.desk.carrier(file), n.desk.carrier(page)), (Some(talk), None));
    }

    fn in_library(s: &mut Screen, talk: ThingId, path: &str) {
        let tab = s.window.nova.desk.tab().unwrap().id;
        s.window.nova.act(|d| {
            d.close_tab(tab);
            d.ask_library();
            let id = d
                .take()
                .into_iter()
                .find_map(|out| match out {
                    nova_desk::Out::Say { road, up: Up::Get { id, get: Get::Library } } if road == "other" => Some(id),
                    _ => None,
                })
                .unwrap();
            let it = nova_model::Piece {
                id: Default::default(),
                at: 1,
                thing: talk,
                item: nova_model::ItemId::new(),
                from: "Review".into(),
                is: nova_model::Made::File(files::file_url(path)),
                name: "notes.md".into(),
                line: String::new(),
                topics: vec![],
                project: None,
                wish: None,
                outside: None,
                own: true,
                better: false,
                before: vec![],
                on: None,
                changed: 1,
                gone: false,
            };
            d.hear("other", Down::Got { id, got: Ok(Answer::Library(vec![it])) });
        });
    }

    #[test]
    fn a_file_in_novas_library_can_come_from_a_talk_that_was_already_closed() {
        let (mut s, talk) = far();
        in_library(&mut s, talk, AT);
        s.press("#nova-tile");
        s.until("Nova", |s| !s.all("#nova-library").is_empty());
        s.press("#nova-library");
        s.until("the file in the library", |s| s.says(".piece-one").contains("notes.md"));
        s.press(".piece-one");
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        let d = &s.window.nova.desk;
        let file = d.front().thing().unwrap();
        assert_eq!(d.thing(file).unwrap().kind.file().as_deref(), Some(AT));
        assert_eq!(d.road_of(file), Some("other"));
    }

    #[test]
    fn a_file_in_the_library_without_its_remote_talk_never_falls_back_to_this_computer() {
        use stencil_ui::{Key, Modifiers};
        let (mut s, _) = far();
        let local = s.folder().join("notes.md");
        std::fs::write(&local, "Local copy").unwrap();
        in_library(&mut s, ThingId::new(), &local.to_string_lossy());
        s.window.nova.act(|d| d.go(View::Control));
        s.run(300.0);
        s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
        s.until("the file in the Inbox", |s| s.says(".piece-one").contains("notes.md"));
        assert!(s.window.nova.desk.is_here(s.window.nova.desk.nova().unwrap()));
        s.press(".piece-one");
        assert_eq!(s.window.nova.desk.front(), View::Control);
        assert!(s.window.nova.note().is_some());
        assert!(!s.window.nova.desk.things().any(|it| it.kind.file().is_some()));
        assert!(s.window.nova.went.is_empty());
    }

    #[test]
    fn a_late_file_never_reopens_a_closed_talk() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().unwrap().id;
        super::super::open(&mut s.window.nova, talk, "notes.md", true);
        let id = opening(&s);
        s.window.nova.act(|d| d.close_tab(was));
        let state = |s: &Screen| (s.window.nova.desk.front(), s.window.nova.desk.tabs().len());
        let before = state(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(state(&s), before);
        assert!(!s.window.nova.desk.things().any(|it| it.kind.file().is_some()));
    }

    #[test]
    fn only_the_computer_that_was_asked_can_supply_the_path_or_bytes() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        let answer = || Down::Got { id, got: piece(u64::MAX, SIZE, 7, "") };
        s.window.nova.hear("here", vec![answer()]);
        assert_eq!(s.window.nova.here(), Some(talk));
        s.window.nova.hear("other", vec![answer()]);
        s.until("it asks for the bytes", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        let answer = || Down::Got { id, got: piece(0, 7, 8, "IyBNaWxrCg==") };
        s.window.nova.hear("here", vec![answer()]);
        assert_eq!(waits(&s), Some(id));
        s.window.nova.hear("other", vec![answer()]);
        s.until("the right answer", |s| s.says(".file-room").contains("Milk"));
    }

    /// Its computer answers after the press, and what was held then still counts.
    #[test]
    fn one_that_was_opened_with_cmd_comes_in_a_tab_behind_when_its_computer_answers() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().map(|it| it.id);
        let tabs = s.window.nova.desk.tabs().len();
        in_a_tab(&mut s.window.nova, Some(false), |n| _ = super::super::open(n, talk, "notes.md", false));
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!((s.window.nova.desk.tabs().len(), s.window.nova.desk.tab().map(|it| it.id)), (tabs + 1, was));
    }

    #[test]
    fn a_press_on_a_session_dials_its_computer_that_is_away_at_once() {
        use std::sync::mpsc;
        // Nobody answers, and nobody says no: without a press the next dial would be half a minute away.
        struct Hole(mpsc::Sender<()>);
        impl nova_link::Road for Hole {
            fn dial(&self) -> nova_link::Later<'_, std::io::Result<Box<dyn nova_link::Stream>>> {
                let _ = self.0.send(());
                if std::mem::take(&mut *FIRST.lock().unwrap()) {
                    return Box::pin(async { Err(std::io::ErrorKind::NotConnected.into()) });
                }
                Box::pin(std::future::pending())
            }
        }
        static FIRST: std::sync::Mutex<bool> = std::sync::Mutex::new(true);
        let wait = std::time::Duration::from_secs(5);
        let (mut s, talk) = far();
        s.window.nova.act(|d| d.go(nova_desk::View::Control));
        s.run(48.0);
        let (tx, dials) = mpsc::channel();
        s.window.nova.link("other", |hear| crate::engine::Talk::start(Hole(tx), hear));
        // The first one fails, which says that it is away, and the second hangs.
        for _ in 0..2 {
            dials.recv_timeout(wait).expect("it dials by itself");
        }
        assert!(dials.recv_timeout(wait / 20).is_err());
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
        s.run(48.0);
        dials.recv_timeout(wait).expect("the press dials anew");
    }

    #[test]
    fn one_that_is_not_there_or_whose_computer_is_away_says_so_and_opens_nothing() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "gone.md", false);
        let id = opening(&s);
        let no = No { code: NoCode::Missing, words: "The file no longer exists.".into() };
        hear(&mut s.window.nova, id, Err(no));
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains("not there any more")));
        // Its line only broke: the press is kept for the next one, and nobody is told that it is away.
        s.window.nova.act(|d| d.hear("other", Down::Bye { words: nova_link::COMING.into() }));
        super::super::open(&mut s.window.nova, talk, "late.md", false);
        assert_ne!(opening(&s), id);
        assert!(!s.window.nova.note().is_some_and(|it| format!("{it:?}").contains("away")));
        s.window.nova.act(|d| d.hear("other", Down::Bye { words: String::new() }));
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains("Studio is offline")));
        s.run(48.0);
        assert!(s.all(".file-line").is_empty());
    }

    /// Its line broke, and hours later the answer comes. The file would come in front of what one does by then.
    #[test]
    fn a_press_on_a_file_counts_for_half_a_minute_and_not_once_its_computer_is_away() {
        use crate::nova::WALL;
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                WALL.set(None);
            }
        }
        let _back = Back;
        let (mut s, talk) = far();
        let front = s.window.nova.desk.front();
        let pressed = crate::nova::now();
        WALL.set(Some(pressed));
        let coming = || vec![Down::Bye { words: nova_link::COMING.into() }];
        s.window.nova.hear("other", coming());
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        WALL.set(Some(pressed + nova_model::STOP_WAITS - 1_000));
        s.run(48.0);
        assert!(!s.window.nova.note().is_some_and(|it| it.contains("Studio")), "it still waits for the line");
        WALL.set(Some(pressed + nova_model::STOP_WAITS));
        s.run(48.0);
        assert_eq!(s.window.nova.note().unwrap_or_default(), "Studio isn't responding");
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(s.window.nova.desk.front(), front, "nobody waits for it any more");

        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        s.window.nova.hear("other", vec![Down::Bye { words: nova_model::AWAY.into() }]);
        s.run(48.0);
        assert_eq!(s.window.nova.note().unwrap_or_default(), "Studio is offline");
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(s.window.nova.desk.front(), front);
    }

    /// Its answer and the end of the half minute can come before the same picture, and the answer first.
    #[test]
    fn a_file_that_comes_half_a_minute_after_the_press_stays_away_from_what_one_does_then() {
        use crate::nova::WALL;
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                WALL.set(None);
            }
        }
        let _back = Back;
        let (mut s, talk) = far();
        let front = s.window.nova.desk.front();
        let pressed = crate::nova::now();
        for (waits, comes) in [(nova_model::STOP_WAITS, false), (nova_model::STOP_WAITS - 1, true)] {
            WALL.set(Some(pressed));
            super::super::open(&mut s.window.nova, talk, "notes.md", false);
            let id = opening(&s);
            WALL.set(Some(pressed + waits));
            hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
            assert_eq!(s.window.nova.desk.front() != front, comes, "after {waits} ms");
            let note = s.window.nova.note().unwrap_or_default();
            assert_eq!(note, "Studio isn't responding", "after {waits} ms");
        }
    }

    /// The window begins with this file in front, and the line to its computer is not there yet. The page was empty for good.
    #[test]
    fn a_page_of_a_file_says_what_it_waits_for_and_when_nobody_brings_it() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        let page = s.window.nova.here().expect("its page");
        let says = |s: &mut Screen| {
            looks(&mut s.window.nova, page);
            s.run(300.0);
            s.says(".pane.on")
        };
        let bye = |words: &str| vec![Down::Bye { words: words.into() }];
        s.window.nova.hear("other", bye(nova_link::COMING));
        s.window.nova.my::<Files>().far.all.clear();
        assert!(says(&mut s).contains("Connecting to Studio"), "{}", s.says(".pane.on"));
        let asked = waits(&s).expect("the question waits for the line");
        s.window.nova.hear("other", bye(nova_model::AWAY));
        assert!(says(&mut s).contains("Studio is offline"), "{}", s.says(".pane.on"));
        assert_eq!(waits(&s), None, "it asks anew once that one is back, and not for {asked}");
    }

    const UPDATE: &str = "Update Nova on Studio first";

    /// What the engines from before this question say to it, word for word (`Get::Unknown` in nova-host).
    fn old() -> Result<Answer, No> {
        Err(No {
            code: NoCode::Invalid,
            words: "That computer has an older version of Nova. Update it there first.".into(),
        })
    }

    #[test]
    fn an_older_nova_there_is_to_be_updated() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        hear(&mut s.window.nova, id, old());
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains(UPDATE)));
        // One that was open here before stands in its tab.
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = opening(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        s.until("it asks for what is in it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, old());
        s.until("why there is nothing", |s| s.says(".file-not").contains(UPDATE));
    }

    /// The end of a program that was killed takes nothing with it.
    #[test]
    fn what_a_killed_window_left_is_gone_when_one_opens() {
        let room = tempfile::tempdir().unwrap();
        for small in [false, true] {
            let left = folder(room.path(), small, 1).join("one/file.pdf");
            std::fs::create_dir_all(left.parent().unwrap()).unwrap();
            std::fs::write(&left, "%PDF").unwrap();
        }
        let there = |small| folder(room.path(), small, 1).exists();
        drop(Nova::alone(room.path().into(), true).unwrap());
        assert!(there(false) && !there(true), "the small window takes nothing from the large one");
        drop(Nova::alone(room.path().into(), false).unwrap());
        assert!(!there(false));
    }
}
