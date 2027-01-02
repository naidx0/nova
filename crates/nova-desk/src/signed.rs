//! Where the person is signed in, on all of their computers: agents, GitHub, services, mailboxes and websites, each of them
//! once. Every computer says it of itself.
//!
//! What they sign out of is a word, see `nova_model::SignOut`. The engine of this computer keeps it, and from there each other
//! one gets what it lacks as soon as it is met. So it also comes to one that is off now.

use crate::{
    Asked, Desk, Show, Slip,
    connected::here,
    known, services, words,
    works::{self, Same},
};
use nova_model::{
    Account, Act, AgentInfo, Get, HostId, Ms, OutOf, Server, ServerId, SignOut, Signed, SignedSite, account_key,
    health::{Is, Part},
    of_account,
    servers::{Login, NO_KEY, NO_PASSWORD, WANTS_KEY, Works},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// When a computer does what it has still to do, said of one and of several.
const WHEN: [[&str; 2]; 4] = [
    [" when it's back online", " when they're back online"],
    [" after its update", " after their update"],
    [" when its work is done", " when their work is done"],
    ["", ""],
];

/// What one can be signed in to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum What {
    /// Whatever it is.
    All,
    /// With all of its accounts on each computer, so only for a press that says so.
    Agent(String),
    /// The one account that a press was about, see `Desk::account_at`. Never in the list.
    Account(String, One),
    /// One of the plans that an agent works with, as `OutOf::Plan` has it. Never in the list.
    Plan(String, String),
    GitHub,
    /// As it is called on this computer, else on the first that has it.
    Server(ServerId),
    /// See `nova_model::site_of`.
    Site(String),
}

/// Which account of an agent it is, in what other computers can know of it too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct One {
    /// The exact account on the computer where the person pressed it. Names are only for finding it elsewhere.
    here: Option<(HostId, String)>,
    /// Whose it is, see `nova_model::health::Used::of`.
    mark: Option<u16>,
    /// What the person calls it.
    name: Option<String>,
    /// Its agent has no other one there.
    only: bool,
}

impl One {
    /// Whose they are says most, then how the person calls them. Where that is not known of both, each has to be the only one.
    fn is(&self, it: &Self) -> bool {
        match (self.mark, it.mark, &self.name, &it.name) {
            (Some(one), Some(other), ..) => one == other,
            (.., Some(one), Some(other)) => one == other,
            _ => self.only && it.only,
        }
    }
}

/// An account on one computer.
struct There {
    /// As `account_key` writes it.
    key: String,
    one: One,
    signed_in: Option<bool>,
    /// Its maker has a command that signs out of it.
    can: bool,
}

/// How it stands on one computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    In,
    /// The person signed out of it there, and that computer does so as soon as it can.
    Leaves,
    Out,
    /// It is not there.
    Lacks,
    /// That computer did not say it. An older Nova cannot.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub what: What,
    /// As people call it.
    pub name: String,
    /// Who one is there, where Nova knows it: a mailbox by its address, an agent by what the person calls its accounts.
    pub whom: String,
    /// Where one signs in to a website.
    pub address: Option<String>,
    /// On each of `Signs::on`.
    pub how: Vec<How>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    /// The computers of the person, this one first.
    pub on: Vec<usize>,
    pub lines: Vec<Line>,
}

/// What one computer has still to sign out of.
#[derive(Default)]
struct Leaves<'a> {
    /// Of whatever there is. Once it has heard that, only its websites can still wait.
    all: bool,
    sites: HashMap<&'a str, Ms>,
    every_site: Option<Ms>,
    servers: HashSet<ServerId>,
    accounts: HashSet<&'a str>,
    github: bool,
}

impl<'a> Leaves<'a> {
    fn new(d: &Desk, h: usize, outs: &'a [SignOut]) -> Self {
        let (mut it, host) = (Self::default(), &d.hosts[h]);
        for out in outs.iter().filter(|out| Some(out.on) == host.id && out.waits()) {
            match &out.of {
                OutOf::All => {
                    it.every_site = Some(out.at);
                    it.all = host.signed.as_ref().is_none_or(|signed| !signed.outs.contains(out));
                }
                OutOf::Site(site) => _ = it.sites.insert(site, out.at),
                OutOf::Service(id) => _ = it.servers.insert(*id),
                OutOf::Account(key) => _ = it.accounts.insert(key),
                OutOf::Github => it.github = true,
                // No line has one plan alone.
                OutOf::Plan(..) | OutOf::Unknown(_) => {}
            }
        }
        it
    }

    /// Of somebody who is in there.
    fn of(&self, leaves: bool) -> How {
        if leaves || self.all { How::Leaves } else { How::In }
    }

    fn site(&self, had: Option<&SignedSite>) -> How {
        let Some(had) = had.filter(|it| it.on) else { return How::Out };
        let said = self.sites.get(&*had.site).copied().max(self.every_site);
        // Who signed in after that stays.
        if said.is_some_and(|at| at >= had.at) { How::Leaves } else { How::In }
    }
}

/// With several accounts somebody is in as soon as one of them is.
fn of_agent(it: &AgentInfo) -> How {
    if it.out || it.version.is_none() {
        return How::Lacks;
    }
    let accounts = it.accounts.iter().flat_map(|it| &it.all).map(|it| it.signed_in);
    let all: Vec<_> = accounts.chain([it.signed_in]).collect();
    let says = |is| all.contains(&is);
    if says(Some(true)) {
        How::In
    } else if says(None) {
        How::Unknown
    } else {
        How::Out
    }
}

/// Nothing: it works without a sign-in and without a key.
fn of_server(it: &Server) -> Option<How> {
    let lacks = |why: &str| why == WANTS_KEY || why == NO_PASSWORD || why.ends_with(NO_KEY);
    Some(match (it.login, &it.works) {
        // The browser asks for a wider right, and what they had goes on.
        (Some(Login::Waiting), _) if it.apart => How::In,
        (Some(Login::Saved), _) => How::In,
        (Some(_), _) => How::Out,
        (None, Works::No(why)) if lacks(why) => How::Out,
        (None, _) if it.keys.is_empty() => return None,
        (None, _) => How::In,
    })
}

fn of_github(d: &Desk, h: usize) -> How {
    match d.health(h, &Part::Github).map(|it| it.1.is) {
        Some(Is::Good | Is::Old) => How::In,
        Some(Is::SignedOut) => How::Out,
        Some(Is::Missing | Is::Unused) => How::Lacks,
        // What it said the last time.
        _ => d.hosts[h].github.map_or(How::Unknown, |is| if is { How::In } else { How::Out }),
    }
}

fn named(it: &Server) -> &str {
    it.reach.mailbox().or(services::known(it).map(|it| it.name)).unwrap_or(&it.name)
}

/// This computer first, and no room of somebody else.
pub fn own(d: &Desk) -> Vec<usize> {
    here(d).into_iter().chain(works::others(d)).collect()
}

pub fn signs(d: &Desk) -> Signs {
    let (on, outs) = (own(d), d.outs());
    let leaves: Vec<_> = on.iter().map(|h| Leaves::new(d, *h, &outs)).collect();
    let each = || on.iter().zip(&leaves);
    let mut lines = vec![];
    // It is worth a line when somebody can sign in or out of it somewhere.
    let mut add = |what, name: &str, whom: String, how: Vec<How>| {
        if how.iter().any(|it| matches!(it, How::In | How::Leaves | How::Out)) {
            lines.push(Line { what, name: name.into(), whom, address: None, how });
        }
    };
    let mut known = HashSet::new();
    for it in on.iter().filter_map(|h| d.agents_at(*h)).flatten().filter(|it| known.insert(&*it.name)) {
        let of = |h: &usize| d.agents_at(*h)?.iter().find(|one| one.name == it.name);
        let how = |(h, leaves): (&usize, &Leaves)| match of(h).map(of_agent) {
            Some(How::In) => leaves.of(leaves.accounts.iter().any(|key| of_account(key).0 == it.name)),
            Some(how) => how,
            None if d.agents_at(*h).is_some() => How::Lacks,
            None => How::Unknown,
        };
        let mut whom: Vec<&str> = vec![];
        for all in on.iter().filter_map(of).filter_map(|it| it.accounts.as_ref()) {
            let called = all.all.iter().filter_map(|it| all.called(&it.id));
            called.for_each(|name| {
                if !whom.contains(&name) {
                    whom.push(name)
                }
            });
        }
        add(What::Agent(it.name.clone()), &it.label, whom.join(", "), each().map(how).collect());
    }
    let github = |(h, leaves): (&usize, &Leaves)| match of_github(d, *h) {
        How::In => leaves.of(leaves.github),
        how => how,
    };
    add(What::GitHub, "GitHub", String::new(), each().map(github).collect());
    let same = Same::new(d);
    let mut services: Vec<_> = d.servers().into_iter().filter(|it| same.first(it.id) == Some(it.id)).collect();
    services.sort_by_cached_key(|it| (it.reach.mailbox().is_some(), named(it).to_lowercase()));
    for it in services {
        let how = |(h, leaves): (&usize, &Leaves)| {
            let there = same.on(it.id, *h).filter_map(|id| Some((id, of_server(d.server(id)?)?)));
            let there: Vec<_> = there.collect();
            match there.iter().find(|it| it.1 == How::In) {
                Some((id, _)) => leaves.of(leaves.servers.contains(id)),
                None if there.is_empty() && !d.hosts[*h].known() => How::Unknown,
                None => there.first().map_or(How::Lacks, |it| it.1),
            }
        };
        let how = each().map(how).collect();
        match it.reach.mailbox() {
            Some(address) => add(What::Server(it.id), "Mail", address.into(), how),
            None => add(What::Server(it.id), named(it), String::new(), how),
        }
    }
    let sites = |h: &usize| d.hosts[*h].signed.as_ref().map(|it| it.sites.iter().map(|it| (&*it.site, it)).collect());
    let sites: Vec<Option<HashMap<&str, &SignedSite>>> = on.iter().map(sites).collect();
    let names: BTreeSet<&str> = sites.iter().flatten().flat_map(|it| it.keys().copied()).collect();
    for name in names {
        let had: Vec<_> = sites.iter().map(|it| it.as_ref().map(|it| it.get(name).copied())).collect();
        let how = had.iter().zip(&leaves).map(|(had, leaves)| had.map_or(How::Unknown, |had| leaves.site(had)));
        let how: Vec<_> = how.collect();
        // Where one was once is nothing to see.
        if how.iter().any(|it| matches!(it, How::In | How::Leaves)) {
            let address = had.iter().flatten().flatten().find(|it| it.on).map(|it| it.address.clone());
            lines.push(Line { what: What::Site(name.into()), name: name.into(), whom: String::new(), address, how });
        }
    }
    Signs { on, lines }
}

/// What is on its way to one computer.
fn told(slip: &Slip) -> impl Iterator<Item = &SignOut> {
    slip.waits().filter_map(|it| if let Act::SignOuts(all) = &it.act { Some(all) } else { None }).flatten()
}

impl Desk {
    /// Each word that a computer of the person keeps, also those that are still on their way to one.
    fn said(&self) -> impl Iterator<Item = &SignOut> {
        let kept =
            self.hosts.iter().filter(|it| !it.room()).filter_map(|it| it.signed.as_ref()).flat_map(|it| &it.outs);
        kept.chain(self.slips.values().flat_map(told))
    }

    /// Those that count.
    fn outs(&self) -> Vec<SignOut> {
        SignOut::last(self.said().cloned())
    }

    /// What this is called on that computer, and since when somebody is in there as far as it says so.
    fn called_there(&self, what: &What, h: usize) -> Vec<(OutOf, Ms)> {
        match what {
            What::All => vec![(OutOf::All, 0)],
            What::GitHub => vec![(OutOf::Github, 0)],
            What::Agent(_) if !self.can_sign_out(what, h) => vec![],
            What::Agent(name) => {
                let accounts = self.accounts(h, name).map(|it| it.all.iter().map(|it| &*it.id).collect());
                let accounts: Vec<&str> = accounts.unwrap_or_else(|| vec![""]);
                accounts.into_iter().map(|id| (OutOf::Account(account_key(name, id)), 0)).collect()
            }
            What::Account(agent, one) => {
                self.its(h, agent, one).into_iter().map(|it| (OutOf::Account(it.key), 0)).collect()
            }
            What::Plan(agent, plan) => {
                let all = self.agents_at(h).into_iter().flatten();
                let all = all.filter(|it| it.name == *agent && known::has_signed_in(it, plan));
                all.map(|_| (OutOf::Plan(agent.clone(), plan.clone()), 0)).collect()
            }
            What::Server(id) => Same::new(self).on(*id, h).map(|id| (OutOf::Service(id), 0)).collect(),
            What::Site(name) => {
                let sites = self.hosts[h].signed.iter().flat_map(|it| &it.sites);
                let since = sites.filter(|it| it.site == *name).map(|it| it.at).max();
                vec![(OutOf::Site(name.clone()), since.unwrap_or_default())]
            }
        }
    }

    /// Nobody but its maker signs out of an agent's program, and not each has a command for it.
    pub fn can_sign_out(&self, what: &What, h: usize) -> bool {
        match what {
            What::Agent(name) => self.agents_at(h).into_iter().flatten().any(|it| it.name == *name && it.can.signs_out),
            What::Account(..) => !self.called_there(what, h).is_empty(),
            _ => true,
        }
    }

    /// The accounts of an agent on that computer.
    fn ones(&self, h: usize, agent: &str) -> Vec<There> {
        let mut all = self.agents_at(h).into_iter().flatten();
        let Some(it) = all.find(|it| it.name == agent && it.version.is_some() && !it.out) else { return vec![] };
        let there = |id: &str, name: Option<&str>, only, signed_in, can| {
            let key = account_key(agent, id);
            let mark = self.hosts[h].plans.iter().find(|it| it.agent == key).and_then(|it| it.of);
            let here = self.hosts[h].id.map(|host| (host, key.clone()));
            There { key, one: One { here, mark, name: name.map(Into::into), only }, signed_in, can }
        };
        let Some(all) = &it.accounts else { return vec![there("", None, true, it.signed_in, it.can.signs_out)] };
        let one = |it: &Account| {
            let name = all.called(&it.id).filter(|name| *name != nova_model::unnamed(&it.id));
            there(&it.id, name, !all.several(), it.signed_in, !it.sign_out.is_empty())
        };
        all.all.iter().map(one).collect()
    }

    /// What this account is on that computer. Where more than one could be meant nobody is signed out on a guess.
    fn its(&self, h: usize, agent: &str, one: &One) -> Vec<There> {
        if let Some((host, key)) = &one.here
            && self.hosts[h].id == Some(*host)
        {
            return self.ones(h, agent).into_iter().filter(|it| it.key == *key && it.can).collect();
        }
        let mut all: Vec<_> = self.ones(h, agent).into_iter().filter(|it| one.is(&it.one)).collect();
        if all.len() > 1 {
            all.retain(|it| one.mark.is_some() && it.one.mark == one.mark);
        }
        all.retain(|it| it.can);
        all
    }

    /// The account of an agent that a press at that computer is about. Each other computer looks for the same one: it can have
    /// more of them, or call it something else.
    pub fn account_at(&self, h: usize, agent: &str, id: &str) -> What {
        let key = account_key(agent, id);
        let one = self.ones(h, agent).into_iter().find(|it| it.key == key).map(|it| it.one);
        What::Account(agent.into(), one.unwrap_or_default())
    }

    /// Of which computers the question speaks when it is pressed at this one. Where another account stays that it could be taken
    /// to be about too, it names those that it is about.
    pub fn asks_on(&self, what: &What, at: usize) -> Vec<usize> {
        let (others, own) = (self.in_too(what, at), own(self));
        let stays = |h: &usize| {
            let What::Account(agent, one) = what else { return false };
            let its = self.its(*h, agent, one);
            let mut all = self.ones(*h, agent).into_iter().filter(|it| one.only || it.one.name == one.name);
            *h != at && all.any(|it| it.signed_in != Some(false) && !its.iter().any(|its| its.key == it.key))
        };
        if others.is_empty() || own.iter().any(stays) { [vec![at], others].concat() } else { own }
    }

    /// The other computers on which somebody is in there as well, or which did not say that nobody is.
    pub fn in_too(&self, what: &What, at: usize) -> Vec<usize> {
        let (all, outs) = (signs(self), self.outs());
        let first = if let What::Server(id) = what { Same::new(self).first(*id).map(What::Server) } else { None };
        let line = all.lines.iter().find(|it| it.what == *first.as_ref().unwrap_or(what));
        let is_in = |(n, h): &(usize, usize)| match what {
            What::All | What::Plan(..) => true,
            What::Account(agent, one) => {
                let leaves = Leaves::new(self, *h, &outs);
                let is_in = |it: &There| it.signed_in != Some(false) && !leaves.accounts.contains(&*it.key);
                !leaves.all && self.its(*h, agent, one).iter().any(is_in)
            }
            _ => line.is_some_and(|it| matches!(it.how[*n], How::In | How::Unknown)),
        };
        // In a room of somebody else it is about that one alone.
        let theirs = !all.on.contains(&at);
        let others = all.on.into_iter().enumerate().filter(|(_, h)| !theirs && *h != at).filter(is_in);
        others.map(|it| it.1).filter(|h| !self.called_there(what, *h).is_empty()).collect()
    }

    /// Whether this word of that computer is about it. To an agent belong all of its accounts and plans.
    fn is_about(&self, what: &What, h: usize, of: &OutOf) -> bool {
        match (what, of) {
            (What::Agent(name), OutOf::Account(key)) => of_account(key).0 == name,
            (What::Agent(name), OutOf::Plan(agent, _)) => agent == name,
            (What::GitHub, OutOf::Github) => true,
            (What::Server(id), OutOf::Service(there)) => Same::new(self).on(*id, h).any(|it| it == *there),
            (What::Site(name), OutOf::Site(site)) => name == site,
            _ => false,
        }
    }

    /// What a row says as long as another computer has still to sign out of it.
    pub fn says_later(&self, what: &What) -> Option<String> {
        let is_last = |it: &SignOut| !self.said().any(|one| one.on == it.on && one.of == it.of && one.after(it));
        let waits = |h: &usize| {
            let its = self.said().filter(|it| Some(it.on) == self.hosts[*h].id && it.waits());
            its.filter(|it| self.is_about(what, *h, &it.of)).any(is_last)
        };
        let when = |h: usize| match what {
            _ if !self.hosts[h].listed() => 0,
            _ if self.hosts[h].signed.is_none() => 1,
            What::Agent(name) if self.is_at_work(h, name) => 2,
            _ => 3,
        };
        let waits: Vec<_> = works::others(self).filter(waits).map(|h| (when(h), self.nick(h))).collect();
        let says = WHEN.iter().enumerate().filter_map(|(n, [one, more])| {
            let all: Vec<_> = waits.iter().filter(|it| it.0 == n).map(|it| it.1.clone()).collect();
            let when = if all.len() == 1 { one } else { more };
            (!all.is_empty()).then(|| format!("on {}{when}", words::and(all)))
        });
        let says = says.collect::<Vec<_>>().join(", ");
        (!says.is_empty()).then(|| format!("Signs out {says}"))
    }

    /// What they are asked before that. `name`: as people call it, or "everything".
    pub fn asks_sign_out(&self, name: &str, on: &[usize]) -> String {
        let places = if on.len() > 1 && own(self).iter().all(|h| on.contains(h)) {
            "all computers".into()
        } else {
            words::and(on.iter().map(|h| self.nick(*h)).collect())
        };
        format!("Sign out of {name} on {places}?")
    }

    /// The person signs out of this on these computers. Each does it as soon as it has heard it.
    pub fn sign_out(&mut self, what: &What, on: &[usize]) {
        let outs = self.outs();
        let mut all = vec![];
        for (h, id) in on.iter().filter_map(|h| Some((*h, self.hosts.get(*h)?.id?))) {
            for (of, since) in self.called_there(what, h) {
                let had = outs.iter().find(|it| it.on == id && it.of == of).map_or(0, |it| it.at + 1);
                let at = (self.now + self.hosts[h].fast).max(since).max(had);
                all.push(SignOut { of, on: id, at, stays: false, done: false });
            }
        }
        self.say_outs(all);
    }

    /// They take it back, where that computer has not done it yet.
    pub fn keep_in(&mut self, what: &What, on: &[usize]) {
        let mut all = self.outs();
        let ids: Vec<_> =
            on.iter().filter_map(|h| Some((self.hosts.get(*h)?.id?, self.called_there(what, *h)))).collect();
        let is = |it: &SignOut| ids.iter().any(|(id, of)| it.on == *id && of.iter().any(|of| of.0 == it.of));
        all.retain(|it| it.waits() && is(it));
        all.iter_mut().for_each(|it| it.stays = true);
        self.say_outs(all);
    }

    /// The engine here keeps it and gives it on. An older one would refuse it, so then the first computer that is there and
    /// knows it does, or else the one that it is for.
    fn say_outs(&mut self, all: Vec<SignOut>) {
        let Some(one) = all.first().map(|it| it.on) else { return };
        let there = self.hosts.iter().enumerate().filter(|(_, it)| it.listed() && !it.room()).map(|it| it.0);
        let itself = self.hosts.iter().position(|it| it.id == Some(one));
        let mut all_of_them = here(self).into_iter().chain(there).chain(itself);
        let knows = |h: &usize| self.hosts[*h].signed.is_some();
        if let Some(to) = all_of_them.clone().find(knows).or_else(|| all_of_them.next()) {
            self.tell_do(to, Act::SignOuts(all));
            self.show(Show::Control);
        }
    }

    /// What the engine here keeps of it, how often it said so, and which computer this is. Nothing until it did since this
    /// window is open: one from before that never does, and would refuse what a window tells it.
    pub fn signed_here(&self) -> Option<(u64, HostId, &Signed)> {
        let host = here(self).filter(|_| self.signed_said > 0).map(|h| &self.hosts[h])?;
        Some((self.signed_said, host.id?, host.signed.as_ref()?))
    }

    /// Where one is signed in with the browser of this window.
    pub fn say_sites(&mut self, all: Vec<SignedSite>) {
        if let Some(h) = here(self) {
            self.ask(h, Asked::SitesTold, Get::Signed(all));
        }
    }

    /// Nobody is signed in there any more.
    pub fn say_done(&mut self, mut all: Vec<SignOut>) {
        all.iter_mut().for_each(|it| it.done = true);
        self.say_outs(all);
    }

    pub(crate) fn heard_signed(&mut self, h: usize, it: Signed) {
        self.signed_said += u64::from(here(self) == Some(h));
        let host = &mut self.hosts[h];
        if host.room() || host.signed.as_ref() == Some(&it) {
            return;
        }
        let waited = |out: &&SignOut| {
            let mut had = host.signed.iter().flat_map(|it| &it.outs);
            Some(out.on) == host.id && had.any(|had| had.waits() && (had.on, &had.of) == (out.on, &out.of))
        };
        let done: Vec<_> = it.outs.iter().filter(|out| out.done).filter(waited).map(|out| out.of.clone()).collect();
        (host.signed, host.changed, self.carries) = (Some(it), true, true);
        // What it said of them was before that.
        let agents =
            done.iter().filter_map(|of| if let OutOf::Account(key) = of { Some(of_account(key).0) } else { None });
        for agent in agents.collect::<BTreeSet<_>>() {
            self.has_gone(h, agent);
        }
        let plans = done.iter().filter_map(|of| if let OutOf::Plan(agent, _) = of { Some(&**agent) } else { None });
        plans.collect::<BTreeSet<_>>().into_iter().for_each(|agent| self.another_is_in(h, agent));
        if done.contains(&OutOf::Github) {
            self.hosts[h].github = None;
            self.hosts[h].health.remove(&Part::Github);
            self.check_now(h, Part::Github);
        }
        self.show(Show::Control);
    }

    /// Each computer that is here gets the words that it lacks, once for each time that it is reached. An older Nova does not
    /// know them, so it gets them when it is a newer one.
    pub(crate) fn carry_outs(&mut self) {
        let all = self.outs();
        for h in 0..self.hosts.len() {
            let host = &self.hosts[h];
            let Some(signed) = host.signed.as_ref().filter(|_| host.listed() && !host.room()) else { continue };
            let on_its_way = self.slips.values().filter(|it| it.h == h).flat_map(told);
            let has: HashMap<_, _> = signed.outs.iter().chain(on_its_way).map(|it| ((it.on, &it.of), it)).collect();
            let now = self.now + host.fast;
            let is_news = |it: &&SignOut| !it.is_over(now) && has.get(&(it.on, &it.of)).is_none_or(|had| it.after(had));
            let lacks: Vec<_> = all.iter().filter(is_news).cloned().collect();
            if !lacks.is_empty() && host.outs_told != lacks {
                self.hosts[h].outs_told.clone_from(&lacks);
                self.tell_do(h, Act::SignOuts(lacks));
            }
        }
    }
}
