//! CPU-measuring reviewer tests for PR 1114, in their own binary and run one at a time: they read the
//! whole process CPU time, which other tests running beside them would inflate (1119 gate at 4368dfb29).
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

fn texts(evs: &[AgentEvent]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.trim().to_string()),
            _ => None,
        })
        .filter(|t| t.starts_with('t'))
        .collect()
}

/// This process's CPU time in ms (user + kernel).
///
/// Windows has no `ps` executable, so `Command::new("ps")` returned `NotFound` and both tests
/// panicked here before the backpressure assertions. The same clock is `GetProcessTimes`
/// (kernel + user, in 100 ns ticks). A failed read panics: returning 0 would pass `cpu < 400`
/// without a measurement. Unix still reads `ps -o time=`.
fn cpu_ms() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        // SAFETY: the current-process pseudo-handle (not closed) and four FILETIMEs owned here.
        unsafe {
            let mut created = FILETIME::default();
            let mut exited = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            let ok = GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            );
            assert!(ok != 0, "GetProcessTimes failed");
            let ticks = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
            (ticks(kernel) + ticks(user)) / 10_000
        }
    }
    #[cfg(not(windows))]
    {
        let mut ps = std::process::Command::new("ps");
        sequence_core::process::hide_console(&mut ps);
        let out = ps
            .args(["-o", "time=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        // [[dd-]hh:]mm:ss.cc
        let (rest, frac) = s.split_once('.').unwrap_or((&s, "0"));
        let mut secs = 0u64;
        for part in rest.split(':') {
            secs = secs * 60 + part.trim().parse::<u64>().unwrap_or(0);
        }
        secs * 1000 + frac.parse::<u64>().unwrap_or(0) * 10
    }
}

/// Serialises the CPU windows below: each test reads process-wide CPU time.
static CPU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// (1)+(3) Unread past the cap: the forwarder stops taking (the Exit stays upstream, the slot is held), and a reader
/// that then reads gets every text in order and the Exit last, which frees the slot. Also: no spin while it is parked
/// at the cap with the downstream full.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r3_over_cap_backpressures_and_keeps_order() {
    let _serial = CPU.lock().await;
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r3").await;
    s.prompt("spam 30000").await.unwrap();
    // wait: let the fake write all it can; a forwarder without a cap would see the Exit inside this window
    tokio::time::sleep(Duration::from_secs(4)).await;
    let c0 = cpu_ms();
    // wait: idle window to measure CPU of a parked forwarder
    tokio::time::sleep(Duration::from_secs(2)).await;
    let cpu = cpu_ms() - c0;
    eprintln!(
        "r3: running = {}, cpu over 2 s parked = {cpu} ms",
        slots.running()
    );
    assert_eq!(
        slots.running(),
        1,
        "past the cap the forwarder back-pressures; Exit not yet seen"
    );
    assert!(cpu < 400, "no busy loop at the cap: {cpu} ms in 2 s");
    let evs = drain_to_exit(s.as_mut()).await;
    assert!(
        matches!(evs.last(), Some(AgentEvent::Exit { .. })),
        "Exit last"
    );
    let want: Vec<String> = (0..30000).map(|i| format!("t{i}")).collect();
    let got = texts(&evs);
    assert_eq!(got.len(), want.len(), "count");
    assert!(got == want, "every text, in order");
    assert!(running_reaches(&slots, 0, Duration::from_secs(5))
        .await
        .is_some());
}

/// (2) After Exit with the downstream full and the CLI's channel idle: no CPU spin.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r2_downstream_full_upstream_idle_no_spin() {
    let _serial = CPU.lock().await;
    let slots = AgentSlots::new(4);
    let (mut s, _h) = open_on(&slots, "r2").await;
    s.prompt("spam 2000").await.unwrap();
    assert!(running_reaches(&slots, 0, Duration::from_secs(20))
        .await
        .is_some());
    let c0 = cpu_ms();
    // wait: idle window to measure CPU of a forwarder holding a queue for a full receiver
    tokio::time::sleep(Duration::from_secs(2)).await;
    let cpu = cpu_ms() - c0;
    eprintln!("r2: cpu over 2 s idle = {cpu} ms");
    assert!(cpu < 400, "no busy loop: {cpu} ms in 2 s");
    let evs = drain_to_exit(s.as_mut()).await;
    assert_eq!(texts(&evs).len(), 2000);
    assert!(matches!(evs.last(), Some(AgentEvent::Exit { .. })));
}
