//! Somebody else is chosen while one is at work: who that is, who comes next, and the press that does not wait.

use crate::{Desk, Show, words};
use nova_model::{Act, Body, CallState, DoAccount, Pick, Sent, Thing, ThingId, of_account};

/// One of the two, as a person calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    /// Whose sign it has.
    pub agent: String,
    pub name: String,
    pub effort: String,
}

impl Speaker {
    /// "Opus 5.6 High".
    pub fn whole(&self) -> String {
        if self.effort.is_empty() { self.name.clone() } else { format!("{} {}", self.name, self.effort) }
    }
}

/// The one at work or at the limit of its plan, and the one that is chosen by now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    pub now: Speaker,
    pub next: Speaker,
    /// It is the same model, which is only to think more or less.
    pub same: bool,
    /// It has another account: what the person calls that of the one at work, and of the next.
    pub accounts: Option<(String, String)>,
    /// The person pressed, and the one at work comes to its end.
    pub goes: bool,
    /// A tool still runs, and that comes to its end first.
    pub waits: bool,
}

impl Desk {
    pub fn speaker(&self, thing: ThingId, pick: &Pick) -> Speaker {
        let (agent, account) = of_account(&pick.agent);
        let (name, effort) = self.pick_name(thing, &Pick { agent: agent.into(), ..pick.clone() });
        // Its account has a word only where there are several.
        let of = self
            .host_of(thing.0)
            .and_then(|h| self.accounts(h, agent))
            .filter(|it| it.several())
            .and_then(|it| it.get(account));
        let name = of.map_or_else(|| name.clone(), |of| format!("{name}, {}", of.name));
        Speaker { agent: agent.into(), name, effort }
    }

    /// The account that the one at work or at its limit has and the one that the next turn gets, when it is the same agent with another one.
    fn accounts_of(&self, thing: ThingId) -> Option<(String, String)> {
        let it = self.thing(thing).filter(|it| it.busy() || it.limit.is_some())?;
        let at_it = it.at_it.as_ref()?;
        // A helper has that of whoever started it.
        if it.from.is_some() || self.pick_of(thing)?.agent != at_it.agent {
            return None;
        }
        let now =
            it.account.as_deref().map(of_account).filter(|(agent, _)| *agent == at_it.agent).map_or("", |it| it.1);
        let all = self.accounts(self.host_of(thing.0)?, &at_it.agent)?;
        (now != all.uses).then(|| Some((all.get(now)?.name.clone(), all.get(&all.uses)?.name.clone()))).flatten()
    }

    /// Nothing while the one at work is also the one that is chosen.
    pub fn swap(&self, thing: ThingId) -> Option<Swap> {
        let at_it = self.thing(thing).filter(|it| it.busy() || it.limit.is_some())?.at_it.as_ref()?;
        let accounts = self.accounts_of(thing);
        let next = self.pick_of(thing).filter(|next| next != at_it || accounts.is_some())?;
        let same = (&at_it.agent, &at_it.model) == (&next.agent, &next.model);
        Some(Swap {
            now: self.speaker(thing, at_it),
            next: self.speaker(thing, &next),
            same,
            accounts,
            goes: self.hands_over(thing),
            waits: self.hands_over(thing) && self.a_tool_runs(thing),
        })
    }

    /// The one before has ended, and the program of this one starts.
    pub(crate) fn begins_for(&self, it: &Thing) -> Option<Pick> {
        (it.busy() && it.at_it.is_none() && self.hands_over(it.id)).then(|| self.pick_of(it.id))?
    }

    /// Somebody else was told to go on with what is at work here.
    fn hands_over(&self, thing: ThingId) -> bool {
        let waits = |body: &Body| matches!(body, Body::Said(it) if it.sent == Sent::Waiting && it.takes_over(thing));
        self.chat(thing).is_some_and(|chat| chat.newest().any(|it| waits(&it.body)))
            || self.slips.get(&thing.0).is_some_and(|slip| slip.waits().any(|it| matches!(it.act, Act::Switch { .. })))
    }

    fn a_tool_runs(&self, thing: ThingId) -> bool {
        let runs = |body: &Body| matches!(body, Body::Call(it) if it.state == CallState::Running && !it.behind);
        self.chat(thing).is_some_and(|chat| chat.newest().any(|it| runs(&it.body)))
    }

    /// "Switch now": the one that is chosen goes on with the same task, without a word of the person.
    pub fn switch_now(&mut self, thing: ThingId) {
        let Some(pick) = self.pick_of(thing).filter(|_| self.swap(thing).is_some_and(|it| !it.goes)) else { return };
        if self.only_now(thing) {
            let slip = self.slip(thing);
            slip.pick = None;
            slip.picked = false;
            self.act(thing.0, Act::Switch { thing, pick });
            self.show(Show::Box(thing));
        }
    }

    /// The person chose another account at the limit of this session, or because that one has no plan: its task goes on.
    pub fn goes_on_with_account(&mut self, thing: ThingId) {
        if let Some(pick) = self
            .pick_of(thing)
            .filter(|_| self.thing(thing).is_some_and(|it| it.limit.is_some()) || self.no_plan_at(thing).is_some())
            && self.starts_here(thing)
        {
            self.act(thing.0, Act::Switch { thing, pick });
            self.show(Show::Box(thing));
        }
    }

    /// The person gave what stands at a limit to another agent: it goes there at once, with the talk.
    pub fn gives_to(&mut self, thing: ThingId, pick: Pick) {
        if self.thing(thing).is_some_and(|it| it.limit.is_some()) && self.only_now(thing) {
            let slip = self.slip(thing);
            slip.pick = None;
            slip.picked = false;
            self.has_used(thing, &pick);
            self.act(thing.0, Act::Switch { thing, pick });
            self.show(Show::Box(thing));
        }
    }

    /// The one at work is to stay: all that was for another one is for this one again.
    pub fn stay(&mut self, thing: ThingId) {
        if self.accounts_of(thing).is_some()
            && let (Some(h), Some(it)) = (self.host_of(thing.0), self.thing(thing))
            && let Some(agent) = it.at_it.as_ref().map(|it| it.agent.clone())
        {
            let account = it.account.as_deref().map_or("", |it| of_account(it).1).to_owned();
            self.do_account(h, DoAccount::Use { agent, account });
        }
        if let Some(pick) = self.thing(thing).and_then(|it| it.at_it.clone()) {
            self.pick(thing, pick);
            self.show(Show::Box(thing));
        }
    }

    /// The one at work was chosen again. Its computer has to know when something waits there for another one.
    pub(crate) fn stays(&mut self, thing: ThingId, pick: &Pick) {
        let at_it = self.thing(thing).is_some_and(|it| it.busy() && it.at_it.as_ref() == Some(pick));
        let other = |body: &Body| matches!(body, Body::Said(it) if it.sent == Sent::Waiting && it.pick.as_ref().is_some_and(|it| it != pick));
        if at_it && self.chat(thing).is_some_and(|chat| chat.newest().any(|it| other(&it.body))) {
            self.act(thing.0, Act::Pick { id: thing, pick: pick.clone() });
        }
    }

    /// Who answers a message that waits, when that is not the one at work.
    pub(crate) fn answers_next(&self, thing: ThingId, pick: &Pick) -> Option<String> {
        let at_it = self.thing(thing)?.at_it.as_ref().filter(|it| *it != pick)?;
        let it = self.speaker(thing, pick);
        // Of the same model one has to hear what is other.
        let same = (&at_it.agent, &at_it.model) == (&pick.agent, &pick.model);
        Some(words::answers_next(&if same { it.whole() } else { it.name }))
    }
}
