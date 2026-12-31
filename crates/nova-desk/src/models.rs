//! Choosing who answers: the list under its programs, the search and the steps of effort.

use std::collections::{HashMap, HashSet};

use crate::connected::{self, Does as Way, Row};
use crate::known;
use crate::sorts::{Groups, Named, parts};
use crate::{
    Desk, Need, Reach, Show, View,
    acts::Slip,
    usage::{date, model_name},
    words,
};
use nova_model::health::{self, First, Is};
<<<<<<< the-base
use nova_model::{Act, AgentInfo, Does, Kind, ModelInfo, Ms, Pick, Retires, Thing, ThingId};
||||||| 993d694b1b
use nova_model::{Act, AgentInfo, Does, Kind, Ms, Pick, Retires, Thing, ThingId};
=======
use nova_model::{Accounts, Act, AgentInfo, Does, Kind, Ms, Pick, Retires, Thing, ThingId};
>>>>>>> as-it-was

/// The favourites are kept under this name.
pub(crate) const STARS: &str = "stars.json";

/// A favourite: the program and the model, none for the one that the program takes by itself.
pub(crate) type Star = (String, Option<String>);

/// So long a message waits for the first agent to say whether it can answer. Then the person is asked who should, and the
/// agent again.
const WAITS: Ms = 10_000;
/// With more models than this one looks for the ones one uses: so many of those stand on top, and each provider is one line, of
/// which one is open.
const LONG: usize = 14;
const LAST: usize = 4;
/// So often an agent that says nothing is asked again at once.
pub(crate) const AGAIN: u8 = 3;
const DAY: Ms = 24 * 3_600_000;

/// A model an agent on this computer offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// The computer that offers it, by its number in the desk.
    pub computer: usize,
    /// What a `Pick` holds, and what people call that program.
    pub agent: String,
    pub program: String,
    /// Its program is here, and does not say that nobody is.
    pub signed_in: bool,
    /// None: the program decides.
    pub id: Option<String>,
    pub name: String,
    pub efforts: Vec<String>,
    /// The step it takes when nobody chooses one: what its program says, or else the one in the middle, as Nova begins.
    pub usual: usize,
    /// "retires 23 December, then GPT-6.2 Sol". Nothing: nobody says that it goes.
    pub retires: String,
}

/// A program that is there, with all that it offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub computer: usize,
    /// Its place among the agents of that computer, as `Row::Agent` has it.
    pub at: usize,
    pub agent: String,
    pub label: String,
    /// The account of this session, when it has several.
    pub whose: String,
    /// One can choose what it offers.
    pub usable: bool,
<<<<<<< the-base
    /// What is in the way: it is signed out, or does not say. And the one thing to do about that, where it can be done from
    /// here. Of OMP it is always one more plan.
||||||| 993d694b1b
    /// What is in the way: it is signed out, or old. And the one thing to do about that, where it can be done from here.
=======
    /// What is in the way: it is signed out, or does not say. And the one thing to do about that, where it can be done from
    /// here.
>>>>>>> as-it-was
    pub says: String,
    pub does: Option<(&'static str, Way)>,
}

/// A key while the search has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Enter,
}

/// The list while it is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choosing {
    pub thing: ThingId,
    /// For the message that is being changed there, and not for what comes.
    pub waits: bool,
    /// Why the person is asked, when it was not they who opened it.
    pub asks: Option<String>,
    pub all: Vec<Model>,
    pub find: String,
    /// The one under the pointer or the keys: its row lights up.
    pub lit: Option<usize>,
    /// Where the keys are, when they moved.
    on: Option<InList>,
    pub chosen: Option<usize>,
    /// The line that the chat had when the list opened, with the id that it is chosen by there: "default" can be a line of
    /// another id.
    own: Option<(usize, Option<String>)>,
    pub effort: usize,
    /// Each model's last setting, first from its latest thread, then from this comparison.
    pub(crate) compared: Vec<usize>,
    /// How long ago each was used, of those that were.
    used: Vec<Option<usize>>,
    /// Those that stand on top: the one that was chosen when the list opened, and those that were used last.
    last: Vec<usize>,
    pub providers: Vec<Provider>,
    /// The one that is open, where each is a line.
    open: Option<usize>,
    /// The computers that these are on, by their number, name and what they are. Nothing: all is on this one.
    computers: Vec<(usize, String, nova_model::computer::Kind)>,
    pub(crate) groups: Groups,
    /// The name without what its group says already.
    titles: Vec<String>,
    /// The groups whose line is open.
    unfolded: HashSet<usize>,
}

/// What stands in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InList {
    /// The name of a group.
    Head(usize),
    /// What follows is on this one.
    Computer(usize),
    /// The line of a provider, which opens it.
    Provider(usize),
    /// One of those used last. It stands with its provider, too.
    Last(usize),
    Model(usize),
    /// The line that the others of a group wait under.
    More(usize),
}

/// Every model of these programs, in their own order: each puts first what it recommends.
pub fn models(agents: &[AgentInfo]) -> Vec<Model> {
    let mut all = vec![];
    for agent in agents {
        let model = |id: Option<String>, name: &str, efforts: &[String], usual: Option<&String>| Model {
            computer: 0,
            agent: agent.name.clone(),
            program: agent.label.clone(),
            signed_in: agent.version.is_some() && agent.signed_in != Some(false),
            id,
            name: if name.is_empty() { agent.label.clone() } else { name.into() },
            efforts: efforts.to_vec(),
            usual: usual.and_then(|it| efforts.iter().position(|effort| effort == it)).unwrap_or(efforts.len() / 2),
            retires: String::new(),
        };
        all.extend(agent.models.is_empty().then(|| model(None, "", &[], None)));
        all.extend(agent.models.iter().map(|m| model(Some(m.id.clone()), &m.label, &m.efforts, m.usual.as_ref())));
    }
    all
}

/// The model that an agent puts first, with the effort in the middle.
pub(crate) fn first_of(agent: &AgentInfo) -> Pick {
    let model = agent.models.first();
    let effort = model.and_then(|m| m.efforts.get(m.efforts.len() / 2)).cloned();
    Pick { agent: agent.name.clone(), model: model.map(|m| m.id.clone()), effort }
}

/// With the id that its model has in the list of this agent.
fn as_listed(agent: Option<&AgentInfo>, pick: &Pick) -> Pick {
    let (all, own_first) = agent.map_or((&[][..], false), |it| (&it.models, it.can.own_first));
    ModelInfo::as_listed(all, own_first, pick.clone())
}

impl Provider {
    pub fn named(&self) -> String {
        if self.whose.is_empty() { self.label.clone() } else { format!("{}, {}", self.label, self.whose) }
    }
}

impl InList {
    pub fn model(self) -> Option<usize> {
        if let Self::Model(i) | Self::Last(i) = self { Some(i) } else { None }
    }
}

impl Choosing {
    /// The models in the list, from the top down.
    pub fn shown(&self) -> Vec<usize> {
        self.rows().into_iter().filter_map(InList::model).collect()
    }

    /// Whether its group shows it while nothing is typed. The others are under their line, but never the chosen one.
    pub(crate) fn stands(&self, i: usize) -> bool {
        let g = &self.groups;
        !g.under[i] || Some(i) == self.chosen || self.unfolded.contains(&g.of[i])
    }

    /// There are so many that each provider is one line.
    pub fn folds(&self) -> bool {
        self.all.iter().filter(|m| m.signed_in).count() > LONG
    }

    fn provider_of(&self, i: usize) -> Option<usize> {
        let m = &self.all[i];
        self.providers.iter().position(|it| (it.computer, &it.agent) == (m.computer, &m.agent))
    }

    pub fn is_open(&self, provider: usize) -> bool {
        self.open == Some(provider) || !self.find.is_empty()
    }

    /// How many models it offers.
    pub fn offers(&self, provider: usize) -> usize {
        (0..self.all.len()).filter(|i| self.provider_of(*i) == Some(provider)).count()
    }

    /// What `unfold_models` takes for it.
    pub fn group_of_provider(&self, provider: usize) -> usize {
        self.groups.all.len() + provider
    }

    pub fn computer(&self, at: usize) -> &str {
        self.computers.iter().find(|it| it.0 == at).map_or("", |it| &it.1)
    }

    /// What it is, for its sign.
    pub fn computer_made(&self, at: usize) -> nova_model::computer::Kind {
        self.computers.iter().find(|it| it.0 == at).map(|it| it.2).unwrap_or_default()
    }

    /// The gateway that a group of its provider goes through. Nothing: it is the provider's own.
    pub fn gateway(&self, group: usize) -> Option<&str> {
        let g = &self.groups;
        let first = g.order.iter().find(|i| g.of[**i] == group).filter(|_| group < g.stars)?;
        Some(parts(&self.all[*first].name).0).filter(|it| !it.is_empty() && self.folds())
    }

    /// The row where the keys are, or else the chosen one.
    pub fn at(&self) -> Option<InList> {
        let rows = self.rows();
        let of = |i: usize| rows.iter().copied().find(|row| row.model() == Some(i));
        self.on.filter(|on| rows.contains(on)).or_else(|| of(self.lit.or(self.chosen)?))
    }

    pub fn rows(&self) -> Vec<InList> {
        let (g, folds, finds) = (&self.groups, self.folds(), !self.find.is_empty());
        let find = self.find.to_lowercase();
        let words: Vec<_> = find.split_whitespace().collect();
        let fits = |name: String| words.iter().all(|w| name.to_lowercase().contains(w));
        let shows = |i: &usize| {
            if finds {
                fits(format!("{} {}", self.all[*i].name, self.all[*i].program))
            } else {
                folds || self.stands(*i)
            }
        };
        let groups: Vec<&[usize]> = g.order.chunk_by(|a, b| g.of[*a] == g.of[*b]).collect();
        // Also a group of which every model is under its line has a head and that line.
        let put = |rows: &mut Vec<InList>, all: &[usize], head: bool| {
            let group = g.of[all[0]];
            let part: Vec<usize> = all.iter().copied().filter(shows).collect();
            if part.is_empty() && finds {
                return;
            }
            rows.extend(head.then_some(InList::Head(group)));
            let open = self.unfolded.contains(&group);
            // Closed, the chosen one stands before the line also when it belongs under it.
            let (above, below) = part.split_at(part.iter().position(|i| open && g.under[*i]).unwrap_or(part.len()));
            rows.extend(above.iter().map(|i| InList::Model(*i)));
            if !finds && self.waits(group) > 0 {
                rows.push(InList::More(group));
            }
            rows.extend(below.iter().map(|i| InList::Model(*i)));
        };
        let mut rows = vec![];
        if !finds && !self.last.is_empty() {
            rows.push(InList::Head(g.stars + 1));
            rows.extend(self.last.iter().map(|i| InList::Last(*i)));
        }
        groups.iter().filter(|all| g.of[all[0]] == g.stars).for_each(|all| put(&mut rows, all, true));
        let mut computer = None;
        for (n, it) in self.providers.iter().enumerate() {
            let own = groups.iter().filter(|all| g.of[all[0]] < g.stars && self.provider_of(all[0]) == Some(n));
            let mut inside = vec![];
            own.for_each(|all| put(&mut inside, all, !folds || self.gateway(g.of[all[0]]).is_some()));
            if finds && inside.is_empty() && (it.usable || !fits(it.label.clone())) {
                continue;
            }
            if !self.computers.is_empty() && computer.replace(it.computer) != Some(it.computer) {
                rows.push(InList::Computer(it.computer));
            }
            let line = !it.usable || folds && self.providers.len() > 1;
            rows.extend(line.then_some(InList::Provider(n)));
            if !line || self.is_open(n) || !it.usable {
                rows.extend(inside);
            }
        }
        rows
    }

    /// How many are under the line of this group.
    fn waits(&self, group: usize) -> usize {
        // The one provider that is open shows all it has.
        if self.folds() {
            return 0;
        }
        let (g, open) = (&self.groups, self.is_unfolded(group));
        let is = |i: &&usize| g.of[**i] == group && g.under[**i] && (open || Some(**i) != self.chosen);
        g.order.iter().filter(is).count()
    }

    pub fn head(&self, group: usize) -> &str {
        &self.groups.all[group].head
    }

    /// Whose models these are. Nobody's: those used last and the favourites come from several.
    pub fn agent_of(&self, group: usize) -> Option<&str> {
        let g = &self.groups;
        let first = g.order.iter().find(|i| g.of[**i] == group).filter(|_| group < g.stars)?;
        Some(&self.all[*first].agent)
    }

    /// The words of its line. Never that they are old: that was read as if the program was.
    pub fn more(&self, group: usize) -> String {
        let count = self.waits(group);
        format!("{count} more model{}", if count == 1 { "" } else { "s" })
    }

    pub fn is_unfolded(&self, group: usize) -> bool {
        self.unfolded.contains(&group)
    }

    pub fn title(&self, i: usize) -> &str {
        &self.titles[i]
    }

    pub fn starred(&self, i: usize) -> bool {
        self.groups.of[i] == self.groups.stars
    }

    /// What stands together. One of the first two groups is only there once, so its program is said where
    /// another has the same name.
    fn group(&mut self, stars: &[Star]) {
        let at = |m: &Model| self.all.iter().position(|it| std::ptr::eq(it, m));
        let star = |m: &Model| stars.iter().position(|(agent, id)| *agent == m.agent && *id == m.id);
        // A star is for the computer that answers here.
        let home = self.all.first().map(|it| it.computer);
        let star = |m: &Model| star(m).filter(|_| Some(m.computer) == home);
        let whose = |m: &Model| {
            let it = self.providers.iter().find(|it| (it.computer, &it.agent) == (m.computer, &m.agent))?;
            Some(it.whose.clone()).filter(|it| !it.is_empty())
        };
        self.groups = Groups::new(&self.all, self.chosen, whose, |m| self.used[at(m)?], star);
        self.titles = self.all.iter().map(|m| parts(&m.name).1.to_string()).collect();
        let above = (0..self.all.len()).filter(|i| self.groups.of[*i] == self.groups.stars);
        let twice: Vec<_> = above.map(|i| (i, self.title_alone(i))).collect();
        twice.into_iter().for_each(|(i, title)| self.titles[i] = title);
    }

    /// Its title where its provider is not over it: with that, when another one has the same.
    pub fn title_alone(&self, i: usize) -> String {
        let (m, title) = (&self.all[i], parts(&self.all[i].name).1);
        let same = |(j, it): (usize, &Model)| j != i && it.computer == m.computer && parts(&it.name).1 == title;
        if self.all.iter().enumerate().any(same) { format!("{title}, {}", m.program) } else { title.into() }
    }

    pub fn efforts(&self) -> &[String] {
        self.chosen.map_or(&[], |i| &self.all[i].efforts)
    }

    fn choose(&mut self, i: usize) {
        let step = self.efforts().get(self.effort).cloned();
        if let Some(was) = self.chosen.replace(i) {
            self.compared[was] = self.effort;
        } else {
            self.effort = self.efforts().len() / 2;
        }
        // The same step by its name; else as far as this one goes.
        let same = self.efforts().iter().position(|e| Some(e) == step.as_ref());
        self.effort = same.unwrap_or(self.effort.min(self.efforts().len().saturating_sub(1)));
    }

    fn pick(&self) -> Option<Pick> {
        let model = &self.all[self.chosen?];
        let effort = model.efforts.get(self.effort).cloned();
        let own = self.own.as_ref().filter(|it| Some(it.0) == self.chosen).map(|it| &it.1);
        Some(Pick { agent: model.agent.clone(), model: own.unwrap_or(&model.id).clone(), effort })
    }
}

/// Only an exact match can travel with a draft or come from the old window-wide default.
pub(crate) fn offered(all: &[AgentInfo], pick: &Pick) -> bool {
    all.iter().any(|it| {
        it.name == pick.agent
            && it.version.is_some()
            && it.signed_in != Some(false)
            && as_listed(Some(it), pick).model.is_none_or(|id| {
                it.models
                    .iter()
                    .find(|m| m.id == id)
                    .is_some_and(|m| pick.effort.as_ref().is_none_or(|e| m.efforts.contains(e)))
            })
    })
}

impl Desk {
    /// What the person's new sessions begin with, once there is one.
    pub(crate) fn last_pick(&self, h: usize) -> Option<&Pick> {
        self.taste.picks.get(&self.hosts.get(h)?.id?).filter(|it| nova_model::gone(&it.agent).is_none())
    }

    pub(crate) fn remember_pick(&mut self, h: usize, pick: &Pick) {
        let Some(id) = self.hosts.get(h).and_then(|host| host.id) else { return };
        self.taste.picks.insert(id, pick.clone());
        self.stale = true;
    }

    /// The first one on a computer is the person's own, until they say another. True: it was the first.
    pub(crate) fn first_pick(&mut self, h: usize, pick: &Pick) -> bool {
        let first = self.last_pick(h).is_none();
        if first {
            self.remember_pick(h, pick);
        }
        first
    }

    /// Who would answer the next message here.
    pub fn pick_of(&self, thing: ThingId) -> Option<Pick> {
        let own = self.slips.get(&thing.0).and_then(|s| s.pick.as_ref());
        let usual = || if let Kind::Thread { pick } = &self.thing(thing)?.kind { pick.as_ref() } else { None };
        own.or_else(usual).cloned().or_else(|| self.pick_for_new(self.host_for(thing)))
    }

    /// Who answers in a new session on this computer.
    fn pick_for_new(&self, h: usize) -> Option<Pick> {
        if let Some(pick) = self.last_pick(h) {
            return Some(pick.clone());
        }
        // The first in their order that can answer, else one that is only signed out, or any.
        let agents = self.agents_at(h)?;
        Some(first_of(match health::first(agents) {
            First::Is(it) => it,
            First::Waits(_) => return None,
            First::Nobody => agents.iter().find(|a| a.version.is_some()).or(agents.first())?,
        }))
    }

    /// With the id that its model has in the list of this computer.
    pub(crate) fn as_listed(&self, h: usize, pick: &Pick) -> Pick {
        let agent = self.hosts.get(h).and_then(|it| it.agents.iter().find(|it| it.name == pick.agent));
        as_listed(agent, pick)
    }

    /// The model in the open list, when new sessions begin with another one or with another effort.
    pub fn for_new(&self) -> Option<Pick> {
        let c = self.choosing.as_ref().filter(|c| !c.waits)?;
        let h = self.host_for(c.thing);
        let mut own = self.pick_for_new(h).map(|it| self.as_listed(h, &it));
        // Without an effort it has the one that its program takes.
        if let (Some(own), Some(m)) = (&mut own, c.chosen.map(|i| &c.all[i]))
            && own.effort.is_none()
        {
            own.effort = m.efforts.get(m.usual).cloned();
        }
        c.pick().filter(|it| own != Some(self.as_listed(h, it)))
    }

    /// And from now on they begin with it.
    pub fn use_for_new(&mut self) {
        let Some((thing, pick)) = self.choosing.as_ref().map(|c| c.thing).zip(self.for_new()) else { return };
        self.remember_pick(self.host_for(thing), &pick);
        [Show::Models, Show::Control, Show::Tabs].into_iter().for_each(|it| self.show(it));
    }

    /// New sessions begin with this agent from now on.
    pub fn begin_with(&mut self, at: usize, agent: &str) {
        let Some(it) = self.agents_at(at).and_then(|all| all.iter().find(|a| a.name == agent)) else { return };
        self.remember_pick(at, &first_of(it));
        [Show::Control, Show::Tabs].into_iter().for_each(|it| self.show(it));
    }

    /// The agent that new sessions begin with on this computer.
    pub fn begins_with(&self, at: usize) -> Option<&str> {
        if let Some(pick) = self.last_pick(at) {
            return Some(&pick.agent);
        }
        let First::Is(it) = health::first(self.agents_at(at)?) else { return None };
        Some(&it.name)
    }

    /// It is not known yet who answers on this computer when nobody chose. A message waits for that, however long it takes.
    pub(crate) fn waits_for_agents(&self, h: usize) -> bool {
        let Some(host) = self.hosts.get(h) else { return false };
        !host.agents_known || self.last_pick(h).is_none() && matches!(health::first(&host.agents), First::Waits(_))
    }

    /// What its agents say now is still to come.
    pub fn asks_agents(&self, h: usize) -> bool {
        self.asked.values().any(|(at, asked)| *at == h && matches!(asked, crate::Asked::Agents))
    }

    /// When the first agent there is asked again that says nothing.
    pub(crate) fn asks_again(&self, h: usize) -> Option<Ms> {
        let host = self.hosts.get(h).filter(|it| it.reach == Reach::Here)?;
        self.waits_for_agents(h).then_some(host.waits + WAITS)
    }

    /// The first agent says nothing for too long, and nobody chose another one: only the person says who answers here.
    pub fn who_should(&self, thing: ThingId) -> Option<String> {
        let host = self.hosts.get(self.host_for(thing)).filter(|it| it.late)?;
        let First::Waits(it) = health::first(&host.agents) else { return None };
        self.pick_of(thing).is_none().then(|| words::who_should(&it.label))
    }

    /// The thread in sight where a message waits for that.
    pub fn asks_who(&self) -> Option<ThingId> {
        let waits = |it: &ThingId| self.slips.get(&it.0).is_some_and(Slip::waits_to_go);
        self.in_sight().into_iter().filter_map(View::thing).find(|it| waits(it) && self.who_should(*it).is_some())
    }

    pub(crate) fn agents_for(&self, thing: ThingId) -> &[AgentInfo] {
        self.hosts.get(self.host_for(thing)).map_or(&[], |h| &h.agents)
    }

    /// Every agent Nova knows, also one that is not there or not signed in. Nothing before its computer said it.
    pub fn agents(&self, thing: ThingId) -> Option<&[AgentInfo]> {
        self.agents_at(self.host_for(thing))
    }

    /// Somebody may have signed in or come since.
    pub fn look_again(&mut self) {
        for h in 0..self.hosts.len() {
            if self.hosts[h].reach == crate::Reach::Here {
                self.ask(h, crate::Asked::Agents, nova_model::Get::Agents);
            }
        }
    }

    /// The model and its effort, as the box says them.
    pub fn pick_words(&self, thing: ThingId) -> (String, String) {
        self.pick_said(thing, self.pick_of(thing))
    }

    /// The same of a message that waits: its own, or the one that its session has.
    pub fn pick_words_of(&self, thing: ThingId, own: Option<&Pick>) -> (String, String) {
        self.pick_said(thing, own.cloned().or_else(|| self.pick_of(thing)))
    }

    fn pick_said(&self, thing: ThingId, pick: Option<Pick>) -> (String, String) {
        let Some(pick) = pick else {
            // In somebody else's room only the owner chooses.
            let says = if self.is_guest(thing) { "" } else { words::CHOOSE_MODEL };
            return (says.into(), String::new());
        };
        let (name, effort) = self.pick_name(thing, &pick);
        let Some(real) = self.really(thing, &self.as_listed(self.host_for(thing), &pick)) else {
            return (name, effort);
        };
        (self.model_called(thing, real), effort)
    }

    /// What its program calls so, as the list of models does.
    pub(crate) fn model_called(&self, thing: ThingId, real: &str) -> String {
        let all = models(self.agents_for(thing));
        let agent = self.pick_of(thing).map(|it| it.agent);
        let listed = agent.and_then(|agent| Named::find(&all, &agent, real)).map(|i| all[i].name.clone());
        listed.unwrap_or_else(|| model_name(real))
    }

    /// The model that answers although nobody chose one, as its program calls it.
    fn really(&self, thing: ThingId, pick: &Pick) -> Option<&str> {
        let it = self.thing(thing)?.answers.as_ref().filter(|it| pick.model.is_none() && it.agent == pick.agent)?;
        it.model.as_deref()
    }

    /// The model and the effort of a pick, as the computer of this thread names them.
    pub fn pick_name(&self, thing: ThingId, pick: &Pick) -> (String, String) {
        let agent = self.agents_for(thing).iter().find(|a| a.name == pick.agent);
        let pick = &as_listed(agent, pick);
        let model = agent.and_then(|a| a.models.iter().find(|m| Some(&m.id) == pick.model.as_ref()));
        let gone =
            || agent?.retires.iter().find(|it| Some(&it.model) == pick.model.as_ref()).map(|it| it.label.clone());
        let name =
            model.map(|m| m.label.clone()).or_else(gone).or(pick.model.clone()).or(agent.map(|a| a.label.clone()));
        let effort = pick.effort.as_ref().map(|e| words::effort(e)).unwrap_or_default();
        (name.unwrap_or_else(|| nova_model::gone(&pick.agent).unwrap_or(&pick.agent).into()), effort)
    }

    /// "retires 23 December, then GPT-6.2 Sol", and once it is that day "retired" and "now".
    fn retiring(&self, agent: &AgentInfo, it: &Retires) -> String {
        let (word, then) = if it.at > self.now { ("retires", "then") } else { ("retired", "now") };
        let next = agent.models.iter().find(|m| m.id == it.then).map(|m| format!(", {then} {}", m.label));
        format!("{word} {}{}", date((it.at + self.ahead).div_euclid(DAY)), next.unwrap_or_default())
    }

    /// The model that would answer here is no longer there: what it is called and since when, and the one that its maker
    /// names for it, by its name and as a pick.
    pub fn retired(&self, thing: ThingId) -> Option<(String, String, Pick)> {
        let pick = self.pick_of(thing)?;
        let agent = self.agents_for(thing).iter().find(|it| it.name == pick.agent)?;
        let it = agent.retires.iter().find(|it| Some(&it.model) == pick.model.as_ref() && it.at <= self.now)?;
        let next = agent.models.iter().find(|m| m.id == it.then)?;
        let effort = pick.effort.filter(|it| next.efforts.contains(it));
        let effort =
            effort.or_else(|| next.usual.clone()).or_else(|| next.efforts.get(next.efforts.len() / 2).cloned());
        let says = format!("{} retired on {}", it.label, date((it.at + self.ahead).div_euclid(DAY)));
        Some((says, next.label.clone(), Pick { model: Some(next.id.clone()), effort, ..pick }))
    }

    /// The computer that answers in this thread, and as long as nothing is sent also the person's others that are awake.
    fn offering(&self, thing: ThingId) -> Vec<usize> {
        let h = self.host_for(thing);
        let own: Vec<_> =
            self.own_computers().iter().filter(|(_, it)| it.reach == Reach::Here).map(|it| it.0).collect();
        let more = self.thing(thing).is_none() && own.contains(&h);
        std::iter::once(h).chain(own.into_iter().filter(|it| more && *it != h)).collect()
    }

    /// An agent as this session has it: whether somebody is signed in its own account says, and not the one in use.
    fn agent_there(&self, thing: ThingId, h: usize, it: &AgentInfo) -> AgentInfo {
        let own = self.account_there(thing, h, it);
        AgentInfo { signed_in: own.map_or(it.signed_in, |own| own.signed_in), ..it.clone() }
    }

    fn offered_in(&self, thing: ThingId) -> Vec<Model> {
        let of = |h: usize| {
            let agents = self.hosts.get(h).map_or(&[][..], |it| &it.agents);
            let agents: Vec<_> = agents.iter().map(|it| self.agent_there(thing, h, it)).collect();
            let as_it_is = |m: Model| {
                let agent = agents.iter().find(|it| it.name == m.agent);
                let goes = agent.and_then(|it| it.retires.iter().find(|it| Some(&it.model) == m.id.as_ref()));
                let retires = goes.zip(agent).map(|(it, agent)| self.retiring(agent, it)).unwrap_or_default();
                Model { computer: h, retires, ..m }
            };
            models(&agents).into_iter().map(as_it_is).collect::<Vec<_>>()
        };
        self.offering(thing).into_iter().flat_map(of).collect()
    }

    fn providers_in(&self, thing: ThingId) -> Vec<Provider> {
        let one = |h: usize, at: usize, it: &AgentInfo| {
            let (own, there) = (self.account_there(thing, h, it), self.agent_there(thing, h, it));
            // Whether it could be newer is nothing for here, as long as it works.
            let says = match there.is() {
                Is::SignedOut => "not signed in".into(),
                Is::Wrong => "has not answered yet".into(),
                _ => String::new(),
            };
<<<<<<< the-base
            let does = match says.is_empty() {
                _ if h != self.home() => None,
                true => known::takes_others(&it.name).then_some(("Add a plan", Way::Uses(at))),
                false => connected::of_agent(self, at, Row::Agent(at)).does,
            };
            let whose = self.account_in_use(h, &it.name).unwrap_or_default().to_owned();
            let usable = it.signed_in != Some(false);
            Provider { computer: h, at, agent: it.name.clone(), label: it.label.clone(), whose, usable, says, does }
||||||| 993d694b1b
            let does =
                (h == self.home() && !says.is_empty()).then(|| connected::of_agent(self, at, Row::Agent(at)).does);
            let whose = self.account_in_use(h, &it.name).unwrap_or_default().to_owned();
            let usable = it.signed_in != Some(false);
            Provider {
                computer: h,
                at,
                agent: it.name.clone(),
                label: it.label.clone(),
                whose,
                usable,
                says,
                does: does.flatten(),
            }
=======
            let does = (h == self.home() && !says.is_empty()).then(|| match own {
                // What stands in Connections is about the one in use.
                Some(own) if there.signed_in != it.signed_in => Some(("Sign in", Way::Run(own.sign_in.clone()))),
                _ => connected::of_agent(self, at, Row::Agent(at)).does,
            });
            let whose = own.filter(|_| it.accounts.as_ref().is_some_and(Accounts::several));
            let whose = whose.map_or_else(String::new, |own| own.name.clone());
            let usable = there.signed_in != Some(false);
            Provider {
                computer: h,
                at,
                agent: it.name.clone(),
                label: it.label.clone(),
                whose,
                usable,
                says,
                does: does.flatten(),
            }
>>>>>>> as-it-was
        };
        let of = |h: usize| {
            let all = self.hosts.get(h).map_or(&[][..], |it| &it.agents).iter().enumerate();
            all.filter(|(_, it)| it.version.is_some()).map(move |(at, it)| one(h, at, it))
        };
        self.offering(thing).into_iter().flat_map(of).collect()
    }

    /// Opens the models inside the box. What is typed stays.
    pub fn choose_model(&mut self, thing: ThingId) {
        self.choose_model_of(thing, false);
    }

    /// `waits`: of the message that is being changed.
    pub fn choose_model_of(&mut self, thing: ThingId, waits: bool) {
        let (all, h) = (self.offered_in(thing), self.host_for(thing));
        let own = self.edits(thing).filter(|_| waits).and_then(|(_, it)| it.pick.clone());
        let has = own.or_else(|| self.pick_of(thing));
        let pick = has.as_ref().map(|it| self.as_listed(h, it));
        let is = |m: &Model| m.computer == h && pick.as_ref().is_some_and(|p| p.agent == m.agent && p.model == m.id);
        let near = all.iter().take_while(|m| m.computer == h).count();
        let real = || pick.as_ref().and_then(|p| Named::find(&all[..near], &p.agent, self.really(thing, p)?));
        let chosen = all.iter().position(is).or_else(real);
        let effort = pick.as_ref().and_then(|p| p.effort.as_ref());
        let step = |i: usize| all[i].efforts.iter().position(|e| Some(e) == effort);
        // One that says no effort has that of its program.
        let effort = chosen.and_then(|i| if effort.is_none() { Some(all[i].usual) } else { step(i) }).unwrap_or(0);
        let own = chosen.filter(|i| is(&all[*i])).zip(has.map(|it| it.model));
        // The models of the threads that the person began, the last one first, in a tab or not.
        let of = |it: &'_ Thing| {
            let Kind::Thread { pick } = &it.kind else { return None };
            pick.as_ref().map(|pick| (it.touched, self.as_listed(h, pick)))
        };
        let mut picks: Vec<_> = self.things().filter(|it| it.from.is_none() && !it.inside).filter_map(of).collect();
        picks.sort_by_key(|it| std::cmp::Reverse(it.0));
        let used: Vec<_> = all
            .iter()
            .map(|m| picks.iter().position(|(_, p)| m.computer == h && p.agent == m.agent && p.model == m.id))
            .collect();
        let compared = all
            .iter()
            .zip(&used)
            .map(|(m, last)| {
                let effort = last.and_then(|i| picks[i].1.effort.as_ref());
                m.efforts.iter().position(|e| Some(e) == effort).unwrap_or(m.usual)
            })
            .collect();
        let stood = |i: usize| used[i].is_some() || chosen == Some(i) && !picks.is_empty();
        let mut last: Vec<usize> = (0..all.len()).filter(|i| all[*i].signed_in && stood(*i)).collect();
        last.sort_by_key(|i| (chosen != Some(*i), used[*i]));
        last.truncate(if all.iter().filter(|m| m.signed_in).count() > LONG { LAST } else { 0 });
        let (providers, asks) = (self.providers_in(thing), self.who_should(thing));
        let known = |h: usize| (h, self.hosts[h].called.clone(), self.computer(h).made);
        let mut computers: Vec<_> = self.offering(thing).into_iter().map(known).collect();
        if computers.iter().all(|it| it.0 == self.home()) {
            computers.clear();
        }
        let mut new = Choosing {
            thing,
            waits,
            asks,
            all,
            chosen,
            own,
            effort,
            compared,
            used,
            last,
            providers,
            computers,
            ..Choosing::default()
        };
        new.group(&self.stars);
        let first = || new.providers.iter().position(|it| it.usable);
        new.open = chosen.and_then(|i| new.provider_of(i)).or_else(first);
        self.choosing = Some(new);
        self.show(Show::Models);
    }

    /// One that is slow may be there now, or the one that was waited for. The list is otherwise as the person left it.
    pub(crate) fn models_came(&mut self) {
        let all = self.choosing.as_ref().map(|c| (self.offered_in(c.thing), self.providers_in(c.thing)));
        let new = |c: &mut Choosing| all.is_some_and(|(all, providers)| c.all != all || c.providers != providers);
        let Some(was) = self.choosing.take_if(|c| c.asks.is_some() || new(c)) else { return };
        self.choose_model_of(was.thing, was.waits);
        self.find_model(&was.find);
        let Some(c) = &mut self.choosing else { return };
        let group = |old: &usize| c.groups.all.iter().position(|it| it.head == was.head(*old));
        c.unfolded = was.unfolded.iter().filter_map(group).collect();
        let provider = |old: usize| {
            let is =
                |it: &Provider| (it.computer, &it.agent) == (was.providers[old].computer, &was.providers[old].agent);
            c.providers.iter().position(is)
        };
        c.open = was.open.and_then(provider);
        let lit = was.lit.map(|i| &was.all[i]);
        c.lit = c
            .all
            .iter()
            .position(|m| lit.is_some_and(|it| (it.computer, &it.agent, &it.id) == (m.computer, &m.agent, &m.id)))
            .or(c.lit);
    }

    pub fn choosing(&self) -> Option<&Choosing> {
        self.choosing.as_ref()
    }

    pub fn close_models(&mut self) {
        self.choosing = None;
        self.show(Show::Models);
    }

    pub fn find_model(&mut self, text: &str) {
        if let Some(c) = &mut self.choosing {
            c.find = text.trim().into();
            let shown = if c.find.is_empty() { vec![] } else { c.shown() };
            // Not one that goes, as long as another fits.
            let stays = shown.iter().find(|i| c.all[**i].retires.is_empty());
            (c.on, c.lit) = (None, stays.or(shown.first()).copied());
            self.show(Show::Models);
        }
    }

    /// Makes it a favourite, or no longer.
    pub fn star_model(&mut self, i: usize) {
        let Some(c) = &mut self.choosing else { return };
        let Some(it) = c.all.get(i) else { return };
        let it = (it.agent.clone(), it.id.clone());
        let had = self.stars.iter().position(|star| *star == it);
        self.taste_was.stars.push((it.clone(), had.is_none()));
        match had {
            Some(at) => _ = self.stars.remove(at),
            None => self.stars.push(it),
        }
        c.group(&self.stars);
        self.keep(STARS.into(), Some(&self.stars.clone()), false);
        self.show(Show::Models);
    }

    /// A press on the line of a provider: it opens, and the one that was open is a line again.
    pub fn open_provider(&mut self, n: usize) {
        let Some(c) = &mut self.choosing else { return };
        if c.providers.get(n).is_some_and(|it| it.usable) {
            c.open = Some(n).filter(|_| c.open != Some(n));
            (c.on, c.lit) = (Some(InList::Provider(n)), None);
            self.show(Show::Models);
        }
    }

    /// A press on the line that the others of a group wait under. Behind the groups come the providers.
    pub fn unfold_models(&mut self, group: usize) {
        let Some(c) = &mut self.choosing else { return };
        if let Some(n) = group.checked_sub(c.groups.all.len()) {
            return self.open_provider(n);
        }
        if !c.unfolded.remove(&group) {
            c.unfolded.insert(group);
        }
        self.show(Show::Models);
    }

    /// The pointer is over a row.
    pub fn light_model(&mut self, i: Option<usize>) {
        if let Some(c) = self.choosing.as_mut().filter(|c| c.lit != i || c.on.is_some()) {
            (c.on, c.lit) = (None, i.filter(|i| *i < c.all.len()));
            self.show(Show::Models);
        }
    }

    /// A press on a row. It stays open, so that the effort can follow.
    pub fn take_model(&mut self, i: usize) {
        let Some((thing, it)) = self.choosing.as_ref().and_then(|c| Some((c.thing, c.all.get(i)?.clone()))) else {
            return;
        };
        let mut i = i;
        if it.computer != self.host_for(thing) {
            // The work goes to where that model is.
            self.choose_computer(thing, it.computer);
            let there = |m: &Model| (m.computer, &m.agent, &m.id) == (it.computer, &it.agent, &it.id);
            let Some(at) = self.choosing.as_ref().and_then(|c| c.all.iter().position(there)) else { return };
            if it.computer != self.host_for(thing) {
                return;
            }
            i = at;
        }
        self.with_choice(|c| c.choose(i));
        // Its session stands still because it has none that answers: with this one the engine goes on.
        let Some((id, pick)) = self.choosing.as_ref().filter(|c| !c.waits).and_then(|c| Some((c.thing, c.pick()?)))
        else {
            return;
        };
        let asks = |it: &Need| {
            matches!(it, Need::Decision(it) if self.decision(*it).is_some_and(|it| {
                it.about.is_some_and(|about| about.0 == id) && it.choices.iter().any(|way| way.does == Does::Model)
            }))
        };
        if self.needs().iter().any(asks) {
            self.act(id.0, Act::Pick { id, pick });
            self.close_models();
        }
    }

    pub fn take_effort(&mut self, step: usize) {
        self.with_choice(|c| c.effort = step.min(c.efforts().len().saturating_sub(1)));
    }

    fn with_choice(&mut self, change: impl FnOnce(&mut Choosing)) {
        let Some(c) = &mut self.choosing else { return };
        change(c);
        if let (true, thing, Some(pick)) = (c.waits, c.thing, c.pick()) {
            self.edited(thing, |it| it.pick = Some(pick));
        } else if let (thing, Some(pick)) = (c.thing, c.pick()) {
            self.pick(thing, pick);
            // A message may have waited for this press.
            self.agents_in(self.host_for(thing));
            self.show(Show::Box(thing));
        }
        self.show(Show::Models);
    }

    /// Keys while the list is open. True when the key was for it: left and right move in the text once there is some.
    pub fn move_model(&mut self, key: Move) -> bool {
        let Some(c) = &self.choosing else { return false };
        let rows: Vec<_> =
            c.rows().into_iter().filter(|it| it.model().is_some() || matches!(it, InList::Provider(_))).collect();
        let now = c.at();
        let at = now.and_then(|now| rows.iter().position(|it| *it == now));
        match key {
            Move::Up | Move::Down if !rows.is_empty() => {
                let on = |at: usize| if key == Move::Down { at + 1 } else { at + rows.len() - 1 } % rows.len();
                let to = rows[at.map_or(0, on)];
                if let Some(c) = &mut self.choosing {
                    (c.on, c.lit) = (Some(to), to.model());
                }
                self.show(Show::Models);
            }
            Move::Enter if let Some(InList::Provider(n)) = now => {
                self.open_provider(n);
            }
            Move::Left if c.find.is_empty() => self.take_effort(c.effort.saturating_sub(1)),
            Move::Right if c.find.is_empty() => self.take_effort(c.effort + 1),
            Move::Enter => {
                if let Some(i) = c.lit.or(c.shown().first().copied().filter(|_| !c.find.is_empty())).or(c.chosen) {
                    self.take_model(i);
                    self.close_models();
                }
            }
            Move::Left | Move::Right => return false,
            Move::Up | Move::Down => {}
        }
        true
    }
}
