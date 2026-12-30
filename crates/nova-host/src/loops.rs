//! What the engine does by itself for as long as it runs. One that breaks begins again, and holds up nothing else. What it had
//! in memory is gone then, so each begins with what stands on the disk.

use crate::Host;
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::{Arc, Mutex},
    task::Poll,
    time::Duration,
};
use tokio::time::{sleep, timeout};

/// How long it rests before it begins again, after so many faults. From then on always the last.
const RESTS: [u64; 5] = [0, 1, 5, 30, 300];
/// So many faults without a good time in between are no accident any more.
const MANY: usize = 3;

/// The faults of each, by what the person calls it.
#[derive(Default)]
pub(crate) struct Loops(Mutex<BTreeMap<String, usize>>);

impl Loops {
    /// Those that break again and again.
    pub fn breaks(&self) -> Vec<String> {
        let all = crate::lock(&self.0);
        all.iter().filter(|it| *it.1 >= MANY).map(|it| it.0.clone()).collect()
    }
}

/// Nothing when it broke on the way. Where and why stands in the log already.
pub(crate) async fn whole<T>(work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    std::future::poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(cx))) {
        Ok(polled) => polled.map(Some),
        Err(_) => Poll::Ready(None),
    })
    .await
}

/// What broke on a thread of its own breaks whoever waits for it.
pub(crate) fn joined<T>(done: Result<T, tokio::task::JoinError>) -> Option<T> {
    match done {
        Ok(it) => Some(it),
        Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        Err(_) => None,
    }
}

/// Runs it until it ends by itself.
pub(crate) async fn keeps<F: Future<Output = ()>>(
    host: Arc<Host>,
    name: impl Into<String>,
    begin: impl Fn(Arc<Host>) -> F,
) {
    let (name, mut faults) = (name.into(), 0);
    loop {
        let mut run = pin!(whole(begin(host.clone())));
        let done = match timeout(host.limits.well, &mut run).await {
            Ok(done) => done,
            Err(_) => {
                faults = 0;
                crate::lock(&host.loops.0).remove(&name);
                run.await
            }
        };
        if done.is_some() {
            return;
        }
        let rest = RESTS[faults.min(RESTS.len() - 1)];
        faults += 1;
        crate::lock(&host.loops.0).insert(name.clone(), faults);
        // Not `eprintln`: that breaks when nobody can read it.
        let mut log = std::io::stderr();
        _ = std::io::Write::write_fmt(
            &mut log,
            format_args!("{name}: broke as said above, begins again in {rest} s\n"),
        );
        sleep(Duration::from_secs(rest)).await;
    }
}

/// Where a test breaks one of them: as often as the file `breaks-<name>` says. The first time that one comes here whole
/// after that it leaves `again-<name>`.
#[cfg(feature = "pretend")]
pub(crate) fn point(host: &Host, name: &str) {
    let at = |what: &str| host.folder.join(format!("{what}-{name}"));
    let Ok(left) = std::fs::read_to_string(at("breaks")) else { return };
    match left.trim().parse::<u32>().unwrap_or(0) {
        0 => _ = std::fs::rename(at("breaks"), at("again")),
        left => {
            std::fs::write(at("breaks"), (left - 1).to_string()).expect("its folder is there");
            panic!("a test breaks {name}");
        }
    }
}

#[cfg(not(feature = "pretend"))]
pub(crate) fn point(_: &Host, _: &str) {}

/// As long as the file `holds-<name>` says who this is, a test keeps it here. Then there is `held-<name>`.
#[cfg(feature = "pretend")]
pub(crate) fn held(host: &Host, name: &str, who: impl FnOnce() -> String) {
    let at = |what: &str| host.folder.join(format!("{what}-{name}"));
    if !at("holds").exists() {
        return;
    }
    let who = who();
    // Only this one waits. What it woke right before, like a line to a window, would else wait with it: it stands where no
    // other thread takes it from.
    tokio::task::block_in_place(|| {
        while std::fs::read_to_string(at("holds")).is_ok_and(|it| it == who) {
            _ = std::fs::write(at("held"), "");
            std::thread::sleep(Duration::from_millis(5));
        }
    });
}

#[cfg(not(feature = "pretend"))]
pub(crate) fn held(_: &Host, _: &str, _: impl FnOnce() -> String) {}
