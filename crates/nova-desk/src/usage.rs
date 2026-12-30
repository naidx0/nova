//! What is used of the plans, as the computers heard it.

use crate::{
    Asked, Desk, Host, Reach, Show, View,
    known::{known, pays},
    models::models,
    sorts::Named,
    words,
};
use nova_model::{
    Get, Ms, ThingId,
    brain::LETTERS,
    health::{Amount, Span, Spending, Theirs, Untold, Used, Whose},
    of_account, prices,
};
use std::{cmp::Reverse, collections::BTreeMap};

/// From here on a stretch is nearly used up.
const NEARLY: u8 = 90;
const HOUR: Ms = 3_600_000;
const DAY: Ms = 24 * HOUR;
/// Two computers that say the same moment for one stretch have the same plan. Some programs count seconds from now.
const SAME: Ms = 2 * 60_000;
/// What was said so long ago says so, and is asked again when somebody looks.
const LONG_AGO: Ms = words::OLD;
/// So many days are counted, today with them, and so many models are named.
const DAYS: Ms = 7;
const MOST: usize = 3;
const SESSIONS: usize = 5;

/// The tokens of one agent, all that it processed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub today: String,
    pub week: String,
    /// Those that used the most in these days.
    pub models: Vec<(String, String)>,
    /// And the sessions, those that are still there.
    pub sessions: Vec<(ThingId, String, String)>,
}

/// Recorded token bins in chronological order. An empty agent denotes the total.
pub struct Series {
    pub agent: String,
    pub name: String,
    pub bins: Vec<Much>,
    /// So much of it in sessions that Nova did not have.
    pub elsewhere: u64,
    /// Of that, what may have been in Nova all the same.
    pub unsure: u64,
    /// Nothing when no computer counts them.
    pub sessions: u64,
    /// What was used most first.
    pub models: Vec<Model>,
}

/// What one model took, whatever its program calls it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    /// "Anthropic", whichever program asked it. Empty when nobody knows.
    pub maker: &'static str,
    pub much: Much,
}

/// Everything that was processed, by its kinds, and what it costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Much {
    /// Read again from the cache.
    pub again: u64,
    /// Read for the first time.
    pub read: u64,
    /// Read, and put into the cache.
    pub kept: u64,
    pub wrote: u64,
    /// Of what it wrote.
    pub thought: u64,
    /// Read for the first time or written, and nobody said which.
    pub untold: u64,
    /// Of these kinds some answers did not say how much there was. Where such a number is 0 nobody knows it at all.
    pub misses: Untold,
    /// At the list prices, in millionths of a dollar.
    pub cost: u64,
    /// So many of the tokens are of models that have no known price. They are not in the cost.
    pub unpriced: u64,
}

impl Much {
    fn of(it: &Spending) -> Self {
        let apart = it.kept + it.wrote;
        let (told, rest) = (apart > 0 && !it.untold.wrote, it.tokens.saturating_sub(apart));
        // What its program itself said that it cost is better than nothing.
        let price = it.price.or(Some(it.cost).filter(|it| *it > 0));
        Self {
            again: it.cached,
            read: if told { rest } else { 0 },
            kept: it.kept,
            wrote: it.wrote,
            thought: it.thought,
            untold: if told { 0 } else { rest },
            misses: it.untold,
            cost: price.unwrap_or_default(),
            unpriced: if price.is_none() { it.tokens + it.cached } else { 0 },
        }
    }

    pub fn tokens(&self) -> u64 {
        self.again + self.read + self.kept + self.wrote + self.untold
    }

    /// "$13,202", "at least $2.97" when some of it has no known price, and nothing when none of it has one.
    pub fn costs(&self) -> Option<String> {
        let cost = words::dollars(self.cost);
        match self.unpriced {
            0 => (self.tokens() > 0).then_some(cost),
            some if some >= self.tokens() => None,
            _ if cost.starts_with("under") => Some("more than $0".into()),
            _ => Some(format!("at least {cost}")),
        }
    }
}

impl std::ops::AddAssign for Much {
    fn add_assign(&mut self, it: Self) {
        self.again += it.again;
        self.read += it.read;
        self.kept += it.kept;
        self.wrote += it.wrote;
        self.thought += it.thought;
        self.untold += it.untold;
        self.misses = Untold::of(self.misses.bits() | it.misses.bits());
        self.cost += it.cost;
        self.unpriced += it.unpriced;
    }
}

impl std::iter::Sum for Much {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::default(), |mut sum, it| {
            sum += it;
            sum
        })
    }
}

/// One stretch of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// "5 hours", "Week", or the one model that it counts.
    pub name: String,
    /// The same where there is little room: "5 h".
    pub short: String,
    /// How long it is, also of one model: "5 hours".
    pub stretch: String,
    pub percent: u8,
    /// When it begins anew: "new in 1 h 48", "Monday".
    pub until: String,
    pub nearly: bool,
    /// It is over, and nobody has said since that any of the next one is used.
    pub anew: bool,
    /// It counts one model only.
    pub of_model: bool,
    /// Nothing where nobody said when it began.
    pub even: Option<Even>,
}

/// Where a stretch would stand if it was used evenly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Even {
    /// So much of its time is over, of ten thousand.
    pub part: u16,
    /// "34% used, 71% of the week is over: at this pace it lasts."
    pub says: String,
}

impl Limit {
    /// The name, which can be cut, and the stretch behind it, which tells two of one name apart.
    pub fn parts(&self) -> (&str, &str) {
        let name = self.name.strip_suffix(&self.short).filter(|it| self.of_model && it.ends_with(", "));
        name.map_or((&self.name, ""), |it| (it.trim_end(), &self.short))
    }
}

/// What a plan counts in a unit of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extra {
    /// "Extra usage", "Credits".
    pub name: String,
    /// "$12.50 of $50", "42 left".
    pub says: String,
    /// As in `Limit`.
    pub until: String,
}

/// The plan of another maker that a program is signed in with: "Claude, Max 5x".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Other {
    /// Or whose cards it spends: "Uses Codex". Then its numbers stand there.
    pub name: String,
    /// "not the account of Claude Code", so that nobody takes it for the same.
    pub about: String,
    pub limits: Vec<Limit>,
    pub extras: Vec<Extra>,
}

/// A plan and what is used of it, as one of the computers heard it last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub agent: String,
    /// The same with the account, as its computer names it.
    pub key: String,
    pub name: String,
    /// What the person calls the account, when there are several.
    pub account: Option<String>,
    /// The subscription name shown by the provider.
    pub plan: String,
    /// When that was said.
    pub at: Ms,
    /// Where it is used, when the same maker has another plan elsewhere.
    pub computer: Option<String>,
    pub limits: Vec<Limit>,
    pub extras: Vec<Extra>,
    /// The plans that it spends and that have a card of their own: "Codex, Work, ChatGPT Pro".
    pub uses: Vec<String>,
    pub others: Vec<Other>,
    /// Why it did not say anything newer, in its own words.
    pub no: String,
    /// Nothing when no turn said what it used.
    pub tokens: Option<Tokens>,
    pub(crate) hosts: Vec<usize>,
}

impl Plan {
    /// What stands beside its name when that was said so long ago: how long, once it is a while, and else the plan itself.
    pub fn about(&self, ms: Ms) -> String {
        words::aged(ms, &self.plan)
    }
}

impl Desk {
    /// Asks the programs on each of them what is used of their plans now, and not when somebody worked there last.
    pub fn ask_plans(&mut self) {
        self.own_here().into_iter().for_each(|h| self.ask_plans_at(h));
    }

    /// The same where this one plan is used. A computer asks all its programs at once.
    pub fn ask_plan(&mut self, key: &str) {
        let has = |h: &usize| self.hosts[*h].plans.iter().any(|it| it.agent == key);
        let all: Vec<_> = self.own_here().into_iter().filter(has).collect();
        all.into_iter().for_each(|h| self.ask_plans_at(h));
    }

    fn ask_plans_at(&mut self, h: usize) {
        if !self.asks_plans(h) {
            self.hosts[h].plans_asked = Some(self.now);
            self.ask(h, Asked::Plans, Get::Plans);
            self.show(Show::Computers);
        }
    }

    pub(crate) fn asks_plans(&self, h: usize) -> bool {
        self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Plans))
    }

    /// Whether what was used is being asked. What ends meanwhile may not be in the answer.
    pub fn asks_spent(&self) -> bool {
        self.asked.values().any(|(_, asked)| matches!(asked, Asked::Spent))
    }

    /// The person looks this way. Numbers that are old are asked again, and a computer that was asked just now is not.
    pub fn plans_again(&mut self) {
        let old = |at: Ms| self.now - at >= LONG_AGO;
        let due =
            |it: &Host| it.plans_asked.is_none_or(old) && (it.plans.is_empty() || it.plans.iter().any(|it| old(it.at)));
        if self.own_here().into_iter().any(|h| due(&self.hosts[h])) {
            self.ask_plans();
        }
    }

    /// Asks what the turns of the last days used.
    pub fn ask_spent(&mut self) {
        for h in self.own_here() {
            if !self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Spent)) {
                self.ask(h, Asked::Spent, Get::Spent { since: self.now - 90 * DAY });
                self.ask_logged(h);
            }
        }
    }

    /// And what the agents' programs wrote down of it. That takes several questions the first time.
    pub(crate) fn ask_logged(&mut self, h: usize) {
        if !self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Logged)) {
            self.ask(h, Asked::Logged, Get::Logged { since: self.now - 90 * DAY });
        }
    }

    /// How much of the logs is read, of a hundred, while one of the computers is still at it.
    pub fn logs_read(&self) -> Option<u8> {
        let reads = |h: &usize| self.asked.values().any(|(at, asked)| at == h && matches!(asked, Asked::Logged));
        (0..self.hosts.len())
            .filter(|h| self.counts(*h) && reads(h))
            .map(|h| self.hosts[h].logged.read)
            .min()
            .filter(|it| *it < 100)
    }

    /// "Claude Code from 28 November on": of whom something is missing in what was used since `start`, and which day is the
    /// first that is whole. Its program had deleted what was before that.
    pub fn whole_from(&self, start: Ms) -> Option<String> {
        let mut days = BTreeMap::new();
        for it in (0..self.hosts.len()).filter(|h| self.counts(*h)).flat_map(|h| &self.hosts[h].logged.begins) {
            let day = (it.at + self.ahead - 1).div_euclid(DAY) + 1;
            if it.at > start && it.at < self.now {
                let latest = days.entry(of_account(&it.agent).0).or_insert(day);
                *latest = day.max(*latest);
            }
        }
        let says = |(agent, day)| format!("{} from {} on", self.maker(agent), date(day));
        let all: Vec<_> = days.into_iter().map(says).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// All that was used there, and whether that was in Nova.
    pub(crate) fn spent_at(&self, h: usize) -> impl Iterator<Item = (&Spending, bool)> {
        let Host { spent, logged, .. } = &self.hosts[h];
        let nova = spent.iter().flatten().chain(&logged.gone).map(|it| (it, true));
        nova.chain(logged.elsewhere.iter().map(|it| (it, false)))
    }

    /// Whether any of the computers has said what was used. Until then nothing is no number.
    pub fn spent_known(&self) -> bool {
        (0..self.hosts.len()).any(|h| self.counts(h) && self.hosts[h].spent.is_some())
    }

    /// Count each turn once even when several accounts or plans share a provider.
    /// The display supplies chronological, inclusive bin starts in local time.
    pub fn usage_history(&self, starts: &[Ms]) -> Vec<Series> {
        let mut rows = vec![Series {
            agent: String::new(),
            name: "All providers".into(),
            bins: vec![Much::default(); starts.len()],
            elsewhere: 0,
            unsure: 0,
            sessions: 0,
            models: Vec::new(),
        }];
        let Some(&first) = starts.first() else { return rows };
        let mut providers = BTreeMap::new();
        for host in (0..self.hosts.len()).filter(|h| self.counts(*h)) {
            for (it, nova) in self.spent_at(host) {
                if it.at < first || it.at > self.now || it.tokens + it.cached == 0 {
                    continue;
                }
                let bin = starts.partition_point(|&start| start <= it.at) - 1;
                let agent = of_account(&it.agent).0;
                let much = Much::of(it);
                let (counts, elsewhere, models) =
                    providers.entry(agent).or_insert_with(|| (vec![Much::default(); starts.len()], 0, BTreeMap::new()));
                counts[bin] += much;
                rows[0].bins[bin] += much;
                if !nova {
                    *elsewhere += much.tokens();
                    rows[0].elsewhere += much.tokens();
                }
                *models.entry(it.model.as_str()).or_insert_with(Much::default) += much;
            }
        }
        let unsure = (0..self.hosts.len()).filter(|h| self.counts(*h)).flat_map(|h| &self.hosts[h].logged.unsure);
        let unsure: Vec<_> = unsure.filter(|it| (first..=self.now).contains(&it.at)).collect();
        rows[0].unsure = unsure.iter().map(|it| it.tokens + it.cached).sum();
        let ran = (0..self.hosts.len()).filter(|h| self.counts(*h)).flat_map(|h| &self.hosts[h].logged.sessions);
        let ran: Vec<_> = ran.filter(|it| (first..=self.now).contains(&it.at)).collect();
        rows[0].sessions = ran.iter().map(|it| it.many).sum();
        for (agent, (bins, elsewhere, ids)) in providers {
            let unsure = unsure.iter().filter(|it| of_account(&it.agent).0 == agent);
            let unsure = unsure.map(|it| it.tokens + it.cached).sum();
            let sessions = ran.iter().filter(|it| of_account(&it.agent).0 == agent).map(|it| it.many).sum();
            // Two of its names for one model are one line.
            let mut models = BTreeMap::new();
            for (id, n) in ids {
                let name = if id.is_empty() { "Unspecified model".into() } else { self.model_named(agent, id) };
                let one = Model { name: name.clone(), maker: prices::maker(id), much: Much::default() };
                models.entry(name).or_insert(one).much += n;
            }
            let mut models: Vec<_> = models.into_values().collect();
            models.sort_by_key(|it| Reverse(it.much.tokens()));
            rows.push(Series {
                agent: agent.into(),
                name: self.maker(agent),
                bins,
                elsewhere,
                unsure,
                sessions,
                models,
            });
        }
        rows[1..].sort_by_cached_key(|it| (Reverse(it.bins.iter().copied().sum::<Much>().tokens()), it.name.clone()));
        rows
    }

    fn tokens(&self, agent: &str, hosts: &[usize]) -> Option<Tokens> {
        let today = (self.now + self.ahead).div_euclid(DAY) * DAY - self.ahead;
        let all = hosts.iter().flat_map(|h| self.hosts[*h].spent.iter().flatten());
        self.totals(all.filter(|it| it.agent == agent && it.at >= today - (DAYS - 1) * DAY), today)
    }

    fn totals<'a>(&self, all: impl Iterator<Item = &'a Spending>, today: Ms) -> Option<Tokens> {
        let mut all = all.peekable();
        all.peek()?;
        let (mut day, mut week) = (0, 0);
        let mut sessions: BTreeMap<ThingId, u64> = BTreeMap::new();
        let mut ids = BTreeMap::new();
        for it in all {
            let tokens = it.tokens + it.cached;
            week += tokens;
            if it.at >= today {
                day += tokens;
            }
            if let Some(thing) = it.thing {
                *sessions.entry(thing).or_default() += tokens;
            }
            if !it.model.is_empty() {
                *ids.entry((of_account(&it.agent).0, it.model.as_str())).or_insert(0u64) += tokens;
            }
        }
        let mut sessions: Vec<_> = sessions.into_iter().filter(|(id, _)| self.thing(*id).is_some()).collect();
        sessions.sort_by_key(|(_, tokens)| std::cmp::Reverse(*tokens));
        sessions.truncate(SESSIONS);
        let mut models: BTreeMap<String, u64> = BTreeMap::new();
        for ((agent, model), count) in ids {
            *models.entry(self.model_named(agent, model)).or_default() += count;
        }
        let mut models: Vec<_> = models.into_iter().collect();
        models.sort_by_key(|(_, tokens)| std::cmp::Reverse(*tokens));
        models.truncate(MOST);
        Some(Tokens {
            today: words::tokens(day),
            week: words::tokens(week),
            models: models.into_iter().map(|(name, tokens)| (name, words::tokens(tokens))).collect(),
            sessions: sessions
                .into_iter()
                .map(|(thing, tokens)| (thing, self.look(View::Thing(thing)).name.into(), words::tokens(tokens)))
                .collect(),
        })
    }

    /// As the list calls it, on any of the computers.
    fn model_named(&self, agent: &str, id: &str) -> String {
        let listed = self
            .hosts
            .iter()
            .map(|h| models(&h.agents))
            .find_map(|all| Named::find(&all, agent, id).map(|i| all[i].name.clone()));
        listed.unwrap_or_else(|| model_name(id))
    }

    /// The person's own computers that answer.
    pub(crate) fn own_here(&self) -> Vec<usize> {
        (0..self.hosts.len()).filter(|h| self.counts(*h) && self.hosts[*h].reach == Reach::Here).collect()
    }

    pub(crate) fn counts(&self, h: usize) -> bool {
        !self.hosts[h].room() && !self.hosts[h].over
    }

    /// What is used of the plans of all computers, each plan once.
    /// Why there is none.
    pub fn no_plan(&self) -> String {
        match self.hosts.iter().position(|it| it.road.as_deref() == Some(crate::HERE)) {
            Some(h) if self.away(h) => {
                format!("{}. How much of your plans is used shows when it is back.", self.who_is_away(h))
            }
            _ => crate::words::NO_PLAN.into(),
        }
    }

    pub fn plans(&self) -> Vec<Plan> {
        let mut plans = self.plan_limits();
        for plan in &mut plans {
            plan.tokens = self.tokens(&plan.key, &plan.hosts);
        }
        plans
    }

    /// The footer redraws often. The session and model totals belong in Usage.
    pub fn plan_limits(&self) -> Vec<Plan> {
        self.limits_of(false)
    }

    /// `over`: also the stretches that are over since, so that each keeps its place until its maker says a new one.
    pub(crate) fn limits_of(&self, over: bool) -> Vec<Plan> {
        let heard = |h: usize| match over {
            true => {
                let says = |it: &&Used| !it.spans.is_empty() || !it.amounts.is_empty() || !it.others.is_empty();
                self.hosts[h].plans.iter().filter(says).cloned().collect()
            }
            false => self.plans_at(h),
        };
        // Whose numbers they are is the last.
        let mut all: Vec<(Vec<usize>, Used, usize)> = vec![];
        // What was taken out here has no numbers here, whatever another computer says.
        let local = crate::connected::here(self);
        let out = |h: usize, it: &Used| {
            let agent = of_account(&it.agent).0;
            [Some(h), local].into_iter().flatten().any(|h| self.is_out(h, agent))
        };
        for h in (0..self.hosts.len()).filter(|h| self.counts(*h)) {
            for it in heard(h).into_iter().filter(|it| !out(h, it)) {
                match all.iter_mut().find(|(_, old, _)| same_plan(old, &it)) {
                    Some((hosts, old, by)) => {
                        hosts.push(h);
                        if it.at > old.at {
                            (*old, *by) = (it, h);
                        }
                    }
                    None => all.push((vec![h], it, h)),
                }
            }
        }
        all.sort_by(|a, b| a.1.agent.cmp(&b.1.agent));
        let several = |agent: &str| all.iter().filter(|(_, it, _)| it.agent == agent).count() > 1;
        let account = |h: usize, key: &str| {
            let (agent, id) = of_account(key);
            Some(self.accounts(h, agent)?.called(id)?.to_owned())
        };
        // Only where the other card is there to be seen.
        let same = |(by, it): (usize, &Theirs)| {
            let Whose::Same(key) = &it.whose else { return None };
            let (_, other, _) = all.iter().find(|(hosts, one, _)| one.agent == *key && hosts.contains(&by))?;
            if other.spans.is_empty() && other.amounts.is_empty() {
                return None;
            }
            // Its plan stands on that card.
            let see = [Some(self.maker(of_account(key).0)), account(by, key)];
            Some(see.into_iter().flatten().collect::<Vec<_>>().join(", "))
        };
        let theirs = |it: &Theirs, at: Ms| Other {
            name: [&*it.of, &*it.plan].join(", ").trim_end_matches(", ").into(),
            about: match &it.whose {
                Whose::Another(agent) => format!("not the account of {}", self.maker(agent)),
                _ => String::new(),
            },
            limits: self.limits(&it.spans, at),
            extras: self.extras(&it.amounts),
        };
        // Where there are several, and where it is not here. This one first, when it has it.
        let on = |it: &Used, hosts: &[usize]| {
            let h = local.filter(|h| hosts.contains(h)).unwrap_or(hosts[0]);
            (several(&it.agent) || local.is_some_and(|local| local != h)).then(|| self.nick(h))
        };
        let one = |(hosts, it, by): &(Vec<usize>, Used, usize)| Plan {
            name: self.maker(of_account(&it.agent).0),
            account: account(hosts[0], &it.agent),
            plan: plan_name(of_account(&it.agent).0, &it.plan),
            at: it.at,
            computer: on(it, hosts),
            limits: self.limits(&it.spans, it.at),
            extras: self.extras(&it.amounts),
            uses: it.others.iter().filter_map(|one| same((*by, one))).collect(),
            others: it.others.iter().filter(|one| same((*by, *one)).is_none()).map(|one| theirs(one, it.at)).collect(),
            no: it.no.clone(),
            tokens: None,
            hosts: hosts.clone(),
            agent: of_account(&it.agent).0.into(),
            key: it.agent.clone(),
        };
        all.iter().map(one).collect()
    }

    /// A model, or a group of them, that counts in several stretches has the stretch beside its name: "Gemini, 5 h".
    /// They were said at `at`.
    fn limits(&self, all: &[Span], at: Ms) -> Vec<Limit> {
        let again = |it: &Span| !it.model.is_empty() && all.iter().filter(|one| one.model == it.model).count() > 1;
        let one = |it: &Span| {
            let one = Limit { even: self.even(it, at), ..self.limit(it) };
            if again(it) { Limit { name: format!("{}, {}", one.name, one.short), ..one } } else { one }
        };
        all.iter().map(one).collect()
    }

    /// How far it is, and how long what is left lasts at the pace at which the rest went.
    fn even(&self, it: &Span, at: Ms) -> Option<Even> {
        let (minutes, until) = (it.minutes?, it.until?);
        let (long, at) = (Ms::from(minutes) * 60_000, at.min(self.now));
        let (begin, used) = (until - long, Ms::from(it.percent));
        // One that nobody used yet begins with the next word, and some programs say of it when it would end if that was now.
        let begun = used > 0 || begin + SAME < at;
        if long == 0 || !begun || !(begin..until).contains(&self.now) {
            return None;
        }
        let over = self.now - begin;
        let name = match minutes {
            1_440 => "day".into(),
            10_080 => "week".into(),
            m if month(m) => "month".into(),
            m if m.is_multiple_of(1_440) => format!("{} days", m / 1_440),
            m if m.is_multiple_of(60) => format!("{} hours", m / 60),
            m => format!("{m} minutes"),
        };
        let mut says = format!("{used}% used, {}% of the {name} is over", over * 100 / long);
        // Of a beginning, and of what is used up, there is no pace.
        let went = at - begin;
        if went * 20 >= long && used < 100 {
            match (used > 0).then(|| begin + went * 100 / used.max(1)).filter(|end| *end < until) {
                Some(end) if end <= self.now => {}
                Some(end) => says += &format!(": at this pace it ends about {}", self.about(end, long)),
                None => says += ": at this pace it lasts",
            }
        }
        Some(Even { part: (over * 10_000 / long) as u16, says: says + "." })
    }

    /// "14:00", "Tuesday 14:00", "23 December": as exactly as it can be known of a stretch that is so long.
    pub(crate) fn about(&self, at: Ms, long: Ms) -> String {
        let step = if long > DAY { HOUR } else { HOUR / 6 };
        let wall = (at + self.ahead + step / 2).div_euclid(step) * step;
        match wall.div_euclid(DAY) - (self.now + self.ahead).div_euclid(DAY) {
            ..=0 => words::hour(wall),
            1..=6 => format!("{} {}", weekday(wall.div_euclid(DAY)), words::hour(wall)),
            _ => date(wall.div_euclid(DAY)),
        }
    }

    pub(crate) fn limit(&self, it: &Span) -> Limit {
        let days = |m: u32| words::many(m as usize / 1440, "day", "days");
        let (name, short) = match it.minutes {
            None => ("Plan".into(), "Plan".into()),
            Some(10_080) => ("Week".into(), "Week".into()),
            Some(m) if month(m) => ("Month".into(), "Month".into()),
            Some(m) if m.is_multiple_of(1440) => (days(m), days(m)),
            Some(m) if m.is_multiple_of(60) => (words::many(m as usize / 60, "hour", "hours"), format!("{} h", m / 60)),
            Some(m) => (format!("{m} min"), format!("{m} min")),
        };
        let anew = it.until.is_some_and(|until| until <= self.now);
        let percent = if anew { 0 } else { it.percent };
        Limit {
            name: if it.model.is_empty() { name.clone() } else { it.model.clone() },
            short,
            stretch: name,
            percent,
            until: it.until.filter(|_| !anew).map(|at| self.anew(at)).unwrap_or_default(),
            nearly: percent >= NEARLY,
            anew,
            of_model: !it.model.is_empty(),
            even: None,
        }
    }

    fn extras(&self, all: &[Amount]) -> Vec<Extra> {
        all.iter().filter_map(|it| self.extra(it)).collect()
    }

    /// What its program did not say is left out, and is not nothing.
    fn extra(&self, it: &Amount) -> Option<Extra> {
        let anew = it.until.is_some_and(|until| until <= self.now);
        // Of a stretch that is over only how much it allows still counts.
        let (used, left) = if anew { (None, None) } else { (it.used, it.left) };
        let counted = matches!(&*it.unit, "" | "credits" | "requests");
        let named = !it.name.is_empty() || it.minutes.is_some();
        let name = match it.minutes {
            _ if !it.name.is_empty() => it.name.clone(),
            Some(_) => self.limit(&Span { minutes: it.minutes, model: String::new(), percent: 0, until: None }).name,
            None if it.unit.is_empty() => "Plan".into(),
            None if counted => words::capital(&it.unit),
            None => "Money".into(),
        };
        let bare = |n: u64| if counted { words::thousandths(n) } else { words::money(n, &it.unit) };
        let with = |n: u64| match &*it.unit {
            "" => bare(n),
            // Its name says it already.
            _ if !counted || !named => bare(n),
            unit => format!("{} {}", bare(n), if n == 1_000 { unit.trim_end_matches('s') } else { unit }),
        };
        let says = match (used, it.of, left) {
            (Some(used), Some(of), _) => format!("{} of {}", bare(used), with(of)),
            (None, Some(of), Some(left)) => format!("{} of {} left", bare(left), with(of)),
            (_, None, Some(left)) => format!("{} left", with(left)),
            (Some(used), None, None) => format!("{} used", with(used)),
            (None, Some(of), None) => format!("up to {}", with(of)),
            (None, None, None) => return None,
        };
        let until = it.until.map(|at| if anew { "new again".into() } else { self.anew(at) });
        Some(Extra { name, says, until: until.unwrap_or_default() })
    }

    fn anew(&self, at: Ms) -> String {
        // The minute that has begun counts, so that it never says that it is now while it is not.
        let left = (at - self.now + 59_999).div_euclid(60_000).max(1);
        match left {
            m if m < 60 => format!("new in {m} min"),
            m if m < 24 * 60 => format!("new in {} h {:02}", m / 60, m % 60),
            m if m < 7 * 24 * 60 => format!("new {}", weekday((at + self.ahead).div_euclid(DAY))),
            _ => format!("new {}", date((at + self.ahead).div_euclid(DAY))),
        }
    }

    /// What the person pays for, else what it calls itself on any of the computers. One may have removed it since.
    pub(crate) fn maker(&self, agent: &str) -> String {
        let label = || self.hosts.iter().flat_map(|h| &h.agents).find(|it| it.name == agent);
        if agent == LETTERS {
            return "Reading letters".into();
        }
        known(agent)
            .map(|it| it.label.to_owned())
            .or_else(|| label().map(|it| it.label.clone()))
            .or_else(|| nova_model::gone(agent).map(Into::into))
            .unwrap_or_else(|| words::capital(agent))
    }
}

/// The shortest has 28 days.
fn month(minutes: u32) -> bool {
    minutes.is_multiple_of(1_440) && (28..=31).contains(&(minutes / 1_440))
}

/// "ChatGPT Plus", as the person pays for it.
pub(crate) fn plan_name(agent: &str, plan: &str) -> String {
    [pays(agent), &words::paid_plan(plan)].join(" ").trim().to_owned()
}

/// The same plan, seen from two computers: it begins anew at the same moments.
fn same_plan(a: &Used, b: &Used) -> bool {
    let of = |all: &Used, like: &Span| {
        all.spans.iter().find(|it| (it.minutes, &it.model) == (like.minutes, &like.model)).and_then(|it| it.until)
    };
    let both = a.spans.iter().filter_map(|it| Some((it.until?, of(b, it)?)));
    // The longest says it best: a short one that nobody uses begins with the next word.
    let last = both.max_by_key(|(at, _)| *at);
    a.agent == b.agent && last.is_none_or(|(a, b)| (a - b).abs() <= SAME)
}

/// `day` is counted from 1970, which began on a Thursday.
pub fn weekday(day: i64) -> &'static str {
    ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][day.rem_euclid(7) as usize]
}

/// "23 December". The years are counted from March, so that the day of a leap year is the last one.
pub(crate) fn date(day: i64) -> String {
    const NAMES: [&str; 12] = [
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
        "January",
        "February",
    ];
    let of_era = (day + 719_468).rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    format!("{} {}", of_year - (153 * month + 2) / 5 + 1, NAMES[month as usize])
}

/// A model that no list has a name for, by its id: "claude-opus-5-6[1m]" is "Opus 5.6", "gpt-6.2-sol" is "GPT-6.2 Sol".
pub(crate) fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id);
    let id = id.rsplit('/').next().unwrap_or(id);
    let id = id.strip_prefix("claude-").unwrap_or(id);
    let number = |it: &str| it.starts_with(|c: char| c.is_ascii_digit());
    let mut name = String::new();
    let mut before = "";
    for part in id.split('-').filter(|it| !(it.len() == 8 && it.bytes().all(|b| b.is_ascii_digit()))) {
        let between = match before {
            "" => "",
            "gpt" => "-",
            it if number(it) && number(part) => ".",
            _ => " ",
        };
        name.push_str(between);
        name.push_str(&if part == "gpt" { "GPT".into() } else { words::capital(part) });
        before = part;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_days_are_short_and_right() {
        for (id, says) in [
            ("claude-opus-5-6[1m]", "Opus 5.6"),
            ("claude-haiku-5-5-20260801", "Haiku 5.5"),
            ("gpt-6.2-sol", "GPT-6.2 Sol"),
            ("ollama/qwen4", "Qwen4"),
        ] {
            assert_eq!(model_name(id), says);
        }
        for (day, says) in [(0, "1 January"), (20_445, "23 December"), (19_782, "29 February"), (19_783, "1 March")] {
            assert_eq!(date(day), says);
        }
        // 23 December 2025 was a Tuesday.
        assert_eq!(weekday(20_445), "Tuesday");
    }
}
