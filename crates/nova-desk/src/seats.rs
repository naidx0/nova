//! What is known of everyone's plan, who is set up besides, and who could be.

use crate::{
    Desk, Reach,
    connected::here,
    known::{known, signs_in},
    usage::{Extra, Limit, Other, Plan},
};
use nova_model::{
    Account, AgentInfo, Ms, account_key,
    health::{Is, Part},
};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

/// A plan with its limits, as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub agent: String,
    /// The same with the account.
    pub key: String,
    /// The same once more with the computer, where two of them have another plan each. No two have one.
    pub id: String,
    pub name: String,
    /// The account, where there are several, the plan, and the computer where one has to tell them apart: "Work, Max".
    pub about: String,
    pub limits: Vec<Limit>,
    pub extras: Vec<Extra>,
    /// The plans of other makers that its program is signed in with.
    pub others: Vec<Other>,
    /// Why it did not say anything newer, in its own words.
    pub no: String,
    /// When its numbers were said.
    pub said: Ms,
    /// Its maker is being asked for them now.
    pub asks: bool,
    /// Where it is changed: this computer, when it has it.
    pub at: usize,
    /// It is the one in use of several accounts, and there this can be changed.
    pub switches: Option<(usize, String)>,
    /// It is another one of several accounts, and one press lets the next message go to it: where, and which one.
    pub takes: Option<(usize, Account)>,
}

/// One press, and somebody more can answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub agent: String,
    pub key: String,
    pub name: String,
    /// The account, where there are several.
    pub about: String,
    pub at: usize,
    pub does: Joins,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joins {
    /// It is set up. With the command, and with the account when it has some.
    SignsIn(Option<Account>, String),
    /// The command of its vendor brings it to this computer.
    Installs(String),
    /// It was taken out of Nova, and its program is still here.
    Back,
}

/// Somebody is signed in to it, and it says no limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    pub key: String,
    pub name: String,
    /// The same with the account, where there are several: "Claude Code, Work".
    pub says: String,
    pub at: usize,
}

/// All of them, as the page on usage has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seats {
    /// Whose limits are known.
    pub plans: Vec<Seat>,
    /// All others that somebody is signed in to, each name once.
    pub besides: Vec<Beside>,
    /// Who can be signed in or installed, on this computer.
    pub joins: Vec<Join>,
}

fn about(all: impl IntoIterator<Item = Option<String>>) -> String {
    all.into_iter().flatten().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ")
}

impl Desk {
    /// The plans of one maker stand together. Their numbers change while one looks, and no card changes its place for that:
    /// only a maker with a limit that is nearly reached comes before the others. Of the rest comes first what was used most.
    pub fn seats(&self) -> Seats {
        let own: Vec<_> = (0..self.hosts.len()).filter(|h| self.counts(*h)).collect();
        let mut tokens = HashMap::<&str, u64>::new();
        for (it, _) in own.iter().flat_map(|h| self.spent_at(*h)) {
            *tokens.entry(&it.agent).or_default() += it.tokens + it.cached;
        }
        let mut plans: Vec<_> =
            self.limits_of(true).into_iter().filter(|it| self.still_has(it)).map(|it| self.seat(it)).collect();
        let nearly: HashSet<_> =
            plans.iter().filter(|it| it.limits.iter().any(|it| it.nearly)).map(|it| it.agent.clone()).collect();
        plans.sort_by_cached_key(|it| (!nearly.contains(&it.agent), it.agent.clone(), it.key.clone()));

        let local = here(self);
        let (mut besides, mut joins) = (vec![], vec![]);
        for h in &own {
            let there = |it: &&AgentInfo| {
                it.version.is_some() && ![Some(*h), local].into_iter().flatten().any(|h| self.is_out(h, &it.name))
            };
            for info in self.hosts[*h].agents.iter().filter(there) {
                // One of each maker is enough, and that is the account that the next message goes to.
                let key = self.in_use(*h, &info.name);
                let account = info.accounts.as_ref().and_then(|it| it.get(&it.uses));
                let called = info.accounts.as_ref().and_then(|it| it.called(&it.uses)).unwrap_or_default().to_owned();
                let used = tokens.get(&*key).copied().unwrap_or_default();
                let known = plans.iter().any(|it| it.key == key);
                match account.map_or(info.signed_in, |it| it.signed_in) {
                    // It answers with the plans of others, and needs none of its own.
                    Some(false) if plans.iter().any(|it| it.key == key && it.no.is_empty() && it.limits.is_empty()) => {
                    }
                    Some(false) if Some(*h) == local => {
                        joins.push((used, self.signs(*h, info, account, key, called)));
                    }
                    Some(false) => {}
                    _ if known => {}
                    _ => {
                        let name = self.maker(&info.name);
                        let says = about([Some(name.clone()), Some(called)]);
                        // Beside "Install" nobody knew why it stands there.
                        let on = local.filter(|local| local != h).map(|_| format!(" on {}", self.nick(*h)));
                        besides.push((
                            used,
                            says.clone(),
                            Beside { key, name, says: says + &on.unwrap_or_default(), at: *h },
                        ));
                    }
                }
            }
        }
        // Of two computers it is this one, where more can be done about it.
        besides.sort_by_key(|it| (Reverse(it.0), Some(it.2.at) != local));
        joins.sort_by_key(|it| Reverse(it.0));
        let mut names = HashSet::new();
        besides.retain(|it| names.insert(it.1.clone()));
        let mut joins: Vec<_> = joins.into_iter().map(|it| it.1).collect();
        joins.extend(local.into_iter().flat_map(|h| self.could_come(h)));
        Seats { plans, besides: besides.into_iter().map(|it| it.2).collect(), joins }
    }

    /// How this one is there, as it was said last: a check of it alone comes before the list of all is there again.
    fn is_now(&self, h: usize, info: &AgentInfo) -> Is {
        self.health(h, &Part::Agent(info.name.clone())).map_or(info.is(), |(_, it)| it.is)
    }

    /// What was heard of one that is gone since is of nobody. A computer that has not said who is there takes nobody out.
    fn still_has(&self, it: &Plan) -> bool {
        it.hosts.iter().any(|h| {
            let info = self.hosts[*h].agents.iter().find(|info| info.name == it.agent);
            info.is_none_or(|it| self.is_now(*h, it) != Is::Missing)
        })
    }

    fn seat(&self, mut it: Plan) -> Seat {
        let mut uses = Some(it.uses.join(" and ")).filter(|it| !it.is_empty()).map(|it| format!("Uses {it}"));
        // It has something of its own too, so that stands under it.
        if !(it.limits.is_empty() && it.extras.is_empty() && it.others.is_empty()) {
            uses.take().into_iter().for_each(|name| it.others.insert(0, Other { name, ..Other::default() }));
        }
        Seat {
            id: if it.computer.is_some() { format!("{}-{}", it.key, it.hosts[0]) } else { it.key.clone() },
            about: about([it.account, Some(it.plan), it.computer.map(|on| format!("on {on}")), uses]),
            limits: it.limits,
            extras: it.extras,
            others: it.others,
            no: it.no,
            said: it.at,
            asks: it.hosts.iter().any(|h| self.asks_plans(*h)),
            at: here(self).filter(|h| it.hosts.contains(h)).unwrap_or(it.hosts[0]),
            switches: self.switches(&it.hosts, &it.key),
            takes: self.can_use(&it.hosts, &it.key),
            agent: it.agent,
            key: it.key,
            name: it.name,
        }
    }

    fn signs(&self, h: usize, info: &AgentInfo, account: Option<&Account>, key: String, about: String) -> Join {
        let does = match account {
            Some(it) if !it.sign_in.is_empty() => Joins::SignsIn(Some(it.clone()), it.sign_in.clone()),
            _ => Joins::SignsIn(None, signs_in(info)),
        };
        Join { agent: info.name.clone(), key, name: self.maker(&info.name), about, at: h, does }
    }

    /// Those that Nova can bring here and that are not, and those that were taken out. Nobody is offered before this computer
    /// said who is there.
    fn could_come(&self, h: usize) -> Vec<Join> {
        let there = self.agents_at(h).filter(|_| self.hosts[h].reach == Reach::Here).unwrap_or_default();
        let one = |info: &AgentInfo| {
            let does = match self.is_now(h, info) {
                _ if self.is_out(h, &info.name) => Joins::Back,
                Is::Missing => Joins::Installs(known(&info.name)?.installs()),
                _ => return None,
            };
            let (agent, name) = (info.name.clone(), self.maker(&info.name));
            Some(Join { key: account_key(&agent, ""), agent, name, about: String::new(), at: h, does })
        };
        there.iter().filter_map(one).collect()
    }
}
