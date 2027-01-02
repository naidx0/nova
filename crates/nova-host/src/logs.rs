//! Reads what the agents' programs wrote down of their own sessions: at once while somebody looks at what was used, and
//! seldom and slowly while nobody does, because some of them delete it after a month. Each file is read once, and then only
//! what came since.

pub(crate) mod prices;
mod read;

use crate::{Host, load, loops};
use nova_model::{
    Ms,
    health::{Logged, QUARTER, Ran},
};
use nova_store::{
    Finder, Keep, Result,
    logs::{Logs, Used},
    now,
};
use read::{Known, Log, read};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{task::spawn_blocking, time::sleep};

/// So long one question reads. Then it says what it has, and a window that still looks asks again.
const READS: Duration = Duration::from_millis(1200);
/// So many files are read at a time while somebody waits, and never more than half of the processors.
const HANDS: usize = 4;
/// What is older than that is on no page.
const OLDEST: Ms = 90 * 24 * 60 * 60_000;
/// Of a processor while nobody looks: with a pause as long after each, and no more than all of them in one time.
const SLICE: Duration = Duration::from_millis(200);
const SLICES: u32 = 10;

impl Host {
    /// Whose home it is, and only in tests that is a folder.
    fn logs_of(self: &Arc<Self>, agent: &str) -> Option<nova_agents::Logs> {
        self.agent_of(agent)?.logs(self.home.as_deref()?)
    }

    /// Everything was read that is there and changed since then.
    fn whole(self: &Arc<Self>, logs: &Logs, since: Ms) -> Result<()> {
        for agent in self.sign_ins() {
            let keeps = self.logs_of(&agent).and_then(|it| it.keeps).map(|days| Ms::from(days) * 24 * 60 * 60_000);
            if let Some(keeps) = keeps.filter(|it| since <= now() - it) {
                logs.whole(&agent, now(), keeps)?;
            }
        }
        Ok(())
    }

    fn logs_since(self: &Arc<Self>, logs: &Logs, since: Ms) -> Result<Vec<Log>> {
        // An engine for a test never looks into what the person has.
        let own = self.home != std::env::home_dir();
        let of = |agent: String| {
            let mut its = self.logs_of(&agent)?;
            for all in [&mut its.folders, &mut its.counted] {
                all.retain(|it| !own || it.starts_with(&self.folder));
            }
            Some((agent, its))
        };
        read::files(logs, self.sign_ins().into_iter().filter_map(of).collect(), since)
    }

    fn had(&self) -> Result<(Finder, Known)> {
        let finder = self.core().store.finder()?;
        let (nova, forks) = (finder.sessions()?, crate::fork::since(&finder)?);
        let known = Known { nova, forks, named: finder.named_since()? };
        Ok((finder, known))
    }

    pub(crate) fn logged(self: &Arc<Self>, since: Ms) -> Result<Logged> {
        let mut asked = crate::lock(&self.logs);
        *asked += 1;
        let mut logs = Logs::open(&self.folder.join("logs.db"))?;
        let began = Instant::now();
        let mut all = self.logs_since(&logs, since)?;
        let size: u64 = all.iter().map(|it| it.size).sum();
        let (finder, mut known) = self.had()?;
        let half = std::thread::available_parallelism().map_or(1, |it| it.get() / 2);
        let left = read(&mut logs, &mut all, &known, began + READS, half.clamp(1, HANDS))?;
        if left == 0 {
            self.whole(&logs, since)?;
            self.all_ends(&finder)?;
            if let Some(old) = logs.old_names(&finder, known.named)? {
                // The store has them, so they stay when what was read is read anew.
                self.write(Keep::Soon, |w| w.add_names(&old))?;
                logs.looked()?;
                known.nova.extend(old);
            }
        }
        logs.knows(&finder, &known.nova)?;
        let price = self.price();
        let Used { elsewhere, gone, unsure, mut last } = logs.used(since, known.named, &price)?;
        for it in finder.spent(since, &|_, _| None)? {
            let Some(thing) = it.thing else { continue };
            let latest = last.entry((it.agent, thing.0.to_string())).or_insert(it.at);
            *latest = it.at.max(*latest);
        }
        let mut sessions = BTreeMap::new();
        for ((agent, _), at) in last {
            *sessions.entry((agent, at - at.rem_euclid(QUARTER))).or_default() += 1;
        }
        let sessions = sessions.into_iter().map(|((agent, at), many)| Ran { agent, at, many }).collect();
        let read = if left == 0 { 100 } else { ((size - left.min(size)) * 100 / size.max(1)).min(99) as u8 };
        Ok(Logged { elsewhere, unsure, gone, read, begins: logs.begins(since)?, sessions })
    }

    /// A file from before `ends` is told of its own.
    pub(crate) fn all_ends(self: &Arc<Self>, finder: &Finder) -> Result<()> {
        let Some(old) = finder.ends_left()? else { return Ok(()) };
        // In parts, so that nobody waits long for the engine.
        for part in old.chunks(2_000) {
            self.write(Keep::Soon, |w| w.add_ends(part))?;
        }
        self.write(Keep::Soon, |w| w.no_ends_left())
    }
}

/// While nobody looks, so that nothing is lost of what a program deletes. It takes a few seconds of one processor in ten
/// minutes at most, with pauses, and none while the person works hard or saves power.
pub(crate) async fn keep(host: Arc<Host>) {
    loop {
        sleep(host.limits.logs).await;
        let mut clock = load::Clock::default();
        clock.since_last();
        sleep(load::FIRST).await;
        if (host.limits.calm)(clock.since_last().map_or(0.0, |it| it.busy)) {
            _ = reads_on(&host).await;
            loops::point(&host, "usage");
        }
    }
}

/// Not much runs, and no power is saved.
pub(crate) fn calm(busy: f32) -> bool {
    busy < 0.5 && !nova_first::saves_power()
}

/// In short steps, so that neither who asks nor the end of the engine waits for it.
async fn reads_on(host: &Arc<Host>) -> Option<()> {
    let of = host.clone();
    let begins = move || {
        let asked = crate::lock(&of.logs);
        let logs = Logs::open(&of.folder.join("logs.db"))?;
        let all = of.logs_since(&logs, now() - OLDEST)?;
        Result::Ok((*asked, logs, all, of.had()?.1))
    };
    let (asked, mut logs, mut all, known) = loops::joined(spawn_blocking(begins).await)?.ok()?;
    let known = Arc::new(known);
    for _ in 0..SLICES {
        let (of, known) = (host.clone(), known.clone());
        let step = move || {
            let asks = crate::lock(&of.logs);
            if *asks != asked {
                // Somebody looks, and reads all of it.
                return Result::Ok((0, logs, all));
            }
            let left = read(&mut logs, &mut all, &known, Instant::now() + SLICE, 1)?;
            if left == 0 {
                of.whole(&logs, now() - OLDEST)?;
            }
            all.retain(|it| it.left() > 0);
            Result::Ok((left, logs, all))
        };
        let left;
        (left, logs, all) = loops::joined(spawn_blocking(step).await)?.ok()?;
        if left == 0 {
            break;
        }
        sleep(SLICE).await;
    }
    Some(())
}
