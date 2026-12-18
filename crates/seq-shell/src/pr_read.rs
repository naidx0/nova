//! One reader per thread for its pull request. Every read of a thread's request (the minute poll, the panel, the
//! watch, a link found after a turn) asks the thread's reader and waits for a read that began after it asked. The
//! reader alone runs [`Live::read_pr`] for the thread, and applies each answer (the stored state, the watch, its
//! follow-ups, the events) before it begins the next, so two reads of a thread never overlap and an older answer never
//! lands over a newer one. Status and panel asks made while a read is out join the next such read, and each caller gets
//! that read's answer; a turn's link is always a read of its own, in the order asked.
use crate::live::{Guard, Live};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::ops::RangeInclusive;
use std::sync::Arc;
use tokio::sync::oneshot;

/// Called with the thread's id as each read begins; empty in the app (a test makes a read fail here).
pub(crate) type Hook = Box<dyn Fn(i64) + Send + Sync>;

/// A link a turn's reply named and the turn's window, in ms: `Live::find_pr_after_turn`.
pub(crate) type Candidate = (String, RangeInclusive<i64>);

/// What a caller asks the reader for.
pub(crate) enum Ask {
    /// The request's status.
    Status,
    /// Its status and, when it names a request, the review threads and people too.
    Panel,
    /// Link the request a turn's reply named: a read of its own, never joined.
    Discover(Candidate),
}

/// One caller's answer.
pub(crate) struct Done {
    pub(crate) status: Value,
    pub(crate) detail: Value,
}

/// A thread's reader: the asks not yet read, in the order made, and whether its task runs.
#[derive(Default)]
pub(crate) struct Slot {
    asks: VecDeque<(Ask, oneshot::Sender<Done>)>,
    path: OsString,
    running: bool,
}

/// Thread `tid`'s reader task and the asks its read is answering. Built before the task is spawned and dropped with it
/// before it finishes (a panic, a cancel, a task that never ran), it clears the thread's slot first and only then drops
/// the asks, so a caller told unknown that asks again at once starts a fresh reader and never joins this one.
struct Reading {
    live: Arc<Live>,
    tid: i64,
    batch: Vec<(Ask, oneshot::Sender<Done>)>,
    finished: bool,
}

impl Drop for Reading {
    fn drop(&mut self) {
        if !self.finished {
            let slot = self.live.pr_readers.guard().remove(&self.tid);
            drop(slot);
            drop(std::mem::take(&mut self.batch));
        }
    }
}

impl Live {
    /// A read of thread `tid`'s request that began after this call: the thread's reader starts one when none is out,
    /// and an ask made while one is out waits its turn.
    pub(crate) async fn pr_read(&self, tid: i64, ask: Ask, path: OsString) -> Done {
        let (tx, rx) = oneshot::channel();
        let start = {
            let mut readers = self.pr_readers.guard();
            let slot = readers.entry(tid).or_default();
            slot.asks.push_back((ask, tx));
            slot.path = path;
            !std::mem::replace(&mut slot.running, true)
        };
        if start {
            match self.me.upgrade() {
                Some(live) => {
                    let reading = Reading {
                        live,
                        tid,
                        batch: vec![],
                        finished: false,
                    };
                    drop(spawn(Self::pr_reader(reading)));
                }
                None => drop(self.pr_readers.guard().remove(&tid)),
            }
        }
        // A reader that stopped before it answered dropped this ask: unknown, never a guess.
        rx.await.unwrap_or_else(|_| Done {
            status: json!({ "state": "unknown", "why": "Nova stopped reading this pull request. Try again." }),
            detail: Value::Null,
        })
    }

    /// A thread's reader: one read at a time until no ask is left. A turn's link first in line is read alone; else
    /// every status and panel ask waiting shares one read, with the review threads when a panel asked.
    async fn pr_reader(mut reading: Reading) {
        let (live, tid) = (reading.live.clone(), reading.tid);
        loop {
            let (path, link) = {
                let mut readers = live.pr_readers.guard();
                let Some(slot) = readers.get_mut(&tid).filter(|s| !s.asks.is_empty()) else {
                    readers.remove(&tid);
                    reading.finished = true;
                    return;
                };
                let link = match slot.asks.front() {
                    Some((Ask::Discover(c), _)) => Some(c.clone()),
                    _ => None,
                };
                if link.is_some() {
                    reading.batch.extend(slot.asks.pop_front());
                } else {
                    let (plain, links): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut slot.asks)
                        .into_iter()
                        .partition(|(a, _)| !matches!(a, Ask::Discover(_)));
                    (reading.batch, slot.asks) = (plain.into(), links);
                }
                (slot.path.clone(), link)
            };
            if let Some(hook) = &*live.pr_read_hook.guard() {
                hook(tid);
            }
            let detail = reading.batch.iter().any(|(a, _)| matches!(a, Ask::Panel));
            let mut panel = Value::Null;
            let status = live
                .read_pr(tid, path, detail.then_some(&mut panel), link)
                .await;
            for (ask, tx) in std::mem::take(&mut reading.batch) {
                let (status, detail) = (status.clone(), panel.clone());
                let detail = if matches!(ask, Ask::Panel) {
                    detail
                } else {
                    Value::Null
                };
                let _ = tx.send(Done { status, detail });
            }
        }
    }
}

/// `f` on the caller's runtime, else the app's.
fn spawn<F: std::future::Future<Output = ()> + Send + 'static>(
    f: F,
) -> tokio::task::JoinHandle<()> {
    match tokio::runtime::Handle::try_current() {
        Ok(rt) => rt.spawn(f),
        Err(_) => crate::rt::spawn(f),
    }
}
