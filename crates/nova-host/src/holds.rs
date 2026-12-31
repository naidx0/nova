//! What the engine holds in memory. What a day of work took goes back to the system when nobody works any more, once and not by a
//! clock: the allocator keeps what was let go of, and SQLite what it read, and a person sees both in the system's own list.

use crate::{Host, Window, lock};
use nova_model::health::{Held, Weight};
use serde::Serialize;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{task::spawn_blocking, time::timeout};

/// So long nothing more came, as the next message often follows at once.
const CALM: Duration = Duration::from_secs(5);

pub(crate) async fn keep(host: Arc<Host>) {
    let over = host.core().works.over.clone();
    loop {
        over.notified().await;
        while timeout(CALM, over.notified()).await.is_ok() {}
        // Its end tells it once more.
        if !host.core().works.all.is_empty() {
            continue;
        }
        let here = host.clone();
        let gives = move || {
            here.core().store.rests();
            lock(&here.finder).rests();
            nova_first::gives_back();
        };
        // One that breaks is asked again the next time.
        _ = spawn_blocking(gives).await;
    }
}

/// How large the worker of one session is.
pub(crate) static WORKER: AtomicUsize = AtomicUsize::new(0);

/// Counts and keeps nothing.
struct Count(usize);

impl io::Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// So long it is when it is written down. What is large here is words, and those are as long in memory.
fn written(it: &impl Serialize) -> usize {
    let mut count = Count(0);
    // What cannot be written has counted until there.
    _ = serde_json::to_writer(&mut count, it);
    count.0
}

impl Host {
    /// By owner. What nobody names here is `used` without them.
    pub(crate) fn held(&self) -> Held {
        let mut all = vec![];
        let mut add = |what: &str, (many, bytes): (usize, usize)| {
            if many > 0 {
                all.push(Weight { what: what.into(), many: many as u64, bytes: bytes as u64 });
            }
        };
        {
            let core = self.core();
            let mut sqlite = 0;
            for (what, many, bytes) in core.store.holds() {
                add(what, (many, bytes));
                sqlite += if what.starts_with("words") { 0 } else { bytes };
            }
            add("all else of SQLite", (1, nova_store::sqlite_holds().saturating_sub(sqlite)));
            add("sessions with a worker", (core.workers.len(), core.workers.len() * WORKER.load(Relaxed)));
            let window = |it: &Window| {
                size_of::<Window>() + it.open.capacity() * size_of::<nova_model::ThingId>() + it.line.waiting()
            };
            add("windows and phones", (core.windows.len(), core.windows.values().map(window).sum()));
            add("rows as other computers have them", core.told.holds());
            add("what is used of the plans", (core.plans.len(), written(&core.plans)));
        }
        add("programs of agents", nova_agents::holds());
        add("looks at changes", self.changes.shelf.holds());
        add("terminals", self.terminals.holds());
        let models = lock(&self.models);
        add("models of agents", (models.values().map(Vec::len).sum(), written(&*models)));
        drop(models);
        all.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.what.cmp(&b.what)));
        let (used, free) = nova_first::heap().unzip();
        Held { owners: all, used: used.map(|it| it as u64), free: free.map(|it| it as u64) }
    }
}
