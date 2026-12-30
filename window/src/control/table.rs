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
use nova_desk::table::{self, COLUMNS, Column, Line, NEEDS, Part, State, TOGETHER, Table};
use nova_desk::through::{At as Asked, Go};
use nova_desk::{Button, Desk, Need, Press, View, words};
use nova_model::brain::{DoTalk, Feed, Kind, Stand, Which};
use nova_model::times::HOUR;
use nova_model::{MAIL, Ms, Pick, ThingId};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, ExitTransition, ItemSelection, NodeId, PointerButton, Tag, ui};

use super::{At, Mine, Only, Page, agents, came, change, connect, connected, inbox, row, sifts};
use crate::clock;
use crate::float::{self, Under};
use crate::gives;
use crate::grip::grip;
use crate::marks;
use crate::moving;
use crate::nova::Nova;
use crate::once::once;
use crate::pages::End;
use crate::press::{self, choice, item, press, soon};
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
/// How wide each comes, and how narrow and how wide one can make it.
const FROM: (u16, u16, u16) = (176, 90, 360);
const SOURCE: (u16, u16, u16) = (112, 70, 260);
const STATE: (u16, u16, u16) = (104, 80, 200);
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
    Part {
        name: String,
        many: usize,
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
            Self::Offer(it) => it.key.hash(&mut key),
            it => it.is().hash(&mut key),
        }
        key.finish()
    }

    fn high(&self) -> f32 {
        match self {
            Self::About | Self::Done | Self::Works => 120.0,
            _ => 36.0,
        }
    }
}

/// Each sender of whom so many letters are here that they are one line.
fn senders(d: &Desk, all: &[(usize, &One)]) -> HashMap<u64, Vec<usize>> {
    let look = &d.came().look;
    let mut same: HashMap<u64, Vec<usize>> = HashMap::new();
    if look.which == Which::Open && look.words.trim().is_empty() {
        for (n, it) in all {
            if let Some(key) = came::sender(d, it) {
                same.entry(key).or_default().push(*n);
            }
        }
        same.retain(|_, all| all.len() >= SAME);
    }
    same
}

fn of_talk<'a, T>(d: &'a Desk, is: T, it: &'a One) -> Line<'a, T> {
    let feed = d.came().feed(&it.feed).map_or("", |it| &*it.name);
    let line = match d.is_waiting(it).then(|| d.notice(About::Talk(it.id))).flatten() {
        Some(notice) => Line { source: feed.into(), ..d.line_of(is, &notice) },
        None => d.line_of_talk(is, it, feed),
    };
    given(d, About::Talk(it.id), line)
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
        at: it.made.unwrap_or_else(|| d.now()),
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
        let asks = page.through.each(d).into_iter().filter_map(|at| of_asks(d, page, Slot::Asks(at), at));
        lines.extend(asks.filter(|it| comes(d, page, it)));
    }
    if page.later {
        let away = came::put_off(d).into_iter().map(|it| Asked::Away(it.1));
        let away = away.filter_map(|at| of_asks(d, page, Slot::Asks(at), at));
        lines.extend(away.filter(|it| comes(d, page, it)));
    }
    let table = d.table();
    table::parts(lines, table.sorts, table.together, d.now(), wall(d))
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
    /// What they were made of, and until when that holds.
    of: u64,
    until: Ms,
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
    fn letters(&self, d: &Desk, key: u64) -> Vec<Id> {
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
    let all = came::talks(d, page);
    let mut lines = Lines {
        talks: all.iter().map(|it| it.1.id).collect(),
        senders: all.iter().filter_map(|it| came::sender(d, it.1)).collect(),
        until: came::again(d, &all),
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

/// All that says which lines there are and how they stand.
fn made_of(d: &Desk, page: &Page) -> u64 {
    let (mut of, look, table) = (DefaultHasher::new(), &d.came().look, d.table());
    (d.came_stands(), &look.words, &look.feed, look.worth, format!("{:?}", look.which)).hash(&mut of);
    (&table.sift, table.sorts, table.together, table::day_of(d.now(), wall(d))).hash(&mut of);
    (page.plain, format!("{:?}", page.only), &page.unfolded, came::open_card(d, page)).hash(&mut of);
    page.through.hides.len().hash(&mut of);
    if page.asks_here() {
        for at in page.through.each(d) {
            if let Some(it) = of_asks(d, page, at, at) {
                (at, it.who, it.title, it.source, it.state, it.needs).hash(&mut of);
                // One without a time is always from now.
                (it.at != d.now()).then_some(it.at).hash(&mut of);
            }
        }
        page.through.justs().for_each(|it| it.hash(&mut of));
        page.through.clears(d).is_empty().hash(&mut of);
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

fn slots(d: &Desk, page: &Page, all: Vec<(usize, &One)>) -> Vec<Slot> {
    let came = d.came();
    let mut parts = parts(d, page, all);
    let mut justs: Vec<_> = if page.asks_here() { page.through.justs().collect() } else { vec![] };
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
    let takes = |line: &Line<Slot>| !line.needs && !matches!(line.is, Slot::Asks(_));
    let some =
        page.asks_here() && !page.through.clears(d).is_empty() || parts.iter().any(|it| it.lines.iter().any(takes));
    let mut may = some && came.look.which == Which::Open && came.look.words.trim().is_empty() && !waits;
    for part in parts {
        let needs = part.name == NEEDS;
        let many = part.lines.iter().map(|it| if let Slot::Same { all, .. } = &it.is { all.len() } else { 1 }).sum();
        out.push(Slot::Part { name: part.name.into_owned(), many, clear: !needs && std::mem::take(&mut may) });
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
    if page.asks_here() && came.stream().is_some() && d.table().sift.is_empty() {
        // Who has something to do is only asked for the mail, which is the most of it.
        let offers = d.fills().filter(|it| !it.1 && (empty || it.0.way == Way::Mailbox)).map(|it| it.0);
        let offers: Vec<_> = offers.map(Slot::Offer).collect();
        if !offers.is_empty() {
            out.push(Slot::Part { name: CONNECT.into(), many: 0, clear: false });
            out.extend(offers);
        }
    }
    if came.stream().is_some_and(|it| it.more) {
        out.push(Slot::More);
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
    let open = chosen.map_or(came.stream().map_or(0, |it| it.open), |it| it.open);
    match came.look.which {
        _ if came.stream().is_none() => "Looking everywhere",
        _ if !came.look.words.trim().is_empty() => "Nothing like it.",
        _ if waits => "Nothing needs you.",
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
    /// The line that the keys are at.
    pub fn here(&self) -> Option<Is> {
        match self.at {
            Some(At::Talk(id)) => Some(Is::Talk(id)),
            Some(At::Same(key)) => Some(Is::Same(key)),
            Some(_) => None,
            None => self.through.at().filter(|at| self.asks(*at)).map(Is::Asks),
        }
    }

    /// The keys are at this line. `reads`: and it is read beside the table.
    pub fn stands(&mut self, is: Is, reads: bool) {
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
    fn passes(&mut self, d: &Desk, gone: Is) {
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
    change(nova, |page, d| {
        let (ids, says) = match is {
            Is::Talk(id) => (vec![id], says.to_owned()),
            Is::Same(key) => {
                let all = lines(d, page).letters(d, key);
                let says = format!("{} {}", words::many(all.len(), "letter", "letters"), says.to_lowercase());
                (all, says)
            }
            Is::Asks(_) => return,
        };
        page.passes(d, is);
        d.do_talks(ids, does, &says);
    });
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
                    d.do_talks(ids, DoTalk::Done, &format!("{says} cleared"));
                }
            }
            _ if ids.is_empty() => {}
            All::Later => d.do_talks(ids, DoTalk::Later(d.later().0), &format!("{says} put to later")),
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
    row::chosen(doc, at, talks + asks, acts, press(|n| change(n, |page, d| page.lets_go(d))))
}

/// By what the lines stand together.
pub fn together(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let now = nova.desk.table().together;
    let name = TOGETHER.iter().find(|it| it.0 == now).map_or("", |it| it.1);
    ui!(retain doc, at => <button id="grouped-by" class="act bare mail-by" title={format!("Group by {name}")} aria-label={format!("Group by {name}")} aria-haspopup="menu" on:click={press(move |n| {
        let one = |(it, name)| choice(format!("Group by {name}"), it == now, move |n: &mut Nova| n.act(|d| d.make_table(|t| t.together = it)));
        n.menu(Under::Node("grouped-by".into()), "Group by", TOGETHER.map(one).into());
    })}><i:{Icon::List}/><span class="fades">{format!("Group by {name}")}</span></button>)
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
    ui!(retain doc, at => <div class="table-head" role="group" aria-label="Sort by">
        <span class="table-tick">{|doc: &mut Document, at| sifts::tick(doc, at, nova, page)}</span>
        for (by, name) in COLUMNS, key = name {
            <div class={format!("table-of of-{}", name.to_lowercase())}>
                <button class="act bare table-sort" class:on={sorts.by == by} class:turned={sorts.by == by && sorts.turned} aria-pressed={(sorts.by == by).to_string()}
                    aria-label={format!("Sort by {name}")} on:click={press(move |n| n.act(|d| d.make_table(|t| t.sorts.press(by))))}><span>{name}</span>if sorts.by == by && sorts != table::Sorts::default() { <i:{Icon::ChevronDown12}/> }</button>
                <div>{|doc: &mut Document, at| match by {
                    Column::From => edge(doc, at, "How wide From is", (".table-of", 1.0), FROM, |t, wide| t.from = wide),
                    Column::Source => edge(doc, at, "How wide Source is", (".table-of", -1.0), SOURCE, |t, wide| t.source = wide),
                    Column::State => edge(doc, at, "How wide State is", (".table-of", -1.0), STATE, |t, wide| t.state = wide),
                    Column::About | Column::When => ui!(retain doc, at => <span></span>),
                }}</div>
            </div>
        }
        // Where there is no room for the heads.
        <button id={SORTED_BY} class="act bare table-sort table-narrow" class:turned={sorts.turned} title="Sort by" aria-label={format!("Sorted by {}", name_of(sorts.by))} aria-haspopup="menu" on:click={press(sorted)}><span>{name_of(sorts.by)}</span><i:{Icon::ChevronDown12}/></button>
    </div>)
}

fn name_of(by: Column) -> &'static str {
    COLUMNS.iter().find(|it| it.0 == by).map_or("", |it| it.1)
}

/// The same as the heads do: another one, or the same the other way round.
fn sorted(nova: &mut Nova) {
    let now = nova.desk.table().sorts.by;
    let one = |(by, name): (Column, &'static str)| {
        let does = press(move |n: &mut Nova| n.act(|d| d.make_table(|t| t.sorts.press(by))));
        MenuItem::new(name).checked(by == now).on_click(move |doc| does.now(doc))
    };
    let all = COLUMNS.into_iter().filter(|it| it.0 != Column::About).map(one).collect();
    nova.menu(Under::Node(SORTED_BY.into()), "Sort by", all);
}

/// The table, and beside it what is read.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (reads, table) = (page.reading(), nova.desk.table());
    let wide = |it: Option<u16>, (comes, ..): (u16, u16, u16)| f32::from(it.unwrap_or(comes));
    let later = nova.desk.came().look.which == Which::Later;
    let works = page.only == Some(Only::Works);
    ui!(retain doc, at => <div class="mail" class:mail-reads={reads} class:mail-later={later} class:marking={page.has_taken()}
        style:--from={wide(table.from, FROM)} style:--source={wide(table.source, SOURCE)} style:--state={wide(table.state, STATE)} style:--reads={wide(table.reads, READS)}>
        <div class="mail-table">
            <div>{|doc: &mut Document, at| came::head(doc, at, nova, page)}</div>
            if !works { <div>{|doc: &mut Document, at| head(doc, at, nova, page)}</div> }
            // Nothing moves away from under the pointer.
            <div class="mail-list scrolls soft-end" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.act(|d| d.hold_needs(true)))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.act(|d| d.hold_needs(false)))}>{|doc: &mut Document, at| list(doc, at, nova, page)}</div>
        </div>
        if reads { <div class="mail-side" exit={ExitTransition::class("bye")}>
            <div>{|doc: &mut Document, at| edge(doc, at, "How wide it is read", (".mail-side", -1.0), READS, |t, wide| t.reads = wide)}</div>
            <div class="mail-open scrolls" role="region" aria-label="Open">{|doc: &mut Document, at| came::opened(doc, at, nova, page)}</div>
        </div> }
    </div>)
}

fn list(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let list = ui!(retain doc, host => <div class="mail-lines"></div>);
    let lines = lines(&nova.desk, page);
    if page.drawn.borrow().as_ref().is_none_or(|(at, had)| *at != list || !Rc::ptr_eq(had, &lines)) {
        let slots = &lines.all;
        WALKED.set(WALKED.get() + slots.len() as u64);
        doc.sync_items(list, ItemSelection::Widget, once(slots.iter().map(|it| (it.key(), 0))), |i, _| slots[i].high());
        doc.set_item_overscan(list, 4);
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
            Some(it) => came::about(doc, host, nova, it),
            None => nothing(doc),
        },
        Slot::Sorted(by, batch) => {
            match came.stream().into_iter().flat_map(|it| &it.sorted).find(|it| (it.by, it.batch) == (*by, *batch)) {
                Some(it) => came::sorts(doc, host, nova, it),
                None => nothing(doc),
            }
        }
        Slot::Part { name, many, clear } => ui!(retain doc, host => <div class="table-part">
            <h3>{name}</h3>if *many > 0 { <span class="digits">{many.to_string()}</span> }
            if *clear { <button id="clear-all" class="act bare mail-clear" title="All that needs no answer" on:click={press(came::clears)}>"Clear all"</button> }
        </div>),
        Slot::Just(id) => inbox::answered(doc, host, &page.through, *id),
        Slot::Empty(says) => ui!(retain doc, host => <div class="table-none">
            <p>{says}</p>
            if !nova.desk.table().sift.is_empty() { <button class="act" data-does="reset-filters" on:click={press(sifts::clears)}>{sifts::RESET}</button> }
            if page.asks_here() { for (i, it) in nova.desk.goes_on_without().into_iter().enumerate(), key = i {
                <p class="table-goes">{|doc: &mut Document, at| { let it = it.clone(); clock::tells(doc, at, it.time.unwrap_or(0), move |ms| it.says(ms)) }}</p>
            } }
        </div>),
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
            // What failed is red here, too. That it asks says the head for all of them.
            Is::Asks(asked) if let Some(sign) = inbox::went(nova, asked) => marks::draw(doc, at, sign, Icon::Cell),
            _ => ui!(retain doc, at => <span class="logo"><i:{if draft { Icon::Pencil } else { Icon::Cell }}/></span>),
        },
    }
}

/// What stands on a line comes where one was about to press the line itself, so in the first blink a press is for that.
fn too_early(nova: &mut Nova, is: Is) -> bool {
    let early = nova.clock - nova.see::<Over>().0 < BLINK;
    if early {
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
        Act::Press(does @ Press::Write(_)) => {
            shows_beside(nova, is);
            inbox::presses(
                nova,
                &Button { words: it.words.clone(), note: String::new(), main: it.main, does: does.clone() },
            );
        }
        _ => inbox::replies(nova, of, View::Control, it),
    }
}

fn reply_key(it: &Reply, n: usize) -> String {
    match &it.does {
        Act::Press(does) => inbox::key_of(does, n),
        Act::Talk(_, DoTalk::Done) => "settle".into(),
        Act::Talk(..) | Act::Goes => "later".into(),
        Act::Open => "open".into(),
    }
}

fn id_of(is: Is) -> String {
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
    let heard = match has.same {
        Some((many, _)) => format!("{}, {many} letters, the newest: {}", it.who, it.title),
        None if let Some(why) = &refused => format!("needs you, {}, {}, {why}", it.who, it.title),
        None if it.needs => format!("needs you, {}, {}, {}", it.who, it.title, it.state.says()),
        None => format!("{}, {}, {}", it.who, it.title, it.state.says()),
    };
    let (source, whole) = mailbox(nova, &it.source);
    // What it had last is still here. Whoever waits for something new sees where it would come from.
    let away = has.talk.and_then(|it| nova.desk.is_of(it.id));
    let given = has.of.and_then(|of| Some((of, nova.desk.notice(of)?.answers)));
    let (of, given) = given.map_or((None, vec![]), |(of, all)| (Some(of), all));
    // One answer can stand in the line, when it is the likely one. All others are read first.
    let one = |it: &Reply| !matches!(it.does, Act::Goes | Act::Open | Act::Talk(..)) && it.words != words::LATER;
    let given: Vec<_> = given.into_iter().filter(one).take(1).collect();
    let mut button = NodeId::default();
    let node = ui!(retain doc, host => <div class="mail-row" class:here={on} class:mail-taken={taken} class:joins-up={has.joins[0]} class:joins-down={has.joins[1]} class:mail-deep={has.deep} 
        on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.quiet::<Over>().0 = n.clock)}>
        <button ref={&mut button} id={id.clone()} class="row mail-one" class:on={on} class:unseen={it.unseen} class:mail-waits={it.needs} class:mail-same={has.same.is_some()} aria-current={on.to_string()} aria-expanded={has.same.map(|it| it.1.to_string())}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |n| pulled(n, is)); }
                float::asks(doc, ev, move |n, at| others(n, is, at));
            }}
            on:click={press(move |n| if let Is::Same(key) = is { unfolds(n, key) } else { shows_beside(n, is) }).or_there(move |n| goes(n, is))}>
            <span class="mail-sign">{|doc: &mut Document, at| sign(doc, at, nova, is, has.talk)}</span>
            <span class="mail-by-whom"><span class="mail-who fades">{&*it.who}</span>if let Some(name) = &away { <span class="mail-on" title={format!("{name} is away")}>{name}</span> }if let Some((many, _)) = has.same { <span class="mail-many digits">{many.to_string()}<i:{Icon::ChevronDown12}/></span> }</span>
            <span class="mail-words fades"><span class="mail-title">{&*it.title}</span>if !about.is_empty() { <span class="mail-about">{about}</span> }</span>
            <span class="mail-source fades" title={whole}>{source}</span>
            <span class="mail-state" class:mail-new={it.state == State::New} class:mail-works={it.state == State::Works}>{it.state.says()}</span>
            <span class="mail-since digits">{|doc: &mut Document, at| when().draw(doc, at)}</span>
        </button>
        <button class="icon mail-box" role="checkbox" aria-checked={taken.to_string()} title="Choose, X" aria-label={format!("Choose {}, {}", it.who, it.title)} on:click={press(move |n| change(n, |page, d| page.takes(d, is, None)))}><i:{Icon::Check12}/></button>
        if put_away.is_none() { <div class="mail-acts">
            for (n, one, of) in given.iter().enumerate().filter_map(|(n, one)| Some((n, one, of?))), key = reply_key(one, n) {
                <button class="act" class:main={one.main} data-does={reply_key(one, n)} aria-label={format!("{}: {}", one.words, it.title)} on:click={{
                    let one = one.clone();
                    press(move |n| answers(n, is, of, &one))
                }}>{&one.words}</button>
            }
            <div>{|doc: &mut Document, at| ways(doc, at, nova, is, "line")}</div>
        </div> } else if let Some(need) = put_away {
            <div class="mail-acts"><button class="act" data-does="back" on:click={press(move |n| inbox::pressed(n, &Press::Back(need)))}>"Bring it back"</button></div>
        }
    </div>);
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

/// A session of its own begins with it, and one stays here. The line says with whom it is until it is cleared.
pub fn sends(nova: &mut Nova, is: Is, pick: Option<Pick>) {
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
fn pulled(nova: &Nova, is: Is) -> Vec<About> {
    let page = nova.see::<Mine>().0.borrow();
    if !page.is_taken(is) {
        return abouts(&nova.desk, &page, is);
    }
    let lines = lines(&nova.desk, &page);
    let taken = lines.keys.iter().copied().filter(|it| page.is_taken(*it));
    taken.flat_map(|it| abouts(&nova.desk, &page, it)).collect()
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

/// Everything else that one can do with it.
fn others(nova: &mut Nova, is: Is, under: Under) {
    let d = &nova.desk;
    let own = item(Icon::Pencil, "Send with your own words", move |n: &mut Nova| hands(n, is));
    let there = about(d, &nova.see::<Mine>().0.borrow(), is).and_then(|of| d.place_outside(of));
    let there = there.map(|it| {
        let there = item(Icon::ExternalLink, format!("Open in {}", it.site), move |n: &mut Nova| _ = goes(n, is));
        there.keys(THERE)
    });
    let box_under = under.clone();
    let adds = item(Icon::MessageSquare, "Add to chat\u{2026}", move |n: &mut Nova| {
        let of = pulled(n, is);
        gives::chooses(n, of, box_under.clone());
    });
    let mut all: Vec<_> = there.into_iter().chain([own.keys("Shift+S"), adds]).collect();
    all.extend(d.may_get().into_iter().map(|(name, pick)| {
        item(Icon::Cell, format!("Send to {name}"), move |n: &mut Nova| sends(n, is, Some(pick.clone())))
    }));
    match is {
        Is::Asks(at) => all.push(item(Icon::Clock, words::LATER, move |n: &mut Nova| {
            // The keys and what is read stay where they are.
            if let Asked::Need(need) = at {
                inbox::pressed(n, &Press::Later(need))
            }
        })),
        Is::Talk(id) => {
            all.extend(came::later(d, is));
            all.extend(came::judges(d, id));
        }
        Is::Same(_) => all.extend(came::later(d, is)),
    }
    nova.menu(under, "More", all);
}

/// Into the box of a new tab, where one says something to it first.
pub fn hands(nova: &mut Nova, is: Is) {
    change(nova, |page, d| {
        let all = abouts(d, page, is);
        d.say_with(&all);
    });
    nova.focus_box();
}

/// To an agent, or off the page, with one press each. The rest is behind the dots. `place`: a line, or what is open.
pub fn ways(doc: &mut Document, at: NodeId, nova: &Nova, is: Is, place: &str) -> NodeId {
    let of = match is {
        Is::Talk(id) => Some(About::Talk(id)),
        Is::Asks(Asked::Need(need)) => Some(About::Need(need)),
        _ => None,
    };
    let (with, more) = (of.filter(|of| nova.desk.is_with(*of).is_some()), format!("{place}-more-{}", id_of(is)));
    let over =
        if let Is::Talk(id) = is { nova.desk.came().of(id).is_some_and(|it| it.stand == Stand::Done) } else { false };
    let line = place == "line";
    // Beside what is read a line has no room for the words, and they lay over what one presses to open it.
    let says = |doc: &mut Document, at: NodeId, icon: Icon, words: &'static str| ui!(retain doc, at => <span class="mail-way"><i:{icon}/><span>{words}</span></span>);
    ui!(retain doc, at => <div class="mail-ways">
        if let Some(of) = with {
            <button class="act" data-does="agent" title="Go to its session" aria-label="Open session" on:click={press::opens(move |n| if !line || !too_early(n, is) { n.act_then_type(|d| d.go_with(of)) })}>{|doc: &mut Document, at| says(doc, at, Icon::MessageSquare, "Open session")}</button>
        } else {
            <button class="act" data-does="agent" title="Send to agent, S" aria-label={SEND} on:click={press(move |n| if !line || !too_early(n, is) { sends(n, is, None) })}>{|doc: &mut Document, at| says(doc, at, Icon::Cell, SEND)}</button>
        }
        if over {
            <button class="act" data-does="again" title="Open again" aria-label="Open again" on:click={press(move |n| if !line || !too_early(n, is) { does(n, is, DoTalk::New, "Open again") })}>{|doc: &mut Document, at| says(doc, at, Icon::Undo, "Open again")}</button>
        } else {
            <button class="act" data-does="settle" title="Clear, E" aria-label={CLEAR} on:click={press(move |n| if !line || !too_early(n, is) { clears(n, is) })}>{|doc: &mut Document, at| says(doc, at, Icon::Check, CLEAR)}</button>
        }
        <button id={more.clone()} class="icon" data-does="more" title="More" aria-label="More" aria-haspopup="menu" on:click={{ let under = more.clone(); press(move |n| others(n, is, Under::Node(under.clone()))) }}><i:more-horizontal/></button>
    </div>)
}
