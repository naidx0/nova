//! What Nova is connected to, in one list: how each part stands, the one thing to do about it, and "Check everything".
//!
//! A row says only what a program, a server or a device said itself. While a check runs each row keeps its words and turns
//! into its result as that comes. The rows keep their places as long as the list shows, so that no button moves away under
//! the pointer; what is not good stands on top the next time one comes.

use crate::adds::Adds;
use crate::known;
use crate::works::{self, Place, Sum, Want, Where};
use crate::{Desk, HERE, Reach, View, brings, words};
use nova_model::{
    AgentInfo, Beside, Kind, Ms, Server, ServerId,
    health::{Health, Is, Part},
    servers::{Login, NO_KEY, NO_PROGRAM, NO_REGISTER, NO_SIGN_IN, Reach as NetReach, WANTS_KEY, Works},
};

const NO_GH: &str = "its program gh is not on this computer yet";
/// The white of the pills is on its way for so many seconds, and nothing is built meanwhile.
const SOON: f64 = 0.3;
/// After so long a hanging server says what it waits for and when it gives up.
const LONG_TRY: Ms = 10_000;

/// A phone, or a computer that only uses this one, by the key it has.
pub type Phone = [u8; 32];

/// What a row is about.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Row {
    /// Its place among the agents of this computer.
    Agent(usize),
    /// An agent that only another computer knows, and its place among those of that one.
    Theirs {
        computer: usize,
        at: usize,
    },
    This,
    /// Its place among those of the desk.
    Computer(usize),
    /// The way outside. It is a row only while it does not work.
    Way,
    Phone(Phone),
    Server(ServerId),
    GitHub,
    /// No phone yet.
    Offer,
}

impl Row {
    /// Which of the three groups in Connections this row belongs to: 0 Services, 1 Agents, 2 Computers.
    pub fn group(self) -> usize {
        match self {
            Self::Server(_) | Self::GitHub => 0,
            Self::Agent(_) | Self::Theirs { .. } => 1,
            Self::This | Self::Computer(_) | Self::Way | Self::Phone(_) | Self::Offer => 2,
        }
    }
}

/// The one thing to do about it.
#[derive(Clone, PartialEq, Debug)]
pub enum Does {
    /// The vendor's own command, in a terminal, where one sees it.
    Run(String),
    /// The agent that was taken out of Nova comes back.
    Back(usize),
    /// The person shows where the program is.
    Program(usize),
    /// They say which plan it is to use.
    Uses(usize),
    /// It is asked once more.
    Look,
    /// Nova brings the newer program of this agent.
    Renew(usize),
    /// The same mailbox with another password.
    Password(String),
    /// The same server with another key.
    Key(ServerId),
    SignIn(ServerId),
    /// The same service once more, on the computer that the person sits at.
    Here(ServerId),
    CancelSignIn(ServerId),
    /// Agents may change things there from now on.
    Agents(ServerId),
    Code,
    /// Where one gets it.
    Page(&'static str),
    /// The terminal in which GitHub waits for the person.
    Terminal,
}

/// How far that is which brings the program of GitHub and signs in to it, in a terminal behind this list.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Gets {
    #[default]
    No,
    Runs,
    /// Nothing came of it, and why.
    Failed(String),
}

/// How far a sign-in to an agent is that runs behind the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Signs {
    /// Its program comes first.
    Comes,
    Browser,
}

/// How a row stands.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Stands {
    pub title: String,
    /// It needs the person.
    pub bad: bool,
    /// It is nothing that stands well or badly: off, or not there yet.
    pub idle: bool,
    pub about: String,
    /// Silent since then: `words::silent` says that and `about` nothing, as it changes by itself.
    pub silent: Option<Ms>,
    /// The computer that it needs is away, and `about` says that. Its sign says it as well.
    pub away: Option<usize>,
    pub does: Pill,
    /// The quieter one beside it.
    pub also: Pill,
}

/// What its button says and does.
pub(crate) type Pill = Option<(&'static str, Does)>;

/// How a row stands: whether it needs the person, and whether it is nothing that stands well or badly.
const GOOD: (bool, bool) = (false, false);
const BAD: (bool, bool) = (true, false);
const IDLE: (bool, bool) = (false, true);

fn stands(title: impl Into<String>, is: (bool, bool), about: impl Into<String>, does: Pill) -> Stands {
    Stands { title: title.into(), bad: is.0, idle: is.1, about: about.into(), does, ..Stands::default() }
}

#[derive(Default)]
pub struct Connected {
    /// It starts with the computer. Nothing when this program cannot.
    pub starts: Option<bool>,
    pub phones: Vec<Phone>,
    /// Another page for phones than `PHONE_PAGE`, for a test.
    pub page: Option<String>,
    /// What one connects now, step by step.
    pub adds: Adds,
    /// Also the agents that are not here: one wants another. Without any here they stand there by themselves.
    pub every: bool,
    /// Somebody wants GitHub, whose program is not here yet.
    pub github: bool,
    /// These computers were asked for GitHub, or are now.
    hubs: Vec<usize>,
    pub gets: Gets,
    /// Why an agent that was asked for did not come, by its name.
    pub failed: std::collections::HashMap<String, String>,
    /// The agents that somebody signs in to behind this list, by their names.
    pub signs: std::collections::HashMap<String, Signs>,
    rows: Vec<Row>,
    /// Somebody is at the list, with the pointer or the keys: no row changes its group meanwhile.
    pub still: bool,
    /// Those that the person signed in to: they go up at once, also under the pointer.
    ups: Vec<Row>,
    /// The group in which each row stands.
    places: std::collections::HashMap<Row, Place>,
    /// Where each works at this moment, and which services are the same: worked out once for each `turn`.
    now: std::collections::HashMap<Row, Place>,
    same: works::Same,
    /// Since when it shows without a break.
    shows: bool,
    /// Everything was asked, then.
    all: Option<Ms>,
    /// When what only this list shows is asked.
    asks: Option<f64>,
}

/// Where the page for a phone is. Nothing until it has an address of its own: nobody is sent to a page that is not there.
const PHONE_PAGE: Option<&str> = option_env!("NOVA_PHONE_PAGE");

/// Before a view.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Turn {
    /// What is asked now, with `ask`.
    pub asks: Vec<Row>,
    /// When something is over or due though nothing happens, by the clock of the window.
    pub next: Option<f64>,
}

/// The place of the computer that the person sits at.
pub fn here(d: &Desk) -> Option<usize> {
    d.own_computers().iter().find(|(_, it)| it.road == Some(HERE)).map(|(at, _)| *at)
}

pub fn agent(d: &Desk, at: usize) -> Option<&AgentInfo> {
    d.agents_at(here(d)?)?.get(at)
}

/// A thread that is not put away wants this one to answer.
fn wanted(d: &Desk, name: &str) -> bool {
    d.rows.awake().any(|it| !it.settled && matches!(&it.kind, Kind::Thread { pick: Some(pick) } if pick.agent == name))
}

/// Which question is about this row, and to which computer it goes. A phone cannot be asked: it says itself when it is here.
fn part(d: &Desk, row: Row) -> Option<(usize, Part)> {
    let here = here(d)?;
    Some(match row {
        Row::Agent(at) => (here, Part::Agent(agent(d, at)?.name.clone())),
        Row::Theirs { computer, at } => (computer, Part::Agent(works::their(d, computer, at)?.name.clone())),
        Row::This => (here, Part::Here),
        Row::Computer(at) => (at, Part::Here),
        Row::Way => (here, Part::Relay),
        Row::Server(id) => (d.host_of(id.0)?, Part::Server(id)),
        Row::GitHub => (here, Part::Github),
        Row::Phone(_) | Row::Offer => return None,
    })
}

/// What the last question gave.
pub fn asked(d: &Desk, row: Row) -> Option<(Ms, Health)> {
    let (at, part) = part(d, row)?;
    d.health(at, &part)
}

pub fn asking(d: &Desk, row: Row) -> bool {
    part(d, row).is_some_and(|(at, part)| d.checking(at, &part))
}

fn on(d: &Desk) -> Vec<usize> {
    d.own_computers().iter().filter(|(_, it)| it.reach == Reach::Here).map(|it| it.0).collect()
}

/// GitHub also at the other computers of the person that are on.
pub fn ask(d: &mut Desk, row: Row) {
    if let Some((at, part)) = part(d, row) {
        d.check(at, part);
    }
    if row == Row::GitHub && here(d).is_some() {
        on(d).into_iter().for_each(|at| d.check(at, Part::Github));
    }
}

/// Something of it is being asked.
pub fn checking(d: &Desk) -> bool {
    d.check_ends().is_some()
}

/// The reason is in the words of a program, and says by itself nothing to who did not press.
fn not_installed(why: &str) -> String {
    format!("Did not install. {why}")
}

impl Connected {
    /// Everything there is a row for. What nobody uses has none.
    fn there(&self, d: &Desk) -> Vec<Row> {
        let Some(here) = here(d) else { return vec![] };
        let mut all = vec![];
        if let Some(agents) = d.agents_at(here) {
            let every = self.every || agents.iter().all(|it| it.version.is_none());
            // One that was just taken out of Nova stays until one leaves, with its way back, and while it comes back. Whether
            // it is that or gone from this computer is asked first.
            let out = |row| self.rows.contains(&row) && asked(d, row).is_none_or(|(_, it)| it.is != Is::Missing);
            let shows = |at: usize, it: &AgentInfo| {
                every
                    || (it.version.is_some() && !it.silent())
                    || wanted(d, &it.name)
                    || out(Row::Agent(at))
                    || works::has_row(d, Row::Agent(at))
            };
            all.extend((0..agents.len()).filter(|at| shows(*at, &agents[*at])).map(Row::Agent));
            all.extend(works::theirs(d));
        }
        all.push(Row::This);
        all.extend(d.own_computers().iter().map(|(at, _)| *at).filter(|at| *at != here).map(Row::Computer));
        let asked = |part| d.health(here, &part).map(|(_, it)| it.is);
        all.extend(matches!(asked(Part::Relay), Some(Is::Wrong | Is::Silent)).then_some(Row::Way));
        all.extend(self.phones.iter().copied().map(Row::Phone));
        let lent = |it: &&&Server| d.host_of(it.id.0).is_none_or(|h| !works::taken_back(d, h));
        all.extend(d.servers().iter().filter(lent).map(|it| Row::Server(it.id)));
        all.extend(
            // It is asked a moment later, and has its place from the first picture on.
            asked(Part::Github)
                .map_or(d.taste.github, |is| {
                    !matches!(is, Is::Missing | Is::Unused) || self.github && is == Is::Missing
                })
                .then_some(Row::GitHub)
                .or_else(|| works::has_row(d, Row::GitHub).then_some(Row::GitHub)),
        );
        all.extend((self.phones.is_empty() && self.page().is_some()).then_some(Row::Offer));
        all
    }

    /// Where a phone is sent to.
    pub fn page(&self) -> Option<&str> {
        self.page.as_deref().or(PHONE_PAGE).filter(|it| !it.is_empty())
    }

    /// The rows from top to bottom.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Everything was asked at least once.
    pub fn found(&self) -> bool {
        self.all.is_some()
    }

    /// Where one has it: here, on another computer of the person, or nowhere yet.
    pub fn place(&self, d: &Desk, row: Row) -> Place {
        let now = self.now.get(&row).copied();
        now.unwrap_or_else(|| works::place(d, &works::Same::new(d), row, self.places.get(&row).copied()))
    }

    /// The rows under their heads, agents before services, once the person has a second computer. Nothing with one: there is
    /// nothing to tell apart. The computers themselves are in none of them.
    pub fn groups(&self, d: &Desk) -> Vec<(Where, Vec<Row>)> {
        if !works::several(d) {
            return vec![];
        }
        let at = |row: &Row| self.places.get(row).copied().unwrap_or_else(|| self.place(d, *row)).at;
        let of = |group| {
            let all = self.rows.iter().copied().filter(|row| row.group() < 2 && at(row) == group);
            let (agents, services): (Vec<_>, Vec<_>) = all.partition(|row| row.group() == 1);
            (group, [agents, services].concat())
        };
        [Where::Here, Where::There, Where::SignIn].map(of).into_iter().filter(|it| !it.1.is_empty()).collect()
    }

    /// The row in which this one stands now: itself, or the same service of another computer that took its place.
    pub fn stands_in(&self, row: Row) -> Row {
        if self.rows.contains(&row) {
            return row;
        }
        self.same.like(row).find(|it| self.rows.contains(it)).unwrap_or(row)
    }

    /// The person signed in to this one, so it takes its new place with the next picture, whoever is at the list.
    pub fn goes_up(&mut self, d: &Desk, want: &Want) {
        let same = works::Same::new(d);
        let row = works::row_of(d, want);
        self.ups.extend(row);
        self.ups.extend(row.into_iter().flat_map(|row| same.like(row)));
    }

    /// The groups in numbers, and what one press can give this computer. Nothing with one computer.
    pub fn sum(&self, d: &Desk) -> Option<Sum> {
        works::several(d).then(|| self.sums(d))
    }

    /// What one press can give this computer, also when it is the only one.
    pub fn lacks(&self, d: &Desk) -> Vec<works::Lack> {
        self.sums(d).lacks
    }

    fn sums(&self, d: &Desk) -> Sum {
        let fresh = self.now.is_empty().then(|| works::Same::new(d));
        let same = fresh.as_ref().unwrap_or(&self.same);
        let own = |row: &Row| row.group() < 2 && !same.folds(*row);
        let rows = self.there(d).into_iter().filter(own).map(|row| {
            let place = works::place(d, same, row, self.places.get(&row).copied());
            (row, place, works::says(self, d, same, row, place, self.alone(d, row)))
        });
        works::sum(self, d, rows)
    }

    /// How a row stands, with what the other computers of the person give it.
    pub fn stands(&self, d: &Desk, row: Row) -> Stands {
        let fresh = self.now.is_empty().then(|| works::Same::new(d));
        let same = fresh.as_ref().unwrap_or(&self.same);
        // Only the place of a row waits for the pointer. What it says is true at once.
        let head = same.head(row);
        works::says(self, d, same, head, self.place(d, row), self.alone(d, head))
    }

    /// The same without the other computers.
    pub fn alone(&self, d: &Desk, row: Row) -> Stands {
        match row {
            Row::Theirs { computer, at } => {
                let label = works::their(d, computer, at).map(|it| it.label.clone());
                stands(label.unwrap_or_default(), IDLE, "", None)
            }
            Row::Agent(at) => {
                let it = of_agent(d, at, row);
                let is = asked(d, row).map(|(_, it)| it.is).or_else(|| agent(d, at).map(AgentInfo::is));
                let why = agent(d, at).filter(|_| is == Some(Is::Missing)).and_then(|it| self.failed.get(&it.name));
                let signs = agent(d, at).filter(|_| is != Some(Is::Good)).and_then(|it| self.signs.get(&it.name));
                if let Some(signs) = signs {
                    let about = match signs {
                        Signs::Comes => "Installing",
                        Signs::Browser if agent(d, at).is_some_and(|it| known::signs_in_itself(&it.name)) => {
                            "Sign in in its terminal"
                        }
                        Signs::Browser => "Sign in in your browser",
                    };
                    return stands(it.title, IDLE, about, Some(("Show it", Does::Terminal)));
                }
                match why {
                    Some(why) => Stands { bad: true, idle: false, about: not_installed(why), ..it },
                    None => it,
                }
            }
            Row::This => {
                let several = here(d).is_some_and(|at| d.computer_of(at).is_some());
                let about = match self.starts {
                    Some(true) => STARTS,
                    Some(false) => "stops when you sign out",
                    None if several => "this one",
                    None => "",
                };
                let it = asked(d, row).map(|(_, it)| it.is).filter(|is| *is != Is::Good);
                let (about, does) = match it {
                    Some(Is::Silent) => ("its disk did not answer", Some(LOOK)),
                    Some(_) => ("Nova cannot keep its work", Some(LOOK)),
                    None => (about, None),
                };
                let breaks = breaks(d, row);
                let (about, does) = match &breaks {
                    Some(it) if does.is_none() => (&**it, Some(LOOK)),
                    _ => (about, does),
                };
                // A phone does not find a computer where nothing runs.
                let gone = here(d).is_some_and(|at| d.hosts[at].reach == Reach::Away);
                let (about, does) = if gone { ("its engine is not answering", Some(LOOK)) } else { (about, does) };
                let bad =
                    gone || it.is_some() || breaks.is_some() || self.starts == Some(false) && !self.phones.is_empty();
                stands(d.computer_at(HERE).map_or(words::THIS_COMPUTER, |it| it.name), (bad, false), about, does)
            }
            Row::Computer(at) => of_computer(d, at, row),
            Row::Way => stands("The way to your phone", BAD, "the relay cannot be reached", Some(LOOK)),
            Row::Phone(id) => {
                let it = phone(d, id);
                let (is, about) = match it {
                    Some(it) if it.here => (GOOD, "here".into()),
                    Some(it) if it.heard > 0 => (GOOD, format!("last heard {}", d.at_the_wall(it.heard))),
                    // Nobody knows yet that it works.
                    _ => (IDLE, "not heard yet".into()),
                };
                let called = |id: &Phone| (None, device(phone(d, *id).map_or("", |it| &it.name)));
                let names = nova_model::computer::apart(&self.phones.iter().map(called).collect::<Vec<_>>());
                let at = self.phones.iter().position(|it| *it == id);
                stands(at.map_or(called(&id).1, |at| &names[at]), is, about, None)
            }
            Row::Server(id) => d.server(id).map(|it| self.of_server(d, it, row)).unwrap_or_default(),
            Row::GitHub => {
                let why = if let Gets::Failed(why) = &self.gets { not_installed(why) } else { NO_GH.into() };
                let (is, about, does) = match asked(d, row).map(|(_, it)| it.is) {
                    None => (IDLE, "asking it", None),
                    Some(Is::Good) => (GOOD, "signed in", None),
                    Some(Is::Missing) if self.gets == Gets::Runs => (IDLE, "Installing", None),
                    Some(Is::SignedOut) if self.gets == Gets::Runs => {
                        (IDLE, "Sign in in the terminal", Some(("Show it", Does::Terminal)))
                    }
                    Some(Is::SignedOut) => {
                        (BAD, "not signed in", Some(("Sign in", Does::Run(known::GITHUB_SIGNS_IN.into()))))
                    }
                    Some(Is::Silent) => (BAD, "did not answer", Some(LOOK)),
                    Some(Is::Missing) => {
                        let does = known::github_installs()
                            .map_or(("Get it", Does::Page("https://cli.github.com")), |it| ("Install", Does::Run(it)));
                        (BAD, &*why, Some(does))
                    }
                    _ => (BAD, "does not say if you are signed in", Some(LOOK)),
                };
                stands("GitHub", is, about, does)
            }
            Row::Offer => stands("Use Nova on your phone", IDLE, "", Some(("Show the code", Does::Code))),
        }
    }

    fn of_server(&self, d: &Desk, it: &Server, row: Row) -> Stands {
        let mailbox = it.reach.mailbox();
        let title = mailbox.map_or_else(|| it.name.clone(), Into::into);
        let home = here(d);
        let at = d.host_of(it.id.0).filter(|at| Some(*at) != home);
        let mut local = None;
        if let Some(there) = at.and_then(|at| d.computer_of(at)).filter(|_| it.on && mailbox.is_none()) {
            let signs = it.login.is_some_and(|login| login != Login::Saved);
            // While its line is being made it stands as it was.
            let away = at.is_some_and(|at| d.away(at));
            let signed = it.login == Some(Login::Saved) && it.works == Works::Yes;
            if (signs || away || signed)
                && matches!(it.reach, NetReach::Address(_))
                && home.is_some_and(|here| !d.all::<Server>().any(|(one, at)| at == here && one.reach == it.reach))
            {
                local = Some(("Sign in here too", Does::Here(it.id)));
            }
            if signs || away {
                let about = if signs {
                    format!("Signed out on {there}")
                } else {
                    at.and_then(|at| d.absent(at)).map_or_else(|| format!("{there} is away"), |it| it.says())
                };
                return stands(title, IDLE, about, local);
            }
        }
        if it.on && it.login.is_some_and(|login| login != Login::Saved) {
            if it.login == Some(Login::Waiting) {
                return stands(title, IDLE, allows(d, it), Some(("Cancel", Does::CancelSignIn(it.id))));
            }
            if d.taste.slack_waits && it.reach.is_slack() {
                return stands(title, IDLE, "Waits for your admin", Some(("Sign in", Does::SignIn(it.id))));
            }
            let expired = it.login == Some(Login::Expired);
            let about = match expired {
                _ if d.has_shut_allow(it.id) => "You closed its page",
                true => "Sign-in expired",
                false => "Not signed in",
            };
            // That one has to sign in says the button.
            let about = if let Works::No(why) = &it.works
                && !why.starts_with("Sign in")
            {
                why
            } else {
                about
            };
            if wants_key(about) {
                return stands(title, BAD, about, Some(("Give it a key", Does::Key(it.id))));
            }
            let button = if expired { "Sign in again" } else { "Sign in" };
            return stands(title, BAD, about, Some((button, Does::SignIn(it.id))));
        }
        if it.wants_more() {
            return stands(title, IDLE, "Reads. Sign in for more", Some(("Sign in", Does::SignIn(it.id))));
        }
        // Nothing there says that it only reads, so nothing of it can be used before its switch is on.
        if it.on && it.works == Works::Yes && mailbox.is_none() && it.usable() == 0 && !it.tools.is_empty() {
            let does = Some(("Allow that", Does::Agents(it.id)));
            return stands(title, IDLE, "All of it can change things", does);
        }
        let count = it.usable();
        let count = if count == 1 { "1 tool".into() } else { format!("{count} tools") };
        let comes = if mailbox.is_some() { it.mail == Some(true) } else { brings::comes(it) };
        let good = match (mailbox, comes) {
            (Some(_), true) if it.agents => "new mail comes to the Inbox, agents may read it".into(),
            (Some(_), true) => "new mail comes to the Inbox".into(),
            (Some(_), false) if it.agents => "agents may read it".into(),
            (Some(_), false) => "nothing uses it".into(),
            (None, true) if !it.is_open() => "news in the Inbox, no agent reads it".into(),
            (None, false) if !it.is_open() => "nothing uses it".into(),
            (None, true) => format!("{count} for every agent, news in the Inbox"),
            (None, false) => format!("{count} for every agent"),
        };
        let (good, lacks) = brings::row(d, it).filter(|_| mailbox.is_none()).unwrap_or((good, false));
        let silent = it.works != Works::Yes && asked(d, row).is_some_and(|(_, it)| it.is == Is::Silent);
        let trying_long = |it: &Server| -> Option<String> {
            let (began, until) = it.trying.filter(|_| it.works == Works::Trying)?;
            if d.now() - began < LONG_TRY {
                return it.loading.then(|| "loading".into());
            }
            let left = ((until - d.now()).max(0) + 999) / 1_000;
            let gives_up = if left == 0 {
                "giving up now".into()
            } else if left >= 120 {
                format!("gives up in {} min", (left + 59) / 60)
            } else {
                format!("gives up in {left} s")
            };
            if it.loading {
                return Some(format!("loading, {gives_up}"));
            }
            let waits = if mailbox.is_some() {
                "the mail server"
            } else if matches!(it.reach, NetReach::Program { .. }) {
                "its program"
            } else {
                "the server"
            };
            Some(format!("waiting for {waits} to answer, {gives_up}"))
        };
        let (is, about) = match &it.works {
            _ if !it.on => (IDLE, "off".into()),
            _ if silent => (BAD, "did not answer".into()),
            Works::Trying if let Some(words) = trying_long(it) => (IDLE, words),
            // What it could do before stands until it says something else.
            Works::Trying if it.tools.is_empty() => (IDLE, "trying it".into()),
            Works::No(why) => (BAD, why.clone()),
            Works::Yes if self.adds.no_mail(d, it) => (IDLE, "works, but Nova finds no mail in it".into()),
            Works::Trying | Works::Yes if lacks => {
                return stands(title, BAD, good, (!brings::changed(it)).then_some(("Try again", Does::Look)));
            }
            Works::Trying | Works::Yes => (GOOD, good),
        };
        // A password that was not taken is not taken the next time either.
        let password = mailbox.filter(|_| about.contains("password"));
        let does = is.0.then(|| match password {
            Some(address) => ("Connect again", Does::Password(address.into())),
            None if mailbox.is_none() && wants_key(&about) => ("Give it a key", Does::Key(it.id)),
            None => runs_with(&about).map_or(("Connect again", Does::Look), |(words, page)| (words, Does::Page(page))),
        });
        stands(title, is, about, does.or(local))
    }

    /// Each part for real, all at the same time. `relay`: something comes to this computer from outside.
    pub fn check(&mut self, d: &mut Desk, relay: bool) {
        let on = |row: &Row| match row {
            Row::Server(id) => d.server(*id).is_some_and(|it| it.on),
            _ => true,
        };
        let mut all: Vec<_> = self.there(d).into_iter().filter(on).filter_map(|row| part(d, row)).collect();
        if let Some(here) = here(d) {
            // They have a row only when there is something to say.
            let more = [Some(Part::Github), relay.then_some(Part::Relay)];
            all.extend(more.into_iter().flatten().map(|part| (here, part)));
        }
        // Also what the person has only elsewhere.
        for row in self.rows.iter().filter(|row| matches!(row, Row::Agent(_) | Row::GitHub)) {
            let needs = self.place(d, *row).needs.filter(|at| d.hosts[*at].reach == Reach::Here);
            all.extend(needs.zip(part(d, *row)).map(|(at, (_, part))| (at, part)));
        }
        self.all = Some(d.now());
        all.into_iter().for_each(|(at, part)| d.check(at, part));
    }

    /// For somebody who helps: what was seen, when, and how long it took. No name of a person, a computer or a server, no
    /// address and no place on the disk, so none of the words that came with it.
    pub fn report(&self, d: &Desk, version: &str) -> String {
        let system = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            other => other,
        };
        let at = self.all.map(|at| d.at_the_wall(at)).unwrap_or_default();
        let mut all = vec![format!("Nova {} on {system}, checked at {at}", version)];
        let (mut servers, mut computers, mut phones) = (0, 0, 0);
        let count = |n: &mut u32, what: &str| {
            *n += 1;
            format!("{what} {n}")
        };
        for row in self.there(d) {
            let name = match row {
                Row::Agent(at) => agent(d, at).map(|it| it.label.clone()).unwrap_or_default(),
                Row::Theirs { .. } => format!("{}, on another computer", self.alone(d, row).title),
                Row::This => "This computer".into(),
                Row::Computer(_) => count(&mut computers, "Computer"),
                Row::Way => "The way outside".into(),
                Row::Phone(_) => {
                    let name =
                        if is_phone(d, row) { count(&mut phones, "Phone") } else { count(&mut computers, "Computer") };
                    all.push(format!("{}: {}", name, self.stands(d, row).about));
                    continue;
                }
                Row::Server(_) => count(&mut servers, "Server"),
                Row::GitHub => "GitHub".into(),
                Row::Offer => continue,
            };
            let Some((at, it)) = asked(d, row) else {
                all.push(format!("{name}: not asked"));
                continue;
            };
            let version = if it.version.is_empty() { String::new() } else { format!(", version {}", it.version) };
            let took = it.took_ms as f64 / 1000.0;
            let says = if it.is == Is::Silent { "no answer within 10 s" } else { it.is.words() };
            all.push(format!("{name}: {says}{version}, {}, took {took:.1} s", d.at_the_wall(at)));
        }
        all.extend(d.servers().into_iter().filter(|it| !it.brings.is_empty()).map(brings::report));
        all.join("\n")
    }

    /// A computer is on that nobody asked for GitHub yet.
    pub fn lacks_github(&self, d: &Desk) -> bool {
        on(d).iter().any(|at| !self.hubs.contains(at))
    }

    /// For who counts without the list.
    pub fn asks_github(&mut self, d: &mut Desk) {
        self.hubs = on(d);
        ask(d, Row::GitHub);
    }

    /// Before each view while the list is in front. `open`: the row whose second line shows. `clock`:
    /// the seconds as the pictures of the window count them.
    pub fn turn(&mut self, d: &Desk, open: Option<Row>, clock: f64) -> Turn {
        if !std::mem::replace(&mut self.shows, true) {
            self.rows.clear();
            self.asks = Some(clock + SOON);
        }
        let mut asks: Vec<_> = self.asks.take_if(|at| clock >= *at).map(|_| Row::GitHub).into_iter().collect();
        // Also one that comes while the list is open.
        if !asks.is_empty() || self.asks.is_none() && self.lacks_github(d) {
            self.hubs = on(d);
            asks = vec![Row::GitHub];
        }
        // Each comes to its place among those that are there already, and those stay.
        self.same = works::Same::new(d);
        let ups = std::mem::take(&mut self.ups);
        let has = |row: Row| self.still && self.rows.contains(&row) && !ups.contains(&row);
        // Who is at the list keeps the row that they are at, until they leave. Then the one of this computer has its place.
        let kept = |row: Row| self.same.like(row).any(|it| has(it) && self.same.folds(it));
        let shows = |row: &Row| if self.same.folds(*row) { has(*row) } else { !kept(*row) };
        let all: Vec<_> = self.there(d).into_iter().filter(shows).collect();
        let place = |row: &Row| works::place(d, &self.same, self.same.head(*row), self.places.get(row).copied());
        self.now = all.iter().map(|row| (*row, place(row))).collect();
        let mut rows = std::mem::take(&mut self.rows);
        rows.retain(|row| self.now.contains_key(row));
        let place = |(at, row): (usize, &Row)| {
            let s = self.stands(d, *row);
            // Group first, then needs-you, then connected, then not-on-this-computer or off.
            (
                row.group(),
                if s.bad {
                    0u8
                } else if !s.idle {
                    1
                } else {
                    2
                },
                at,
            )
        };
        // Only when one comes in, and then once for each.
        let come = all.iter().any(|row| !rows.contains(row));
        let at: std::collections::HashMap<_, _> =
            all.iter().enumerate().filter(|_| come).map(|(at, row)| (*row, place((at, row)))).collect();
        let shown = !rows.is_empty();
        for row in &all {
            if !rows.contains(row) {
                // What one just connected stands where one looks, and below those that are there while somebody is at them. The
                // next time it has its place among the others.
                let to = match row {
                    Row::Server(_) if shown && self.still => rows.iter().position(|it| it.group() > row.group()),
                    Row::Server(_) if shown => Some(0),
                    _ => rows.iter().position(|it| at[it] > at[row]),
                };
                rows.insert(to.unwrap_or(rows.len()), *row);
            }
        }
        self.rows = rows;
        let mut places = std::mem::take(&mut self.places);
        places.retain(|row, _| self.still && self.rows.contains(row) && !ups.contains(row));
        for row in &self.rows {
            places.entry(*row).or_insert(self.now[row]);
        }
        self.places = places;
        // Who opens a row wants to know more about it than its two grey words. A server has said what it can do already.
        let open = open.filter(|row| !matches!(row, Row::Server(_)));
        // Whether one is not on this computer or only taken out of Nova it says when it is asked.
        let away = |row: &Row| matches!(row, Row::Agent(at) if agent(d, *at).is_some_and(|it| it.version.is_none()));
        let wants = self.rows.iter().copied().filter(away).chain(open.filter(|row| !away(row)));
        asks.extend(wants.filter(|row| asked(d, *row).is_none() && !asking(d, *row)));
        let now = d.now();
        let trying = d
            .servers()
            .into_iter()
            .filter(|it| it.on && it.works == Works::Trying && it.login != Some(Login::Waiting))
            .filter_map(|it| it.trying)
            .filter_map(|(began, until)| {
                if now < began + LONG_TRY {
                    Some(clock + (began + LONG_TRY - now) as f64 / 1000.0)
                } else if now < until {
                    Some(clock + 1.0)
                } else {
                    None
                }
            });
        let ends = d.check_ends().map(|end| clock + (end - now).max(0) as f64 / 1000.0);
        Turn { asks, next: self.asks.into_iter().chain(ends).chain(trying).min_by(f64::total_cmp) }
    }

    /// Another list or view is in front.
    pub fn leave(&mut self) {
        self.shows = false;
        self.now.clear();
    }

    /// A sign-in or an install that was begun here may be on its way in its terminal.
    pub fn waiting(&self, d: &Desk) -> impl Iterator<Item = Row> {
        // Its row comes only when the list shows, and the list has gone for its terminal.
        let github = self.github || self.gets == Gets::Runs;
        let github = (github && !self.rows.contains(&Row::GitHub)).then_some(Row::GitHub);
        self.rows.iter().copied().chain(github).filter(move |row| {
            let it = self.alone(d, *row);
            let gets = matches!(it.does, Some((_, Does::Page(_))));
            *row == Row::GitHub && self.gets == Gets::Runs
                || (gets || matches!(row, Row::Agent(_) | Row::GitHub)) && (it.bad || !it.idle && it.does.is_some())
        })
    }
}

/// What a sign-in waits for.
pub fn allows(d: &Desk, it: &Server) -> &'static str {
    if it.loading {
        "Looking for its sign-in"
    } else if d.has_tab(View::Allow(it.id)) {
        "Press Allow in its tab"
    } else {
        "Press Allow in your browser"
    }
}

/// To try once more with the same key gives the same answer.
fn wants_key(why: &str) -> bool {
    [WANTS_KEY, NO_SIGN_IN, NO_REGISTER].contains(&why) || why.ends_with(NO_KEY)
}

/// The program that a server is started with is not here: what brings it, and where one gets that.
fn runs_with(why: &str) -> Option<(&'static str, &'static str)> {
    let program = why.strip_prefix(NO_PROGRAM[0])?.strip_suffix(NO_PROGRAM[1])?;
    Some(match program {
        "npx" | "node" | "npm" => ("Get Node", "https://nodejs.org/en/download"),
        "uvx" | "uv" => ("Get uv", "https://docs.astral.sh/uv/getting-started/installation/"),
        "docker" => ("Get Docker", "https://docs.docker.com/get-started/get-docker/"),
        _ => return None,
    })
}

const LOOK: (&str, Does) = ("Look again", Does::Look);
const AGAIN: Pill = Some(("Try again", Does::Look));

pub const STARTS: &str = if cfg!(windows) { "starts with Windows" } else { "starts with your Mac" };

/// What this computer knows of a device that uses it.
fn phone(d: &Desk, id: Phone) -> Option<&nova_model::health::Device> {
    let id: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    d.devices_at(here(d)?).iter().find(|it| it.id == id)
}

/// Whether this is a phone, and no window of Nova on another computer.
pub fn is_phone(d: &Desk, row: Row) -> bool {
    matches!(row, Row::Phone(id) if phone(d, id).is_none_or(|it| it.name != "window"))
}

/// What a device that uses this computer is called. Nothing before the engine said more of it than its key.
pub fn called(d: &Desk, id: Phone) -> Option<&str> {
    phone(d, id).map(|it| device(&it.name))
}

/// What a device calls itself.
fn device(name: &str) -> &str {
    match name {
        "" => "A device",
        nova_model::TAB => "A phone",
        "window" => "Another computer",
        name => name,
    }
}

/// What the last look found, and when it was. An agent says its version here too.
pub fn looked(d: &Desk, row: Row) -> Option<(String, String)> {
    let mut all = vec![];
    if let Row::Agent(at) = row
        && let Some(version) = version(d, at, row)
    {
        let today = agent(d, at).and_then(|it| it.renewed).is_some_and(|since| since >= d.today());
        all.push(format!("Version {version}.{}", if today { " Updated today." } else { "" }));
        if let Some(it) = agent(d, at).filter(|it| !it.others.is_empty()) {
            let more = if it.others.len() == 1 { "another one".into() } else { format!("{} others", it.others.len()) };
            all.push(format!("Nova uses {}. There is {more} on this computer.", it.program));
        }
    }
    let came = asked(d, row);
    if let Some((at, came)) = &came {
        let took = came.took_ms as f64 / 1000.0;
        let took = if took < 0.1 { String::new() } else { format!(", it took {took:.1} s") };
        all.push(format!("Looked at {}{took}.", d.at_the_wall(*at)));
    }
    (!all.is_empty()).then(|| (came.map_or(String::new(), |it| it.1.words), all.join(" ")))
}

fn version(d: &Desk, at: usize, row: Row) -> Option<String> {
    let came = asked(d, row).map(|(_, came)| came.version).filter(|it| !it.is_empty());
    came.or_else(|| agent(d, at)?.version.clone()).filter(|it| !it.is_empty())
}

/// Whether the person is signed in to this agent, by its check or its list entry.
pub fn signed_in(d: &Desk, at: usize) -> bool {
    let Some(it) = agent(d, at) else { return false };
    match asked(d, Row::Agent(at)).map_or(it.is(), |(_, came)| came.is) {
        Is::Good => it.signed_in == Some(true) || it.says_who,
        _ => false,
    }
}

pub(crate) fn of_agent(d: &Desk, at: usize, row: Row) -> Stands {
    let Some(it) = agent(d, at) else { return Stands::default() };
    let is = asked(d, row).map_or(it.is(), |(_, came)| came.is);
    let signs_in = || match known::takes_others(&it.name) {
        true => Some(("Choose", Does::Uses(at))),
        false => Some(("Sign in", Does::Run(known::signs_in(it)))),
    };
    let lacks = is == Is::Wrong && it.lacks_model();
    let (is, about, does) = match is {
        Is::Unused => {
            let own = known::first_seven().any(|one| one.agent == it.name);
            let about = if own { "taken out of Nova" } else { "on this computer, not added to Nova" };
            (IDLE, about.into(), Some(("Add", Does::Back(at))))
        }
        Is::Good | Is::Old if it.renewing => (IDLE, format!("updating to {}", it.newer), None),
        // It works, and only stays older than it could be.
        Is::Good if !it.stuck.is_empty() => (
            GOOD,
            it.stuck.clone(),
            Some(if it.renew.is_empty() { LOOK } else { ("Update", Does::Run(it.renew.clone())) }),
        ),
        Is::Good if !it.newer.is_empty() => {
            let about = format!("{}, {} is there", version(d, at, row).unwrap_or_default(), it.newer);
            (GOOD, about, Some(("Update", Does::Renew(at))))
        }
        Is::Good if let Some(all) = here(d).and_then(|h| d.accounts_in_short(h, &it.name)) => {
            (GOOD, format!("signed in, {all}"), None)
        }
        // Its free models need nobody. A sign-in brings those of the person's plans.
        Is::Good if it.works_without_sign_in => (GOOD, "works without a sign-in".into(), signs_in()),
        // Only a talk says it, and nobody asked for one yet. The first message does as well.
        Is::Good if it.signed_in.is_none() && !it.says_who && asked(d, row).is_none() => {
            (IDLE, "not checked yet".into(), Some(("Check", Does::Look)))
        }
        Is::Good | Is::Old if let Some(uses) = uses(it) => (GOOD, uses, None),
        Is::Good | Is::Old => (GOOD, if signed_in(d, at) { "signed in" } else { "on this computer" }.into(), None),
        Is::SignedOut if known::takes_others(&it.name) => (BAD, "has nothing to use yet".into(), signs_in()),
        Is::SignedOut => (BAD, "not signed in".into(), signs_in()),
        Is::Wrong if asked(d, row).is_none() && it.version.as_deref() == Some("") => (IDLE, "asking it".into(), None),
        Is::Wrong if it.catalog_failed => {
            (BAD, crate::words::without_models(it).into(), if lacks { signs_in() } else { AGAIN })
        }
        Is::Wrong => (BAD, "does not say if you are signed in".into(), signs_in()),
        Is::Missing => {
            let known = known::known(&it.name);
            let does = match known {
                Some(it) => ("Install", Does::Run(it.installs())),
                None => ("Choose the program", Does::Program(at)),
            };
            let with = match known {
                Some(it) if known::has_free(it.agent) => ", with free models".into(),
                Some(it) if it.plan.is_empty() => ", takes all your plans".into(),
                Some(it) => format!(", goes with a {} plan", it.plan),
                None => String::new(),
            };
            // Nobody misses it as long as no session wants it.
            (if wanted(d, &it.name) { BAD } else { IDLE }, format!("not on this computer{with}"), Some(does))
        }
        Is::Silent => (BAD, "did not answer".into(), Some(LOOK)),
    };
    Stands { also: AGAIN.filter(|_| lacks), ..stands(&*it.label, is, about, does) }
}

/// "uses ChatGPT and Claude".
fn uses(it: &AgentInfo) -> Option<String> {
    let mut all: Vec<_> = known::used(it).into_iter().map(|it| it.1).collect();
    if all.len() > 3 {
        let more = all.split_off(2).len();
        all.push(format!("{more} more"));
    }
    (!all.is_empty()).then(|| format!("uses {}", words::and(all)))
}

/// What Nova does by itself on this computer and what stops again and again.
fn breaks(d: &Desk, row: Row) -> Option<String> {
    let all = asked(d, row)?.1.breaks;
    (!all.is_empty()).then(|| format!("keeps stopping: {}", words::and(all)))
}

/// What is to be told of the Nova that runs there. One that is as new as here is nothing to tell.
fn beside(d: &Desk, theirs: Option<&str>) -> String {
    let here = d.own_computers().into_iter().find(|it| it.1.road == Some(HERE)).and_then(|it| it.1.version);
    let Some((theirs, here)) = theirs.zip(here).filter(|(theirs, here)| theirs != here) else { return String::new() };
    match nova_model::beside(theirs, here) {
        Beside::Same => String::new(),
        Beside::Newer => format!(", Nova {theirs} is newer than here"),
        Beside::Older => format!(", Nova {theirs} is older than here"),
    }
}

fn of_computer(d: &Desk, at: usize, row: Row) -> Stands {
    let all = d.own_computers();
    let Some((_, it)) = all.into_iter().find(|(h, _)| *h == at) else { return Stands::default() };
    let wrong = asked(d, row).is_some_and(|(_, it)| it.is == Is::Wrong);
    match it.reach {
        Reach::Here if wrong => stands(it.name, BAD, "Nova cannot keep its work there", Some(LOOK)),
        Reach::Here if let Some(breaks) = breaks(d, row) => stands(it.name, BAD, breaks, Some(LOOK)),
        Reach::Here => stands(it.name, GOOD, format!("awake{}", beside(d, it.version)), None),
        Reach::Coming => stands(it.name, IDLE, "connecting", None),
        Reach::Away if it.strange => {
            stands(it.name, BAD, "its Nova and this one do not understand each other. Update both", Some(LOOK))
        }
        Reach::Away => {
            let says = &d.hosts[at].trouble;
            // One that answers and lets nobody in says why, and of one to which no line came about that is all there is to say. One
            // that is away is mostly asleep.
            let why = !says.is_empty() && **says != *nova_model::AWAY;
            let silent = Some(it.seen).filter(|seen| !why && *seen > 0);
            let about = match (why, silent) {
                (true, _) => says.as_str(),
                (_, None) => "has not answered yet",
                _ => "",
            };
            Stands { silent, ..stands(it.name, BAD, about, Some(LOOK)) }
        }
    }
}
