//! What a session works towards by itself, in words, and how the person begins it.

use crate::Desk;
use nova_model::{
    Act, AskId, Goal, Stage, ThingId,
    goals::{BEGIN, BEGIN_BEFORE},
};

/// So many numbers are told whole. Of more the first one and the last ones.
const MOST: usize = 5;

/// Every number that counted, the one from before any work first.
pub fn numbers(it: &Goal) -> String {
    let all: Vec<_> = it.numbers.iter().map(|it| number(*it)).collect();
    match all.len() {
        long if long > MOST => format!("{}, …, {}", all[0], all[long - 3..].join(", ")),
        _ => all.join(", "),
    }
}

/// Two digits behind the point, and none for a large one.
fn number(it: f64) -> String {
    let fine = if it.abs() < 1000.0 { 100.0 } else { 1.0 };
    ((it * fine).round() / fine).to_string()
}

/// What came of one that is over.
pub fn came(it: &Goal) -> String {
    let far = it.progress().map_or(String::new(), |(first, last)| format!(", {} to {}", number(first), number(last)));
    format!("{} after {}{far}", if it.is == Stage::Done { "Reached" } else { "Stopped" }, it.turns_taken())
}

impl Desk {
    /// The goal that this question begins, with what can be changed before that.
    pub fn begins(&self, thing: ThingId, ask: AskId) -> Option<&Goal> {
        let first = self
            .questions(thing)
            .iter()
            .any(|q| q.id == ask && q.choices.first().is_some_and(|it| [BEGIN, BEGIN_BEFORE].contains(&&*it.label)));
        self.thing(thing)?.goal.as_ref().filter(|it| first && it.is == Stage::Asks(ask))
    }

    pub fn begin_goal(&mut self, thing: ThingId, ask: AskId, command: String, turns: u32, share: u32) {
        self.act(thing.0, Act::Goal { ask, command, turns, share });
    }
}
