//! One reader per thread for its pull request. Every read of a thread's request (the minute poll, the panel, the
//! watch, a link found after a turn) asks the thread's reader and waits for a read that began after it asked. The
//! reader alone calls GitHub for the thread's request and applies each answer (the stored state, the watch, its
//! follow-ups, the events) before it begins the next, so two reads of a thread never overlap and an older answer can
//! never land over a newer one. Requests made while a read is out share the next read.
use crate::live::{Guard, Live};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Called with the thread's id as each read begins; empty in the app (a test makes a read fail here).
pub(crate) type Hook = Box<dyn Fn(i64) + Send + Sync>;

/// What a caller asks the reader for.
pub(crate) enum Ask {
    /// The request's status.
    Status,
    /// Its status and, when it names a request, the review threads and people too.
    Panel,
    /// Link the request a turn's reply named, when the thread has none (`Live::find_pr_after_turn`).
    Discover(String, RangeInclusive<i64>),
}

/// One read's answer, for every request numbered up to `covers`: each was made before the read began.
#[derive(Clone, Default)]
pub(crate) struct Done {
    covers: u64,
    pub(crate) status: Value,
    pub(crate) detail: Value,
}

/// A thread's reader: how many requests were made, what the next read must cover, and whether its task runs.
pub(crate) struct Slot {
    asked: u64,
    plain: bool,
    detail: bool,
    discover: Option<(String, RangeInclusive<i64>)>,
    path: OsString,
    running: bool,
    done: tokio::sync::watch::Sender<Done>,
}

/// The reader task of thread `.1` is running; dropped before it finishes (a panic, a cancel), it lets the next request
/// start a fresh reader.
struct Reading<'a>(&'a Live, i64, bool);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        if !self.2 {
            self.0.pr_reader_lost(self.1);
        }
    }
}

impl Live {
    /// A read of thread `tid`'s request that began after this call: the thread's reader starts one when none is out,
    /// and a request made while one is out waits for the next.
    pub(crate) async fn pr_read(&self, tid: i64, ask: Ask, path: OsString) -> Done {
        let (mine, mut rx, start) = {
            let mut readers = self.pr_readers.guard();
            let slot = readers.entry(tid).or_insert_with(|| Slot {
                asked: 0,
                plain: false,
                detail: false,
                discover: None,
                path: OsString::new(),
                running: false,
                done: tokio::sync::watch::channel(Done::default()).0,
            });
            slot.asked += 1;
            match ask {
                Ask::Status => slot.plain = true,
                Ask::Panel => (slot.plain, slot.detail) = (true, true),
                Ask::Discover(reply, turn) => slot.discover = Some((reply, turn)),
            }
            slot.path = path;
            let start = !std::mem::replace(&mut slot.running, true);
            (slot.asked, slot.done.subscribe(), start)
        };
        if start {
            match self.me.upgrade() {
                Some(live) => drop(crate::rt::spawn(live.pr_reader(tid))),
                None => self.pr_reader_lost(tid),
            }
        }
        loop {
            {
                let done = rx.borrow_and_update();
                if done.covers >= mine {
                    return done.clone();
                }
            }
            if rx.changed().await.is_err() {
                return Done {
                    covers: mine,
                    status: lost(),
                    detail: Value::Null,
                };
            }
        }
    }

    /// Thread `tid`'s reader: one read at a time until every request made is answered.
    async fn pr_reader(self: Arc<Self>, tid: i64) {
        let mut reading = Reading(&self, tid, false);
        loop {
            let (upto, plain, detail, discover, path) = {
                let mut readers = self.pr_readers.guard();
                let Some(slot) = readers.get_mut(&tid) else {
                    reading.2 = true;
                    return;
                };
                if slot.done.borrow().covers >= slot.asked {
                    readers.remove(&tid);
                    reading.2 = true;
                    return;
                }
                (
                    slot.asked,
                    std::mem::take(&mut slot.plain),
                    std::mem::take(&mut slot.detail),
                    slot.discover.take(),
                    slot.path.clone(),
                )
            };
            if let Some(hook) = &*self.pr_read_hook.guard() {
                hook(tid);
            }
            let mut panel = Value::Null;
            let status = self
                .read_pr(tid, path, detail.then_some(&mut panel), discover, plain)
                .await;
            if let Some(slot) = self.pr_readers.guard().get(&tid) {
                slot.done.send_replace(Done {
                    covers: upto,
                    status,
                    detail: panel,
                });
            }
        }
    }

    /// Thread `tid`'s reader stopped before it answered: everyone waiting hears unknown, and the next request starts a
    /// fresh reader.
    fn pr_reader_lost(&self, tid: i64) {
        if let Some(slot) = self.pr_readers.guard().remove(&tid) {
            let covers = slot.asked;
            slot.done.send_replace(Done {
                covers,
                status: lost(),
                detail: Value::Null,
            });
        }
    }
}

fn lost() -> Value {
    json!({ "state": "unknown", "why": "Nova stopped reading this pull request. Try again." })
}
