//! How everything that a computer is connected to stands: what the last question to each part gave, and which are asked now.

use crate::{Asked, Desk, Reach, Show, known::takes_others, words};
use nova_model::{
    Act, ActId, AgentInfo, Get, Got, Ms, No, Outcome, Rights, Thing, ThingId,
    health::{Device, Health, Is, PATIENCE_MS, Part, Span, Used},
    of_account,
};

/// An engine that is here gives up first, and says so in its own words. This is for one that says nothing at all.
const MORE: Ms = 2_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// Since when it is being asked.
    pub(crate) asked: Option<Ms>,
    /// What came the last time, and when.
    pub(crate) came: Option<(Ms, Health)>,
    /// The ask number of the latest check on this part, so an older answer never overwrites a newer one.
    pub(crate) id: u64,
    /// The person took it out or back in, and no answer since. What came before is of before.
    pub(crate) out: Option<bool>,
}

/// A press on what agents may do.
pub(crate) struct Lets {
    id: ActId,
    before: Option<Rights>,
    /// What the engine said since.
    pub(crate) said: Option<Rights>,
}

/// The list of agents says the same as this answer about one. There, one that was taken out of Nova is just not here.
fn agrees(is: Is, it: &AgentInfo) -> bool {
    is == it.is() || is == Is::Unused && it.is() == Is::Missing
}

impl Desk {
    /// Asks this part of a computer for real, unless that is being done. `at` is its place in `computers`.
    pub fn check(&mut self, at: usize, part: Part) {
        if self.checking(at, &part) || self.lists_anew(at, &part) {
            return;
        }
        self.check_now(at, part);
    }

    /// Something just changed there, so what is being asked already is about the time before, and so is its answer.
    pub fn check_now(&mut self, at: usize, part: Part) {
        let id = if self.hosts[at].reach == Reach::Here {
            self.ask(at, Asked::Check(part.clone()), Get::Check(part.clone()))
        } else {
            self.asks
        };
        let it = self.hosts[at].health.entry(part).or_default();
        (it.asked, it.id) = (Some(self.now), id);
        self.show(Show::Control);
    }

    /// The last check of this agent said something else than the list, which is asked since. A check now would make that
    /// answer too old, and on a slow computer it would always be.
    fn lists_anew(&self, at: usize, part: &Part) -> bool {
        let last = self.hosts[at].health.get(part).filter(|_| matches!(part, Part::Agent(_)));
        let since = |last: u64| {
            self.asked.iter().any(|(id, (h, asked))| *h == at && *id > last && matches!(asked, Asked::Agents))
        };
        last.is_some_and(|it| since(it.id))
    }

    /// Whether an answer is still to come.
    pub fn checking(&self, at: usize, part: &Part) -> bool {
        let since = self.hosts[at].health.get(part).and_then(|it| it.asked);
        since.is_some_and(|since| self.now < self.gives_up(at, since))
    }

    fn gives_up(&self, at: usize, since: Ms) -> Ms {
        since + PATIENCE_MS as Ms + if self.hosts[at].reach == Reach::Here { MORE } else { 0 }
    }

    /// When the next of these questions is over without an answer. Nothing when none is being asked.
    pub fn check_ends(&self) -> Option<Ms> {
        let of = |h: usize| self.hosts[h].health.values().filter_map(move |it| Some(self.gives_up(h, it.asked?)));
        (0..self.hosts.len()).flat_map(of).filter(|end| *end > self.now).min()
    }

    /// What the last question gave, and when.
    pub fn health(&self, at: usize, part: &Part) -> Option<(Ms, Health)> {
        let it = self.hosts[at].health.get(part)?;
        match it.asked {
            Some(since) if self.now >= self.gives_up(at, since) => {
                let words = "It didn't respond within 10 seconds.".into();
                let took_ms = PATIENCE_MS;
                Some((
                    since,
                    Health {
                        part: part.clone(),
                        is: Is::Silent,
                        words,
                        version: String::new(),
                        took_ms,
                        breaks: vec![],
                    },
                ))
            }
            _ => it.came.clone(),
        }
    }

    /// The agents of a computer. Nothing before it said who is there.
    pub fn agents_at(&self, at: usize) -> Option<&[AgentInfo]> {
        self.hosts.get(at).filter(|h| h.agents_known).map(|h| &h.agents[..])
    }

    /// That computer said, now or an earlier time, what is there: its rows and its agents.
    pub fn knows(&self, at: usize) -> bool {
        self.hosts.get(at).is_some_and(|h| h.agents_known && h.since.is_some())
    }

    /// What is used of the plans of a computer. A stretch that is over by now says nothing any more.
    pub fn plans_at(&self, at: usize) -> Vec<Used> {
        let counts = |it: &Span| it.until.is_none_or(|until| until > self.now);
        let all = self.hosts.get(at).map_or(&[][..], |h| &h.plans[..]).iter();
        let all =
            all.map(|it| Used { spans: it.spans.iter().filter(|it| counts(it)).cloned().collect(), ..it.clone() });
        all.filter(|it| !it.spans.is_empty()).collect()
    }

    /// The phones and other computers that came to this one.
    pub fn devices_at(&self, at: usize) -> &[Device] {
        &self.hosts[at].devices
    }

    /// What agents on that computer may do. Nothing until it said so.
    pub fn rights_at(&self, at: usize) -> Option<Rights> {
        self.hosts[at].rights
    }

    /// What the person chose for this agent alone, on the first of their computers that has it. Nothing: as the others.
    pub fn agent_choice(&self, agent: &str) -> Option<Rights> {
        self.own_novas().find_map(|(at, it)| self.choice_at(at, it, agent))
    }

    fn choice_at(&self, at: usize, nova: &Thing, agent: &str) -> Option<Rights> {
        let may = nova.differs.iter().find(|it| it.agent == agent)?.may;
        Some(self.rights_at(at).map_or(may.rights, |computer| may.counts(computer)))
    }

    /// The person says it once, for this agent on all their computers. Nothing: as the others. What was chosen before.
    pub fn let_agent(&mut self, agent: &str, rights: Option<Rights>) -> Vec<(ThingId, Option<Rights>)> {
        let was: Vec<_> = self.own_novas().map(|(at, it)| (it.id, self.choice_at(at, it, agent))).collect();
        was.iter().for_each(|(id, _)| self.let_agent_at(*id, agent, rights));
        was
    }

    pub fn let_agent_at(&mut self, nova: ThingId, agent: &str, rights: Option<Rights>) {
        self.act(nova.0, Act::AgentMay { id: nova, agent: agent.into(), rights });
        self.show(Show::Control);
    }

    /// What counts for an agent there, in a session without a choice of its own.
    pub fn agent_may(&self, at: usize, agent: &str) -> Option<Rights> {
        let computer = self.rights_at(at)?;
        let nova = self.hosts[at].nova.and_then(|id| self.thing(id));
        Some(nova.map_or(computer, |it| nova_model::agent_may(&it.differs, agent, computer)))
    }

    /// The same for the agent of this session.
    pub fn usual_rights(&self, thing: ThingId) -> Option<Rights> {
        let at = self.host_for(thing);
        self.pick_of(thing).map_or_else(|| self.rights_at(at), |pick| self.agent_may(at, &pick.agent))
    }

    /// What the agent of a session may do: see `health::rights_of` in the engine.
    pub fn rights_of(&self, thing: ThingId) -> Option<Rights> {
        let computer = self.usual_rights(thing)?;
        if self.thing(thing).is_none() {
            return Some(self.slips.get(&thing.0).and_then(|it| it.rights).unwrap_or(computer));
        }
        let from = |it: &&Thing| self.thing(it.from?);
        let all = std::iter::successors(self.thing(thing), from).take(8);
        let counts = |it: &Thing| {
            let usual = self.usual_rights(it.id).unwrap_or(computer);
            it.rights.map_or(usual, |it| it.counts(usual))
        };
        Some(all.map(counts).max().unwrap_or(computer))
    }

    /// What holds in this session and not for its agent elsewhere.
    pub fn own_rights(&self, thing: ThingId) -> Option<Rights> {
        self.rights_of(thing).filter(|it| self.usual_rights(thing) != Some(*it))
    }

    /// The least that can be chosen for this session alone: one that was started may no more than who started it.
    pub fn least_here(&self, thing: ThingId) -> Rights {
        self.thing(thing).and_then(|it| self.rights_of(it.from?)).unwrap_or(Rights::All)
    }

    /// What its program does not let the agent of a session do, though the person does.
    pub fn forbidden(&self, thing: ThingId) -> Option<String> {
        let agent = self.pick_of(thing)?.agent;
        let agent = of_account(&agent).0;
        let is = self.thing(thing)?.forbidden.as_deref() == Some(agent) && self.rights_of(thing) == Some(Rights::All);
        let label = self.agents(thing)?.iter().find(|it| it.name == agent)?.label.clone();
        is.then(|| words::forbidden(&label))
    }

    /// An agent that would do nothing here, because its program cannot be told what the person lets agents do: it,
    /// that, and the next thing which it can be told, for a person who may change it.
    pub fn held_back(&self, thing: ThingId) -> Option<(&AgentInfo, Rights, Option<Rights>)> {
        let (h, on, pick) = (self.host_for(thing), self.models_on(thing)?, self.pick_of(thing)?);
        let rights = self.rights_of(thing)?;
        let is = self.held_by(on, of_account(&pick.agent).0, rights)?;
        // What was chosen for this session alone is not changed for all, nor this computer for one that works on another.
        let own = h == on && self.rights_at(h) == Some(rights) && self.own_computers().iter().any(|it| it.0 == h);
        let next = if rights == Rights::Reads && is.can.holds_asks {
            Rights::Asks
        } else if is.can.holds_auto {
            Rights::Auto
        } else {
            Rights::All
        };
        Some((is, rights, own.then_some(next)))
    }

    /// The same of one agent there. An engine from before it was told says of nobody that they can.
    pub fn unheld(&self, at: usize, agent: &str) -> Option<&AgentInfo> {
        self.held_by(at, agent, self.agent_may(at, agent)?)
    }

    fn tells_rights(it: &AgentInfo) -> bool {
        it.can.holds_asks || it.can.holds_reads || it.can.holds_auto
    }

    fn held_by(&self, at: usize, agent: &str, rights: Rights) -> Option<&AgentInfo> {
        let can = |it: &AgentInfo| match rights {
            Rights::Reads => it.can.holds_reads,
            // One that has no such mode asks before commands.
            Rights::Auto => it.can.holds_auto || it.can.holds_asks,
            Rights::Asks => it.can.holds_asks,
            Rights::All => true,
        };
        let all = self.agents_at(at)?;
        let told = all.iter().any(Self::tells_rights);
        all.iter().find(|it| it.name == agent).filter(|it| told && !can(it))
    }

    /// This agent would rest in this session, because it cannot be told that. What it may comes from here, and what it can be
    /// told from the program on the computer that answers.
    pub fn rests(&self, thing: ThingId, agent: &str) -> Option<Rights> {
        let (on, agent) = (self.models_on(thing)?, of_account(agent).0);
        self.agent_may(self.host_for(thing), agent).filter(|it| self.held_by(on, agent, *it).is_some())
    }

    /// What one can choose for this session alone: only what its program can be told.
    pub fn ways_of(&self, thing: ThingId) -> Vec<Rights> {
        let agent = self.models_on(thing).zip(self.pick_of(thing));
        agent.map_or(vec![], |(on, it)| self.agent_ways(on, of_account(&it.agent).0))
    }

    pub fn let_agents(&mut self, at: usize, rights: Rights) {
        let id = self.tell_do(at, Act::Rights(rights));
        // It says what counts as soon as it has it.
        let it = &mut self.hosts[at];
        let before = it.lets.take().map_or(it.rights, |last| last.said.or(last.before));
        it.lets = Some(Lets { id, before, said: None });
        it.rights = Some(rights);
        self.show(Show::Control);
    }

    /// The person says it once, for all agents on all their computers. What was chosen before, for each computer.
    pub fn let_all(&mut self, rights: Rights) -> Vec<(usize, Rights)> {
        let was: Vec<_> =
            self.own_computers().into_iter().filter_map(|(at, _)| Some((at, self.rights_at(at)?))).collect();
        // What runs now was begun with more, and ends as it began.
        let busy: Vec<_> = self.running().iter().map(|it| (*it, self.rights_of(*it))).collect();
        was.iter().for_each(|(at, _)| self.let_agents(*at, rights));
        // One whose session or agent has a choice of its own may be as it was.
        let less = busy.into_iter().filter(|(it, had)| *had < self.rights_of(*it));
        self.as_begun = less.filter_map(|(it, _)| Some((it, self.begun(it)?))).collect();
        was
    }

    /// What one can choose for this agent alone: only what its program can be told.
    pub fn agent_ways(&self, at: usize, agent: &str) -> Vec<Rights> {
        let Some(it) = self.agents_at(at).and_then(|all| all.iter().find(|it| it.name == agent)) else { return vec![] };
        let can = [(Rights::Asks, it.can.holds_asks), (Rights::Auto, it.can.holds_auto), (Rights::All, true)];
        can.into_iter().filter(|it| it.1).map(|it| it.0).collect()
    }

    /// What holds on every computer of the person that said so. Nothing: they differ, or none did.
    pub fn rights_everywhere(&self) -> Option<Rights> {
        let mut all = self.own_computers().into_iter().filter_map(|(at, _)| self.rights_at(at));
        let first = all.next()?;
        all.all(|it| it == first).then_some(first)
    }

    /// When the turn began that a session is in.
    fn begun(&self, thing: ThingId) -> Option<Ms> {
        self.thing(thing)?.times.last.last().filter(|it| it.until.is_none()).map(|it| it.from)
    }

    /// Those that may still do more than the person said last, until their turn is over.
    pub fn as_begun(&self) -> Vec<ThingId> {
        self.as_begun.iter().filter(|(it, at)| self.begun(*it) == Some(*at)).map(|it| it.0).collect()
    }

    /// Under a choice: which agents on that computer do something else then, and what. Empty: all do as it says.
    pub fn differs(&self, at: usize, rights: Rights) -> Vec<String> {
        let all = self.agents_at(at).unwrap_or_default().iter().filter(|it| it.version.is_some());
        let (no, yes): (Vec<_>, Vec<_>) = all.partition(|it| self.held_by(at, &it.name, rights).is_some());
        let names = |all: Vec<&AgentInfo>| all.into_iter().map(|it| it.label.clone()).collect::<Vec<_>>();
        let asks = yes.into_iter().filter(|it| rights == Rights::Auto && it.can.holds_asks && !it.can.holds_auto);
        let mut says = vec![];
        if let asks @ [_, ..] = &names(asks.collect())[..] {
            says.push(words::asks_instead(asks.to_vec()));
        }
        if !no.is_empty() {
            says.push(format!("{} {}", words::and(names(no)), words::cannot_hold(rights)));
        }
        says
    }

    /// The agent of this session has no mode in which it decides by itself what is risky.
    pub fn asks_instead(&self, thing: ThingId) -> Option<String> {
        let pick = self.pick_of(thing)?;
        let it = self.agents(thing)?.iter().find(|it| it.name == of_account(&pick.agent).0)?;
        (it.can.holds_asks && !it.can.holds_auto).then(|| words::asks_instead(vec![it.label.clone()]))
    }

    /// Restores optimistic rights from a pending act loaded off disk.
    pub(crate) fn restore_lets(&mut self, h: usize, id: ActId, rights: Rights) {
        let it = &mut self.hosts[h];
        it.lets = Some(Lets { id, before: it.rights, said: None });
        it.rights = Some(rights);
    }

    /// True: that was the last press on what agents may do. From here on the engine's word counts again.
    pub(crate) fn let_done(&mut self, h: usize, id: ActId, outcome: &Outcome) -> bool {
        let it = &mut self.hosts[h];
        let Some(last) = it.lets.take_if(|last| last.id == id) else { return false };
        it.rights = last.said.or(if *outcome == Outcome::Ok { it.rights } else { last.before });
        if let Outcome::No(no) = outcome {
            self.say_note(&no.words);
        }
        self.show(Show::Control);
        true
    }

    /// The newer program of this agent comes now, or as soon as nothing works with the one it has. The engine says how it goes.
    pub fn renew(&mut self, at: usize, agent: &str) {
        self.ask(at, Asked::Renew, Get::Renew(agent.into()));
    }

    /// Whether to ask in the row of an update if they shall come by themselves: once, of somebody who has that off.
    pub fn asks_about_updates(&self) -> bool {
        !self.taste.asked_updates && !self.renews()
    }

    /// `yes`: from now on they come by themselves.
    pub fn asked_updates(&mut self, yes: bool) {
        if yes && !self.renews() {
            self.renew_or_not();
        }
        (self.taste.asked_updates, self.stale) = (true, true);
        self.show(Show::Control);
    }

    /// The person showed where the program of an agent is, or wants it looked for. Empty: Nova does not use it any more, and
    /// new sessions begin with another. It is asked at once.
    pub fn choose_program(&mut self, at: usize, agent: &str, file: Option<&str>) {
        self.tell_do(at, Act::Program { agent: agent.into(), file: file.map(Into::into) });
        if file == Some("")
            && let Some(id) = self.hosts[at].id
            && self.last_pick(at).is_some_and(|p| p.agent == agent)
        {
            self.taste.picks.remove(&id);
            self.taste.from_settings.remove(&id);
        }
        let part = Part::Agent(agent.into());
        self.check_now(at, part.clone());
        self.hosts[at].health.entry(part).or_default().out = Some(file == Some(""));
    }

    /// The person does not want this one any more, on any computer of their own. One that is away hears of it when it is back.
    /// Where it was not out before, for the way back.
    pub fn take_out(&mut self, agent: &str) -> Vec<usize> {
        let all = self.own_with(agent);
        let was = all.iter().copied().filter(|h| !self.is_out(*h, agent)).collect();
        for h in all {
            self.choose_program(h, agent, Some(""));
        }
        was
    }

    /// And wants it again, wherever it was taken out. Another program that they showed on one of them stays.
    pub fn take_in(&mut self, agent: &str) {
        self.take_in_at(&self.own_with(agent), agent);
    }

    /// The same on these alone.
    pub fn take_in_at(&mut self, all: &[usize], agent: &str) {
        for h in all {
            if self.is_out(*h, agent) {
                self.choose_program(*h, agent, None);
            }
        }
    }

    /// Those that know this agent, or did not say yet whom they know.
    fn own_with(&self, agent: &str) -> Vec<usize> {
        let knows = |h: &usize| self.agents_at(*h).is_none_or(|all| all.iter().any(|it| it.name == agent));
        self.own_computers().into_iter().map(|it| it.0).filter(knows).collect()
    }

    /// Whether it was taken out of Nova there: by what is still on its way to that computer or not answered yet, else as that
    /// says.
    pub(crate) fn is_out(&self, h: usize, agent: &str) -> bool {
        let on_its_way = self.slips.values().filter(|it| it.h == h).flat_map(|it| &it.acts);
        let on_its_way = on_its_way.filter(|it| !it.done && it.no.is_none()).filter_map(|it| match &it.act {
            Act::Program { agent: of, file } if of == agent => Some((it.seq, file.as_deref() == Some(""))),
            _ => None,
        });
        if let Some((_, out)) = on_its_way.max_by_key(|it| it.0) {
            return out;
        }
        let part = Part::Agent(agent.into());
        if let Some(out) = self.hosts[h].health.get(&part).and_then(|it| it.out) {
            return out;
        }
        match self.health(h, &part) {
            Some((_, it)) => it.is == Is::Unused,
            None => self.agents_at(h).is_some_and(|all| all.iter().any(|it| it.name == agent && it.out)),
        }
    }

    pub(crate) fn tell_do(&mut self, at: usize, act: Act) -> ActId {
        let about = self
            .slips
            .iter()
            .find_map(|(about, s)| {
                (s.h == at && s.acts.iter().any(|a| crate::acts::for_host(&a.act))).then_some(*about)
            })
            .unwrap_or_else(|| self.luck.id(self.now));
        self.note(at, about, act);
        let id = self.slips[&about].acts.last().expect("just noted").id;
        self.keep_slip(about, true);
        self.hand_over(at);
        id
    }

    pub(crate) fn checked(&mut self, h: usize, id: u64, part: Part, got: Result<Got, No>) {
        if self.hosts[h].health.get(&part).is_some_and(|it| id < it.id) {
            return;
        }
        let came = match got {
            // An engine from before had a number of its own for this.
            Ok(Got::Checked(it)) if it.is == Is::Old => Health { is: Is::Good, ..it },
            Ok(Got::Checked(it)) => it,
            Ok(_) => return,
            Err(no) => Health {
                part: part.clone(),
                is: Is::Wrong,
                words: no.words,
                version: String::new(),
                took_ms: 0,
                breaks: vec![],
            },
        };
        let (is, version, words) = (came.is, came.version.clone(), came.words.clone());
        let there = !matches!(is, Is::Missing | Is::Unused);
        if part == Part::Github && crate::connected::here(self) == Some(h) && self.taste.github != there {
            (self.taste.github, self.stale) = (there, true);
        }
        if part == Part::Github && crate::connected::here(self) != Some(h) {
            let github = match is {
                Is::Good => Some(true),
                Is::SignedOut => Some(false),
                Is::Missing | Is::Unused => None,
                // It did not say it, so what it said before stands.
                Is::Old | Is::Silent | Is::Wrong => self.hosts[h].github,
            };
            if self.hosts[h].github != github {
                (self.hosts[h].github, self.hosts[h].changed) = (github, true);
                self.keep_host(h);
            }
        }
        self.hosts[h].health.insert(part.clone(), Checked { came: Some((self.now, came)), id, ..Checked::default() });
        // What the boxes and the list of models go by is from before.
        // One that was taken out has none in the list, however often it is asked.
        let other = |it: &AgentInfo| !version.is_empty() && it.version.as_ref().is_some_and(|had| *had != version);
        let whose = is == Is::Good && words.starts_with(nova_model::WORKS_WITH);
        let plans = |it: &AgentInfo| whose && takes_others(&it.name) && words != nova_model::works_with(&it.models);
        // The talk of this check said who is in.
        let heard =
            |it: &AgentInfo| is == Is::Good && it.signed_in.is_none() && crate::known::says_who_in_a_talk(&it.name);
        // Whether somebody is signed in to one that named no models only the list says.
        let before = |it: &AgentInfo| {
            !agrees(is, it) || it.catalog_failed || other(it) || plans(it) || heard(it) || !it.stuck.is_empty()
        };
        if let Part::Agent(name) = &part
            && self.hosts[h].agents.iter().any(|it| it.name == *name && before(it))
        {
            self.ask(h, Asked::Agents, Get::Agents);
        }
        self.show(Show::Control);
    }

    /// Every agent was looked at, by this ask. What that says for sure counts when the last check was before it.
    pub(crate) fn agents_looked(&mut self, h: usize, ask: u64, agents: &[AgentInfo]) {
        let host = &mut self.hosts[h];
        for it in agents.iter().filter(|it| !it.silent()) {
            if let Some(checked) = host.health.get_mut(&Part::Agent(it.name.clone()))
                && checked.id < ask
            {
                checked.out = None;
                let Some((_, came)) = &mut checked.came else { continue };
                if agrees(came.is, it) {
                    it.version.iter().filter(|it| !it.is_empty()).for_each(|it| came.version.clone_from(it));
                } else {
                    checked.came = None;
                }
            }
        }
    }
}
