//! What the page for agents says of each: what is left of a plan and when that resets, and which version each computer of the
//! person has. All of it is known already, and nobody is asked for it.

use nova_model::health::{Is, Part, Span};
use nova_model::{AgentInfo, Ms, account_key, service};

use crate::usage::plan_name;
use crate::{Absent, Desk, connected, words};

/// What is left of the stretch that is the nearest to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// Of a hundred.
    pub percent: u8,
    /// "resets in 1 h 48". Empty: nobody said it.
    pub until: String,
    /// Which stretch that is, and of which model where it counts one alone: "Week", "Gemini, 5 hours".
    pub of: String,
    /// When that was said, and whether it was today.
    pub at: Ms,
    pub today: bool,
}

impl Left {
    /// "39% left, resets Monday".
    pub fn says(&self) -> String {
        let left = format!("{}% left", self.percent);
        if self.until.is_empty() { left } else { format!("{left}, {}", self.until) }
    }
}

/// What is known of one sign-in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// "Max". Empty: nobody said it.
    pub name: String,
    pub left: Option<Left>,
    /// Why nothing newer came. Empty: it did, or nobody asked.
    pub no: String,
}

/// How the update of one agent stands that did not come yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Late {
    #[default]
    No,
    /// It comes by itself once nothing works with the one before.
    Waits,
    Failed,
}

/// What stands in the place of a version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instead {
    /// That computer, or the program there, did not say it yet.
    Checking,
    Silent,
    /// The person took it out of Nova there.
    Removed,
    /// It lies there, and Nova does not start it before the person adds it.
    Waits,
    Missing,
}

/// One agent on one computer of the person.
#[derive(Clone, Debug, PartialEq)]
pub struct There {
    pub computer: usize,
    pub nick: String,
    /// It is the computer at which one sits.
    pub here: bool,
    /// Empty: `instead` says why.
    pub version: String,
    pub instead: Option<Instead>,
    /// Empty: there is none.
    pub newer: String,
    pub renewing: bool,
    pub late: Late,
    /// What the person runs there in a terminal to bring it. Empty: there is nothing like that.
    pub renew: String,
    /// Nova brought this version today.
    pub today: bool,
    /// What is to be told of it: why it stays older, and which program counts where there are several.
    pub notes: Vec<String>,
    /// Nothing can be done there now.
    pub away: Option<Absent>,
}

fn notes(it: &AgentInfo) -> Vec<String> {
    let uses = (!it.others.is_empty()).then(|| format!("Nova uses {}", it.program));
    Some(it.stuck.clone()).filter(|it| !it.is_empty()).into_iter().chain(uses).collect()
}

fn late(it: &AgentInfo) -> Late {
    match () {
        () if it.stuck.is_empty() => Late::No,
        () if it.stuck == nova_model::waits_for_idle(&it.newer) => Late::Waits,
        () => Late::Failed,
    }
}

impl There {
    /// One press brings the newer one.
    pub fn updates(&self) -> bool {
        self.goes() && self.late == Late::No && !self.newer.is_empty()
    }

    /// One press tries again what failed.
    pub fn retries(&self) -> bool {
        self.goes() && self.late == Late::Failed && self.renew.is_empty()
    }

    fn goes(&self) -> bool {
        self.away.is_none() && !self.renewing && self.instead.is_none()
    }
}

impl Desk {
    /// Of this sign-in of this agent. `account` is empty where there can be only one.
    pub fn plan_in(&self, h: usize, agent: &str, account: &str) -> Plan {
        let key = account_key(agent, account);
        let Some(used) = self.hosts.get(h).and_then(|it| it.plans.iter().find(|it| it.agent == key)) else {
            return Plan::default();
        };
        Plan { name: plan_name(agent, &used.plan), left: self.nearest(&used.spans, used.at), no: used.no.clone() }
    }

    /// Of a provider that this agent is signed in to, by the id that its models begin with. Why nothing came is said of all of
    /// them at once.
    pub fn plan_of_provider(&self, h: usize, agent: &str, id: &str) -> Plan {
        let used = self.hosts.get(h).and_then(|it| it.plans.iter().find(|it| it.agent == agent));
        let name = service(id);
        let theirs = used.and_then(|used| Some((used.at, used.others.iter().find(|it| it.of == name)?)));
        theirs.map_or_else(Plan::default, |(at, it)| Plan {
            name: words::paid_plan(&it.plan),
            left: self.nearest(&it.spans, at),
            no: String::new(),
        })
    }

    /// What counts all models goes before what counts one of them.
    fn nearest(&self, all: &[Span], at: Ms) -> Option<Left> {
        let counts = |it: &&Span| it.until.is_none_or(|until| until > self.now());
        let (whole, one): (Vec<_>, Vec<_>) = all.iter().filter(counts).partition(|it| it.model.is_empty());
        let of = if whole.is_empty() { one } else { whole };
        let it = self.limit(of.into_iter().max_by_key(|it| it.percent)?);
        let of = if it.of_model { format!("{}, {}", it.name, it.stretch) } else { it.stretch };
        Some(Left { percent: 100 - it.percent.min(100), until: it.until, of, at, today: at >= self.today() })
    }

    /// This agent on each computer of the person, the one at which one sits first. Never that of somebody else.
    pub fn copies(&self, agent: &str) -> Vec<There> {
        let here = connected::here(self);
        let one = |(at, _)| {
            let it = self.agents_at(at).and_then(|all| all.iter().find(|it| it.name == agent));
            let (version, newer) =
                it.map(|it| (it.version.clone().unwrap_or_default(), it.newer.clone())).unwrap_or_default();
            There {
                computer: at,
                nick: self.nick(at),
                here: here == Some(at),
                version,
                instead: self.instead(at, agent, it),
                newer,
                renewing: it.is_some_and(|it| it.renewing),
                late: it.map_or(Late::No, late),
                renew: it.map_or_else(String::new, |it| it.renew.clone()),
                today: it.and_then(|it| it.renewed).is_some_and(|since| since >= self.today()),
                notes: it.map_or(vec![], notes),
                away: self.absent(at),
            }
        };
        let mut all: Vec<_> = self.own_computers().into_iter().map(one).collect();
        all.sort_by_key(|it| !it.here);
        all
    }

    fn instead(&self, h: usize, agent: &str, it: Option<&AgentInfo>) -> Option<Instead> {
        let silent = || {
            let said = self.health(h, &Part::Agent(agent.into())).map(|it| it.1.is);
            if matches!(said, Some(Is::Silent | Is::Wrong)) { Instead::Silent } else { Instead::Checking }
        };
        Some(match it {
            _ if self.agents_at(h).is_none() => Instead::Checking,
            Some(it) if it.waits && !it.out => Instead::Waits,
            _ if self.is_out(h, agent) => Instead::Removed,
            Some(it) if it.version.as_deref() == Some("") => silent(),
            Some(it) if it.version.is_some() => return None,
            _ => Instead::Missing,
        })
    }

    /// The computers of the person on which one press brings a newer one of this agent, this one first.
    pub fn updates_of(&self, agent: &str) -> Vec<usize> {
        self.copies(agent).into_iter().filter(There::updates).map(|it| it.computer).collect()
    }

    /// The agents for which that is so anywhere.
    pub fn updates(&self) -> Vec<String> {
        let mut all: Vec<String> = vec![];
        for (at, _) in self.own_computers() {
            for it in self.agents_at(at).unwrap_or_default() {
                if !all.contains(&it.name) && !self.updates_of(&it.name).is_empty() {
                    all.push(it.name.clone());
                }
            }
        }
        all
    }

    pub fn renew_everywhere(&mut self, agent: &str) {
        self.updates_of(agent).into_iter().for_each(|at| self.renew(at, agent));
    }

    /// The same, and where it failed before it is tried again.
    pub fn retry_everywhere(&mut self, agent: &str) {
        let all = self.copies(agent).into_iter().filter(|it| it.updates() || it.retries());
        all.map(|it| it.computer).collect::<Vec<_>>().into_iter().for_each(|at| self.renew(at, agent));
    }
}
