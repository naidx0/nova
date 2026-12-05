//! A friend's run keeps its memory and temp files in a folder of its own, made when its session starts and gone when it
//! ends, so it never reads the person's own sessions' scratch files, tasks or teams in the app's temp folder. And it
//! starts only on a Claude Code that takes its flags, checked before the run.
use seq_providers::claude::{ClaudeSession, FRIEND_FLAGS_REFUSED};
use seq_providers::{AccountEnv, Error, Session, SessionSpec};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TEMP_VARS: [&str; 4] = ["CLAUDE_CODE_TMPDIR", "TMPDIR", "TEMP", "TMP"];

fn fake_claude() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(if cfg!(windows) {
            "fake-claude.cmd"
        } else {
            "fake-claude"
        })
}

fn spec(dir: &Path, case: &str, asks: bool, refuse: Option<&str>) -> SessionSpec {
    let mut env = vec![
        (
            "FAKE_SPAWN_LOG".to_string(),
            log(dir, case).to_string_lossy().into_owned(),
        ),
        ("FAKE_ENV_NAMES".to_string(), TEMP_VARS.join(",")),
    ];
    if let Some(arg) = refuse {
        env.push(("FAKE_REFUSE_ARG".to_string(), arg.to_string()));
    }
    let mut spec = SessionSpec::new(
        fake_claude(),
        AccountEnv {
            provider: "claude".into(),
            config_dir: dir.join("config"),
            env: env.into(),
            ..Default::default()
        },
    );
    spec.cwd = dir.to_path_buf();
    spec.asks = asks;
    spec
}

fn log(dir: &Path, case: &str) -> PathBuf {
    dir.join(format!("{case}.jsonl"))
}

/// The session's first spawn as the fake logged it: its argv and the temp variables it was started with.
async fn spawned(dir: &Path, case: &str) -> Value {
    let line = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Some(l) = std::fs::read_to_string(log(dir, case))
                .ok()
                .and_then(|s| s.lines().next().map(str::to_string))
            {
                return l;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the fake never started");
    serde_json::from_str(&line).unwrap()
}

fn scratch(case: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("seqp-friend-home-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn a_friends_run_keeps_its_temp_and_memory_files_in_a_folder_of_its_own() {
    let dir = scratch("own-folder");
    let mut own = ClaudeSession::start(spec(&dir, "own", false, None))
        .await
        .unwrap();
    let mine = spawned(&dir, "own").await;
    own.close().await;
    assert_eq!(
        mine["env"]["CLAUDE_CODE_TMPDIR"],
        Value::Null,
        "control: the person's own run keeps the app's temp folder: {mine}"
    );

    let mut friend = ClaudeSession::start(spec(&dir, "friend", true, None))
        .await
        .unwrap();
    let got = spawned(&dir, "friend").await;
    // Every variable a process takes its temp folder from names one folder, not the app's.
    let temp = PathBuf::from(
        got["env"]["CLAUDE_CODE_TMPDIR"]
            .as_str()
            .unwrap_or_default(),
    );
    for v in TEMP_VARS {
        assert_eq!(got["env"][v].as_str(), temp.to_str(), "{v}: {got}");
    }
    let app_temp = std::env::temp_dir();
    assert!(temp.is_dir(), "{got}");
    assert!(
        !app_temp.join("claude").starts_with(&temp) && temp != app_temp,
        "{got}"
    );
    // Its memory folder sits beside it, in the run's own folder.
    let argv: Vec<String> = serde_json::from_value(got["argv"].clone()).unwrap();
    let at = argv.iter().position(|a| a == "--settings").unwrap();
    let settings: Value = serde_json::from_str(&argv[at + 1]).unwrap();
    let memory = PathBuf::from(settings["autoMemoryDirectory"].as_str().unwrap());
    let own_folder = temp.parent().unwrap().to_path_buf();
    assert_eq!(memory.parent(), Some(own_folder.as_path()), "{settings}");
    assert!(memory.is_dir(), "{settings}");
    friend.close().await;
    drop(friend);
    // Removed when the session ends, again in the background while a file there is still held.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while own_folder.exists() && std::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!own_folder.exists(), "the run's folder outlived it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A friend's run with no folder of its own (an empty `cwd`) worked in the app's own folder. It now works in an empty
/// folder of its own, inside the run's own folder.
#[tokio::test]
async fn a_friends_run_with_no_folder_works_in_an_empty_one_of_its_own() {
    let dir = scratch("no-folder");
    let mut friend = spec(&dir, "friend", true, None);
    friend.cwd = PathBuf::new();
    let mut session = ClaudeSession::start(friend).await.unwrap();
    let got = spawned(&dir, "friend").await;
    let cwd = std::fs::canonicalize(got["cwd"].as_str().unwrap_or_default()).unwrap();
    let temp = std::fs::canonicalize(got["env"]["CLAUDE_CODE_TMPDIR"].as_str().unwrap()).unwrap();
    assert_eq!(cwd.parent(), temp.parent(), "{got}");
    assert_ne!(
        Some(cwd.as_path()),
        std::env::current_dir().ok().as_deref(),
        "{got}"
    );
    assert_eq!(
        std::fs::read_dir(&cwd).map(|d| d.count()).ok(),
        Some(0),
        "{got}"
    );
    session.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_claude_that_refuses_a_friends_flags_never_starts_a_friends_run() {
    let dir = scratch("refused");
    let refused = "--setting-sources=";
    match ClaudeSession::start(spec(&dir, "friend", true, Some(refused))).await {
        Err(Error::Refused(why)) => assert_eq!(why, FRIEND_FLAGS_REFUSED),
        Err(e) => panic!("refused for another reason: {e}"),
        Ok(_) => panic!("a friend's run started on a CLI that refuses its flags"),
    }
    assert!(
        !log(&dir, "friend").exists(),
        "a friend's run was spawned anyway"
    );
    // Control: the person's own run never passes those flags, so the same CLI starts it.
    let mut own = ClaudeSession::start(spec(&dir, "own", false, Some(refused)))
        .await
        .unwrap();
    spawned(&dir, "own").await;
    own.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}
