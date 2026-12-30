//! Whose talk stands in the place of the list of all who help a session. The person chooses, and nobody else.

use crate::{Desk, Helper, Show, View, words};
use nova_model::{Fares, Kind, Mark, ThingId, Work, of_account};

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
