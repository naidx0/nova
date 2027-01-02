//! Choosing who answers: the list under its programs, the search and the steps of effort.

use std::collections::HashSet;

use crate::connected::{self, Does as Way, Row};
use crate::known;
use crate::sorts::{Groups, Named, parts};
use crate::{Desk, Need, Reach, Show, View, acts::Slip, usage::date, words};
use nova_model::health::{self, First, Is};
use nova_model::{Act, AgentInfo, Does, Kind, ModelInfo, Ms, Pick, Retires, Thing, ThingId, model_name};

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
const LAST: usize = 3;
/// So many an opened provider shows, and one more where a line for the rest would hide only that.
const FEW: usize = 4;
/// So many of those used last are kept for each computer.
const KEPT: usize = 12;
/// So often an agent that says nothing is asked again at once.
pub(crate) const AGAIN: u8 = 3;
const DAY: Ms = 24 * 3_600_000;

/// A model an agent on the computer of this session offers.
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
    /// "retires 23 December, then GPT-6.2 Sol". Nothing: nobody says that it goes.
    pub retires: String,
    /// "at its limit until 14:00". Nothing: as far as one knows it answers.
    pub full: String,
}

/// A program that one is signed in to, with all that it offers. Or one that waits under "Add or manage agents".
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    /// Its place among the agents of its computer, as `Row::Agent` has it.
    pub at: usize,
    pub agent: String,
    pub label: String,
    /// The account in use, when it has several.
    pub whose: String,
    /// What is in the way: it is signed out, not here, or does not say. And the one thing to do about that, where it can be done from
    /// here.
    pub says: String,
    pub does: Option<(&'static str, Way)>,
    /// The quieter one beside it.
    pub also: Option<(&'static str, Way)>,
}

/// The model that a chat has although the list has no line of it: it has gone, or nobody knows the list yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unlisted {
    /// What a `Pick` holds, for its sign.
    pub agent: String,
    pub name: String,
    pub effort: String,
    /// Why it would not answer. Empty: nothing is known to be in the way.
    pub says: String,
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
    /// The chat that it is for. Nobody's: it is for new sessions.
    pub thing: ThingId,
    /// For the message that is being changed there, and not for what comes.
    pub waits: bool,
    /// Why the person is asked, when it was not they who opened it.
    pub asks: Option<String>,
    /// The one that the chat has, where it is none of `all`.
    pub unlisted: Option<Unlisted>,
    /// Why there is no list, where that is not because nobody is there.
    pub lacks: Option<String>,
    /// Which agents there are is still to come.
    pub waits_for_list: bool,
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
    /// The one that was chosen when the list opened, and then the last ones that got a message here, with the effort that
    /// they had.
    last: Vec<(usize, usize)>,
    /// The account in use, of each program that has several.
    pub providers: Vec<Provider>,
    /// Those that nobody is signed in to, and those that are not here yet. They stand under the last line, "Add or manage agents".
    pub others: Vec<Provider>,
    /// That line is open.
    pub adds: bool,
    /// The one that is open, where each is a line.
    open: Option<usize>,
    /// The chosen one that stands among the few of its provider though it was not used last. Another choice moves nothing there
    /// that one sees.
    kept: Option<usize>,
    pub(crate) groups: Groups,
    /// The name without what its group says already.
    titles: Vec<String>,
    /// The groups whose line is open.
    unfolded: HashSet<usize>,
}

/// What stands in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InList {
    /// The model that the chat has, which has no line of its own.
    Unlisted,
    /// The line that all agents wait under which one cannot use yet.
    Add,
    /// One of those.
    Other(usize),
    /// The name of a group.
    Head(usize),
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
            agent: agent.name.clone(),
            program: agent.label.clone(),
            signed_in: usable(agent) && !agent.catalog_failed,
            id,
            name: if name.is_empty() { agent.label.clone() } else { name.into() },
            efforts: efforts.to_vec(),
            usual: usual.and_then(|it| efforts.iter().position(|effort| effort == it)).unwrap_or(efforts.len() / 2),
            retires: String::new(),
            full: String::new(),
        };
        all.extend(agent.models.is_empty().then(|| model(None, "", &[], None)));
        all.extend(agent.models.iter().map(|m| model(Some(m.id.clone()), &m.label, &m.efforts, m.usual.as_ref())));
    }
    all
}

/// It is there, and does not say that nobody is signed in.
fn usable(agent: &AgentInfo) -> bool {
    agent.version.is_some() && agent.signed_in != Some(false)
}

/// The model that an agent puts first, with the effort in the middle.
pub(crate) fn first_of(agent: &AgentInfo) -> Pick {
    starting_with(agent, agent.models.first())
}

pub(crate) fn starting_with(agent: &AgentInfo, model: Option<&ModelInfo>) -> Pick {
    let effort = model.and_then(|m| m.efforts.get(m.efforts.len() / 2)).cloned();
    Pick { agent: agent.name.clone(), model: model.map(|m| m.id.clone()), effort }
}

pub(crate) fn start_models(agent: &AgentInfo, now: Ms) -> impl Iterator<Item = &ModelInfo> {
    agent.models.iter().filter(move |m| !agent.retires.iter().any(|r| r.model == m.id && r.at <= now))
}

/// The one with this id, also with an older name of it, unless it is gone.
fn starts<'a>(agent: &'a AgentInfo, id: &str, now: Ms) -> Option<&'a ModelInfo> {
    let is = ModelInfo::listed(&agent.models, agent.can.own_first, id)?;
    start_models(agent, now).find(|it| it.id == is.id)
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
    /// What is taken here new sessions begin with.
    pub fn is_for_new(&self) -> bool {
        self.thing == ThingId::default()
    }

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
        self.providers.iter().position(|it| it.agent == m.agent)
    }

    pub fn is_open(&self, provider: usize) -> bool {
        self.open == Some(provider) || !self.find.is_empty()
    }

    /// How many models it offers.
    pub fn offers(&self, provider: usize) -> usize {
        (0..self.all.len()).filter(|i| self.all[*i].signed_in && self.provider_of(*i) == Some(provider)).count()
    }

    /// What `unfold_models` takes for it.
    pub fn group_of_provider(&self, provider: usize) -> usize {
        self.groups.all.len() + provider
    }

    /// The same for the line under its few.
    fn line_of_provider(&self, provider: usize) -> usize {
        self.group_of_provider(self.providers.len() + provider)
    }

    fn provider_of_line(&self, group: usize) -> Option<usize> {
        group.checked_sub(self.group_of_provider(self.providers.len()))
    }

    /// What stands with it, in its own order. The favourites stand on top.
    fn own(&self, provider: usize) -> Vec<usize> {
        let g = &self.groups;
        g.order.iter().copied().filter(|i| g.of[*i] < g.stars && self.provider_of(*i) == Some(provider)).collect()
    }

    /// Those that it shows while the others wait under a line: the ones used last, then its first. Nothing: it shows all.
    fn few(&self, provider: usize) -> Option<Vec<usize>> {
        let own = self.own(provider);
        if !self.folds() || own.len() <= FEW + 1 {
            return None;
        }
        let mut few = own.clone();
        few.sort_by_key(|i| self.used[*i].unwrap_or(usize::MAX));
        few.truncate(FEW);
        if let Some(kept) = self.kept.filter(|it| own.contains(it) && !few.contains(it)) {
            few[FEW - 1] = kept;
        }
        Some(own.into_iter().filter(|i| few.contains(i)).collect())
    }

    /// The chosen one is always among those that one sees.
    fn keeps(&mut self) {
        let Some((i, n)) = self.chosen.and_then(|i| Some((i, self.provider_of(i)?))) else { return };
        if !self.is_unfolded(self.line_of_provider(n)) && self.few(n).is_some_and(|few| !few.contains(&i)) {
            self.kept = Some(i);
        }
    }

    /// Those among the few that are called the same, for they come through several gateways and no head says which.
    pub fn alike(&self) -> Vec<usize> {
        let few: Vec<_> = self.open.and_then(|n| self.few(n)).filter(|_| self.find.is_empty()).unwrap_or_default();
        let same = |i: &usize| few.iter().any(|j| i != j && self.titles[*i] == self.titles[*j]);
        few.iter().copied().filter(same).collect()
    }

    /// What comes over the line of this group when it opens.
    pub fn rest(&self, group: usize) -> Vec<InList> {
        let g = &self.groups;
        let Some(n) = self.provider_of_line(group) else {
            let is = |i: &usize| g.of[*i] == group && g.under[*i];
            return g.order.iter().copied().filter(is).map(InList::Model).collect();
        };
        let few = self.few(n).unwrap_or_default();
        let rest: Vec<_> = self.own(n).into_iter().filter(|i| !few.contains(i)).collect();
        let part = |part: &[usize]| {
            let group = g.of[part[0]];
            let head = self.gateway(group).map(|_| InList::Head(group));
            head.into_iter().chain(part.iter().map(|i| InList::Model(*i))).collect::<Vec<_>>()
        };
        rest.chunk_by(|a, b| g.of[*a] == g.of[*b]).flat_map(part).collect()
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
        let lit = || of(self.lit.or(self.chosen)?);
        self.on.filter(|on| rows.contains(on)).or_else(lit)
    }

    /// Nothing comes after the line where the keys are, that way.
    pub fn ends(&self, way: Move) -> bool {
        let rows = self.rows();
        let mut all = rows.iter().filter(|it| !matches!(it, InList::Head(_)));
        let end = match way {
            Move::Up => all.next(),
            Move::Down => all.next_back(),
            _ => return false,
        };
        end.is_some() && end == self.at().as_ref()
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
            rows.extend(above.iter().chain(below).map(|i| InList::Model(*i)));
            if !finds && self.waits(group) > 0 {
                rows.push(InList::More(group));
            }
        };
        let mut rows = vec![];
        let unlisted = self.unlisted.as_ref().filter(|_| self.chosen.is_none()).map(|_| InList::Unlisted);
        if !finds && (unlisted.is_some() || !self.last.is_empty()) {
            rows.push(InList::Head(g.stars + 1));
            rows.extend(unlisted);
            rows.extend(self.last.iter().map(|it| InList::Last(it.0)));
        }
        groups.iter().filter(|all| g.of[all[0]] == g.stars).for_each(|all| put(&mut rows, all, true));
        for n in 0..self.providers.len() {
            let own = groups.iter().filter(|all| g.of[all[0]] < g.stars && self.provider_of(all[0]) == Some(n));
            let mut inside = vec![];
            // One whose list did not load has only its line to say so, also in a short list.
            let none = self.offers(n) == 0;
            if none {
            } else if let Some(few) = self.few(n).filter(|_| !finds) {
                let line = self.line_of_provider(n);
                inside.extend(few.into_iter().map(InList::Model));
                if self.is_unfolded(line) {
                    inside.extend(self.rest(line));
                }
                inside.push(InList::More(line));
            } else {
                own.for_each(|all| put(&mut inside, all, !folds || self.gateway(g.of[all[0]]).is_some()));
            }
            if finds && inside.is_empty() && !(none && fits(self.providers[n].label.clone())) {
                continue;
            }
            let line = folds && self.providers.len() > 1 || none;
            rows.extend(line.then_some(InList::Provider(n)));
            if !line || self.is_open(n) {
                rows.extend(inside);
            }
        }
        rows.extend((!finds && !(self.others.is_empty() && self.providers.is_empty())).then_some(InList::Add));
        // Who looks for one of them, or for a model of it, finds it.
        let of = |it: &Provider| {
            let mut its = self.all.iter().filter(|m| m.agent == it.agent);
            fits(it.label.clone()) || its.any(|m| fits(format!("{} {}", m.name, m.program)))
        };
        let others = self.others.iter().enumerate().filter(|(_, it)| if finds { of(it) } else { self.adds });
        rows.extend(others.map(|(n, _)| InList::Other(n)));
        rows
    }

    /// How many are under the line of this group.
    fn waits(&self, group: usize) -> usize {
        if let Some(n) = self.provider_of_line(group) {
            return self.few(n).map_or(0, |few| self.own(n).len() - few.len());
        }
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
        if self.is_unfolded(group) { "Show fewer".into() } else { format!("Show {} more", self.waits(group)) }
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
        let whose = |m: &Model| {
            let it = self.providers.iter().find(|it| it.agent == m.agent)?;
            Some(it.whose.clone()).filter(|it| !it.is_empty())
        };
        self.groups = Groups::new(&self.all, whose, |m| self.used[at(m)?], star);
        self.titles = self.all.iter().map(|m| parts(&m.name).1.to_string()).collect();
        let above = (0..self.all.len()).filter(|i| self.groups.of[*i] == self.groups.stars);
        let twice: Vec<_> = above.map(|i| (i, self.title_alone(i))).collect();
        twice.into_iter().for_each(|(i, title)| self.titles[i] = title);
    }

    /// Its title where its provider is not over it: with that, when another one has the same.
    pub fn title_alone(&self, i: usize) -> String {
        let (m, title) = (&self.all[i], parts(&self.all[i].name).1);
        let same = |(j, it): (usize, &Model)| j != i && parts(&it.name).1 == title;
        if self.all.iter().enumerate().any(same) { format!("{title}, {}", m.program) } else { title.into() }
    }

    /// The step that a line of the ones used last says and takes with it. The chosen one goes with the slider.
    pub fn effort_of_last(&self, i: usize) -> Option<usize> {
        let step = |it: &(usize, usize)| if self.chosen == Some(i) { self.effort } else { it.1 };
        self.last.iter().find(|it| it.0 == i).map(step).filter(|step| *step < self.all[i].efforts.len())
    }

    /// What is in the way of one, or will be.
    pub fn note(&self, i: usize) -> &str {
        let m = &self.all[i];
        if !m.signed_in {
            self.provider_of(i).map_or("not signed in", |n| &self.providers[n].says)
        } else if m.full.is_empty() {
            &m.retires
        } else {
            &m.full
        }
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
        self.keeps();
    }

    fn pick(&self) -> Option<Pick> {
        let model = &self.all[self.chosen?];
        let effort = model.efforts.get(self.effort).cloned();
        let own = self.own.as_ref().filter(|it| Some(it.0) == self.chosen).map(|it| &it.1);
        Some(Pick { agent: model.agent.clone(), model: own.unwrap_or(&model.id).clone(), effort })
    }
}

/// Only an exact match can come from the old window-wide default.
pub(crate) fn offered(all: &[AgentInfo], pick: &Pick) -> bool {
    all.iter().any(|it| {
        it.name == pick.agent
            && it.version.is_some()
            && !it.catalog_failed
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
        self.taste.from_settings.remove(&id);
        self.stale = true;
    }

    /// Chosen in Settings.
    pub(crate) fn remember_startup(&mut self, h: usize, pick: &Pick) {
        self.remember_pick(h, pick);
        self.taste.from_settings.extend(self.hosts.get(h).and_then(|host| host.id));
    }

    fn is_from_settings(&self, h: usize) -> bool {
        self.hosts[h].id.is_some_and(|it| self.taste.from_settings.contains(&it))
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
    pub(crate) fn pick_for_new(&self, h: usize) -> Option<Pick> {
        if let Some(pick) = self.last_pick(h) {
            if self.is_from_settings(h)
                && let Some(id) = &pick.model
            {
                let agent = self.agents_at(h)?.iter().find(|it| it.name == pick.agent);
                let Some(agent) = agent else {
                    return Some(Pick { agent: pick.agent.clone(), model: None, effort: None });
                };
                let Some(model) = starts(agent, id, self.now) else {
                    return Some(starting_with(agent, start_models(agent, self.now).next()));
                };
                let mut pick = pick.clone();
                pick.effort = pick.effort.filter(|effort| model.efforts.contains(effort));
                return Some(pick);
            }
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

    /// The model in the open list, when new sessions begin with another one or with another effort. The list of one that works
    /// on another computer is of that one, and says nothing of the sessions that begin here.
    pub fn for_new(&self) -> Option<Pick> {
        let c = self.choosing.as_ref().filter(|c| !c.waits)?;
        let h = self.models_on(c.thing).filter(|h| *h == self.host_for(c.thing))?;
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

    /// The model and its effort, as the settings say them.
    pub fn new_sessions_begin_with(&self) -> Option<(String, String)> {
        let at = connected::here(self)?;
        let agent = self.agents_at(at)?.iter().find(|it| Some(&*it.name) == self.begins_with(at))?;
        // One that went away comes back, and until then its agent takes another.
        if let Some(id) = self.last_pick(at).and_then(|it| it.model.as_ref())
            && self.is_from_settings(at)
            && starts(agent, id, self.now).is_none()
        {
            return Some((format!("{} (unavailable)", model_name(id)), String::new()));
        }
        Some(self.pick_words(ThingId::default()))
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

    /// The computer that answers in this one, by its number: of a copy the one that it works on. Nothing: that one is not among
    /// those of this window, and nobody here knows its agents.
    pub(crate) fn models_on(&self, thing: ThingId) -> Option<usize> {
        let Some(on) = self.thing(thing).and_then(|it| it.on.as_ref()) else { return Some(self.host_for(thing)) };
        self.hosts.iter().position(|it| it.id == Some(on.host.id))
    }

    pub(crate) fn agents_for(&self, thing: ThingId) -> &[AgentInfo] {
        self.models_on(thing).and_then(|h| self.hosts.get(h)).map_or(&[], |h| &h.agents)
    }

    /// Every agent Nova knows, also one that is not there or not signed in. Nothing before its computer said it.
    pub fn agents(&self, thing: ThingId) -> Option<&[AgentInfo]> {
        self.agents_at(self.models_on(thing)?)
    }

    /// Somebody may have signed in or come since.
    pub fn look_again(&mut self) {
        for h in 0..self.hosts.len() {
            if self.answers(h) {
                self.hosts[h].silent = (0, 0);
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
        let Some(real) = self.really(thing, &self.as_listed(self.models_on(thing).unwrap_or(usize::MAX), &pick)) else {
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

    /// Why nothing can be chosen on the computer of this one: it took the pairing back.
    fn shut(&self, thing: ThingId) -> Option<&str> {
        let host = self.hosts.get(self.models_on(thing)?)?;
        host.refused().then_some(&*host.trouble)
    }

    /// What the computer of this thread offers. Those of another one come with that computer: `choose_computer`.
    fn offered_in(&self, thing: ThingId) -> Vec<Model> {
        if self.shut(thing).is_some() {
            return vec![];
        }
        let (agents, h) = (self.agents_for(thing), self.models_on(thing).unwrap_or(usize::MAX));
        let of = |m: Model| {
            let agent = agents.iter().find(|it| it.name == m.agent);
            let goes = agent.and_then(|it| it.retires.iter().find(|it| Some(&it.model) == m.id.as_ref()));
            let retires = goes.zip(agent).map(|(it, agent)| self.retiring(agent, it)).unwrap_or_default();
            let pick = Pick { agent: m.agent.clone(), model: m.id.clone(), effort: None };
            let full = self.used_up(h, &pick).map_or_else(String::new, |it| format!("limit reached until {it}"));
            Model { retires, full, ..m }
        };
        models(agents).into_iter().map(of).collect()
    }

    fn providers_in(&self, thing: ThingId) -> Vec<Provider> {
        if self.shut(thing).is_some() {
            return vec![];
        }
        let h = self.models_on(thing).unwrap_or(usize::MAX);
        let one = |(at, it): (usize, &AgentInfo)| {
            // Whether it could be newer, or take one more plan, is nothing for here, as long as it works.
            let wrong = it.is() == Is::Wrong;
            let says = match wrong {
                true if it.catalog_failed => words::without_models(it).into(),
                true => "hasn't responded yet".into(),
                false => String::new(),
            };
            let press =
                |it: connected::Stands| if wrong && h == self.home() { (it.does, it.also) } else { (None, None) };
            let (does, also) = press(connected::of_agent(self, at, Row::Agent(at)));
            let whose = self.account_in_use(h, &it.name).unwrap_or_default().to_owned();
            Provider { at, agent: it.name.clone(), label: it.label.clone(), whose, says, does, also }
        };
        self.agents_for(thing).iter().enumerate().filter(|(_, it)| usable(it)).map(one).collect()
    }

    /// Those that one cannot use yet, each with the one press that changes that. On another computer nobody can press it from
    /// here, so there it is only said, and nothing of one that is not there.
    fn others_in(&self, thing: ThingId) -> Vec<Provider> {
        if self.shut(thing).is_some() {
            return vec![];
        }
        let here = self.models_on(thing).is_some_and(|h| connected::here(self) == Some(h));
        let one = |(at, it): (usize, &AgentInfo)| {
            let stands = connected::of_agent(self, at, Row::Agent(at));
            // What the press says is said once.
            let says = match (it.is(), &stands.does) {
                (Is::SignedOut, Some((_, Way::Run(_)))) => String::new(),
                (Is::Missing, Some(_)) => {
                    let about = stands.about.strip_prefix("not installed").unwrap_or(&stands.about);
                    about.trim_start_matches(", ").to_owned()
                }
                _ => stands.about,
            };
            let (says, does, also) =
                if here { (says, stands.does, stands.also) } else { ("sign in there".into(), None, None) };
            Provider { at, agent: it.name.clone(), label: it.label.clone(), whose: String::new(), says, does, also }
        };
        // One that Nova does not know how to get is none that one can add.
        let comes = |it: &AgentInfo| it.waits || known::known(&it.name).is_some();
        let is = |it: &AgentInfo| !usable(it) && (it.version.is_some() || here && comes(it));
        self.agents_for(thing).iter().enumerate().filter(|(_, it)| is(it)).map(one).collect()
    }

    /// Why nothing stands in the list of one that works elsewhere: a copy here never shows the models of this computer.
    fn lacks_list(&self, thing: ThingId) -> Option<String> {
        if let Some(why) = self.shut(thing) {
            return Some(why.into());
        }
        self.works_on(self.thing(thing)?)?;
        let known = self.models_on(thing).and_then(|h| self.agents_at(h));
        known.is_none().then(|| words::MODELS_ELSEWHERE.into())
    }

    /// What the top of the list says of one that has no line in it.
    fn without_line(&self, thing: ThingId, pick: &Pick) -> Unlisted {
        let agent = self.agents_for(thing).iter().find(|it| it.name == pick.agent);
        let (name, effort) = self.pick_said(thing, Some(pick.clone()));
        let says = match (agent, self.agents(thing)) {
            (_, None) => String::new(),
            (None, _) => "isn't installed on this computer".into(),
            (Some(it), _) if it.version.is_none() => "isn't installed on this computer".into(),
            (Some(it), _) if it.signed_in == Some(false) => "not signed in".into(),
            (Some(it), _) if it.catalog_failed => words::without_models(it).into(),
            (Some(it), _) => self.no_more(thing, it, pick).unwrap_or_default(),
        };
        let says =
            if self.models_on(thing) == Some(self.home()) { says } else { says.replace("on this computer", "there") };
        Unlisted { agent: pick.agent.clone(), name, effort, says }
    }

    /// Who got the last messages of the person on this computer, each once with its last effort. What was written down here
    /// comes together with what its sessions have now: an older Nova and a phone write only there.
    pub(crate) fn used_lately(&self, h: usize) -> Vec<Pick> {
        let Some(id) = self.hosts.get(h).and_then(|it| it.id) else { return vec![] };
        let of = |(it, at): (&Thing, usize)| {
            let Kind::Thread { pick: Some(pick) } = &it.kind else { return None };
            (at == h && it.on.is_none() && it.from.is_none() && !it.inside).then(|| (it.touched, pick.clone()))
        };
        let kept = self.taste.lately.get(&id).into_iter().flatten().cloned();
        let mut all: Vec<_> = kept.chain(self.all::<Thing>().filter_map(of)).collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.0));
        let mut seen = HashSet::new();
        let all = all.into_iter().map(|it| self.as_listed(h, &it.1));
        all.filter(|it| seen.insert((it.agent.clone(), it.model.clone()))).collect()
    }

    /// The person sent something to this one.
    pub(crate) fn has_used(&mut self, thing: ThingId, pick: &Pick) {
        let Some(id) = self.models_on(thing).and_then(|h| self.hosts.get(h)?.id) else { return };
        let all = self.taste.lately.entry(id).or_default();
        all.retain(|it| (&it.1.agent, &it.1.model) != (&pick.agent, &pick.model));
        all.insert(0, (self.now, pick.clone()));
        all.truncate(KEPT);
        self.stale = true;
        if let Some(h) = self.models_on(thing) {
            self.then_with(h, pick);
        }
    }

    /// Opens the models inside the box. What is typed stays.
    pub fn choose_model(&mut self, thing: ThingId) {
        self.choose_model_of(thing, false);
    }

    /// The same list for what new sessions begin with on the computer that one sits at.
    pub fn choose_model_for_new(&mut self) {
        self.choose_model(ThingId::default());
    }

    /// `waits`: of the message that is being changed.
    pub fn choose_model_of(&mut self, thing: ThingId, waits: bool) {
        let (all, h) = (self.offered_in(thing), self.models_on(thing).unwrap_or(usize::MAX));
        let own = self.edits(thing).filter(|_| waits).and_then(|(_, it)| it.pick.clone());
        let has = own.or_else(|| self.pick_of(thing));
        let pick = has.as_ref().map(|it| self.as_listed(h, it));
        let is = |m: &Model| pick.as_ref().is_some_and(|p| p.agent == m.agent && p.model == m.id);
        let real = || pick.as_ref().and_then(|p| Named::find(&all, &p.agent, self.really(thing, p)?));
        let chosen = all.iter().position(is).or_else(real);
        let effort = pick.as_ref().and_then(|p| p.effort.as_ref());
        let step = |i: usize| all[i].efforts.iter().position(|e| Some(e) == effort);
        // One that says no effort has that of its program.
        let effort = chosen.and_then(|i| if effort.is_none() { Some(all[i].usual) } else { step(i) }).unwrap_or(0);
        let own = chosen.filter(|i| is(&all[*i])).zip(has.as_ref().map(|it| it.model.clone()));
        let picks = self.used_lately(h);
        let used: Vec<_> =
            all.iter().map(|m| picks.iter().position(|p| p.agent == m.agent && p.model == m.id)).collect();
        let compared = all
            .iter()
            .zip(&used)
            .map(|(m, last)| {
                let effort = last.and_then(|i| picks[i].effort.as_ref());
                m.efforts.iter().position(|e| Some(e) == effort).unwrap_or(m.usual)
            })
            .collect::<Vec<usize>>();
        let unlisted = has.as_ref().filter(|_| chosen.is_none()).map(|it| self.without_line(thing, it));
        // Where all of them stand in sight anyway they need no lines of their own.
        // One that nobody can use now has no line but this, which says why. Whoever has nothing at all yet did not choose it.
        let some = all.iter().any(|m| m.signed_in);
        let out = chosen.is_some_and(|i| !all[i].signed_in && (some || used[i].is_some()));
        let many = out || all.iter().filter(|m| m.signed_in).count() > FEW + 1;
        let stands = |i: &usize| chosen == Some(*i) || all[*i].signed_in && used[*i].is_some();
        let mut last: Vec<usize> = (0..all.len()).filter(|i| many && stands(i)).collect();
        // First the one of this chat, which stays there whatever is chosen meanwhile.
        last.sort_by_key(|i| (chosen != Some(*i), used[*i]));
        last.truncate(LAST - usize::from(unlisted.is_some()));
        // Alone, over a list that shows it anyway, the one of now says nothing.
        if !out && all.iter().filter(|m| m.signed_in).count() <= LONG && last.iter().all(|i| chosen == Some(*i)) {
            last.clear();
        }
        let last = last.into_iter().map(|i| (i, if chosen == Some(i) { effort } else { compared[i] })).collect();
        let (providers, asks) = (self.providers_in(thing), self.who_should(thing));
        let lacks = self.lacks_list(thing);
        let known = self.agents_at(h);
        let waits_for_list = lacks.is_none() && known.is_none();
        let mut new = Choosing {
            thing,
            waits,
            asks,
            unlisted,
            lacks,
            waits_for_list,
            // Who has nothing yet sees them at once.
            adds: providers.is_empty(),
            others: self.others_in(thing),
            all,
            chosen,
            own,
            effort,
            compared,
            used,
            last,
            providers,
            ..Choosing::default()
        };
        new.group(&self.stars);
        new.open = chosen.and_then(|i| new.provider_of(i)).or_else(|| (!new.providers.is_empty()).then_some(0));
        new.keeps();
        self.choosing = Some(new);
        self.show(Show::Models);
    }

    /// One that is slow may be there now, or the one that was waited for. The list is otherwise as the person left it.
    pub(crate) fn models_came(&mut self) {
        let of = |c: &Choosing| (self.offered_in(c.thing), self.providers_in(c.thing), self.others_in(c.thing));
        let all = self.choosing.as_ref().map(of);
        let new = |c: &mut Choosing| {
            all.is_some_and(|(all, providers, others)| (&c.all, &c.providers, &c.others) != (&all, &providers, &others))
        };
        let Some(was) = self.choosing.take_if(|c| c.asks.is_some() || new(c)) else { return };
        self.choose_model_of(was.thing, was.waits);
        self.find_model(&was.find);
        let Some(c) = &mut self.choosing else { return };
        let provider = |old: usize| c.providers.iter().position(|it| it.agent == was.providers[old].agent);
        let group = |old: &usize| match was.provider_of_line(*old) {
            Some(n) => provider(n).map(|n| c.line_of_provider(n)),
            None => c.groups.all.iter().position(|it| it.head == was.head(*old)),
        };
        let model = |old: Option<usize>| {
            let it = &was.all[old?];
            c.all.iter().position(|m| (&it.agent, &it.id) == (&m.agent, &m.id))
        };
        let (unfolded, open) = (was.unfolded.iter().filter_map(group).collect(), was.open.and_then(provider));
        let (kept, lit) = (model(was.kept), model(was.lit).or(c.lit));
        (c.unfolded, c.open, c.kept, c.lit) = (unfolded, open, kept, lit);
        c.adds = was.adds || c.adds;
        c.keeps();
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
        if n < c.providers.len() {
            c.open = Some(n).filter(|_| c.open != Some(n));
            c.unfolded.remove(&c.line_of_provider(n));
            c.keeps();
            (c.on, c.lit) = (Some(InList::Provider(n)), None);
            self.show(Show::Models);
        }
    }

    /// The models of this agent stand there, and none of another one.
    pub fn open_models_of(&mut self, agent: &str) {
        let Some(c) = &self.choosing else { return };
        if let Some(n) = c.providers.iter().position(|it| it.agent == agent).filter(|n| c.open != Some(*n)) {
            self.open_provider(n);
        }
    }

    /// A press on the line that the others of a group wait under. Behind the groups come the providers, and then the line of
    /// each. The first that comes stands where that line was, so the keys go on from there.
    pub fn unfold_models(&mut self, group: usize) {
        let Some(c) = &mut self.choosing else { return };
        if c.provider_of_line(group).is_none()
            && let Some(n) = group.checked_sub(c.groups.all.len())
        {
            return self.open_provider(n);
        }
        let line = InList::More(group);
        if c.unfolded.remove(&group) {
            c.keeps();
            (c.on, c.lit) = (Some(line), None);
        } else {
            let first = c.rest(group).into_iter().find(|it| it.model().is_some()).filter(|_| c.at() == Some(line));
            c.unfolded.insert(group);
            if let Some(first) = first {
                (c.on, c.lit) = (Some(first), first.model());
            }
        }
        self.show(Show::Models);
    }

    /// A press on the last line of whoever has no agent yet: all that one could use stands under it, or goes. For all others
    /// it leads to the page for agents.
    pub fn open_others(&mut self) {
        if let Some(c) = &mut self.choosing {
            c.adds = !c.adds;
            (c.on, c.lit) = (Some(InList::Add), None);
            self.show(Show::Models);
        }
    }

    /// The pointer is over a row.
    pub fn light_model(&mut self, i: Option<usize>) {
        if let Some(c) = self.choosing.as_mut().filter(|c| c.lit != i || c.on.is_some()) {
            (c.on, c.lit) = (None, i.filter(|i| *i < c.all.len()));
            self.show(Show::Models);
        }
    }

    /// A press on a line of those used last: the pair as it was, with its effort.
    pub fn take_last(&mut self, i: usize) {
        let step = self.choosing.as_ref().and_then(|c| c.effort_of_last(i));
        self.take_with(i, step);
    }

    /// A press on a row. It stays open, so that the effort can follow.
    pub fn take_model(&mut self, i: usize) {
        self.take_with(i, None);
    }

    fn take_with(&mut self, i: usize, step: Option<usize>) {
        if self.choosing.as_ref().is_none_or(|c| i >= c.all.len()) {
            return;
        }
        self.with_choice(|c| {
            c.choose(i);
            c.effort = step.unwrap_or(c.effort);
        });
        // Its session stands still because it has none that answers: with this one the engine goes on.
        let Some((id, pick)) =
            self.choosing.as_ref().filter(|c| !c.waits && !c.is_for_new()).and_then(|c| Some((c.thing, c.pick()?)))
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
        self.with_choice(|c| {
            c.effort = step.min(c.efforts().len().saturating_sub(1));
        });
    }

    fn with_choice(&mut self, change: impl FnOnce(&mut Choosing)) {
        let Some(c) = &mut self.choosing else { return };
        change(c);
        if let (true, thing, Some(pick)) = (c.waits, c.thing, c.pick()) {
            self.edited(thing, |it| it.pick = Some(pick));
        } else if let (true, Some(pick)) = (c.is_for_new(), c.pick()) {
            self.remember_startup(self.home(), &pick);
            [Show::Control, Show::Tabs].into_iter().for_each(|it| self.show(it));
            self.show_boxes();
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
        let rows: Vec<_> = c.rows().into_iter().filter(|it| !matches!(it, InList::Head(_))).collect();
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
            Move::Enter if now == Some(InList::Add) => self.open_others(),
            // The window presses what stands on its line.
            Move::Enter if matches!(now, Some(InList::Other(_))) => {}
            Move::Enter if let Some(InList::More(group)) = now => self.unfold_models(group),
            Move::Enter if let Some(InList::Last(i)) = now => {
                self.take_last(i);
                self.close_models();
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
