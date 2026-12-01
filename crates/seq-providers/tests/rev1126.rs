//! Reviewer tests for PR 1126 (ticket 1119, concurrency lens): the cancelled-fork guard and the capped fence drain.
//! Isolated limiters only (never global()); the CLI is the review fake (tests/fixtures/fake-bins/fake-claude-rev).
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
    let home = std::env::temp_dir().join(format!("rev1126-{tag}-{}-{n}", std::process::id()));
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

/// Q3. The old CLI's Exit is upstream (forwarder queue at its cap, nobody reading) when a fork starts, and the fork
/// succeeds. That Exit belongs to the old CLI: once a reader reads it after the fork, it must not free the slot the
/// new CLI now holds. 1 Session + 16700 texts: 16640 sit in the queue and the caller's channel, the rest and the Exit
/// in the CLI's 256-channel (so the old reader has passed its generation check and the Exit is really sent).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn q3_old_exit_upstream_at_cap_does_not_free_the_forked_cli_slot() {
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "q3").await;
    s.prompt("spam 16700").await.unwrap();
    // wait: the fake writes all and exits; its Exit settles (TAIL_WAIT 500 ms) into the CLI's channel
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(
        slots.running(),
        1,
        "precondition: at the cap, the Exit is upstream"
    );
    s.fork().await.expect("fork");
    // Read what the session holds: the old texts, the old Exit, the new CLI's init.
    let mut old_exit = false;
    loop {
        match tokio::time::timeout(Duration::from_secs(3), s.events().recv()).await {
            Ok(Some(AgentEvent::Exit { .. })) => old_exit = true,
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(
        old_exit,
        "precondition: the old CLI's Exit was upstream and is now read"
    );
    // wait: let the forwarder act on what was just read
    tokio::time::sleep(Duration::from_millis(500)).await;
    eprintln!(
        "q3: running after reading the old Exit = {}",
        slots.running()
    );
    assert_eq!(
        slots.running(),
        1,
        "the old CLI's Exit, read after the fork, freed the slot the new CLI holds"
    );
    // The new CLI is alive and its own Exit frees the slot.
    s.prompt("hi").await.unwrap();
    drain_to_done(s.as_mut()).await;
    s.prompt("die").await.unwrap();
    assert!(running_reaches(&slots, 0, Duration::from_secs(10))
        .await
        .is_some());
    s.close().await;
}

/// Q1. Fork A is cancelled; fork B then runs while the CLI dies around it. A's late End must not lift B's fence: B's
/// new CLI holds exactly one slot, and B's own Exit still frees it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn q1_cancelled_fork_then_fork_around_exit_holds_one() {
    for delay in [0u64, 300, 500, 600, 800] {
        let slots = AgentSlots::new(4);
        let (mut s, _h) = open_on(&slots, "q1").await;
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        let r = tokio::time::timeout(Duration::from_millis(30), s.fork()).await;
        // wait: let whatever the cancelled fork started come up
        tokio::time::sleep(Duration::from_millis(1000)).await;
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        s.prompt("die").await.unwrap();
        // wait: put fork B around the CLI's Exit
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let before = slots.running();
        s.fork().await.expect("fork B");
        // wait: a stale Exit would arrive within this window
        tokio::time::sleep(Duration::from_millis(1500)).await;
        eprintln!(
            "q1: delay {delay}: A {:?}, before B {before}, after B {}",
            r.as_ref().map(|x| x.is_ok()),
            slots.running()
        );
        assert_eq!(slots.running(), 1, "delay {delay}: B's CLI holds one slot");
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        assert_eq!(slots.running(), 1, "delay {delay}: one after a turn");
        s.prompt("die").await.unwrap();
        assert!(
            running_reaches(&slots, 0, Duration::from_secs(10))
                .await
                .is_some(),
            "delay {delay}: B's CLI Exit frees"
        );
        s.close().await;
    }
}

/// Q4. The old CLI already exited (slot freed), a fork renews a fresh slot and is cancelled. The claim is not lost
/// forever: the CLI the fork started frees it at its Exit, and a session dropped without one frees it at drop.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn q4_cancelled_fork_after_renew_frees_at_exit_or_drop() {
    for die in [true, false] {
        let slots = AgentSlots::new(4);
        let (mut s, h) = open_on(&slots, "q4").await;
        s.prompt("hi").await.unwrap();
        drain_to_done(s.as_mut()).await;
        s.prompt("die").await.unwrap();
        assert!(running_reaches(&slots, 0, Duration::from_secs(10))
            .await
            .is_some());
        let r = tokio::time::timeout(Duration::from_millis(30), s.fork()).await;
        // wait: let the cancelled fork's CLI come up
        tokio::time::sleep(Duration::from_millis(1000)).await;
        eprintln!(
            "q4: die {die}: fork {:?}, running after cancel {}",
            r.as_ref().map(|x| x.is_ok()),
            slots.running()
        );
        if die {
            let _ = s.prompt("die").await;
            let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
            eprintln!("q4: freed at exit after {took:?}");
            assert!(took.is_some(), "the renewed claim frees at the CLI's Exit");
            drop(s);
        } else {
            drop(s);
            let took = running_reaches(&slots, 0, Duration::from_secs(10)).await;
            eprintln!("q4: freed at drop after {took:?}");
            assert!(took.is_some(), "the renewed claim frees at drop");
        }
        drop(h);
        // wait: a double release would show
        tokio::time::sleep(Duration::from_millis(500)).await;
        let other = slots.try_acquire(MAX_DEPTH as u32).unwrap();
        assert_eq!(slots.running(), 1, "freed once");
        drop(other);
    }
}
