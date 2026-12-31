//! Whose talk stands in the place of the list of all who help a session. The person chooses, and nobody else.

use crate::{Desk, HERE, Helper, Show, View, chat::Slot, words};
use nova_model::{Body, Fares, Host, Kind, Lies, Mark, Ms, Ran, Rights, Thing, ThingId, Work, computer, of_account};

const CLOUD: &str = "Cloud";

/// On which computer one ran.
#[derive(Clone, Debug, PartialEq)]
pub struct RanOn {
    /// In words: the whole name, "Follows DESKTOP", "Cloud" or "Not known".
    pub says: String,
    /// What stands beside its sign where there is room.
    pub nick: String,
    pub at: RanAt,
}

/// The sign of that.
#[derive(Clone, Debug, PartialEq)]
pub enum RanAt {
    /// Nobody wrote it down.
    Unknown,
    /// At the maker of its agent.
    Cloud,
    Computer(computer::Kind),
    /// It only watches what goes on there. That one may be away.
    Follows(computer::Kind, Option<crate::Absent>),
}

/// One time that a helper ran.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub agent: String,
    pub began: Ms,
    /// The quiet line in its talk: "Opus 5.6 on Office PC, in shop".
    pub line: String,
    /// The same with how long it took, for the pointer over a list.
    pub brief: String,
    /// All of it in words, for who hears it, and in its talk for the pointer too.
    pub says: Vec<String>,
    pub folder: String,
}

/// What there is of it, with commas between.
fn listed<const N: usize>(all: [Option<String>; N]) -> String {
    all.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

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
            Fares::Waits => "Waits",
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

    /// The agent that it runs in, and the name of its model. That is empty until one knows it: the sign says the agent.
    pub fn agent_and_model(&self, id: ThingId) -> Option<(String, String)> {
        let it = self.thing(id)?;
        let picked = if let Kind::Thread { pick } = &it.kind { pick.as_ref() } else { None };
        let own = it.answers.as_ref().or(picked).map(|it| it.agent.clone());
        let agent = own.or_else(|| Some(self.pick_of(it.from?)?.agent))?;
        let ran = || it.ran.last().and_then(|it| it.model.as_ref().or(it.pick.model.as_ref()));
        let model = it.answers.as_ref().and_then(|it| it.model.as_ref()).or_else(ran);
        let name = model.or_else(|| picked?.model.as_ref()).map(|model| self.model_called(id, model));
        Some((of_account(&agent).0.to_owned(), name.unwrap_or_default()))
    }

    /// On which computer one ran last. The one place that says so. Nothing: it has not begun, and what is planned is no fact.
    pub fn where_it_ran(&self, id: ThingId) -> Option<RanOn> {
        let it = self.thing(id)?;
        // It only watches, or works at the maker of its agent. That is never told as if it ran here.
        if let Some(what) = &it.follows {
            return Some(self.followed(what));
        }
        if it.cloud {
            return Some(RanOn { says: CLOUD.into(), nick: CLOUD.into(), at: RanAt::Cloud });
        }
        // Known before it begins, and when an older engine there wrote nothing down.
        if let Some(on) = self.works_on(it) {
            return Some(RanOn { says: on.name.into(), nick: on.nick, at: RanAt::Computer(on.made) });
        }
        match it.ran.last() {
            Some(ran) => Some(self.ran_there(&ran.host)),
            // The owner's engine tells a guest nothing of it.
            None => (!it.busy() && !self.is_guest(id)).then(|| RanOn {
                says: words::NOT_KNOWN.into(),
                nick: words::NOT_KNOWN.into(),
                at: RanAt::Unknown,
            }),
        }
    }

    /// What stands in its line of a list: the computer on which it ran by its whole name, also of one that only watches
    /// another one there.
    pub fn stands_on(&self, id: ThingId) -> Option<RanOn> {
        let it = self.thing(id)?;
        let itself = it.ran.last().filter(|_| it.follows.is_some()).map(|it| self.ran_there(&it.host));
        let on = itself.or_else(|| self.where_it_ran(id))?;
        Some(RanOn { nick: on.says.clone(), ..on })
    }

    fn ran_there(&self, host: &Host) -> RanOn {
        let (says, nick) = self.names_of(host);
        let known = self.hosts.iter().position(|it| it.id == Some(host.id)).map(|h| self.computer(h).made);
        let made = known.or(host.made).unwrap_or_else(|| computer::kind(&host.name, host.laptop));
        RanOn { says, nick, at: RanAt::Computer(made) }
    }

    /// Whoever started it wrote down what it watches. When that is the name of a computer that this window knows, that one is meant.
    fn followed(&self, what: &str) -> RanOn {
        let is = |h: &usize| {
            [self.computer(*h).name, &self.hosts[*h].name, &self.nick(*h)]
                .iter()
                .any(|it| it.eq_ignore_ascii_case(what))
        };
        let h = (0..self.hosts.len()).find(is);
        RanOn {
            says: format!("Follows {what}"),
            nick: h.map_or_else(|| what.into(), |h| self.nick(h)),
            at: RanAt::Follows(
                h.map_or_else(|| computer::kind(what, false), |h| self.computer(h).made),
                h.and_then(|h| self.absent(h)),
            ),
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

    /// How it ran in words, a line for each time, with its whole folder. Only what its engine wrote down.
    pub fn how_it_ran(&self, id: ThingId) -> Vec<(Vec<String>, String)> {
        let Some(it) = self.thing(id) else { return vec![] };
        let follows = it.follows.as_ref().map(|it| (vec![format!("Follows {it}")], String::new()));
        if it.ran.is_empty() && !it.cloud && !it.busy() && it.on.is_none() && follows.is_none() {
            return vec![(vec![format!("How it ran: {}", words::NOT_KNOWN)], String::new())];
        }
        follows.into_iter().chain(self.each_run(id).into_iter().map(|it| (it.says, it.folder))).collect()
    }

    /// The runs of a helper that began with this row of its talk: behind what was said to it, and before the first that it
    /// said or did then.
    pub fn began_with(&self, id: ThingId, at: usize) -> Vec<Run> {
        let helps = |it: &&Thing| it.from.is_some_and(|from| !self.is_nova(from));
        let (Some(it), Some(chat)) = (self.thing(id).filter(helps), self.chat(id)) else { return vec![] };
        let when = |slot: &Slot| chat.item(slot.id.item).map(|it| (it.at, matches!(it.body, Body::Said(_))));
        let Some((rows, slot)) = chat.rows().get(..at).zip(chat.rows().get(at)) else { return vec![] };
        let Some((here, false)) = when(slot) else { return vec![] };
        let before = rows.iter().rev().filter_map(when).find(|it| !it.1).map(|it| it.0);
        // While older ones are still on its computer, nobody can tell whether it began with the first of these.
        let whole = before.is_some() || !rows.is_empty() || !self.around(id).older;
        let begins = |began: Ms| whole && began <= here && before.is_none_or(|was| was < began);
        let mut began: Box<dyn Iterator<Item = Ms>> =
            if it.cloud { Box::new(std::iter::once(it.made)) } else { Box::new(it.ran.iter().map(|it| it.at)) };
        if !began.any(begins) {
            return vec![];
        }
        self.each_run(id).into_iter().filter(|it| begins(it.began)).collect()
    }

    /// One for each time that something of it was another one.
    pub fn each_run(&self, id: ThingId) -> Vec<Run> {
        let Some(it) = self.thing(id) else { return vec![] };
        let ended = it.times.last.last().and_then(|it| it.until).filter(|_| !it.busy());
        let ends = ended.map(|at| format!("Ended {}", self.at_the_wall(at)));
        let over = ended.or_else(|| (!it.busy()).then_some(it.touched));
        if it.cloud {
            let Some((agent, model)) = self.agent_and_model(id) else { return vec![] };
            let program = self.agent_called(id, &agent);
            let named = if model.is_empty() { program.clone() } else { format!("{program}, {model}") };
            let says = [named, CLOUD.into()].into_iter().chain(ends).collect();
            let with = if model.is_empty() { program } else { model };
            let took = over.map(|end| (end - it.made).max(0));
            let line = format!("{with} in the cloud");
            let brief = listed([Some(line.clone()), took.and_then(words::took_them)]);
            return vec![Run { agent, began: it.made, line, brief, says, folder: String::new() }];
        }
        let last = it.ran.len().saturating_sub(1);
        let line = |(n, ran): (usize, &Ran)| {
            // The branch is that of now, so it belongs to the last one.
            let branch = it.branch.as_ref().filter(|_| n == last);
            let system = match ran.host.system.as_str() {
                "macos" => "macOS",
                "windows" => "Windows",
                "linux" => "Linux",
                other => other,
            };
            let name = last_name(&ran.folder);
            // In a sentence, and beside its sign.
            let lies = match ran.lies {
                Some(Lies::Copy) => Some(("Its own copy".into(), "Own copy")),
                Some(Lies::Worktree) => Some((format!("Worktree {name}"), name)),
                _ if name.is_empty() => None,
                // What Nova keeps for a session without a project is called by an id.
                _ if name.parse::<nova_model::WorkspaceId>().is_ok() => {
                    Some((words::NO_PROJECT.into(), words::NO_PROJECT))
                }
                _ => Some((format!("Folder {name}"), name)),
            };
            let on = self.ran_there(&ran.host);
            let mut says = vec![self.ran_with(id, ran), format!("{}, {system}", on.says)];
            let of = branch.map(|it| format!(", branch {it}")).unwrap_or_default();
            says.extend(lies.as_ref().map(|it| format!("{}{of}", it.0)));
            says.extend(ran.rights.map(|it| words::capital(it.says())));
            says.extend(self.account_named(ran).map(|it| format!("Account {it}")));
            says.push(format!("Began {}", self.at_the_wall(ran.at)));
            says.extend(ends.clone().filter(|_| n == last));
            // It rested between its last turn and the next one, as far as that was written down.
            let until = it.ran.get(n + 1).map(|next| {
                let ends =
                    it.times.last.iter().filter_map(|it| it.until).filter(|end| (ran.at..=next.at).contains(end));
                ends.max().unwrap_or(next.at)
            });
            let place = lies.map(|(_, short)| match branch {
                Some(it) => (true, it.clone()),
                None => (false, short.to_owned()),
            });
            let took = until.or(over).map(|end| (end - ran.at).max(0));
            let model = self.model_of(id, ran);
            // Its own copy says nothing without its branch, and neither does an id.
            let lies_in = match (&place, ran.lies) {
                (Some((true, branch)), _) => Some(format!("on {branch}")),
                (Some((false, name)), lies) if lies != Some(Lies::Copy) && name != words::NO_PROJECT => {
                    Some(format!("in {name}"))
                }
                _ => None,
            };
            let may = ran.rights.and_then(|it| match it {
                Rights::All => Some("may do everything".to_owned()),
                Rights::Reads => Some(it.says().to_owned()),
                Rights::Auto | Rights::Asks => None,
            });
            let line = listed([Some(format!("{model} on {}", on.says)), lies_in, may]);
            let brief = listed([Some(line.clone()), took.and_then(words::took_them)]);
            // What it watches stands in its talk once.
            let follows = it.follows.as_ref().filter(|_| n == 0).map(|it| format!("follows {it}"));
            Run {
                agent: of_account(&ran.pick.agent).0.to_owned(),
                began: ran.at,
                line: listed([Some(line), follows]),
                brief,
                says,
                folder: ran.folder.clone(),
            }
        };
        it.ran.iter().enumerate().map(line).collect()
    }

    /// The model, and its program when nobody knows the model.
    fn model_of(&self, id: ThingId, ran: &Ran) -> String {
        let model = ran.model.as_ref().or(ran.pick.model.as_ref()).map(|it| self.model_called(id, it));
        model.unwrap_or_else(|| self.agent_called(id, &ran.pick.agent))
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
