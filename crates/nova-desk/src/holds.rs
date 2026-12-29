//! The tabs beside a session, several of them closed and back again with one press, and what was closed lately.

use nova_model::{Act, JobId, JobState, Kind, Ms, ThingId};

use crate::places::{Tab, TabId, View};
use crate::{Desk, command_name, short_name};

/// So many that were closed are offered again. Older ones are found by their name.
const LATELY: usize = 8;

/// What was closed together, and the tab before and after that.
pub(crate) struct Tidied {
    of: ThingId,
    gone: Vec<View>,
    tab: Option<(Tab, Tab)>,
}

/// One that was closed and can be opened as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    pub tab: TabId,
    pub view: View,
    /// It stood in the side of this session.
    pub beside: Option<ThingId>,
    /// Nothing: an older Nova closed it.
    pub when: Option<Ms>,
}

/// It goes on although its tab is closed, and can be stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum GoesOn {
    /// A server or a command of this session.
    Job { talk: ThingId, job: JobId, name: String },
    /// This agent has it in its hand.
    Agent { talk: ThingId, name: String },
}

impl GoesOn {
    pub fn says(&self) -> String {
        match self {
            Self::Job { name, .. } => format!("{name} still runs."),
            Self::Agent { name, .. } => format!("An agent still works on {name}."),
        }
    }
}

impl Desk {
    /// The tabs in the side of this session, as they stand there.
    pub fn tabs_beside(&self, of: ThingId) -> Vec<View> {
        let talk = View::Thing(of);
        let tab = self.places.tab_of(talk);
        tab.into_iter()
            .flat_map(|tab| self.side_of(tab, talk).into_iter().flat_map(|it| tab.tools(it)))
            .copied()
            .collect()
    }

    /// Closes all tabs beside this session but `keeps`, and says how many. Nothing ends.
    pub fn close_beside(&mut self, of: ThingId, keeps: &[View]) -> usize {
        let all: Vec<View> = self.tabs_beside(of).into_iter().filter(|it| !keeps.contains(it)).collect();
        let Some(before) = self.places.tab_of(View::Thing(of)).cloned().filter(|_| !all.is_empty()) else { return 0 };
        self.stale = true;
        let was = self.places.now;
        for view in &all {
            self.can_reopen(*view);
            self.places.shut(before.id, *view);
        }
        self.begin_anew(was);
        let after = self.places.tab(before.id).cloned();
        self.settle_these(&all, true);
        let many = all.len();
        self.tidied = Some(Tidied { of, gone: all, tab: after.map(|after| (before, after)) });
        many
    }

    /// Takes all of it back to where it stood. When the person changed that tab meanwhile, each comes as a new one does.
    pub fn undo_close(&mut self) {
        let Some(Tidied { of, gone, tab }) = self.tidied.take() else { return };
        self.stale = true;
        self.settle_these(&gone, false);
        if let Some((before, after)) = tab
            && let Some(now) = self.places.tab_mut(after.id).filter(|now| **now == after)
        {
            *now = before;
        }
        for view in gone {
            if self.places.tab_of(view).is_none() {
                self.stand_beside(of, view, false);
            }
        }
    }

    fn settle_these(&mut self, all: &[View], settled: bool) {
        for view in all {
            if let View::Thing(id) = *view
                && self.thing(id).is_some_and(|it| it.settled != settled)
            {
                self.act(id.0, Act::Settle { id, settled });
            }
        }
    }

    /// One that was closed stands beside its session again, in front.
    pub(crate) fn bring_back(&mut self, of: ThingId, tool: ThingId) {
        self.settle_these(&[View::Thing(tool)], false);
        self.view_beside(of, View::Thing(tool));
        self.places.find(View::Thing(tool));
    }

    /// What the person closed, the last one first, as Cmd+Shift+T has it: each once, and nothing that is open by now or
    /// was deleted. `of`: only what stood beside this session.
    pub fn closed_lately(&self, of: Option<ThingId>) -> Vec<Closed> {
        let there = |view: View| view.thing().is_none_or(|it| self.thing(it).is_some());
        let name = |view: View| match view.thing().and_then(|it| self.thing(it)).map(|it| &it.kind) {
            Some(Kind::Page { url, .. }) if matches!(view, View::Thing(_)) => url.trim_end_matches('/').to_owned(),
            _ => format!("{view:?}"),
        };
        // The same page may be open as another thing.
        let mut seen: std::collections::HashSet<_> =
            self.places.tabs.iter().flat_map(|tab| tab.views()).map(name).collect();
        let mut all = vec![];
        for tab in self.places.closed() {
            let (beside, view) = tab.was_beside().map_or((None, tab.parent()), |(of, view)| (of.thing(), view));
            let is = there(view) && beside.is_none_or(|it| self.thing(it).is_some());
            let fits = of.is_none() || of == beside;
            if is && fits && seen.insert(name(view)) {
                all.push(Closed { tab: tab.id, view, beside, when: tab.closed });
            }
            if all.len() == LATELY {
                break;
            }
        }
        all
    }

    /// Opens this one as it was.
    pub fn open_closed(&mut self, tab: TabId) {
        self.stale = true;
        let back = self.places.reopen_this(tab).flatten();
        self.is_back(back);
    }

    /// What goes on when this is closed.
    pub fn runs_in(&self, view: View) -> Option<GoesOn> {
        let View::Thing(id) = view else { return None };
        let it = self.thing(id)?;
        let runs = |job: &&nova_model::Job| job.terminal == Some(id) && job.state == JobState::Runs;
        if let Some(job) = self.hosts.iter().flat_map(|it| &it.jobs).find(runs) {
            return Some(GoesOn::Job { talk: job.thing, job: job.id, name: command_name(&job.words) });
        }
        let talk = it.from.filter(|_| self.is_used(id))?;
        Some(GoesOn::Agent { talk, name: short_name(&it.name) })
    }

    /// What goes on although its tab was closed just now, once.
    pub fn take_going_on(&mut self) -> Option<GoesOn> {
        self.going_on.take()
    }

    pub fn end_going_on(&mut self, it: &GoesOn) {
        match *it {
            GoesOn::Job { talk, job, .. } => self.turn_job(talk, job, false),
            GoesOn::Agent { talk, .. } => self.stop(talk),
        }
    }
}
