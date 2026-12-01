//! Review repro: on Windows a `.cmd` installer (`npm.cmd`) runs as cmd.exe -> node.exe. At the
//! timeout `run_streaming` kills only cmd.exe (`Child::kill`), so the real work in the grandchild
//! keeps running after the update has been reported "timed out", and the rollback install then
//! runs next to it. `ping` stands in for node here; no real CLI is run.
#![cfg(windows)]
use seq_clis::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("seqc review {tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, text: &str) {
    std::fs::write(p, text.replace('\n', "\r\n")).unwrap();
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

#[test]
fn a_timed_out_cmd_installer_leaves_nothing_running() {
    let d = tmp("orphan");
    let log = d.join("work.log");
    // The "installer": a grandchild that keeps writing to work.log for about 5 s.
    write(
        &d.join("install.cmd"),
        &format!(
            "@echo off\necho started\nping -n 6 127.0.0.1 > \"{}\"\n",
            log.display()
        ),
    );
    let (ok, text) = run_streaming(
        &[d.join("install.cmd").to_string_lossy().into()],
        &[],
        Duration::from_millis(1200),
        &mut |_| {},
    )
    .unwrap();
    assert!(!ok && text == "timed out", "{text:?}");
    let at_timeout = size(&log);
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(
        size(&log),
        at_timeout,
        "the installer's grandchild kept running after the timeout kill"
    );
}

#[test]
fn a_timed_out_cmd_version_probe_leaves_nothing_running() {
    let d = tmp("orphan-capture");
    let log = d.join("work.log");
    write(
        &d.join("probe.cmd"),
        &format!("@echo off\nping -n 6 127.0.0.1 > \"{}\"\n", log.display()),
    );
    let (ok, text) = run_capture(
        &[
            d.join("probe.cmd").to_string_lossy().into(),
            "--version".into(),
        ],
        &[],
        Duration::from_millis(1200),
    )
    .unwrap();
    assert!(!ok && text == "timed out", "{text:?}");
    let at_timeout = size(&log);
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(
        size(&log),
        at_timeout,
        "the probe's grandchild kept running after the timeout kill"
    );
}
