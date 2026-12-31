//! A program that an agent wants and that is not open yet: found by its name, opened once after the yes of the person, and lent
//! when its window stands there.

use std::collections::{HashMap, HashSet};

use nova_model::{AskId, ThingId};
use nova_windows::{Installed, Open, WindowId};

use super::{lend_as, lending, open, seen};
use crate::nova::Nova;

/// Seconds between two looks for the window of a program that opens.
const AGAIN: f64 = 0.3;
/// Many show a small one while they begin, and that one goes. The one that is lent stood there this long.
const STAYS: f64 = 1.5;
/// A program that shows none for so long shows none any more, or one that Nova cannot lend.
const MOST: f64 = 45.0;

#[derive(Default)]
pub struct Opening {
    /// What is on this computer. Read again for every new question that no open window fits.
    all: Vec<Installed>,
    read: HashSet<AskId>,
    /// What a yes opens.
    fits: HashMap<AskId, Installed>,
    now: HashMap<AskId, Now>,
    /// Those questions opened one already. That is done once.
    did: HashSet<AskId>,
    #[cfg(test)]
    pub pretend: Vec<Installed>,
}

struct Now {
    it: Installed,
    to: ThingId,
    whole: bool,
    since: f64,
    /// What was open before is not what this opened.
    before: HashSet<WindowId>,
    until: f64,
    next: f64,
    /// The window that stands there, and since when.
    there: Option<(WindowId, f64)>,
}

#[cfg(test)]
impl Opening {
    /// The time is over.
    pub fn hurries(&mut self) {
        self.now.values_mut().for_each(|it| it.until = 0.0);
    }
}

/// The program that a yes to this question opens.
pub fn fits(nova: &Nova, ask: AskId) -> Option<&Installed> {
    seen(nova).opening.fits.get(&ask)
}

/// The one that opens now.
pub fn opens(nova: &Nova, ask: AskId) -> Option<&Installed> {
    seen(nova).opening.now.get(&ask).map(|it| &it.it)
}

/// When the person said yes to it.
pub fn since(nova: &Nova, ask: AskId) -> Option<f64> {
    seen(nova).opening.now.get(&ask).map(|it| it.since)
}

/// `asks`: the questions in sight that no open window fits. Gives whether one began to mean another program.
pub fn look(nova: &mut Nova, asks: &HashMap<AskId, String>) -> Vec<AskId> {
    let it = &mut lending(nova).opening;
    it.read.retain(|id| asks.contains_key(id));
    let new = asks.keys().any(|id| !it.read.contains(id));
    let fits = asks.iter().filter(|(id, _)| !it.did.contains(id));
    let fits = fits.filter_map(|(id, words)| Some((*id, nova_windows::meant_program(&it.all, words)?.clone())));
    let fits: HashMap<_, _> = fits.collect();
    let turned = asks.keys().filter(|id| it.fits.get(id) != fits.get(id)).copied().collect();
    it.fits = fits;
    if new {
        it.read.extend(asks.keys());
        reads(nova);
    }
    turned
}

/// Reads what is on this computer, which takes a moment.
fn reads(nova: &mut Nova) {
    let post = nova.post();
    let come = move |all: Vec<Installed>| {
        post.send(move |n| {
            let it = lending(n);
            it.opening.all = all;
            // The question says it at the next look, which is now.
            it.fits_at = 0.0;
        });
    };
    #[cfg(test)]
    come(seen(nova).opening.pretend.clone());
    #[cfg(not(test))]
    std::thread::spawn(move || come(nova_windows::installed()));
}

/// The yes of the person. A window of it is the answer to the question.
pub fn starts(nova: &mut Nova, ask: AskId, to: ThingId, whole: bool) {
    let Some(it) = fits(nova, ask).cloned() else { return };
    let many = seen(nova).lent.iter().filter(|it| it.window().is_some()).count();
    if many >= nova_windows::MOST {
        return nova.tell(format!("{many} windows are lent already. Take one back first."));
    }
    let before = open(nova).iter().map(|it| it.id).collect();
    let (until, next) = (nova.clock + MOST, nova.clock + AGAIN);
    let since = nova.clock;
    let mine = &mut lending(nova).opening;
    mine.fits.remove(&ask);
    mine.did.insert(ask);
    let whole = whole && it.whole;
    mine.now.insert(ask, Now { it: it.clone(), to, whole, since, before, until, next, there: None });
    #[cfg(test)]
    lending(nova).did.push("starts");
    #[cfg(not(test))]
    {
        let post = nova.post();
        std::thread::spawn(move || {
            if let Err(why) = nova_windows::starts(&it) {
                post.send(move |n| {
                    if lending(n).opening.now.remove(&ask).is_some() {
                        n.tell(why);
                    }
                });
            }
        });
    }
}

fn is_of(window: &Open, it: &Installed) -> bool {
    if cfg!(test) { window.program == it.name } else { nova_windows::is_of(window.id, it) }
}

/// Gives when to look again.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let all: Vec<_> = seen(nova).opening.now.iter().map(|(ask, it)| (*ask, it.to, it.next)).collect();
    for (ask, to, next) in all {
        // Answered somewhere else, or taken back.
        if !nova.desk.questions(to).iter().any(|q| q.id == ask) {
            lending(nova).opening.now.remove(&ask);
        } else if nova.clock >= next {
            looks(nova, ask);
        }
    }
    seen(nova).opening.now.values().map(|it| it.next).reduce(f64::min)
}

fn looks(nova: &mut Nova, ask: AskId) {
    let all = open(nova);
    let clock = nova.clock;
    let Some(now) = lending(nova).opening.now.get_mut(&ask) else { return };
    now.next = clock + AGAIN;
    let mut new = all.iter().filter(|it| it.no.is_none() && !now.before.contains(&it.id) && is_of(it, &now.it));
    // The one that is watched stays it, also when others come to lie over it.
    let one = new.clone().find(|it| now.there.is_some_and(|(id, _)| id == it.id)).or_else(|| new.next());
    now.there = one.map(|it| (it.id, now.there.filter(|(id, _)| *id == it.id).map_or(clock, |(_, since)| since)));
    let late = clock >= now.until;
    let stays = now.there.is_some_and(|(_, since)| clock - since >= STAYS);
    let (to, whole) = (now.to, now.whole);
    match one {
        Some(it) if stays => {
            lending(nova).opening.now.remove(&ask);
            // Where only single windows are lent, that one is.
            lend_as(nova, it, to, Some(ask), whole && it.of.is_some());
        }
        None if late => {
            if let Some(now) = lending(nova).opening.now.remove(&ask) {
                nova.tell(format!("{} showed no window that Nova can lend. Open one yourself.", now.it.name));
            }
        }
        _ => {}
    }
}
