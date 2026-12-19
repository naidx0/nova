//! Reviewer tests for PR 1114 (ticket 1101): the forwarder reads the CLI into its own queue, so an unread or dropped
//! receiver still frees the slot at Exit; forks are fenced. Isolated limiters only (never global()); the CLI is the
//! review fake (tests/fixtures/fake-bins/fake-claude-rev). No real CLI, account or network.
use seq_providers::{AccountEnv, AgentEvent, Session, SessionSpec};
use sequence_core::agent_slots::AgentSlots;
use sequence_core::threadtools::MAX_DEPTH;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!(
            "fake-claude-rev{}",
            if cfg!(windows) { ".cmd" } else { "" }
        ))
}

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn open_on(slots: &Arc<AgentSlots>, tag: &str) -> (Box<dyn Session>, Home) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let home = std::env::temp_dir().join(format!("rev1114-{tag}-{}-{n}", std::process::id()));
    // Cleared first; `Home` removes it when the test ends.
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let account = AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: home.clone(),
        env: vec![(
            "CLAUDE_CONFIG_DIR".to_string(),
            home.to_string_lossy().into_owned(),
        )]
        .into(),
    };
    let mut spec = SessionSpec::new(fake(), account);
    spec.cwd = home.clone();
    let slot = slots.try_acquire(MAX_DEPTH as u32).expect("a free slot");
    spec.keepalive.push(Arc::new(slot));
    (seq_providers::open(spec).await.unwrap(), Home(home))
}

async fn running_reaches(slots: &AgentSlots, want: usize, bound: Duration) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed() < bound {
        if slots.running() == want {
            return Some(t.elapsed());
        }
        // wait: polling a real CLI's exit through the forwarder
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}

async fn drain_to_exit(s: &mut dyn Session) -> Vec<AgentEvent> {
    let mut seen = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
            .await
            .expect("an event within 30 s");
        let Some(ev) = ev else { break };
        let exit = matches!(ev, AgentEvent::Exit { .. });
        seen.push(ev);
        if exit {
            break;
        }
    }
    seen
}

async fn drain_to_done(s: &mut dyn Session) {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
            .await
            .expect("an event within 30 s")
            .expect("open channel");
        if matches!(ev, AgentEvent::Done { .. }) {
            return;
        }
    }
}

fn texts(evs: &[AgentEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.trim().to_string()),
            _ => None,
        })
        .filter(|t| t.starts_with('t'))
        .collect()
}

/// (1) Unread, well past the old 256 + 256 bound but under the queue cap: the slot frees with the handle alive, and a
/// reader that comes later gets every text in order and the Exit last.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r1_unread_5000_frees_then_reader_gets_all_in_order() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r1").await;
    s.prompt("spam 5000").await.unwrap();
    let took = running_reaches(&slots, 0, Duration::from_secs(20)).await;
    assert!(took.is_some(), "slot freed while nobody reads");
    let evs = drain_to_exit(s.as_mut()).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "Exit last"
    );
    let want: Vec<String> = (0..5000).map(|i| format!("t{i}")).collect();
    assert_eq!(texts(&evs), want, "every text, in order");
    assert_eq!(slots.running(), 0);
}

/// (1) Receiver dropped (replaced the way Slotted itself takes it): the CLI is still read to its Exit, past the cap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r4_dropped_receiver_drains_past_cap_and_frees() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r4").await;
    let rx = std::mem::replace(s.events(), tokio::sync::mpsc::channel(1).1);
    drop(rx);
    s.prompt("spam 30000").await.unwrap();
    let took = running_reaches(&slots, 0, Duration::from_secs(30)).await;
    eprintln!("r4: freed after {took:?}");
    assert!(took.is_some(), "a dropped receiver discards to the Exit");
    let other = slots.try_acquire(MAX_DEPTH as u32).unwrap();
    drop(s);
    // wait: a real CLI; a second release on drop would show within this window
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(slots.running(), 1, "freed once");
    drop(other);
}

/// (5) Handle dropped while the forwarder is parked at the cap: the slot frees, exactly once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r5_drop_at_cap_frees_once() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r5").await;
    s.prompt("spam 30000").await.unwrap();
    // wait: let the forwarder reach its cap
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(slots.running(), 1);
    drop(s);
    let took = running_reaches(&slots, 0, Duration::from_secs(15)).await;
    eprintln!("r5: freed after drop in {took:?}");
    assert!(took.is_some(), "drop frees");
    let other = slots.try_acquire(MAX_DEPTH as u32).unwrap();
    // wait: a second release would show within this window
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(slots.running(), 1, "freed once");
    drop(other);
}

/// (4) The old CLI dies on its own just before a fork, at delays around its Exit's arrival: after the fork the new CLI
/// holds exactly one slot, no stale Exit frees it, and the new CLI's own Exit still frees it (the fence is lifted).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r6_fork_around_old_exit_then_new_exit_frees() {
    for delay in [0u64, 100, 300, 450, 500, 550, 600, 650, 800, 1200] {
        let slots = AgentSlots::new(4);
        let (mut s, _h) = open_on(&slots, "r6").await;
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        s.prompt("die").await.unwrap();
        // wait: put the fork at a chosen point around the old CLI's Exit (TAIL_WAIT is 500 ms)
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let before = slots.running();
        s.fork().await.expect("fork");
        // wait: a stale Exit of the old CLI would arrive within this window
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(
            slots.running(),
            1,
            "delay {delay} (before {before}): the new CLI holds one slot"
        );
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        assert_eq!(slots.running(), 1, "delay {delay}: still one after a turn");
        s.prompt("die").await.unwrap();
        let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
        eprintln!("r6: delay {delay}: before fork {before}, new CLI exit freed after {took:?}");
        assert!(
            took.is_some(),
            "delay {delay}: the new CLI's real Exit frees its slot"
        );
        s.close().await;
    }
}

/// (4) A fork cancelled midway (the caller's future dropped): does the fence stay up and swallow the next real Exit?
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r7_cancelled_fork_then_exit_frees() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r7").await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    let r = tokio::time::timeout(Duration::from_millis(30), s.fork()).await;
    eprintln!(
        "r7: fork under 30 ms timeout -> {:?}",
        r.as_ref().map(|x| x.is_ok())
    );
    // wait: let the new CLI start
    tokio::time::sleep(Duration::from_millis(1000)).await;
    s.prompt("die").await.unwrap();
    let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
    eprintln!("r7: freed after {took:?}, running = {}", slots.running());
    assert!(
        took.is_some(),
        "a CLI that exits after a cancelled fork frees its slot"
    );
    s.close().await;
}
