//! The command centre: what was done while the person was away, their rules, and what they answer there.
//!
//! **Away** begins when the window leaves the front, or closes. Who comes back within ten minutes was not away: what
//! was done since they really left goes on showing.

use crate::{Desk, Sentence, Show, card::says_chosen, list::Need, usage, words};
use nova_model::{
    Act, AskId, Decided, Decision, DecisionId, DoControl, Does, Mark, Ms, Row, Rule, RuleId, Thing, ThingId, Way,
    brain::DoTalk, routines::Came, times::HOUR,
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

const SHORT: Ms = 10 * 60_000;
const DAY: Ms = 24 * HOUR;
/// While the window is in front this is written down so often: a window that is killed does not say when it left.
const NOTED: Ms = 60_000;
pub(crate) const PIECE: &str = "away";

/// When the person was away the last time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Away {
    since: Ms,
    /// When the window was last in front.
    seen: Ms,
    /// When they came back from that.
    back: Ms,
}

impl Away {
    fn comes(&mut self, now: Ms) {
        if now - self.seen >= SHORT {
            (self.since, self.back) = (self.seen, now);
        }
        self.seen = now;
    }
}

/// Something that came to an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// A thread, also one that a routine ran in.
    Thing(ThingId),
    /// The person or a rule of theirs decided it.
    Decision(DecisionId),
}

/// Which answers of a decision are pressed with 1 and 2, and so on.
pub fn ways(it: &Decision) -> impl Iterator<Item = (u32, &Way)> {
    (0..).zip(&it.choices)
}

impl Desk {
    /// Called with every change of the front, and before each `take`.
    pub(crate) fn note_front(&mut self, front: bool) {
        let before = self.away;
        if front && !self.focus {
            self.away.comes(self.now);
            self.show(Show::Control);
        } else if !front && self.focus {
            self.away.seen = self.now;
        }
        self.focus = front;
        if self.away != before {
            self.keep_away();
        }
    }

    pub(crate) fn still_here(&mut self) {
        if self.focus && self.now - self.away.seen >= NOTED {
            self.away.seen = self.now;
            self.keep_away();
        }
    }

    /// The window closes.
    pub(crate) fn goes(&mut self) {
        if self.focus {
            self.away.seen = self.now;
            self.keep_away();
        }
    }

    fn keep_away(&mut self) {
        let away = self.away;
        self.keep(PIECE.into(), Some(&away), false);
    }

    /// What was read at the start. A window that opens is one that comes back.
    pub(crate) fn away_was(&mut self, bytes: &[u8]) -> bool {
        let Ok(away) = serde_json::from_slice(bytes) else { return false };
        self.away = away;
        true
    }

    pub(crate) fn opens(&mut self) {
        if self.away.seen == 0 {
            // The first time ever nobody was away.
            self.away = Away { since: self.now, seen: self.now, back: self.now };
        }
        self.away.comes(self.now);
        self.keep_away();
    }

    /// From when to when the person was away the last time.
    pub fn was_away(&self) -> std::ops::Range<Ms> {
        self.away.since..self.away.back
    }

    /// When this day began.
    pub fn today(&self) -> Ms {
        self.now - (self.now + self.ahead).rem_euclid(DAY)
    }

    /// Those at work and how deep each stands under the one that started it. Who began last stands last, so that no row
    /// moves while one reads.
    pub fn all_at_work(&self) -> Vec<(ThingId, usize)> {
        let mut all = self.all_agents();
        all.retain(|id| self.thing(*id).is_some_and(|it| matches!(it.mark, Mark::Working { .. })));
        all.sort_by_key(|id| (self.since(*id), *id));
        // Whom each of them began, the last one first.
        let mut began: HashMap<_, Vec<_>> = all.iter().map(|id| (*id, vec![])).collect();
        let (mut rows, mut next) = (vec![], vec![]);
        for id in all.into_iter().rev() {
            #[cfg(test)]
            tests::ASKED.set(tests::ASKED.get() + 1);
            let from = self.thing(id).and_then(|it| it.from).filter(|from| *from != id);
            match from.and_then(|from| began.get_mut(&from)) {
                Some(those) => those.push(id),
                None => next.push((id, 0)),
            }
        }
        while let Some((id, deep)) = next.pop() {
            rows.push((id, deep));
            next.extend(began.remove(&id).into_iter().flatten().map(|it| (it, deep + 1)));
        }
        rows
    }

    /// Those of them who really work. One that waits for its plan does nothing for days, and stands among them to be found and
    /// stopped.
    pub fn busy_now(&self) -> Vec<ThingId> {
        let mut all: Vec<_> = self.all_at_work().into_iter().map(|it| it.0).collect();
        all.retain(|id| self.thing(*id).is_none_or(|it| !it.waits_for_plan()));
        all
    }

    /// What one of them does this moment, or that it has said nothing for long. For how long stands at the end.
    pub fn does_now(&self, id: ThingId) -> String {
        let Some(it) = self.entry(id) else { return String::new() };
        let does: String = match self.still(id) {
            Some(_) => "nothing new".into(),
            None if it.line.is_empty() => words::sign(it.sign).into(),
            None => it.line.trim_end_matches('.').into(),
        };
        it.computer.map_or(does.clone(), |on| format!("{does}, on {on}"))
    }

    /// What was learned from the words of the person, the newest first, and before it what waits for their word.
    pub fn learned(&self) -> Vec<Sentence<'_>> {
        let mut all: Vec<_> = self.memories().into_iter().filter(|it| it.learned || !it.counts()).collect();
        all.sort_by_key(|it| (it.counts(), Reverse(it.made)));
        all
    }

    /// The answer that a decision got, or how it was done without the person.
    pub fn decided(&self, id: DecisionId) -> String {
        let Some(it) = self.decision(id) else { return String::new() };
        match &it.state {
            Decided::Chosen { choice, .. } => it.choices.get(*choice as usize).map(|way| says_chosen(it, &way.label)),
            Decided::Handled { how, .. } => Some(how.clone()),
            _ => None,
        }
        .unwrap_or_default()
    }

    /// What ended and what was decided today, and before that since the person left, on every computer, newest first.
    pub fn done_lately(&self) -> Vec<(Ms, Done)> {
        let since = self.away.since.min(self.today());
        let mut all: Vec<(Ms, Done)> = vec![];
        for held in self.rows.values() {
            match &held.row {
                Row::Thing(it) if self.is_done(it) => all.push((it.touched, Done::Thing(it.id))),
                Row::Decision(it) => {
                    if let Decided::Chosen { at, .. } | Decided::Handled { at, .. } = it.state {
                        all.push((at, Done::Decision(it.id)));
                    }
                }
                Row::Routine(it) => all.extend(it.runs.iter().filter_map(|run| {
                    let said = matches!(&run.came, Came::Done(said) if !said.is_empty());
                    // It can go on in one thread, and that can be settled or gone by now.
                    let there = |id: &ThingId| said && self.thing(*id).is_some_and(|it| !it.settled);
                    Some((run.at, Done::Thing(run.thing.filter(there)?)))
                })),
                _ => {}
            }
        }
        let id = |done: &Done| match done {
            Done::Thing(id) => id.0,
            Done::Decision(id) => id.0,
        };
        all.sort_unstable_by_key(|(at, done)| (Reverse(*at), id(done)));
        let mut had = HashSet::new();
        all.retain(|(at, done)| *at >= since && had.insert(id(done)));
        all
    }

    /// Threads only: a page does not end. One that somebody waits for is a part of that one's work.
    fn is_done(&self, it: &Thing) -> bool {
        it.is_thread()
            && matches!(it.mark, Mark::Fresh | Mark::Seen)
            // What Nova started, it started for the person.
            && it.from.is_none_or(|from| self.is_nova(from))
            && !it.settled
            && !self.is_nova(it.id)
            && !self.by_itself(it)
    }

    pub fn decisions(&self) -> impl Iterator<Item = &Decision> {
        self.all().map(|it| it.0)
    }

    /// The mail and what came in at the services, the newest first. It is in no other list.
    pub fn came_in(&self) -> Vec<&Decision> {
        let waits = |it: &Decision| it.state == Decided::Open && it.later.is_none_or(|until| until <= self.now);
        let name = |it: &Decision| (!it.same.is_empty()).then(|| (it.source.clone(), it.same.clone()));
        let (mut all, seen): (Vec<_>, Vec<_>) = self.decisions().filter(|it| it.came_in()).partition(|it| waits(it));
        all.sort_unstable_by_key(|it| (Reverse(it.made), it.id));
        // Two computers have it. It stands here once, and what was seen on one was seen.
        let mut had: HashSet<_> = seen.into_iter().filter_map(name).collect();
        all.retain(|it| name(it).is_none_or(|name| had.insert(name)));
        all
    }

    /// This one, and the same thing as other computers have it.
    pub(crate) fn everywhere(&self, id: DecisionId) -> Vec<DecisionId> {
        let one = self.decision(id).filter(|it| !it.same.is_empty());
        let same = |it: &&Decision| one.is_some_and(|one| (&one.source, &one.same) == (&it.source, &it.same));
        let mut all = vec![id];
        all.extend(self.decisions().filter(same).map(|it| it.id).filter(|it| *it != id));
        all
    }

    /// What this thread asks is put away until then, on every device. Nothing: it is back now.
    pub fn put_off(&mut self, thing: ThingId, until: Option<Ms>) {
        self.act(thing.0, Act::Later { thing, until });
    }

    /// How far the clock at the wall is ahead of UTC here.
    pub fn wall(&mut self, ahead: Ms) {
        self.ahead = ahead;
    }

    pub fn wall_ahead(&self) -> Ms {
        self.ahead
    }

    /// Until when a question waits now, and how that is called: some hours of a day that has some left, else the
    /// next morning.
    pub fn later(&self) -> (Ms, &'static str) {
        const HALF: Ms = HOUR / 2;
        let wall = self.now + self.ahead;
        let today = wall - wall.rem_euclid(DAY);
        if wall - today < 17 * HOUR {
            // Never past half past nine in the evening, at a time one could name.
            return ((wall + 4 * HOUR + HALF - 1).div_euclid(HALF) * HALF - self.ahead, words::LATER_TODAY);
        }
        (today + DAY + 9 * HOUR - self.ahead, words::TOMORROW)
    }

    /// The time of the day, and the day when it was another one.
    pub fn at_the_wall(&self, at: Ms) -> String {
        let (wall, now) = (at + self.ahead, self.now + self.ahead);
        let (time, day) = (words::hour(wall), wall.div_euclid(DAY));
        match now.div_euclid(DAY) - day {
            0 => time,
            1 => format!("yesterday, {time}"),
            -1 => format!("tomorrow, {time}"),
            -6..0 => format!("{}, {time}", usage::weekday(day)),
            ..0 => format!("{}, {time}", usage::date(day)),
            days => format!("{days} days ago, {time}"),
        }
    }

    /// What it says when that was done with something: of what was put off until when, "Until tomorrow, 9:00".
    pub fn says_done_with(&self, does: &DoTalk, says: &str) -> String {
        if let DoTalk::Later(until) = does { format!("Until {}", self.at_the_wall(*until)) } else { says.into() }
    }

    pub fn later_until(&self, until: Ms) -> String {
        format!("Later, {}", self.at_the_wall(until))
    }

    /// The Inbox is in front of the person now.
    pub fn looks_in(&mut self) {
        self.taste.looked = self.now;
    }

    /// It was there already when the person last looked into the Inbox.
    pub fn was_there(&self, need: Need) -> bool {
        self.need_since(need).is_none_or(|at| at <= self.taste.looked)
    }

    /// Since when it needs the person.
    pub fn need_since(&self, need: Need) -> Option<Ms> {
        match need {
            Need::Asks(id) => self.open_asks(id).next().map(|(at, _)| at).or(Some(self.thing(id)?.touched)),
            Need::Decision(id) => Some(self.decision(id)?.made),
            Need::Errand(id) => Some(self.errand(id)?.touched),
            Need::Waits(id) => self.thing(id)?.waiting.held.as_ref().map(|it| it.at),
            Need::Typed(_) => None,
        }
    }

    pub fn now(&self) -> Ms {
        self.now
    }

    /// How often Nova decided by this rule in the last week.
    pub fn decided_by(&self, rule: &str) -> usize {
        let since = self.now - 7 * DAY;
        let by = format!("Your rule: {rule}");
        let is =
            |it: &&Decision| matches!(&it.state, Decided::Handled { how, at, .. } if *at > since && how.ends_with(&by));
        self.decisions().filter(is).count()
    }

    /// The person's rules, as they were written.
    pub fn rules(&self) -> Vec<&Rule> {
        let mut all: Vec<&Rule> = self.all().map(|it| it.0).collect();
        all.sort_unstable_by_key(|rule| (rule.made, rule.id));
        all
    }

    /// Writes a rule down. `computer` is its place in `computers`.
    pub fn add_rule(&mut self, computer: usize, text: &str) {
        if !text.trim().is_empty() {
            let id = RuleId(self.luck.id(self.now));
            self.act_on(computer, id.0, Act::Control(DoControl::Rule { id, text: text.trim().into() }));
        }
    }

    /// Other words for a rule. Without words it is gone.
    pub fn reword_rule(&mut self, id: RuleId, text: &str) {
        let text = text.trim();
        let same = self.one::<Rule>(id.0).is_some_and(|rule| rule.text == text);
        if text.is_empty() {
            self.act(id.0, Act::Control(DoControl::DropRule { id }));
        } else if !same {
            self.act(id.0, Act::Control(DoControl::Rule { id, text: text.into() }));
        }
    }

    /// The person's own words to where a decision came from.
    pub fn reply(&mut self, decision: DecisionId, text: &str) {
        if !text.trim().is_empty() {
            self.act(decision.0, Act::Control(DoControl::Reply { decision, text: text.trim().into() }));
        }
    }

    /// An agent reads what this is about, and says in its card what it thinks.
    pub fn read_for_me(&mut self, decision: DecisionId) {
        self.act(decision.0, Act::Control(DoControl::Check { decision }));
    }

    /// Takes an answer to an agent back: it asks again.
    pub fn ask_again(&mut self, thing: ThingId, ask: AskId) {
        self.act(thing.0, Act::Control(DoControl::AskAgain { ask }));
    }
}

/// How a row looks once the host has done this.
pub(crate) fn apply(it: &DoControl, row: Option<Row>, at: Ms) -> Option<Row> {
    match (it, row) {
        (DoControl::Rule { id, text }, None) => Some(Row::Rule(Rule { id: *id, rev: 0, text: text.clone(), made: at })),
        (DoControl::Rule { text, .. }, Some(Row::Rule(rule))) => Some(Row::Rule(Rule { text: text.clone(), ..rule })),
        (DoControl::DropRule { .. }, Some(Row::Rule(_))) => None,
        (DoControl::Later { until, .. }, Some(Row::Decision(it))) => {
            Some(Row::Decision(Decision { later: *until, ..it }))
        }
        (DoControl::LookIn { .. }, Some(Row::Decision(mut it))) if it.state == Decided::Open => {
            let choice = it.choices.iter().position(|way| way.does == Does::Which)?;
            it.choices[choice].does = Does::Back;
            it.state = Decided::Chosen { choice: choice as u32, at };
            Some(Row::Decision(it))
        }
        (DoControl::Reply { .. }, Some(Row::Decision(it))) => Some(Row::Decision(Decision { busy: true, ..it })),
        (_, row) => row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Down, Host, HostId, Kind, PROTOCOL, StartId, Work, WorkspaceId};
    use uuid::Uuid;

    // How often it was asked who began one of them.
    thread_local! { pub(super) static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    fn id(n: usize) -> ThingId {
        ThingId(Uuid::from_u128(100 + n as u128))
    }

    /// Each with who began it, or that it rests.
    fn at_work(all: &[(Option<usize>, bool)]) -> Desk {
        let uuid = |n| Uuid::from_u128(n);
        let mut desk = Desk::open([], 1_000, [7; 16]);
        let host = Host {
            id: HostId(uuid(1)),
            name: "PC".into(),
            system: "linux".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        desk.link("here");
        desk.hear("here", Down::Welcome { protocol: PROTOCOL, host, start: StartId(uuid(2)), nova: ThingId(uuid(3)) });
        let rows = all.iter().enumerate().map(|(n, (from, works))| {
            let kind = Kind::Thread { pick: None };
            // Some began in the same moment.
            let mut it = Thing::new(id(n), WorkspaceId(uuid(9)), kind, format!("Wall {n}"), (n * 7 % 50) as Ms);
            it.mark = if *works { Mark::Working { work: Work::Run } } else { Mark::Seen };
            it.from = from.map(id);
            Row::Thing(it)
        });
        desk.hear("here", Down::Rows { rev: 1, rows: rows.collect(), anew: true });
        desk.take();
        desk
    }

    /// One after the other under the one that began it, as one would write it down.
    fn under(desk: &Desk, all: &[ThingId], from: Option<ThingId>, deep: usize, rows: &mut Vec<(ThingId, usize)>) {
        for it in all {
            let by = desk.thing(*it).unwrap().from.filter(|by| by != it && all.contains(by));
            if by == from {
                rows.push((*it, deep));
                under(desk, all, Some(*it), deep + 1, rows);
            }
        }
    }

    #[test]
    fn who_works_stands_under_the_one_that_began_it() {
        // Two that began each other stand under nobody, and one that began itself is one of the first.
        let circle = [(Some(1), true), (Some(0), true), (Some(2), true), (Some(2), true), (Some(9), true)];
        assert_eq!(at_work(&circle).all_at_work(), [(id(2), 0), (id(3), 1), (id(4), 0)]);
        let mut dice = 7_u64;
        let mut next = |below: usize| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) as usize % below
        };
        let mut deepest = 0;
        for _ in 0..300 {
            let many = 1 + next(40);
            let all: Vec<_> = (0..many).map(|_| ((next(5) > 0).then(|| next(many + 5)), next(6) > 0)).collect();
            let desk = at_work(&all);
            let mut works: Vec<_> = (0..many).filter(|n| all[*n].1).map(id).collect();
            works.sort_by_key(|it| (desk.since(*it), *it));
            let mut rows = vec![];
            under(&desk, &works, None, 0, &mut rows);
            assert_eq!(desk.all_at_work(), rows, "{all:?}");
            deepest = rows.iter().map(|it| it.1).max().unwrap_or(0).max(deepest);
        }
        assert!(deepest > 3, "{deepest} deep says little");
    }

    /// The Inbox asks for them with each step of an agent while it is open.
    #[test]
    fn who_began_whom_is_asked_once_for_each_that_works() {
        let all: Vec<_> = (0..200).map(|n| ((n % 10 > 0).then_some(n / 10 * 10), true)).collect();
        let desk = at_work(&all);
        ASKED.set(0);
        assert_eq!(desk.all_at_work().len(), 200);
        assert!(ASKED.get() <= 200, "asked {} times", ASKED.get());
    }
}
