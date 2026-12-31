<<<<<<< the-base
//! Whose talk stands in the place of the list of all who help a session. The person chooses, and nobody else.

use crate::{Desk, HERE, Helper, Show, View, words};
use nova_model::{Fares, Host, Kind, Mark, Ran, Thing, ThingId, Work, of_account};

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

    fn ran_like(&self, id: ThingId, ran: &Ran, moved: bool, other: bool) -> String {
        let label =
            || self.agents(id).into_iter().flatten().find(|it| it.name == ran.pick.agent).map(|it| it.label.clone());
        let model = ran.model.as_ref().or(ran.pick.model.as_ref()).map(|it| self.model_called(id, it));
        let mut says = model.or_else(label).unwrap_or_else(|| ran.pick.agent.clone());
        if moved {
            says = format!("{says} on {}", self.names_of(&ran.host).0);
        }
        match ran.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next() {
            Some(own) if other && own == id.to_string() => says + " in its own copy",
            Some(name) if other && !name.is_empty() => format!("{says} in {name}"),
            _ => says,
        }
    }

    /// Those whose talks stand in the place of a list in sight. They are read as if they stood in a pane.
    pub(crate) fn helpers_in_front(&self) -> impl Iterator<Item = ThingId> {
        let of = |view| if let View::Helpers(of) = view { self.looked_at(of) } else { None };
        self.places.in_front().into_iter().filter_map(of)
    }
}

/// Whether the command that it runs is one of those with which one tests.
fn tests(line: &str) -> bool {
    let mut words = line.split(|it: char| it.is_whitespace() || it == ':');
    words.any(|it| ["test", "tests", "pytest", "nextest", "vitest", "jest"].contains(&&*it.to_lowercase()))
}
||||||| 993d694b1b
=======
//! Who of those that help a session is looked at below the list of all of them. The person chooses, and nobody else: who
//! asks, ends or begins meanwhile changes its line and not the choice.

use crate::{Desk, Need, View, notice::About};
use nova_model::{Body, ThingId, tools::What};
use std::collections::HashMap;

impl Desk {
    /// The one whose talk stands below the list. None: the list stands alone.
    pub fn looked_at(&self, of: ThingId) -> Option<ThingId> {
        self.looks.get(&of).copied().filter(|it| self.thing(*it).is_some_and(|t| t.from == Some(of)))
    }

    pub fn looks_at_helper(&mut self, of: ThingId, helper: Option<ThingId>) {
        self.stale = true;
        match helper {
            Some(it) => self.looks.insert(of, it),
            None => self.looks.remove(&of),
        };
    }

    /// The list opens: the first that needs the person, else the first at work. When all are done the list says what came of
    /// them, and stands alone.
    pub(crate) fn begins_to_look(&mut self, of: ThingId) {
        let mut all = self.helpers_of(of);
        crate::Helper::in_order(&mut all, self.now());
        let first = all.iter().find(|it| it.asks).or_else(|| all.iter().find(|it| it.took.is_none()));
        self.looks_at_helper(of, first.and_then(|it| it.thing));
    }

    /// What a helper asks the person, short enough for a line. A helper within a program asks through its session.
    pub fn question_of_helper(&self, id: ThingId) -> Option<String> {
        let it = self.thing(id)?;
        if it.inside {
            let of = it.from?;
            let all = self.questions(of);
            return all.iter().find(|q| self.asker(of, q.id) == Some(id)).map(|q| q.text.to_owned());
        }
        // Until its question is here nobody guesses at it from what it did last.
        self.questions(id).first()?;
        let it = self.notice(About::Need(Need::Asks(id)))?;
        Some(if it.runs { format!("{} {}", it.what, it.more) } else { it.what })
    }

    /// What each of them was asked, in the first line of it, as far as the talk of the session has it.
    pub fn asked_of_helpers(&self, of: ThingId) -> HashMap<ThingId, &str> {
        let mut all = HashMap::new();
        for it in self.chat(of).into_iter().flat_map(|it| it.items()) {
            if let Body::Did(did) = &it.body
                && let (What::Helper, Some(who), Some(said)) = (&did.what, did.thing, &did.said)
                && !said.line.is_empty()
            {
                all.entry(who).or_insert(&*said.line);
            }
        }
        all
    }

    /// Whose talk stands there as large as one can read it. The window says it when that changes.
    pub fn draws_helper(&mut self, of: ThingId, helper: Option<ThingId>) {
        if self.draws.get(&of).copied() != helper {
            self.stale = true;
            match helper {
                Some(it) => self.draws.insert(of, it),
                None => self.draws.remove(&of),
            };
        }
    }

    /// Those that are looked at below a list in sight: their talks are here before they are drawn.
    pub(crate) fn helpers_looked_at(&self) -> impl Iterator<Item = ThingId> {
        let of = |view| if let View::Helpers(of) = view { self.looked_at(of) } else { None };
        self.places.in_front().into_iter().filter_map(of)
    }

    /// Those of them that are drawn. They are read as if they stood in a pane.
    pub(crate) fn helpers_drawn(&self) -> impl Iterator<Item = View> {
        self.helpers_read().map(View::Thing)
    }

    pub fn helpers_read(&self) -> impl Iterator<Item = ThingId> {
        self.helpers_looked_at().filter(|it| self.draws.values().any(|drawn| drawn == it))
    }
}
>>>>>>> as-it-was
