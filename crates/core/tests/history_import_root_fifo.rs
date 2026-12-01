//! PR 1022 review, R1: the agent's folder swapped for a FIFO while `scan` runs must not hang the import. A throwaway
//! home with made-up sessions only.
#![cfg(unix)]
use sequence_core::history_import::{scan, TOTAL_MAX};
use sequence_core::setup_import::Source;
use serde_json::json;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

const ID_A: &str = "0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f";
const ID_B: &str = "1c7a5d3f-2b3c-4d5e-9fa0-1b2c3d4e5f60";

fn home(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("rev1022-{tag}-"))
        .tempdir()
        .unwrap()
}

fn put(at: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, text).unwrap();
    at
}

fn session(asked: &str) -> String {
    let user = json!({"type": "user", "cwd": "/Users/sam/app", "timestamp": "2026-03-04T10:00:00Z",
        "message": {"content": asked}});
    let agent = json!({"type": "assistant", "cwd": "/Users/sam/app", "timestamp": "2026-03-04T10:00:05Z",
        "message": {"role": "assistant", "content": [{"type": "text", "text": "done"}]}});
    format!("{user}\n{agent}\n")
}

fn fifo(at: &Path) {
    let c = std::ffi::CString::new(at.as_os_str().as_bytes()).unwrap();
    assert_eq!(
        unsafe { libc::mkfifo(c.as_ptr(), 0o600) },
        0,
        "mkfifo {at:?}"
    );
}

/// Let a reader stuck in `open` on the FIFO go, so the test's thread ends.
fn release(at: &Path) {
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(at);
}

fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(secs)).ok()
}

/// R1 (PR 1022 review): the agent's folder swapped for a FIFO while `scan` runs (the path Import everything takes).
/// Main opened the session by path with O_NONBLOCK and got ENOTDIR at once; the fd walk opens `root` itself with a
/// plain blocking `File::open`.
#[test]
fn r1_a_root_swapped_for_a_fifo_mid_scan_does_not_hang_the_import() {
    let dir = home("rootfifo");
    let claude = dir.path().join(".claude");
    put(
        claude.join(format!("projects/-Users-sam-app/{ID_A}.jsonl")),
        &session("one"),
    );
    put(
        claude.join(format!("projects/-Users-sam-app/{ID_B}.jsonl")),
        &session("two"),
    );
    let (root, bak) = (claude.clone(), dir.path().join("claude.bak"));
    let got = within(4, move || {
        let mut seen = vec![];
        scan(Source::Claude, &root, TOTAL_MAX, |i, _, got| {
            seen.push(got.map(|s| s.is_some()));
            if i == 1 {
                std::fs::rename(&root, &bak).unwrap();
                fifo(&root);
            }
        });
        seen
    });
    release(&claude);
    eprintln!("R1 scan with root swapped for a FIFO: {got:?}");
    assert!(
        got.is_some(),
        "scan never came back: the open of the agent's folder waits on a FIFO for ever"
    );
    assert!(got.unwrap()[1].is_err());
}
