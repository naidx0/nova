//! Starts or joins Nova's engine and speaks the native window's types (`nova-model`).
//!
//! The window sends `Act`s and reads `Event`s. Everything else happens on a thread of the link's own, so a slow engine
//! or a long chat never holds up a frame.
mod call;
mod chat;
mod desk;
mod engine;
mod turn;
mod view;
mod wire;

pub use nova_model as model;
use nova_model::{Act, Event, Link};
use std::ffi::OsString;
use std::path::PathBuf;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// Which engine to use.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The `seq-bridge` program to start when no engine runs.
    pub engine: PathBuf,
    /// The folder with the person's chats and settings: one engine owns it at a time.
    pub data: PathBuf,
    /// A debug engine runs only in a profile of its own.
    pub profile: Option<PathBuf>,
    /// More environment for an engine started here, such as `SEQUENCE_ATTACHMENTS`.
    pub env: Vec<(OsString, OsString)>,
}

impl Options {
    /// The same places the desktop app uses, with the engine beside this program.
    pub fn from_env() -> Options {
        let path = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let homes = match cfg!(windows) {
            true => ["USERPROFILE", "HOME"],
            false => ["HOME", "USERPROFILE"],
        };
        let home = || homes.iter().find_map(|name| path(name)).unwrap_or_default();
        let profile = path("SEQUENCE_DEBUG_PROFILE");
        let data = path("SEQUENCE_DATA")
            .or_else(|| Some(profile.as_ref()?.join("data")))
            .unwrap_or_else(|| home().join(".sequence"));
        let program = format!("seq-bridge{}", std::env::consts::EXE_SUFFIX);
        Options {
            engine: std::env::current_exe()
                .unwrap_or_default()
                .with_file_name(program),
            data,
            profile,
            env: Vec::new(),
        }
    }
}

/// Opens the link and returns at once. The first event is `Link::Starting`.
///
/// Read with `try_recv` between frames, `blocking_recv` on a thread, or `recv` in any async runtime. Dropping either
/// end closes the link and leaves the engine running, as closing the window does.
pub fn open(options: Options) -> (UnboundedReceiver<Event>, UnboundedSender<Act>) {
    let (out, events) = unbounded_channel();
    let (acts, inbox) = unbounded_channel();
    let failed = out.clone();
    let runs = move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("nova-link")
            .enable_all()
            .build()?;
        runtime.block_on(desk::run(options, inbox, out));
        runtime.shutdown_background();
        std::io::Result::Ok(())
    };
    let cannot = |failed: UnboundedSender<Event>| {
        let _ = failed.send(Event::Link(Link::Lost {
            why: "This computer has no room to start another thread. Close something and open Nova again.".into(),
            retry_in_ms: 0,
        }));
    };
    let inside = failed.clone();
    let started = std::thread::Builder::new()
        .name("nova-link".into())
        .spawn(move || runs().unwrap_or_else(|_| cannot(inside)));
    if started.is_err() {
        cannot(failed);
    }
    (events, acts)
}

/// One call to an engine that runs already, for tests and tools that set up what no `Act` does yet.
#[doc(hidden)]
pub async fn call(
    options: &Options,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    engine::once(options, method, params).await
}

/// The authenticated socket itself, for a test that stands between a window and its engine.
#[doc(hidden)]
pub async fn socket(options: &Options) -> Result<engine::Socket, String> {
    engine::join(options).await
}
