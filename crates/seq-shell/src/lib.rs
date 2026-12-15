//! The app's logic with no window toolkit (crates/seq-guards/tests/no_tauri.rs): the Tauri shell (app/src-tauri) wraps each [`Api`]
//! method in a command, and the GPUI shell calls it directly with typed values. Both hear the app through [`Events`].
// The run engine's process-level tests run on Windows and Linux (as they did in the Tauri shell); on a macOS test build
// their fixtures are unused.
#![cfg_attr(all(test, target_os = "macos"), allow(dead_code))]
use sequence_core::approval::ApprovalHub;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;

pub mod account;
pub mod accounts;
pub mod agents;
pub mod alwayson;
pub mod antigravity_limits;
pub mod bodies;
pub mod browser;
pub mod canvas;
pub mod capture;
pub mod catalog;
pub mod chat;
pub mod check_fix;
pub mod cli_job;
pub mod commands;
pub mod compact;
pub mod computer;
pub mod connectors;
pub mod context_handoff;
pub mod control;
pub mod dm;
pub mod docs;
pub mod dream;
#[cfg(test)]
mod explore;
pub mod facts;
pub mod first_run;
pub mod flows;
pub mod github_app;
pub mod github_import;
pub mod gitwatch;
pub mod gmail_import;
pub mod home;
pub mod instance;
pub mod leave;
pub mod limits_probe;
pub mod live;
pub mod login_pty;
pub mod mcp_import;
pub mod mem_repeats;
pub mod memsources;
pub mod naming;
pub mod new_project;
pub mod node;
pub mod oauth;
pub mod parallax;
pub mod peers;
#[cfg(test)]
mod pilot_morning_tests;
pub mod pr_watch;
pub mod provider_env;
pub mod provider_install;
pub mod provider_status;
pub mod providers;
pub mod receipt;
pub mod routines;
pub mod savelog;
pub mod services;
pub mod sessions;
pub mod settlement;
pub mod sheets;
pub mod sidebar;
pub mod slides;
pub mod subscription;
pub mod team;
pub mod teammates;
pub mod teamrelay;
pub mod thread_sessions;
pub mod through_agents;
pub mod trace;
pub mod turn;
pub mod update;
pub mod usage_people;
pub mod workspaces;

/// Whether this build trusts a run's own relay root (seq-peer's `local-relay-ca`, debug builds only).
pub use seq_peer::LOCAL_RELAY_CA;
pub use sequence_core::witness;
pub use turn::*;

pub type R<T> = Result<T, String>;
pub fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

/// Where the app's events go, by topic (`thread://...`, `clis://...`; docs/CORE-API.md): the Tauri shell sends them to
/// the window, the GPUI shell to its views.
pub trait Events: Send + Sync {
    fn emit(&self, topic: &str, payload: serde_json::Value);

    /// A thread's turn moved to another agent (a limit, a crash): the Tauri shell raises an OS notice while its window
    /// is away.
    fn provider_switched(&self, _thread_id: i64, _from: &str, _to: &str, _reason: &str) {}
}

impl dyn Events {
    /// Emit any payload that serializes, as `AppHandle::emit` took it.
    pub fn send<S: serde::Serialize>(&self, topic: &str, payload: S) -> serde_json::Result<()> {
        Events::emit(self, topic, serde_json::to_value(payload)?);
        Ok(())
    }
}

/// The `thread://archived` payload: the thread, whether it is archived now, and who did it
/// ([`sequence_core::store::ArchiveSource::word`]), so a walk can tell which path archived a thread.
pub fn archived_event(
    thread_id: i64,
    archived: bool,
    source: sequence_core::store::ArchiveSource,
) -> serde_json::Value {
    serde_json::json!({ "thread_id": thread_id, "archived": archived, "source": source.word() })
}

/// Events that go nowhere: tests, and work with no window to tell.
pub struct NoEvents;

impl Events for NoEvents {
    fn emit(&self, _: &str, _: serde_json::Value) {}
}

/// One event as a shell reads it: the topic and the payload.
pub type Event = (String, serde_json::Value);

/// Events for a shell that reads them on its own executor (the GPUI shell's foreground task), in the order they came.
pub struct ChannelEvents(pub async_channel::Sender<Event>);

/// The sink to give [`Api`] and the receiver the shell drains.
pub fn channel_events() -> (Arc<dyn Events>, async_channel::Receiver<Event>) {
    let (tx, rx) = async_channel::unbounded();
    (Arc::new(ChannelEvents(tx)), rx)
}

impl Events for ChannelEvents {
    fn emit(&self, topic: &str, payload: serde_json::Value) {
        let _ = self.0.try_send((topic.to_string(), payload));
    }
}

/// What the commands share: the chat store, the approval hub, the harness socket, the runs in flight, and the events.
pub struct Api {
    pub store: Arc<Mutex<Store>>,
    pub trace_db_path: Option<PathBuf>,
    pub hub: Arc<ApprovalHub>,
    pub socket: PathBuf,
    pub runs: Arc<sequence_core::runs::RunRegistry>,
    pub events: Arc<dyn Events>,
    /// The run engine, set once the shell has started it.
    pub live: std::sync::OnceLock<Arc<live::Live>>,
}

/// The UI's read-only connection per writer store (ticket 1055), keyed by the writer's `Arc`. A registry, not an
/// [`Api`] field, so the many `Api { .. }` literals stay as they are; a dead writer's entry is dropped on the next look.
type UiReaders = Vec<(std::sync::Weak<Mutex<Store>>, Arc<Mutex<Store>>)>;
static UI_READERS: std::sync::LazyLock<Mutex<UiReaders>> = std::sync::LazyLock::new(Mutex::default);

impl Api {
    /// The store the UI's reads take: a read-only WAL connection to the writer's file, so an agent holding the
    /// writer does not stall them. It opens on the first read (at `trace_db_path`, else taking the writer once for its path) and sees every
    /// committed write, so a send is read back at once. A store with no file, or a reader that will not open, reads
    /// through the writer as before. Only plain SELECTs go through it: the connection refuses writes.
    pub fn ui_store(&self) -> Arc<Mutex<Store>> {
        let mine = Arc::as_ptr(&self.store);
        let known = |all: &mut UiReaders| {
            all.retain(|(w, _)| w.strong_count() > 0);
            all.iter()
                .find(|(w, _)| w.as_ptr() == mine)
                .map(|(_, r)| r.clone())
        };
        if let Some(r) = known(&mut UI_READERS.lock().unwrap()) {
            return r;
        }
        // The path the store opened at, kept on the Api: the first read does not take the writer for it (1056).
        let path = match &self.trace_db_path {
            Some(p) => Some(p.to_string_lossy().into_owned()),
            None => self.store.lock().unwrap().db_path(),
        };
        let Some(reader) = path.and_then(|p| Store::open_read_only(p).ok()) else {
            return self.store.clone();
        };
        let mut all = UI_READERS.lock().unwrap();
        if let Some(r) = known(&mut all) {
            return r;
        }
        let reader = Arc::new(Mutex::new(reader));
        all.push((Arc::downgrade(&self.store), reader.clone()));
        reader
    }
}

/// The tokio runtime this crate's work runs on. The Tauri shell hands it to `tauri::async_runtime::set`, so the app
/// has one runtime.
pub mod rt {
    use std::future::Future;
    use std::sync::LazyLock;
    use tokio::runtime::{Handle, Runtime};
    use tokio::task::JoinHandle;

    // The work is IO-bound (streamed turns, timers, sockets): four workers idle-cheaper than one
    // per core (ticket 250, idle working set). Blocking calls go to the blocking pool, unbounded here.
    static RT: LazyLock<Runtime> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("tokio runtime")
    });

    pub fn handle() -> &'static Handle {
        RT.handle()
    }

    pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        RT.spawn(f)
    }

    pub fn spawn_blocking<F, T>(f: F) -> JoinHandle<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        RT.spawn_blocking(f)
    }

    pub fn block_on<F: Future>(f: F) -> F::Output {
        RT.block_on(f)
    }
}

/// The project a setting belongs to: the one the UI names, else the working directory.
pub fn project_key(project: Option<String>) -> String {
    project.filter(|p| !p.is_empty()).unwrap_or_else(|| {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

/// Run disk work off the window's thread and give it five seconds: a network drive or a disk that is asleep must
/// not freeze the window (the work itself cannot be cancelled, only waited for no longer).
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    let job = rt::spawn_blocking(f);
    match tokio::time::timeout(std::time::Duration::from_secs(5), job).await {
        Ok(done) => done.map_err(e)?,
        Err(_) => Err(
            "That took too long. If the folder is on a network drive or a disk that is asleep, try again.".into(),
        ),
    }
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_keeps_a_small_worker_pool_for_idle_cost() {
        assert_eq!(rt::handle().metrics().num_workers(), 4);
    }

    #[test]
    fn blocking_runs_off_the_caller_thread_and_returns_the_work_result() {
        let caller = std::thread::current().id();
        let on = rt::block_on(blocking(|| Ok(std::thread::current().id())));
        assert_ne!(on.unwrap(), caller);
        let err: R<()> = rt::block_on(blocking(|| Err("no disk".into())));
        assert_eq!(err.unwrap_err(), "no disk");
    }

    #[test]
    fn events_reach_the_sink_the_shell_gave() {
        struct Seen(Mutex<Vec<(String, serde_json::Value)>>);
        impl Events for Seen {
            fn emit(&self, topic: &str, payload: serde_json::Value) {
                self.0.lock().unwrap().push((topic.into(), payload));
            }
        }
        let seen = Arc::new(Seen(Mutex::default()));
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: seen.clone(),
            live: Default::default(),
        };
        api.events
            .send(
                "clis://update_available",
                serde_json::json!({"tool": "claude"}),
            )
            .unwrap();
        NoEvents.emit("thread://x", serde_json::Value::Null);
        assert_eq!(
            *seen.0.lock().unwrap(),
            [(
                "clis://update_available".to_string(),
                serde_json::json!({"tool": "claude"})
            )]
        );
    }

    #[test]
    fn a_channel_shell_reads_events_in_order_and_a_closed_one_drops_them() {
        let (events, rx) = channel_events();
        events
            .send("thread://delta", serde_json::json!({"text": "a"}))
            .unwrap();
        events
            .send("thread://done", serde_json::json!({"ok": true}))
            .unwrap();
        let got: Vec<Event> =
            rt::block_on(async { vec![rx.recv().await.unwrap(), rx.recv().await.unwrap()] });
        assert_eq!(
            got,
            [
                ("thread://delta".into(), serde_json::json!({"text": "a"})),
                ("thread://done".into(), serde_json::json!({"ok": true})),
            ]
        );
        assert!(rx.try_recv().is_err());
        drop(rx);
        events
            .send("thread://late", serde_json::Value::Null)
            .unwrap();
    }

    /// An Api on a store file in `dir` (a temp dir), as the app boots one.
    pub(crate) fn file_api(dir: &std::path::Path) -> Api {
        let (hub, _) = ApprovalHub::new(sequence_core::approval::Mode::Ask);
        Api {
            store: Arc::new(Mutex::new(Store::open(dir.join("sequence.db")).unwrap())),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        }
    }

    /// Still-open S6: a provider pointed at a program that answers `--version` saves, runs through it (detection finds
    /// it) and reads back after a restart; one that does not answer, or is not there, saves nothing; blank goes back
    /// to PATH.
    #[cfg(unix)]
    #[test]
    fn a_provider_program_is_checked_saved_and_used() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let api = file_api(dir.path());
        let script = |name: &str, body: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_string_lossy().into_owned()
        };
        let good = script("claude-nightly", "echo '2.1.7 (Claude Code)'");
        let mute = script("claude-broken", "exit 3");
        let found = || {
            seq_clis::detect()
                .into_iter()
                .find(|d| d.kind == "claude")
                .map(|d| d.path.to_string_lossy().into_owned())
        };

        assert_eq!(
            // The gate's own load must not decide this: the good program gets a minute to answer (#2135 follow-up).
            api.provider_program_set_within(
                "claude".into(),
                Some(good.clone()),
                std::time::Duration::from_secs(60)
            )
            .unwrap()
            .as_deref(),
            Some("2.1.7")
        );
        assert_eq!(
            api.provider_program("claude".into()).unwrap(),
            Some(good.clone()),
            "saved"
        );
        assert_eq!(found(), Some(good.clone()), "and turns run through it");

        let err = api
            .provider_program_set("claude".into(), Some(mute))
            .unwrap_err();
        assert!(err.contains("did not answer --version"), "{err}");
        assert!(api
            .provider_program_set("claude".into(), Some("/no/such/claude".into()))
            .unwrap_err()
            .starts_with("No program at"));
        assert!(
            api.provider_program_set("nobody".into(), Some(good.clone()))
                .is_err(),
            "an unknown provider"
        );
        assert_eq!(
            api.provider_program("claude".into()).unwrap(),
            Some(good.clone()),
            "a refused path keeps the last good one"
        );

        // A restart reads it back from the store.
        sequence_core::detect::set_program("claude", None);
        commands::load_program_paths(&api.store.lock().unwrap());
        assert_eq!(found(), Some(good), "loaded at boot");

        assert_eq!(
            api.provider_program_set("claude".into(), Some("  ".into()))
                .unwrap(),
            None
        );
        assert_eq!(
            api.provider_program("claude".into()).unwrap(),
            None,
            "blank clears it"
        );
        assert_eq!(
            sequence_core::detect::program("claude"),
            None,
            "back to PATH"
        );
    }

    /// Ticket 1055: an agent holding the writer (a turn mid-insert, a long assembly) does not stall the UI's reads.
    #[test]
    fn ui_reads_complete_while_the_writer_lock_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let api = Arc::new(file_api(dir.path()));
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("hi", "claude", None)
            .unwrap();
        api.store
            .lock()
            .unwrap()
            .add_message(t, "user", "text", "hello")
            .unwrap();
        assert_eq!(api.list_threads().unwrap().len(), 1);
        let writer = api.store.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let ui = api.clone();
        std::thread::spawn(move || {
            let threads = ui.list_threads().map(|v| v.len());
            let msgs = ui.thread_messages(t, None, None).map(|v| v.len());
            let layout = ui.sidebar_layout_get(None, "me".into()).is_ok();
            let _ = tx.send((threads, msgs, layout));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(3));
        drop(writer);
        assert_eq!(
            got,
            Ok((Ok(1), Ok(1), true)),
            "a UI read waited on the writer"
        );
    }

    /// The UI's read connection sees a send as soon as the writer returns, and refuses writes of its own.
    #[test]
    fn a_sent_message_is_read_back_at_once_and_the_ui_reader_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let api = file_api(dir.path());
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("hi", "claude", None)
            .unwrap();
        assert!(api.thread_messages(t, None, None).unwrap().is_empty());
        for n in 0..3 {
            api.store
                .lock()
                .unwrap()
                .add_message(t, "user", "text", &format!("m{n}"))
                .unwrap();
            let read = api.thread_messages(t, None, None).unwrap();
            assert_eq!(
                read.last().map(|m| m.body.as_str()),
                Some(format!("m{n}").as_str())
            );
        }
        let reader = Store::open_read_only(dir.path().join("sequence.db")).unwrap();
        assert!(reader.add_message(t, "user", "text", "x").is_err());
    }
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
