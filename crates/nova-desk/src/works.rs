//! One workspace across computers: what works at this one, what works as long as another one of the person is on, and what
//! needs a sign-in here. Each agent, service, mailbox, GitHub, plugin and skill is in one of the three, with one press at
//! most, and where it can be had in two ways the better one counts.
//!
//! It is worked out here from what every computer says of itself anyway. No password, key, cookie or sign-in is asked for or
//! sent, and a room of somebody else is no computer of the person.

use crate::connected::{Connected, Does, Pill, Row, Stands, agent, here};
use crate::{Desk, Reach, connected, known};
use nova_model::{
    AgentInfo, Server, ServerId, files,
    health::{Is, Part},
    servers::{Login, Reach as NetReach, Works},
};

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
    pub name: String,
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

/// The other computers of the person.
fn others(d: &Desk) -> impl Iterator<Item = usize> + '_ {
    let home = here(d);
    d.own_computers().into_iter().map(|it| it.0).filter(move |at| home.is_some_and(|home| home != *at))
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

/// The same mailbox, or the same service. One at `localhost` is another one on each computer.
fn same(one: &Server, other: &Server) -> bool {
    match (one.reach.mailbox(), other.reach.mailbox()) {
        (Some(one), Some(other)) => one.eq_ignore_ascii_case(other),
        (None, None) => one.reach == other.reach && !is_local(&one.reach),
        _ => false,
    }
}

fn is_local(it: &NetReach) -> bool {
    matches!(it, NetReach::Address(url) if files::local(url).is_some())
}

fn home_of(d: &Desk, it: &Server) -> Option<usize> {
    let at = d.host_of(it.id.0)?;
    d.own_computers().iter().any(|own| own.0 == at).then_some(at)
}

/// The same thing on the others.
fn twins<'a>(d: &'a Desk, it: &'a Server) -> impl Iterator<Item = (usize, &'a Server)> + 'a {
    let home = here(d);
    let own = move |one: &'a Server| Some((home_of(d, one).filter(|at| Some(*at) != home)?, one));
    d.servers().into_iter().filter(move |one| one.id == it.id || same(one, it)).filter_map(own)
}

/// The one that has the row: the one of this computer, else the first of the others.
fn head(d: &Desk, it: &Server) -> ServerId {
    let home = here(d);
    if home_of(d, it) == home {
        return it.id;
    }
    let own = d.servers().into_iter().find(|one| home_of(d, one) == home && same(one, it));
    own.or_else(|| twins(d, it).next().map(|it| it.1)).map_or(it.id, |it| it.id)
}

/// It stands in the row of the same thing, and has none of its own.
pub(crate) fn folded(d: &Desk, row: Row) -> bool {
    matches!(row, Row::Server(id) if d.server(id).is_some_and(|it| head(d, it) != id))
}

/// The same service or mailbox on the other computers, whose part stands in this row.
pub fn others_in(d: &Desk, row: Row) -> Vec<(usize, ServerId)> {
    let Row::Server(id) = row else { return vec![] };
    let of = |it| twins(d, it).filter(|it| it.1.id != id).map(|(at, it)| (at, it.id)).collect();
    d.server(id).map(of).unwrap_or_default()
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
    known::known(name).is_some() || known::page(name).is_some()
}

pub(crate) fn place(d: &Desk, row: Row, was: Option<Place>) -> Place {
    // Without a computer of one's own there is none that lacks something.
    if here(d).is_none() {
        return HERE;
    }
    match row {
        Row::Agent(at) => {
            let (Some(it), Some(home)) = (agent(d, at), here(d)) else { return HERE };
            settle(d, of_agent(d, home, it), &agents(d, &it.name), true, was)
        }
        Row::Theirs { computer, at } => {
            let Some(it) = their(d, computer, at) else { return HERE };
            settle(d, None, &agents(d, &it.name), comes(&it.name), was)
        }
        Row::Server(id) => {
            let Some(it) = d.server(id) else { return HERE };
            let own = (home_of(d, it) == here(d)).then(|| of_server(d, it));
            let all: Vec<_> = twins(d, it).map(|(at, it)| (at, of_server(d, it))).collect();
            settle(d, own, &all, signs_in(&it.reach), was)
        }
        Row::GitHub => settle(d, github_here(d), &githubs(d), true, was),
        Row::This | Row::Computer(_) | Row::Way | Row::Phone(_) | Row::Offer => HERE,
    }
}

/// One can sign in to it from any computer. A program lies on its own.
fn signs_in(it: &NetReach) -> bool {
    it.mailbox().is_some() || matches!(it, NetReach::Address(_)) && !is_local(it)
}

/// Where something is that is only there or not, like a skill of the home folder. `has`: the computers that have it.
pub fn among(d: &Desk, has: &[usize]) -> Place {
    let good = |at: &usize| (*at, Fare::Good);
    let own = here(d).filter(|at| has.contains(at)).map(|_| Fare::Good);
    settle(d, own, &has.iter().map(good).collect::<Vec<_>>(), false, None)
}

/// The plugins of all computers of the person, by their names. Of another one nothing is known but that and its services.
pub fn plugins(d: &Desk) -> Vec<Plugged> {
    let mut all: Vec<_> = d.plugins.iter().map(|it| Plugged { name: it.name.clone(), place: HERE }).collect();
    // What is here is not known yet, so nobody knows whether it is only there.
    if !d.plugins_known {
        return all;
    }
    let has =
        |name: &str| others(d).filter(|at| d.hosts[*at].plugins.iter().any(|it| it.name == name)).collect::<Vec<_>>();
    for it in others(d).flat_map(|at| &d.hosts[at].plugins) {
        if !all.iter().any(|one| one.name == it.name) {
            all.push(Plugged { name: it.name.clone(), place: among(d, &has(&it.name)) });
        }
    }
    all
}

/// The plugin that this service came with, on any computer of the person.
pub fn plugin_of(d: &Desk, id: ServerId) -> Option<&str> {
    let all = d.plugins.iter().chain(others(d).flat_map(|at| &d.hosts[at].plugins));
    all.into_iter().find(|it| it.servers.contains(&id)).map(|it| &*it.name)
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
fn press(d: &Desk, row: Row, own: &Stands) -> Pill {
    match row {
        Row::Agent(at) => {
            let off = here(d).and_then(|home| of_agent(d, home, agent(d, at)?)) == Some(Fare::Off);
            here_too(own.does.clone().filter(|_| !off))
        }
        Row::GitHub => here_too(own.does.clone()),
        Row::Theirs { computer, at } => {
            let name = &their(d, computer, at)?.name;
            let brings = known::known(name).map(|it| ("Install here", Does::Run(it.installs())));
            brings.or_else(|| known::page(name).map(|it| ("Get it here", Does::Page(it))))
        }
        Row::Server(id) => {
            let it = d.server(id)?;
            if home_of(d, it) == here(d) {
                return here_too(own.does.clone());
            }
            match it.reach.mailbox() {
                Some(address) => Some(("Connect here", Does::Password(address.into()))),
                None => signs_in(&it.reach).then_some(("Sign in here too", Does::Here(id))),
            }
        }
        _ => None,
    }
}

/// The person began something in this row a moment ago, and it says how far that is.
fn goes_on(c: &Connected, d: &Desk, row: Row) -> bool {
    match row {
        Row::Agent(at) => agent(d, at).is_some_and(|it| it.renewing || c.failed.contains_key(&it.name)),
        Row::GitHub => c.gets != connected::Gets::No,
        Row::Server(id) => d.server(id).is_some_and(|it| it.on && it.login == Some(Login::Waiting)),
        _ => false,
    }
}

/// How a row stands when the others count too. `own`: how it stands without them.
pub(crate) fn says(c: &Connected, d: &Desk, row: Row, place: Place, own: Stands) -> Stands {
    let Some(at) = place.needs.filter(|_| place.at != Where::Here && !goes_on(c, d, row)) else { return own };
    let nick = d.nick(at);
    let away = d.hosts[at].reach == Reach::Away;
    let gone = |does| Stands {
        title: own.title.clone(),
        idle: true,
        about: format!("{nick} is away"),
        away: Some(at),
        does,
        ..Stands::default()
    };
    // What that computer itself says of it.
    let theirs = match row {
        Row::Server(id) => {
            let it = d.server(id).and_then(|it| twins(d, it).find(|it| it.0 == at));
            it.map(|(_, it)| (it, c.alone(d, Row::Server(it.id))))
        }
        _ => None,
    };
    let does = press(d, row, &own);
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
            about: format!("Works while {nick} is on"),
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

/// What is wrong here with a thing that works there, and what helps. It stands in the opened row, as the row itself says
/// that it works. Nothing where the button of the row says it already.
pub fn wrong_here(c: &Connected, d: &Desk, row: Row) -> Option<Stands> {
    let place = c.place(d, row);
    let own = c.alone(d, row);
    let is_here = match row {
        Row::Agent(_) | Row::GitHub => true,
        Row::Server(id) => home_of(d, d.server(id)?) == here(d),
        _ => false,
    };
    (is_here && place.good && place.at == Where::There && own.bad && press(d, row, &own).is_none()).then_some(own)
}
