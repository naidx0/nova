//! One workspace across computers: what works here, what needs another computer of the person, and what needs a sign-in
//! here. Each agent, service, mailbox, GitHub, plugin and skill is in one of the three.
#![allow(clippy::unwrap_used)]

use crate::world::{App, Engine, Rng};
use nova_desk::{
    connected::{Connected, Does, Row as Line, Stands},
    works::{self, Want, Where},
};
use nova_model::{
    health::{Health, Is, Part},
    servers::{Login, Plugin, Reach, Tool, WANTS_KEY, Works},
    *,
};

/// The place of the computer that the person sits at, and of the other one.
const MAC: usize = 0;
const DESK: usize = 1;

const AGENTS: [&str; 7] = ["claude", "codex", "antigravity", "grok", "omp", "devin", "opencode"];

/// How a thing is on one computer, as that says itself.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Good,
    SignedOut,
    Missing,
    /// The person switched it off, or took it out of Nova.
    Off,
    /// No key, or no answer.
    Broken,
}
use Set::*;

/// How the other computer is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Other {
    On,
    Away,
    /// It was never reached, so nothing is known of it.
    Never,
    /// Its Nova is from before this one.
    Older,
}
use Other::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Agent(&'static str),
    /// It has an address, so one can sign in to it anywhere.
    Service,
    /// A program on its computer.
    Program,
    Mailbox,
    GitHub,
    Plugin,
}

fn agent(name: &str, set: Set) -> AgentInfo {
    AgentInfo {
        name: name.into(),
        label: nova_desk::known::label(name).unwrap_or(name).into(),
        version: (!matches!(set, Missing | Off)).then(|| "1.0.0".into()),
        signed_in: match set {
            Good => Some(true),
            SignedOut => Some(false),
            _ => None,
        },
        says_who: true,
        out: set == Off,
        ..AgentInfo::default()
    }
}

fn server(id: ServerId, reach: Reach, set: Set) -> Server {
    Server {
        id,
        rev: 0,
        name: "Linear".into(),
        login: match (&reach, set) {
            (Reach::Address(_), SignedOut) => Some(Login::Needed),
            (Reach::Address(_), _) => Some(Login::Saved),
            _ => None,
        },
        reach,
        keys: vec![],
        on: set != Off,
        not_in: vec![],
        works: match set {
            Good | Off => Works::Yes,
            SignedOut => Works::No("Sign in to use this service.".into()),
            _ => Works::No(WANTS_KEY.into()),
        },
        tools: vec![Tool { name: "look".into(), about: String::new(), reads: true }],
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: false,
        presses: false,
        apart: false,
        brings: vec![],
        trying: None,
        loading: false,
        made: 0,
    }
}

fn mailbox(address: &str) -> Reach {
    let args = ["mcp", "mailbox", address, "imap.fruit.invalid", "smtp.fruit.invalid"];
    Reach::Program { command: "nova".into(), args: args.map(Into::into).into() }
}

fn reach(kind: Kind) -> Option<Reach> {
    Some(match kind {
        Kind::Service => Reach::Address("https://fruit.invalid/mcp".into()),
        Kind::Program => Reach::Program { command: "fruit".into(), args: vec!["serve".into()] },
        Kind::Mailbox => mailbox("shop@fruit.invalid"),
        _ => return None,
    })
}

struct Two {
    app: App,
    all: Vec<Engine>,
    rng: Rng,
    list: Connected,
    never: bool,
}

impl Two {
    fn new(names: &[&str]) -> Self {
        let mut all: Vec<_> = names.iter().zip(7..).map(|(name, seed)| Engine::new(name, seed)).collect();
        all.iter_mut().for_each(|it| {
            (it.calm, it.part) = (true, 1000);
            it.make_nova();
            it.parts.insert(Part::Github, github(Missing));
        });
        // Without any agent here all of them stand there by themselves.
        all[MAC].agents = vec![agent("mine", Good)];
        Self { app: App::here(names.len(), 1), all, rng: Rng(1), list: Connected::default(), never: false }
    }

    /// The thing is so on this computer. Nothing is known here of it before the next `rest`.
    fn set(&mut self, at: usize, kind: Kind, set: Set) -> Option<ServerId> {
        let engine = &mut self.all[at];
        match kind {
            Kind::Agent(name) => {
                engine.agents.retain(|it| it.name != name);
                engine.agents.push(agent(name, set));
                let is = match set {
                    Good => Is::Good,
                    SignedOut => Is::SignedOut,
                    Missing => Is::Missing,
                    Off => Is::Unused,
                    Broken => Is::Silent,
                };
                engine.parts.insert(Part::Agent(name.into()), stands(Part::Agent(name.into()), is));
            }
            Kind::GitHub => drop(engine.parts.insert(Part::Github, github(set))),
            Kind::Plugin => {
                let one = Plugin {
                    id: ServerId::new().0,
                    name: "fruit".into(),
                    parts: vec!["Runs peel --key PEEL-SECRET".into()],
                    defaults: 0,
                    issue: None,
                    servers: vec![],
                };
                engine.plugins = (set != Missing).then_some(one).into_iter().collect();
            }
            _ if set == Missing => {}
            _ => {
                let id = ServerId::new();
                engine.write(vec![Row::Server(server(id, reach(kind).unwrap(), set))], vec![]);
                return Some(id);
            }
        }
        None
    }

    /// Everything arrives, also what the list asks for while it shows.
    fn rest(&mut self) {
        for _ in 0..3 {
            self.arrives();
            self.app.desk.ask_server(servers::AskServer::Plugins);
            self.list.turn(&self.app.desk, None, 100.0);
            for row in self.list.turn(&self.app.desk, None, 101.0).asks {
                nova_desk::connected::ask(&mut self.app.desk, row);
            }
        }
        self.arrives();
        self.list.turn(&self.app.desk, None, 101.0);
    }

    /// Whoever signed in is asked again, as the window does while a sign-in runs.
    fn asks_again(&mut self, name: &str) {
        self.app.desk.look_again();
        self.app.desk.check(MAC, Part::Agent(name.into()));
        self.rest();
    }

    fn arrives(&mut self) {
        let roads = if self.never { DESK } else { self.all.len() };
        loop {
            self.app.act(&mut self.all);
            let mut more = false;
            for at in 0..roads {
                more |= self.app.step(&mut self.all, at, &mut self.rng);
            }
            if !more {
                return;
            }
        }
    }

    fn cut(&mut self, at: usize) {
        self.app.cut(&mut self.all, at);
        self.app.act(&mut self.all);
        self.list.turn(&self.app.desk, None, 102.0);
    }
}

fn stands(part: Part, is: Is) -> Result<Health, No> {
    Ok(Health { part, is, words: String::new(), version: String::new(), took_ms: 40, breaks: vec![] })
}

fn github(set: Set) -> Result<Health, No> {
    let is = match set {
        Good => Is::Good,
        SignedOut => Is::SignedOut,
        Missing | Off => Is::Missing,
        Broken => Is::Silent,
    };
    stands(Part::Github, is)
}

/// What the table says of a thing: its group, the computer that it needs, and what its button says.
type Case = (Where, Option<usize>, Option<&'static str>);

/// The press that signs in or brings it here, where it is signed out or not here at all.
fn brings(kind: Kind, here: Set) -> Option<&'static str> {
    match (kind, here) {
        (Kind::Agent(_), Missing) => Some("Install here"),
        // It takes the plans of others, so one says which.
        (Kind::Agent("omp"), SignedOut) => Some("Choose"),
        (_, SignedOut) => Some("Sign in here"),
        (Kind::Service, Missing) => Some("Sign in here too"),
        (Kind::Mailbox, Missing) => Some("Connect here"),
        (Kind::GitHub, Missing) if nova_desk::known::github_installs().is_none() => Some("Get it here"),
        (Kind::GitHub, Missing) => Some("Install here"),
        _ => None,
    }
}

/// The table of issue 727, as somebody would say it. Nothing: it has no row.
fn table(kind: Kind, here: Set, there: Set, how: Other) -> Option<Case> {
    let never = how == Never || how == Older && kind == Kind::Plugin;
    let there = if never { Missing } else { there };
    let moves = !matches!(kind, Kind::Program | Kind::Plugin);
    Some(match (here, there) {
        (Good, _) => (Where::Here, None, None),
        (Off, Good) => (Where::There, Some(DESK), None),
        (Off, _) => (Where::Here, None, None),
        (Broken, Good) => (Where::There, Some(DESK), None),
        (_, Good) => (Where::There, Some(DESK), brings(kind, here)),
        (Missing, Missing) => return None,
        (Missing, Off) => (Where::There, Some(DESK), None),
        (Missing, _) if !moves => (Where::There, Some(DESK), None),
        (Missing, _) => (Where::SignIn, Some(DESK), brings(kind, here)),
        // As before there was another one.
        (SignedOut | Broken, _) => (Where::SignIn, None, None),
    })
}

/// One that a computer does not have, or that the person took out there, is not there for anybody else.
fn can_be(kind: Kind, set: Set, at: usize) -> bool {
    match kind {
        Kind::Agent(_) => at == MAC && set != Off || at == DESK && !matches!(set, Off | Broken),
        Kind::Service => true,
        // It has no sign-in in the browser.
        Kind::Program | Kind::Mailbox => set != SignedOut,
        Kind::GitHub => set != Off && !(at == DESK && set == Broken),
        Kind::Plugin => matches!(set, Good | Missing),
    }
}

#[test]
fn each_thing_is_in_one_of_three_groups_with_one_press_at_most() {
    let kinds = AGENTS.map(Kind::Agent).into_iter().chain([
        Kind::Service,
        Kind::Program,
        Kind::Mailbox,
        Kind::GitHub,
        Kind::Plugin,
    ]);
    let sets = [Good, SignedOut, Missing, Off, Broken];
    let mut many = 0;
    for kind in kinds {
        for (here, there) in sets.iter().flat_map(|here| sets.map(|there| (*here, there))) {
            if !can_be(kind, here, MAC) || !can_be(kind, there, DESK) {
                continue;
            }
            for how in [On, Away, Never, Older] {
                one_case(kind, here, there, how);
                many += 1;
            }
        }
    }
    assert!(many > 400, "{many}");
}

fn one_case(kind: Kind, here: Set, there: Set, how: Other) {
    let case = format!("{kind:?}: {here:?} here, {there:?} on the other one, which is {how:?}");
    let mut two = Two::new(&["Mac", "Desk"]);
    two.never = how == Never;
    two.all[DESK].old = how == Older;
    two.set(MAC, kind, here);
    two.set(DESK, kind, there);
    two.rest();
    if let (Kind::Agent(name), Broken) = (kind, here) {
        two.app.desk.check(MAC, Part::Agent(name.into()));
        two.rest();
    }
    if how == Away {
        two.cut(DESK);
    }
    let d = &two.app.desk;
    let nick = d.nick(DESK);
    let wanted = table(kind, here, there, how);
    if kind == Kind::Plugin {
        let all = works::plugins(d);
        let is = all.iter().find(|it| it.name == "fruit").map(|it| (it.place.at, it.place.needs));
        assert_eq!(is, wanted.map(|it| (it.0, it.1)), "{case}");
        return;
    }
    let is = |row: &Line| match (kind, row) {
        (Kind::Agent(name), Line::Agent(at)) => two.all[MAC].agents[*at].name == name,
        (Kind::GitHub, Line::GitHub) => true,
        (Kind::Service | Kind::Program | Kind::Mailbox, Line::Server(_)) => true,
        _ => false,
    };
    let rows: Vec<_> = two.list.rows().iter().copied().filter(is).collect();
    let Some((at, needs, press)) = wanted else {
        assert_eq!(rows, [], "{case}");
        return;
    };
    // An agent that is not on this computer has its place in the list of this one all the same.
    let [row] = rows[..] else { panic!("{case}: {rows:?}") };
    let place = two.list.place(d, row);
    assert_eq!((place.at, place.needs), (at, needs), "{case}");
    let groups = two.list.groups(d);
    let stand: Vec<_> = groups.iter().filter(|it| it.1.contains(&row)).map(|it| it.0).collect();
    assert_eq!(stand, [at], "{case}");
    let it = two.list.stands(d, row);
    let says = it.does.as_ref().map(|it| it.0);
    let helps = at == Where::There && there == Broken && how != Away;
    if helps {
        assert_eq!(says, Some("Give it a key"), "{case}: as before, what helps stands beside what is wrong");
    } else if at != Where::Here && needs.is_some() {
        assert_eq!(says, press, "{case}: {it:?}");
    }
    let good_there = there == Good && at == Where::There;
    if good_there && how == Away {
        assert_eq!(
            (it.about, it.away, it.bad, it.idle),
            (format!("{nick} is away"), Some(DESK), false, true),
            "{case}"
        );
    } else if good_there {
        // An agent works over there, in a session of that computer. A service is used from here through it.
        let on = match row {
            Line::Server(_) => format!("Works through {nick}"),
            _ => format!("Works while {nick} is on"),
        };
        assert_eq!((it.about, it.away, it.bad, it.idle), (on, None, false, false), "{case}");
    } else if at == Where::SignIn && needs.is_some() && there == SignedOut {
        assert_eq!((it.about, it.bad), (format!("Signed out on {nick}"), false), "{case}");
    } else if there == Off && at == Where::There {
        assert_eq!((&*it.about, it.bad, it.away), ("off", false, None), "{case}: switched off stays quiet");
    }
    // What is wrong here is not hidden by what works there: it stands in the opened row, with what helps.
    let wrong = works::wrong_here(&two.list, d, row);
    assert_eq!(wrong.is_some(), here == Broken && good_there, "{case}: {wrong:?}");
}

/// With one computer there is nothing to tell apart: each row says and offers what it did before.
#[test]
fn with_one_computer_nothing_is_said_of_another() {
    for set in [Good, SignedOut, Off, Broken] {
        let mut one = Two::new(&["Mac"]);
        let id = one.set(MAC, Kind::Service, set).unwrap();
        one.set(MAC, Kind::Agent("codex"), set);
        one.rest();
        let d = &one.app.desk;
        assert!(one.list.groups(d).is_empty());
        let it = one.list.stands(d, Line::Server(id));
        assert!(it.away.is_none() && !it.about.contains("Works while"), "{it:?}");
    }
}

/// Two rows of one name said twice what is one thing for the person.
#[test]
fn what_is_here_and_there_stands_once_and_the_other_one_is_in_its_row() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let here = two.set(MAC, Kind::Service, Good).unwrap();
    let there = two.set(DESK, Kind::Service, SignedOut).unwrap();
    two.set(MAC, Kind::Mailbox, Good);
    two.all[DESK].write(vec![Row::Server(server(ServerId::new(), mailbox("Shop@Fruit.invalid"), Good))], vec![]);
    two.rest();
    let d = &two.app.desk;
    let servers = two.list.rows().iter().filter(|row| matches!(row, Line::Server(_))).count();
    assert_eq!(servers, 2, "{:?}", two.list.rows());
    assert_eq!(works::others_in(d, Line::Server(here)), [(DESK, there)]);
    assert_eq!(two.list.stands(d, Line::Server(here)).about, "1 tool for every agent");
}

/// Of two that have it the one that is on counts, wherever it stands in the list.
#[test]
fn of_several_computers_one_that_is_on_counts_first() {
    let mut all = Two::new(&["Mac", "Desk", "Mini"]);
    all.set(DESK, Kind::Program, Good);
    all.set(2, Kind::Program, Good);
    all.rest();
    let row = all.list.rows().iter().copied().find(|row| matches!(row, Line::Server(_))).unwrap();
    assert_eq!(all.list.place(&all.app.desk, row).needs, Some(DESK));
    all.cut(DESK);
    assert_eq!(all.list.place(&all.app.desk, row).needs, Some(2));
    let nick = all.app.desk.nick(2);
    assert_eq!(all.list.stands(&all.app.desk, row).about, format!("Works through {nick}"));
}

/// A computer that comes or goes moved the rows away under the pointer.
#[test]
fn no_row_changes_its_group_while_somebody_is_at_the_list() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let id = two.set(MAC, Kind::Service, SignedOut).unwrap();
    two.set(DESK, Kind::Service, Good);
    two.rest();
    let row = Line::Server(id);
    let at = |two: &Two| two.list.groups(&two.app.desk).iter().find(|it| it.1.contains(&row)).unwrap().0;
    assert_eq!(at(&two), Where::There);
    two.list.still = true;
    two.all[MAC].write(vec![Row::Server(server(id, reach(Kind::Service).unwrap(), Good))], vec![]);
    two.rest();
    assert_eq!(at(&two), Where::There, "somebody reads there");
    let it = two.list.stands(&two.app.desk, row);
    assert_eq!(it.about, "1 tool for every agent", "what it says is true at once");
    two.list.still = false;
    two.rest();
    assert_eq!(at(&two), Where::Here);
}

/// While a service is tried nobody knows how it stands, and it went to another group and back.
#[test]
fn what_is_being_tried_stays_in_its_group() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let id = two.set(DESK, Kind::Program, Good).unwrap();
    let here = two.set(MAC, Kind::Service, Good).unwrap();
    two.rest();
    let tries = |id, kind| {
        let it = server(id, reach(kind).unwrap(), Good);
        Row::Server(Server { works: Works::Trying, tools: vec![], ..it })
    };
    let (there, own) = (tries(id, Kind::Program), tries(here, Kind::Service));
    two.all[DESK].write(vec![there], vec![]);
    two.all[MAC].write(vec![own], vec![]);
    two.rest();
    let place = |id| two.list.place(&two.app.desk, Line::Server(id)).at;
    assert_eq!((place(id), place(here)), (Where::There, Where::Here));
}

/// The sign-in that somebody just began stood behind the words about the other computer, without its way back.
#[test]
fn a_sign_in_that_goes_on_here_says_so() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let id = two.set(MAC, Kind::Service, SignedOut).unwrap();
    two.set(DESK, Kind::Service, Good);
    let waits = server(id, reach(Kind::Service).unwrap(), SignedOut);
    two.all[MAC].write(vec![Row::Server(Server { login: Some(Login::Waiting), ..waits })], vec![]);
    two.rest();
    let it = two.list.stands(&two.app.desk, Line::Server(id));
    assert_eq!(it.does, Some(("Cancel", Does::CancelSignIn(id))), "{it:?}");
}

/// An agent that this Nova does not know, from a newer one on the other computer.
#[test]
fn an_agent_that_only_the_other_computer_knows_has_a_row() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.set(DESK, Kind::Agent("fruit"), Good);
    two.set(DESK, Kind::Agent("codex"), Good);
    two.rest();
    let d = &two.app.desk;
    let theirs: Vec<_> = two.list.rows().iter().copied().filter(|it| matches!(it, Line::Theirs { .. })).collect();
    let says: Vec<Stands> = theirs.iter().map(|row| two.list.stands(d, *row)).collect();
    let says: Vec<_> = says.iter().map(|it| (&*it.title, it.does.as_ref().map(|it| it.0))).collect();
    assert_eq!(says, [("fruit", None), ("Codex", Some("Install here"))]);
}

/// What works only there is known also when Nova begins while the other computer sleeps.
#[test]
fn what_another_computer_had_is_known_after_a_restart_while_it_sleeps() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.set(DESK, Kind::GitHub, Good);
    two.set(DESK, Kind::Plugin, Good);
    two.set(DESK, Kind::Agent("codex"), Good);
    two.rest();
    let kept = |two: &Two| two.app.disk.values().any(|it| String::from_utf8_lossy(it).contains("PEEL-SECRET"));
    two.never = true;
    two.app.close_and_open(&mut two.all);
    assert!(!kept(&two), "what a plugin runs stays on its computer");
    two.list = Connected::default();
    two.rest();
    let d = &two.app.desk;
    let nick = d.nick(DESK);
    let plugins: Vec<_> = works::plugins(d).into_iter().map(|it| (it.name, it.place.at, it.place.needs)).collect();
    assert_eq!(plugins, [("fruit".into(), Where::There, Some(DESK))]);
    let github = two.list.rows().contains(&Line::GitHub);
    assert!(github, "{:?}", two.list.rows());
    assert!(!two.list.stands(d, Line::GitHub).about.is_empty() && !nick.is_empty());
}

/// Somebody opens Nova and goes to the Connections at once, while its engine only begins. "Nova's engine is not answering. Try
/// again" stood there and stayed, also when it was there for long.
#[test]
fn who_opens_the_connections_before_the_engine_is_there_has_all_of_them_once_it_is() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.set(MAC, Kind::Plugin, Good);
    two.app.close_and_open(&mut two.all);
    two.app.desk.ask_server(servers::AskServer::Plugins);
    assert!(two.app.desk.added.is_none(), "nobody added anything");
    two.arrives();
    two.arrives();
    assert_eq!(two.app.desk.plugins.len(), 1, "and nobody has to press for it");
}

/// Somebody who is only in one session of another person is told of none of it.
#[test]
fn a_room_of_somebody_else_is_no_computer_of_mine() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.all[DESK].room = true;
    two.set(DESK, Kind::Agent("codex"), Good);
    two.set(DESK, Kind::Plugin, Good);
    two.rest();
    let d = &two.app.desk;
    assert!(two.list.groups(d).is_empty() && works::plugins(d).is_empty());
    assert!(two.all[MAC].asked_plugins > 0);
    assert_eq!(two.all[DESK].asked_plugins, 0, "it is not even asked");
}

/// A service at `localhost` is another one on each computer, so nobody can sign in to it from elsewhere.
#[test]
fn an_address_of_the_computer_itself_belongs_to_that_one() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let own = || Reach::Address("http://localhost:3000/mcp".into());
    let (here, there) = (ServerId::new(), ServerId::new());
    let runs = |id, set| Row::Server(Server { login: None, ..server(id, own(), set) });
    two.all[MAC].write(vec![runs(here, Broken)], vec![]);
    two.all[DESK].write(vec![runs(there, Good)], vec![]);
    two.rest();
    let d = &two.app.desk;
    let at = |id| two.list.place(d, Line::Server(id)).at;
    assert_eq!((at(here), at(there)), (Where::SignIn, Where::There));
    assert_eq!(two.list.stands(d, Line::Server(there)).does, None);
}

/// One `turn`, as it runs before each picture, and all that the list asks for one. Each service is on all three computers.
#[test]
#[ignore = "a time to look at: with --release, before and after a change"]
fn a_list_of_a_hundred_services_at_each_of_three_computers() {
    let mut many = Two::new(&["Mac", "Desk", "Attic"]);
    for (at, all) in many.all.iter_mut().enumerate() {
        let one = |n: usize| {
            let reach = match n % 4 {
                0 => mailbox(&format!("shop{n}@fruit.invalid")),
                _ => Reach::Address(format!("https://fruit{n}.invalid/mcp")),
            };
            Row::Server(server(ServerId::new(), reach, if (n + at).is_multiple_of(3) { SignedOut } else { Good }))
        };
        all.write((0..100).map(one).collect(), vec![]);
    }
    many.rest();
    let d = &many.app.desk;
    assert_eq!(many.list.rows().iter().filter(|it| matches!(it, Line::Server(_))).count(), 100);
    let ms = |began: std::time::Instant| began.elapsed().as_secs_f64() * 1000.0;
    let mut list = Connected::default();
    let began = std::time::Instant::now();
    list.turn(d, None, 1.0);
    let first = ms(began);
    let began = std::time::Instant::now();
    (0..20).for_each(|_| drop(list.turn(d, None, 1.0)));
    let turn = ms(began) / 20.0;
    let began = std::time::Instant::now();
    for _ in 0..20 {
        let rows: usize = list.groups(d).iter().map(|it| it.1.len()).sum();
        assert!(rows >= 100);
        list.rows().iter().for_each(|row| drop((list.place(d, *row), list.stands(d, *row))));
    }
    println!("the first turn {first:.2} ms, the next {turn:.2} ms, what the rows say {:.2} ms", ms(began) / 20.0);
}

/// What one just connected stands on top, where one looks. While the pointer is at the list it pushed away what lies there.
#[test]
fn a_service_that_comes_pushes_none_away_under_the_pointer() {
    let mut two = Two::new(&["Mac"]);
    let old = [Good, Good, SignedOut].map(|set| Line::Server(two.set(MAC, Kind::Service, set).unwrap()));
    two.rest();
    let all = |two: &Two| two.list.rows().iter().copied().filter(|row| row.group() == 0).collect::<Vec<_>>();
    let was = all(&two);
    assert!(old.iter().all(|row| was.contains(row)), "{was:?}");
    two.list.still = true;
    // Also one that needs the person.
    for set in [Good, SignedOut] {
        let new = Line::Server(two.set(MAC, Kind::Service, set).unwrap());
        two.rest();
        let now = all(&two);
        assert_eq!(now[..was.len()], was, "{set:?}");
        assert!(now.contains(&new), "it is there at once");
    }
    two.list.still = false;
    let new = Line::Server(two.set(MAC, Kind::Service, Good).unwrap());
    two.rest();
    assert_eq!(all(&two)[0], new);
}

/// One signs in with the pointer on the row of the other computer. The new one takes its place when the pointer has left.
#[test]
fn a_row_does_not_change_into_the_one_of_this_computer_under_the_pointer() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let there = two.set(DESK, Kind::Service, Good).unwrap();
    two.rest();
    two.list.still = true;
    let here = two.set(MAC, Kind::Service, Good).unwrap();
    two.rest();
    let (old, new) = (Line::Server(there), Line::Server(here));
    let has = |two: &Two, row| two.list.rows().contains(&row);
    assert!(has(&two, old) && !has(&two, new), "{:?}", two.list.rows());
    let says = two.list.stands(&two.app.desk, old);
    assert_eq!((&*says.about, says.does), ("1 tool for every agent", None), "only its place waits");
    let group = two.list.groups(&two.app.desk).into_iter().find(|it| it.1.contains(&old)).unwrap().0;
    assert_eq!(group, Where::There);
    two.list.still = false;
    two.rest();
    assert!(!has(&two, old) && has(&two, new), "{:?}", two.list.rows());
    assert_eq!(two.list.place(&two.app.desk, new).at, Where::Here);
}

/// One agent signed in with one account here and another one there is one row, and nobody shall take the other for this one.
#[test]
fn an_agent_with_another_account_there_says_both() {
    let of = |name: &str| {
        let one = |id: &str, name: &str| Account {
            id: id.into(),
            name: name.into(),
            signed_in: Some(true),
            sign_in: String::new(),
            sign_out: String::new(),
        };
        let all = vec![one("", name), one("b", "Spare")];
        AgentInfo { accounts: Some(Accounts { all, uses: String::new(), next: one("c", "") }), ..agent("codex", Good) }
    };
    let said = |here: AgentInfo, there: AgentInfo| {
        let mut two = Two::new(&["Mac", "Desk"]);
        two.all[MAC].agents.push(here);
        two.all[DESK].agents.push(there);
        two.rest();
        works::accounts(&two.app.desk, Line::Agent(1))
    };
    assert_eq!(said(of("Work"), of("Home")), [(MAC, "Work".to_owned()), (DESK, "Home".to_owned())]);
    assert_eq!(said(of("Work"), of("Work")), [], "it is the same one");
    assert_eq!(said(of("Work"), agent("codex", Good)), [], "there nobody says one");
}

/// What a first page offers while nobody can answer here: who works now, on a computer that is on.
#[test]
fn a_first_page_offers_only_who_can_answer_now() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.all[MAC].agents = vec![agent("codex", Missing), agent("grok", SignedOut), agent("claude", Good)];
    two.all[DESK].agents =
        vec![agent("codex", Good), agent("grok", SignedOut), agent("claude", Good), agent("omp", Good)];
    two.rest();
    let names = |two: &Two| works::lends(&two.app.desk).into_iter().map(|it| it.agent).collect::<Vec<_>>();
    assert_eq!(names(&two), ["codex", "omp"], "neither who is here anyway nor who is signed out there");
    two.app.cut(&mut two.all, DESK);
    assert_eq!(names(&two), [""; 0], "it is away");
}

/// Everything of every kind works on the Desk, and here only one agent does.
fn lends_all() -> Two {
    let mut two = Two::new(&["Mac", "Desk"]);
    for name in AGENTS {
        two.set(MAC, Kind::Agent(name), Missing);
        two.set(DESK, Kind::Agent(name), Good);
        two.all[DESK].agents.last_mut().unwrap().models =
            vec![ModelInfo { id: name.into(), label: name.into(), efforts: vec![], usual: None, is: None }];
    }
    for kind in [Kind::Service, Kind::Program, Kind::Mailbox, Kind::GitHub, Kind::Plugin] {
        two.set(DESK, kind, Good);
    }
    two.rest();
    two
}

/// What stands under which head, the plugins with it.
fn heads(two: &Two) -> Vec<(Where, usize)> {
    let d = &two.app.desk;
    let plugins = works::plugins(d);
    let of = |(at, rows): (Where, Vec<Line>)| (at, rows.len() + plugins.iter().filter(|it| it.place.at == at).count());
    two.list.groups(d).into_iter().map(of).collect()
}

/// What a new session here is offered of the Desk: its models once the session goes there, also while it is away, for what one
/// writes then waits for it. The list of this computer has none of them.
fn from_there(two: &mut Two) -> usize {
    let (d, new) = (&mut two.app.desk, ThingId::new());
    d.choose_model(new);
    assert_eq!(of_the_desk(d), 0, "that is the list of this computer");
    if d.own_computers().iter().all(|it| it.0 != DESK) {
        return 0;
    }
    d.choose_computer(new, DESK);
    assert_eq!(d.host_for(new), DESK);
    of_the_desk(d)
}

/// So many models of the Desk stand in the list that is open. There each of the agents has one that is called like it, and
/// here none is installed and none has any.
fn of_the_desk(d: &nova_desk::Desk) -> usize {
    let of = |it: &&nova_desk::Model| AGENTS.contains(&&*it.agent) && it.id.as_ref() == Some(&it.agent);
    d.choosing().unwrap().all.iter().filter(of).count()
}

#[test]
fn what_is_lent_stands_there_away_and_back_and_while_the_other_one_waits_for_a_yes() {
    let mut two = lends_all();
    let was = heads(&two);
    assert_eq!(was, [(Where::Here, 1), (Where::There, 12)]);
    assert_eq!(from_there(&mut two), 7);
    two.cut(DESK);
    assert_eq!((heads(&two), from_there(&mut two)), (was.clone(), 7), "away, and its list stands as it was");
    assert!(two.app.desk.absent(DESK).is_some());
    two.rest();
    assert_eq!((heads(&two), from_there(&mut two)), (was.clone(), 7), "back");
    let says = |two: &Two| {
        two.list.rows().iter().map(|row| two.list.stands(&two.app.desk, *row)).map(|it| (it.about, it.does)).collect()
    };
    let before: Vec<_> = says(&two);
    let space = two.all[DESK].space("Shop");
    let waits = two.all[DESK].thread(space, "Refunds");
    two.all[DESK].change(waits, |it| it.mark = Mark::Asks);
    two.rest();
    assert_eq!(two.app.desk.thing(waits).unwrap().mark, Mark::Asks);
    let now: Vec<_> = says(&two);
    assert_eq!((heads(&two), now), (was, before), "a yes at the Desk is given there, and no row here offers one");
}

/// Whichever of the two took it back. Nothing says that it would work again with the other computer on.
#[test]
fn what_was_lent_is_gone_with_the_pairing() {
    for there in [true, false] {
        let mut two = lends_all();
        assert_eq!(from_there(&mut two), 7);
        let road = two.app.road(DESK);
        two.app.desk.hear(&road, Down::Bye { words: nova_model::NO_ENTRY.into() });
        if !there {
            two.app.desk.forget_computer(&road);
        }
        assert_eq!(of_the_desk(&two.app.desk), 0, "the choice that was open while it happened");
        let adds = two.app.desk.choosing().unwrap().others.len();
        assert!(!there || adds == 0, "nobody signs in on one that took the pairing back, {adds}");
        two.list.turn(&two.app.desk, None, 103.0);
        let d = &two.app.desk;
        assert_eq!((heads(&two), works::plugins(d).len()), (vec![], 0), "one computer, as before the pairing");
        let left = two.list.rows().iter().map(|row| two.list.stands(d, *row));
        let left: Vec<_> = left.filter(|it| it.about.contains("Desk")).collect();
        assert_eq!(left, [], "taken back there: {there}");
        assert!(works::lends(d).is_empty());
        assert_eq!(d.own_computers().len(), 1 + usize::from(there), "it says why, until one removes it here too");
        assert_eq!(from_there(&mut two), 0);
    }
}

/// What one press can give this computer, as one reads it, and whether its program comes first.
fn lacks(two: &Two) -> Vec<(String, bool)> {
    let sum = two.list.sum(&two.app.desk).expect("there are two computers");
    sum.lacks.into_iter().map(|it| (it.title, it.comes)).collect()
}

#[test]
fn how_a_computer_stands_is_said_in_one_line() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.rest();
    let d = &two.app.desk;
    let through = |here, n, nowhere| {
        let through = if n == 0 { vec![] } else { vec![(DESK, n)] };
        works::Sum { here, nowhere, through, ..works::Sum::default() }.says(d)
    };
    let says = |here, nowhere| through(here, 0, nowhere);
    assert_eq!(says(1, 4), "1 works here, 4 need a sign-in");
    assert_eq!(says(9, 1), "9 work here, 1 needs a sign-in");
    assert_eq!(says(3, 0), "3 work here");
    assert_eq!(says(0, 2), "Nothing works here yet, 2 need a sign-in");
    assert_eq!(through(0, 3, 0), "3 work through Desk");
    assert_eq!(through(2, 1, 1), "2 work here, 1 works through Desk, 1 needs a sign-in");
}

/// A plan stays with its computer: signed out here it is missing, also where the other one has it. Where even its program is
/// not here that comes first, but only for a plan that the person uses over there.
#[test]
fn each_agent_that_one_can_sign_in_to_with_one_press_is_missing() {
    for name in AGENTS {
        for (here, there) in
            [SignedOut, Missing].into_iter().flat_map(|it| [Good, SignedOut, Missing].map(|to| (it, to)))
        {
            let case = format!("{name}: {here:?} here, {there:?} there");
            let mut two = Two::new(&["Mac", "Desk"]);
            two.set(MAC, Kind::Agent(name), here);
            two.set(DESK, Kind::Agent(name), there);
            two.rest();
            let label = nova_desk::known::label(name).unwrap().to_owned();
            // OMP asks first which plan it is to use.
            let one = match (name, here) {
                ("omp", _) => None,
                (_, SignedOut) => Some((label, false)),
                (_, Missing) if there == Good => Some((label, true)),
                _ => None,
            };
            assert_eq!(lacks(&two), Vec::from_iter(one), "{case}");
        }
    }
}

#[test]
fn what_works_through_the_other_computer_is_not_missing() {
    for (kind, here, there, missing) in [
        (Kind::Service, Missing, Good, false),
        (Kind::Service, SignedOut, Good, false),
        (Kind::Service, SignedOut, Missing, true),
        (Kind::Service, Missing, SignedOut, true),
        (Kind::Service, Broken, Missing, true),
        (Kind::Service, Off, Missing, false),
        (Kind::Mailbox, Missing, Good, false),
        (Kind::Mailbox, Missing, Broken, true),
        (Kind::Program, Missing, Good, false),
        // It asks for a key, and its press takes one.
        (Kind::Program, Broken, Missing, true),
        (Kind::GitHub, SignedOut, Good, true),
        (Kind::GitHub, SignedOut, Missing, true),
    ] {
        let case = format!("{kind:?}: {here:?} here, {there:?} there");
        let mut two = Two::new(&["Mac", "Desk"]);
        two.set(MAC, kind, here);
        two.set(DESK, kind, there);
        two.rest();
        assert_eq!(lacks(&two).len(), usize::from(missing), "{case}: {:?}", lacks(&two));
        let through = there == Good && here != Good;
        let sum = two.list.sum(&two.app.desk).unwrap();
        assert_eq!(sum.through, if through { vec![(DESK, 1)] } else { vec![] }, "{case}");
    }
}

/// The same is said before the list was ever open, as on the first page of a new computer.
#[test]
fn the_sum_is_the_same_with_and_without_the_list() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.set(MAC, Kind::Agent("grok"), SignedOut);
    two.set(DESK, Kind::Agent("codex"), Good);
    two.set(DESK, Kind::Service, Good);
    two.rest();
    let sum = two.list.sum(&two.app.desk).unwrap();
    assert_eq!((sum.here, sum.missing, sum.nowhere, &*sum.through), (1, 2, 1, &[(DESK, 2)][..]));
    let again = Connected::default().sum(&two.app.desk).unwrap();
    assert_eq!(sum, again);
    let alone = Two::new(&["Mac"]);
    assert_eq!(alone.list.sum(&alone.app.desk), None, "one computer has nothing to sum up");
}

/// One is on its way: it is missing until it works, or the number would go down with the press.
#[test]
fn what_is_signed_in_to_right_now_still_counts() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let id = two.set(MAC, Kind::Service, SignedOut).unwrap();
    two.rest();
    assert_eq!(two.list.sum(&two.app.desk).unwrap().missing, 1);
    let waits = server(id, reach(Kind::Service).unwrap(), SignedOut);
    two.all[MAC].write(vec![Row::Server(Server { login: Some(Login::Waiting), ..waits })], vec![]);
    two.rest();
    let sum = two.list.sum(&two.app.desk).unwrap();
    assert_eq!((sum.missing, sum.lacks.len()), (1, 0), "nobody begins it a second time");
}

/// What the person signed in to goes up while they watch, also with the pointer on it. Everything else stays where it is.
#[test]
fn what_one_signed_in_to_goes_up_also_under_the_pointer() {
    let mut two = Two::new(&["Mac", "Desk"]);
    let there = two.set(DESK, Kind::Service, Good).unwrap();
    two.set(MAC, Kind::Agent("codex"), SignedOut);
    two.set(MAC, Kind::Agent("grok"), SignedOut);
    two.rest();
    two.list.still = true;
    let here = two.set(MAC, Kind::Service, Good).unwrap();
    two.set(MAC, Kind::Agent("codex"), Good);
    two.set(MAC, Kind::Agent("grok"), Good);
    two.asks_again("codex");
    two.asks_again("grok");
    let of = |two: &Two, name: &str| {
        let at = two.all[MAC].agents.iter().position(|it| it.name == name).unwrap();
        two.list.groups(&two.app.desk).into_iter().find(|it| it.1.contains(&Line::Agent(at))).unwrap().0
    };
    assert_eq!((of(&two, "codex"), of(&two, "grok")), (Where::SignIn, Where::SignIn));
    for want in [Want::Agent("codex".into()), Want::Server(there)] {
        assert!(works::is_in(&two.app.desk, &want), "{want:?}");
        two.list.goes_up(&two.app.desk, &want);
    }
    two.rest();
    assert_eq!((of(&two, "codex"), of(&two, "grok")), (Where::Here, Where::SignIn));
    let rows = two.list.rows();
    assert!(rows.contains(&Line::Server(here)) && !rows.contains(&Line::Server(there)), "{rows:?}");
    assert_eq!(two.list.place(&two.app.desk, Line::Server(here)).at, Where::Here);
}

/// An agent that came here has another row than it had, and is the same one.
/// Its program says there that one is signed in. Nobody hears of that unless it is asked, also while the list is open.
#[test]
fn the_github_of_a_computer_that_comes_while_the_list_is_open_is_known() {
    let mut two = Two::new(&["Laptop", "Desk"]);
    two.set(DESK, Kind::GitHub, Good);
    two.never = true;
    two.rest();
    two.never = false;
    two.arrives();
    let row = nova_desk::connected::Row::GitHub;
    let clock = [102.0, 103.0, 104.0];
    let asks =
        clock.map(|clock| two.list.turn(&two.app.desk, None, clock).asks.iter().filter(|it| **it == row).count());
    assert_eq!(asks, [1, 0, 0], "it is asked once");
    nova_desk::connected::ask(&mut two.app.desk, row);
    two.arrives();
    two.list.turn(&two.app.desk, None, 105.0);
    assert!(two.list.rows().contains(&row));
}

#[test]
fn one_that_is_wanted_is_found_again_after_it_came() {
    let mut two = Two::new(&["Mac", "Desk"]);
    two.set(DESK, Kind::Agent("codex"), Good);
    two.rest();
    let sum = two.list.sum(&two.app.desk).unwrap();
    let want = sum.lacks[0].want.clone();
    assert_eq!(want, Want::Agent("codex".into()));
    assert!(!works::is_in(&two.app.desk, &want));
    two.set(MAC, Kind::Agent("codex"), SignedOut);
    two.rest();
    assert!(!works::is_in(&two.app.desk, &want));
    two.set(MAC, Kind::Agent("codex"), Good);
    two.asks_again("codex");
    assert!(works::is_in(&two.app.desk, &want));
}

/// 93: with one computer, too, one press signs in to all that ran out. There is still nothing to sum up.
#[test]
fn one_computer_alone_knows_what_one_press_can_sign_in_to() {
    let mut alone = Two::new(&["Mac"]);
    alone.set(MAC, Kind::Agent("grok"), SignedOut);
    alone.set(MAC, Kind::Agent("codex"), Good);
    alone.set(MAC, Kind::Service, SignedOut);
    alone.rest();
    let lacks = alone.list.lacks(&alone.app.desk);
    assert_eq!(lacks.len(), 2, "{lacks:?}");
    assert!(lacks.iter().all(|it| !it.comes), "nothing is installed that nobody asked for");
    assert_eq!(alone.list.sum(&alone.app.desk), None);
}
