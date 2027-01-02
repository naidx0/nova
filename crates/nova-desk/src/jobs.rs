//! What goes on for a session without its turn: servers, commands, and what stands in its side. Each computer says its list
//! whole, so nothing is kept here that it did not say.

use std::collections::{HashMap, HashSet};

use nova_model::{Act, Get, Job, JobId, JobState, Kind, Ms, ThingId, Weight};

use crate::places::View;
use crate::{Asked, Desk, PaneId, Reach, Show, command_name};

/// So long one that was stopped can be started again where it stood.
const AGAIN: Ms = 10_000;
/// Less than so many megabytes are not worth a number.
const MUCH: u32 = 200;
/// Nobody asked it for anything for so long: then it is not in use.
const ALONE: Ms = 600_000;
/// Numbers of so long ago say nothing about now.
const OLD: Ms = 120_000;

/// What each job of a computer holds, as it said it last.
#[derive(Default)]
pub(crate) struct Weights {
    at: Ms,
    all: HashMap<JobId, Weight>,
}

/// One that was left behind, for the line in its session.
#[derive(Clone, Debug, PartialEq)]
pub struct LeftBehind {
    pub job: Job,
    pub name: String,
    /// "1.8 GB"
    pub holds: String,
}

/// How much that is, from where on it is worth a number.
pub fn holds(mega: u32) -> Option<String> {
    (mega >= MUCH).then(|| crate::memory(mega as f32 / 1024.0))
}

/// What it is called: the title of its page, else the command itself. Nothing is guessed.
pub fn job_name(it: &Job) -> String {
    let page = it.ports.iter().find_map(|port| port.page.clone().filter(|name| !name.is_empty()));
    page.unwrap_or_else(|| command_name(&it.words))
}

impl Desk {
    /// Somebody looks at what runs. One question at a time, and only to a computer that answers and has something running.
    pub fn ask_weights(&mut self) {
        for h in 0..self.hosts.len() {
            let host = &mut self.hosts[h];
            if self.now - host.weights.at > OLD {
                host.weights.all.clear();
            }
            let runs = host.jobs.iter().any(|it| it.state == JobState::Runs);
            let waits = self.asked.values().any(|(at, asked)| *at == h && matches!(asked, Asked::Holds));
            if runs && !waits && host.reach == Reach::Here && !host.room() {
                self.ask(h, Asked::Holds, Get::Holds);
            }
        }
    }

    /// The numbers move all the time, and only what a person sees of them is news.
    pub(crate) fn heard_weights(&mut self, h: usize, all: Vec<Weight>) {
        let now = self.now;
        let seen = |all: &HashMap<JobId, Weight>| {
            let one = |it: &Weight| (it.job, holds(it.mega), alone(it, now).is_some());
            all.values().map(one).collect::<HashSet<_>>()
        };
        let all: HashMap<_, _> = all.into_iter().map(|it| (it.job, it)).collect();
        let was = std::mem::replace(&mut self.hosts[h].weights, Weights { at: now, all });
        if seen(&was.all) != seen(&self.hosts[h].weights.all) {
            self.show(Show::Tabs);
        }
    }

    /// What the first computer would say, and it is not asked again.
    #[doc(hidden)]
    pub fn pretends_weights(&mut self, all: Vec<Weight>) {
        self.asked.retain(|_, it| !matches!(it, (0, Asked::Holds)));
        // A list that comes in sight asks at once, and what this computer says then would take the place of these. One question
        // that never gets its answer stands in the way of the next.
        self.asked.insert(0, (0, Asked::Holds));
        self.heard_weights(0, all);
    }

    fn weight(&self, it: &Job) -> Option<&Weight> {
        self.hosts[self.host_of(it.thing.0)?].weights.all.get(&it.id).filter(|_| it.state == JobState::Runs)
    }

    /// How much this one holds with all that it started, when that is worth a number.
    pub fn job_holds(&self, it: &Job) -> Option<String> {
        holds(self.weight(it)?.mega)
    }

    /// The megabytes of one that holds much while nobody asks it for anything.
    pub fn left_alone(&self, it: &Job) -> Option<u32> {
        alone(self.weight(it)?, self.now)
    }

    /// It was stopped here a moment ago, and stays where it stood with "Start again".
    pub fn starts_again(&self, it: &Job) -> bool {
        it.state == JobState::Stopped
            && self.jobs_stopped.get(&it.id).is_some_and(|at| at.is_none_or(|at| self.now < at + AGAIN))
    }

    /// When the first of them goes.
    pub fn again_until(&self) -> Option<Ms> {
        self.jobs_stopped.values().flatten().map(|at| at + AGAIN).min()
    }

    pub(crate) fn again_is_over(&mut self) {
        let now = self.now;
        let many = self.jobs_stopped.len();
        self.jobs_stopped.retain(|_, at| at.is_none_or(|at| now < at + AGAIN));
        if self.jobs_stopped.len() != many {
            self.show(Show::Tabs);
        }
    }

    /// What the computer of this session named in it, or in one that helps it: the largest first.
    pub fn left_behind(&self, talk: ThingId) -> Option<LeftBehind> {
        let there = |it: &&Job| {
            let is = it.idle.is_some() && (it.state != JobState::Stopped || self.starts_again(it));
            is && (it.thing == talk || self.works_for(it.thing, talk))
        };
        let hosts = self.hosts.iter().filter(|it| it.reach != Reach::Away);
        let it = hosts.flat_map(|it| &it.jobs).filter(there).max_by_key(|it| (it.idle, std::cmp::Reverse(it.id)))?;
        Some(LeftBehind { name: job_name(it), holds: holds(it.idle?).unwrap_or_default(), job: it.clone() })
    }

    /// It goes on, and its session says nothing more of it.
    pub fn keep_job(&mut self, talk: ThingId, job: JobId) {
        if let Some(it) = self.hosts.iter_mut().flat_map(|it| &mut it.jobs).find(|it| it.id == job) {
            it.idle = None;
            self.show(Show::Tabs);
        }
        self.act(talk.0, Act::KeepJob { thing: talk, job });
    }

    pub(crate) fn heard_jobs(&mut self, h: usize, all: Vec<Job>) {
        for it in &all {
            match (it.state, self.jobs_stopped.get_mut(&it.id)) {
                (JobState::Stopped, Some(at)) => _ = at.get_or_insert(self.now),
                // It is on again, and whoever stops it now may be somebody else.
                (JobState::Runs, Some(Some(_))) => _ = self.jobs_stopped.remove(&it.id),
                _ => {}
            }
        }
        if self.hosts[h].jobs != all {
            self.hosts[h].jobs = all;
            // They stand there while the next line is made, also in the next window.
            self.hosts[h].changed = true;
            self.show(Show::Tabs);
        }
    }

    /// The servers and commands of this session, the servers first, then as they began. A computer that is away says nothing.
    /// While its line is made anew they are what it said last.
    pub fn jobs_of(&self, talk: ThingId) -> Vec<&Job> {
        let host = self.host_of(talk.0).map(|h| &self.hosts[h]).filter(|it| it.reach != Reach::Away);
        let mut all: Vec<_> = host.into_iter().flat_map(|it| &it.jobs).filter(|it| it.thing == talk).collect();
        all.sort_by_key(|it| (it.ports.is_empty(), it.since, it.id));
        all
    }

    /// Those of all sessions that run now or were stopped here a moment ago, as they began: see `jobs_of`.
    pub fn jobs_running(&self) -> Vec<&Job> {
        let here = self.hosts.iter().filter(|it| it.reach != Reach::Away).flat_map(|it| &it.jobs);
        let mut all: Vec<_> = here
            .filter(|it| it.state != JobState::Stopped || self.starts_again(it))
            .filter(|it| self.thing(it.thing).is_some())
            .collect();
        all.sort_by_key(|it| (it.since, it.id));
        all
    }

    /// Ends it with all that it started, or starts it again.
    pub fn turn_job(&mut self, talk: ThingId, job: JobId, on: bool) {
        let since = self.jobs_of(talk).iter().find(|it| !on && it.id == job).map(|it| it.since);
        let act = Act::Job { thing: talk, job, on, since };
        let goes = if on { self.only_now(talk) } else { self.stops_here(talk) };
        if goes && !self.waits_already(talk.0, &act) {
            if on {
                self.jobs_stopped.remove(&job);
            } else {
                self.jobs_stopped.insert(job, None);
            }
            self.act(talk.0, act);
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

fn alone(it: &Weight, now: Ms) -> Option<u32> {
    Some(it.mega).filter(|mega| *mega >= MUCH && now - it.asked >= ALONE)
}
