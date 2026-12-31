//! Whose talk stands in the place of the list of all who help a session. The person chooses, and nobody else.

use crate::{Desk, HERE, Helper, Show, View, words};
use nova_model::{Fares, Host, Kind, Lies, Mark, Ran, Thing, ThingId, Work, of_account};

const CLOUD: &str = "Cloud";

impl Desk {
    /// The one whose talk stands there. None: the list does.
    pub fn looked_at(&self, of: ThingId) -> Option<ThingId> {
        self.looks.get(&of).copied().filter(|it| self.thing(*it).is_some_and(|t| t.from == Some(of)))
    }

    pub fn looks_at_helper(&mut self, of: ThingId, helper: Option<ThingId>) {
        self.show(Show::Tabs);
        match helper {
            Some(it) => self.looks.insert(of, it),
            None => self.looks.remove(&of),
        };
    }

    /// Everybody in the order of the list: who needs the person, then who failed, because that waits for them as well until it
    /// is decided, then those at work as they were sent, then those that are over, as they were sent, too: who ends goes only down there, and never past another one that is over.
    pub fn helpers_in_order(&self, of: ThingId) -> Vec<Helper> {
        let mut all = self.helpers_of(of);
        all.sort_by_key(|it| match it.fares(self.now()) {
            Fares::Needs => (0, it.since, it.thing),
            Fares::Stopped { failed: true } => (1, it.since, it.thing),
            _ if it.took.is_none() => (2, it.since, it.thing),
            _ => (3, it.since, it.thing),
        });
        all
    }

    /// What it does or how it ended, in one word.
    pub fn word_of(&self, it: &Helper) -> &'static str {
        let mark = it.thing.and_then(|id| self.thing(id)).map(|it| it.mark);
        match it.fares(self.now()) {
            Fares::Needs => "Needs you",
            Fares::Done => "Done",
            Fares::Stopped { failed: true } => "Failed",
            Fares::Stopped { failed: false } => "Stopped",
            Fares::Aside => words::ASIDE,
            _ if it.away.is_some() => words::AWAY,
            Fares::Waits => "Waiting",
            Fares::Quiet => "Quiet",
            Fares::Works => match mark {
                Some(Mark::Working { work: Work::Think }) => "Thinking",
                Some(Mark::Working { work: Work::Read }) => "Reading",
                Some(Mark::Working { work: Work::Write }) => "Writing",
                Some(Mark::Working { work: Work::Run }) if tests(&it.line) => "Testing",
                _ => "Working",
            },
        }
    }

    /// The agent that it runs in and its model, by their names. Until one knows the model its agent stands for it.
    pub fn agent_and_model(&self, id: ThingId) -> Option<(String, String)> {
        let it = self.thing(id)?;
        let picked = if let Kind::Thread { pick } = &it.kind { pick.as_ref() } else { None };
        let own = it.answers.as_ref().or(picked).map(|it| it.agent.clone());
        let agent = own.or_else(|| Some(self.pick_of(it.from?)?.agent))?;
        let model = it.answers.as_ref().and_then(|it| it.model.as_ref()).or_else(|| picked?.model.as_ref());
        let label = || self.agents(id).into_iter().flatten().find(|it| it.name == agent).map(|it| it.label.clone());
        let name = model.map(|model| self.model_called(id, model)).or_else(label);
        let agent = of_account(&agent).0.to_owned();
        Some((agent.clone(), name.unwrap_or(agent)))
    }

    /// On which computer one ran last, as this window calls that one, and its short name. The one place that says so. Nothing:
    /// it has not begun, and what is planned is no fact.
    pub fn where_it_ran(&self, id: ThingId) -> Option<(String, String)> {
        let it = self.thing(id)?;
        // It only watches, or works at the maker of its agent. That is never told as if it ran here.
        if let Some(what) = &it.follows {
            return Some((format!("Follows {what}"), "Follows".into()));
        }
        if it.cloud {
            return Some((CLOUD.into(), CLOUD.into()));
        }
        // Known before it begins, and when an older engine there wrote nothing down.
        if let Some(on) = self.works_on(it) {
            return Some((on.name.into(), on.nick));
        }
        match it.ran.last() {
            Some(ran) => Some(self.names_of(&ran.host)),
            // The owner's engine tells a guest nothing of it.
            None => (!it.busy() && !self.is_guest(id)).then(|| (words::NOT_KNOWN.into(), words::NOT_KNOWN.into())),
        }
    }

    fn names_of(&self, host: &Host) -> (String, String) {
        match self.hosts.iter().position(|it| it.id == Some(host.id)) {
            Some(h) => (self.computer(h).name.to_owned(), self.nick(h)),
            None => (host.name.clone(), nova_model::computer::word(&host.name, &host.system, host.laptop)),
        }
    }

    /// Over the list of helpers: all of them ran on the computer of their session, and nowhere else before. Or nobody has a
    /// record, as right after the update, and that too is the same for all.
    pub fn all_ran_on(&self, of: ThingId) -> Option<String> {
        let h = self.host_of(of.0)?;
        let home = self.thing(of)?.ran.last().map(|it| it.host.id).or(self.hosts[h].id)?;
        let mut all = self.rows.kin(of).filter(|it| it.from == Some(of) && it.is_thread());
        let begun: Vec<_> = all.by_ref().filter(|it| !it.busy() || !it.ran.is_empty() || it.on.is_some()).collect();
        let apart = |it: &Thing| it.follows.is_some() || it.cloud;
        if self.rows.kin(of).any(|it| it.from == Some(of) && apart(it)) {
            return None;
        }
        let there = |it: &&Thing| {
            let on = it.on.iter().map(|it| it.host.id);
            !it.ran.is_empty() && it.ran.iter().map(|it| it.host.id).chain(on).all(|it| it == home)
        };
        if begun.iter().all(|it| it.ran.is_empty() && self.works_on(it).is_none()) {
            let they = if begun.len() == 1 { "it" } else { "they" };
            return (!begun.is_empty() && !self.is_guest(of)).then(|| format!("Where {they} ran is not known"));
        }
        let host = &begun.first()?.ran.first()?.host;
        if !begun.iter().all(there) {
            return None;
        }
        let name = if self.hosts[self.home()].id == Some(home) && self.hosts[self.home()].road.as_deref() == Some(HERE)
        {
            words::this_one(&host.system).into()
        } else {
            self.names_of(host).0
        };
        Some(if begun.len() == 1 { format!("On {name}") } else { format!("All on {name}") })
    }

    /// As what it ran, each after the other, when there was more than one. Where and in which folder too, if that changed.
    pub fn ran_as(&self, id: ThingId) -> Option<String> {
        let it = self.thing(id)?;
        let (first, rest) = it.ran.split_first()?;
        let moved = rest.iter().any(|it| it.host.id != first.host.id);
        let other = rest.iter().any(|it| it.folder != first.folder);
        let mut all: Vec<_> = it.ran.iter().map(|ran| self.ran_like(it.id, ran, moved, other)).collect();
        all.dedup();
        (all.len() > 1).then(|| all.join(", then "))
    }

    /// How it ran, a line for each time that something of it was another one, with its whole folder. Only what its engine wrote
    /// down.
    pub fn how_it_ran(&self, id: ThingId) -> Vec<(Vec<String>, String)> {
        let Some(it) = self.thing(id) else { return vec![] };
        let ended = it.times.last.last().and_then(|it| it.until).filter(|_| !it.busy());
        let ended = ended.map(|at| format!("Ended {}", self.at_the_wall(at)));
        if it.cloud {
            let named = |(agent, model): (String, String)| {
                let agent = self.agent_called(id, &agent);
                if agent == model { agent } else { format!("{agent}, {model}") }
            };
            let says = self.agent_and_model(id).map(named).into_iter().chain([CLOUD.into()]).chain(ended).collect();
            return vec![(says, String::new())];
        }
        let follows = it.follows.as_ref().map(|it| (vec![format!("Follows {it}")], String::new()));
        if it.ran.is_empty() && !it.busy() && it.on.is_none() && follows.is_none() {
            return vec![(vec![format!("How it ran: {}", words::NOT_KNOWN)], String::new())];
        }
        let last = it.ran.len().saturating_sub(1);
        let line = |(n, ran): (usize, &Ran)| {
            // The branch is that of now, so it belongs to the last one.
            let branch =
                it.branch.as_ref().filter(|_| n == last).map(|it| format!(", branch {it}")).unwrap_or_default();
            let ends = ended.clone().filter(|_| n == last);
            let system = match ran.host.system.as_str() {
                "macos" => "macOS",
                "windows" => "Windows",
                "linux" => "Linux",
                other => other,
            };
            let name = last_name(&ran.folder);
            let folder = match ran.lies {
                Some(Lies::Copy) => Some("Its own copy".into()),
                Some(Lies::Worktree) => Some(format!("Worktree {name}")),
                _ if name.is_empty() => None,
                // What Nova keeps for a session without a project is called by an id.
                _ if name.parse::<nova_model::WorkspaceId>().is_ok() => Some(words::NO_PROJECT.into()),
                _ => Some(format!("Folder {name}")),
            };
            let mut says = vec![self.ran_with(id, ran), format!("{}, {system}", self.names_of(&ran.host).0)];
            says.extend(folder.map(|it| it + &branch));
            says.extend(ran.rights.map(|it| words::capital(it.says())));
            says.extend(self.account_named(ran).map(|it| format!("Account {it}")));
            says.push(format!("Began {}", self.at_the_wall(ran.at)));
            says.extend(ends);
            (says, ran.folder.clone())
        };
        follows.into_iter().chain(it.ran.iter().enumerate().map(line)).collect()
    }

    /// Its program, the model and the effort.
    fn ran_with(&self, id: ThingId, ran: &Ran) -> String {
        let model = ran.model.as_ref().or(ran.pick.model.as_ref()).map(|it| self.model_called(id, it));
        let effort = ran.pick.effort.as_deref().map(words::capital);
        [Some(self.agent_called(id, &ran.pick.agent)), model, effort]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// By the name that people know, also when it is on no computer that this window sees.
    fn agent_called(&self, id: ThingId, agent: &str) -> String {
        let agent = of_account(agent).0;
        let here = self.agents(id).into_iter().flatten().find(|it| it.name == agent).map(|it| it.label.as_str());
        here.or_else(|| crate::known::label(agent)).unwrap_or(agent).to_owned()
    }

    /// Where there are several, and on a computer that this window knows.
    fn account_named(&self, ran: &Ran) -> Option<&str> {
        let (agent, id) = of_account(ran.account.as_deref()?);
        let h = self.hosts.iter().position(|it| it.id == Some(ran.host.id))?;
        Some(&self.accounts(h, agent).filter(|it| it.several())?.get(id)?.name)
    }

    fn ran_like(&self, id: ThingId, ran: &Ran, moved: bool, other: bool) -> String {
        let model = ran.model.as_ref().or(ran.pick.model.as_ref()).map(|it| self.model_called(id, it));
        let mut says = model.unwrap_or_else(|| self.agent_called(id, &ran.pick.agent));
        if moved {
            says = format!("{says} on {}", self.names_of(&ran.host).0);
        }
        match last_name(&ran.folder) {
            own if other && own == id.to_string() => says + " in its own copy",
            name if other && !name.is_empty() => format!("{says} in {name}"),
            _ => says,
        }
    }

    /// Those whose talks stand in the place of a list in sight. They are read as if they stood in a pane.
    pub(crate) fn helpers_in_front(&self) -> impl Iterator<Item = ThingId> {
        let of = |view| if let View::Helpers(of) = view { self.looked_at(of) } else { None };
        self.places.in_front().into_iter().filter_map(of)
    }
}

/// Of a folder, as it is written on any computer.
fn last_name(folder: &str) -> &str {
    folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default()
}

/// Whether the command that it runs is one of those with which one tests.
fn tests(line: &str) -> bool {
    let mut words = line.split(|it: char| it.is_whitespace() || it == ':');
    words.any(|it| ["test", "tests", "pytest", "nextest", "vitest", "jest"].contains(&&*it.to_lowercase()))
}
