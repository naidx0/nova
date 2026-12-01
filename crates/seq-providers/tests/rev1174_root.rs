//! Review of PR 1174: a session opened with no folder takes the process's working directory (`SessionSpec::new`), which
//! is `/` for an app started from Finder or the Dock. Copied to crates/seq-providers/tests/rev1174_root.rs (its own
//! binary: it changes the process cwd).
use seq_providers::{AccountEnv, Error, SessionSpec};

#[tokio::test]
async fn a_session_with_no_folder_in_an_app_started_from_finder_is_refused() {
    std::env::set_current_dir("/").unwrap();
    let mut spec = SessionSpec::new(
        "/no/such/agent",
        AccountEnv {
            provider: "codex".into(),
            ..AccountEnv::default()
        },
    );
    // The process's own folder, a root: `/`, or the drive's root on Windows.
    assert_eq!(spec.cwd, std::env::current_dir().unwrap());
    assert!(spec.cwd.parent().is_none(), "{}", spec.cwd.display());
    // Added on adoption (seq-guards test_agent_limiter): a slot from this test's own limiter, never the machine-wide cap.
    let slot = sequence_core::agent_slots::AgentSlots::new(usize::MAX)
        .try_acquire(0)
        .expect("an uncapped limiter always has a slot");
    spec.keepalive.push(std::sync::Arc::new(slot));
    match seq_providers::open(spec).await {
        Err(Error::Refused(why)) => eprintln!("refused: {why}"),
        Err(other) => panic!("not refused: {other}"),
        Ok(_) => panic!("started"),
    }
}
