//! The Plugins page's subscription commands (`subscription_connectors`, `subscription_connect`,
//! `subscription_import_status`) against the fake `claude` (tests/fixtures/fake-bins/fake-claude):
//! hosted-connector detection through `claude mcp list`, the headless `-p --output-format json`
//! import into the corpus, its size cap, signed-out and missing-CLI reasons. Fake binaries only:
//! no real CLI, account, token or network.
#![cfg(unix)]
use seq_shell::subscription::{ImportStatus, SubKind};
use seq_shell::through_agents::Removal;
use seq_shell::{Api, NoEvents};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::corpus::{CorpusStore, Reader};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-sub-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(&d).unwrap()
}

/// A launcher named `claude` that runs the fixture with `env` exported.
fn fake_claude(dir: &Path, env: &[(&str, String)]) -> PathBuf {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("claude");
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A `claude` that answers `mcp list` signed in (a marker in its own config folder) with `extra` env.
fn signed(dir: &Path, extra: &[(&str, String)]) -> PathBuf {
    let cfg = dir.join("claude-config");
    fs::create_dir_all(&cfg).unwrap();
    fs::write(cfg.join(".signed-in"), "").unwrap();
    let mut env = vec![("CLAUDE_CONFIG_DIR", cfg.to_string_lossy().into_owned())];
    env.extend(extra.iter().cloned());
    fake_claude(dir, &env)
}

fn detected(path: PathBuf) -> DetectedCli {
    DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path,
    }
}

struct Rig {
    api: Arc<Api>,
    data: PathBuf,
    home: PathBuf,
    dir: PathBuf,
}

fn rig(tag: &str, clis: Vec<DetectedCli>) -> Rig {
    let dir = dir(tag);
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let (data, home) = (dir.join("data"), dir.join("home"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&home).unwrap();
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd"),
        Arc::new(NoEvents),
        data.clone(),
        home.clone(),
        Box::new(move || clis.clone()),
    );
    let api = Arc::new(Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    Rig {
        api,
        data,
        home,
        dir,
    }
}

async fn settled(api: &Api, task: &str) -> ImportStatus {
    let t0 = Instant::now();
    loop {
        let st = api.subscription_import_status(task.into()).unwrap();
        if st.state != "running" {
            return st;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "import never settled: {st:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

const SLACK_LINE: &str = "claude_ai_Slack: https://claude.ai/api/mcp/slack (HTTP) - Connected";

#[tokio::test]
async fn detects_hosted_connectors_from_mcp_list() {
    let env_dir = dir("detect-env");
    let claude = signed(
        &env_dir,
        &[(
            "FAKE_MCP_LIST",
            format!("{SLACK_LINE}\nclaude_ai_GitHub: https://claude.ai/api/mcp/github (HTTP) - Connected\nlocal-fs: /usr/bin/fs (stdio) - Connected"),
        )],
    );
    let r = rig("detect", vec![detected(claude)]);
    let scan = r.api.subscription_connectors().await.unwrap();
    assert_eq!(scan.reason, None, "{:?}", scan.reason);
    let ids: Vec<&str> = scan.connectors.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["claude:slack", "claude:github"], "{ids:?}");
    let slack = &scan.connectors[0];
    assert_eq!(slack.name, "Slack");
    assert_eq!(slack.source, "claude");
    assert_eq!(slack.kind, SubKind::Slack);
    assert!(!slack.connected);
    assert_eq!(slack.imported_at, None);
    assert_eq!(scan.connectors[1].kind, SubKind::GitHub);
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

#[tokio::test]
async fn logged_out_cli_gives_an_empty_list_with_a_reason() {
    let env_dir = dir("out-env");
    let claude = fake_claude(
        &env_dir,
        &[(
            "FAKE_MCP_LIST_ERR",
            "Not logged in. Please run /login.".into(),
        )],
    );
    let r = rig("out", vec![detected(claude)]);
    let scan = r.api.subscription_connectors().await.unwrap();
    assert!(scan.connectors.is_empty(), "{:?}", scan.connectors);
    assert!(
        scan.reason.as_deref().unwrap_or("").contains("Claude Code"),
        "{:?}",
        scan.reason
    );
    // No CLI at all: still an empty list plus why, never an error.
    let r2 = rig("none", vec![]);
    let scan = r2.api.subscription_connectors().await.unwrap();
    assert!(scan.connectors.is_empty());
    assert!(
        scan.reason
            .as_deref()
            .unwrap_or("")
            .contains("not installed"),
        "{:?}",
        scan.reason
    );
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&r2.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

#[tokio::test]
async fn connect_imports_slack_channels_from_fake_json() {
    let env_dir = dir("connect-env");
    let argv = env_dir.join("argv.log");
    let claude = signed(
        &env_dir,
        &[
            ("FAKE_MCP_LIST", SLACK_LINE.into()),
            (
                "FAKE_IMPORT_RESULT",
                serde_json::json!({"items":[
                    {"id":"C1","title":"#general","author":"","ts":1700000001000_i64,"url":"","text":"ana: standup at 9\nmax: on it"},
                    {"id":"C2","title":"#random","author":"","ts":1700000002000_i64,"url":"","text":"bot: deploy done"}
                ]})
                .to_string(),
            ),
            ("FAKE_ARG_CAPTURE", argv.to_string_lossy().into_owned()),
        ],
    );
    let r = rig("connect", vec![detected(claude)]);
    let task = r
        .api
        .subscription_connect("claude:slack".into())
        .await
        .unwrap();
    let st = settled(&r.api, &task).await;
    assert_eq!(st.state, "done", "{st:?}");
    assert_eq!(st.docs, 2, "{st:?}");
    // The CLI ran headless with only that connector's tools allowed (read before the re-scan:
    // subscription_connectors runs `mcp list` again, which overwrites the one-line argv log).
    let argv = fs::read_to_string(&argv).unwrap();
    assert!(argv.contains("-p"), "{argv}");
    assert!(argv.contains("--output-format"), "{argv}");
    assert!(argv.contains("--allowedTools"), "{argv}");
    assert!(argv.contains("mcp__claude_ai_Slack"), "{argv}");
    // The rows landed in the company corpus, one document per channel.
    let corpus = CorpusStore::open(sequence_core::corpus::db_path(&r.data)).unwrap();
    let (sources, docs, _chunks, _vec) = corpus.counts().unwrap();
    assert_eq!((sources, docs), (1, 2));
    let found = corpus
        .search("standup", &Reader::default(), None, 2000)
        .unwrap();
    assert!(
        found.hits.iter().any(|h| h.title.contains("#general")),
        "{:?}",
        found.hits
    );
    // Its record is a real connector row, enabled for nobody, and it knows when it imported.
    let scan = r.api.subscription_connectors().await.unwrap();
    let slack = scan
        .connectors
        .iter()
        .find(|c| c.id == "claude:slack")
        .unwrap();
    assert!(slack.connected, "{slack:?}");
    assert!(slack.imported_at.is_some(), "{slack:?}");
    let row = r
        .api
        .store
        .lock()
        .unwrap()
        .connectors()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Slack")
        .unwrap();
    assert!(row.providers.is_empty(), "{row:?}");
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

#[tokio::test]
async fn a_malformed_answer_imports_nothing() {
    let env_dir = dir("bad-env");
    let claude = signed(
        &env_dir,
        &[
            ("FAKE_MCP_LIST", SLACK_LINE.into()),
            (
                "FAKE_IMPORT_RESULT",
                "I could not reach Slack, so here is a poem instead.".into(),
            ),
        ],
    );
    let r = rig("bad", vec![detected(claude)]);
    let task = r
        .api
        .subscription_connect("claude:slack".into())
        .await
        .unwrap();
    let st = settled(&r.api, &task).await;
    assert_eq!(st.state, "failed", "{st:?}");
    assert_eq!(st.docs, 0);
    assert!(st.detail.contains("JSON"), "{:?}", st.detail);
    let corpus = CorpusStore::open(sequence_core::corpus::db_path(&r.data)).unwrap();
    let (sources, docs, _c, _v) = corpus.counts().unwrap();
    assert_eq!((sources, docs), (0, 0));
    // The connect itself stands; imported_at stays empty.
    let scan = r.api.subscription_connectors().await.unwrap();
    let slack = scan
        .connectors
        .iter()
        .find(|c| c.id == "claude:slack")
        .unwrap();
    assert!(slack.connected);
    assert_eq!(slack.imported_at, None);
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

#[tokio::test]
async fn import_is_size_capped() {
    let env_dir = dir("cap-env");
    let items: Vec<serde_json::Value> = (0..250)
        .map(|i| {
            serde_json::json!({"id":format!("C{i}"),"title":format!("#room-{i}"),"author":"","ts":0,"url":"","text":"hello"})
        })
        .collect();
    let claude = signed(
        &env_dir,
        &[
            ("FAKE_MCP_LIST", SLACK_LINE.into()),
            (
                "FAKE_IMPORT_RESULT",
                serde_json::json!({"items": items}).to_string(),
            ),
        ],
    );
    let r = rig("cap", vec![detected(claude)]);
    let task = r
        .api
        .subscription_connect("claude:slack".into())
        .await
        .unwrap();
    let st = settled(&r.api, &task).await;
    assert_eq!(st.state, "done", "{st:?}");
    assert_eq!(st.docs, 100, "{st:?}");
    let corpus = CorpusStore::open(sequence_core::corpus::db_path(&r.data)).unwrap();
    let (_s, docs, _c, _v) = corpus.counts().unwrap();
    assert_eq!(docs, 100);
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

#[tokio::test]
async fn nothing_reads_the_cli_credential_files() {
    let env_dir = dir("creds-env");
    let canary = "PLANTED-CREDENTIAL-CANARY-4f2a";
    // The files a real CLI keeps its sign-in under, planted where they live; only the CLI may touch them.
    let cfg = env_dir.join("claude-config");
    fs::create_dir_all(&cfg).unwrap();
    fs::write(
        cfg.join("credential.canary"),
        format!("{{\"token\":\"{canary}\"}}"),
    )
    .unwrap();
    let claude = fake_claude(
        &env_dir,
        &[
            ("CLAUDE_CONFIG_DIR", cfg.to_string_lossy().into_owned()),
            ("FAKE_MCP_LIST", SLACK_LINE.into()),
            (
                "FAKE_IMPORT_RESULT",
                serde_json::json!({"items":[{"id":"C1","title":"#general","author":"","ts":0,"url":"","text":"hi"}]})
                    .to_string(),
            ),
        ],
    );
    let r = rig("creds", vec![detected(claude)]);
    fs::create_dir_all(r.home.join(".claude")).unwrap();
    fs::write(
        r.home.join(".claude").join("credential.canary"),
        format!("{{\"token\":\"{canary}\"}}"),
    )
    .unwrap();
    let task = r
        .api
        .subscription_connect("claude:slack".into())
        .await
        .unwrap();
    let st = settled(&r.api, &task).await;
    assert_eq!(st.state, "done", "{st:?}");
    // The canary reached nothing we kept: not the corpus, not the connector row, not the status.
    let corpus = CorpusStore::open(sequence_core::corpus::db_path(&r.data)).unwrap();
    let found = corpus
        .search("PLANTED", &Reader::default(), None, 4000)
        .unwrap();
    assert!(found.hits.is_empty(), "{:?}", found.hits);
    let rows = serde_json::to_string(&r.api.store.lock().unwrap().connectors().unwrap()).unwrap();
    assert!(!rows.contains(canary));
    assert!(!serde_json::to_string(&st).unwrap().contains(canary));
    // And the module never names one of the files (the names the tos guards ban elsewhere).
    let src =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/subscription.rs"))
            .unwrap();
    for bad in [
        ".credentials.json",
        "auth.json",
        "oauth_creds",
        "Claude Code-credentials",
    ] {
        assert!(!src.contains(bad), "subscription.rs names {bad}");
    }
    fs::remove_dir_all(&r.dir).unwrap();
    fs::remove_dir_all(&env_dir).unwrap();
}

/// Google services connect through the person's agents. Tools reads which Google services come through Claude
/// from the CLI's own `mcp list`, run as Nova runs it: a real capture (tests/fixtures/claude/mcp-list.txt) names them
/// "claude.ai Gmail", and all three read as connected via Claude. Signed out, or with no CLI, nothing is.
#[tokio::test]
async fn tools_read_the_google_services_claude_connects() {
    let env_dir = dir("through-env");
    let list = include_str!("../../../tests/fixtures/claude/mcp-list.txt").trim_end();
    let r = rig(
        "through",
        vec![detected(signed(
            &env_dir,
            &[("FAKE_MCP_LIST", list.into())],
        ))],
    );
    let through = r.api.tools_through().await;
    assert_eq!(
        through,
        [
            ("gmail", "claude"),
            ("drive", "claude"),
            ("calendar", "claude")
        ]
    );
    let out_dir = dir("through-out-env");
    let out = fake_claude(
        &out_dir,
        &[(
            "FAKE_MCP_LIST_ERR",
            "Not logged in. Please run /login.".into(),
        )],
    );
    assert!(rig("through-out", vec![detected(out)])
        .api
        .tools_through()
        .await
        .is_empty());
    assert!(rig("through-none", vec![])
        .api
        .tools_through()
        .await
        .is_empty());
    for d in [
        &r.dir,
        &env_dir,
        &out_dir,
        &dir("through-out"),
        &dir("through-none"),
    ] {
        let _ = fs::remove_dir_all(d);
    }
}

/// Codex connects through its own MCP config; any connector found through any agent shows, one connected via
/// Claude and via Codex shows both, and the choice is saved. Codex's own `config.toml` (a fixture under the
/// rig's home) sets up Gmail and Calendar; with Claude's three, each service lists every agent it comes through, and
/// Connect's pick moves that agent first. With no Claude CLI, Codex's alone still show.
#[tokio::test]
async fn tools_read_codex_services_too_and_keep_the_pick() {
    let codex = include_str!("../../../tests/fixtures/codex/config-google.toml");
    let env_dir = dir("through-codex-env");
    let list = include_str!("../../../tests/fixtures/claude/mcp-list.txt").trim_end();
    let r = rig(
        "through-codex",
        vec![detected(signed(
            &env_dir,
            &[("FAKE_MCP_LIST", list.into())],
        ))],
    );
    fs::create_dir_all(r.home.join(".codex")).unwrap();
    fs::write(r.home.join(".codex/config.toml"), codex).unwrap();
    assert_eq!(
        r.api.tools_through().await,
        [
            ("gmail", "claude"),
            ("gmail", "codex"),
            ("drive", "claude"),
            ("calendar", "claude"),
            ("calendar", "codex")
        ]
    );
    // The pick answers where the person adds the service: the agent's own connectors page.
    assert_eq!(
        r.api
            .tools_through_pick("gmail".into(), "codex".into())
            .unwrap(),
        "https://chatgpt.com/#settings/Connectors"
    );
    let through = r.api.tools_through().await;
    assert_eq!(
        &through[..2],
        [("gmail", "codex"), ("gmail", "claude")],
        "the pick leads"
    );
    assert_eq!(
        &through[3..],
        [("calendar", "claude"), ("calendar", "codex")]
    );
    // Slack became a service agents bring (#96); the name no service has is the one to refuse.
    assert!(r
        .api
        .tools_through_pick("nowhere".into(), "codex".into())
        .is_err());
    assert!(r
        .api
        .tools_through_pick("gmail".into(), "nobody".into())
        .is_err());

    let alone = rig("through-codex-alone", vec![]);
    fs::create_dir_all(alone.home.join(".codex")).unwrap();
    fs::write(alone.home.join(".codex/config.toml"), codex).unwrap();
    assert_eq!(
        alone.api.tools_through().await,
        [("gmail", "codex"), ("calendar", "codex")]
    );
    for d in [&r.dir, &env_dir, &alone.dir] {
        let _ = fs::remove_dir_all(d);
    }
}

/// A launcher named `codex` that runs the fixture with `env` exported.
fn fake_codex(dir: &Path, env: &[(&str, String)]) -> PathBuf {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins/fake-codex");
    let path = dir.join("codex");
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A fake home with two agents: Claude Code's own config (`.claude.json`: gmail and figma) and Codex's
/// (`config.toml`, the fixture: gmail, google-calendar and figma), each CLI a fake.
struct TwoAgents {
    r: Rig,
    env_dir: PathBuf,
    claude_json: PathBuf,
    codex_toml: PathBuf,
}

fn two_agents(tag: &str) -> TwoAgents {
    let env_dir = dir(&format!("{tag}-env"));
    let claude = signed(&env_dir, &[]);
    let codex = fake_codex(&env_dir, &[]);
    let claude_json = env_dir.join("claude-config/.claude.json");
    fs::write(
        &claude_json,
        "{\n  \"numStartups\": 3,\n  \"mcpServers\": {\n    \"gmail\": {\"type\": \"http\", \"url\": \"https://gmailmcp.googleapis.com/mcp/v1\"},\n    \"figma\": {\"type\": \"http\", \"url\": \"https://mcp.figma.com/mcp\"}\n  }\n}\n",
    )
    .unwrap();
    let codex_cli = DetectedCli {
        kind: "codex".into(),
        name: "codex".into(),
        path: codex,
    };
    let r = rig(tag, vec![detected(claude), codex_cli]);
    let codex_toml = r.home.join(".codex/config.toml");
    fs::create_dir_all(r.home.join(".codex")).unwrap();
    fs::write(
        &codex_toml,
        include_str!("../../../tests/fixtures/codex/config-google.toml"),
    )
    .unwrap();
    TwoAgents {
        r,
        env_dir,
        claude_json,
        codex_toml,
    }
}

/// A `config.toml` cut where each table starts (the lines before the first are the first part).
fn tables(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for l in text.split_inclusive('\n') {
        if l.starts_with('[') {
            out.push(String::new());
        }
        out.last_mut().unwrap().push_str(l);
    }
    out
}

/// Codex lost Gmail and nothing else: Claude's config byte for byte as `claude` was, Codex's gmail table gone, and
/// every other part of Codex's config (its model line, google-calendar, figma) still there word for word.
fn only_codex_lost_gmail(h: &TwoAgents, claude: &[u8], codex: &str) -> Result<(), String> {
    if fs::read(&h.claude_json).unwrap() != claude {
        return Err("Claude's config changed".into());
    }
    let now = fs::read_to_string(&h.codex_toml).unwrap();
    if now.contains("[mcp_servers.gmail]") {
        return Err("Codex still has gmail".into());
    }
    let others: Vec<String> = tables(codex)
        .into_iter()
        .filter(|t| !t.starts_with("[mcp_servers.gmail]"))
        .collect();
    match others.iter().find(|t| !now.contains(t.as_str())) {
        Some(t) => Err(format!("Codex lost more than gmail: {t:?}")),
        None => Ok(()),
    }
}

/// Manage's delete of just Claude or Codex means exactly that one. In a fake home
/// with both agents' own configs, removing Codex from Gmail runs Codex's own `mcp remove` on its gmail entry alone:
/// Claude's config is byte-identical, Codex's other servers are as they were, and Gmail still comes through Claude.
/// Removing Claude from Gmail then takes Claude's own gmail entry out and leaves Codex's config untouched. The control:
/// a remove that clears Gmail from every agent fails the same check. A claude.ai connector (the person's account) and
/// Antigravity answer with their page and touch nothing.
#[tokio::test]
async fn removing_one_agent_from_a_service_removes_only_its_own_entry() {
    let h = two_agents("remove-one");
    let api = &h.r.api;
    assert_eq!(
        api.tools_through().await,
        [
            ("gmail", "claude"),
            ("gmail", "codex"),
            ("calendar", "codex")
        ],
        "both agents bring Gmail; Codex brings Calendar"
    );
    let claude = fs::read(&h.claude_json).unwrap();
    let codex = fs::read_to_string(&h.codex_toml).unwrap();
    assert_eq!(
        api.tools_through_remove("gmail".into(), "codex".into())
            .await,
        Ok(Removal::Removed)
    );
    only_codex_lost_gmail(&h, &claude, &codex).unwrap();
    assert_eq!(
        api.tools_through().await,
        [("gmail", "claude"), ("calendar", "codex")],
        "Gmail still comes through Claude"
    );

    let codex_now = fs::read(&h.codex_toml).unwrap();
    assert_eq!(
        api.tools_through_remove("gmail".into(), "claude".into())
            .await,
        Ok(Removal::Removed)
    );
    assert_eq!(
        fs::read(&h.codex_toml).unwrap(),
        codex_now,
        "Codex's config untouched"
    );
    let cfg: serde_json::Value =
        serde_json::from_slice(&fs::read(&h.claude_json).unwrap()).unwrap();
    let left: Vec<&String> = cfg["mcpServers"].as_object().unwrap().keys().collect();
    assert_eq!(left, ["figma"], "Claude keeps its other server");
    assert_eq!(api.tools_through().await, [("calendar", "codex")]);

    // Control: a version that clears Gmail for every agent is caught by the same check.
    let c = two_agents("remove-all");
    let (claude, codex) = (
        fs::read(&c.claude_json).unwrap(),
        fs::read_to_string(&c.codex_toml).unwrap(),
    );
    for agent in ["claude", "codex"] {
        c.r.api
            .tools_through_remove("gmail".into(), agent.into())
            .await
            .unwrap();
    }
    assert_eq!(
        only_codex_lost_gmail(&c, &claude, &codex),
        Err("Claude's config changed".into()),
        "control: clearing Gmail for everyone is caught"
    );

    // A claude.ai connector lives on the person's account: its page, and nothing is run.
    let env_dir = dir("remove-hosted-env");
    let list = include_str!("../../../tests/fixtures/claude/mcp-list.txt").trim_end();
    let hosted = rig(
        "remove-hosted",
        vec![detected(signed(
            &env_dir,
            &[("FAKE_MCP_LIST", list.into())],
        ))],
    );
    assert_eq!(
        hosted
            .api
            .tools_through_remove("gmail".into(), "claude".into())
            .await,
        Ok(Removal::OnPage("https://claude.ai/settings/connectors"))
    );
    assert_eq!(
        hosted
            .api
            .tools_through_remove("gmail".into(), "antigravity".into())
            .await,
        Ok(Removal::OnPage("https://antigravity.google/docs/mcp"))
    );
    // Slack became a service agents bring (#96); the name no service has is the one to refuse.
    assert!(hosted
        .api
        .tools_through_remove("nowhere".into(), "codex".into())
        .await
        .is_err());
    for d in [
        &h.r.dir,
        &h.env_dir,
        &c.r.dir,
        &c.env_dir,
        &hosted.dir,
        &env_dir,
    ] {
        let _ = fs::remove_dir_all(d);
    }
}
