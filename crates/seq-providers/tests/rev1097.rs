//! Reviewer tests for PR 1097 (ticket 1091): a slot frees when its agent CLI exits. Isolated limiters only (never
//! global()); the CLI is a review fake (tests/fixtures/fake-bins/fake-claude-rev). No real CLI, account or network.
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
    open_at(slots, tag, MAX_DEPTH as u32).await
}

async fn open_at(slots: &Arc<AgentSlots>, tag: &str, depth: u32) -> (Box<dyn Session>, Home) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let home = std::env::temp_dir().join(format!("rev1097-{tag}-{}-{n}", std::process::id()));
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
    let slot = slots.try_acquire(depth).expect("a free slot");
    spec.keepalive.push(Arc::new(slot));
    (seq_providers::open(spec).await.unwrap(), Home(home))
}

/// Poll `running()` until it equals `want` or `bound` passes; the time it took, or None.
async fn running_reaches(slots: &AgentSlots, want: usize, bound: Duration) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed() < bound {
        if slots.running() == want {
            return Some(t.elapsed());
        }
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

/// (a) small: the caller never reads; the CLI exits after a few events. The slot frees with the handle alive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_unread_small_exit_frees_the_slot() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "a-small").await;
    s.prompt("spam 10").await.unwrap();
    let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
    eprintln!("a_small: freed after {took:?}");
    assert!(took.is_some(), "slot freed while the handle lives");
    drop(s);
    assert_eq!(slots.running(), 0);
}

/// (c) dropped before exit: running returns to 0 once, never below (a second slot is counted right).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn c_drop_before_exit_frees_once() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "c").await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    assert_eq!(slots.running(), 1);
    drop(s);
    let sync_after_drop = slots.running();
    let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
    eprintln!("c: running right after drop = {sync_after_drop}, reached 0 after {took:?}");
    assert!(took.is_some(), "frees after drop");
    let other = slots.try_acquire(MAX_DEPTH as u32).unwrap();
    // wait: a real CLI; a second release on drop would show within this window
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        slots.running(),
        1,
        "no second release of the dropped session's slot"
    );
    drop(other);
    assert_eq!(slots.running(), 0);
}

/// (c') close() then drop: same, and the drop path after an Exit does not double free.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn c_exit_then_drop_frees_once() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "c2").await;
    s.prompt("die").await.unwrap();
    drain_to_exit(s.as_mut()).await;
    assert!(running_reaches(&slots, 0, Duration::from_secs(5))
        .await
        .is_some());
    let other = slots.try_acquire(MAX_DEPTH as u32).unwrap();
    s.close().await;
    drop(s);
    // wait: a real CLI; a second release on drop would show within this window
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(slots.running(), 1, "the drop after the Exit frees nothing");
    drop(other);
}

/// (d) the forwarder keeps every event, in order, and the Exit reaches the caller last.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn d_forwarder_keeps_order_and_exit() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "d").await;
    s.prompt("spam 700").await.unwrap();
    let evs = drain_to_exit(s.as_mut()).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "Exit reaches the caller"
    );
    let texts: Vec<String> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.trim().to_string()),
            _ => None,
        })
        .filter(|t| t.starts_with('t'))
        .collect();
    let want: Vec<String> = (0..700).map(|i| format!("t{i}")).collect();
    assert_eq!(texts, want, "every text, in order");
    assert_eq!(slots.running(), 0);
}

/// (e) fork after the CLI exited: the fork starts a new CLI. Is it counted?
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e_fork_after_exit_runs_uncounted() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "e").await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    s.prompt("die").await.unwrap();
    drain_to_exit(s.as_mut()).await;
    assert!(running_reaches(&slots, 0, Duration::from_secs(5))
        .await
        .is_some());
    let fork = s.fork().await;
    eprintln!("e: fork -> {fork:?}, running = {}", slots.running());
    if fork.is_ok() {
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        assert_eq!(slots.running(), 1, "a live forked CLI holds no slot");
    }
    s.close().await;
}

#[tokio::test]
async fn fork_of_a_dead_root_waits_and_preserves_the_grandchild_slot() {
    let slots = AgentSlots::new(4);
    let (mut s, _home) = open_at(&slots, "root", 0).await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    s.prompt("die").await.unwrap();
    drain_to_exit(s.as_mut()).await;
    assert_eq!(slots.running(), 0);

    let root = slots.try_acquire(0).unwrap();
    let blocker = slots.try_acquire(0).unwrap();
    let child = slots.try_acquire(1).unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        let fork = s.fork();
        tokio::pin!(fork);
        tokio::select! {
            result = &mut fork => panic!("third root bypassed the reserve: {result:?}"),
            _ = async { while !slots.has_waiters() { tokio::task::yield_now().await; } } => {}
        }
        assert_eq!(slots.running(), 3);
        drop(blocker);
        fork.await.unwrap();
    })
    .await
    .expect("the fork resumes when a root leaves");
    assert!(!slots.has_waiters());
    assert_eq!(slots.running(), 3);
    assert!(
        slots.try_acquire(1).is_none(),
        "two roots and two children would block grandchildren"
    );
    let grandchild = slots.try_acquire(2).unwrap();
    assert!(slots.try_acquire(2).is_none());
    assert_eq!(slots.peak(), 4);

    s.prompt("die").await.unwrap();
    drain_to_exit(s.as_mut()).await;
    assert_eq!(slots.running(), 3);
    s.close().await;
    drop(s);
    drop((root, child, grandchild));
    assert_eq!(slots.running(), 0);
}

/// (f) fork of a live session: the old CLI's reader must not send an Exit that frees the slot the fork still needs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn f_fork_of_a_live_session_keeps_its_slot() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "f").await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    let mut exits = 0;
    for i in 0..15 {
        s.fork().await.unwrap();
        s.prompt("hi").await.unwrap();
        loop {
            let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
                .await
                .unwrap()
                .unwrap();
            match ev {
                AgentEvent::Exit { .. } => exits += 1,
                AgentEvent::Done { .. } => break,
                _ => {}
            }
        }
        if slots.running() == 0 {
            eprintln!("f: slot released by fork {i}");
            break;
        }
    }
    // wait: a real killed CLI's reader; a stray Exit would arrive within this window
    tokio::time::sleep(Duration::from_millis(1500)).await;
    while let Ok(ev) = s.events().try_recv() {
        if matches!(ev, AgentEvent::Exit { .. }) {
            exits += 1;
        }
    }
    eprintln!(
        "f: spurious exits seen = {exits}, running = {}",
        slots.running()
    );
    assert_eq!(
        slots.running(),
        1,
        "the live forked CLI still holds its slot"
    );
    s.close().await;
}

/// (g) how often a fork of a live session leaks the old CLI's Exit to the caller (the gen guard in claude.rs races the
/// kill); run on the base too, where no slot hangs on it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g_fork_spurious_exit_count() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "g").await;
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    let mut exits = 0;
    for _ in 0..10 {
        s.fork().await.unwrap();
        // wait: a real killed CLI's reader; a stray Exit would arrive within this window
        tokio::time::sleep(Duration::from_millis(1200)).await;
        while let Ok(ev) = s.events().try_recv() {
            if matches!(ev, AgentEvent::Exit { .. }) {
                exits += 1;
            }
        }
    }
    eprintln!(
        "g: spurious exits over 10 forks = {exits}, running = {}",
        slots.running()
    );
    s.close().await;
    assert_eq!(exits, 0, "a fork of a live session sends no Exit");
}

/// (a) ticket 1101: the caller never reads; the CLI exits after more events than both channels hold (256 + 256).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_unread_flood_exit_frees_the_slot() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "a-flood").await;
    s.prompt("spam 2000").await.unwrap();
    // wait: until the slot frees. The bound is generous on purpose (issue 1252): alone this takes 0.1 to 0.2 s, but the
    // fake is a Python CLI writing 2000 lines and its Exit waits up to 500 ms for stderr to settle, all at nice 10 beside
    // four cargo jobs, and 5 s ran out in a gate. A forwarder blocked on the full channel never frees the slot, so a
    // longer bound only lengthens a red run; it cannot turn the leak green.
    let took = running_reaches(&slots, 0, Duration::from_secs(30)).await;
    eprintln!("a_flood: freed with handle alive after {took:?}");
    // Whatever happened above, dropping the handle must still free it (no permanent leak in the forwarder).
    drop(s);
    let after_drop = running_reaches(&slots, 0, Duration::from_secs(10)).await;
    eprintln!("a_flood: after drop {after_drop:?}");
    assert!(after_drop.is_some(), "the slot frees at the latest on drop");
    assert!(
        took.is_some(),
        "the exited CLI's slot is still held while the handle lives (forwarder blocked on a full channel)"
    );
}

/// (b) ticket 1101: the caller takes the receiver out and drops it before the CLI exits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn b_receiver_dropped_early() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "b").await;
    s.prompt("hi").await.unwrap();
    // wait: a real CLI answers the first turn before the receiver is dropped
    tokio::time::sleep(Duration::from_millis(500)).await;
    let rx = std::mem::replace(s.events(), tokio::sync::mpsc::channel(1).1);
    drop(rx);
    s.prompt("die").await.unwrap();
    let took = running_reaches(&slots, 0, Duration::from_secs(5)).await;
    eprintln!("b: freed with handle alive after {took:?}");
    drop(s);
    let after_drop = running_reaches(&slots, 0, Duration::from_secs(10)).await;
    eprintln!("b: after drop {after_drop:?}");
    assert!(after_drop.is_some(), "frees at the latest on drop");
    assert!(
        took.is_some(),
        "frees on exit though the caller stopped reading"
    );
}
