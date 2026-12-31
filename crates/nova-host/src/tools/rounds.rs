//! How often two sessions answered each other since a person last wrote to one of them, and which ones go in a circle. Who
//! only answers each other is stopped. A lead with many helpers is not.

use super::*;
use nova_model::afar::Says;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Ten rounds there and back between two.
const ROUNDS: u32 = 20;
/// By session: what went between it and each other one.
const BETWEEN: &str = "between";

type Others = BTreeMap<ThingId, Between>;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Between {
    /// How often one of the two answered the other. Several words in a row are one answer, and a result is none: somebody
    /// asked for it, and it comes once.
    #[serde(default)]
    answers: u32,
    /// The last of them was from this one.
    #[serde(default)]
    last: bool,
    /// Something went from this one to the other, a result too.
    #[serde(default)]
    went: bool,
}

/// What the next words from one to another count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Next {
    pub answers: u32,
    pub way: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Circle {
    Two,
    /// So many messages in a row, over however many sessions.
    More(u32),
}

impl Next {
    /// `most`: see `Limits::way`.
    pub fn circle(self, most: u32) -> Option<Circle> {
        if self.answers > ROUNDS { Some(Circle::Two) } else { (self.way > most).then_some(Circle::More(most)) }
    }
}

fn others(w: &Write, thing: ThingId) -> Result<Others> {
    Ok(w.kept(BETWEEN, thing.0)?.unwrap_or_default())
}

pub(super) fn next(w: &Write, from: ThingId, to: ThingId) -> Result<Next> {
    let was = others(w, from)?.get(&to).copied().unwrap_or_default();
    let again = was.answers > 0 && was.last;
    Ok(Next { answers: was.answers + u32::from(!again), way: w.chain(from)?.hops + 1 })
}

/// These words went.
pub(super) fn went(w: &mut Write, from: ThingId, to: ThingId, it: Next) -> Result<()> {
    between(w, from, to, Some(it.answers))?;
    w.set_chain(to, Chain { hops: it.way, ..w.chain(to)? })
}

/// Something went that is no answer: a start, or what came of one.
pub(super) fn brought(w: &mut Write, from: ThingId, to: ThingId) -> Result<()> {
    between(w, from, to, None)
}

fn between(w: &mut Write, from: ThingId, to: ThingId, answers: Option<u32>) -> Result<()> {
    for (one, other, last) in [(from, to, true), (to, from, false)] {
        let mut all = others(w, one)?;
        let it = all.entry(other).or_default();
        it.went |= last;
        if let Some(answers) = answers {
            (it.answers, it.last) = (answers, last);
        }
        w.keep(BETWEEN, one.0, Some(&all))?;
    }
    Ok(())
}

/// The same words, as another computer says them. Each of the two counts, and a person may have written on only one of them:
/// the lower number is right. 0.0.10 says only the number of its whole way, which it stops at twenty.
pub(super) fn came(w: &mut Write, from: ThingId, to: ThingId, says: &Says) -> Result<()> {
    let here = next(w, from, to)?;
    let way = says.way.unwrap_or(w.chain(to)?.hops.max(says.hops) + 1);
    went(w, from, to, Next { answers: here.answers.min(says.hops.max(1)), way })
}

/// A person wrote there, so all begins anew between it and the others.
pub(super) fn over(w: &mut Write, thing: ThingId) -> Result<()> {
    let mine = others(w, thing)?;
    if mine.is_empty() {
        return Ok(());
    }
    w.keep::<Others>(BETWEEN, thing.0, None)?;
    for other in mine.into_keys() {
        let mut all = others(w, other)?;
        if all.remove(&thing).is_some() {
            w.keep(BETWEEN, other.0, (!all.is_empty()).then_some(&all))?;
        }
    }
    Ok(())
}

/// Who goes in a circle with these two when the first says one more thing to the second: all whom it would reach and who
/// reach the first again.
fn round(w: &Write, from: ThingId, to: ThingId) -> Result<Vec<ThingId>> {
    let (mut all, mut ways, mut at) = (vec![from, to], vec![], 0);
    while let Some(one) = all.get(at).copied() {
        for (other, _) in others(w, one)?.into_iter().filter(|it| it.1.went) {
            ways.push((one, other));
            if !all.contains(&other) {
                all.push(other);
            }
        }
        at += 1;
    }
    let mut back = vec![from];
    let mut at = 0;
    while let Some(one) = back.get(at).copied() {
        for (before, _) in ways.iter().filter(|it| it.1 == one) {
            if !back.contains(before) {
                back.push(*before);
            }
        }
        at += 1;
    }
    all.retain(|it| *it == to || back.contains(it));
    Ok(all)
}

/// What the person reads of it: the names of those who go in a circle, and how often.
pub(super) fn title(w: &Write, circle: Circle, from: &Thing, to: &Thing) -> Result<String> {
    let Circle::More(many) = circle else {
        return Ok(format!("{} and {} have answered each other ten times", plain(&from.name), plain(&to.name)));
    };
    let all = round(w, from.id, to.id)?;
    let mut names = vec![];
    for id in all.iter().take(3) {
        names.push(w.thing(*id)?.map_or("one on another computer".into(), |it| plain(&it.name)));
    }
    let names = match all.len() - names.len() {
        0 => {
            let last = names.pop().unwrap_or_default();
            format!("{} and {last}", names.join(", "))
        }
        more => format!("{} and {more} more", names.join(", ")),
    };
    Ok(format!("{many} messages went round between {names}"))
}

/// What the agent hears whose words did not go. `seen`: the person has a card about it.
pub(super) fn refused(circle: Circle, to: &str, seen: bool) -> String {
    let what = match circle {
        Circle::Two => format!("You and {to} have answered each other ten times without a person."),
        Circle::More(many) => format!("{many} messages went round between agents without a person."),
    };
    let then = if seen {
        "This was not done, and the person sees why. End your turn with what you have."
    } else {
        "This was not sent. End your turn with what you have: that goes there by itself."
    };
    format!("{what} {then}")
}
