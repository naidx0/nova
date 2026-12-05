//! The boundary around one run's task. A panic in it ends that run: one line in its thread
//! ([`sequence_core::crash::RUN_STOPPED`]), the thread failed and settled, its Stop handle and end callback released.
//! The panic's one record in the crash file names the run ([`unit`]). The app and the other runs go on (the app's
//! release build unwinds for this, native/Cargo.toml).
use crate::turn::Emit;
use seq_providers::failover::Outcome;
use sequence_core::crash::RUN_STOPPED;
use sequence_core::Store;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

pub(crate) type OnEnd = Box<dyn FnOnce(Option<Outcome>) + Send>;

/// A run's end callback, called once: by the run when it finishes, or by the boundary when it crashed.
#[derive(Clone)]
pub(crate) struct End(Arc<Mutex<Option<OnEnd>>>);

impl End {
    pub(crate) fn new(on_end: Option<OnEnd>) -> Self {
        Self(Arc::new(Mutex::new(on_end)))
    }

    pub(crate) fn call(&self, outcome: Option<Outcome>) {
        let once = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(f) = once {
            f(outcome);
        }
    }
}

/// Held by a task that works beside a run (its event pump): dropped by a panic, it opens the locks the panic poisoned
/// at once, before the run's own task can trip on them.
pub(crate) struct HealOnPanic(pub(crate) Arc<crate::live::Live>);

impl Drop for HealOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.heal();
        }
    }
}

/// The run a task carries: what a crash in it records and releases.
pub(crate) struct RunScope {
    pub(crate) store: Arc<Mutex<Store>>,
    pub(crate) runs: Arc<sequence_core::runs::RunRegistry>,
    pub(crate) live: Option<Arc<crate::live::Live>>,
    pub(crate) run_id: String,
    pub(crate) thread_id: i64,
    pub(crate) agent: String,
    pub(crate) project: Option<String>,
    pub(crate) emit: Emit,
    pub(crate) end: End,
}

/// How a run is named in the crash record of a panic inside it.
pub(crate) fn unit(run_id: &str, thread_id: i64, agent: &str) -> String {
    format!("run {run_id} on thread {thread_id} ({agent})")
}

/// Runs `run` as its own task. A panic in it ends the run as a crash; a run aborted on purpose ends as it always did.
pub(crate) fn run(scope: RunScope, run: impl Future<Output = ()> + Send + 'static) {
    let named = unit(&scope.run_id, scope.thread_id, &scope.agent);
    let job = crate::rt::spawn(sequence_core::crash::within(named, run));
    crate::rt::spawn(async move {
        if matches!(job.await, Err(error) if error.is_panic()) {
            crashed(scope).await;
        }
    });
}

async fn crashed(scope: RunScope) {
    scope.store.clear_poison();
    if let Some(live) = &scope.live {
        live.heal();
    }
    // The window's sink may be what panicked: it is told, but a sink that panics again is not called after that, and
    // the lock it held is opened again for the records below.
    let (sink, store) = (scope.emit.clone(), scope.store.clone());
    let broken = std::sync::atomic::AtomicBool::new(false);
    let emit: Emit = Arc::new(move |ev| {
        if broken.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(ev))).unwrap_or_else(|_| {
            broken.store(true, std::sync::atomic::Ordering::SeqCst);
            store.clear_poison();
            false
        })
    });
    let (failure, notice) = crate::turn::finalize_failure(
        scope.store.clone(),
        scope.thread_id,
        &scope.run_id,
        &scope.agent,
        scope.project.clone(),
        RUN_STOPPED.into(),
        &emit,
    )
    .await;
    if let Some(live) = &scope.live {
        let _ = live.events.send("thread://settlement", &notice);
    }
    crate::teammates::unbind_run(&scope.run_id);
    scope.runs.finish(&scope.run_id);
    scope.end.call(Some(Outcome::Failed(failure)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::{start_turn_with_run_id, Turn};
    use crate::Api;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::AgentEvent;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(30);

    /// One crash folder for this test process, with the app's panic hook writing to it (both are process-wide); each test
    /// finds its own run in it.
    fn crash_dir() -> std::path::PathBuf {
        static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let d =
                std::env::temp_dir().join(format!("seq-supervise-crash-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::env::set_var("NOVA_CRASH_DIR", &d);
            sequence_core::crash::install("test");
            d
        })
        .clone()
    }

    fn api(dir: &std::path::Path) -> Api {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: dir.join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: std::sync::OnceLock::new(),
        }
    }

    fn turn(thread_id: i64, agent: &str, folder: &str) -> Turn {
        Turn {
            thread_id,
            prompt: "ship it".into(),
            agent: agent.into(),
            mode: Mode::Skip,
            model: None,
            effort: None,
            project: Some(folder.into()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        }
    }

    type Ended = Arc<Mutex<Option<Option<Outcome>>>>;

    fn on_end() -> (Ended, OnEnd) {
        let ended: Ended = Arc::default();
        let e = ended.clone();
        (ended, Box::new(move |o| *e.lock().unwrap() = Some(o)))
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        let start = std::time::Instant::now();
        while !done() {
            assert!(start.elapsed() < WAIT, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A run whose task panics while it holds the store's lock ends with the one line, its thread failed, its Stop handle
    /// and end callback released and a crash record naming it. The store still opens and the next run, on another
    /// thread, finishes. Here the run's own task panics (the stand-in agent's run reads its events and hands them on).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_run_that_panics_ends_that_run_and_the_next_run_finishes() {
        let dir = std::env::temp_dir().join(format!("seq-supervise-run-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        a_crash_then_the_next_run(
            &api(&dir),
            "fakecrash",
            &dir.join("project"),
            "stand-in",
            true,
        )
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same on a chat turn with the agent's session (the fake Claude): the task that stores the turn's events panics,
    /// and the turn's task ends as a crash rather than as a failure with the panic's raw text.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_chat_turn_whose_events_panic_ends_that_turn_and_the_next_turn_finishes() {
        chat_crash("chat", false).await;
    }

    /// A chat turn whose events panic while holding the store's lock: the turn's own task, waiting on that lock, may
    /// trip on it too. That ends the same turn, and leaves no lock the next turn needs poisoned.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_chat_turn_that_panics_holding_the_store_leaves_the_next_turn_working() {
        chat_crash("chat-held", true).await;
    }

    async fn chat_crash(tag: &str, hold_store: bool) {
        let dir = std::env::temp_dir().join(format!("seq-supervise-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let app = api(&dir);
        let claude = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let found = vec![sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: claude,
        }];
        let live = crate::live::Live::new_in(
            app.store.clone(),
            app.hub.clone(),
            app.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(move || found.clone()),
        );
        assert!(app.live.set(live.clone()).is_ok());
        a_crash_then_the_next_run(&app, "claude", &dir.join("project"), tag, hold_store).await;
        live.close_sessions();
        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn a_crash_then_the_next_run(
        app: &Api,
        agent: &str,
        folder: &std::path::Path,
        tag: &str,
        hold_store: bool,
    ) {
        let crash = crash_dir();
        let folder = folder.to_string_lossy().into_owned();
        let (crashing, next) = {
            let s = app.store.lock().unwrap();
            let mk = |t| {
                s.create_thread_as(t, agent, None, "chat", Some(&folder))
                    .unwrap()
            };
            (mk("Crashing"), mk("Next"))
        };
        let store = app.store.clone();
        let planted: Emit = Arc::new(move |_| {
            let _held = hold_store.then(|| store.lock().unwrap());
            panic!("planted: a run's own code panics");
        });
        let (ended, end) = on_end();
        let run_id = format!("run-crash-{tag}-{}", std::process::id());
        start_turn_with_run_id(
            app,
            turn(crashing, agent, &folder),
            planted,
            Some(end),
            run_id.clone(),
        )
        .await
        .unwrap();
        until("the crashed run to end", || ended.lock().unwrap().is_some()).await;
        assert!(
            matches!(&*ended.lock().unwrap(), Some(Some(Outcome::Failed(f))) if f == RUN_STOPPED),
            "{:?}",
            ended.lock().unwrap()
        );
        assert!(app.store.lock().is_ok(), "the store's lock is open again");
        assert!(!app.runs.stop_run(&run_id), "its Stop handle is released");
        {
            let s = app.store.lock().unwrap();
            assert_eq!(s.thread(crashing).unwrap().unwrap().status, "failed");
            let rows = s.run_proof_snapshot(&run_id, crashing).unwrap().messages;
            assert_eq!(
                rows.iter()
                    .filter(|m| m.kind == "error" && m.body.contains(RUN_STOPPED))
                    .count(),
                1,
                "one line in its thread"
            );
        }
        let log = std::fs::read_to_string(crash.join("crash.log")).unwrap();
        let named = format!("unit: {}\n", unit(&run_id, crashing, agent));
        let records: Vec<&str> = log.split("---\n").filter(|r| r.contains(&run_id)).collect();
        if hold_store && agent == "claude" {
            // The turn's own task may trip on the lock the pump poisoned: a second panic, a second record.
            assert!(!records.is_empty(), "{log}");
        } else {
            assert_eq!(records.len(), 1, "one panic, one record: {log}");
        }
        assert!(records[0].contains(&named) && records[0].contains("message: planted"));
        assert!(records[0].contains("backtrace:"));

        let done: Arc<Mutex<Option<String>>> = Arc::default();
        let d = done.clone();
        let emit: Emit = Arc::new(move |e| {
            if let AgentEvent::Done { summary } = e {
                *d.lock().unwrap() = Some(summary);
            }
            true
        });
        let (next_ended, end) = on_end();
        let next_run = format!("run-next-{tag}-{}", std::process::id());
        start_turn_with_run_id(app, turn(next, agent, &folder), emit, Some(end), next_run)
            .await
            .unwrap();
        until("the next run to end", || {
            next_ended.lock().unwrap().is_some()
        })
        .await;
        assert!(done.lock().unwrap().is_some(), "the next run finished");
        assert_ne!(
            app.store
                .lock()
                .unwrap()
                .thread(next)
                .unwrap()
                .unwrap()
                .status,
            "failed"
        );
    }

    /// A run's guard dropped by the panic opens the store's lock before it revokes the run: unwrapping the poisoned lock
    /// there would be a second panic, which aborts the whole process even in an unwinding build.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_run_guard_dropped_by_a_panic_does_not_panic_again() {
        let dir = std::env::temp_dir().join(format!("seq-supervise-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = api(&dir);
        let live = crate::live::Live::new_in(
            app.store.clone(),
            app.hub.clone(),
            app.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let l = live.clone();
        let job = tokio::spawn(async move {
            let _guard = l.run_guard("run-guarded");
            let _held = l.store.lock().unwrap();
            panic!("planted: a panic while the store is held");
        });
        assert!(job.await.unwrap_err().is_panic());
        assert!(
            live.store.lock().is_ok(),
            "the guard opened the store again"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The task that stores a run's events opens the store's lock itself when it panics holding it: the run's own task
    /// and the window, waiting on that lock, would otherwise trip on it until the run's end healed it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_pump_that_panics_holding_the_store_opens_it_at_once() {
        let dir = std::env::temp_dir().join(format!("seq-supervise-pump-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = api(&dir);
        let live = crate::live::Live::new_in(
            app.store.clone(),
            app.hub.clone(),
            app.runs.clone(),
            dir.join("approvals.sock"),
            dir.join("seqd"),
            Arc::new(crate::NoEvents),
            dir.join("data"),
            dir.join("home"),
            Box::new(Vec::new),
        );
        let thread = app
            .store
            .lock()
            .unwrap()
            .create_thread("Pumped", "claude", None)
            .unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let store = app.store.clone();
        let pumped = live.pump(
            thread,
            "claude".into(),
            rx,
            move |_| {
                let _held = store.lock().unwrap();
                panic!("planted: the event sink panics");
            },
            |_| {},
        );
        tx.send(AgentEvent::Text { delta: "hi".into() })
            .await
            .unwrap();
        assert!(pumped.await.unwrap_err().is_panic());
        assert!(app.store.lock().is_ok(), "the pump opened the store again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `Live::heal` opens every lock `Live` owns: the field list comes from the struct itself, so a new map is not missed.
    #[test]
    fn heal_opens_every_lock_live_owns() {
        let src = include_str!("live.rs");
        assert_eq!(unhealed(src), Vec::<String>::new());
        // Control: a struct with a lock heal does not name is caught.
        let planted = src.replacen(
            "pub struct Live {",
            "pub struct Live {\n    extra: Mutex<u8>,",
            1,
        );
        assert_eq!(unhealed(&planted), vec!["extra".to_string()]);
    }

    fn unhealed(src: &str) -> Vec<String> {
        let body = |from: &str, to: &str| {
            let start = src.find(from).expect(from) + from.len();
            &src[start..start + src[start..].find(to).expect(to)]
        };
        let fields = body("pub struct Live {", "\n}");
        let heal = body("pub(crate) fn heal(&self) {", "\n    }");
        fields
            .lines()
            .filter_map(|l| {
                let (name, ty) = l.trim().split_once(": ")?;
                let name = name.trim_start_matches("pub ");
                (ty.starts_with("Mutex<") || ty.starts_with("Arc<Mutex<")).then(|| name.to_string())
            })
            .filter(|name| !heal.contains(&format!("self.{name}.clear_poison()")))
            .collect()
    }
}
