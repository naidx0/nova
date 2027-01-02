//! What a screen may offer. It is read from what the program of an agent says that it can (`Can`), and never from its name.

use crate::{Desk, words};
use nova_model::{AgentInfo, Can, ThingId};

/// An engine from before this was told says of nobody that they can. Then everything is offered, as it was.
fn told(all: &[AgentInfo]) -> bool {
    all.iter().any(|it| it.can.holds_asks || it.can.holds_reads)
}

fn works(it: &&AgentInfo) -> bool {
    it.version.is_some() && it.signed_in != Some(false)
}

impl Desk {
    /// What the program can do that answers here. Nothing: nobody has said so yet.
    pub fn able(&self, thing: ThingId) -> Option<Can> {
        let pick = self.pick_of(thing)?;
        let all = self.agents(thing).filter(|all| told(all))?;
        all.iter().find(|it| it.name == pick.agent).map(|it| it.can)
    }

    /// Its agent can say what it would call this.
    pub fn finds_a_name(&self, thing: ThingId) -> bool {
        self.able(thing).is_none_or(|it| it.names)
    }

    /// Its agent works also with others in the room: it keeps to its folder, and tells nothing that is only the person's.
    pub fn works_with_others(&self, thing: ThingId) -> bool {
        // An engine from before said the same of both.
        let told = self.agents(thing).is_some_and(|all| all.iter().any(|it| it.can.rooms));
        self.able(thing).is_none_or(|it| if told { it.rooms } else { it.alone })
    }

    /// Why it does not, where another account of it would.
    pub fn tells_own(&self, thing: ThingId) -> Option<&AgentInfo> {
        let pick = self.pick_of(thing).filter(|_| !self.works_with_others(thing))?;
        self.agents(thing)?.iter().find(|it| it.name == pick.agent && it.can.alone)
    }

    /// Whether something can happen by itself: one agent on Nova's computer asks before it leaves
    /// its folder.
    pub fn works_alone(&self) -> bool {
        let Some(all) = self.nova().and_then(|nova| self.agents(nova)).filter(|all| told(all)) else { return true };
        all.iter().filter(works).any(|it| it.can.alone)
    }

    /// Whose plan it counts toward when the box offers what to say next: of those agents that say it themselves.
    pub fn say_next(&self) -> Vec<&str> {
        let all = self.hosts.iter().flat_map(|it| &it.agents).filter(works).filter(|it| it.can.offers);
        let mut all: Vec<_> = all.map(|it| &*it.label).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Who would not answer on this computer as it is set, for whoever sets it.
    pub fn would_not_answer(&self, at: usize) -> Option<String> {
        let all = self.agents_at(at)?.iter().filter(works);
        let all: Vec<_> = all.filter(|it| self.unheld(at, &it.name).is_some()).map(|it| it.label.clone()).collect();
        (!all.is_empty()).then(|| format!("{} can't work with this setting.", words::and(all)))
    }
}
