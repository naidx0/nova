//! Whose talk stands in the place of the list of all who help a session. The person chooses, and nobody else.

use crate::{Absent, Desk, HERE, Helper, Show, View, chat::Slot, words};
use nova_model::{
    Body, Fares, Host, Item, ItemId, Kind, Lies, Mark, Ms, Pick, Ran, Rights, Thing, ThingId, Work, computer,
    of_account,
};

const CLOUD: &str = "Cloud";

/// The agent that one runs in, as far as its own row says so: who answered last, else who ran last, else whom one picked.
pub(crate) fn agent_of(it: &Thing) -> Option<&str> {
    let picked = || if let Kind::Thread { pick } = &it.kind { pick.as_ref() } else { None };
    let pick = it.answers.as_ref().or(it.ran.last().map(|it| &it.pick)).or_else(picked)?;
    Some(of_account(&pick.agent).0)
}

/// On which computer one ran.
#[derive(Clone, Debug, PartialEq)]
pub struct RanOn {
    /// Identity of the computer, independent of its display name.
    pub host_id: Option<nova_model::HostId>,
    /// In words: the whole name, "Follows DESKTOP", "Cloud" or "Not known".
    pub says: String,
    /// The same as short as a line has it. Nothing when nobody wrote it down.
    pub nick: String,
    /// What kind of computer that is, for its sign. Nothing when it is none, or nobody knows.
    pub made: Option<computer::Kind>,
    /// It only watches what goes on there, and that one is away.
    pub away: Option<Absent>,
}

/// One time that a helper ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub agent: String,
    pub began: Ms,
    /// Nothing while it goes on.
    pub took: Option<Ms>,
    /// As what and where, in a few words: "Opus 5.6 on Office PC, in shop".
    pub brief: String,
    /// All of it, for who hears it, and in its talk for the pointer too.
    pub says: Vec<String>,
    pub folder: String,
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
            _ if let Some(gone) = &it.away => gone.word(),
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

    /// The agent that it runs in. One within the program of its session may not say it, and runs where that does.
    pub(crate) fn agent_in<'a>(&'a self, it: &'a Thing) -> Option<&'a str> {
        agent_of(it).or_else(|| agent_of(self.thing(it.from?)?))
    }

    /// The agent that it runs in, and with which model it ran last, by its name, once one knows that.
    pub fn agent_and_model(&self, id: ThingId) -> Option<(String, Option<String>)> {
        let it = self.thing(id)?;
        let picked = if let Kind::Thread { pick } = &it.kind { pick.as_ref() } else { None };
        let (answers, ran) = (it.answers.as_ref(), it.ran.last());
        let agent = self.agent_in(it).map(str::to_owned).or_else(|| Some(self.pick_of(it.from?)?.agent))?;
        let model = answers.and_then(|it| it.model.as_ref());
        let model = model.or_else(|| ran.and_then(|it| it.model.as_ref().or(it.pick.model.as_ref())));
        let model = model.or_else(|| picked?.model.as_ref()).map(|it| self.model_called(id, it));
        Some((of_account(&agent).0.to_owned(), model))
    }

    /// Its model for who points at it, and the name of its program as long as nobody has said one.
    pub fn runs_as(&self, id: ThingId) -> String {
        let Some(it) = self.thing(id) else { return String::new() };
        // Whoever is at it may be another one than who answered last.
        let other = |who: &&Pick| it.busy() && it.answers.as_ref().is_some_and(|it| it.agent != who.agent);
        let known = match it.at_it.as_ref().filter(other) {
            Some(who) => Some((who.agent.clone(), who.model.as_ref().map(|it| self.model_called(id, it)))),
            None => self.agent_and_model(id),
        };
        let Some((agent, model)) = known else { return String::new() };
        model.unwrap_or_else(|| self.agent_called(id, &agent))
    }

    /// On which computer one ran last. The one place that says so. Nothing: it has not begun, and what is planned is no fact.
    pub fn where_it_ran(&self, id: ThingId) -> Option<RanOn> {
        let it = self.thing(id)?;
        // It only watches, or works at the maker of its agent. That is never told as if it ran here.
        if let Some(what) = &it.follows {
            return Some(self.followed(what));
        }
        if it.cloud {
            return Some(RanOn { host_id: None, says: CLOUD.into(), nick: CLOUD.into(), made: None, away: None });
        }
        // Known before it begins, and when an older engine there wrote nothing down.
        if let Some(on) = self.works_on(it) {
            return Some(RanOn {
                host_id: it.on.as_ref().map(|it| it.host.id),
                says: on.name.into(),
                nick: on.nick,
                made: Some(on.made),
                away: None,
            });
        }
        match it.ran.last() {
            Some(ran) => Some(self.ran_there(&ran.host)),
            // The owner's engine tells a guest nothing of it.
            None => (!it.busy() && !self.is_guest(id)).then(|| RanOn {
                host_id: None,
                says: words::NOT_KNOWN.into(),
                nick: String::new(),
                made: None,
                away: None,
            }),
        }
    }

    fn ran_there(&self, host: &Host) -> RanOn {
        let (says, nick) = self.names_of(host);
        let here = self.hosts.iter().position(|it| it.id == Some(host.id)).map(|h| self.computer(h).made);
        let made = here.or(host.made).unwrap_or_else(|| computer::kind(&host.name, host.laptop));
        RanOn { host_id: Some(host.id), says, nick, made: Some(made), away: None }
    }

    /// Whoever started it wrote down what it watches. When that is the name of a computer that this window knows, that one is meant.
    fn followed(&self, what: &str) -> RanOn {
        let is = |h: &usize| {
            [self.computer(*h).name, &self.hosts[*h].name, &self.nick(*h)]
                .iter()
                .any(|it| it.eq_ignore_ascii_case(what))
        };
        let mut matches = (0..self.hosts.len()).filter(is);
        let h = matches.next().filter(|_| matches.next().is_none());
        RanOn {
            host_id: h.and_then(|h| self.hosts[h].id),
            says: format!("Follows {what}"),
            nick: h.map_or_else(|| what.into(), |h| self.nick(h)),
            made: h.map(|h| self.computer(h).made),
            away: h.and_then(|h| self.absent(h)),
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
            return (!begun.is_empty() && !self.is_guest(of)).then(|| format!("Unknown where {they} ran"));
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
            return vec![(vec![format!("Setup: {}", words::NOT_KNOWN)], String::new())];
        }
        follows.into_iter().chain(self.each_run(id).into_iter().map(|it| (it.says, it.folder))).collect()
    }

    /// The same, one for each time that something of it was another one.
    pub fn each_run(&self, id: ThingId) -> Vec<Run> {
        let Some(it) = self.thing(id) else { return vec![] };
        let ended = it.times.last.last().and_then(|it| it.until).filter(|_| !it.busy());
        let ends = ended.map(|at| format!("Ended {}", self.at_the_wall(at)));
        let over = ended.or_else(|| (!it.busy()).then_some(it.touched));
        if it.cloud {
            let Some((agent, model)) = self.agent_and_model(id) else { return vec![] };
            let program = self.agent_called(id, &agent);
            let named = model.as_ref().map_or_else(|| program.clone(), |it| format!("{program}, {it}"));
            return vec![Run {
                agent,
                began: it.made,
                took: over.map(|end| (end - it.made).max(0)),
                brief: format!("{} in the cloud", model.unwrap_or(program)),
                says: [named, CLOUD.into()].into_iter().chain(ends).collect(),
                folder: String::new(),
            }];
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
            // In a sentence, and by its name alone.
            let lies = match ran.lies {
                Some(Lies::Copy) => Some(("Separate copy".into(), "Separate copy")),
                Some(Lies::Worktree) => Some((format!("Worktree {name}"), name)),
                _ if name.is_empty() => None,
                // What Nova keeps for a session without a project is called by an id.
                _ if name.parse::<nova_model::WorkspaceId>().is_ok() => {
                    Some((words::FIRST_SPACE.into(), words::NO_PROJECT))
                }
                _ => Some((format!("Folder {name}"), name)),
            };
            let on = self.ran_there(&ran.host);
            let mut says = vec![self.ran_with(id, ran), format!("{}, {system}", on.says)];
            let of = branch.map(|it| format!(", branch {it}")).unwrap_or_default();
            says.extend(lies.as_ref().map(|it| format!("{}{of}", it.0)));
            says.extend(ran.rights.map(|it| words::capital(it.says())));
            says.extend(self.account_named(ran).map(|it| format!("Account {it}")));
            says.push(format!("Started {}", self.at_the_wall(ran.at)));
            says.extend(ends.clone().filter(|_| n == last));
            // It rested between its last turn and the next one, as far as that was written down.
            let until = it.ran.get(n + 1).map(|next| {
                let ends =
                    it.times.last.iter().filter_map(|it| it.until).filter(|end| (ran.at..=next.at).contains(end));
                ends.max().unwrap_or(next.at)
            });
            // Its own copy says nothing without its branch, and neither does an id.
            let lies_in = match (branch, lies) {
                (Some(branch), _) => Some(format!("on {branch}")),
                (None, Some((_, name))) if ran.lies != Some(Lies::Copy) && name != words::NO_PROJECT => {
                    Some(format!("in {name}"))
                }
                _ => None,
            };
            let may = ran.rights.and_then(|it| match it {
                Rights::All => Some("full permissions".to_owned()),
                Rights::Reads => Some(it.says().to_owned()),
                Rights::Auto | Rights::Asks => None,
            });
            let brief = [Some(format!("{} on {}", self.model_of(id, ran), on.says)), lies_in, may];
            Run {
                agent: of_account(&ran.pick.agent).0.to_owned(),
                began: ran.at,
                took: until.or(over).map(|end| (end - ran.at).max(0)),
                brief: brief.into_iter().flatten().collect::<Vec<_>>().join(", "),
                says,
                folder: ran.folder.clone(),
            }
        };
        it.ran.iter().enumerate().map(line).collect()
    }

    /// The runs of a helper that began with this row of its talk: behind what was said to it, and before the first that it
    /// said or did then. Not where somebody else speaks from there on, as that row says it itself.
    pub fn runs_at(&self, id: ThingId, at: usize) -> Vec<Run> {
        let helps = |it: &&Thing| it.from.is_some_and(|from| !self.is_nova(from));
        let (Some(it), Some(chat)) = (self.thing(id).filter(helps), self.chat(id)) else { return vec![] };
        let item = |slot: &Slot| chat.item(slot.id.item);
        let when = |slot: &Slot| item(slot).map(|it| (it.at, matches!(it.body, Body::Said(_))));
        let (rows, Some(slot)) = (chat.rows(), chat.rows().get(at)) else { return vec![] };
        let Some((here, false)) = when(slot) else { return vec![] };
        let before = rows[..at].iter().rev().filter_map(when).find(|it| !it.1).map(|it| it.0);
        // While older ones are still on its computer, nobody can tell whether it began with the first of these.
        let whole = at > 0 || !self.around(id).older;
        let begins = |began: Ms| whole && began <= here && before.is_none_or(|was| was < began);
        let any = if it.cloud { begins(it.made) } else { it.ran.iter().any(|it| begins(it.at)) };
        let says = |it: &Item| matches!(&it.body, Body::Speaks(who) if self.run_from(id, it.id, who).is_some());
        if !any || item(slot).is_some_and(says) {
            return vec![];
        }
        self.each_run(id).into_iter().filter(|it| begins(it.began)).collect()
    }

    /// What began when somebody else spoke from there on in the talk of a helper: that is said where it was.
    pub fn run_from(&self, id: ThingId, item: ItemId, who: &Pick) -> Option<Run> {
        let it = self.thing(id).filter(|it| it.from.is_some() && !it.cloud)?;
        let at = self.chat(id)?.item(item)?.at;
        let n = it.ran.iter().rposition(|it| it.at <= at)?;
        let is = |it: &Pick| (of_account(&it.agent).0.to_owned(), it.model.clone());
        (is(&it.ran[n].pick) == is(who)).then(|| self.each_run(id).swap_remove(n))
    }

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
    pub(crate) fn agent_called(&self, id: ThingId, agent: &str) -> String {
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
            own if other && own == id.to_string() => says + " in a separate copy",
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
