//! The rules files are read with a cap and only from regular files, and written only inside the project.
#![cfg(unix)]
use sequence_core::projectfiles::{rule_files, save_rule_file};
use std::time::{Duration, Instant};

fn project(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("seq-pf-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_rules_file_linked_to_dev_zero_is_too_large_and_returns_at_once() {
    let d = project("zero");
    std::os::unix::fs::symlink("/dev/zero", d.join("AGENTS.md")).unwrap();
    let t = Instant::now();
    let files = rule_files(&d);
    assert!(t.elapsed() < Duration::from_millis(500));
    let f = files.iter().find(|f| f.path == "AGENTS.md").unwrap();
    assert!(f.exists && f.too_large);
    assert_eq!(f.text, "");
}

#[test]
fn a_fifo_named_like_a_rules_file_is_refused_without_opening_it() {
    let d = project("fifo");
    let fifo = d.join("CLAUDE.md");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let t = Instant::now();
    let files = rule_files(&d);
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "a read of a FIFO waits for a writer"
    );
    let f = files.iter().find(|f| f.path == "CLAUDE.md").unwrap();
    assert!(!f.exists || f.too_large);
}

#[test]
fn a_rules_file_that_links_outside_the_project_is_not_written() {
    let base = project("escape");
    let d = base.join("proj");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(base.join("outside.md"), "keep").unwrap();
    std::os::unix::fs::symlink("../outside.md", d.join("CLAUDE.md")).unwrap();
    assert!(save_rule_file(&d, "CLAUDE.md", "changed").is_err());
    assert_eq!(
        std::fs::read_to_string(base.join("outside.md")).unwrap(),
        "keep"
    );
}

#[test]
fn a_link_between_two_rules_files_inside_the_project_still_writes_through() {
    let d = project("inside");
    std::fs::write(d.join("AGENTS.md"), "old").unwrap();
    std::os::unix::fs::symlink("AGENTS.md", d.join("CLAUDE.md")).unwrap();
    save_rule_file(&d, "CLAUDE.md", "new").unwrap();
    assert_eq!(std::fs::read_to_string(d.join("AGENTS.md")).unwrap(), "new");
    assert!(std::fs::symlink_metadata(d.join("CLAUDE.md"))
        .unwrap()
        .file_type()
        .is_symlink());
}
