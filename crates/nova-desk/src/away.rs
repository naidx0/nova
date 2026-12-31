//! What Nova did while nobody looked. Whoever comes back to its talk has it on top of that, in a few lines.

use crate::{Desk, Out, Show, View, words};
use nova_model::{Ms, Stands, begins_large, plain_line, routines::Came};
use std::cmp::Reverse;

/// Who looked away for less has not been away.
const AWAY: Ms = 10 * 60_000;
/// So often it is written down that somebody looks.
const MINUTE: Ms = 60_000;
const LINES: usize = 3;

/// One thing that Nova did, or that waits.
#[derive(Clone, Debug, PartialEq)]
pub struct Back {
    pub what: String,
    pub came: String,
    /// Where the result is. Nothing: in Nova's talk.
    pub to: Option<View>,
    pub waits: bool,
}

impl Desk {
    /// With each press and key, and when the window comes to the front: whoever sits there may have Nova's talk before them.
    /// A window that is only open says nothing about that.
    pub fn somebody_is_here(&mut self) {
        self.uses_what_is_seen();
        self.hands_are_here();
        let Some(nova) = self.nova().filter(|it| self.focus && self.in_sight().contains(&View::Thing(*it))) else {
            return;
        };
        let since = self.looked.max(self.taste.nova_seen);
        self.looked = self.now;
        if self.now - self.taste.nova_seen >= MINUTE {
            self.taste.nova_seen = self.now;
            self.stale = true;
        }
        if since > 0 && self.now - since >= AWAY {
            self.back = Some((since, self.now));
            self.outs.push(Out::Show(Show::Box(nova)));
        }
    }

    /// What was done in that time and what waits since then, first what waits, and how much more there is.
    pub fn back(&self) -> (Vec<Back>, usize) {
        let Some((from, until)) = self.back else { return (vec![], 0) };
        let mut all = vec![];
        for it in self.all::<nova_model::Errand>().map(|it| it.0).filter(|it| (from..=until).contains(&it.touched)) {
            let (came, waits) = match &it.state {
                Stands::Done(came) => (came.clone(), false),
                Stands::GaveUp(why) => (format!("Not done. {}", begins_large(why)), false),
                Stands::Waits(why) => (why.clone(), true),
                Stands::AtIt => continue,
            };
            all.push((it.touched, Back { what: begins_large(&it.what), came, to: it.thing.map(View::Thing), waits }));
        }
        for it in self.routines() {
            // Of one that ran several times the last counts.
            let run = it.runs.iter().find(|run| (from..=until).contains(&run.at) && run.came != Came::Runs);
            let Some(run) = run.filter(|run| !matches!(&run.came, Came::Done(said) if said.is_empty())) else {
                continue;
            };
            let came = match &run.came {
                Came::Done(said) => plain_line(said),
                other => words::came(other),
            };
            all.push((run.at, Back { what: it.called(), came, to: run.thing.map(View::Thing), waits: false }));
        }
        all.sort_by_key(|(at, it)| (!it.waits, Reverse(*at)));
        let more = all.len().saturating_sub(LINES);
        (all.into_iter().take(LINES).map(|it| it.1).collect(), more)
    }

    /// The person has read it.
    pub fn back_read(&mut self) {
        if self.back.take().is_some() {
            self.outs.extend(self.nova().map(|nova| Out::Show(Show::Box(nova))));
        }
    }
}
