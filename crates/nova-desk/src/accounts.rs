//! Several sign-ins of the person at one agent: which there are, what is left of each, which one is in use, and which one a
//! session has of its own. The computer that they are on decides; what was pressed shows at once.

<<<<<<< the-base
use crate::{Asked, Desk, Need, usage::Plan, words};
use nova_model::{Account, Accounts, Act, ActId, DoAccount, Get, Mark, Ms, Stage, ThingId, account_key, of_account};
||||||| 993d694b1b
use crate::{Asked, Desk, usage::Plan, words};
use nova_model::{Account, Accounts, Act, DoAccount, Get, Ms, ThingId, account_key, of_account};
=======
use crate::{Asked, Desk, Reach, Show, places::View, usage::Plan, words};
use nova_model::{Account, Accounts, Act, AgentInfo, DoAccount, Get, Ms, Pick, ThingId, account_key, of_account};
>>>>>>> as-it-was

/// One of them, as it stands in the glass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub is: Account,
    /// The next message goes out with it: of the session that was asked about, or of all that have none of their own.
    pub uses: bool,
    /// What it is called and what is used of it, or that nobody is signed in.
    pub about: String,
    /// "82% left", or when it begins anew. Nothing where nobody has said it.
    pub left: Option<String>,
}

impl Desk {
    /// Nothing when this agent can have one sign-in, or its computer is too old for more.
    pub fn accounts(&self, h: usize, agent: &str) -> Option<&Accounts> {
        self.hosts.get(h)?.agents.iter().find(|it| it.name == agent)?.accounts.as_ref()
    }

    pub fn account_rows(&self, h: usize, agent: &str) -> Vec<Row> {
        self.accounts(h, agent).map_or_else(Vec::new, |all| self.rows_of(h, agent, &all.uses))
    }

    /// The same for one session, or for a new tab.
    pub fn accounts_here(&self, thing: ThingId, agent: &str) -> Vec<Row> {
        self.rows_of(self.host_for(thing), agent, &self.account_for(thing, agent))
    }

    /// Those with which this session can go on, at its limit or when the one that it had was removed.
    pub fn others_at(&self, thing: ThingId) -> Vec<Row> {
        let stands = self.switches_at(thing).map(|it| it.1).or_else(|| self.lost(thing));
        let mut all = stands.map_or_else(Vec::new, |agent| self.accounts_here(thing, &agent));
        all.retain(|it| !it.uses && it.is.signed_in != Some(false));
        all
    }

    fn rows_of(&self, h: usize, agent: &str, uses: &str) -> Vec<Row> {
        let Some(all) = self.accounts(h, agent) else { return vec![] };
        let used = self.plans_at(h);
        let one = |it: &Account| {
            let used = used.iter().find(|used| used.agent == account_key(agent, &it.id));
            let limits = used.iter().flat_map(|it| &it.spans).filter(|it| it.model.is_empty()).map(|it| self.limit(it));
            let limits: Vec<_> = limits.collect();
            let left = limits.iter().max_by_key(|it| it.percent).map(|it| match it.percent {
                100.. if !it.until.is_empty() => it.until.clone(),
                percent => format!("{}% left", 100u8.saturating_sub(percent)),
            });
            let limits = limits.iter().map(|it| format!("{} {}%", it.short, it.percent));
            let plan = used.map(|it| words::paid_plan(&it.plan)).filter(|it| !it.is_empty());
            let about = match it.signed_in {
                Some(false) => "not signed in".into(),
                _ => plan.into_iter().chain(limits).collect::<Vec<_>>().join(", "),
            };
            Row { is: it.clone(), uses: it.id == uses, about, left }
        };
        all.all.iter().map(one).collect()
    }

    /// The id of the account that the next message of this session goes out with at this agent, or the first one of a new tab.
    /// Its computer decides it, as `resolve` in nova-host. It can be one that was removed: then that session asks.
    pub fn account_for(&self, thing: ThingId, agent: &str) -> String {
        let slip = self.slips.get(&thing.0);
        let own = slip.and_then(|it| it.accounts.get(agent)).cloned().or_else(|| self.account_chosen(thing, agent));
        // Its row is not there yet, and will say what its project has.
        let new = slip.is_some_and(|it| it.waits().any(|it| matches!(it.act, Act::Make { .. })));
        let project = || {
            let (h, project) = (self.host_for(thing), self.project_of(thing));
            let it = self.space(project.or_else(|| self.usual_space(h))?)?.0;
            it.own_accounts.get(agent).cloned()
        };
        own.or_else(|| if new || self.thing(thing).is_none() { project() } else { None }).unwrap_or_else(|| {
            self.accounts(self.host_for(thing), agent).map_or_else(String::new, |it| it.uses.clone())
        })
    }

    fn account_chosen(&self, thing: ThingId, agent: &str) -> Option<String> {
        let it = self.thing(thing)?;
        if let Some(id) = it.own_accounts.get(agent) {
            return Some(id.clone());
        }
        let by = self.thing(it.from?)?;
        let all = self.accounts(self.host_of(by.id.0)?, agent)?;
        let last = by.account.as_deref().map(of_account).filter(|(of, id)| *of == agent && all.get(id).is_some());
        let last = last.map(|it| it.1.to_owned());
        // While a turn runs a helper has the one of that.
        let runs = by.at_it.is_some() && by.limit.is_none();
        last.clone().filter(|_| runs).or_else(|| self.account_chosen(by.id, agent)).or(last)
    }

    /// The same as a plan or a limit names it.
    pub(crate) fn key_for(&self, thing: ThingId, agent: &str) -> String {
        account_key(agent, &self.account_for(thing, agent))
    }

    /// Who answers there, with the account.
    pub(crate) fn pick_with_account(&self, thing: ThingId, pick: &Pick) -> Pick {
        Pick { agent: self.key_for(thing, &pick.agent), ..pick.clone() }
    }

    /// The one that this session has there, of those that its agent has. On another computer that is the one in use.
    pub(crate) fn account_there<'a>(&self, thing: ThingId, h: usize, it: &'a AgentInfo) -> Option<&'a Account> {
        let all = it.accounts.as_ref()?;
        let own = (h == self.host_for(thing)).then(|| self.account_for(thing, &it.name));
        all.get(own.as_deref().unwrap_or(&all.uses))
    }

    /// With which account this session goes on from its next message on, or a new tab begins. An engine from before has one for
    /// all of them.
    pub fn choose_account(&mut self, thing: ThingId, agent: &str, account: &str) {
        let h = self.host_for(thing);
        let Some(each) = self.accounts(h, agent).map(|it| it.each) else { return };
        let (agent, account) = (agent.to_owned(), account.to_owned());
        if !each {
            return self.do_account(h, DoAccount::Use { agent, account });
        }
        if self.thing(thing).is_some() {
            return self.act(thing.0, Act::AccountHere { thing, agent, account });
        }
        self.slip(thing).accounts.insert(agent, account);
        self.keep_slip(thing.0, true);
        self.soon(thing);
        self.answers_as(thing);
    }

    /// Another one answers next there: its box, the list of models and the numbers at the foot say so.
    pub(crate) fn answers_as(&mut self, thing: ThingId) {
        self.models_came();
        [Show::Box(thing), Show::Models, Show::Computers].into_iter().for_each(|it| self.show(it));
    }

    /// The account that was chosen for this session was removed, and it asks for another one: at which agent.
    fn lost(&self, thing: ThingId) -> Option<String> {
        let (h, agent) = (self.host_of(thing.0)?, self.pick_of(thing)?.agent);
        let gone = self.accounts(h, &agent)?.get(&self.account_for(thing, &agent)).is_none();
        gone.then_some(agent)
    }

    /// One press where this session stands: its task goes on with this account, which hears all that was said. The other
    /// sessions stay as they are.
    pub fn goes_on_as(&mut self, thing: ThingId, account: &str) {
        let here = |h: usize| self.hosts[h].reach == Reach::Here;
        let limit = self.thing(thing).is_some_and(|it| it.limit.is_some());
        let stands = limit || self.lost(thing).is_some();
        let Some(pick) = self.pick_of(thing).filter(|_| stands && self.host_of(thing.0).is_some_and(here)) else {
            return;
        };
        self.choose_account(thing, &pick.agent, account);
        // One that only waited for an account goes on by itself once it has one.
        if limit {
            self.act(thing.0, Act::Switch { thing, pick });
        }
        self.show(Show::Box(thing));
    }

    /// What the person calls the one in use. Nothing while there is only one.
    pub fn account_in_use(&self, h: usize, agent: &str) -> Option<&str> {
        let all = self.accounts(h, agent).filter(|it| it.several())?;
        Some(&all.get(&all.uses)?.name)
    }

    /// The one in use, how many there are besides, and how many of all want a sign-in.
    pub(crate) fn accounts_in_short(&self, h: usize, agent: &str) -> Option<String> {
        let (uses, all) = (self.account_in_use(h, agent)?, &self.accounts(h, agent)?.all);
        let out = all.iter().filter(|it| it.signed_in == Some(false)).count();
        let more = words::many(all.len() - 1, "more account", "more accounts");
        Some(if out == 0 { format!("{uses}, {more}") } else { format!("{uses}, {more}, {out} signed out") })
    }

    pub fn account_of(&self, thing: ThingId) -> Option<&str> {
        let (agent, id) = of_account(self.thing(thing)?.account.as_deref()?);
        let all = self.accounts(self.host_of(thing.0)?, agent).filter(|it| it.several())?;
        Some(&all.get(id)?.name)
    }

    /// The name that a plan or a limit has for the sign-in that this agent uses now.
    pub(crate) fn in_use(&self, h: usize, agent: &str) -> String {
        account_key(agent, self.accounts(h, agent).map_or("", |it| &it.uses))
    }

    /// By the session in front, on its computer.
    pub(crate) fn plan_in_use(&self, it: &Plan) -> bool {
        let front = if let View::New(new) = self.front() { Some(new) } else { self.session_here() };
        it.hosts.iter().any(|h| {
            let front = front.filter(|front| self.host_for(*front) == *h);
            front.map_or_else(|| self.in_use(*h, &it.agent), |front| self.key_for(front, &it.agent)) == it.key
        })
    }

    /// This session stands at the limit of its plan, and there are several: where, and of which agent.
    pub fn switches_at(&self, thing: ThingId) -> Option<(usize, String)> {
        self.thing(thing)?.limit?;
        let (h, agent) = (self.host_of(thing.0)?, self.pick_of(thing)?.agent);
        self.accounts(h, &agent).filter(|it| it.several())?;
        Some((h, agent))
    }

    /// This session stands still because the account at work has no plan for it: where, and of which agent.
    pub fn no_plan_at(&self, thing: ThingId) -> Option<(usize, String)> {
        self.needs().iter().find(|it| {
            let Need::Decision(id) = it else { return false };
            let of = |it: &&nova_model::Decision| it.source == "trouble" && it.is_about(thing);
            self.decision(*id).filter(of).is_some_and(|it| nova_model::no_plan(&it.why))
        })?;
        Some((self.host_of(thing.0)?, of_account(&self.pick_of(thing)?.agent).0.to_owned()))
    }

    /// The first of these computers where this account is in use and there are others to choose.
    pub(crate) fn switches(&self, hosts: &[usize], key: &str) -> Option<(usize, String)> {
        let agent = of_account(key).0;
        let is = |h: usize| self.accounts(h, agent).is_some_and(Accounts::several) && self.in_use(h, agent) == key;
        hosts.iter().find(|h| is(**h)).map(|h| (*h, agent.to_owned()))
    }

    /// A session is at work with it there, so its sign-in is not taken away.
    pub fn is_at_work(&self, h: usize, agent: &str) -> bool {
        self.holds_it(h, |it| it.agent == agent)
    }

    /// The same for one of the plans that this agent works with.
    pub fn plan_at_work(&self, h: usize, agent: &str, plan: &str) -> bool {
        let of = |it: &nova_model::Pick| it.model.as_deref().and_then(nova_model::plan_of).is_none_or(|it| it == plan);
        self.holds_it(h, |it| it.agent == agent && of(it))
    }

    fn holds_it(&self, h: usize, its: impl Fn(&nova_model::Pick) -> bool) -> bool {
        self.things().filter(|it| self.host_of(it.id.0) == Some(h)).any(|it| {
            // Between two turns of a goal nothing else shows it.
            let goes_on = it.goal.as_ref().is_some_and(|goal| goal.is == Stage::Works);
            if goes_on && self.pick_of(it.id).is_some_and(|it| its(&it)) {
                return true;
            }
            let works = matches!(it.mark, Mark::Working { .. } | Mark::Asks);
            // Who comes next can be another one already. What a turn left behind is of who answered last.
            let who = it.at_it.as_ref().or(it.answers.as_ref().filter(|_| !works)).cloned();
            (works || it.background.is_some()) && who.or_else(|| self.pick_of(it.id)).is_some_and(|it| its(&it))
        })
    }

    /// The only account of this agent goes. The engine can say no, so nothing is signed out before it has answered
    /// (`signed_out`). Nothing: it is not there to be asked.
    pub fn signs_out(&mut self, h: usize, agent: &str) -> Option<ActId> {
        if self.hosts[h].reach != crate::Reach::Here {
            return None;
        }
        let id = self.tell_do(h, Act::Account(DoAccount::SignsOut { agent: agent.into() }));
        self.has_gone(h, agent);
        Some(id)
    }

    /// Whoever was in there is so no more, whatever was heard of it. Nobody knows who is, until its program says it.
    pub fn has_gone(&mut self, h: usize, agent: &str) {
        let info = self.hosts[h].agents.iter_mut().find(|it| it.name == agent);
        info.into_iter().for_each(|it| it.signed_in = None);
        self.another_is_in(h, agent);
    }

    /// What was asked before it is about the one before, and so is a check.
    fn another_is_in(&mut self, h: usize, agent: &str) {
        self.asked.retain(|_, (at, asked)| *at != h || !matches!(asked, Asked::Agents));
        self.hosts[h].health.remove(&nova_model::health::Part::Agent(agent.into()));
        self.ask(h, Asked::Agents, Get::Agents);
        self.stale = true;
        [crate::Show::Control, crate::Show::Computers, crate::Show::Models, crate::Show::List]
            .into_iter()
            .for_each(|it| self.show(it));
    }

    /// What the engine said to that since the last time.
    pub fn signed_out(&mut self) -> Vec<(ActId, Result<(), String>)> {
        std::mem::take(&mut self.signed_out)
    }

    pub fn do_account(&mut self, h: usize, it: DoAccount) {
        if self.hosts[h].reach != Reach::Here {
            return;
        }
        let agent = it.agent().to_owned();
        if let Some(info) = self.hosts[h].agents.iter_mut().find(|it| it.name == agent)
            && let Some(all) = &mut info.accounts
        {
            match &it {
                DoAccount::New { account, .. } if all.get(account).is_none() => all.all.push(all.next.clone()),
                DoAccount::New { .. } => {}
                DoAccount::Name { account, name, .. } => {
                    all.all
                        .iter_mut()
                        .filter(|it| it.id == *account && !name.trim().is_empty())
                        .for_each(|it| it.name = name.trim().into());
                }
                DoAccount::Use { account, .. } => {
                    all.uses.clone_from(account);
                    info.signed_in = all.get(account).and_then(|it| it.signed_in);
                    // Its models are those of the one before until it says its own.
                    info.listed = nova_model::Listed::Unknown;
                }
                DoAccount::Remove { account, .. } => all.all.retain(|it| it.id != *account),
                DoAccount::SignsOut { .. } => {}
            }
        }
        self.tell_do(h, Act::Account(it));
<<<<<<< the-base
        self.another_is_in(h, &agent);
||||||| 993d694b1b
        // What was asked before it is about the one before, and so is a check.
        self.asked.retain(|_, (at, asked)| *at != h || !matches!(asked, Asked::Agents));
        self.hosts[h].health.remove(&nova_model::health::Part::Agent(agent));
        self.ask(h, Asked::Agents, Get::Agents);
        self.stale = true;
        [crate::Show::Control, crate::Show::Computers, crate::Show::Models, crate::Show::List]
            .into_iter()
            .for_each(|it| self.show(it));
=======
        // What was asked before it is about the one before, and so is a check.
        self.asked.retain(|_, (at, asked)| *at != h || !matches!(asked, Asked::Agents));
        self.hosts[h].health.remove(&nova_model::health::Part::Agent(agent));
        self.ask(h, Asked::Agents, Get::Agents);
        self.stale = true;
        [Show::Control, Show::Computers, Show::Models, Show::List].into_iter().for_each(|it| self.show(it));
>>>>>>> as-it-was
    }

    /// Somebody looks at them: what is used of each is asked when it is old, or was never said.
    pub fn look_at_accounts(&mut self, h: usize, agent: &str) {
        let known = |id: &str| self.hosts[h].plans.iter().any(|it| it.agent == account_key(agent, id));
        let old = |at: Ms| self.now - at >= 60_000;
        let lacks = self
            .accounts(h, agent)
            .is_some_and(|all| all.all.iter().any(|it| it.signed_in == Some(true) && !known(&it.id)));
        if lacks && self.hosts[h].plans_asked.is_none_or(old) { self.ask_plans() } else { self.plans_again() }
    }
}
