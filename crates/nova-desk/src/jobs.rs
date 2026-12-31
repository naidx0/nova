//! What goes on for a session without its turn: servers, commands, and what stands in its side. Each computer says its list
//! whole, so nothing is kept here that it did not say.

use nova_model::{Act, Job, JobId, JobState, Kind, Ms, ThingId, Weight};

use crate::places::View;
use crate::{Desk, PaneId, Reach, Show};

/// One that was left behind, for the line in its session.
#[derive(Clone, Debug, PartialEq)]
pub struct LeftBehind {
    pub job: Job,
    pub name: String,
    /// "1.8 GB"
    pub holds: String,
}

/// STUB
impl Desk {
    pub fn ask_weights(&mut self) {}
    pub(crate) fn heard_weights(&mut self, _: usize, _: Vec<Weight>) {}
    pub fn job_holds(&self, _: &Job) -> Option<String> {
        None
    }
    pub fn left_alone(&self, _: &Job) -> Option<u32> {
        None
    }
    pub fn again_until(&self) -> Option<Ms> {
        None
    }
    pub fn left_behind(&self, _: ThingId) -> Option<LeftBehind> {
        None
    }
    pub fn keep_job(&mut self, _: ThingId, _: JobId) {}
}

impl Desk {
    pub(crate) fn heard_jobs(&mut self, h: usize, all: Vec<Job>) {
        if self.hosts[h].jobs != all {
            self.hosts[h].jobs = all;
            self.show(Show::Tabs);
        }
    }

    /// The servers and commands of this session, the servers first, then as they began. A computer that is away says nothing.
    pub fn jobs_of(&self, talk: ThingId) -> Vec<&Job> {
        let host = self.host_of(talk.0).map(|h| &self.hosts[h]).filter(|it| it.reach == Reach::Here);
        let mut all: Vec<_> = host.into_iter().flat_map(|it| &it.jobs).filter(|it| it.thing == talk).collect();
        all.sort_by_key(|it| (it.ports.is_empty(), it.since, it.id));
        all
    }

    /// Those of all sessions that run now, as they began. A computer that is away says nothing.
    pub fn jobs_running(&self) -> Vec<&Job> {
        let here = self.hosts.iter().filter(|it| it.reach == Reach::Here).flat_map(|it| &it.jobs);
        let mut all: Vec<_> =
            here.filter(|it| it.state != JobState::Stopped && self.thing(it.thing).is_some()).collect();
        all.sort_by_key(|it| (it.since, it.id));
        all
    }

    /// Ends it with all that it started, or starts it again.
    pub fn turn_job(&mut self, talk: ThingId, job: JobId, on: bool) {
        if self.stops_here(talk) {
            self.act(talk.0, Act::Job { thing: talk, job, on });
        }
    }

    /// The number at the button of the side: what runs in this session, and what else stands in its side while that is hidden
    /// or `behind` for want of room. What is both counts once.
    pub fn runs_beside(&self, pane: PaneId, behind: &[PaneId]) -> usize {
        let Some((talk, tab)) = self.talk_of(pane).zip(self.tab()) else { return 0 };
        let runs: Vec<_> = self.jobs_of(talk).into_iter().filter(|it| it.state != JobState::Stopped).collect();
        let is = |view: &View| {
            view.thing().and_then(|it| self.thing(it)).is_some_and(|it| {
                runs.iter().any(|job| match &it.kind {
                    Kind::Page { url, .. } => job.ports.iter().any(|port| crate::words::door(url) == Some(port.port)),
                    _ => job.terminal == Some(it.id),
                })
            })
        };
        let side = self.side_of(tab, View::Thing(talk));
        let hidden = side.iter().filter(|it| tab.hides(**it) || behind.contains(it)).flat_map(|it| tab.tools(*it));
        runs.len() + hidden.filter(|view| !is(view)).count()
    }

    /// The files that a session wrote, the last one first, as far as its talk is here.
    pub fn wrote_last(&self, talk: ThingId) -> Vec<&str> {
        let mut all: Vec<&str> = vec![];
        for file in self.chat(talk).into_iter().flat_map(|it| it.wrote_last()) {
            if !all.contains(&file) {
                all.push(file);
            }
        }
        all
    }
}
