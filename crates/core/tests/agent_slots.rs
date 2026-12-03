//! Ticket 1054: several chats start fake agent CLIs at once; the machine-wide limiter never lets more than its cap run,
//! and every turn still runs (none is dropped, and a lead waiting on its children does not starve them).
use sequence_core::agent_slots::global;
use sequence_core::groupchat::run_reply_with;
use sequence_core::{AgentEvent, AgentRun, AgentSpec};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::OnceLock;
use std::time::Duration;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// The folder every fake holds on: after its first line it writes a file named by its pid there, then waits until the
/// test writes `go` (`FAKE_AGENT_HOLD`).
static HOLD: OnceLock<PathBuf> = OnceLock::new();

fn spec() -> AgentSpec {
    AgentSpec::new(fake())
        .env("FAKE_AGENT_DELAY", "0.02")
        .env("FAKE_AGENT_HOLD", HOLD.get().unwrap().to_string_lossy())
}

/// Fakes that have started, counted by the files they wrote.
fn started() -> usize {
    std::fs::read_dir(HOLD.get().unwrap())
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name() != "go")
        .count()
}

/// Fake CLIs alive right now, counted from their first event to their exit, and the most at once: measured from
/// outside the limiter.
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn on_event(e: &AgentEvent) {
    match e {
        AgentEvent::Session { .. } => {
            let now = LIVE.fetch_add(1, SeqCst) + 1;
            PEAK.fetch_max(now, SeqCst);
        }
        AgentEvent::Exit { .. } => {
            LIVE.fetch_sub(1, SeqCst);
        }
        _ => {}
    }
}

async fn drain(h: &mut sequence_core::RunHandle) {
    while let Some(e) = h.events.recv().await {
        on_event(&e);
    }
}

/// One fake CLI at `depth` for `thread`, holding its slot until the process has exited.
async fn run_at(thread: i64, depth: u32) {
    let _slot = global().acquire(thread, depth).await;
    let mut h = AgentRun::spawn(&spec()).unwrap();
    drain(&mut h).await;
}

/// A lead whose CLI keeps running while its children (and theirs) run, as a lead awaiting `delegate` does.
async fn lead_tree(thread: i64) {
    let _slot = global().acquire(thread, 0).await;
    let mut lead = AgentRun::spawn(&spec()).unwrap();
    let children = (0..3).map(|c| async move {
        let child = thread * 10 + c;
        let _slot = global().acquire(child, 1).await;
        let mut h = AgentRun::spawn(&spec()).unwrap();
        futures_join(vec![run_at(child * 10, 2), run_at(child * 10 + 1, 2)]).await;
        drain(&mut h).await;
    });
    futures_join(children.collect()).await;
    drain(&mut lead).await;
}

async fn futures_join<F: std::future::Future<Output = ()> + Send + 'static>(fs: Vec<F>) {
    let hs: Vec<_> = fs.into_iter().map(tokio::spawn).collect();
    for h in hs {
        h.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn several_chats_never_run_more_clis_than_the_cap_and_every_turn_runs() {
    let hold = tempfile::tempdir().unwrap();
    HOLD.set(hold.path().to_path_buf()).unwrap();
    let slots = global();
    slots.set_cap(4);
    // Three chats with a full lead tree each (1 + 3 + 6 CLIs) and three group chats of four replies each.
    let mut work: Vec<tokio::task::JoinHandle<usize>> = (1..=3)
        .map(|chat| {
            tokio::spawn(async move {
                lead_tree(chat).await;
                10
            })
        })
        .collect();
    for _ in 0..12 {
        work.push(tokio::spawn(async {
            run_reply_with(&spec(), &on_event)
                .await
                .expect("the fake replies");
            1
        }));
    }
    // Side by side, whatever the runner's speed: no fake can finish while they hold, so the limiter has to start the
    // cap's worth at once before the test lets them go. Counted by the fakes themselves, outside the limiter.
    let held = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let n = started();
            if n >= 4 {
                return n;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the cap's worth of fake CLIs runs at once");
    std::fs::write(hold.path().join("go"), "").unwrap();
    let ran = tokio::time::timeout(Duration::from_secs(120), async {
        let mut ran = 0;
        for w in work {
            ran += w.await.unwrap();
        }
        ran
    })
    .await
    .expect("every turn runs: none is dropped and no tree deadlocks");
    assert_eq!(ran, 3 * 10 + 12, "every CLI ran");
    let peak = PEAK.load(SeqCst);
    assert!(peak <= 4, "{peak} fake CLIs ran at once, over the cap of 4");
    assert_eq!(
        held, 4,
        "the chats ran side by side, never over the cap of 4"
    );
    assert_eq!(LIVE.load(SeqCst), 0);
    assert_eq!(slots.peak(), 4);
    assert_eq!(slots.running(), 0);
    assert!(!slots.has_waiters());
}
