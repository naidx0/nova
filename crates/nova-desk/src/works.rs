//! One workspace across computers: what works at this one, what works as long as another one of the person is on, and what
//! needs a sign-in here. Each agent, service, mailbox, GitHub, plugin and skill is in one of the three, with one press at
//! most, and where it can be had in two ways the better one counts.
//!
//! It is worked out here from what every computer says of itself anyway. No password, key, cookie or sign-in is asked for or
//! sent here, and a room of somebody else is no computer of the person. Saved passwords have a way of their own, see
//! `nova_model::passwords`.

use crate::connected::{Connected, Does, Pill, Row, Stands, agent, here};
use crate::{Desk, Reach, connected, known, services};
use nova_model::{
    AgentInfo, Server, ServerId, files,
    health::{Is, Part},
    servers::{Login, Plugin, Reach as NetReach, Works},
};
use std::{collections::HashMap, rc::Rc};
use uuid::Uuid;

/// The three groups, in the order in which they stand.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Where {
    Here,
    /// Another computer of the person has it, and has to be on for that.
    There,
    SignIn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    pub at: Where,
    /// The computer that it needs, or on which it is signed out while this one does not have it.
    pub needs: Option<usize>,
    /// It works where this says, as far as anybody knows.
    pub good: bool,
}

const HERE: Place = Place { at: Where::Here, needs: None, good: true };

/// A plugin of any computer of the person.
#[derive(Clone, PartialEq, Debug)]
pub struct Plugged {
    pub id: Uuid,
    pub name: String,
    /// Those that came with it, on every computer that has it.
    pub servers: Vec<ServerId>,
    pub place: Place,
}

/// How a thing is on one computer, by what that one said itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fare {
    Good,
    /// It has not said it yet.
    Maybe,
    /// The person chose that.
    Off,
    /// Signed out, without a key, or without an answer.
    No,
}

/// Which group. `moves`: one can sign in to it or bring it here at all. `was`: where it stood, for as long as nobody knows,
/// so that nothing jumps while it is asked.
fn settle(d: &Desk, own: Option<Fare>, others: &[(usize, Fare)], moves: bool, was: Option<Place>) -> Place {
    let near = |at: usize| match d.hosts[at].reach {
        Reach::Here => 0,
        Reach::Coming => 1,
        Reach::Away => 2,
    };
    let best = |fare| others.iter().filter(|it| it.1 == fare).map(|it| it.0).min_by_key(|at| (near(*at), *at));
    let there = |at, good| Place { at: Where::There, needs: Some(at), good };
    match own {
        Some(Fare::Good) => return HERE,
        Some(Fare::Maybe) => return was.unwrap_or(Place { good: false, ..HERE }),
        _ => {}
    }
    if let Some(at) = best(Fare::Good) {
        return there(at, true);
    }
    let maybe = best(Fare::Maybe);
    if let Some(was) = was.filter(|it| it.at == Where::There && it.needs.is_some_and(|at| Some(at) == maybe)) {
        return was;
    }
    match own {
        Some(Fare::Off) => return Place { good: false, ..HERE },
        Some(_) => return Place { at: Where::SignIn, needs: None, good: false },
        None => {}
    }
    if let Some(at) = maybe.or_else(|| best(Fare::Off)) {
        return there(at, false);
    }
    match best(Fare::No) {
        Some(at) if !moves => there(at, false),
        needs => Place { at: Where::SignIn, needs, good: false },
    }
}

/// The other computers of the person that let this one in.
pub fn others(d: &Desk) -> impl Iterator<Item = usize> + '_ {
    let home = here(d);
    let own = d.own_computers().into_iter().map(|it| it.0);
    own.filter(move |at| home.is_some_and(|home| home != *at) && !taken_back(d, *at))
}

/// Somebody can answer on another computer of the person, also while that one is off.
pub fn answers_elsewhere(d: &Desk) -> bool {
    others(d).any(|at| d.agents_at(at).unwrap_or_default().iter().any(|it| it.is() == Is::Good))
}

/// The person took back the pairing at that computer, so nothing of it is lent here any more.
pub fn taken_back(d: &Desk, at: usize) -> bool {
    d.hosts[at].refused()
}

/// More than one computer is the person's own. With one there is nothing to tell apart.
pub fn several(d: &Desk) -> bool {
    others(d).next().is_some()
}

fn of_agent(d: &Desk, at: usize, it: &AgentInfo) -> Option<Fare> {
    // Of one that is away only its list counts: the last question there may have had no answer.
    let asked = d.health(at, &Part::Agent(it.name.clone())).filter(|_| d.hosts[at].reach == Reach::Here);
    match asked.map(|it| it.1.is) {
        None if it.silent() => Some(Fare::Maybe),
        is => match is.unwrap_or(it.is()) {
            Is::Good | Is::Old => Some(Fare::Good),
            Is::Unused => Some(Fare::Off),
            Is::Missing => it.out.then_some(Fare::Off),
            Is::SignedOut | Is::Silent | Is::Wrong => Some(Fare::No),
        },
    }
}

/// How this agent is on the others. One that they do not have, or that was taken out there, helps nobody here.
fn agents(d: &Desk, name: &str) -> Vec<(usize, Fare)> {
    let of = |at| {
        let it = d.agents_at(at)?.iter().find(|it| it.name == name)?;
        Some((at, of_agent(d, at, it).filter(|it| *it != Fare::Off)?))
    };
    others(d).filter_map(of).collect()
}

fn of_server(d: &Desk, it: &Server) -> Fare {
    let silent = || {
        let host = d.host_of(it.id.0);
        let asked =
            host.filter(|at| d.hosts[*at].reach == Reach::Here).and_then(|at| d.health(at, &Part::Server(it.id)));
        asked.is_some_and(|(_, it)| it.is == Is::Silent)
    };
    match &it.works {
        _ if !it.on => Fare::Off,
        _ if it.login.is_some_and(|it| it != Login::Saved) => Fare::No,
        Works::Yes => Fare::Good,
        Works::No(_) => Fare::No,
        Works::Trying if silent() => Fare::No,
        // What it could do before stands until it says something else.
        Works::Trying if it.tools.is_empty() => Fare::Maybe,
        Works::Trying => Fare::Good,
    }
}

/// Something that runs on its computer, at `localhost` and without a sign-in, is another one on each.
fn is_local(it: &Server) -> bool {
    it.login.is_none() && matches!(&it.reach, NetReach::Address(url) if files::local(url).is_some())
}

/// The services of all computers of the person, the same ones together: one mailbox, or one address or program. It is worked
/// out once for a whole list, as that asks each row for its place before each picture.
#[derive(Default)]
pub(crate) struct Same {
    home: Option<usize>,
    own: Vec<usize>,
    of: HashMap<ServerId, Rc<Vec<(usize, ServerId)>>>,
}

#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    Mailbox(String),
    Address(&'a str),
    Program(&'a str, &'a [String]),
}

impl Same {
    pub fn new(d: &Desk) -> Self {
        let own: Vec<usize> = here(d).into_iter().chain(others(d)).collect();
        let mut all: HashMap<Key, Vec<(usize, ServerId)>> = HashMap::new();
        let mut of = HashMap::new();
        for it in d.servers() {
            let Some(at) = d.host_of(it.id.0).filter(|at| own.contains(at)) else { continue };
            let key = match (it.reach.mailbox(), &it.reach) {
                (Some(address), _) => Key::Mailbox(address.to_ascii_lowercase()),
                _ if is_local(it) => {
                    of.insert(it.id, Rc::new(vec![(at, it.id)]));
                    continue;
                }
                (None, NetReach::Address(url)) => Key::Address(url),
                (None, NetReach::Program { command, args }) => Key::Program(command, args),
            };
            all.entry(key).or_default().push((at, it.id));
        }
        for all in all.into_values().map(Rc::new) {
            of.extend(all.iter().map(|it| (it.1, all.clone())));
        }
        Self { home: here(d), own, of }
    }

    /// It is on this computer.
    fn is_here(&self, d: &Desk, id: ServerId) -> bool {
        d.host_of(id.0).filter(|at| self.own.contains(at)) == self.home
    }

    fn all(&self, id: ServerId) -> &[(usize, ServerId)] {
        self.of.get(&id).map(|it| &***it).unwrap_or_default()
    }

    /// The one that stands for all of them: that of this computer, else that of the first of the others.
    pub fn first(&self, id: ServerId) -> Option<ServerId> {
        let all = self.all(id);
        all.iter().find(|it| Some(it.0) == self.home).or(all.first()).map(|it| it.1)
    }

    /// What that computer calls it.
    pub fn on(&self, id: ServerId, h: usize) -> impl Iterator<Item = ServerId> + '_ {
        self.all(id).iter().filter(move |it| it.0 == h).map(|it| it.1)
    }

    /// The same thing on the others.
    fn twins(&self, id: ServerId) -> impl Iterator<Item = (usize, ServerId)> + '_ {
        self.all(id).iter().copied().filter(|it| Some(it.0) != self.home)
    }

    /// The rows of the same thing, this one too.
    pub fn like(&self, row: Row) -> impl Iterator<Item = Row> + '_ {
        let id = if let Row::Server(id) = row { Some(id) } else { None };
        id.into_iter().flat_map(|id| self.all(id)).map(|it| Row::Server(it.1))
    }

    /// The row in which this one stands: that of this computer, else that of the first of the others.
    pub fn head(&self, row: Row) -> Row {
        let Row::Server(id) = row else { return row };
        let all = self.all(id);
        let is_here = |it: &&(usize, ServerId)| Some(it.0) == self.home;
        if all.iter().filter(is_here).any(|it| it.1 == id) {
            return row;
        }
        all.iter().find(is_here).or(all.first()).map_or(row, |it| Row::Server(it.1))
    }

    /// It stands in the row of the same thing, and has none of its own.
    pub fn folds(&self, row: Row) -> bool {
        self.head(row) != row
    }
}

/// The same service or mailbox on the other computers, whose part stands in this row.
pub fn others_in(d: &Desk, row: Row) -> Vec<(usize, ServerId)> {
    let Row::Server(id) = row else { return vec![] };
    Same::new(d).twins(id).filter(|it| it.1 != id).collect()
}

/// An agent that another computer of the person has while nobody can answer at this one.
#[derive(Clone, PartialEq, Debug)]
pub struct Lends {
    pub computer: usize,
    pub agent: String,
    pub label: String,
}

/// The beginning of that list for a first page: the agents that work now, on a computer that is on.
pub fn lends(d: &Desk) -> Vec<Lends> {
    let same = Same::new(d);
    let Some(own) = same.home.and_then(|at| d.agents_at(at)) else { return vec![] };
    let rows = (0..own.len()).map(Row::Agent).chain(theirs(d));
    let of = |row| {
        let it = match row {
            Row::Theirs { computer, at } => their(d, computer, at),
            Row::Agent(at) => own.get(at),
            _ => None,
        }?;
        let place = place(d, &same, row, None);
        let computer = place.needs.filter(|at| place.good && d.hosts[*at].reach == Reach::Here)?;
        (place.at == Where::There).then(|| Lends { computer, agent: it.name.clone(), label: it.label.clone() })
    };
    rows.filter_map(of).collect()
}

/// The account that this agent uses, on each computer where it is another one than here. Nothing where not both say one. Of
/// a service nobody is told an account.
pub fn accounts(d: &Desk, row: Row) -> Vec<(usize, String)> {
    let Row::Agent(at) = row else { return vec![] };
    let (Some(home), Some(it)) = (here(d), agent(d, at)) else { return vec![] };
    let Some(own) = d.account_in_use(home, &it.name) else { return vec![] };
    let other = |at| Some((at, d.account_in_use(at, &it.name).filter(|it| *it != own)?.to_owned()));
    let others: Vec<_> = others(d).filter_map(other).collect();
    if others.is_empty() { others } else { [vec![(home, own.to_owned())], others].concat() }
}

/// GitHub on the others, as they last said it.
fn githubs(d: &Desk) -> Vec<(usize, Fare)> {
    let of = |good| if good { Fare::Good } else { Fare::No };
    others(d).filter_map(|at| Some((at, of(d.hosts[at].github?)))).collect()
}

fn github_here(d: &Desk) -> Option<Fare> {
    Some(match d.health(here(d)?, &Part::Github).map(|it| it.1.is) {
        None => Fare::Maybe,
        Some(Is::Good) => Fare::Good,
        Some(Is::Missing | Is::Unused) => return None,
        Some(_) => Fare::No,
    })
}

/// A thing of the computer here that has no row by itself, because this computer does not have it: another one has.
pub(crate) fn has_row(d: &Desk, row: Row) -> bool {
    match row {
        Row::Agent(at) => agent(d, at).is_some_and(|it| {
            let others = agents(d, &it.name);
            let known = |fare: &Fare| others.iter().any(|it| it.1 == *fare);
            match here(d).and_then(|home| of_agent(d, home, it)) {
                Some(Fare::Good | Fare::Maybe) => false,
                // It was asked and did not answer. One that only has not said it yet has no row.
                Some(Fare::No) => several(d),
                Some(Fare::Off) => known(&Fare::Good),
                None => known(&Fare::Good) || known(&Fare::No),
            }
        }),
        Row::GitHub => github_here(d) != Some(Fare::Maybe) && !githubs(d).is_empty(),
        _ => false,
    }
}

/// The agents of the others that this Nova does not know at all: each once, by the first that has it.
pub(crate) fn theirs(d: &Desk) -> Vec<Row> {
    let Some(own) = here(d).and_then(|at| d.agents_at(at)) else { return vec![] };
    let mut names: Vec<&str> = own.iter().map(|it| &*it.name).collect();
    let mut rows = vec![];
    for computer in others(d) {
        for (at, it) in d.agents_at(computer).unwrap_or_default().iter().enumerate() {
            let has = matches!(of_agent(d, computer, it), Some(Fare::Good | Fare::No));
            if has && !names.contains(&&*it.name) {
                names.push(&it.name);
                rows.push(Row::Theirs { computer, at });
            }
        }
    }
    rows
}

/// The agent of another computer.
pub fn their(d: &Desk, computer: usize, at: usize) -> Option<&AgentInfo> {
    d.agents_at(computer)?.get(at)
}

/// Something brings this agent to a computer.
fn comes(name: &str) -> bool {
    known::known(name).is_some()
}

pub(crate) fn place(d: &Desk, same: &Same, row: Row, was: Option<Place>) -> Place {
    // Without a computer of one's own there is none that lacks something.
    let Some(home) = same.home else { return HERE };
    match row {
        Row::Agent(at) => {
            let Some(it) = agent(d, at) else { return HERE };
            settle(d, of_agent(d, home, it), &agents(d, &it.name), true, was)
        }
        Row::Theirs { computer, at } => {
            let Some(it) = their(d, computer, at) else { return HERE };
            settle(d, None, &agents(d, &it.name), comes(&it.name), was)
        }
        Row::Server(id) => {
            let Some(it) = d.server(id) else { return HERE };
            let own = same.is_here(d, id).then(|| of_server(d, it));
            let all: Vec<_> = same.twins(id).filter_map(|(at, id)| Some((at, of_server(d, d.server(id)?)))).collect();
            settle(d, own, &all, signs_in(it), was)
        }
        Row::GitHub => settle(d, github_here(d), &githubs(d), true, was),
        Row::This | Row::Computer(_) | Row::Way | Row::Phone(_) | Row::Offer => HERE,
    }
}

/// One can sign in to it from any computer. A program lies on its own.
fn signs_in(it: &Server) -> bool {
    it.reach.mailbox().is_some() || matches!(it.reach, NetReach::Address(_)) && !is_local(it)
}

/// Where something is that is only there or not, like a skill of the home folder. `has`: the computers that have it.
pub fn among(d: &Desk, has: &[usize]) -> Place {
    let good = |at: &usize| (*at, Fare::Good);
    let own = here(d).filter(|at| has.contains(at)).map(|_| Fare::Good);
    settle(d, own, &has.iter().map(good).collect::<Vec<_>>(), false, None)
}

/// The plugins of all computers of the person, by their names. Of another one nothing is known but that and its services.
pub fn plugins(d: &Desk) -> Vec<Plugged> {
    let of = |it: &Plugin, place| Plugged { id: it.id, name: it.name.clone(), servers: it.servers.clone(), place };
    let mut all: Vec<_> = d.plugins.iter().map(|it| of(it, HERE)).collect();
    // What is here is not known yet, so nobody knows whether it is only there.
    if !d.plugins_known {
        return all;
    }
    let mut has: Vec<Vec<usize>> = vec![vec![]; all.len()];
    for (at, it) in others(d).flat_map(|at| d.hosts[at].plugins.iter().map(move |it| (at, it))) {
        match all.iter().position(|one| one.name == it.name) {
            Some(one) => {
                all[one].servers.extend(&it.servers);
                has[one].push(at);
            }
            None => {
                all.push(of(it, HERE));
                has.push(vec![at]);
            }
        }
    }
    for (it, has) in all.iter_mut().zip(has).skip(d.plugins.len()) {
        it.place = among(d, &has);
    }
    all
}

/// The plugin that this service came with, on any computer of the person: it has no row of its own.
pub fn plugin_of(d: &Desk, id: ServerId) -> Option<Uuid> {
    let all = d.plugins.iter().chain(others(d).flat_map(|at| &d.hosts[at].plugins));
    let name = &all.into_iter().find(|it| it.servers.contains(&id))?.name;
    plugins(d).iter().find(|it| it.name == *name).map(|it| it.id)
}

/// What the button is called where the other one stands beside it. What only helps with a fault stands in the opened row.
fn here_too(does: Pill) -> Pill {
    let (says, does) = does?;
    let says = match says {
        "Sign in" | "Sign in again" => "Sign in here",
        "Install" => "Install here",
        "Get it" => "Get it here",
        "Choose" | "Choose the program" => says,
        _ => return None,
    };
    Some((says, does))
}

/// The one press that gives this computer what it lacks. `own`: how the row stands without the others.
fn press(d: &Desk, same: &Same, row: Row, own: &Stands) -> Pill {
    match row {
        Row::Agent(at) => {
            let off = here(d).and_then(|home| of_agent(d, home, agent(d, at)?)) == Some(Fare::Off);
            here_too(own.does.clone().filter(|_| !off))
        }
        Row::GitHub => here_too(own.does.clone()),
        Row::Theirs { computer, at } => {
            let name = &their(d, computer, at)?.name;
            known::known(name).map(|it| ("Install here", Does::Run(it.installs())))
        }
        Row::Server(id) => {
            let it = d.server(id)?;
            if same.is_here(d, id) {
                return here_too(own.does.clone());
            }
            match it.reach.mailbox() {
                Some(address) => Some(("Connect here", Does::Password(address.into()))),
                None => signs_in(it).then_some(("Sign in here too", Does::Here(id))),
            }
        }
        _ => None,
    }
}

/// The person began something in this row a moment ago, and it says how far that is.
fn goes_on(c: &Connected, d: &Desk, row: Row) -> bool {
    match row {
        Row::Agent(at) => agent(d, at)
            .is_some_and(|it| it.renewing || c.failed.contains_key(&it.name) || c.signs.contains_key(&it.name)),
        Row::GitHub => c.gets != connected::Gets::No,
        Row::Theirs { .. } => false,
        Row::Server(id) => d.server(id).is_some_and(|it| it.on && it.login == Some(Login::Waiting)),
        _ => false,
    }
}

/// How a row stands when the others count too. `own`: how it stands without them.
pub(crate) fn says(c: &Connected, d: &Desk, same: &Same, row: Row, place: Place, own: Stands) -> Stands {
    let Some(at) = place.needs.filter(|_| place.at != Where::Here && !goes_on(c, d, row)) else { return own };
    let nick = d.nick(at);
    let away = d.hosts[at].reach == Reach::Away;
    let gone = |does| Stands {
        title: own.title.clone(),
        idle: true,
        about: d.absent(at).map_or_else(|| format!("{nick} is away"), |it| it.says()),
        away: Some(at),
        does,
        ..Stands::default()
    };
    // What that computer itself says of it.
    let theirs = match row {
        Row::Server(id) => {
            let it = same.twins(id).find(|it| it.0 == at).and_then(|it| d.server(it.1));
            it.map(|it| (it, c.alone(d, Row::Server(it.id))))
        }
        _ => None,
    };
    let does = press(d, same, row, &own);
    if place.good {
        if away {
            return gone(does);
        }
        // It works there and wants something else than a sign-in, which can be given from here.
        if let Some((_, it)) = &theirs
            && matches!(it.does, Some((_, Does::Look | Does::Agents(_))))
        {
            return it.clone();
        }
        let idle = d.hosts[at].reach != Reach::Here;
        return Stands {
            title: own.title,
            idle,
            // An agent works over there, in a session of that computer. A service is used from here.
            about: match row {
                Row::Server(_) => format!("Works through {nick}"),
                _ => format!("Works while {nick} is on"),
            },
            does,
            ..Stands::default()
        };
    }
    let signed_out = match (&row, &theirs) {
        (_, Some((it, _))) => it.on && it.login.is_some_and(|it| it != Login::Saved),
        (Row::Agent(_) | Row::Theirs { .. } | Row::GitHub, _) => true,
        _ => false,
    };
    if signed_out {
        return Stands {
            title: own.title,
            idle: true,
            about: format!("Signed out on {nick}"),
            does,
            ..Stands::default()
        };
    }
    match theirs {
        Some((it, _)) if away && it.on => gone(does.filter(|_| place.at == Where::SignIn)),
        Some((_, it)) if place.at == Where::There => it,
        Some((_, it)) => Stands { does, ..it },
        None => own,
    }
}

/// What one signs in to, whatever row it has at the moment: with its sign-in it gets another one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Want {
    Agent(String),
    GitHub,
    Server(ServerId),
}

impl Want {
    pub fn of(d: &Desk, row: Row) -> Option<Self> {
        Some(match row {
            Row::Agent(at) => Self::Agent(agent(d, at)?.name.clone()),
            Row::Theirs { computer, at } => Self::Agent(their(d, computer, at)?.name.clone()),
            Row::GitHub => Self::GitHub,
            Row::Server(id) => Self::Server(id),
            Row::This | Row::Computer(_) | Row::Way | Row::Phone(_) | Row::Offer => return None,
        })
    }

    /// Its row now: that of this computer, as soon as it has one.
    fn row(&self, d: &Desk, same: &Same) -> Option<Row> {
        match self {
            Self::Agent(name) => {
                let own = d.agents_at(same.home?)?.iter().position(|it| it.name == *name).map(Row::Agent);
                let is = |row: &Row| matches!(row, Row::Theirs { computer, at } if their(d, *computer, *at).is_some_and(|it| it.name == *name));
                own.or_else(|| theirs(d).into_iter().find(is))
            }
            Self::GitHub => Some(Row::GitHub),
            Self::Server(id) => d.server(*id).map(|_| same.head(Row::Server(*id))),
        }
    }
}

/// The row of this one now.
pub fn row_of(d: &Desk, want: &Want) -> Option<Row> {
    want.row(d, &Same::new(d))
}

/// It works on this computer.
pub fn is_in(d: &Desk, want: &Want) -> bool {
    let same = Same::new(d);
    want.row(d, &same).is_some_and(|row| {
        let it = place(d, &same, row, None);
        it.at == Where::Here && it.good
    })
}

/// One that a press gives to this computer.
#[derive(Clone, PartialEq, Debug)]
pub struct Lack {
    pub want: Want,
    pub row: Row,
    /// As people call it.
    pub title: String,
    pub does: Does,
    /// Its program is not here either, and comes first.
    pub comes: bool,
}

/// The three groups in numbers, and what is missing.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sum {
    /// So many work here.
    pub here: usize,
    /// So many work through that computer.
    pub through: Vec<(usize, usize)>,
    /// So many want a sign-in here, also those that the person signs in to right now.
    pub missing: usize,
    /// So many of these work on no other computer either.
    pub nowhere: usize,
    /// Those that wait for a press.
    pub lacks: Vec<Lack>,
}

impl Sum {
    /// In one line, which fits both the list with its heads and the card.
    pub fn says(&self, d: &Desk) -> String {
        let s = |n| if n == 1 { "s" } else { "" };
        let mut all = vec![];
        if self.here > 0 || self.through.is_empty() {
            let n = self.here;
            all.push(if n == 0 { "Nothing works here yet".into() } else { format!("{n} work{} here", s(n)) });
        }
        // With one that is away it waits.
        all.extend(self.through.iter().map(|&(at, n)| {
            let does = if d.absent(at).is_some() { "wait" } else { "work" };
            let how = if does == "wait" { "for" } else { "through" };
            format!("{n} {does}{} {how} {}", s(n), d.nick(at))
        }));
        if self.nowhere > 0 {
            all.push(format!("{} need{} a sign-in", self.nowhere, s(self.nowhere)));
        }
        all.join(", ")
    }
}

/// The sign-in or the installer behind this press, where one press is enough. A plan stays with its computer, so it is missing
/// here also when the other one has it.
fn lack(d: &Desk, home: usize, row: Row, place: Place, it: &Stands) -> Option<Lack> {
    let (_, does) = it.does.as_ref()?;
    let is_here = match row {
        Row::Agent(at) => of_agent(d, home, agent(d, at)?).is_some(),
        Row::GitHub => github_here(d).is_some(),
        _ => false,
    };
    let comes = match (row, does) {
        (Row::Agent(_) | Row::GitHub, Does::Run(_)) if is_here => false,
        // What is used nowhere is not brought either. OMP asks what it is to use before it signs in.
        (Row::Agent(at), Does::Run(_)) if place.good && !known::takes_others(&agent(d, at)?.name) => true,
        (Row::Theirs { computer, at }, Does::Run(_))
            if place.good && !known::takes_others(&their(d, computer, at)?.name) =>
        {
            true
        }
        (Row::GitHub, Does::Run(_)) if place.good => true,
        (Row::Server(_), Does::SignIn(_) | Does::Here(_) | Does::Key(_) | Does::Password(_))
            if place.at == Where::SignIn =>
        {
            false
        }
        _ => return None,
    };
    let server = if let Row::Server(id) = row { d.server(id) } else { None };
    let known = server.filter(|it| it.reach.mailbox().is_none()).and_then(services::known);
    let title = known.map_or_else(|| it.title.clone(), |it| it.name.into());
    Some(Lack { want: Want::of(d, row)?, row, title, does: does.clone(), comes })
}

/// `rows`: those with a place of their own, each with how it stands.
pub(crate) fn sum(c: &Connected, d: &Desk, rows: impl Iterator<Item = (Row, Place, Stands)>) -> Sum {
    let mut all = Sum::default();
    let Some(home) = here(d) else { return all };
    for (row, place, it) in rows {
        if place.at == Where::Here {
            all.here += usize::from(place.good);
            continue;
        }
        if let (true, Some(at)) = (place.good, place.needs) {
            match all.through.iter_mut().find(|it| it.0 == at) {
                Some(it) => it.1 += 1,
                None => all.through.push((at, 1)),
            }
        }
        let lack = lack(d, home, row, place, &it);
        if lack.is_some() || goes_on(c, d, row) {
            all.missing += 1;
            all.nowhere += usize::from(!place.good);
        }
        all.lacks.extend(lack);
    }
    all
}

/// What is wrong here with a thing that works there, and what helps. It stands in the opened row, as the row itself says
/// that it works. Nothing where the button of the row says it already.
pub fn wrong_here(c: &Connected, d: &Desk, row: Row) -> Option<Stands> {
    let place = c.place(d, row);
    let own = c.alone(d, row);
    let same = Same::new(d);
    let is_here = match row {
        Row::Agent(_) | Row::GitHub => true,
        Row::Server(id) => same.is_here(d, id),
        _ => false,
    };
    (is_here && place.good && place.at == Where::There && own.bad && press(d, &same, row, &own).is_none())
        .then_some(own)
}
