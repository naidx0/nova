//! The command centre: what was done while the person was away, their rules, and what they answer there.
//!
//! **Away** begins when the window leaves the front, or closes. Who comes back within ten minutes was not away: what
//! was done since they really left goes on showing.

use crate::{Desk, Sentence, Show, card::says_chosen, list::Need, words};
use nova_model::{
    Act, AskId, Decided, Decision, DecisionId, DoControl, Does, Mark, Ms, Row, Rule, RuleId, Thing, ThingId, Way,
    routines::Came, times::HOUR,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashSet};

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
        let from = |id: ThingId| self.thing(id)?.from.filter(|from| all.contains(from) && *from != id);
        let mut rows = vec![];
        let mut next: Vec<_> = all.iter().rev().filter(|id| from(**id).is_none()).map(|id| (*id, 0)).collect();
        while let Some((id, deep)) = next.pop() {
            rows.push((id, deep));
            next.extend(all.iter().rev().filter(|it| from(**it) == Some(id)).map(|it| (*it, deep + 1)));
        }
        rows
    }

    /// What one of them does this moment, or that it has said nothing for long. For how long stands at the end.
    pub fn does_now(&self, id: ThingId) -> String {
        let (does, computer) = self.current_step(id);
        match computer {
            Some(on) => format!("{does}, on {on}"),
            None => does,
        }
    }

    /// For lists that already give the computer its own label.
    pub fn current_step(&self, id: ThingId) -> (String, Option<&str>) {
        let Some(it) = self.entry(id) else { return (String::new(), None) };
        let does: String = match self.still(id) {
            Some(_) => "nothing new".into(),
            None if it.line.is_empty() => words::sign(it.sign).into(),
            None => it.line.trim_end_matches('.').into(),
        };
        (does, it.computer)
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
        let time = words::hour(wall);
        match now.div_euclid(DAY) - wall.div_euclid(DAY) {
            0 => time,
            1 => format!("yesterday, {time}"),
            ..0 => format!("tomorrow, {time}"),
            days => format!("{days} days ago, {time}"),
        }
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
