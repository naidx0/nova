//! The Inbox as a table: a line for each thing under one head, whatever it came from. What stands in it and in which order
//! says `nova_desk::table`. Only the lines in sight are built. What one opens is read beside it (`came`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::adds::Step;
use nova_desk::came::{Id, One};
use nova_desk::notice::{About, Act, Reply};
use nova_desk::services::{self, Way};
use nova_desk::table::{self, COLUMNS, Column, HEADS, Line, NEEDS, Part, State, Table};
use nova_desk::through::{At as Asked, Go};
use nova_desk::{Button, Desk, Need, Press, View, words};
use nova_model::brain::{DoTalk, Feed, Kind, MailWay, Stand, Which};
use nova_model::times::HOUR;
use nova_model::wrote::Begins;
use nova_model::{Decided, DecisionId, MAIL, Ms, Pick, ThingId};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, ExitTransition, ItemSelection, NodeId, PointerButton, Tag, ui};

use super::{At, Mine, Only, Page, agents, beside, came, change, connect, connected, hint, inbox, letter, row, sifts};
use crate::clock;
use crate::float::{self, Under};
use crate::gives::{self, Given};
use crate::grip::grip;
use crate::marks;
use crate::moving;
use crate::nova::Nova;
use crate::once::once;
use crate::pages::End;
use crate::press::{self, item, leaves, press, soon, stands};
use crate::signs;
use crate::start::Icon;

/// So many letters of one sender that need nothing are one line.
const SAME: usize = 3;
/// So many of their titles stand in it.
const NAMED: usize = 12;
/// So many lines about what agents did stand over the list. All of them stand in the talks of these.
const SORTED: usize = 2;
const CONNECT: &str = "Connect";
const SORTED_BY: &str = "sorted-by";
const SEND: &str = "Send to agent";
const CLEAR: &str = "Clear";
/// An answer of more letters stands in the line only where the page is wide.
const SHORT: usize = 8;
const LINE: &str = "line";
const HERE: &str = "here";
const ANSWERED: &str = "answered";
/// How wide each comes, and how narrow and how wide one can make it.
const FROM: (u16, u16, u16) = (176, 90, 360);
const READS: (u16, u16, u16) = (400, 320, 760);

/// Nobody has read an answer that came under the pointer less than so long ago.
const BLINK: f64 = 0.3;

thread_local! {
    /// How many lines the list was given so far. Only for tests.
    pub static WALKED: Cell<u64> = const { Cell::new(0) };
}

/// Since when the pointer is on this line.
#[derive(Default)]
struct Over(f64);

/// The pointer came over this line, or lies there and means nothing any more.
fn points(nova: &mut Nova, is: Option<Is>) {
    let letter = if let Some(Is::Talk(id)) = is { Some(id) } else { None };
    let was = {
        let page = &mut *nova.see::<Mine>().0.borrow_mut();
        let was = std::mem::replace(&mut page.points, letter).filter(|it| Some(*it) != letter);
        // Its line can become a question from now on, also long after this.
        page.lies = if is.is_some() { None } else { was.or(page.lies) };
        was
    };
    if was.and_then(|id| nova.desk.came().of(id)?.card).is_some() {
        change(nova, |_, _| ());
    }
    if is.is_some() {
        nova.quiet::<Over>().0 = nova.clock;
    }
}

/// A line that the keys can be at.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Is {
    /// An agent asks it, or it is a card of a service.
    Asks(Asked),
    Talk(Id),
    /// All of one sender.
    Same(u64),
}

/// What stands under each other. The talks are named by their place in what came in.
#[derive(Debug)]
pub enum Slot {
    /// What the source that shows alone may do.
    About,
    /// By whom, and the number with which it is taken back.
    Sorted(ThingId, i64),
    /// What was learned of somebody.
    Habit(String),
    Part {
        name: String,
        clear: bool,
    },
    Asks(Asked),
    /// It was answered here a moment ago.
    Just(u64),
    Talk {
        n: usize,
        id: Id,
        /// It stands under the line of its sender.
        deep: bool,
    },
    Same {
        key: u64,
        all: Vec<usize>,
        open: bool,
        unseen: bool,
    },
    Empty(String),
    /// Why something is not in the list, under it.
    Note(String),
    More,
    /// What agents finished lately.
    Done,
    /// Who works right now.
    Works,
    /// It would bring something in here, and is not connected.
    Offer(&'static services::Service),
}

impl Slot {
    fn is(&self) -> Option<Is> {
        match self {
            Self::Asks(at) => Some(Is::Asks(*at)),
            Self::Talk { id, .. } => Some(Is::Talk(*id)),
            Self::Same { key, .. } => Some(Is::Same(*key)),
            _ => None,
        }
    }

    fn key(&self) -> u64 {
        let mut key = DefaultHasher::new();
        std::mem::discriminant(self).hash(&mut key);
        match self {
            Self::Part { name, .. } => name.hash(&mut key),
            Self::Sorted(by, id) => (by, id).hash(&mut key),
            Self::Just(id) => id.hash(&mut key),
            Self::Habit(whom) => whom.hash(&mut key),
            Self::Note(says) => says.hash(&mut key),
            Self::Offer(it) => it.key.hash(&mut key),
            it => it.is().hash(&mut key),
        }
        key.finish()
    }

    fn high(&self) -> f32 {
        match self {
            Self::About | Self::Done | Self::Works => 120.0,
            Self::Asks(_) | Self::Talk { .. } | Self::Same { .. } | Self::Offer(_) => 48.0,
            _ => 36.0,
        }
    }
}

/// Each sender of whom so many letters are here that they are one line.
fn senders(d: &Desk, all: &[(usize, &One)]) -> HashMap<u64, Vec<usize>> {
    let look = &d.came().look;
    let mut same: HashMap<u64, Vec<usize>> = HashMap::new();
    if look.way.is_none() && look.which == Which::Open && look.words.trim().is_empty() {
        for (n, it) in all {
            if let Some(key) = came::sender(d, it) {
                same.entry(key).or_default().push(*n);
            }
        }
        same.retain(|_, all| all.len() >= SAME);
    }
    same
}

fn in_sent(d: &Desk) -> bool {
    d.came().look.way == Some(MailWay::Sent)
}

/// What a column is called here. In Sent the first one has whom one wrote to.
pub fn called(d: &Desk, by: Column) -> &'static str {
    match COLUMNS.iter().find(|it| it.0 == by) {
        Some((Column::From, _)) if in_sent(d) => "To",
        found => found.map_or("", |it| it.1),
    }
}

fn of_talk<'a, T>(d: &'a Desk, is: T, it: &'a One) -> Line<'a, T> {
    let feed = d.came().feed(&it.feed).map_or("", |it| &*it.name);
    let line = match d.is_waiting(it).then(|| d.notice(About::Talk(it.id))).flatten() {
        Some(notice) => Line { source: feed.into(), ..d.line_of(is, &notice) },
        None => d.line_of_talk(is, it, feed),
    };
    let line = given(d, About::Talk(it.id), line);
    // A search says it of the letter that it found.
    let sent = it.hit_mine.unwrap_or(it.mine && in_sent(d));
    if !sent || it.who.is_empty() {
        return line;
    }
    let state = if line.state == State::Done { State::Read } else { line.state };
    // In Sent the column says it for all of them.
    let who = if in_sent(d) { it.who.as_str().into() } else { format!("To {}", it.who).into() };
    Line { who, state, ..line }
}

/// Whoever gave it to an agent sees there how that one stands.
fn given<'a, T>(d: &Desk, of: About, line: Line<'a, T>) -> Line<'a, T> {
    let state = d.stands_with(of).filter(|_| line.state != State::Done).unwrap_or(line.state);
    Line { state, ..line }
}

/// It was put off, so it needs nobody before then.
fn of_away<T>(d: &Desk, is: T, need: Need) -> Option<Line<'static, T>> {
    let it = d.card(need, None)?;
    Some(Line {
        is,
        who: it.who.into(),
        title: it.what.into(),
        about: it.reason.into(),
        source: it.place.into(),
        state: State::Later,
        at: d.put_away().iter().find(|it| it.1 == need).map_or_else(|| d.now(), |it| it.0),
        needs: false,
        unseen: false,
    })
}

fn of_asks<T>(d: &Desk, page: &Page, is: T, at: Asked) -> Option<Line<'static, T>> {
    if let Asked::Away(need) = at {
        return of_away(d, is, need);
    }
    let news = page.through.needs(d, at).first().is_some_and(|it| d.is_news(*it));
    let notice = if let Asked::Need(need) = at { d.notice(About::Need(need)) } else { None };
    let line = if let Some(it) = notice {
        d.line_of(is, &it)
    } else {
        let it = page.through.card(d, at)?;
        Line {
            is,
            who: if it.from.is_empty() { it.who } else { it.from }.into(),
            title: if it.title.is_empty() { it.what } else { it.title }.into(),
            about: if it.reason.is_empty() { it.about } else { it.reason }.into(),
            source: it.place.into(),
            state: State::Waits,
            at: it.made.unwrap_or_else(|| d.now()),
            needs: true,
            unseen: true,
        }
    };
    let line = if news { Line { needs: false, state: State::New, ..line } } else { line };
    Some(if let Asked::Need(need) = at { given(d, About::Need(need), line) } else { line })
}

/// What stands there besides the talks. A letter in which somebody asks something is a talk like any other.
fn asked(d: &Desk, page: &Page) -> impl Iterator<Item = Asked> {
    let letter = |at: &Asked| matches!(at, Asked::Need(Need::Decision(id)) if d.is_a_letter(*id));
    page.through.each(d).into_iter().filter(move |it| !letter(it))
}

fn parts<'a>(d: &'a Desk, page: &Page, all: Vec<(usize, &'a One)>) -> Vec<Part<'a, Slot>> {
    let mut same = senders(d, &all);
    let mut under = HashMap::new();
    for (key, all) in &same {
        all.iter().for_each(|n| _ = under.insert(*n, *key));
    }
    let mut lines = vec![];
    for (n, it) in all {
        let slot = match under.get(&n) {
            // It stands where the newest of them does.
            Some(key) => match same.remove(key) {
                Some(all) => {
                    let unseen = all.iter().any(|n| d.came().nth(*n).is_some_and(|it| it.stand == Stand::New));
                    Slot::Same { key: *key, all, open: page.unfolded.contains(key), unseen }
                }
                None => continue,
            },
            None => Slot::Talk { n, id: it.id, deep: false },
        };
        lines.push(of_talk(d, slot, it));
    }
    if page.asks_here() {
        let held = |at: &Asked| page.held.as_ref().is_none_or(|it| it.asks.contains(at));
        // The letter that one reads stands there as a talk already, also when an answer to it was begun.
        let open = came::open_card(d, page).map(|id| Asked::Need(Need::Decision(id)));
        let asks = asked(d, page).filter(held).filter(|at| Some(*at) != open);
        let asks = asks.filter_map(|at| of_asks(d, page, Slot::Asks(at), at));
        lines.extend(asks.filter(|it| comes(d, page, it)));
    }
    if page.later {
        let away = came::put_off(d).into_iter().map(|it| Asked::Away(it.1));
        let away = away.filter_map(|at| of_asks(d, page, Slot::Asks(at), at));
        lines.extend(away.filter(|it| comes(d, page, it)));
    }
    let table = d.table();
    let due = |it: &Line<Slot>| match &it.is {
        Slot::Talk { n, .. } => d.came().nth(*n).is_some_and(|it| d.is_unanswered(it)),
        _ => false,
    };
    let (mut due, lines): (Vec<_>, _) = lines.into_iter().partition(|it| page.is_sent(d) && due(it));
    due.sort_by_key(|it| it.at);
    let mut parts = table::parts(lines, table.sorts, table.together, d.now(), wall(d));
    if !due.is_empty() {
        parts.insert(0, Part { name: "No answer yet".into(), lines: due });
    }
    parts
}

/// How far the clock at the wall is ahead, by which the lines come under their days.
fn wall(d: &Desk) -> Ms {
    // It is always noon in a test. Else the letters of the last minutes are of two days when it runs around midnight.
    if cfg!(test) { 12 * HOUR - d.now().rem_euclid(24 * HOUR) } else { super::wall() }
}

/// Whether what an agent or a card asks fits what one lets through. The engine knows the others.
fn comes(d: &Desk, page: &Page, it: &Line<Slot>) -> bool {
    let need = if let Slot::Asks(at) = it.is { page.through.needs(d, at).first().copied() } else { None };
    d.comes_through(it, need)
}

/// All of the table as it stands there, from top to bottom, and where in it each line is.
#[derive(Debug, Default)]
pub struct Lines {
    all: Vec<Slot>,
    /// Those that the keys can be at, and of each its place among all and among these.
    keys: Vec<Is>,
    places: HashMap<Is, (usize, usize)>,
    /// Every talk and every sender, also one that stands in the line of its sender or has none.
    talks: HashSet<Id>,
    senders: HashSet<u64>,
    /// So many came while the person writes, and wait until they are done.
    pub new: usize,
    /// What they were made of, and until when that holds.
    of: u64,
    until: Ms,
    /// How one looks at them. With another filter the whole list is another one.
    way: u64,
}

/// Every one of these is chosen, also those under their sender.
pub fn takes_every(page: &mut Page, d: &Desk) {
    let had = lines(d, page);
    for it in &had.all {
        match it {
            Slot::Talk { id, .. } => _ = page.chosen.insert(*id),
            Slot::Same { all, .. } => page.chosen.extend(all.iter().filter_map(|n| Some(d.came().nth(*n)?.id))),
            Slot::Asks(at) if !page.through.is_marked(*at) => page.through.mark(d, *at, false),
            _ => {}
        }
    }
}

fn says_line(it: &Line<()>) -> String {
    [&*it.who, &*it.title, &*it.about].join("\t").trim_end().to_owned()
}

/// What is chosen, as it stands there: a line for each, from top to bottom.
pub fn copies(nova: &mut Nova) {
    let mut words: Vec<String> = vec![];
    {
        let (page, d) = (nova.see::<Mine>().0.borrow(), &nova.desk);
        let talk = |n: usize| {
            let it = d.came().nth(n).filter(|it| page.chosen.contains(&it.id))?;
            Some(says_line(&of_talk(d, (), it)))
        };
        for it in &lines(d, &page).all {
            match it {
                Slot::Talk { n, deep: false, .. } => words.extend(talk(*n)),
                Slot::Same { all, .. } => words.extend(all.iter().filter_map(|n| talk(*n))),
                Slot::Asks(at) if page.through.is_marked(*at) => {
                    words.extend(of_asks(d, &page, (), *at).map(|it| says_line(&it)));
                }
                _ => {}
            }
        }
    }
    if !words.is_empty() {
        nova.copy(words.join("\n"));
    }
}

impl Lines {
    /// How many things stand there, each letter of a sender by itself.
    pub fn many(&self) -> usize {
        let one = |it: &Slot| match it {
            Slot::Talk { deep: false, .. } | Slot::Asks(_) => 1,
            Slot::Same { all, .. } => all.len(),
            _ => 0,
        };
        self.all.iter().map(one).sum()
    }

    pub fn has(&self, at: At) -> bool {
        match at {
            At::Talk(id) => self.talks.contains(&id),
            At::Same(key) => self.senders.contains(&key),
            _ => false,
        }
    }

    /// The letters of this sender that are one line.
    pub fn letters(&self, d: &Desk, key: u64) -> Vec<Id> {
        match self.places.get(&Is::Same(key)).map(|it| &self.all[it.0]) {
            Some(Slot::Same { all, .. }) => all.iter().filter_map(|n| Some(d.came().nth(*n)?.id)).collect(),
            _ => vec![],
        }
    }

    fn nth(&self, is: Is) -> Option<usize> {
        self.places.get(&is).map(|it| it.1)
    }
}

/// The lines as they are now. They are sorted again only when something in them changed: there can be thousands of talks,
/// and an agent that writes has every picture drawn. What agents ask is gone through each time. It is little, and no letter.
pub fn lines(d: &Desk, page: &Page) -> Rc<Lines> {
    let of = made_of(d, page);
    if let Some(had) = page.lines.borrow().as_ref().filter(|it| it.of == of && d.now() < it.until) {
        return had.clone();
    }
    let mut all = came::talks(d, page);
    let mut new = 0;
    if let Some(held) = &page.held {
        let every = all.len();
        all.retain(|it| held.talks.contains(&it.1.id));
        let asks = page.asks_here().then(|| asked(d, page));
        new = every - all.len() + asks.into_iter().flatten().filter(|at| !held.asks.contains(at)).count();
    }
    let mut lines = Lines {
        new,
        talks: all.iter().map(|it| it.1.id).collect(),
        senders: all.iter().filter_map(|it| came::sender(d, it.1)).collect(),
        until: came::again(d, &all),
        way: way_of(d, page),
        of,
        ..Lines::default()
    };
    // What agents finished stands under them, and who still works is not done. Whoever looks for words looks through all.
    let twice = |it: &One| it.kind == Kind::Agent && it.thing.is_some_and(|id| d.entry(id).is_some());
    let apart = page.only == Some(Only::Done) && d.came().look.words.trim().is_empty();
    lines.all = slots(d, page, all.into_iter().filter(|it| !(apart && twice(it.1))).collect());
    for (n, is) in lines.all.iter().enumerate().filter_map(|(n, it)| Some((n, it.is()?))) {
        lines.places.insert(is, (n, lines.keys.len()));
        lines.keys.push(is);
    }
    let lines = Rc::new(lines);
    page.lines.replace(Some(lines.clone()));
    lines
}

/// What stood there when the person began to write.
#[derive(Debug)]
pub struct Held {
    pub talks: HashSet<Id>,
    pub asks: HashSet<Asked>,
}

pub fn holds(page: &Page) -> Option<Held> {
    let lines = page.lines.borrow();
    let lines = lines.as_ref()?;
    let asks = lines.keys.iter().filter_map(|it| if let Is::Asks(at) = it { Some(*at) } else { None }).collect();
    Some(Held { talks: lines.talks.clone(), asks })
}

fn way_of(d: &Desk, page: &Page) -> u64 {
    let (mut of, look) = (DefaultHasher::new(), &d.came().look);
    (&look.words, &look.feed, look.worth, format!("{:?} {:?}", look.which, page.only)).hash(&mut of);
    (page.plain, &d.table().sift).hash(&mut of);
    of.finish()
}

/// What stands in the first of them and not in the other. A list that was empty only gets its lines: before them there was
/// nothing to press.
fn came_into(d: &Desk, now: &Lines, had: &Lines) -> Option<Held> {
    let (had_all, asks) = (by_both(d, &had.talks, &shown_asks(had.all.iter())), shown_asks(now.all.iter()));
    let new = Held { talks: &now.talks - &had_all.talks, asks: &asks - &had_all.asks };
    let filled = had_all.talks.is_empty() && had_all.asks.is_empty();
    (now.way == had.way && !filled && !(new.talks.is_empty() && new.asks.is_empty())).then_some(new)
}

/// All that says which lines there are and how they stand.
fn made_of(d: &Desk, page: &Page) -> u64 {
    let (mut of, look, table) = (DefaultHasher::new(), &d.came().look, d.table());
    (d.came_stands(), &look.words, &look.feed, look.worth, format!("{:?}", look.which)).hash(&mut of);
    (&table.sift, table.sorts, table.together, table::day_of(d.now(), wall(d))).hash(&mut of);
    (page.plain, format!("{:?}", page.only), &page.unfolded, came::open_card(d, page)).hash(&mut of);
    page.through.hides.len().hash(&mut of);
    page.held.as_ref().map(|it| (it.talks.len(), it.asks.len())).hash(&mut of);
    if page.asks_here() {
        for at in asked(d, page) {
            if let Some(it) = of_asks(d, page, at, at) {
                (at, it.who, it.title, it.source, it.state, it.needs).hash(&mut of);
                // One without a time is always from now.
                (it.at != d.now()).then_some(it.at).hash(&mut of);
            }
        }
        page.through.said(d).for_each(|it| it.hash(&mut of));
        page.through.clears(d).hash(&mut of);
    }
    page.groups(d).is_empty().hash(&mut of);
    if page.later {
        came::put_off(d).hash(&mut of);
    }
    if page.asks_here() {
        d.fills().for_each(|it| it.1.hash(&mut of));
    }
    of.finish()
}

fn shown_asks<'a>(slots: impl Iterator<Item = &'a Slot>) -> HashSet<Asked> {
    slots
        .filter_map(|slot| match slot {
            Slot::Asks(at) => Some(*at),
            _ => None,
        })
        .collect()
}

/// These under both of their names. One and the same letter stands there as a talk or as a question, and changes from one to
/// the other by itself.
fn by_both(d: &Desk, talks: &HashSet<Id>, asks: &HashSet<Asked>) -> Held {
    let mut both = Held { talks: talks.clone(), asks: asks.clone() };
    for (it, card) in d.came().talks().filter_map(|it| Some((it.id, Asked::Need(Need::Decision(it.card?))))) {
        if talks.contains(&it) || asks.contains(&card) {
            both.talks.insert(it);
            both.asks.insert(card);
        }
    }
    both
}

/// What one has seen of the list: it stands in the picture and did not come in this very moment. A press on all of it is
/// for this.
pub(super) fn seen(d: &Desk, page: &Page, clock: f64) -> Held {
    let drawn = page.drawn.borrow().as_ref().map_or_else(|| lines(d, page), |it| it.1.clone());
    let mut seen = by_both(d, &drawn.talks, &shown_asks(drawn.all.iter()));
    for (_, late) in page.late.borrow().iter().filter(|it| clock - it.0 < BLINK) {
        let late = by_both(d, &late.talks, &late.asks);
        seen.talks.retain(|it| !late.talks.contains(it));
        seen.asks.retain(|it| !late.asks.contains(it));
    }
    seen
}

fn slots(d: &Desk, page: &Page, all: Vec<(usize, &One)>) -> Vec<Slot> {
    let came = d.came();
    let mut parts = parts(d, page, all);
    let mut justs: Vec<_> = if page.asks_here() { page.through.said(d).collect() } else { vec![] };
    justs.sort_unstable();
    let empty = parts.is_empty() && justs.is_empty();
    if !justs.is_empty() && parts.first().is_none_or(|it| it.name != NEEDS) {
        parts.insert(0, Part { name: NEEDS.into(), lines: vec![] });
    }
    let mut out = vec![];
    if came.look.feed.as_deref().is_some_and(|key| came.feed(key).is_some()) {
        out.push(Slot::About);
    }
    let sorted = came.stream().into_iter().flat_map(|it| &it.sorted).take(if page.plain { SORTED } else { 0 });
    out.extend(sorted.map(|it| Slot::Sorted(it.by, it.batch)));
    // It stands at the first head of what needs nothing, when there is something that it takes.
    let waits = page.only == Some(Only::Waits);
    let goes = |n: &usize| came.nth(*n).is_some_and(|it| !it.stays());
    let takes = |line: &Line<Slot>| match &line.is {
        Slot::Asks(_) => false,
        Slot::Talk { n, .. } => !line.needs && goes(n),
        Slot::Same { all, .. } => !line.needs && all.iter().any(goes),
        _ => !line.needs,
    };
    let shown = shown_asks(parts.iter().flat_map(|part| part.lines.iter().map(|line| &line.is)));
    let some = !page.through.clears_in(d, &shown).is_empty() || parts.iter().any(|it| it.lines.iter().any(takes));
    let mut may = some
        && came.look.which == Which::Open
        && came.look.words.trim().is_empty()
        && !waits
        && page.only != Some(Only::Sent);
    for part in parts {
        let needs = part.name == NEEDS;
        // Who asks stands on top, and their colour says why. The place at the left has the words and the number.
        if !needs {
            out.push(Slot::Part { name: part.name.into_owned(), clear: std::mem::take(&mut may) });
        }
        let begins = out.len();
        for line in part.lines {
            let deep: Vec<_> = match &line.is {
                Slot::Same { all, open: true, .. } => all.iter().filter_map(|n| Some((*n, came.nth(*n)?.id))).collect(),
                _ => vec![],
            };
            out.push(line.is);
            out.extend(deep.into_iter().map(|(n, id)| Slot::Talk { n, id, deep: true }));
        }
        if needs {
            for (above, id) in justs.drain(..) {
                out.insert((begins + above).min(out.len()), Slot::Just(id));
            }
        }
    }
    let (done, works) = (page.only == Some(Only::Done), page.only == Some(Only::Works));
    if empty && page.groups(d).is_empty() {
        out.push(Slot::Empty(if works { "No agents are working.".into() } else { nothing(d, waits) }));
    }
    if works {
        out.push(Slot::Works);
        return out;
    }
    if !empty {
        out.extend(d.says_of_sent().map(Slot::Note));
    }
    if page.asks_here() && !waits && came.stream().is_some() && d.table().sift.is_empty() {
        // Who has something to do is only asked for the mail, which is the most of it.
        let offers = d.fills().filter(|it| !it.1 && (empty || it.0.way == Way::Mailbox)).map(|it| it.0);
        let offers: Vec<_> = offers.map(Slot::Offer).collect();
        if !offers.is_empty() {
            out.push(Slot::Part { name: CONNECT.into(), clear: false });
            out.extend(offers);
        }
    }
    if came.stream().is_some_and(|it| it.more) {
        out.push(Slot::More);
    }
    if page.asks_here() && !waits {
        out.extend(came.stream().into_iter().flat_map(|it| &it.habits).map(|it| Slot::Habit(it.handle.clone())));
    }
    if done {
        out.push(Slot::Done);
    }
    out
}

fn nothing(d: &Desk, waits: bool) -> String {
    let came = d.came();
    let chosen = came.look.feed.as_deref().and_then(|key| came.feed(key));
    if let Some(says) = sifts::nothing(d).filter(|_| came.stream().is_some()) {
        return says;
    }
    // Only what stands there: where the person wrote last it is in Sent.
    let here = |it: &Feed| it.open.saturating_sub(it.sent);
    let open = chosen.map_or_else(|| came.feeds().iter().map(here).sum(), here);
    match came.look.which {
        _ if came.stream().is_none() => "Looking everywhere",
        _ if !came.look.words.trim().is_empty() => "Nothing like it.",
        _ if waits => "Nothing needs you.",
        _ if came.look.way.is_some() => return d.says_of_sent().unwrap_or_else(|| "You sent nothing yet.".into()),
        Which::Open if came.feeds().iter().all(|it| it.kind == Kind::Agent) => "Nothing came in yet.",
        Which::Open if came.look.worth && open > 0 => {
            return format!("Nothing important. {open} more under {}.", came::EVERYTHING);
        }
        Which::Open => "Nothing is open.",
        Which::Later => "Nothing waits for later.",
        Which::Done => "Nothing is done yet.",
    }
    .into()
}

impl Page {
    /// What was sent, and nothing is looked for in it.
    fn is_sent(&self, d: &Desk) -> bool {
        self.only == Some(Only::Sent) && d.came().look.words.trim().is_empty()
    }

    /// The line that the keys are at.
    pub fn here(&self) -> Option<Is> {
        match self.at {
            Some(At::Talk(id)) => Some(Is::Talk(id)),
            Some(At::Same(key)) => Some(Is::Same(key)),
            Some(_) => None,
            None => self.first.or_else(|| self.through.at().filter(|at| self.asks(*at)).map(Is::Asks)),
        }
    }

    /// Without a choice the first line is chosen, and it stays so also when another one comes over it: whoever is about to
    /// press a key means what they see.
    pub fn begins(&mut self, d: &Desk) {
        let lines = lines(d, self);
        let stays = self.first.filter(|is| lines.nth(*is).is_some());
        let asks = self.through.at().is_some_and(|at| self.asks(at));
        let some = self.at.is_none() && !self.reading();
        let may = !asks && !self.had && !self.through.waits_back();
        self.first = stays.or_else(|| lines.keys.first().copied().filter(|_| may)).filter(|_| some);
        // Also while more is on its way: whoever sees a line under the keys must not clear another one when it goes.
        self.had |= d.came().shows_looked() && (self.first.is_some() || asks || !some);
    }

    /// The keys are at this line. `reads`: and it is read beside the table.
    pub fn stands(&mut self, is: Is, reads: bool) {
        self.first = None;
        match is {
            Is::Talk(id) => {
                self.at = Some(At::Talk(id));
                if reads {
                    (self.open, self.field, self.reads) = (self.at, None, false);
                }
            }
            Is::Same(key) => self.at = Some(At::Same(key)),
            Is::Asks(at) => {
                self.at = None;
                self.through.stands_at(at);
                if reads {
                    (self.open, self.reads) = (None, true);
                    if self.through.open() != Some(at) {
                        self.turns(at);
                    }
                }
            }
        }
    }

    /// The keys go so many lines on. Whoever reads goes on reading there. `takes`: what they pass is chosen.
    pub fn moves(&mut self, d: &Desk, by: isize, takes: bool) {
        let (lines, under) = (lines(d, self), self.places(d));
        let all = &lines.keys;
        let now = self.here().and_then(|is| lines.nth(is));
        // What agents finished stands under the last line, and the keys go on there.
        let below = self.at.and_then(|at| under.iter().position(|it| *it == at));
        let goes = match (now, below) {
            (_, Some(0)) if by < 0 => None,
            (_, Some(n)) => Some(n.saturating_add_signed(by).min(under.len() - 1)),
            (Some(n), None) if by > 0 && n + 1 >= all.len() => Some(0),
            (None, None) if all.is_empty() => Some(0),
            _ => None,
        };
        if let Some(at) = goes.and_then(|n| under.get(n)) {
            return self.at = Some(*at);
        }
        let last = all.len().saturating_sub(1);
        let to = if below.is_some() { last } else { now.map_or(0, |now| now.saturating_add_signed(by).min(last)) };
        let Some(is) = all.get(to).copied() else { return };
        if takes {
            self.here().into_iter().chain([is]).for_each(|is| self.takes(d, is, Some(true)));
        }
        let reads = self.reading();
        self.stands(is, reads);
    }

    /// The keys go on to the line after this one, or before it when it is the last.
    pub fn passes(&mut self, d: &Desk, gone: Is) {
        if self.here() != Some(gone) {
            return;
        }
        let (lines, reads) = (lines(d, self), self.reading());
        let all = &lines.keys;
        let Some(n) = lines.nth(gone) else { return };
        let mut after = all[n + 1..].iter();
        // Those that stand under their sender go with it.
        let ids: HashSet<_> =
            if let Is::Same(key) = gone { lines.letters(d, key) } else { vec![] }.into_iter().collect();
        let next = after.find(|it| !matches!(it, Is::Talk(id) if ids.contains(id)));
        match next.or(all[..n].last()).copied() {
            Some(is) => self.stands(is, reads),
            None => self.shuts(),
        }
    }

    pub fn is_taken(&self, is: Is) -> bool {
        match is {
            Is::Talk(id) => self.chosen.contains(&id),
            Is::Asks(at) => self.through.is_marked(at),
            Is::Same(_) => false,
        }
    }

    /// Something is done with it together with others. `on`: nothing turns it round.
    pub fn takes(&mut self, d: &Desk, is: Is, on: Option<bool>) {
        self.last = Some(is);
        match is {
            Is::Asks(at) => {
                if on != Some(self.through.is_marked(at)) {
                    self.through.mark(d, at, false);
                }
            }
            Is::Talk(_) | Is::Same(_) => {
                let ids = if let Is::Same(key) = is { lines(d, self).letters(d, key) } else { vec![] };
                let ids = if let Is::Talk(id) = is { vec![id] } else { ids };
                let on = on.unwrap_or_else(|| !ids.iter().all(|id| self.chosen.contains(id)));
                for id in ids {
                    _ = if on { self.chosen.insert(id) } else { self.chosen.remove(&id) };
                }
            }
        }
    }

    /// All from the one that was chosen last to here.
    pub fn takes_to(&mut self, d: &Desk, is: Is) {
        let lines = lines(d, self);
        match (self.last.and_then(|it| lines.nth(it)), lines.nth(is)) {
            (Some(a), Some(b)) => {
                lines.keys[a.min(b)..=a.max(b)].iter().for_each(|is| self.takes(d, *is, Some(true)));
            }
            _ => self.takes(d, is, Some(true)),
        }
    }

    pub fn many_taken(&self) -> usize {
        self.chosen.len() + self.through.marks().len()
    }

    pub fn has_taken(&self) -> bool {
        !self.chosen.is_empty() || !self.through.marks().is_empty()
    }
}

/// It is read beside the table, and the table stays as it is.
pub fn shows_beside(nova: &mut Nova, is: Is) {
    change(nova, |page, d| match is {
        Is::Talk(id) => reads(page, d, id),
        _ => page.stands(is, true),
    });
    hint::hush(nova);
}

/// One that stands under its sender comes out of there.
pub fn reads(page: &mut Page, d: &Desk, id: Id) {
    let Some(it) = d.came().of(id) else { return };
    let key = came::sender(d, it).filter(|key| lines(d, page).letters(d, *key).contains(&id));
    page.unfolded.extend(key.filter(|key| !page.unfolded.contains(key)));
    page.stands(Is::Talk(id), true);
}

/// What is done with one goes, and the next line comes to its place.
pub fn does(nova: &mut Nova, is: Is, does: DoTalk, says: &str) {
    let clock = nova.clock;
    let says = nova.desk.says_done_with(&does, says);
    change(nova, |page, d| {
        let (ids, says) = match is {
            Is::Talk(id) => (vec![id], says),
            Is::Same(key) => {
                let mut all = lines(d, page).letters(d, key);
                let every = all.clone();
                let seen = seen(d, page, clock);
                all.retain(|id| seen.talks.contains(id));
                // The line itself has only just come.
                if all.is_empty() {
                    all = every;
                }
                let mut says = says.chars();
                let first = says.next().into_iter().flat_map(char::to_lowercase).collect::<String>();
                let many = words::many(all.len(), "letter", "letters");
                let says = format!("{many} {first}{}", says.as_str());
                (all, says)
            }
            Is::Asks(_) => return,
        };
        page.passes(d, is);
        d.do_talks(ids, does, &says);
    });
    nova.later(beside::keeps_keys);
}

/// The letters of this sender, one by one, or as one line again.
pub fn unfolds(nova: &mut Nova, key: u64) {
    change(nova, |page, _| {
        page.at = Some(At::Same(key));
        if page.unfolded.contains(&key) { page.unfolded.retain(|it| *it != key) } else { page.unfolded.push(key) }
    });
}

/// What all that are chosen are told.
#[derive(Clone, Copy, PartialEq)]
pub enum All {
    Agent,
    Clear,
    Later,
    Not,
}

pub fn does_all(nova: &mut Nova, what: All) {
    let later = change(nova, |page, d| {
        // The keys go on to the next one that stays.
        let lines = lines(d, page);
        let all = &lines.keys;
        let here = page.here().and_then(|is| lines.nth(is)).unwrap_or(0);
        let stays = |is: &&Is| !page.is_taken(**is);
        let next = all[here.min(all.len())..].iter().find(stays).or(all.iter().rfind(stays)).copied();
        let ids: Vec<_> = std::mem::take(&mut page.chosen).into_iter().collect();
        let says = words::many(ids.len(), "thing", "things");
        match what {
            All::Agent => {
                let needs = page.through.marks().iter().map(|it| About::Need(*it));
                let all: Vec<_> = ids.into_iter().map(About::Talk).chain(needs).collect();
                page.through.key(d, Go::Unmark);
                d.send_to_agent(&all, None);
            }
            All::Clear => {
                let asks: Vec<_> = page.through.each(d).into_iter().filter(|at| page.through.is_marked(*at)).collect();
                page.through.clear_these(d, &asks);
                if !ids.is_empty() {
                    let says = words::many(ids.len() + asks.len(), "thing", "things");
                    d.do_talks(ids, DoTalk::Done, &format!("{says} cleared"));
                }
            }
            _ if ids.is_empty() => {}
            All::Later => {
                let until = d.later().0;
                let says = format!("{says} put off until {}", d.at_the_wall(until));
                d.do_talks(ids, DoTalk::Later(until), &says);
            }
            All::Not => d.not_worth(&ids, &format!("{says} not important")),
        }
        page.at = None;
        if let Some(is) = next {
            page.stands(is, false);
        }
        what == All::Later && !page.through.marks().is_empty()
    });
    if later {
        inbox::pressed(nova, &Press::Marked(None));
    }
}

/// How many are chosen, and what is done with all of them.
pub fn taken(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (talks, asks) = (page.chosen.len(), page.through.marks().len());
    let note = |all: bool| if all || asks == 0 { String::new() } else { format!("{talks} of {}", talks + asks) };
    let ways = [
        ("agent", SEND, All::Agent, note(true)),
        ("settle", CLEAR, All::Clear, note(true)),
        ("later", words::LATER, All::Later, note(true)),
        ("not", "Not important", All::Not, note(false)),
    ];
    // The same answer for all that ask it, when nothing else is among them. To take it off the list is what Clear does.
    let answers = if talks == 0 { page.through.together(&nova.desk) } else { vec![] };
    let own = |it: &&Button| !matches!(&it.does, Press::Marked(None)) && it.words != words::OFF_THE_LIST;
    let answers: Vec<_> = answers.iter().filter(own).collect();
    let acts = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at => <div class="centre-ways">
            for it in answers.iter(), key = it.words.clone() {
                <button class="act" data-does={inbox::key_of(&it.does, 0)} on:click={{ let does = it.does.clone(); press(move |n| inbox::pressed(n, &does)) }}>{&it.words}if !it.note.is_empty() { <span class="need-note">{&it.note}</span> }</button>
            }
            for (key, name, what, note) in ways.iter().filter(|it| it.2 != All::Not || talks > 0), key = *key {
                <button class="act" class:main={*what == All::Agent} data-does={*key} on:click={{ let what = *what; press(move |n| does_all(n, what)) }}>{*name}if !note.is_empty() { <span class="need-note">{note}</span> }</button>
            }
        </div>)
    };
    row::chosen(doc, at, talks + asks, 0, acts, press(|n| change(n, |page, d| page.lets_go(d))))
}

/// The edge of a column that one pulls. `to`: 1 at its right, and less than nothing at its left.
fn edge(
    doc: &mut Document,
    at: NodeId,
    name: &'static str,
    (of, to): (&'static str, f32),
    (_, least, most): (u16, u16, u16),
    makes: impl Fn(&mut Table, Option<u16>) + Copy + 'static,
) -> NodeId {
    let now = move |doc: &mut Document, grip: NodeId| {
        let zoom = doc.current_zoom(grip);
        (doc.closest(grip, of).map_or(0.0, |it| doc.rect(it).raw().w / zoom), zoom * to)
    };
    grip(doc, at, ("table-edge", name, false, 16.0), now, move |doc, _, wide| {
        let wide = wide.map(|it| it.clamp(f32::from(least), f32::from(most)).round() as u16);
        soon(doc, move |n| n.act(|d| d.make_table(|t| makes(t, wide))));
    })
}

fn head(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let sorts = nova.desk.table().sorts;
    let heads = HEADS.map(|(by, _)| (by, called(&nova.desk, by)));
    let wide = if in_sent(&nova.desk) { "How wide To is" } else { "How wide From is" };
    ui!(retain doc, at => <div class="table-head" role="group" aria-label="Sort by">
        <span class="table-tick">{|doc: &mut Document, at| sifts::tick(doc, at, nova, page)}</span>
        for (by, name) in heads, key = name {
            <div class="table-of" class:of-from={by == Column::From} class:of-about={by == Column::About} class:of-when={by == Column::When}>
                <button class="act bare table-sort" class:on={sorts.by == by} class:turned={sorts.by == by && sorts.turned} aria-pressed={(sorts.by == by).to_string()}
                    aria-label={format!("Sort by {name}")} on:click={press(move |n| n.act(|d| d.make_table(|t| t.sorts.press(by))))}><span>{name}</span>if sorts.by == by && sorts != table::Sorts::default() { <i:{Icon::ChevronDown12}/> }</button>
                <div>{|doc: &mut Document, at| match by {
                    Column::From => edge(doc, at, wide, (".table-of", 1.0), FROM, |t, wide| t.from = wide),
                    _ => ui!(retain doc, at => <span></span>),
                }}</div>
            </div>
        }
        // Where there is no room for the heads.
        <button id={SORTED_BY} class="act bare table-sort table-narrow" class:turned={sorts.turned} title="Sort by" aria-label={format!("Sorted by {}", called(&nova.desk, sorts.by))} aria-haspopup="menu" on:click={press(sorted)}><span>{called(&nova.desk, sorts.by)}</span><i:{Icon::ChevronDown12}/></button>
    </div>)
}

fn sorted(nova: &mut Nova) {
    let all = sorting(nova);
    nova.menu(Under::Node(SORTED_BY.into()), "Sort by", all);
}

/// The same as the heads do: another one, or the same the other way round.
pub fn sorting(nova: &Nova) -> Vec<MenuItem> {
    let now = nova.desk.table().sorts.by;
    let one = |(by, _): (Column, &'static str)| {
        let does = press(move |n: &mut Nova| n.act(|d| d.make_table(|t| t.sorts.press(by))));
        MenuItem::new(called(&nova.desk, by)).checked(by == now).on_click(move |doc| does.now(doc))
    };
    COLUMNS.map(one).into()
}

/// The table, and beside it what is read.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (reads, table) = (page.reading(), nova.desk.table());
    let wide = |it: Option<u16>, (comes, ..): (u16, u16, u16)| f32::from(it.unwrap_or(comes));
    let later = nova.desk.came().look.which == Which::Later;
    let works = page.only == Some(Only::Works);
    // Beside a session it has a head of its own, and there is no room for columns.
    let small = beside::session(nova).is_some();
    ui!(retain doc, at => <div class="mail" class:mail-reads={reads} class:mail-later={later} class:marking={page.has_taken()}
        style:--from={wide(table.from, FROM)} style:--reads={wide(table.reads, READS)}>
        // At the side what is read lies over it, and so it stands where it stood.
        <div class="mail-table" inert={reads && beside::is_aside(nova)}>
            if small { <div>{|doc: &mut Document, at| sifts::chips(doc, at, nova, page)}</div> } else { <div>{|doc: &mut Document, at| came::head(doc, at, nova, page)}</div> }
            if !works && !small { <div>{|doc: &mut Document, at| head(doc, at, nova, page)}</div> }
            <div>{|doc: &mut Document, at| letter::rows(doc, at, nova, page)}</div>
            // Nothing moves away from under the pointer.
            <div class="mail-list scrolls soft-end" on:pointerenter={|doc: &mut Document, ev: &mut Event| stands(doc, ev, |n, held| { n.act(|d| d.hold_needs(held)); if !held { points(n, None) } })} on:pointerleave={|doc: &mut Document, ev: &mut Event| {
                leaves(doc, ev);
                // Then it lies on none of them.
                soon(doc, |n| n.see::<Mine>().0.borrow_mut().lies = None);
            }}>{|doc: &mut Document, at| list(doc, at, nova, page)}</div>
        </div>
        if reads { <div class="mail-side" exit={ExitTransition::class("bye")}>
            <div>{|doc: &mut Document, at| edge(doc, at, "How wide it is read", (".mail-side", -1.0), READS, |t, wide| t.reads = wide)}</div>
            <div class="mail-open scrolls" role="region" aria-label="Open">{|doc: &mut Document, at| came::opened(doc, at, nova, page)}</div>
        </div> }
    </div>)
}

/// A letter whose answer is ready stands there as a question, and is the same line under the pointer.
fn key_of(d: &Desk, lines: &Lines, slot: &Slot) -> u64 {
    let card =
        if let Slot::Talk { n, deep: false, .. } = slot { d.came().nth(*n).and_then(|it| it.card) } else { None };
    let asks = card.map(|id| Asked::Need(Need::Decision(id)));
    let asks = asks.filter(|at| !lines.places.contains_key(&Is::Asks(*at)));
    asks.map_or_else(|| slot.key(), |at| Slot::Asks(at).key())
}

fn list(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let list = ui!(retain doc, host => <div class="mail-lines"></div>);
    let lines = lines(&nova.desk, page);
    if page.drawn.borrow().as_ref().is_none_or(|(at, had)| *at != list || !Rc::ptr_eq(had, &lines)) {
        let slots = &lines.all;
        WALKED.set(WALKED.get() + slots.len() as u64);
        let keys = slots.iter().map(|it| (key_of(&nova.desk, &lines, it), 0));
        doc.sync_items(list, ItemSelection::Widget, once(keys), |i, _| slots[i].high());
        doc.set_item_overscan(list, 4);
        if let Some((_, had)) = page.drawn.borrow().as_ref().filter(|it| it.0 == list) {
            let mut late = page.late.borrow_mut();
            late.retain(|it| nova.clock - it.0 < BLINK);
            late.extend(came_into(&nova.desk, &lines, had).map(|it| (nova.clock, it)));
        }
        page.drawn.replace(Some((list, lines.clone())));
    }
    doc.pin_item(list, page.here().and_then(|is| lines.places.get(&is)).map(|it| it.0));
    bind(doc, list, nova, page);
    list
}

/// Those that came in sight.
pub fn bind(doc: &mut Document, list: NodeId, nova: &Nova, page: &Page) {
    let Some((_, lines)) = page.drawn.borrow().clone() else { return };
    doc.bind_item_rows(list, |doc, i, _, old| {
        let host = old.unwrap_or_else(|| doc.create(Tag::Div));
        if let Some(slot) = lines.all.get(i) {
            // Those beside each other that are chosen are one ground.
            let taken = |n: Option<usize>| {
                n.and_then(|n| lines.all.get(n)).and_then(Slot::is).is_some_and(|is| page.is_taken(is))
            };
            let joins = if taken(Some(i)) { [taken(i.checked_sub(1)), taken(Some(i + 1))] } else { [false; 2] };
            draws(doc, host, nova, page, slot, joins);
        }
        host
    });
}

fn draws(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, slot: &Slot, joins: [bool; 2]) -> NodeId {
    let came = nova.desk.came();
    let nothing = |doc: &mut Document| ui!(retain doc, host => <span></span>);
    match slot {
        Slot::About => match came.look.feed.as_deref().and_then(|key| came.feed(key)) {
            Some(it) => {
                ui!(retain doc, host => <div class="mail-about-it">{|doc: &mut Document, at| came::about(doc, at, nova, it)}</div>)
            }
            None => nothing(doc),
        },
        Slot::Sorted(by, batch) => {
            match came.stream().into_iter().flat_map(|it| &it.sorted).find(|it| (it.by, it.batch) == (*by, *batch)) {
                Some(it) => came::sorts(doc, host, nova, it),
                None => nothing(doc),
            }
        }
        Slot::Habit(whom) => match came.stream().and_then(|it| it.habits.iter().find(|it| it.handle == *whom)) {
            Some(it) => came::habit(doc, host, it),
            None => nothing(doc),
        },
        Slot::Part { name, clear } => ui!(retain doc, host => <div class="table-part">
            <h3>{name}</h3>
            if *clear { <button id="clear-all" class="act bare mail-clear" title="All that needs no answer. What somebody wrote to you alone stays until you read it" on:click={press(came::clears)}>"Clear all"</button> }
        </div>),
        Slot::Just(id) => inbox::answered(doc, host, &page.through, *id),
        Slot::Empty(says) => ui!(retain doc, host => <div class="table-none">
            <p>{says}</p>
            if !nova.desk.table().sift.is_empty() { <button class="act" data-does="reset-filters" on:click={press(sifts::clears)}>{sifts::RESET}</button> }
            if page.asks_here() { for (i, it) in nova.desk.goes_on_without().into_iter().enumerate(), key = i {
                <p class="table-goes">{|doc: &mut Document, at| { let it = it.clone(); clock::tells(doc, at, it.time.unwrap_or(0), move |ms| it.says(ms)) }}</p>
            } }
        </div>),
        Slot::Note(says) => ui!(retain doc, host => <p class="came-says" role="status">{says}</p>),
        Slot::Done => agents::draw_done(doc, host, nova, page),
        Slot::Works => agents::draw(doc, host, nova, page),
        Slot::Offer(it) => offer(doc, host, it),
        Slot::More => {
            // Whoever comes to the end finds more there.
            if came.many() as u32 >= came.look.count {
                soon(doc, more);
            }
            ui!(retain doc, host => <button id="came-more" class="head" on:click={press(more)}>"Show more"</button>)
        }
        Slot::Asks(at) => match of_asks(&nova.desk, page, Is::Asks(*at), *at) {
            Some(it) => {
                let of = if let Asked::Need(need) = at { Some(About::Need(*need)) } else { None };
                line(doc, host, nova, page, &it, Extra { of, joins, ..Extra::default() })
            }
            None => nothing(doc),
        },
        Slot::Talk { n, id, deep } => match came.nth(*n).filter(|it| it.id == *id) {
            Some(it) => {
                let one = of_talk(&nova.desk, Is::Talk(*id), it);
                let of = one.needs.then_some(About::Talk(*id));
                line(doc, host, nova, page, &one, Extra { of, talk: Some(it), deep: *deep, same: None, joins })
            }
            None => nothing(doc),
        },
        Slot::Same { key, all, open, unseen } => match came.nth(all[0]) {
            Some(it) => {
                let mut one = of_talk(&nova.desk, Is::Same(*key), it);
                // No line is so wide that one sees more of them.
                let others = all[1..].iter().take(NAMED).filter_map(|n| came.nth(*n));
                one.about = others.map(|it| came::titled(it).0).collect::<Vec<_>>().join(", ").into();
                one.unseen = *unseen;
                line(
                    doc,
                    host,
                    nova,
                    page,
                    &one,
                    Extra { talk: Some(it), same: Some((all.len(), *open)), ..Extra::default() },
                )
            }
            None => nothing(doc),
        },
    }
}

/// Of a mailbox the name before its sign is enough, as long as no other one begins like it. Who points at it reads all.
pub fn mailbox<'a>(nova: &Nova, name: &'a str) -> (&'a str, &'a str) {
    let Some((short, _)) = name.split_once('@').filter(|it| !it.0.is_empty()) else { return (name, "") };
    let alike = |feed: &&Feed| feed.name.split_once('@').is_some_and(|it| it.0 == short);
    let alone = nova.desk.came().feeds().iter().filter(alike).count() < 2;
    (if alone { short } else { name }, name)
}

/// Which mailbox it came to, where more than one has the same sign.
fn one_of_mailboxes<'a>(nova: &Nova, name: &'a str) -> Option<(&'a str, &'a str)> {
    let mails = || nova.desk.came().feeds().iter().filter(|it| it.kind == Kind::Mail);
    (mails().count() > 1 && mails().any(|it| it.name == name)).then(|| mailbox(nova, name))
}

/// A place that would bring something in, as a line like the others. A press connects it.
fn offer(doc: &mut Document, host: NodeId, it: &'static services::Service) -> NodeId {
    let mail = it.way == Way::Mailbox;
    let (id, name, kind) = if mail {
        ("connect-mail".into(), "Mail", Kind::Mail)
    } else {
        (format!("connect-{}", it.key), it.name, Kind::Service)
    };
    let what = if mail { "Gmail, iCloud, Outlook and every other mailbox" } else { it.what };
    ui!(retain doc, host => <div class="mail-row mail-offer"><button id={id} class="row mail-to" aria-label={format!("{CONNECT} {name}")} on:click={press(move |n| if mail { connected::show(n, Step::Mailbox) } else { connect::go(n, it) })}>
        <span class="mail-sign">{|doc: &mut Document, at| came::logo(doc, at, it.key, kind, "")}</span>
        <span class="mail-by-whom"><span class="mail-who fades">{name}</span></span>
        <span class="mail-words fades"><span class="mail-about">{what}</span></span>
        <span class="mail-connect">{CONNECT}</span>
    </button></div>)
}

fn more(nova: &mut Nova) {
    nova.act(|d| d.look_for(|look| look.count = (look.count + 200).min(nova_desk::came::MOST)));
}

/// What a line has beside its words.
#[derive(Default)]
struct Extra<'a> {
    /// What it asks, and so its answers.
    of: Option<About>,
    talk: Option<&'a One>,
    deep: bool,
    /// So many of one sender, and whether they stand under it.
    same: Option<(usize, bool)>,
    /// The line over it is chosen like this one, and the line under it.
    joins: [bool; 2],
}

fn sign(doc: &mut Document, at: NodeId, nova: &Nova, is: Is, talk: Option<&One>) -> NodeId {
    let draft = matches!(is, Is::Asks(Asked::Need(Need::Typed(_)) | Asked::Away(Need::Typed(_))));
    if let Some(it) = talk {
        // What one of its own sessions wrote.
        if let Some(id) = it.thing.filter(|id| it.kind == Kind::Agent && nova.desk.nova() != Some(*id)) {
            return signs::helps(doc, at, nova.desk.provider(id), signs::Stands::Works);
        }
        let name = nova.desk.came().feed(&it.feed).map_or("", |it| &it.name);
        return came::logo(doc, at, &it.feed, it.kind, name);
    }
    let source = match is {
        Is::Asks(Asked::Need(Need::Decision(id)) | Asked::Away(Need::Decision(id)) | Asked::Many(id)) => {
            nova.desk.decision(id).map(|it| &*it.source)
        }
        _ => None,
    };
    match source {
        Some(MAIL) => came::logo(doc, at, MAIL, Kind::Mail, ""),
        Some(it) if services::by_key(it).is_some() => came::logo(doc, at, it, Kind::Service, ""),
        _ => match is {
            // That it asks says the head for all of them, and what else came of it the mark at its foot.
            Is::Asks(asked) if let Some(agent) = inbox::asker(nova, asked) => {
                let stands = inbox::went(nova, asked).map_or(signs::Stands::Works, Into::into);
                signs::helps(doc, at, agent, stands)
            }
            // What failed is red here, too. That it asks says the head for all of them.
            Is::Asks(asked) if let Some(sign) = inbox::went(nova, asked) => marks::draw(doc, at, sign, Icon::Cell),
            _ => ui!(retain doc, at => <span class="logo"><i:{if draft { Icon::Pencil } else { Icon::Cell }}/></span>),
        },
    }
}

/// The line became a question under the pointer a moment ago, with other buttons in other places. Nobody means those yet.
fn turned(nova: &Nova) -> bool {
    let at = nova.see::<Mine>().0.borrow().turned;
    at > 0.0 && (0.0..BLINK).contains(&(nova.down - at))
}

/// What stands on a line comes where one was about to press the line itself, so in the first blink a press is for that.
fn too_early(nova: &mut Nova, is: Is) -> bool {
    // It is about what was there as the press began. The line may have come elsewhere since, and another one under it.
    if turned(nova) {
        return true;
    }
    let early = (0.0..BLINK).contains(&(nova.down - nova.see::<Over>().0));
    // The second press at once was for the line before, which is gone.
    if early && nova.presses < 2 {
        if let Is::Same(key) = is { unfolds(nova, key) } else { shows_beside(nova, is) }
    }
    early
}

/// An answer that stands in the line. What has to be read or written first leads beside the table.
fn answers(nova: &mut Nova, is: Is, of: About, it: &Reply) {
    if too_early(nova, is) {
        return;
    }
    match &it.does {
        Act::Open => shows_beside(nova, is),
        // Words to somebody are read once more in their field, and go from there.
        Act::Press(Press::Write(id) | Press::Send(id)) => {
            let id = *id;
            if letter::begins_at_card(nova, id) {
                return;
            }
            shows_beside(nova, is);
            inbox::pressed(nova, &Press::Write(id));
            change(nova, |page, d| page.through.takes_likely(d, id));
        }
        _ => inbox::replies(nova, of, View::Control, it),
    }
}

/// What stands on it: of a letter the answer itself, as long as that is short.
fn says(nova: &Nova, page: &Page, it: &Reply) -> String {
    match it.does {
        Act::Press(Press::Write(id) | Press::Send(id)) => page.through.short(&nova.desk, id),
        _ => None,
    }
    .unwrap_or_else(|| {
        if matches!(it.does, Act::Press(Press::Send(_))) { words::REPLY.into() } else { it.words.clone() }
    })
}

fn reply_key(it: &Reply, n: usize) -> String {
    match &it.does {
        Act::Press(does) => inbox::key_of(does, n),
        Act::Talk(_, DoTalk::Done) => "settle".into(),
        Act::Talk(..) | Act::Goes => "later".into(),
        Act::Open => "open".into(),
    }
}

pub fn id_of(is: Is) -> String {
    match is {
        Is::Asks(at) => format!("mail-{}", inbox::id_of(at)),
        Is::Talk(id) => row::id_of(At::Talk(id)),
        Is::Same(key) => row::id_of(At::Same(key)),
    }
}

fn line(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, it: &Line<Is>, has: Extra) -> NodeId {
    let is = it.is;
    let (on, taken) = (page.here() == Some(is), page.is_taken(is));
    // Why the last answer did not count stands where one answers again: here, or beside it once that is open.
    let refused =
        if let (Is::Asks(at), false) = (is, on && page.reading()) { page.through.card(&nova.desk, at) } else { None };
    let refused = refused.map(|it| it.came).filter(|it| !it.is_empty());
    let about = refused.as_deref().unwrap_or(&it.about);
    let id = id_of(is);
    let until: Option<Ms> = has.talk.filter(|it| it.stand == Stand::Later).and_then(|it| it.until);
    // An answer that brings it back, or when it comes by itself.
    let put_away = if let Is::Asks(Asked::Away(need)) = is { Some(need) } else { None };
    let put_off = put_away.and_then(|need| Some(nova.desk.put_away().iter().find(|it| it.1 == need)?.0));
    let until = until.or(put_off).map(|until| nova.desk.at_the_wall(until));
    let when = || until.as_deref().map_or(End::Ago(it.at), End::says);
    // Who only hears the line does not see what its column is called.
    let whom = if in_sent(&nova.desk) && has.talk.is_some() { format!("To {}", it.who) } else { it.who.to_string() };
    let heard = match has.same {
        Some((many, _)) => format!("{whom}, {many} letters, the newest: {}", it.title),
        None if let Some(why) = &refused => format!("needs you, {whom}, {}, {why}", it.title),
        None if it.needs => format!("needs you, {whom}, {}, {}", it.title, it.state.says()),
        None => format!("{whom}, {}, {}", it.title, it.state.says()),
    };
    let mailbox = one_of_mailboxes(nova, &it.source);
    let of_line = match is {
        Is::Talk(id) => Some(About::Talk(id)),
        Is::Asks(Asked::Need(need)) => Some(About::Need(need)),
        _ => None,
    };
    let with_this = of_line.is_some_and(|of| beside::has(nova, of));
    let word = matches!(it.state, State::Works | State::WithAgent | State::AgentAsks | State::AgentDone)
        .then(|| it.state.says());
    let word = if with_this { Some(beside::HERE) } else { word };
    let dot = it.state == State::New;
    // What it had last is still here. Whoever waits for something new sees where it would come from.
    let away = has.talk.and_then(|it| nova.desk.absent_of(it.id));
    let given = has.of.and_then(|of| Some((of, nova.desk.notice(of)?.answers)));
    let (of, given) = given.map_or((None, vec![]), |(of, all)| (Some(of), all));
    // One answer can stand in the line, when it is the likely one. All others are read first.
    let one = |it: &Reply| !matches!(it.does, Act::Goes | Act::Open | Act::Talk(..)) && it.words != words::LATER;
    let given: Vec<_> = given.into_iter().filter(one).take(1).collect();
    // The answer to a letter goes nowhere from here, so it stands here before it was read.
    let letter = match is {
        Is::Asks(Asked::Need(Need::Decision(id))) => nova.desk.decision(id),
        _ => None,
    };
    let letter = letter.filter(|it| given.is_empty() && it.source == MAIL && it.replies && !it.busy && !it.quiet);
    let reply =
        letter.map(|it| Reply { main: true, words: words::REPLY.into(), does: Act::Press(Press::Write(it.id)) });
    let given: Vec<_> = given.into_iter().chain(reply).collect();
    let place = match (on, given.is_empty()) {
        (_, false) => ANSWERED,
        (true, _) => HERE,
        _ => LINE,
    };
    let mut button = NodeId::default();
    let node = ui!(retain doc, host => <div class="mail-row" class:here={on} class:mail-taken={taken} class:joins-up={has.joins[0]} class:joins-down={has.joins[1]} class:mail-deep={has.deep} 
        on:pointerenter={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| { points(n, Some(is)); hint::enters(n, is); })}
        on:pointermove={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| hint::over(n, is))} on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| hint::out(n, is))}>
        <button ref={&mut button} id={id.clone()} class="row mail-one" class:on={on} class:unseen={it.unseen} class:mail-waits={it.needs} class:mail-same={has.same.is_some()} aria-current={on.to_string()} aria-expanded={has.same.map(|it| it.1.to_string())}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |n| pulled(n, is)); }
                float::asks(doc, ev, move |n, at| others(n, is, true, at));
            }}
            on:click={press(move |n| if let Is::Same(key) = is { unfolds(n, key) } else if !turned(n) { shows_beside(n, is) }).or_there(move |n| goes(n, is))}>
            <span class="mail-sign">{|doc: &mut Document, at| sign(doc, at, nova, is, has.talk)}</span>
            <span class="mail-by-whom"><span class="mail-who fades">{&*it.who}</span>if let Some((short, whole)) = mailbox { <span class="mail-at fades" title={whole}>{short}</span> }if let Some(it) = &away { <span class="mail-on">{|doc: &mut Document, at| signs::gone(doc, at, it, true)}</span> }if let Some((many, _)) = has.same { <span class="mail-many digits">{many.to_string()}<i:{Icon::ChevronDown12}/></span> }</span>
            <span class="mail-what"><span class="mail-words fades"><span class="mail-title">{&*it.title}</span>if !about.is_empty() { <span class="mail-about">{about}</span> }</span>
                if let Some(word) = word { <span class="mail-state">{word}</span> } else if dot { <span class="mail-state mail-dot" title={it.state.says()}></span> }</span>
            <span class="mail-since digits">{|doc: &mut Document, at| when().draw(doc, at)}</span>
        </button>
        <button class="icon mail-box" role="checkbox" aria-checked={taken.to_string()} title="Choose, X" aria-label={format!("Choose {}, {}", it.who, it.title)} on:click={press(move |n| change(n, |page, d| page.takes(d, is, None)))}><i:{Icon::Check12}/></button>
        if put_away.is_none() { <div class="mail-acts">
            for (n, one, of) in given.iter().enumerate().filter_map(|(n, one)| Some((n, one, of?))), key = reply_key(one, n) {
                <button class="act" class:main={one.main} class:long={says(nova, page, one).chars().count() > SHORT} data-does={reply_key(one, n)} aria-label={format!("{}: {}", says(nova, page, one), it.title)} on:click={{
                    let one = one.clone();
                    press(move |n| answers(n, is, of, &one))
                }}>{says(nova, page, one)}</button>
            }
            <div>{|doc: &mut Document, at| ways(doc, at, nova, is, place)}</div>
        </div> } else if let Some(need) = put_away {
            <div class="mail-acts"><button class="act" data-does="back" on:click={press(move |n| inbox::pressed(n, &Press::Back(need)))}>"Bring it back"</button></div>
        }
    </div>);
    let heard = if let Some(it) = &away { marks::listed(&[&heard, &it.says()]) } else { heard };
    when().names(doc, button, heard);
    node
}

/// What one line is about, or all that stand in it.
fn abouts(d: &Desk, page: &Page, is: Is) -> Vec<About> {
    match is {
        Is::Talk(id) => vec![About::Talk(id)],
        Is::Same(key) => lines(d, page).letters(d, key).into_iter().map(About::Talk).collect(),
        Is::Asks(at) => page.through.needs(d, at).into_iter().map(About::Need).collect(),
    }
}

/// An agent asks it itself: one line says so, and nothing goes.
fn is_asked(nova: &mut Nova, is: Is) -> bool {
    let asks = asked_by(&nova.desk, is).is_some();
    if asks {
        nova.tell("An agent asks you this. Answer it here");
    }
    asks
}

/// A session of its own begins with it, and one stays here. The line says with whom it is until it is cleared.
pub fn sends(nova: &mut Nova, is: Is, pick: Option<Pick>) {
    if is_asked(nova, is) {
        return;
    }
    if !change(nova, |page, d| {
        let all = abouts(d, page, is);
        d.send_to_agent(&all, pick)
    }) {
        nova.focus_box();
    }
}

/// Off the page, whatever it is. In the mailbox a letter is only read then, and Undo makes it unread again.
pub fn clears(nova: &mut Nova, is: Is) {
    match is {
        Is::Asks(at) => change(nova, |page, d| {
            page.passes(d, is);
            page.through.clear_these(d, &[at]);
        }),
        _ => does(nova, is, DoTalk::Done, "Cleared"),
    }
}

/// Where the thing itself is, for the line that has the keyboard.
const THERE: &str = if cfg!(target_os = "macos") { "Cmd+Enter" } else { "Ctrl+Enter" };

/// What is in the hand when one pulls this line: all that are chosen, if it is one of them.
pub fn pulled(nova: &Nova, is: Is) -> Vec<About> {
    let page = nova.see::<Mine>().0.borrow();
    if !page.is_taken(is) {
        return abouts(&nova.desk, &page, is);
    }
    let lines = lines(&nova.desk, &page);
    let taken = lines.keys.iter().copied().filter(|it| page.is_taken(*it));
    taken.flat_map(|it| abouts(&nova.desk, &page, it)).collect()
}

/// Its letter, when words to whoever wrote it can go from here.
pub fn answered_here(d: &Desk, is: Is) -> Option<DecisionId> {
    let id = match is {
        Is::Asks(Asked::Need(Need::Decision(id))) => id,
        Is::Talk(id) => d.came().of(id)?.card?,
        _ => return None,
    };
    d.decision(id).filter(|it| it.replies && !it.busy && it.state == Decided::Open).map(|_| id)
}

/// The one that it is about, or the newest of several.
fn about(d: &Desk, page: &Page, is: Is) -> Option<About> {
    match is {
        Is::Asks(Asked::Need(need)) => Some(About::Need(need)),
        _ => abouts(d, page, is).into_iter().next(),
    }
}

/// To its own place: the conversation in Gmail, the ticket in Linear. False: it has none.
pub fn goes(nova: &mut Nova, is: Is) -> bool {
    let of = about(&nova.desk, &nova.see::<Mine>().0.borrow(), is);
    of.is_some_and(|of| goes_to(nova, of))
}

pub fn goes_to(nova: &mut Nova, of: About) -> bool {
    let goes = nova.act(|d| d.go_there(of));
    if goes {
        nova.focus_box();
    }
    goes
}

/// The session that asks this itself. Another one has nothing to do with it.
fn asked_by(d: &Desk, is: Is) -> Option<ThingId> {
    if let Is::Asks(Asked::Need(need)) = is { d.session_of(need).map(|it| it.id) } else { None }
}

/// Whoever gets it when one names nobody.
fn gets(nova: &Nova) -> Icon {
    nova.desk.gets_it().map_or(Icon::MessageSquare, |agent| marks::agent(&agent))
}

/// Everything else that one can do with it. `agent`: nothing beside it sends it to one.
fn others(nova: &mut Nova, is: Is, agent: bool, under: Under) {
    let d = &nova.desk;
    // What an agent asks itself goes to no other one.
    let sent = asked_by(d, is).is_none();
    let own =
        sent.then(|| item(Icon::Pencil, "Send with your own words", move |n: &mut Nova| hands(n, is)).keys("Shift+S"));
    let there = about(d, &nova.see::<Mine>().0.borrow(), is).and_then(|of| d.place_outside(of));
    let there = there.map(|it| {
        let there = item(Icon::ExternalLink, format!("Open in {}", it.site), move |n: &mut Nova| _ = goes(n, is));
        there.keys(THERE)
    });
    let box_under = under.clone();
    let adds = item(Icon::MessageSquare, format!("{}\u{2026}", gives::GIVE), move |n: &mut Nova| {
        if let Some(given) = Given::new(n, pulled(n, is)) {
            gives::chooses(n, Rc::new(given), box_under.clone());
        }
    });
    let gets = gets(nova);
    let agent = (agent && sent).then(|| item(gets, SEND, move |n: &mut Nova| sends(n, is, None)).keys("S"));
    let mut all: Vec<_> = there.into_iter().chain(agent).chain(own).chain([adds]).collect();
    all.extend(d.may_get().into_iter().filter(|_| sent).map(|(name, pick)| {
        item(marks::agent(nova_model::of_account(&pick.agent).0), format!("Send to {name}"), move |n: &mut Nova| {
            sends(n, is, Some(pick.clone()))
        })
    }));
    match is {
        Is::Asks(at) => all.push(item(Icon::Clock, words::LATER, move |n: &mut Nova| {
            // The keys and what is read stay where they are.
            if let Asked::Need(need) = at {
                inbox::pressed(n, &Press::Later(need))
            }
        })),
        Is::Talk(id) => {
            // Under what nobody reads an answer to stands no way to write.
            if d.came().of(id).is_some_and(|it| it.deaf) && d.writes_to(id).is_some() {
                let goes = move |n: &mut Nova| _ = letter::begins(n, Begins::Forward, Some(id));
                all.push(item(Icon::ArrowRight, "Forward", goes).keys("F"));
            }
            all.extend(came::later(d, is));
            all.extend(came::judges(d, id));
        }
        Is::Same(_) => all.extend(came::later(d, is)),
    }
    nova.menu(under, "More", all);
}

/// Into the box of a new tab, where one says something to it first.
pub fn hands(nova: &mut Nova, is: Is) {
    if is_asked(nova, is) {
        return;
    }
    change(nova, |page, d| {
        let all = abouts(d, page, is);
        d.say_with(&all);
    });
    nova.focus_box();
}

/// To an agent, or off the page, with one press each, and never more than two beside the dots, which have the rest.
/// `place`: a line, the one that the keys are at, one with an answer of its own, or what is open.
pub fn ways(doc: &mut Document, at: NodeId, nova: &Nova, is: Is, place: &str) -> NodeId {
    let (here, answered) = (place == HERE, place == ANSWERED);
    let line = here || answered || place == LINE;
    let of = match is {
        Is::Talk(id) => Some(About::Talk(id)),
        Is::Asks(Asked::Need(need)) => Some(About::Need(need)),
        _ => None,
    };
    let (with, more) = (
        of.filter(|of| nova.desk.is_with(*of).is_some()),
        format!("{}-more-{}", if line { LINE } else { place }, id_of(is)),
    );
    let asks = asked_by(&nova.desk, is);
    let over =
        if let Is::Talk(id) = is { nova.desk.came().of(id).is_some_and(|it| it.stand == Stand::Done) } else { false };
    // Beside a session it goes to that one first. To another agent leads the menu behind the dots.
    let to = beside::session(nova).filter(|it| gives::takes(nova, *it)).is_some();
    let here_already = of.is_some_and(|of| beside::has(nova, of));
    // Beside what is read a line has no room for the words, and they lay over what one presses to open it.
    let says = |doc: &mut Document, at: NodeId, icon: Icon, words: &'static str| ui!(retain doc, at => <span class="mail-way"><i:{icon}/><span>{words}</span></span>);
    ui!(retain doc, at => <div class="mail-ways">
        if answered && !to || here_already {} else if to {
            <button class="act" data-does="give" title="Give to this session, G" aria-label="Give to this session" on:click={press(move |n| if !line || !too_early(n, is) { beside::gives(n, is) })}>{|doc: &mut Document, at| says(doc, at, Icon::MessageSquare, "Give to this session")}if here || !line { <kbd>"G"</kbd> }</button>
        } else if let Some(thing) = asks {
            <button class="act" data-does="agent" title="Go to its session" aria-label="Open session" on:click={press::opens(move |n| if !line || !too_early(n, is) { super::visit(n, thing, None) })}>{|doc: &mut Document, at| says(doc, at, marks::of(nova, Some(thing)), "Open session")}</button>
        } else if let Some(of) = with {
            <button class="act" data-does="agent" title="Go to its session" aria-label="Open session" on:click={press::opens(move |n| if !line || !too_early(n, is) { n.act_then_type(|d| d.go_with(of)) })}>{|doc: &mut Document, at| says(doc, at, Icon::MessageSquare, "Open session")}</button>
        } else {
            <button class="act" data-does="agent" title="Send to agent, S" aria-label={SEND} on:click={press(move |n| if !line || !too_early(n, is) { sends(n, is, None) })}>{|doc: &mut Document, at| says(doc, at, gets(nova), SEND)}if here { <kbd>"S"</kbd> }</button>
        }
        if over {
            <button class="act" data-does="again" title="Open again" aria-label="Open again" on:click={press(move |n| if !line || !too_early(n, is) { does(n, is, DoTalk::New, "Open again") })}>{|doc: &mut Document, at| says(doc, at, Icon::Undo, "Open again")}</button>
        } else {
            <button class="act" data-does="settle" title="Clear, E" aria-label={CLEAR} on:click={press(move |n| if !line || n.again && !turned(n) || !too_early(n, is) { clears(n, is) })}>{|doc: &mut Document, at| says(doc, at, Icon::Check, CLEAR)}if here { <kbd>"E"</kbd> }</button>
        }
        <button id={more.clone()} class="icon" data-does="more" title="More" aria-label="More" aria-haspopup="menu" on:click={{ let under = more.clone(); press(move |n| others(n, is, answered || to, Under::Node(under.clone()))) }}><i:more-horizontal/></button>
    </div>)
}
