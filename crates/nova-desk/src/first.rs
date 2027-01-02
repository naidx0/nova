//! What stands in the way of the first answer: no agent on this computer, or one that nobody signed in to. The vendor's own
//! command takes it out of the way.

use nova_model::health::{Is, Span};
use nova_model::{AgentInfo, DEFAULT, Kind, Listed, Ms, Pick, ThingId, model_name, of_account};

use crate::known::{KNOWN, Known, Use, first_seven, known, signs_in, signs_in_itself, takes_others, under};
use crate::sorts::Named;
use crate::{Desk, Reach, command_name, models, words};

/// Why the agent that would answer here cannot, and what the one button does.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub says: String,
    pub press: &'static str,
    /// Its next step. None: the person chooses another model.
    pub next: Option<Could>,
}

/// One that could answer here, and the vendor's own command for the next step to that.
#[derive(Clone, Debug, PartialEq)]
pub struct Could {
    pub agent: String,
    pub name: String,
    /// The plan that it needs, where its name does not say it.
    pub plan: &'static str,
    /// It is on this computer, and nobody is signed in, or its models did not load.
    pub here: bool,
    /// It named no models, so it can be asked for them once more. Without a `command` that is its next step.
    pub retry: bool,
    /// What it says of that behind its name, else nothing.
    pub lacks: &'static str,
    /// Its next step asks something in the terminal.
    pub talks: bool,
    /// What it is to use, once the person has said it (`takes_others`).
    pub uses: Option<&'static Use>,
    pub command: String,
}

impl Could {
    /// A sign-in brings models, or it is asked once more.
    pub fn both(&self) -> bool {
        self.retry && !self.command.is_empty()
    }

    /// A sign-in is not what it lacks.
    pub fn only_retry(&self) -> bool {
        self.retry && self.command.is_empty()
    }

    /// One says first what it is to use.
    pub fn asks_what(&self) -> bool {
        takes_others(&self.agent) && self.uses.is_none()
    }

    /// The person has said it. While it comes, its next step is its installer.
    #[must_use]
    pub fn with(mut self, it: &'static Use) -> Self {
        self.uses = Some(it);
        if self.here {
            (self.talks, self.command) = (it.asks(), it.signs_in(&self.command));
        }
        self
    }

    /// Where one signs in.
    pub fn to(&self) -> String {
        self.uses.map_or_else(|| self.name.clone(), Use::name)
    }
}

pub(crate) fn answers(agent: &AgentInfo) -> bool {
    !agent.catalog_failed && !matches!(agent.is(), Is::Missing | Is::SignedOut)
}

/// It is here, and cannot answer yet.
fn lacks(agent: &AgentInfo) -> bool {
    agent.is() != Is::Missing && !answers(agent)
}

/// The seven, each with its next step.
fn ours(all: &[AgentInfo]) -> impl Iterator<Item = Could> {
    let out = |name: &str| all.iter().find(|it| it.name == name && lacks(it));
    // An older engine without a driver for it could bring it and never start it.
    let ours = first_seven().filter(|it| !it.is_new() || all.iter().any(|one| one.name == it.agent));
    ours.map(move |it| out(it.agent).and_then(could).unwrap_or_else(|| comes(it)))
}

fn comes(it: &Known) -> Could {
    Could {
        agent: it.agent.into(),
        name: it.label.into(),
        plan: under(it.agent),
        here: false,
        retry: false,
        lacks: "",
        talks: signs_in_itself(it.agent),
        uses: None,
        command: it.installs(),
    }
}

/// The next step of one that cannot answer. None: Nova does not know how it comes to a computer.
fn could(it: &AgentInfo) -> Option<Could> {
    let own = known(&it.name);
    if it.is() == Is::SignedOut {
        return Some(Could {
            agent: it.name.clone(),
            name: it.label.clone(),
            plan: under(&it.name),
            here: true,
            retry: false,
            lacks: "",
            talks: signs_in_itself(&it.name),
            uses: None,
            command: signs_in(it),
        });
    }
    if it.catalog_failed {
        return Some(Could {
            agent: it.name.clone(),
            name: it.label.clone(),
            plan: crate::words::without_models_under(it),
            here: true,
            retry: true,
            lacks: crate::words::without_models(it),
            talks: signs_in_itself(&it.name),
            uses: None,
            command: if it.lacks_model() { signs_in(it) } else { String::new() },
        });
    }
    own.map(comes)
}

/// Why an installer or a sign-in came to nothing, as far as one can tell it from what the program said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fails {
    Offline,
    /// The server of the maker has a fault of its own, or says nothing.
    Down,
    Refused,
    Full,
    /// This account may not write there.
    Locked,
    /// The program came and this computer cannot run it.
    Dead,
    /// It is made of Git, which is not on this computer. A Mac without the tools of Apple says it in its own way.
    NoGit,
    /// Who signed in pays for nothing that it goes with.
    NoPlan,
    Cancelled,
}

/// What curl, tar, npm, a shell and PowerShell say then, in small letters.
const SAID: [(Fails, &[&str]); 7] = [
    (
        Fails::Offline,
        &[
            "could not resolve",
            "couldn't resolve",
            "could not be resolved",
            "failed to connect",
            "couldn't connect",
            "unable to connect",
            "network is unreachable",
            "network is down",
            "no such host",
            "enotfound",
            "error sending request",
            "nodename nor servname",
            "internetopenurl() failed",
        ],
    ),
    (Fails::Down, &["timed out", "empty reply from server", "service unavailable", "bad gateway"]),
    (
        Fails::Full,
        &["no space left", "enospc", "not enough space on the disk", "disk is full", "disk full", "quota exceeded"],
    ),
    (
        Fails::Locked,
        &[
            "permission denied",
            "eacces",
            "eperm",
            "operation not permitted",
            "access is denied",
            "access denied",
            "is denied.",
            "unauthorizedaccess",
            "read-only file system",
        ],
    ),
    (
        Fails::Dead,
        &[
            "cannot execute",
            "bad cpu type",
            "exec format error",
            "not a valid win32",
            "not a valid application for this os",
            "not compatible with the version of windows",
            "library not loaded",
            "illegal instruction",
            "killed: 9",
        ],
    ),
    (
        Fails::NoGit,
        &[
            "git is required",
            "requires git",
            "git: command not found",
            "git: not found",
            "no developer tools were found",
        ],
    ),
    (Fails::Cancelled, &["^c", "cancelled", "canceled", "interrupted", "aborted"]),
];

impl Fails {
    /// The last line that tells decides: what went wrong before it was tried again.
    pub fn of(said: &[String]) -> Option<Self> {
        said.iter().rev().find_map(|line| {
            let line = line.to_lowercase();
            let is = |words: &&str| line.contains(*words);
            // A server that answers says it with a number, and some with words of ours beside it.
            let no_plan = || nova_model::no_plan(&line).then_some(Self::NoPlan);
            answered(&line)
                .or_else(no_plan)
                .or_else(|| SAID.iter().find(|(_, all)| all.iter().any(|it| is(it))).map(|it| it.0))
        })
    }

    /// One sentence: what is so, and what one does about it. The button beside it does it again.
    pub fn says(self) -> &'static str {
        match self {
            Self::Offline => "You're offline",
            Self::Down => "The server isn't responding. Try again soon",
            Self::Refused => "The server refused the connection. Try another network",
            Self::Full => "The disk is full. Free up space",
            Self::Locked => "Your account isn't allowed to install it",
            Self::Dead => "It won't start. Try again",
            Self::NoGit => "Install Git first",
            Self::NoPlan => "This account has no plan that includes it",
            Self::Cancelled => "It was canceled",
        }
    }
}

/// "The requested URL returned error: 503", "Response status code does not indicate success: 403 (Forbidden)".
fn answered(line: &str) -> Option<Fails> {
    let tells = ["returned error", "returned an error", "status", "http/", "http error"];
    let after = tells.iter().find_map(|it| line.split_once(it))?.1;
    let all = after.split(|it: char| !it.is_ascii_alphanumeric()).filter(|it| it.len() == 3);
    all.filter_map(|it| it.parse::<u16>().ok()).find_map(|it| match it {
        500..=599 => Some(Fails::Down),
        401 | 403 | 429 | 451 => Some(Fails::Refused),
        _ => None,
    })
}

/// What a person reads when an installer ended and its agent is not here. What it said itself is one press away.
pub fn did_not_install(name: &str, said: &[String]) -> String {
    Fails::of(said).map_or_else(|| format!("The {name} installer stopped"), |it| it.says().into())
}

pub fn did_not_sign_in(said: &[String]) -> String {
    Fails::of(said).map_or("The sign-in wasn't completed", of_an_account).into()
}

/// The same, where nothing is installed.
fn of_an_account(it: Fails) -> &'static str {
    if it == Fails::Locked { "It can't write its files" } else { it.says() }
}

/// Its own words say that something went wrong. Nobody hears with which number a command in a terminal ended.
pub fn went_wrong(said: &[String]) -> bool {
    let fails = ["error", "failed", "failure", "could not", "couldn't", "unable to", "not found", "not recognized"];
    let is = |line: &String| fails.iter().any(|it| line.to_lowercase().contains(it));
    Fails::of(said).is_some() || said.iter().any(is)
}

/// The engine did not type the command that signs out: somebody began to work with the account.
pub fn is_kept(said: &[String]) -> bool {
    said.iter().any(|it| it == nova_model::KEEPS_ACCOUNT)
}

pub fn did_not_sign_out(name: &str, said: &[String]) -> String {
    if is_kept(said) {
        return format!("Couldn't sign out of {name}. {}", nova_model::KEPT_ACCOUNT.trim_end_matches('.'));
    }
    let why = Fails::of(said).map_or(String::new(), |it| format!(". {}", of_an_account(it)));
    format!("Couldn't sign out of {name}{why}")
}

pub fn is_offline(said: &[String]) -> bool {
    Fails::of(said) == Some(Fails::Offline)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Antigravity did not sign out. Your account may not install it."
    #[test]
    fn what_a_sign_in_or_a_sign_out_may_not_write_is_not_said_of_an_installer() {
        let said = ["Error: open token: permission denied".to_owned()];
        assert_eq!(did_not_sign_in(&said), "It can't write its files");
        assert_eq!(did_not_sign_out("Devin", &said), "Couldn't sign out of Devin. It can't write its files");
        assert_eq!(did_not_install("Devin", &said), "Your account isn't allowed to install it");
    }

    /// How each of the seven comes here on both systems, with what the programs in its command say when it goes wrong. curl has
    /// the first word on a Mac and on Linux, PowerShell or WinGet on Windows, and what they fetched the last.
    #[test]
    fn each_known_failure_has_one_sentence_for_all_seven_on_both_systems() {
        let unix = [
            ("curl: (6) Could not resolve host: maker.example", Some(Fails::Offline)),
            (
                "curl: (7) Failed to connect to maker.example port 443 after 21 ms: Couldn't connect to server",
                Some(Fails::Offline),
            ),
            ("curl: (28) Operation timed out after 300001 milliseconds with 0 bytes received", Some(Fails::Down)),
            ("curl: (22) The requested URL returned error: 500", Some(Fails::Down)),
            ("curl: (22) The requested URL returned error: 503", Some(Fails::Down)),
            ("curl: (22) The requested URL returned error: 403", Some(Fails::Refused)),
            ("curl: (22) The requested URL returned error: 429", Some(Fails::Refused)),
            ("tar: write error: No space left on device", Some(Fails::Full)),
            ("mkdir: /usr/local/bin: Permission denied", Some(Fails::Locked)),
            ("npm error code EACCES", Some(Fails::Locked)),
            ("install: /opt/agent: Read-only file system", Some(Fails::Locked)),
            ("bash: line 12: /opt/agent/bin/agent: Bad CPU type in executable", Some(Fails::Dead)),
            ("bash: ./agent: cannot execute binary file: Exec format error", Some(Fails::Dead)),
            ("Error: git is required but was not found.", Some(Fails::NoGit)),
            ("xcode-select: note: No developer tools were found, requesting install.", Some(Fails::NoGit)),
            ("^C", Some(Fails::Cancelled)),
            ("curl: (22) The requested URL returned error: 404", None),
            ("Checksum verification failed", None),
            ("Unsupported architecture: riscv64", None),
        ];
        let windows = [
            ("irm : The remote name could not be resolved: 'maker.example'", Some(Fails::Offline)),
            ("irm : Unable to connect to the remote server", Some(Fails::Offline)),
            ("irm : No such host is known. (maker.example:443)", Some(Fails::Offline)),
            ("InternetOpenUrl() failed.", Some(Fails::Offline)),
            ("irm : The operation has timed out.", Some(Fails::Down)),
            ("irm : The remote server returned an error: (503) Server Unavailable.", Some(Fails::Down)),
            ("irm : Response status code does not indicate success: 502 (Bad Gateway).", Some(Fails::Down)),
            ("irm : The remote server returned an error: (403) Forbidden.", Some(Fails::Refused)),
            ("irm : Response status code does not indicate success: 429 (Too Many Requests).", Some(Fails::Refused)),
            ("Expand-Archive : There is not enough space on the disk.", Some(Fails::Full)),
            ("New-Item : Access to the path 'C:\\Program Files\\agent' is denied.", Some(Fails::Locked)),
            (
                "Program 'agent.exe' failed to run: The specified executable is not a valid application for this OS platform.",
                Some(Fails::Dead),
            ),
            (
                "This version of agent.exe is not compatible with the version of Windows you're running.",
                Some(Fails::Dead),
            ),
            ("The operation was canceled by the user.", Some(Fails::Cancelled)),
            ("^C", Some(Fails::Cancelled)),
            ("irm : The remote server returned an error: (404) Not Found.", None),
            ("Get-FileHash : the sums differ", None),
        ];
        for known in first_seven() {
            for (line, is) in unix.iter().chain(&windows) {
                // What comes before and after it says nothing.
                let said = ["Downloading 120 MB", line, "At line:1 char:1", "Cleaning up", "$"].map(str::to_owned);
                assert_eq!(Fails::of(&said), *is, "{}: {line}", known.label);
                let says = did_not_install(known.label, &said);
                let own = format!("The {} installer stopped", known.label);
                assert_eq!(says, is.map_or(own, |it| it.says().to_owned()), "{line}");
                // A few words that one reads at a glance, and never those of the program.
                assert!(says.split(' ').count() <= 8, "{says}");
                assert!(!says.contains(line), "{says}");
            }
        }
    }

    #[test]
    fn what_was_said_last_decides_and_nothing_is_made_up() {
        let of = |said: &[&str]| Fails::of(&said.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>());
        let tried = ["Failed to connect, trying again", "Unpacking", "tar: No space left on device"];
        assert_eq!(of(&tried), Some(Fails::Full));
        assert_eq!(of(&[]), None);
        assert_eq!(of(&["Opening your browser", "Bye"]), None);
        assert_eq!(of(&["Fetched 503 files, status good"]), None, "a number of files is no answer of a server");
        assert_eq!(did_not_sign_in(&["Bye".into()]), "The sign-in wasn't completed");
        let none = "This account has no plan that includes it";
        assert_eq!(did_not_sign_in(&["Error: This account has no plan that includes it.".into()]), none);
        assert_eq!(did_not_sign_in(&["Login canceled".into()]), "It was canceled");
    }
}

impl Desk {
    /// Nobody can answer here yet, and that is known.
    pub fn nobody(&self, thing: ThingId) -> bool {
        self.agents(thing).is_some_and(|all| !all.iter().any(answers))
    }

    /// Its computer is still finding out who can answer there.
    pub fn looks_for_agents(&self, thing: ThingId) -> bool {
        let h = self.host_for(thing);
        let looks = self.hosts.get(h).is_some_and(|it| it.reach != Reach::Away) && self.waits_for_agents(h);
        looks && self.pick_of(thing).is_none() && self.who_should(thing).is_none()
    }

    /// A command runs on this computer only, and helps nobody who answers on another one.
    fn at_hand(&self, thing: ThingId) -> bool {
        let on = self.models_on(thing).and_then(|h| self.hosts.get(h));
        on.is_some_and(|h| h.reach == Reach::Here && h.road.as_deref() == Some(crate::HERE))
    }

    /// What is wrong with the agent that would answer here.
    pub fn wrong(&self, thing: ThingId) -> Option<Wrong> {
        let pick = self.pick_of(thing)?;
        let agent = self.agents(thing)?.iter().find(|it| it.name == pick.agent);
        let here = self.at_hand(thing);
        let place =
            if here { "this computer" } else { self.computer_of(self.models_on(thing)?).unwrap_or("that computer") };
        let Some(agent) = agent.filter(|it| !answers(it)) else {
            // A session that is there says these itself.
            if self.thing(thing).is_some() {
                return None;
            }
            let name = agent.map_or_else(|| self.maker(of_account(&pick.agent).0), |it| it.label.clone());
            let says = match agent {
                Some(it) => match self.no_more(thing, it, &pick) {
                    Some(says) => says,
                    None => format!("limit reached until {}", self.used_up(self.models_on(thing)?, &pick)?),
                },
                None => format!("isn't installed on {place}"),
            };
            return Some(Wrong { says: format!("{name} {says}"), press: "Choose another", next: None });
        };
        let out = agent.is() == Is::SignedOut;
        let next = could(agent).filter(|_| here);
        let says = match (out, here) {
            (true, true) if takes_others(&agent.name) => "needs an account or model".into(),
            (true, true) => "isn't signed in".into(),
            (true, false) => format!("isn't signed in on {place}"),
            (false, _) if agent.catalog_failed => crate::words::without_models(agent).into(),
            (false, _) => format!("isn't installed on {place}"),
        };
        let press = next.as_ref().map_or("Choose another", |it| match it.here {
            true if it.asks_what() => "Choose",
            true if it.only_retry() => "Try again",
            true => "Sign in",
            false => "Install",
        });
        Some(Wrong { says: format!("{} {says}", agent.label), press, next })
    }

    /// The model is not among those of its program. That it is gone only its maker can say, and with one that comes after it
    /// `retired` does. Else it is only not in the list, and a list of another project or sign-in says nothing here.
    pub(crate) fn no_more(&self, thing: ThingId, agent: &AgentInfo, pick: &Pick) -> Option<String> {
        let model = pick.model.as_ref().filter(|it| !agent.models.is_empty() && *it != DEFAULT)?;
        // The same one can have another id in the list than when it was chosen.
        let all = models::models(std::slice::from_ref(agent));
        let there = Named::find(&all, &agent.name, model).is_some();
        let kin = || all.iter().any(|it| Named::of_model(it).family == Named::of(model).family);
        if there || self.retired(thing).is_some() {
            return None;
        }
        let ours = match agent.listed {
            Listed::Unknown => false,
            Listed::Program => true,
            Listed::In(project) => self.project_of(thing) == Some(project),
        };
        match agent.retires.iter().find(|it| it.model == *model) {
            Some(it) if it.at <= self.now => Some(format!("no longer offers {}", model_name(model))),
            // It says its day in the list.
            Some(_) => None,
            // "opus[1m]" says no number, so an "Opus 5.6" in the list can be that one.
            None if Named::of(model).version.is_empty() && kin() => None,
            None => ours.then(|| format!("doesn't offer {} right now", model_name(model))),
        }
    }

    /// Nothing is left of the plan that this one would use: when there is again.
    pub(crate) fn used_up(&self, h: usize, pick: &Pick) -> Option<String> {
        let (key, pick) = (self.in_use(h, &pick.agent), self.as_listed(h, pick));
        let id = pick.model.as_deref().unwrap_or_default();
        let agent = self.hosts.get(h)?.agents.iter().find(|it| it.name == pick.agent);
        // Its short name can be one that says nothing.
        let is = agent.and_then(|it| it.models.iter().find(|it| it.id == id)?.is.as_deref()).unwrap_or(id);
        let counts = |it: &Span| it.counts(id) || it.counts(is);
        let plan = self.plans_at(h).into_iter().find(|it| it.agent == key)?;
        let full = plan.spans.iter().filter(|it| it.percent >= 100 && counts(it));
        let (until, minutes) = full.filter_map(|it| Some((it.until?, it.minutes.unwrap_or(0)))).max()?;
        Some(self.about(until, Ms::from(minutes) * 60_000))
    }

    /// The same for one that somebody is bringing here, until it can answer.
    pub fn brings(&self, thing: ThingId, agent: &str) -> Option<Could> {
        match self.agents(thing)?.iter().find(|it| it.name == agent) {
            Some(it) if answers(it) => None,
            Some(it) => could(it),
            None => known(agent).map(comes),
        }
    }

    /// Who could answer here, while nobody can. None: they are on another computer, and have to be brought to it there.
    pub fn could(&self, thing: ThingId) -> Option<Vec<Could>> {
        let all = self.agents(thing).filter(|_| self.nobody(thing) && self.at_hand(thing))?;
        // The question does not name them, but they are here.
        let others =
            all.iter().filter(|it| first_seven().all(|one| one.agent != it.name) && lacks(it)).filter_map(could);
        Some(ours(all).chain(others).collect())
    }

    /// One for each plan that people have, for the computer they sit at. Nothing before it said who is there.
    pub fn plans_for_here(&self) -> Vec<Could> {
        self.agents_here().map(|all| ours(all).collect()).unwrap_or_default()
    }

    /// The next step of this one there.
    pub fn plan_of(&self, agent: &str) -> Option<Could> {
        let it = self.agents_here()?.iter().find(|it| it.name == agent)?;
        // Of some nobody knows it before a talk. Whoever wants to sign in to one of them can.
        could(&AgentInfo { signed_in: Some(false), ..it.clone() }).filter(|_| it.version.is_some())
    }

    fn agents_here(&self) -> Option<&[AgentInfo]> {
        self.agents_at(crate::connected::here(self)?)
    }

    /// Nobody has worked here yet: no session, no page and no terminal but those in which Nova brought an agent or signed in.
    pub fn is_new(&self) -> bool {
        !self.things().any(|it| match &it.kind {
            Kind::Thread { .. } => self.nova() != Some(it.id),
            Kind::Page { .. } => true,
            Kind::Terminal { .. } => !self.is_for_an_agent(&it.name),
            _ => false,
        })
    }

    /// So Nova calls the terminal of an installer or of a sign-in: as its agent, or as its command.
    fn is_for_an_agent(&self, name: &str) -> bool {
        let is = |command: &str| !command.is_empty() && command_name(command) == name;
        let agents = self.hosts.iter().flat_map(|it| &it.agents);
        let ours = |it: &AgentInfo| {
            it.label == name
                || is(&it.renew)
                || is(&signs_in(it))
                || it.accounts.iter().flat_map(|it| &it.all).any(|it| is(&it.sign_in) || is(&it.sign_out))
        };
        KNOWN.iter().any(|it| it.label == name || is(&it.installs()))
            || agents.into_iter().any(ours)
            || name == "GitHub"
    }

    /// Before the first thread: a newer program of the agent that would answer is there. What it says, as in Connections, and
    /// whose it is as long as one can press for it.
    pub fn newer(&self, thing: ThingId) -> Option<(String, Option<String>)> {
        let pick = self.pick_of(thing).filter(|_| self.is_new() && self.at_hand(thing))?;
        let it = self.agents(thing)?.iter().find(|it| it.name == pick.agent && it.is() == Is::Good)?;
        if it.renewing {
            return Some((format!("{}, updating to {}", it.label, it.newer), None));
        }
        let has = it.version.as_deref().filter(|_| !it.newer.is_empty() && it.stuck.is_empty())?;
        Some((format!("{} {has}, {} is available", it.label, it.newer), Some(it.name.clone())))
    }

    /// Before the first thread: who will answer, beside which one can have another plan, in OMP or in its maker's program.
    pub fn takes_more(&self, thing: ThingId) -> Option<String> {
        let agent = self.pick_of(thing).filter(|_| self.is_new() && self.at_hand(thing))?.agent;
        let can = self.agents(thing)?.iter().any(|it| it.name == agent && answers(it));
        (can && known(&agent).is_some()).then_some(agent)
    }

    /// Before the first thread: who can answer, as the person lets agents work. Once one has worked here, one knows.
    pub fn ready(&self, thing: ThingId) -> Option<String> {
        if !self.is_new() {
            return None;
        }
        // The one that would answer comes first, and the others in their order.
        let (own, h) = (self.pick_of(thing).map(|it| it.agent), self.host_for(thing));
        let mut all: Vec<_> =
            self.agents(thing)?.iter().filter(|it| answers(it) && self.unheld(h, &it.name).is_none()).collect();
        all.sort_by_key(|it| own.as_ref() != Some(&it.name));
        let all: Vec<_> = all.into_iter().map(|it| it.label.clone()).collect();
        Some(match all.len() {
            0 => return None,
            1 => format!("{} is ready", all[0]),
            2 | 3 => format!("{} are ready", words::and(all)),
            _ => format!("{}, {} and others are ready", all[0], all[1]),
        })
    }
}
