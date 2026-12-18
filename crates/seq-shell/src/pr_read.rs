//! One reader per thread for its pull request. Every read of a thread's request (the minute poll, the panel, the
//! watch, a link found after a turn) asks the thread's reader and waits for a read that began after it asked. The
//! reader alone runs [`Live::read_pr`] for the thread, and applies each answer (the stored state, the watch, its
//! follow-ups, the events) before it begins the next, so two reads of a thread never overlap and an older answer never
//! lands over a newer one. Asks made while a read is out join the next read; each caller gets that read's answer.
use crate::live::{Guard, Live};
use serde_json::{json, Value};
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
    /// Link the request a turn's reply named, when the thread has none.
    Discover(Candidate),
}

/// One caller's answer.
pub(crate) struct Done {
    pub(crate) status: Value,
    pub(crate) detail: Value,
}

/// A thread's reader: the asks the next read must answer, and whether its task runs.
pub(crate) struct Slot {
    asks: Vec<(Ask, oneshot::Sender<Done>)>,
    path: OsString,
    running: bool,
}

/// Thread `tid`'s reader task and the asks its read is answering. Dropped before it finishes (a panic, a cancel), it
/// clears the thread's slot first and only then drops the asks, so a caller told unknown that asks again at once starts
/// a fresh reader and never joins this one.
struct Reading<'a> {
    live: &'a Live,
    tid: i64,
    batch: Vec<(Ask, oneshot::Sender<Done>)>,
    finished: bool,
}

impl Drop for Reading<'_> {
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
    /// and an ask made while one is out joins the next.
    pub(crate) async fn pr_read(&self, tid: i64, ask: Ask, path: OsString) -> Done {
        let (tx, rx) = oneshot::channel();
        let start = {
            let mut readers = self.pr_readers.guard();
            let slot = readers.entry(tid).or_insert_with(|| Slot {
                asks: vec![],
                path: OsString::new(),
                running: false,
            });
            slot.asks.push((ask, tx));
            slot.path = path;
            !std::mem::replace(&mut slot.running, true)
        };
        if start {
            match self.me.upgrade() {
                Some(live) => drop(crate::rt::spawn(live.pr_reader(tid))),
                None => drop(self.pr_readers.guard().remove(&tid)),
            }
        }
        // A reader that stopped before it answered dropped this ask: unknown, never a guess.
        rx.await.unwrap_or_else(|_| Done {
            status: json!({ "state": "unknown", "why": "Nova stopped reading this pull request. Try again." }),
            detail: Value::Null,
        })
    }

    /// Thread `tid`'s reader: one read at a time until no ask is left. Each read answers the asks waiting when it
    /// began, reading what any of them needs: the review threads for a panel, every distinct link in the order asked.
    /// A link is answered with the status when it names the request that linked, else none.
    async fn pr_reader(self: Arc<Self>, tid: i64) {
        let mut reading = Reading {
            live: &self,
            tid,
            batch: vec![],
            finished: false,
        };
        loop {
            let path = {
                let mut readers = self.pr_readers.guard();
                let Some(slot) = readers.get_mut(&tid) else {
                    reading.finished = true;
                    return;
                };
                if slot.asks.is_empty() {
                    readers.remove(&tid);
                    reading.finished = true;
                    return;
                }
                reading.batch = std::mem::take(&mut slot.asks);
                slot.path.clone()
            };
            let asks = &reading.batch;
            let plain = asks.iter().any(|(a, _)| !matches!(a, Ask::Discover(_)));
            let detail = asks.iter().any(|(a, _)| matches!(a, Ask::Panel));
            let mut links: Vec<Candidate> = vec![];
            for (a, _) in asks {
                if let Ask::Discover(c) = a {
                    if !links.contains(c) {
                        links.push(c.clone());
                    }
                }
            }
            if let Some(hook) = &*self.pr_read_hook.guard() {
                hook(tid);
            }
            let mut panel = Value::Null;
            let (status, names) = self
                .read_pr(tid, path, detail.then_some(&mut panel), &links, plain)
                .await;
            for (ask, tx) in std::mem::take(&mut reading.batch) {
                let linked = match &ask {
                    Ask::Discover(c) => {
                        links.iter().position(|l| l == c).and_then(|i| names.get(i)) == Some(&true)
                    }
                    _ => true,
                };
                let done = Done {
                    status: if linked {
                        status.clone()
                    } else {
                        json!({ "state": "none" })
                    },
                    detail: if matches!(ask, Ask::Panel) {
                        panel.clone()
                    } else {
                        Value::Null
                    },
                };
                let _ = tx.send(done);
            }
        }
    }
}
