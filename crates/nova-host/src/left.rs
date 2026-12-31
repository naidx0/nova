//! How much what goes on for a session holds, and which of it was left behind: large, there for hours, and nobody asks it for
//! anything. That is said once in its session. Nothing is ever stopped for it.
//!
//! The system is asked only while somebody looks, and once in ten minutes while something runs for a session.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nova_agents::runs::{self, Ran};
use nova_model::{Job, JobId, Ms, Weight};
use nova_store::Keep;
use tokio::time::Instant;

use crate::{Host, takes::Program};

/// So much and for so long, and the same time nobody asked it for anything: that is worth a line.
const LARGE: u32 = 1_024;
const LONG: Ms = 2 * 3_600_000;
/// From one look for that to the next.
const WATCHES: Ms = 600_000;
/// Who works a hundredth of one core or more was asked for something. In less than a minute a moment of tidying would count.
const WORKS: f32 = 0.01;
const EVEN: Ms = 60_000;
/// So many megabytes more or less are news for the line that stands there.
const OTHER: u32 = 100;
/// Two that ask at once have the same look.
const FRESH: Duration = Duration::from_secs(1);
/// What the person said of one, or somebody used it after it was named: by its job, with its programs.
const SAID: &str = "job-said";

#[derive(Default)]
pub struct Holding {
    programs: Mutex<Option<(Instant, Arc<Vec<Program>>)>>,
    used: Mutex<HashMap<JobId, Used>>,
    watched: Mutex<Option<Ms>>,
}

struct Used {
    asked: Ms,
    /// How long each of its programs had worked by then.
    at: Ms,
    time: HashMap<(u32, u64), Duration>,
}

impl Used {
    fn new(now: Ms) -> Self {
        Self { asked: now, at: now, time: HashMap::new() }
    }

    /// Whether it worked since the last time that this was counted.
    fn works(&mut self, its: &[&Program], now: Ms) -> bool {
        // Somebody set the clock back.
        (self.at, self.asked) = (self.at.min(now), self.asked.min(now));
        let since = now - self.at;
        if since < EVEN {
            return false;
        }
        let was = |it: &Program| self.time.get(&(it.id, it.born)).copied().unwrap_or_default();
        let worked: Duration = its.iter().map(|it| it.time.saturating_sub(was(it))).sum();
        (self.at, self.time) = (now, its.iter().map(|it| ((it.id, it.born), it.time)).collect());
        worked.as_millis() as f32 >= since as f32 * WORKS
    }
}

fn mega(its: &[&Program]) -> u32 {
    u32::try_from(its.iter().map(|it| it.bytes).sum::<u64>() >> 20).unwrap_or(u32::MAX)
}

/// The programs by their numbers.
pub type Programs = HashMap<u32, Program>;

/// How much these hold together.
pub fn sum(all: &Programs, ids: &[u32]) -> u32 {
    mega(&ids.iter().filter_map(|id| all.get(id)).collect::<Vec<_>>())
}

fn known(ran: &Ran) -> Vec<(u32, i64)> {
    ran.all.iter().filter(|it| it.born != 0).map(|it| (it.id, it.born)).collect()
}

impl Host {
    /// All programs with what they hold, as of just now.
    pub fn weighed(&self) -> Programs {
        let mut last = crate::lock(&self.holding.programs);
        let fresh = last.as_ref().filter(|it| it.0.elapsed() < FRESH).map(|it| it.1.clone());
        let all = fresh.unwrap_or_else(|| {
            let all = Arc::new((self.limits.programs)());
            *last = Some((Instant::now(), all.clone()));
            all
        });
        all.iter().map(|it| (it.id, it.clone())).collect()
    }

    /// How much each job holds now, with all that it started. Takes a moment.
    pub fn holds(&self) -> Vec<Weight> {
        let jobs = self.jobs_that_run();
        if jobs.is_empty() {
            return vec![];
        }
        let (all, me, now) = (self.weighed(), std::process::id(), nova_store::now());
        let ids: HashSet<u32> = jobs.iter().flat_map(|it| &it.1.all).map(|it| it.id).chain([me]).collect();
        let lines = runs::lines(&ids);
        let used = &mut *crate::lock(&self.holding.used);
        let one = |(job, ran): &(Job, Ran)| {
            let its: Vec<&Program> = ran.all.iter().filter_map(|it| all.get(&it.id)).collect();
            let used = used.entry(job.id).or_insert_with(|| Used::new(now));
            if used.works(&its, now) || ran.is_used(&lines, me) {
                used.asked = now;
            }
            // Started again it is a new one.
            used.asked = used.asked.max(ran.root.born.min(now));
            Weight { job: job.id, mega: mega(&its), asked: used.asked }
        };
        jobs.iter().map(one).collect()
    }

    /// Names what was left behind. Whoever calls it does so as often as they like.
    pub async fn watches(self: &Arc<Self>) {
        let now = nova_store::now();
        {
            let jobs: HashSet<JobId> = self.jobs_that_run().iter().map(|it| it.0.id).collect();
            let used = &mut *crate::lock(&self.holding.used);
            used.retain(|id, _| jobs.contains(id));
            jobs.iter().for_each(|id| _ = used.entry(*id).or_insert_with(|| Used::new(now)));
            let last = &mut *crate::lock(&self.holding.watched);
            if jobs.is_empty() || last.is_some_and(|at| (0..WATCHES).contains(&(now - at))) {
                return;
            }
            *last = Some(now);
        }
        let host = self.clone();
        _ = tokio::task::spawn_blocking(move || host.names_idle(&host.holds(), now)).await;
    }

    fn names_idle(self: &Arc<Self>, all: &[Weight], now: Ms) {
        self.change_jobs(|jobs, ran| {
            let mut said = self.write(Keep::Soon, |w| w.all_kept::<Vec<(u32, i64)>>(SAID)).unwrap_or_default();
            let mut news = false;
            // The engine before gave it another number.
            let is = |job: &Job, (id, programs): &(uuid::Uuid, Vec<(u32, i64)>)| {
                job.id.0 == *id || ran.get(&job.id).is_some_and(|it| known(it).iter().any(|it| programs.contains(it)))
            };
            let gone: Vec<_> = said.extract_if(.., |it| !jobs.iter().any(|job| is(job, it))).map(|it| it.0).collect();
            let mut over = vec![];
            for job in jobs.iter_mut() {
                let Some(it) = all.iter().find(|it| it.job == job.id && ran.contains_key(&it.job)) else { continue };
                let left = it.mega >= LARGE && now - job.since >= LONG && now - it.asked >= LONG;
                let idle = Some(it.mega).filter(|_| left && !said.iter().any(|it| is(job, it)));
                if job.idle.is_some() && idle.is_none() {
                    over.push((job.id, known(&ran[&job.id])));
                }
                let same = job.idle.zip(idle).is_some_and(|(was, now)| was.abs_diff(now) < OTHER);
                if job.idle != idle && !same {
                    (job.idle, news) = (idle, true);
                }
            }
            if !gone.is_empty() || !over.is_empty() {
                let _ = self.write(Keep::Soon, |w| {
                    gone.iter().try_for_each(|id| w.keep::<Vec<(u32, i64)>>(SAID, *id, None))?;
                    over.iter().try_for_each(|(id, programs)| w.keep(SAID, id.0, Some(programs)))
                });
            }
            news
        });
    }

    /// The person wants it to go on, and is not asked again.
    pub fn keeps_job(self: &Arc<Self>, job: JobId) {
        let host = self.clone();
        tokio::task::spawn_blocking(move || {
            host.change_jobs(|jobs, ran| {
                let programs = ran.get(&job).map(known).unwrap_or_default();
                let _ = host.write(Keep::Disk, |w| w.keep(SAID, job.0, Some(&programs)));
                jobs.iter_mut().find(|it| it.id == job).is_some_and(|it| it.idle.take().is_some())
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(id: u32, seconds: u64) -> Program {
        Program { id, born: 1, time: Duration::from_secs(seconds), ..Program::default() }
    }

    #[test]
    fn who_works_a_hundredth_of_a_core_was_asked_for_something() {
        let mut it = Used::new(0);
        assert!(it.works(&[&program(1, 40)], WATCHES), "it began, and read its model");
        assert!(!it.works(&[&program(1, 41)], WATCHES + EVEN / 2), "half a minute says nothing");
        assert!(!it.works(&[&program(1, 45)], 2 * WATCHES), "five seconds in ten minutes");
        assert!(it.works(&[&program(1, 45), &program(2, 7)], 3 * WATCHES), "one that it started worked for it");
        assert!(!it.works(&[&program(1, 45)], 4 * WATCHES), "and is gone");
        assert!(!it.works(&[&program(1, 45)], 0), "somebody set the clock back");
        assert!(it.works(&[&program(1, 55)], WATCHES), "and it is counted from there");
    }
}
