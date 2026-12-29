//! Choosing who answers: the list under its programs, the search and the steps of effort.

use std::collections::{HashMap, HashSet};

use crate::sorts::{Groups, Named, parts};
use crate::{Desk, Need, Reach, Show, View, acts::Slip, usage::model_name, words};
use nova_model::health::{self, First};
use nova_model::{Act, AgentInfo, Does, Kind, Ms, Pick, ThingId};

/// The favourites are kept under this name.
pub(crate) const STARS: &str = "stars.json";

/// A favourite: the program and the model, none for the one that the program takes by itself.
pub(crate) type Star = (String, Option<String>);

/// So long a message waits for the first agent to say whether it can answer. Then the person is asked who should, and the
/// agent again.
const WAITS: Ms = 10_000;
/// With more models than this one looks for the ones one uses, and so many of those stand on top.
const LONG: usize = 14;
const LAST: usize = 4;
/// So often an agent that says nothing is asked again at once.
pub(crate) const AGAIN: u8 = 3;

/// A model an agent on this computer offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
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
    /// Why the person is asked, when it was not they who opened it.
    pub asks: Option<String>,
    pub all: Vec<Model>,
    pub find: String,
    /// The one under the pointer or the keys: its row lights up.
    pub lit: Option<usize>,
    pub chosen: Option<usize>,
    pub effort: usize,
    /// Each model's last setting, first from its latest thread, then from this comparison.
    pub(crate) compared: Vec<usize>,
    /// How long ago each was used, of those that were.
    used: Vec<Option<usize>>,
    /// Those that stand on top: the one that was chosen when the list opened, and those that were used last.
    last: Vec<usize>,
    /// The account in use, of each program that has several.
    whose: HashMap<String, String>,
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
    Model(usize),
    /// The line that the others of a group wait under.
    More(usize),
}

/// Every model of these programs, in their own order: each puts first what it recommends.
pub fn models(agents: &[AgentInfo]) -> Vec<Model> {
    let mut all = vec![];
    for agent in agents {
        let model = |id: Option<String>, name: &str, efforts: &[String], usual: Option<&String>| Model {
            agent: agent.name.clone(),
            program: agent.label.clone(),
            signed_in: agent.version.is_some() && agent.signed_in != Some(false),
            id,
            name: if name.is_empty() { agent.label.clone() } else { name.into() },
            efforts: efforts.to_vec(),
            usual: usual.and_then(|it| efforts.iter().position(|effort| effort == it)).unwrap_or(efforts.len() / 2),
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

impl Choosing {
    /// The models in the list, from the top down. While nothing is typed the others are under their line, but never the
    /// chosen one.
    pub fn shown(&self) -> Vec<usize> {
        let find = self.find.to_lowercase();
        let words: Vec<_> = find.split_whitespace().collect();
        let fits = |i: usize| {
            let name = format!("{} {}", self.all[i].name, self.all[i].program).to_lowercase();
            words.iter().all(|w| name.contains(w))
        };
        self.groups.order.iter().copied().filter(|i| fits(*i) && (!words.is_empty() || self.stands(*i))).collect()
    }

    /// Whether it is in the list while nothing is typed.
    pub(crate) fn stands(&self, i: usize) -> bool {
        let g = &self.groups;
        !g.under[i] || Some(i) == self.chosen || self.unfolded.contains(&g.of[i])
    }

    pub fn rows(&self) -> Vec<InList> {
        let (g, shown) = (&self.groups, self.shown());
        let mut rows = vec![];
        // Also a group of which every model is under its line has a head and that line.
        for all in g.order.chunk_by(|a, b| g.of[*a] == g.of[*b]) {
            let group = g.of[all[0]];
            let part: Vec<usize> = shown.iter().copied().filter(|i| g.of[*i] == group).collect();
            if part.is_empty() && !self.find.is_empty() {
                continue;
            }
            rows.push(InList::Head(group));
            let open = self.unfolded.contains(&group);
            // Closed, the chosen one stands before the line also when it belongs under it.
            let (above, below) = part.split_at(part.iter().position(|i| open && g.under[*i]).unwrap_or(part.len()));
            rows.extend(above.iter().map(|i| InList::Model(*i)));
            if self.find.is_empty() && self.waits(group) > 0 {
                rows.push(InList::More(group));
            }
            rows.extend(below.iter().map(|i| InList::Model(*i)));
        }
        rows
    }

    /// How many are under the line of this group.
    fn waits(&self, group: usize) -> usize {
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

    /// The words of its line: "Older, 9".
    pub fn more(&self, group: usize) -> String {
        let count = self.waits(group);
        if self.groups.all[group].many { format!("{count} more") } else { format!("Older, {count}") }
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
        let whose = |m: &Model| self.whose.get(&m.agent).cloned();
        self.groups = Groups::new(&self.all, self.chosen, &self.last, whose, |m| self.used[at(m)?], star);
        self.titles = self.all.iter().map(|m| parts(&m.name).1.to_string()).collect();
        let above: Vec<usize> = (0..self.all.len()).filter(|i| self.groups.of[*i] >= self.groups.stars).collect();
        let twice = |i: &&usize| (0..self.all.len()).any(|j| j != **i && self.titles[j] == self.titles[**i]);
        let twice: Vec<usize> = above.iter().filter(twice).copied().collect();
        twice.into_iter().for_each(|i| self.titles[i] = format!("{}, {}", self.titles[i], self.all[i].program));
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
        Some(Pick { agent: model.agent.clone(), model: model.id.clone(), effort })
    }
}

/// Only an exact match can travel with a draft or come from the old window-wide default.
pub(crate) fn offered(all: &[AgentInfo], pick: &Pick) -> bool {
    all.iter().any(|it| {
        it.name == pick.agent
            && it.version.is_some()
            && it.signed_in != Some(false)
            && pick.model.as_ref().is_none_or(|id| {
                it.models.iter().any(|m| &m.id == id && pick.effort.as_ref().is_none_or(|e| m.efforts.contains(e)))
            })
    })
}

impl Desk {
    pub(crate) fn last_pick(&self, h: usize) -> Option<&Pick> {
        self.taste.picks.get(&self.hosts.get(h)?.id?).filter(|it| nova_model::gone(&it.agent).is_none())
    }

    pub(crate) fn remember_pick(&mut self, h: usize, pick: &Pick) {
        let Some(id) = self.hosts.get(h).and_then(|host| host.id) else { return };
        self.taste.picks.insert(id, pick.clone());
        self.stale = true;
    }

    /// Who would answer the next message here.
    pub fn pick_of(&self, thing: ThingId) -> Option<Pick> {
        let own = self.slips.get(&thing.0).and_then(|s| s.pick.as_ref());
        let usual = || if let Kind::Thread { pick } = &self.thing(thing)?.kind { pick.as_ref() } else { None };
        let h = self.host_for(thing);
        if let Some(pick) = own.or_else(usual).or_else(|| self.last_pick(h)) {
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

    /// New sessions begin with this agent from now on, until another model is chosen in one.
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
        let Some(pick) = self.pick_of(thing) else { return (words::CHOOSE_MODEL.into(), String::new()) };
        let (name, effort) = self.pick_name(thing, &pick);
        let Some(real) = self.really(thing, &pick) else { return (name, effort) };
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
        let model = agent.and_then(|a| a.models.iter().find(|m| Some(&m.id) == pick.model.as_ref()));
        let name = model.map(|m| m.label.clone()).or(pick.model.clone()).or(agent.map(|a| a.label.clone()));
        let effort = pick.effort.as_ref().map(|e| words::effort(e)).unwrap_or_default();
        (name.unwrap_or_else(|| nova_model::gone(&pick.agent).unwrap_or(&pick.agent).into()), effort)
    }

    /// Opens the models inside the box. What is typed stays.
    pub fn choose_model(&mut self, thing: ThingId) {
        let all = models(self.agents_for(thing));
        let pick = self.pick_of(thing);
        let is = |m: &Model| pick.as_ref().is_some_and(|p| p.agent == m.agent && p.model == m.id);
        let real = || pick.as_ref().and_then(|p| Named::find(&all, &p.agent, self.really(thing, p)?));
        let chosen = all.iter().position(is).or_else(real);
        let effort = pick.as_ref().and_then(|p| p.effort.as_ref());
        let step = |i: usize| all[i].efforts.iter().position(|e| Some(e) == effort);
        let effort = chosen.and_then(step).unwrap_or(0);
        // The models of the threads, the last one first.
        let threads = self.threads().iter().chain(self.settled());
        let of = |id: &ThingId| if let Kind::Thread { pick } = &self.thing(*id)?.kind { pick.as_ref() } else { None };
        let picks: Vec<_> = threads.filter_map(of).collect();
        let used: Vec<_> =
            all.iter().map(|m| picks.iter().position(|p| p.agent == m.agent && p.model == m.id)).collect();
        let compared = all
            .iter()
            .zip(&used)
            .map(|(m, last)| {
                let effort = last.and_then(|i| picks[i].effort.as_ref());
                m.efforts.iter().position(|e| Some(e) == effort).unwrap_or(m.usual)
            })
            .collect();
        let stood = |i: usize| used[i].is_some() || chosen == Some(i) && !picks.is_empty();
        let mut last: Vec<usize> = (0..all.len()).filter(|i| all[*i].signed_in && stood(*i)).collect();
        last.sort_by_key(|i| (chosen != Some(*i), used[*i]));
        last.truncate(if all.iter().filter(|m| m.signed_in).count() > LONG { LAST } else { 0 });
        let h = self.host_for(thing);
        let whose = self.agents_for(thing).iter();
        let whose = whose.filter_map(|it| Some((it.name.clone(), self.account_in_use(h, &it.name)?.to_owned())));
        let whose = whose.collect();
        let asks = self.who_should(thing);
        let mut new = Choosing { thing, asks, all, chosen, effort, compared, used, last, whose, ..Choosing::default() };
        new.group(&self.stars);
        self.choosing = Some(new);
        self.show(Show::Models);
    }

    /// One that is slow may be there now, or the one that was waited for. The list is otherwise as the person left it.
    pub(crate) fn models_came(&mut self) {
        let all = self.choosing.as_ref().map(|c| models(self.agents_for(c.thing)));
        let Some(was) = self.choosing.take_if(|c| c.asks.is_some() || Some(&c.all) != all.as_ref()) else { return };
        self.choose_model(was.thing);
        self.find_model(&was.find);
        let Some(c) = &mut self.choosing else { return };
        let group = |old: &usize| c.groups.all.iter().position(|it| it.head == was.head(*old));
        c.unfolded = was.unfolded.iter().filter_map(group).collect();
        let lit = was.lit.map(|i| &was.all[i]);
        c.lit = c.all.iter().position(|m| lit.is_some_and(|it| (&it.agent, &it.id) == (&m.agent, &m.id))).or(c.lit);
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
            c.lit = if c.find.is_empty() { None } else { c.shown().first().copied() };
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

    /// A press on the line that the others of a group wait under.
    pub fn unfold_models(&mut self, group: usize) {
        let Some(c) = &mut self.choosing else { return };
        if !c.unfolded.remove(&group) {
            c.unfolded.insert(group);
        }
        self.show(Show::Models);
    }

    /// The pointer is over a row.
    pub fn light_model(&mut self, i: Option<usize>) {
        if let Some(c) = self.choosing.as_mut().filter(|c| c.lit != i) {
            c.lit = i.filter(|i| *i < c.all.len());
            self.show(Show::Models);
        }
    }

    /// A press on a row. It stays open, so that the effort can follow.
    pub fn take_model(&mut self, i: usize) {
        if self.choosing.as_ref().is_none_or(|c| i >= c.all.len()) {
            return;
        }
        self.with_choice(|c| c.choose(i));
        // Its session stands still because it has none that answers: with this one the engine goes on.
        let Some((id, pick)) = self.choosing.as_ref().and_then(|c| Some((c.thing, c.pick()?))) else { return };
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
        if let (thing, Some(pick)) = (c.thing, c.pick()) {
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
        let shown = c.shown();
        let at = c.lit.or(c.chosen).and_then(|i| shown.iter().position(|s| *s == i));
        match key {
            Move::Up | Move::Down if !shown.is_empty() => {
                let on = |at: usize| if key == Move::Down { at + 1 } else { at + shown.len() - 1 } % shown.len();
                self.light_model(Some(shown[at.map_or(0, on)]));
            }
            Move::Left if c.find.is_empty() => self.take_effort(c.effort.saturating_sub(1)),
            Move::Right if c.find.is_empty() => self.take_effort(c.effort + 1),
            Move::Enter => {
                if let Some(i) = c.lit.or(shown.first().copied().filter(|_| !c.find.is_empty())).or(c.chosen) {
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
