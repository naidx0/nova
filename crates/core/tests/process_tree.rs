//! Killing a run (or dropping its handle) must take down the agent and everything it spawned.
use sequence_core::{AgentEvent, AgentRun, AgentSpec, ExitTermination};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// True while `pid` names a live process. Windows opens a handle and reads the exit code (a pid
/// can stay openable after exit while someone holds a handle), then releases it; Unix uses
/// `kill(pid, 0)`.
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: plain Win32 calls; the handle is closed before returning.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            ok != 0 && code == STILL_ACTIVE as u32
        }
    }
    #[cfg(unix)]
    // SAFETY: signal 0 only checks existence.
    unsafe {
        libc::kill(pid as i32, 0) == 0
    }
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn read_pid(p: &Path) -> Option<u32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

struct Tree {
    dir: PathBuf,
    wrapper: u32,
    agent: u32,
    grandchild: u32,
}

/// Start the fake agent in grandchild mode and wait until all three pids are known and alive.
async fn spawn_tree(tag: &str) -> (sequence_core::RunHandle, Tree) {
    let dir = std::env::temp_dir().join(format!("seq-tree-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let spec = AgentSpec::new(fake())
        .arg("--grandchild")
        .arg(dir.to_string_lossy())
        .env("FAKE_AGENT_DELAY", "0");
    let h = AgentRun::spawn(&spec).unwrap();
    let wrapper = h.pid.expect("spawned pid");
    wait_until("pid files", || {
        read_pid(&dir.join("agent.pid")).is_some()
            && read_pid(&dir.join("grandchild.pid")).is_some()
    })
    .await;
    let agent = read_pid(&dir.join("agent.pid")).unwrap();
    let grandchild = read_pid(&dir.join("grandchild.pid")).unwrap();
    for (n, p) in [
        ("wrapper", wrapper),
        ("agent", agent),
        ("grandchild", grandchild),
    ] {
        assert!(alive(p), "{n} {p} should be alive before the kill");
    }
    (
        h,
        Tree {
            dir,
            wrapper,
            agent,
            grandchild,
        },
    )
}

async fn assert_tree_gone(t: &Tree) {
    wait_until("whole tree gone", || {
        ![t.wrapper, t.agent, t.grandchild].iter().any(|p| alive(*p))
    })
    .await;
    let _ = std::fs::remove_dir_all(&t.dir);
}

#[test]
fn liveness_check_has_both_controls() {
    assert!(alive(std::process::id()), "this process is alive");
    let mut c = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" });
    sequence_core::process::hide_console(&mut c);
    if cfg!(windows) {
        c.args(["/C", "exit 0"]);
    }
    let mut child = c.spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    drop(child);
    assert!(!alive(pid), "an exited, reaped process is not alive");
}

#[tokio::test]
async fn kill_takes_down_agent_and_grandchild() {
    let (mut h, t) = spawn_tree("kill").await;
    let mut saw_open_stream = false;
    while let Some(event) = h.events.recv().await {
        if matches!(event, AgentEvent::Text { delta, .. } if delta.contains("spawned a grandchild"))
        {
            saw_open_stream = true;
            break;
        }
    }
    assert!(saw_open_stream, "the child is still streaming before Stop");
    h.kill();
    let mut last = None;
    while let Some(e) = h.events.recv().await {
        last = Some(e);
    }
    assert!(matches!(
        last,
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
    assert_tree_gone(&t).await;
}

#[tokio::test]
async fn kill_after_stdout_closes_still_stops_the_child() {
    let marker = std::env::temp_dir().join(format!("seq-stdout-closed-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let mut h = AgentRun::spawn(
        &AgentSpec::new(fake())
            .arg("--close-stdout-hang")
            .env("FAKE_AGENT_CLOSED_STDOUT", marker.to_string_lossy()),
    )
    .unwrap();
    let pid = h.pid.unwrap();
    wait_until("fake agent closed stdout", || marker.exists()).await;
    assert!(alive(pid), "the child is still waiting after stdout EOF");
    h.kill();
    let mut last = None;
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = h.events.recv().await {
            last = Some(event);
        }
    })
    .await
    .expect("kill reaps child after stdout EOF");
    assert!(matches!(
        last,
        Some(AgentEvent::Exit {
            termination: Some(ExitTermination::Stopped),
            ..
        })
    ));
    assert!(!alive(pid));
    let _ = std::fs::remove_file(marker);
}

#[tokio::test]
async fn dropping_an_unsent_kill_sender_does_not_mark_a_run_stopped() {
    let mut h = AgentRun::spawn(&AgentSpec::new(fake()).env("FAKE_AGENT_DELAY", "0")).unwrap();
    drop(h.take_kill());
    let mut last = None;
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(event) = h.events.recv().await {
            last = Some(event);
        }
    })
    .await
    .expect("the agent finishes after the unused kill sender is dropped");
    assert!(matches!(
        last,
        Some(AgentEvent::Exit {
            code: Some(0),
            termination: None,
            ..
        })
    ));
}

#[tokio::test]
async fn receiver_drop_after_stdout_eof_stops_even_if_kill_sender_closed() {
    let marker = std::env::temp_dir().join(format!("seq-stdout-drop-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let mut h = AgentRun::spawn(
        &AgentSpec::new(fake())
            .arg("--close-stdout-hang")
            .env("FAKE_AGENT_CLOSED_STDOUT", marker.to_string_lossy()),
    )
    .unwrap();
    let pid = h.pid.unwrap();
    drop(h.take_kill()); // Sender closure alone does not stop or classify the run.
    wait_until("fake agent closed stdout", || marker.exists()).await;
    assert!(alive(pid), "sender closure alone leaves the child running");
    drop(h); // Dropping the event receiver is an explicit cancellation.
    wait_until("receiver drop reaps child after stdout EOF", || !alive(pid)).await;
    let _ = std::fs::remove_file(marker);
}

#[tokio::test]
async fn dropping_the_handle_kills_the_tree() {
    let (h, t) = spawn_tree("drop").await;
    drop(h);
    assert_tree_gone(&t).await;
}
