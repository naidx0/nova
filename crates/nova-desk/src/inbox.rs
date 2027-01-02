//! What stands in the Inbox, and what each of it belongs to.

use crate::{Desk, Sign, list::Need, services};
use nova_model::{Act, Decision, DecisionId, DoControl, MAIL, Ms, ThingId, Workspace};
use std::collections::HashSet;

/// The name of the service that it came in at.
pub(crate) fn service(it: &Decision) -> &str {
    services::by_key(&it.source).map_or(&it.source, |one| one.name)
}

impl Desk {
    /// Everything that can be answered, a row for each. First what holds up most and waits longest, then what came in, the
    /// newest first. Letters that want nothing are the last and one row, because one answer fits all of them, unless one
    /// of them is `apart`: the person wants to see them one by one.
    pub fn inbox(&self, apart: &[Need]) -> Vec<Vec<Need>> {
        let asked: HashSet<_> = self.asked_with().collect();
        let nothing =
            |it: &Decision| it.quiet && it.source == MAIL && !it.busy && it.came.is_empty() && !asked.contains(&it.id);
        let mut came = self.came_in();
        came.sort_by_key(|it| !asked.contains(&it.id));
        let (quiet, news): (Vec<_>, Vec<_>) = came.into_iter().partition(|it| nothing(it));
        let need = |it: &Decision| Need::Decision(it.id);
        let mut all: Vec<_> =
            self.needs().iter().copied().chain(news.into_iter().map(need)).map(|it| vec![it]).collect();
        let quiet: Vec<_> = quiet.into_iter().map(need).collect();
        if quiet.iter().any(|it| apart.contains(it)) {
            all.extend(quiet.into_iter().map(|it| vec![it]));
        } else if !quiet.is_empty() {
            all.push(quiet);
        }
        all
    }

    /// It only came in: no work stands still for it, and it is not counted among what needs the person.
    pub fn is_news(&self, need: Need) -> bool {
        matches!(need, Need::Decision(id) if self.decision(id).is_some_and(nova_model::Decision::came_in) && !self.is_asked(id))
    }

    fn is_asked(&self, id: DecisionId) -> bool {
        self.waits_with(id)
    }

    /// The cards with which somebody whom the person knows asks them something.
    fn asked_with(&self) -> impl Iterator<Item = DecisionId> {
        self.waiting().filter_map(|it| it.card)
    }

    /// The project, the repository or the mail that it belongs to.
    pub fn about_what(&self, need: Need) -> String {
        let project = |thing: ThingId| {
            self.thing(thing).and_then(|it| self.space(it.workspace)).map(|(space, _)| space.name.clone())
        };
        match need {
            Need::Asks(thing) | Need::Waits(thing) => project(thing).unwrap_or_default(),
            Need::Errand(_) => "Nova".into(),
            Need::Typed(_) => "Saved draft".into(),
            Need::Decision(id) => match self.decision(id) {
                Some(it) if it.source == MAIL => "Email".into(),
                Some(it) if it.came_in() => service(it).into(),
                Some(it) => {
                    // A repository is called as its project here, where there is one.
                    let same = |name: &String| name.to_lowercase() == it.from.to_lowercase();
                    let spaces = self.all::<Workspace>().map(|(space, _)| space.name.clone());
                    let own = it.about.and_then(|(thing, _)| project(thing)).or_else(|| spaces.into_iter().find(same));
                    own.or(Some(it.from.clone()).filter(|from| !from.is_empty())).unwrap_or_else(|| "Nova".into())
                }
                None => String::new(),
            },
        }
    }

    /// How it stands with what waits. What went wrong and what is at its limit are no questions, and look here as they do
    /// in the list.
    pub fn need_sign(&self, need: Need) -> Sign {
        let Need::Decision(id) = need else { return Sign::NeedsYou };
        let Some(it) = self.decision(id) else { return Sign::NeedsYou };
        let limit = || it.about.and_then(|of| self.entry(of.0)).is_some_and(|of| of.sign == Sign::Limit);
        match &*it.source {
            "trouble" if limit() => Sign::Limit,
            "trouble" => Sign::Stopped,
            _ if self.routines().iter().any(|of| [of.id.stuck(), of.id.went_wrong()].contains(&id)) => Sign::Stopped,
            _ => Sign::NeedsYou,
        }
    }

    /// Puts it away until then, on every device, or brings it back.
    pub fn put_need_off(&mut self, need: Need, until: Option<Ms>) {
        match need {
            Need::Asks(thing) => self.put_off(thing, until),
            Need::Decision(id) => {
                for decision in self.everywhere(id) {
                    self.act(decision.0, Act::Control(DoControl::Later { decision, until }));
                }
            }
            Need::Errand(_) | Need::Typed(_) | Need::Waits(_) => {}
        }
    }
}
