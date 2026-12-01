//! Issue 1169, through the real entry point: `seq_providers::open` refuses a session whose folder holds Sequence's own
//! settings, for every provider, before any CLI starts. The data folder (`SEQUENCE_DATA`) and the store (a debug
//! profile's `app`) are in a temp folder; the person's real home is never read or written. One test: it owns this
//! process's environment.
#![cfg(unix)]
use std::path::{Path, PathBuf};

use seq_providers::{AccountEnv, Error, SessionSpec};

async fn open_in(provider: &str, cwd: &Path) -> Error {
    let account = AccountEnv {
        provider: provider.into(),
        ..AccountEnv::default()
    };
    let mut spec = SessionSpec::new("/no/such/agent", account);
    spec.cwd = cwd.to_path_buf();
    // A slot from this test's own limiter, never the machine-wide cap (#1091).
    let slot = sequence_core::agent_slots::AgentSlots::new(usize::MAX)
        .try_acquire(0)
        .expect("an uncapped limiter always has a slot");
    spec.keepalive.push(std::sync::Arc::new(slot));
    seq_providers::open(spec)
        .await
        .err()
        .expect("no agent starts")
}

#[tokio::test]
async fn a_session_never_starts_in_a_folder_that_holds_the_settings() {
    let root = std::env::temp_dir().join(format!("seq-1169-{}", std::process::id()));
    let (home, profile) = (root.join("home"), root.join("profile"));
    let (data, store) = (home.join(".sequence"), profile.join("app"));
    let (project, sibling, work) = (
        home.join("code/app"),
        home.join(".sequence-work"),
        data.join("worktrees/app-1/7"),
    );
    for d in [&data, &store, &project, &sibling, &work] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::os::unix::fs::symlink(&home, root.join("to-home")).unwrap();
    std::os::unix::fs::symlink(&data, root.join("to-data")).unwrap();
    std::env::set_var("SEQUENCE_DATA", &data);
    std::env::set_var("SEQUENCE_DEBUG_PROFILE", &profile);
    let refused: Vec<PathBuf> = vec![
        "/".into(),
        root.clone(),
        home.clone(),
        data.clone(),
        data.join("s"),
        profile.clone(),
        store.clone(),
        root.join("to-home"),
        root.join("to-data"),
    ];
    for provider in ["claude", "codex", "gemini"] {
        for dir in &refused {
            let e = open_in(provider, dir).await;
            assert!(
                matches!(&e, Error::Refused(_)),
                "{provider} in {}: {e}",
                dir.display()
            );
            assert_eq!(e.to_string(), sequence_core::runfolder::REFUSED);
        }
        // A plain project, a side thread's worktree and a folder that only shares the data folder's name pass the
        // check: what stops them is the missing CLI.
        for dir in [&project, &work, &sibling] {
            let e = open_in(provider, dir).await;
            assert!(
                matches!(e, Error::Spawn(_)),
                "{provider} in {}: {e}",
                dir.display()
            );
        }
    }
    // A test profile asks no model server on this computer either (walk r2: Settings > Models listed the machine's own
    // Ollama). Red before the fix on a machine where Ollama runs; the port cannot be faked from here.
    for provider in ["ollama", "lmstudio"] {
        let got = seq_providers::local::local_models(provider);
        assert_eq!(
            (got.models.len(), got.reason),
            (0, Some("not running")),
            "{provider}"
        );
    }
    assert!(seq_providers::embed_ollama::OllamaEmbedder::detect().is_none());
    assert!(seq_providers::ollama_summary::OllamaSummarizer::detect().is_none());
    std::fs::remove_dir_all(&root).unwrap();
}
