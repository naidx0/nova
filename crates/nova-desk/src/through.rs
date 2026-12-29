//! Getting through the Inbox: what the keys are for, what was just answered and can be taken back, and what the person
//! is writing. The window shows it and hands every press and key back.
//!
//! **A press never hits what was not seen.** The keys are for one row, by its name and not by its place. When that one is
//! answered elsewhere they are for none, until the person chooses again. What came under them this moment, or says
//! something else than a moment ago, waits a blink before it takes an answer.

use crate::card::POST;
use crate::{
    Button, Card, Desk, Letter, Need, Press, Project, Strip, View,
    card::{letter, says_chosen},
    inbox::service,
    ways, words,
};
use nova_model::{
    Answer, AskId, AskState, Decided, Decision, DecisionId, Does, Kind, LOOKS, MAIL, Ms, START, Server, ServerId,
    ThingId, WorkspaceId,
    servers::{DoServer, May},
};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// How long a row says what was chosen, when that can be taken back and when not.
const UNDO: Ms = 5_000;
const SAYS: Ms = 900;
/// So long nobody can have read what just came under the keys.
const BLINK: Ms = 250;
/// More lines than one sees at once stand by kind.
const MANY: usize = 8;

/// Something the keys can be for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum At {
    Need(Need),
    /// Several letters that one answer fits, by the first of their names.
    Many(DecisionId),
    /// It was put away until later.
    Away(Need),
    /// The head of all of one kind. A press folds them.
    Kind(&'static str),
}

/// A line of the Inbox.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Row {
    At(At),
    /// It was just answered here, and stands where it stood. The number is its name.
    Just(u64),
}

/// What the window still has to do for a press.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Then {
    Nothing,
    /// Another view came to the front, and the box in it wants the keyboard.
    Goes,
    /// A page of the person's, in the browser they are signed in with.
    Browse(String),
    SignIn(ServerId),
    /// The talk of this is in front, and there the person chooses another model or another folder for it.
    Model(ThingId),
    Folder(ThingId),
    Say(&'static str),
}

/// Keys that mean something here. The numbers begin with 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Go {
    Up,
    Down,
    Enter,
    Nth(usize),
    Later,
    TakeBack,
    /// Marks this one, or all up to here.
    Mark(bool),
    /// Lets go of what is marked.
    Unmark,
}

#[derive(Clone, PartialEq, Debug)]
enum Of {
    Decision(DecisionId, u32),
    /// The same choice, in this project.
    In(DecisionId, u32, WorkspaceId),
    Ask(ThingId, AskId, Answer),
    Later(Need),
    All(Vec<Of>),
}

/// A row that was just answered here, and says what was chosen.
#[derive(Clone, PartialEq, Debug)]
pub struct Just {
    pub id: u64,
    pub title: String,
    pub chose: String,
    /// Whether it can be taken back.
    pub undo: bool,
    of: Of,
    /// How many rows stood above it.
    above: usize,
    until: Ms,
}

/// Own words, in place of the answers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Writes {
    /// To where a decision came from.
    Reply(DecisionId),
    /// To an agent that asks.
    Own(ThingId, AskId),
    /// They are written, or this was chosen. Nova has only read there so far, so it asks before it does more.
    Asks(DecisionId, Option<u32>),
    /// An agent is to look, and nobody knows in which project.
    Which(DecisionId),
}

#[derive(Default)]
pub struct Through {
    at: Option<At>,
    /// The row that is large.
    open: Option<At>,
    /// The one that opened by itself because the keys came to it.
    shown: Option<At>,
    /// What the keys were for has gone without the person: they are for none until an arrow says so.
    lost: bool,
    /// Taken back, and not here again yet. So long the keys are for nothing, then for this, however late it comes.
    /// A question stands again under another name, and its session says that it asks a moment before that one is here.
    back: Option<(Need, Option<AskId>)>,
    just: Vec<Just>,
    count: u64,
    /// What it said under the keys, and since when.
    says: (String, Ms),
    /// Those that the person wants to see one by one.
    apart: Vec<Need>,
    /// They were many: they stand by kind until the person leaves, so that no line moves while they get fewer.
    kinds: bool,
    /// On the phone a stopped session stands with the questions of agents.
    group_agents: bool,
    /// A letter has its answer ready. Such do not hold up anybody, so they have a head of their own also when they are few.
    mail: bool,
    /// Only what needs the person shows, and not what only came in.
    pub needs_only: bool,
    /// Letters that the list shows as talks: here they would stand twice.
    pub hides: Rc<HashSet<DecisionId>>,
    folded: Vec<&'static str>,
    /// What one answer is meant for, and which was marked last.
    marks: Vec<Need>,
    last: Option<At>,
    /// Letters as the person changed them, and the long one that shows in full.
    letters: HashMap<DecisionId, String>,
    pub whole: Option<DecisionId>,
    writes: Option<Writes>,
    /// What stood on the button that it asks about.
    about: String,
    ticks: HashMap<AskId, Vec<u32>>,
}

/// The name of a row. One of several goes by the first of them, whoever comes to them.
fn at_of(row: &[Need]) -> Option<At> {
    match (row, row.iter().min()) {
        ([one], _) => Some(At::Need(*one)),
        (_, Some(Need::Decision(id))) => Some(At::Many(*id)),
        _ => None,
    }
}

fn label(d: &Desk, id: DecisionId, choice: u32) -> Option<&str> {
    Some(&d.decision(id)?.choices.get(choice as usize)?.label)
}

fn waits(at: At) -> bool {
    matches!(at, At::Need(_) | At::Many(_))
}

impl Through {
    pub fn for_phone() -> Self {
        Self { group_agents: true, ..Self::default() }
    }

    fn groups_agent(&self, d: &Desk, need: Need) -> bool {
        self.group_agents
            && match need {
                Need::Asks(_) | Need::Errand(_) => true,
                // A service that is signed out also says "trouble", but has no session.
                Need::Decision(id) => d.decision(id).is_some_and(|it| it.source == "trouble" && it.about.is_some()),
                Need::Typed(_) => false,
            }
    }

    fn kind(&self, d: &Desk, need: Need) -> &'static str {
        if self.groups_agent(d, need) { "Needs you" } else { d.kind_of(need) }
    }

    /// The one session named on the question card. Several stopped sessions have no single name.
    pub fn question_thread(&self, d: &Desk, need: Need) -> Option<ThingId> {
        match need {
            Need::Asks(id) => Some(id),
            _ if self.groups_agent(d, need) => d.session_of(need).map(|it| it.id),
            _ => None,
        }
    }

    pub fn at(&self) -> Option<At> {
        self.at
    }

    pub fn open(&self) -> Option<At> {
        self.open
    }

    pub fn writes(&self) -> Option<Writes> {
        self.writes
    }

    pub fn is_folded(&self, kind: &str) -> bool {
        self.folded.contains(&kind)
    }

    pub fn marks(&self) -> &[Need] {
        &self.marks
    }

    pub fn is_marked(&self, at: At) -> bool {
        match at {
            At::Need(need) => self.marks.contains(&need),
            At::Many(id) => self.marks.contains(&Need::Decision(id)),
            _ => false,
        }
    }

    pub fn ticks(&self, ask: AskId) -> &[u32] {
        self.ticks.get(&ask).map_or(&[], |all| all)
    }

    pub fn just(&self, id: u64) -> Option<&Just> {
        self.just.iter().find(|it| it.id == id)
    }

    /// Everything that waits, from top to bottom, also what is folded. The kind that holds up most is first.
    fn waiting(&self, d: &Desk) -> Vec<Vec<Need>> {
        let mut all = d.inbox(&self.apart);
        if !self.hides.is_empty() {
            // One that the person has written an answer to stays.
            let hidden = |id: &DecisionId| self.hides.contains(id) && !self.letters.contains_key(id);
            all.iter_mut().for_each(|row| row.retain(|it| !matches!(it, Need::Decision(id) if hidden(id))));
            all.retain(|row| !row.is_empty());
        }
        if self.needs_only {
            all.retain(|row| !d.is_news(row[0]));
        }
        if self.kinds {
            let kinds: Vec<_> = all.iter().map(|row| self.kind(d, row[0])).collect();
            all.sort_by_key(|row| {
                let kind = self.kind(d, row[0]);
                kinds.iter().position(|it| *it == kind)
            });
        } else if self.mail {
            all.sort_by_key(|row| self.headed(self.kind(d, row[0])));
        }
        all
    }

    fn headed(&self, kind: &str) -> bool {
        self.kinds || self.mail && kind == POST
    }

    /// The same as it stands there, with the heads of the kinds.
    fn lines(&self, d: &Desk) -> Vec<At> {
        let (mut all, mut head) = (vec![], None);
        for row in self.waiting(d) {
            let kind = self.kind(d, row[0]);
            if self.headed(kind) && head != Some(kind) {
                all.push(At::Kind(kind));
                head = Some(kind);
            }
            all.extend(at_of(&row).filter(|_| !self.headed(kind) || !self.is_folded(kind)));
        }
        all
    }

    /// What stands in this line, or under this head.
    pub fn needs(&self, d: &Desk, at: At) -> Vec<Need> {
        let is = |row: &Vec<Need>| at_of(row) == Some(at) || At::Kind(self.kind(d, row[0])) == at;
        self.waiting(d).into_iter().filter(is).flatten().collect()
    }

    /// The same without heads, for a list that has its own order.
    pub fn each(&self, d: &Desk) -> Vec<At> {
        self.waiting(d).iter().filter_map(|row| at_of(row)).collect()
    }

    /// What was just answered, and how many lines stood above it.
    pub fn justs(&self) -> impl Iterator<Item = (usize, u64)> {
        self.just.iter().map(|it| (it.above, it.id))
    }

    /// The keys are for this one from now on.
    pub fn stands_at(&mut self, at: At) {
        (self.at, self.lost, self.back) = (Some(at), false, None);
    }

    /// What waits, from top to bottom, and among it what was just answered.
    pub fn rows(&self, d: &Desk) -> Vec<Row> {
        let mut all: Vec<Row> = self.lines(d).into_iter().map(Row::At).collect();
        let mut just: Vec<_> = self.just.iter().map(|it| (it.above, it.id)).collect();
        just.sort_unstable();
        for (above, id) in just {
            all.insert(above.min(all.len()), Row::Just(id));
        }
        all
    }

    /// How many of the rows need the person. What only came in stands under them.
    pub fn first_news(&self, d: &Desk, rows: &[Row]) -> usize {
        let news = |row: &Row| match row {
            Row::At(at @ (At::Need(_) | At::Many(_) | At::Kind(_))) => {
                self.needs(d, *at).first().is_some_and(|it| d.is_news(*it))
            }
            Row::At(At::Away(_)) | Row::Just(_) => false,
        };
        let at = rows.iter().position(news).unwrap_or(rows.len());
        // What was answered just now needs nobody.
        if at < rows.len() && !rows[..at].iter().any(|row| matches!(row, Row::At(_))) { 0 } else { at }
    }

    /// What was put away, but for what still says so where it stood.
    pub fn away(&self, d: &Desk) -> Vec<(Ms, Need)> {
        let just = |need: &Need| self.just.iter().any(|it| it.of == Of::Later(*need));
        d.put_away().iter().copied().filter(|(_, need)| !just(need)).collect()
    }

    /// Everything the keys can go to.
    fn places(&self, d: &Desk) -> Vec<At> {
        let mut all = self.lines(d);
        all.extend(self.away(d).into_iter().map(|(_, need)| At::Away(need)));
        all
    }

    /// Those that stand in this row now.
    fn members(&self, d: &Desk, many: DecisionId) -> Vec<DecisionId> {
        let all = self.needs(d, At::Many(many)).into_iter();
        all.filter_map(|it| if let Need::Decision(id) = it { Some(id) } else { None }).collect()
    }

    pub fn card(&self, d: &Desk, at: At) -> Option<Card> {
        match at {
            At::Need(need) => {
                let own = if let Need::Decision(id) = need { self.letters.get(&id) } else { None };
                let mut card = d.card(need, own.map(|it| &**it))?;
                match self.writes.filter(|_| self.at == Some(at)) {
                    Some(Writes::Asks(id, choice)) => card.asks_first(d.decision(id)?, choice),
                    Some(Writes::Which(id)) => card.asks_where(id, homes(d, id)),
                    _ => {}
                }
                // Under the head of its kind the project tells one from the other, and not the kind once more. A session
                // is not a kind, and is still called by its name.
                // The head has said that it is mail, and who wrote it stays.
                if card.place == POST && self.headed(POST) {
                    card.place.clear();
                    card.from = card.from.replacen(", Mail", "", 1);
                }
                if self.kinds && !card.place.is_empty() {
                    let who = std::mem::replace(&mut card.who, std::mem::take(&mut card.place));
                    if d.session_of(need).is_some() {
                        card.about =
                            [who, card.about].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
                    }
                }
                Some(card)
            }
            At::Many(id) => d.card_of(&self.members(d, id)),
            At::Away(need) => {
                let until = d.put_away().iter().find(|it| it.1 == need)?.0;
                Some(d.card_away(need, until))
            }
            At::Kind(_) => None,
        }
    }

    /// The answer to a letter as it would go now.
    pub fn words(&self, d: &Desk, id: DecisionId) -> String {
        let own = self.letters.get(&id).cloned();
        own.unwrap_or_else(|| d.decision(id).map(|it| it.draft.clone()).unwrap_or_default())
    }

    /// The person changed it.
    pub fn typed(&mut self, d: &Desk, id: DecisionId, words: &str) {
        let same = d.decision(id).is_some_and(|it| it.draft == words);
        if same || words.trim().is_empty() {
            self.letters.remove(&id);
        } else {
            self.letters.insert(id, words.into());
        }
    }

    /// What the keys would answer now. When this changes nobody has read it yet.
    fn says(&self, d: &Desk) -> String {
        let Some(card) = self.at.and_then(|at| self.card(d, at)) else { return format!("{:?}", self.at) };
        let all: Vec<_> = card.answers.iter().map(|it| (&it.words, &it.does)).collect();
        let shows = if self.writes.is_none() { format!("{:?}", card.shows) } else { String::new() };
        format!("{:?} {} {all:?} {shows}", self.at, card.busy)
    }

    /// Before each view. Gives when something here is over though nothing happens.
    pub fn turn(&mut self, d: &Desk) -> Option<Ms> {
        let now = d.now();
        for i in (0..self.just.len()).rev() {
            if self.just[i].until <= now || !self.just[i].of.counts(d) {
                let gone = self.just.remove(i);
                self.just.iter_mut().filter(|it| it.above > gone.above).for_each(|it| it.above -= 1);
            }
        }
        let waiting = self.waiting(d);
        self.kinds |= waiting.len() > MANY;
        let ready = |need: &Need| matches!(need, Need::Decision(id) if d.decision(*id).is_some_and(|it| it.source == MAIL && !it.draft.is_empty()));
        self.mail |= waiting.iter().flatten().any(ready);
        self.marks.retain(|it| waiting.iter().any(|row| row.contains(it)));
        let all = self.places(d);
        // One that others joined, or left, stands in a row with another name. The keys go with it.
        if let Some(at @ (At::Need(Need::Decision(id)) | At::Many(id))) = self.at
            && !all.contains(&at)
        {
            let row = waiting.iter().find(|row| row.contains(&Need::Decision(id)));
            self.at = row.and_then(|row| at_of(row)).or(Some(at));
        }
        let again = |need: Need, before: AskId| matches!(need, Need::Asks(thing) if d.questions(thing).first().is_some_and(|q| q.id != before));
        let stands = |it: &mut (Need, Option<AskId>)| {
            all.contains(&At::Need(it.0)) && it.1.is_none_or(|before| again(it.0, before))
        };
        if let Some((need, _)) = self.back.take_if(stands) {
            self.at = Some(At::Need(need));
        }
        if let Some(at) = self.at.filter(|at| !all.contains(at)) {
            (self.at, self.lost) = (None, waits(at));
        }
        self.open = self.open.filter(|at| all.contains(at));
        let first = all.iter().copied().find(|at| waits(*at));
        if first.is_none() {
            self.lost = self.back.is_some();
        } else if self.at.is_none() && !self.lost {
            self.at = first;
        }
        // Of those that wait the one that the keys are for is open, and only that one.
        if self.at != self.shown {
            (self.writes, self.shown) = (None, self.at);
            self.open = self.at.filter(|at| waits(*at));
        }
        if let Some(Writes::Asks(id, Some(n))) = self.writes
            && label(d, id, n) != Some(&*self.about)
        {
            self.writes = None;
        }
        let says = self.says(d);
        if says != self.says.0 {
            self.says = (says, now);
        }
        self.letters.retain(|id, _| d.decision(*id).is_some_and(|it| it.state == Decided::Open));
        self.just.iter().map(|it| it.until).min()
    }

    /// The page is no longer in front. What was typed stays.
    pub fn leave(&mut self) {
        let Self { just, count, letters, ticks, group_agents, .. } = std::mem::take(self);
        *self = Self { just, count, letters, ticks, group_agents, ..Self::default() };
    }

    /// A row was pressed: it gets large, or small again.
    pub fn toggle(&mut self, at: At) {
        (self.at, self.lost, self.back, self.writes, self.shown) = (Some(at), false, None, None, Some(at));
        match at {
            At::Kind(kind) if self.is_folded(kind) => self.folded.retain(|it| *it != kind),
            At::Kind(kind) => self.folded.push(kind),
            _ => self.open = if self.open == Some(at) { None } else { Some(at) },
        }
    }

    /// Marks it, or lets go of it. A head stands for all that is under it. `up_to`: all lines from the last one to here.
    pub fn mark(&mut self, d: &Desk, at: At, up_to: bool) {
        let all: Vec<At> = self.places(d);
        let place = |at: At| all.iter().position(|it| *it == at);
        let from = self.last.filter(|_| up_to).and_then(place);
        let many = match (from, place(at)) {
            (Some(a), Some(b)) => &all[a.min(b)..=a.max(b)],
            _ => &[at],
        };
        let of = |at: &At| if many.len() > 1 && !waits(*at) { vec![] } else { self.needs(d, *at) };
        let needs: Vec<Need> = many.iter().flat_map(of).collect();
        self.last = Some(at);
        if from.is_none() && needs.iter().all(|it| self.marks.contains(it)) {
            self.marks.retain(|it| !needs.contains(it));
        } else {
            self.marks.extend(needs.into_iter().filter(|it| !self.marks.contains(it)).collect::<Vec<_>>());
        }
    }

    /// The answers on its card that can be taken back, by their words, and under none that it waits until later.
    fn offers(&self, d: &Desk, need: Need) -> Vec<(Option<String>, Of)> {
        let back = |it: Button| match it.does {
            Press::Decide(id, n) if d.way(id, n) == Some(&Does::Back) => Some((Some(it.words), Of::Decision(id, n))),
            Press::Answer(thing, ask, answer @ Answer::Picked(_)) if d.questions(thing)[0].window.is_none() => {
                Some((Some(it.words), Of::Ask(thing, ask, answer)))
            }
            Press::Later(need) => Some((None, Of::Later(need))),
            _ => None,
        };
        let card = self.card(d, At::Need(need)).unwrap_or_default();
        card.answers.into_iter().chain(card.quiets).filter_map(back).collect()
    }

    /// What can be said to all that are marked at once: what most of them offer, and later. Nothing that is the answer of
    /// one among several.
    pub fn together(&self, d: &Desk) -> Vec<Button> {
        let mut all: Vec<(Option<String>, usize)> = vec![];
        for (label, _) in self.marks.iter().flat_map(|need| self.offers(d, *need)) {
            match all.iter_mut().find(|it| it.0 == label) {
                Some((_, n)) => *n += 1,
                None => all.push((label, 1)),
            }
        }
        let many = self.marks.len();
        let later = all.iter().position(|it| it.0.is_none()).map(|at| all.remove(at));
        all.retain(|(_, n)| *n > 1 || many == 1);
        all.sort_by_key(|(_, n)| Reverse(*n));
        all.truncate(2);
        let one = |(label, n): (Option<String>, usize)| Button {
            words: label.clone().unwrap_or_else(|| d.later().1.into()),
            note: if n < many { format!("{n} of {many}") } else { String::new() },
            main: false,
            does: Press::Marked(label),
        };
        all.into_iter().chain(later).map(one).collect()
    }

    /// The same answer for all that are marked and offer it. The others stay marked.
    fn answer_marked(&mut self, d: &mut Desk, label: Option<String>) {
        let does = |need: &Need| self.offers(d, *need).into_iter().find(|it| it.0 == label).map(|it| (*need, it.1));
        let all: Vec<(Need, Of)> = self.marks.iter().filter_map(does).collect();
        if all.is_empty() {
            return;
        }
        let lines = self.lines(d);
        let is = |at: &&At| matches!(at, At::Need(need) if all.iter().any(|it| it.0 == *need));
        let Some(first) = lines.iter().find(is).copied().or(lines.first().copied()) else { return };
        let mine = self.at.as_ref().is_some_and(|at| is(&at));
        let title = if let [(need, _)] = &all[..] { d.title_of(*need) } else { format!("{} chosen", all.len()) };
        let one = all.first().and_then(|it| if let Need::Decision(id) = it.0 { d.decision(id) } else { None });
        let chose = label.map_or_else(|| d.later().1.into(), |it| one.map_or(it.clone(), |one| says_chosen(one, &it)));
        self.marks.retain(|need| !all.iter().any(|it| it.0 == *need));
        let of = Of::All(all.into_iter().map(|it| it.1).collect());
        self.answered(d, first, title, chose, true, of);
        if mine {
            // The first of those that are left.
            self.at = None;
        }
    }

    /// Escape: what is being written goes, and nothing has changed. True when there was something.
    pub fn shut(&mut self) -> bool {
        self.writes.take().is_some()
    }

    /// One more answer of several, or one less.
    fn tick(&mut self, ask: AskId, n: u32) {
        let ticks = self.ticks.entry(ask).or_default();
        if ticks.contains(&n) { ticks.retain(|t| *t != n) } else { ticks.push(n) }
    }

    pub fn key(&mut self, d: &mut Desk, key: Go) -> Then {
        // Nobody answers what came under the keys less than a blink ago.
        if matches!(key, Go::Nth(_) | Go::Later | Go::Enter) && d.now() - self.says.1 < BLINK {
            return Then::Nothing;
        }
        match key {
            Go::Up => self.step(d, -1),
            Go::Down => self.step(d, 1),
            Go::Enter => return self.enter(d),
            Go::Nth(n) => {
                let does = self.at.and_then(|at| self.card(d, at)).and_then(|it| it.press(n).cloned());
                return does.map_or(Then::Nothing, |does| self.press(d, &does));
            }
            // A letter is done, everything else waits until later.
            Go::Later => match self.at {
                Some(At::Many(id)) => self.choose_all(d, id),
                Some(At::Need(need)) => return self.put_off(d, need),
                _ => {}
            },
            Go::TakeBack => {
                let last = self.just.iter().rfind(|it| it.undo).map(|it| it.id);
                last.into_iter().for_each(|id| self.undo(d, id));
            }
            Go::Mark(up_to) => self.at.into_iter().for_each(|at| self.mark(d, at, up_to)),
            Go::Unmark => self.marks.clear(),
        }
        Then::Nothing
    }

    fn step(&mut self, d: &Desk, by: isize) {
        let all = self.places(d);
        let now = self.at.and_then(|at| all.iter().position(|a| *a == at));
        let to = now.map_or(0, |now| now.saturating_add_signed(by).min(all.len().saturating_sub(1)));
        if let Some(at) = all.get(to) {
            (self.at, self.lost, self.back) = (Some(*at), false, None);
        }
    }

    /// The first time it gets large, then what it is about.
    fn enter(&mut self, d: &mut Desk) -> Then {
        let Some(at) = self.at else { return Then::Nothing };
        if let At::Need(Need::Asks(thing)) = at {
            // What is ticked is the answer.
            let ask = d.questions(thing).first().map(|q| q.id);
            if let Some(ask) = ask.filter(|ask| !self.ticks(*ask).is_empty()) {
                return self.answer_ticked(d, thing, ask);
            }
        }
        if self.open != Some(at) {
            self.toggle(at);
            return Then::Nothing;
        }
        match (at, self.card(d, at).and_then(|it| it.opens)) {
            (At::Many(id), _) => self.one_by_one(d, id),
            (At::Need(Need::Errand(id)), _) => return self.press(d, &Press::Nova(id)),
            (_, Some(it)) => return self.press(d, &it.does),
            _ => self.toggle(at),
        }
        Then::Nothing
    }

    /// What is ticked of several is the answer.
    pub fn answer_ticked(&mut self, d: &mut Desk, thing: ThingId, ask: AskId) -> Then {
        let mut all = self.ticks(ask).to_vec();
        all.sort_unstable();
        if all.is_empty() { Then::Nothing } else { self.answer(d, thing, ask, Answer::Picked(all)) }
    }

    /// A button as it was drawn. When its card has another in that place by now, nobody pressed that one.
    pub fn press_on(&mut self, d: &mut Desk, it: &Button) -> Then {
        if let Press::Decide(id, _) = it.does {
            let card = self.card(d, At::Need(Need::Decision(id))).unwrap_or_default();
            if !card.answers.iter().chain(&card.quiets).any(|now| (&now.words, &now.does) == (&it.words, &it.does)) {
                return Then::Nothing;
            }
        }
        self.press(d, &it.does)
    }

    /// What a button of a card does, or its key.
    pub fn press(&mut self, d: &mut Desk, does: &Press) -> Then {
        match does.clone() {
            Press::Answer(thing, ask, it) => return self.answer(d, thing, ask, it),
            Press::Tick(ask, n) => self.tick(ask, n),
            Press::Decide(id, n) => return self.choose(d, id, n),
            Press::All(id) => self.choose_all(d, id),
            Press::Apart(id) => self.one_by_one(d, id),
            Press::Send(id) => return self.send(d, id),
            Press::Allow(id, choice) => {
                if let Some((id, _)) = d.decision(id).and_then(|it| it.there.clone()) {
                    d.do_server(DoServer::May { id, may: May::Presses });
                }
                return match choice {
                    Some(n) => self.choose(d, id, n),
                    None => self.send(d, id),
                };
            }
            Press::Shut => self.writes = None,
            Press::LookIn(id, to) => {
                let Some(it) = d.decision(id) else { return Then::Nothing };
                let Some((n, _)) = (0..).zip(&it.choices).find(|(_, way)| way.does == Does::Which) else {
                    return Then::Nothing;
                };
                let title = it.title.clone();
                self.writes = None;
                self.answered(d, At::Need(Need::Decision(id)), title, LOOKS.into(), true, Of::In(id, n, to));
            }
            Press::NotNow(id) => d.do_server(DoServer::SignOut { id }),
            Press::Write(id) => self.write(At::Need(Need::Decision(id)), Writes::Reply(id)),
            Press::Own(thing, ask) => self.write(At::Need(Need::Asks(thing)), Writes::Own(thing, ask)),
            Press::Later(need) => return self.put_off(d, need),
            Press::Marked(label) => self.answer_marked(d, label),
            Press::Back(need) => d.put_need_off(need, None),
            Press::Look(id) => return look(d, id),
            Press::Give(id) => {
                // News is with an agent from here on. That can be taken back as every other answer. A decision still waits.
                if d.decision(id).is_some_and(Decision::came_in) {
                    self.choose(d, id, 0);
                }
                return hand(d, id);
            }
            Press::Check(id) => d.read_for_me(id),
            Press::Open(thing) => return go(d, thing),
            // What is said there next is the answer to what waits.
            Press::Nova(errand) => return d.nova_of(errand).map_or(Then::Nothing, |nova| go(d, nova)),
            Press::Rescue(thing) => {
                d.rescue(thing);
                return Then::Goes;
            }
            Press::ThrowAway(thing) => d.throw_away(thing),
        }
        Then::Nothing
    }

    fn write(&mut self, at: At, writes: Writes) {
        if self.open != Some(at) {
            self.toggle(at);
        }
        self.writes = Some(writes);
    }

    /// The words in the field are the answer.
    pub fn written(&mut self, d: &mut Desk, words: &str) -> Then {
        match self.writes {
            Some(Writes::Reply(id)) if !words.trim().is_empty() => {
                self.typed(d, id, words);
                self.send(d, id)
            }
            Some(Writes::Own(thing, ask)) if !words.trim().is_empty() => {
                self.answer(d, thing, ask, Answer::Words(words.trim().into()))
            }
            _ => Then::Nothing,
        }
    }

    /// It goes to who wrote, once, and nobody can take it back.
    fn send(&mut self, d: &mut Desk, id: DecisionId) -> Then {
        match d.decision(id).map_or(Letter::Final, |it| letter(it, self.letters.get(&id).map(|it| &**it))) {
            Letter::Ready => {}
            Letter::Gap => return Then::Say("First say what stands in the brackets."),
            Letter::Blank | Letter::Final => return Then::Nothing,
        }
        let words = self.words(d, id);
        if let Some(then) = self.asks(d, id, None, |d| d.reply(id, &words)) {
            return then;
        }
        self.goes_on(d, At::Need(Need::Decision(id)));
        d.reply(id, &words);
        Then::Nothing
    }

    /// What a service still wants from the person before their press goes there: a yes the first time, and where they have to
    /// sign in it goes by itself after that, and says so until then.
    fn asks(
        &mut self,
        d: &mut Desk,
        id: DecisionId,
        choice: Option<u32>,
        does: impl FnOnce(&mut Desk),
    ) -> Option<Then> {
        let there = d.decision(id).and_then(|it| d.server(it.there.as_ref()?.0)).cloned();
        if there.as_ref().is_some_and(|it| it.may() == May::Reads) {
            self.about = choice.and_then(|n| label(d, id, n)).unwrap_or_default().into();
            self.write(At::Need(Need::Decision(id)), Writes::Asks(id, choice));
            return Some(Then::Nothing);
        }
        self.writes = None;
        let it = there.filter(Server::asks)?;
        does(d);
        Some(Then::SignIn(it.id))
    }

    /// Several letters that want nothing: they are done.
    fn choose_all(&mut self, d: &mut Desk, many: DecisionId) {
        let all = self.members(d, many);
        let title = d.card_of(&all).map(|it| it.title).unwrap_or_default();
        let of = Of::All(all.into_iter().map(|id| Of::Decision(id, 0)).collect());
        self.answered(d, At::Many(many), title, "Done".into(), true, of);
    }

    /// What only came in: no work stands still for it, and nobody wrote an answer to it that would be lost.
    pub fn clears(&self, d: &Desk) -> Vec<DecisionId> {
        d.came_in()
            .into_iter()
            .filter(|it| it.draft.is_empty() && !self.letters.contains_key(&it.id) && !it.busy)
            .map(|it| it.id)
            .filter(|id| !self.hides.contains(id) && d.is_news(Need::Decision(*id)))
            .collect()
    }

    /// All of it is done with one press, and comes back with one.
    pub fn clear(&mut self, d: &mut Desk) {
        let all = self.clears(d);
        let Some(first) = self.rows(d).into_iter().find_map(|row| match row {
            Row::At(at) if self.needs(d, at).iter().any(|it| all.iter().any(|id| *it == Need::Decision(*id))) => {
                Some(at)
            }
            _ => None,
        }) else {
            return;
        };
        let title = words::many(all.len(), "thing", "things") + " that needed no answer";
        self.answered(
            d,
            first,
            title,
            "Cleared".into(),
            true,
            Of::All(all.into_iter().map(|id| Of::Decision(id, 0)).collect()),
        );
    }

    fn one_by_one(&mut self, d: &Desk, many: DecisionId) {
        let all = self.needs(d, At::Many(many));
        // The first of them has the keys.
        self.at = all.first().map(|it| At::Need(*it));
        self.apart.extend(all);
    }

    fn put_off(&mut self, d: &mut Desk, need: Need) -> Then {
        if let Need::Decision(id) = need
            && d.decision(id).is_some_and(Decision::came_in)
        {
            return self.choose(d, id, 0);
        }
        if self.offers(d, need).iter().any(|it| it.0.is_none()) {
            self.answered(d, At::Need(need), d.title_of(need), d.later().1.into(), true, Of::Later(need));
        }
        Then::Nothing
    }

    /// The keys go on to the next row, so that one can answer all of them in a row. An answer in another line leaves them
    /// where they are.
    fn goes_on(&mut self, d: &Desk, at: At) {
        if self.at.is_some_and(|it| it != at) {
            return;
        }
        let all: Vec<At> = self.lines(d).into_iter().filter(|at| waits(*at)).collect();
        let here = all.iter().position(|it| *it == at).unwrap_or(all.len());
        let next = all.get(here + 1).or(here.checked_sub(1).and_then(|at| all.get(at)));
        (self.at, self.lost, self.back) = (next.copied(), false, None);
    }

    /// It says so where it stood, and is done.
    fn answered(&mut self, d: &mut Desk, at: At, title: String, chose: String, undo: bool, of: Of) {
        let rows = self.rows(d);
        let above = rows.iter().position(|row| *row == Row::At(at)).unwrap_or(rows.len());
        self.goes_on(d, at);
        self.count += 1;
        let until = d.now() + if undo { UNDO } else { SAYS };
        self.just.push(Just { id: self.count, title, chose, undo, of: of.clone(), above, until });
        of.does(d);
    }

    fn answer(&mut self, d: &mut Desk, thing: ThingId, ask: AskId, answer: Answer) -> Then {
        let questions = d.questions(thing);
        let Some(q) = questions.iter().find(|q| q.id == ask) else { return Then::Nothing };
        let own = matches!(answer, Answer::Words(_));
        if q.window.is_some() && answer != Answer::Deny && !own {
            // Which window it gets is chosen in its talk.
            return go(d, thing);
        }
        let chose = crate::row::chose(&answer, q.choices, q.always);
        // What an agent was allowed to do it does at once, and what is said to it is said.
        let (title, undo) = (q.text.to_owned(), q.wants.is_none() && q.window.is_none() && (q.free || !own));
        self.ticks.remove(&ask);
        self.writes = None;
        self.answered(d, At::Need(Need::Asks(thing)), title, chose, undo, Of::Ask(thing, ask, answer));
        Then::Nothing
    }

    fn choose(&mut self, d: &mut Desk, id: DecisionId, choice: u32) -> Then {
        let open = |it: &&Decision| it.state == Decided::Open && !it.busy;
        let Some(it) = d.decision(id).filter(open) else { return Then::Nothing };
        let Some((_, way)) = ways(it).nth(choice as usize) else { return Then::Nothing };
        if let Does::Open(kind) = way.does.clone() {
            let (label, about) = (way.label.clone(), it.about.map(|(thing, _)| thing));
            return open_kind(d, kind, &label, about);
        }
        if matches!(way.does, Does::Model | Does::Folder) {
            let model = way.does == Does::Model;
            let Some((thing, _)) = it.about else { return Then::Nothing };
            d.go(View::Thing(thing));
            return if model { Then::Model(thing) } else { Then::Folder(thing) };
        }
        if way.does == Does::Which {
            if homes(d, id).is_empty() {
                return self.press(d, &Press::Give(id));
            }
            self.write(At::Need(Need::Decision(id)), Writes::Which(id));
            return Then::Nothing;
        }
        let (chose, begins) = (says_chosen(it, &way.label), way.label == START);
        let (title, there) = (it.title.clone(), way.does == Does::There);
        let undo = there || way.does == Does::Back;
        if there && let Some(then) = self.asks(d, id, Some(choice), |d| d.decide(id, choice)) {
            return then;
        }
        self.answered(d, At::Need(Need::Decision(id)), title, chose, undo, Of::Decision(id, choice));
        if there && begins { hand(d, id) } else { Then::Nothing }
    }

    /// What was just answered is open again.
    pub fn undo(&mut self, d: &mut Desk, just: u64) {
        if let Some(at) = self.just.iter().position(|it| it.id == just) {
            let it = self.just.remove(at);
            self.take_back(d, it.of);
        }
    }

    fn take_back(&mut self, d: &mut Desk, of: Of) {
        match of {
            Of::Decision(id, _) | Of::In(id, ..) => self.undo_decision(d, id),
            // The keys are for the first of them.
            Of::All(all) => all.into_iter().rev().for_each(|it| self.take_back(d, it)),
            Of::Later(need) => {
                d.put_need_off(need, None);
                self.comes_back(need, None);
            }
            Of::Ask(thing, ask, _) => {
                d.ask_again(thing, ask);
                self.comes_back(Need::Asks(thing), Some(ask));
            }
        }
    }

    pub fn undo_decision(&mut self, d: &mut Desk, id: DecisionId) {
        if d.decision(id).is_some_and(Decision::can_undo) {
            d.undo(id);
            self.comes_back(Need::Decision(id), None);
        }
    }

    fn comes_back(&mut self, need: Need, before: Option<AskId>) {
        (self.at, self.lost, self.back) = (None, true, Some((need, before)));
    }
}

impl Of {
    fn does(self, d: &mut Desk) {
        match self {
            Self::Decision(id, choice) => d.decide(id, choice),
            Self::In(id, _, to) => d.look_in(id, to),
            Self::Ask(thing, ask, Answer::Words(words)) => d.answer_in_words(thing, ask, &words),
            Self::Ask(thing, ask, answer) => d.answer(thing, ask, answer),
            Self::Later(need) => d.put_need_off(need, Some(d.later().0)),
            Self::All(all) => all.into_iter().for_each(|it| it.does(d)),
        }
    }

    /// One that did not count is not said any longer: it came too late, or another answer was first.
    fn counts(&self, d: &Desk) -> bool {
        match self {
            Self::Ask(_, ask, _) if d.is_refused(*ask) => false,
            Self::Ask(thing, ask, mine) => match d.asked(*thing, *ask) {
                Some(AskState::Over) => false,
                // Own words where only a no counts.
                Some(AskState::Answered(it)) => it == mine || matches!((it, mine), (Answer::Deny, Answer::Words(_))),
                _ => true,
            },
            Self::Decision(id, mine) | Self::In(id, mine, _) => d.decision(*id).is_some_and(|it| match it.state {
                Decided::Chosen { choice, .. } => choice == *mine,
                // It was tried, and here is why not.
                Decided::Open => it.came.is_empty(),
                _ => false,
            }),
            Self::Later(_) => true,
            Self::All(all) => all.iter().any(|it| it.counts(d)),
        }
    }
}

/// The projects in which an agent could look at it: those with a folder on the computer that it came from, the newest first.
fn homes(d: &Desk, id: DecisionId) -> Vec<(WorkspaceId, String)> {
    let here = d.host_of(id.0);
    let is = |it: &Project| it.folder.is_some() && d.host_of(it.id.0) == here;
    d.projects().into_iter().rev().filter(is).map(|it| (it.id, it.name.to_owned())).collect()
}

/// Into the box of a new thread. As a quote: somebody else wrote it, and it does not count as what the person says.
fn hand(d: &mut Desk, id: DecisionId) -> Then {
    let Some(it) = d.decision(id) else { return Then::Nothing };
    let url = it.url.as_deref().map_or(String::new(), |url| format!(": {url}"));
    let words = format!("> {}\nFrom {}{url}\n", it.title, service(it));
    d.hand(&nova_model::inert(&words));
    Then::Goes
}

fn go(d: &mut Desk, thing: ThingId) -> Then {
    d.go(View::Thing(thing));
    Then::Goes
}

/// Shows what a decision is about.
fn look(d: &mut Desk, id: DecisionId) -> Then {
    let Some(it) = d.decision(id) else { return Then::Nothing };
    match (it.about, it.url.clone()) {
        (Some((thing, _)), _) if d.thing(thing).is_some() => go(d, thing),
        (_, Some(url)) => browse(url),
        _ => Then::Nothing,
    }
}

fn browse(url: String) -> Then {
    if url.starts_with("https://") || url.starts_with("http://") { Then::Browse(url) } else { Then::Nothing }
}

/// What a button only opens: a page, or a command in a terminal beside the thread that it is about.
fn open_kind(d: &mut Desk, kind: Kind, name: &str, about: Option<ThingId>) -> Then {
    if let Kind::Page { url, .. } = kind {
        return browse(url);
    }
    match about.filter(|thing| d.thing(*thing).is_some()) {
        Some(thing) => {
            d.go(View::Thing(thing));
            let new = d.start_beside(thing, kind, name);
            d.go(View::Thing(new));
        }
        None => {
            let new = d.new_tab(Strip::Agent);
            d.start(new, kind, name);
        }
    }
    Then::Goes
}
