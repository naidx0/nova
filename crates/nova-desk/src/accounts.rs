//! Several sign-ins of the person at one agent: which there are, what is left of each, and which one is in use. The computer
//! that they are on decides; what was pressed shows at once.

use crate::{Asked, Desk, Need, models, usage::Plan, words};
use nova_model::{
    Account, Accounts, Act, ActId, AgentInfo, DoAccount, Get, Kind, Mark, Ms, Pick, Stage, Thing, ThingId, account_key,
    health::Span, of_account,
};

/// One of them, as it stands in the glass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub is: Account,
    /// Every run begins with it.
    pub uses: bool,
    /// What it is called and what is used of it, or that nobody is signed in.
    pub about: String,
}

/// Another agent that can go on where a plan is used up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub pick: Pick,
    pub name: String,
    /// Of a hundred. Nothing: nobody said it.
    pub left: Option<u8>,
}

impl Desk {
    /// Nothing when this agent can have one sign-in, or its computer is too old for more.
    pub fn accounts(&self, h: usize, agent: &str) -> Option<&Accounts> {
        self.hosts.get(h)?.agents.iter().find(|it| it.name == agent)?.accounts.as_ref()
    }

    pub fn account_rows(&self, h: usize, agent: &str) -> Vec<Row> {
        let Some(all) = self.accounts(h, agent) else { return vec![] };
        let used = self.plans_at(h);
        let one = |it: &Account| {
            let used = used.iter().find(|used| used.agent == account_key(agent, &it.id));
            let limits = used.iter().flat_map(|it| &it.spans).filter(|it| it.model.is_empty()).map(|it| self.limit(it));
            let limits = limits.map(|it| format!("{} {}%", it.short, it.percent));
            let plan = used.map(|it| words::paid_plan(&it.plan)).filter(|it| !it.is_empty());
            let about = match it.signed_in {
                Some(false) => "not signed in".into(),
                _ => plan.into_iter().chain(limits).collect::<Vec<_>>().join(", "),
            };
            Row { is: it.clone(), uses: it.id == all.uses, about }
        };
        all.all.iter().map(one).collect()
    }

    /// What the person calls the one in use, or this session's. Nothing while there is only one.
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

    pub(crate) fn plan_in_use(&self, it: &Plan) -> bool {
        it.hosts.iter().any(|h| self.in_use(*h, &it.agent) == it.key)
    }

    /// This session stands at the limit of its plan, and there are several: where, and of which agent.
    pub fn switches_at(&self, thing: ThingId) -> Option<(usize, String)> {
        self.thing(thing)?.limit?;
        let (h, agent) = (self.host_of(thing.0)?, self.pick_of(thing)?.agent);
        self.accounts(h, &agent).filter(|it| it.several())?;
        Some((h, agent))
    }

    /// The other agents that can go on with this session while its plan is used up: signed in where it works, with something left
    /// for the model that each would take, and allowed to work here as this one is. Never one that the person is not asked
    /// about: a helper within its program, or somebody else's session.
    pub fn others_at(&self, thing: ThingId) -> Vec<Other> {
        let is = |it: &&Thing| it.limit.is_some() && it.is_thread() && !it.inside && !self.is_guest(thing);
        let (Some(it), Some(h)) = (self.thing(thing).filter(is), self.models_on(thing)) else { return vec![] };
        let own = if let Kind::Thread { pick } = &it.kind { pick.as_ref() } else { None };
        let own = it.at_it.as_ref().or(own).cloned().or_else(|| self.pick_for_new(self.host_for(thing)));
        let Some(own) = own.map(|it| of_account(&it.agent).0.to_owned()) else { return vec![] };
        let all = self.agents_for(thing).iter();
        let mut all = all.filter(|it| it.name != own && self.takes_over(thing, it)).peekable();
        // The list asks this of each session that stands at a limit, and most have nobody else.
        let lately = if all.peek().is_some() { self.used_lately(h) } else { vec![] };
        let one = |it: &AgentInfo| {
            let (pick, left) = self.has_left(h, it, &lately)?;
            Some(Other { pick, name: it.label.clone(), left })
        };
        all.filter_map(one).collect()
    }

    fn takes_over(&self, thing: ThingId, it: &AgentInfo) -> bool {
        // In a room with others only those work that keep to its folder and tell nothing of the person.
        let shared = self.company(thing).is_some();
        it.version.is_some()
            && it.signed_in == Some(true)
            && self.rests(thing, &it.name).is_none()
            && (!shared || it.can.rooms)
    }

    /// The model that this one would take, as the person used it last there, and how much of its plan is left, where somebody
    /// said so. With nothing left for that one it is the next. Nothing: for none of them.
    fn has_left(&self, h: usize, it: &AgentInfo, lately: &[Pick]) -> Option<(Pick, Option<u8>)> {
        let used =
            lately.iter().filter(|pick| pick.agent == it.name && models::offered(std::slice::from_ref(it), pick));
        let first = models::starting_with(it, models::start_models(it, self.now).next());
        used.chain([&first])
            .map(|pick| (pick, self.left_of_plan(h, it, pick)))
            .find(|(_, left)| *left != Some(0))
            .map(|(pick, left)| (pick.clone(), left))
    }

    /// So many of a hundred are left of the stretch that is the nearest to its end, of those that count this model.
    fn left_of_plan(&self, h: usize, it: &AgentInfo, pick: &Pick) -> Option<u8> {
        let id = pick.model.as_deref().unwrap_or_default();
        // Its short name can be one that says nothing.
        let is = it.models.iter().find(|it| it.id == id).and_then(|it| it.is.as_deref()).unwrap_or(id);
        let used = self.hosts[h].plans.iter().find(|used| used.agent == self.in_use(h, &it.name))?;
        // OMP has no plan of its own, only those of the makers that it is signed in with.
        let whose = nova_model::plan_of(id).map(nova_model::service);
        let theirs = used.others.iter().filter(|it| whose.as_ref() == Some(&it.of)).flat_map(|it| &it.spans);
        let counts = |it: &&Span| it.until.is_none_or(|until| until > self.now) && (it.counts(id) || it.counts(is));
        used.spans.iter().chain(theirs).filter(counts).map(|it| 100 - it.percent.min(100)).min()
    }

    /// A message waits here until the plan of its agent opens again, and goes by itself then: when that is, and how far the
    /// clock at the wall is ahead.
    pub fn waits_for_plan(&self, thing: ThingId) -> Option<(Ms, Ms)> {
        let it = self.thing(thing).filter(|it| it.waits && it.busy())?;
        Some((it.limit?.until?, self.ahead))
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
        if self.hosts[h].reach != crate::Reach::Here {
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
                DoAccount::Then { .. } | DoAccount::SignsOut { .. } => {}
            }
        }
        self.tell_do(h, Act::Account(it));
        self.another_is_in(h, &agent);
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
