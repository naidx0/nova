//! One key goes to the session that has waited longest for the person, from there to the next one, and at the end back to
//! where they were. It never goes on by itself.

use std::collections::HashSet;

use nova_model::{Ms, ThingId, plans::Plan};

use crate::{Desk, Need, View};

/// The key led to this one, and there the person was before.
pub(crate) struct Led {
    at: ThingId,
    back: View,
}

/// What the key does now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leads {
    /// To the next one of so many that wait.
    On(usize),
    /// Back to where the person was, by its name.
    Back(String),
}

impl Desk {
    /// The sessions that wait for the person, the one that has waited longest first.
    fn wait_longest(&self) -> Vec<ThingId> {
        let since = |need: &Need| -> Option<(Ms, ThingId)> {
            Some(match *need {
                Need::Asks(id) => (self.open_asks(id).next().map_or(self.thing(id)?.touched, |(at, _)| at), id),
                Need::Waits(id) => (self.is_changed_until(self.thing(id)?)?, id),
                _ => return None,
            })
        };
        let mut all: Vec<_> = self.needs().iter().filter_map(since).collect();
        all.sort_unstable();
        // Nobody asks at a plan that stands still at a step that stopped, so it comes after all who do.
        let still = |it: &Plan| {
            let thing = self.thing(it.thing).filter(|it| !it.settled && !it.busy())?;
            (!self.is_guest(it.thing) && !self.again_all(it).is_empty()).then_some((thing.touched, it.thing))
        };
        let mut stands: Vec<_> = self.all::<Plan>().filter_map(|(it, _)| still(it)).collect();
        stands.sort_unstable();
        all.extend(stands);
        let mut seen = HashSet::new();
        all.into_iter().map(|it| it.1).filter(|id| seen.insert(*id)).collect()
    }

    /// Where the key goes, and how many wait besides what is in front. None of them: it goes back.
    fn leads_to(&self) -> Option<(View, usize)> {
        let front = self.places.in_front();
        let here = |id: &ThingId| front.contains(&View::Thing(*id));
        let led = self.led.as_ref().filter(|it| here(&it.at));
        let back = led.map(|it| it.back).filter(|it| match *it {
            View::Thing(id) => self.thing(id).is_some(),
            View::New(_) => self.places.tab_of(*it).is_some(),
            _ => true,
        });
        let mut all = self.wait_longest();
        all.retain(|id| back != Some(View::Thing(*id)));
        // One that was left without an answer stays for the next round.
        let from = led.and_then(|_| all.iter().position(here)).map_or(0, |at| at + 1);
        let others = all.iter().filter(|id| !here(id)).count();
        let next = |from: usize| all[from..].iter().find(|id| !here(id)).map(|id| (View::Thing(*id), others));
        next(from).or_else(|| back.map(|it| (it, 0))).or_else(|| next(0))
    }

    /// What the key does now, when it does anything.
    pub fn key_leads(&self) -> Option<Leads> {
        let (to, others) = self.leads_to()?;
        Some(if others > 0 { Leads::On(others) } else { Leads::Back(self.look(to).name.into()) })
    }

    pub(crate) fn go_on_waiting(&mut self) {
        let Some((to, others)) = self.leads_to() else { return };
        let front = self.places.in_front();
        let led = self.led.take().filter(|it| front.contains(&View::Thing(it.at)));
        match to {
            View::Thing(at) if others > 0 => {
                self.led = Some(Led { at, back: led.map_or_else(|| self.front(), |it| it.back) });
                self.visit(to);
            }
            _ => self.go(to),
        }
    }
}
