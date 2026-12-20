//! #1238: an agent the person added in `<data>/agents.json` (any ACP agent on this computer, T3 Code's "Local ACP
//! command") is one Sequence can run in a chat, started from its own row: the program by its full path and the row's
//! arguments as its argv, never through a shell. fake-acp is the agent. No real agent, account or network.
#![cfg(unix)]
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, SessionSpec};
use sequence_core::providers::{
    builtin_registry, with_local_agents, LocalAgent, LOCAL_AGENTS_FILE,
};
use std::path::PathBuf;
use std::time::Duration;

fn fake_acp() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-acp")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("seqp-local-agent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p.canonicalize().unwrap())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn a_local_agent_from_agents_json_runs_a_chat_turn_with_its_args_as_argv() {
    let dir = TempDir::new();
    let data = dir.0.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let args = [
        "; touch PWN",
        "$(touch PWN2)",
        "a && touch PWN3",
        "`touch PWN4`",
    ];
    let rows = [
        LocalAgent {
            name: "My Agent".into(),
            command: fake_acp(),
            args: args.iter().map(|a| a.to_string()).collect(),
        },
        LocalAgent {
            name: "Bare".into(),
            command: fake_acp(),
            args: vec![],
        },
    ];
    std::fs::write(
        data.join(LOCAL_AGENTS_FILE),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    let reg = with_local_agents(builtin_registry(), &data);
    for id in ["local-my-agent", "local-bare"] {
        assert!(
            seq_providers::chat_runnable_in(&reg, id),
            "{id} is runnable"
        );
    }
    assert!(!seq_providers::chat_runnable_in(&reg, "local-nobody"));

    let row = reg.provider("local-my-agent").unwrap();
    let capture = dir.0.join("argv.txt");
    let account = AccountEnv {
        account_id: "acc_local".into(),
        provider: row.id.clone(),
        config_dir: dir.0.clone(),
        env: vec![
            ("HOME".to_string(), dir.0.to_string_lossy().into_owned()),
            (
                "FAKE_ARG_CAPTURE".to_string(),
                capture.to_string_lossy().into_owned(),
            ),
        ]
        .into(),
    };
    let mut spec = SessionSpec::new(&row.bin[0], account);
    spec.args = seq_providers::acp_args_in(&reg, &row.id).unwrap().to_vec();
    spec.cwd = dir.0.clone();
    let mut s = seq_providers::open(isolated(spec))
        .await
        .expect("the local agent starts");
    s.prompt("hello").await.unwrap();
    let mut text = String::new();
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
            .await
            .expect("an event within 30 s")
            .expect("events open");
        match ev {
            AgentEvent::Text { delta, .. } => text.push_str(&delta),
            AgentEvent::Done { .. } => break,
            AgentEvent::Exit { .. } => panic!("the agent exited; text so far: {text}"),
            _ => {}
        }
    }
    assert!(!text.is_empty(), "the turn streamed text");
    s.close().await;
    // Each argument reached the agent as one argv word, unchanged, and no shell ran any of them.
    assert_eq!(std::fs::read_to_string(&capture).unwrap(), args.join("\n"));
    for f in ["PWN", "PWN2", "PWN3", "PWN4"] {
        assert!(
            !dir.0.join(f).exists(),
            "{f} was created: a shell read an argument"
        );
    }
}
