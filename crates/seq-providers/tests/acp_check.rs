//! The check an added agent gets before it is used (OpenBot's Check; Nov 20): start it in an empty folder, `initialize`,
//! one `session/new` with no MCP servers, stop it. An agent that answers passes with its name and models; one that
//! answers but needs a sign-in first passes with no models; one that never answers fails with what it printed, the way a
//! `devin` started without `acp` asked "Trust <folder>?" and quit. Fake agents only.
use seq_providers::models::check_acp;
use std::path::PathBuf;

/// An empty folder of the test's own, removed when dropped.
struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("seqp-check-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

#[tokio::test]
async fn an_acp_agent_passes_with_its_name() {
    let dir = Dir::new("ok");
    let c = check_acp(&bin("fake-acp"), &[], &dir.0, &[])
        .await
        .expect("fake-acp answers ACP");
    assert!(c.agent.is_some(), "{c:?}");
}

#[tokio::test]
async fn an_agent_that_quits_before_answering_fails_with_what_it_printed() {
    let dir = Dir::new("ask");
    let err = check_acp(
        &bin("fake-acp-dies"),
        &[],
        &dir.0,
        &[("FAKE_END".into(), "ask".into())],
    )
    .await
    .expect_err("it never answered initialize")
    .to_string();
    assert!(err.contains("fake-acp-dies"), "names the program: {err}");
    assert!(
        err.contains("Trust /work/project?"),
        "what it printed: {err}"
    );
}

/// Main's red (Nov 20, under load): the form's check of a program that printed and quit timed out after 25 s instead
/// of saying what it printed. Waiting only for its stdout to close waits on every process that holds the pipe, such as
/// a child it left behind (or one another thread started at the same moment). Here the program leaves a `sleep`
/// holding both pipes and quits; the check ends on the program's own exit and keeps its words, well inside the timeout.
#[cfg(unix)]
#[tokio::test]
async fn an_agent_that_quits_while_its_pipes_are_held_still_fails_fast_with_its_words() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("held");
    let program = dir.0.join("asks-and-leaves-a-child");
    std::fs::write(
        &program,
        "#!/bin/sh\n(sleep 60) &\necho 'Trust /work/project?' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let work = dir.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let started = std::time::Instant::now();
    let err = check_acp(&program, &[], &work, &[])
        .await
        .expect_err("it never answered initialize")
        .to_string();
    assert!(
        started.elapsed() < seq_providers::models::DISCOVER_TIMEOUT / 2,
        "ended on the program's exit, not the timeout: {:?}, {err}",
        started.elapsed()
    );
    assert!(
        err.contains("Trust /work/project?"),
        "what it printed: {err}"
    );
}
