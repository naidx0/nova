//! `Api::plugin_install` and `plugin_uninstall`: a plugin folder installs as a connector enabled for no agent, and
//! uninstalls clean. Fixtures only: an in-memory store, a throwaway data folder and debug vault profile.
use seq_shell::Api;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::connectors::{Place, SecretValue};
use sequence_core::sync::Mutex;
use serde_json::json;
#[cfg(unix)]
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Arc;

static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn api() -> Api {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    Api {
        store: Arc::new(Mutex::new(sequence_core::Store::memory_db().unwrap())),
        trace_db_path: None,
        hub,
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    }
}

fn folder(dir: &std::path::Path) {
    let body = b"#!/bin/sh\n";
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/plugin"), body).unwrap();
    let sha: String = Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let m = json!({
        "id": "example", "name": "Example Plugin", "version": "1",
        "tools": [{"name": "look", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": ["API_KEY"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": sha}]
    });
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

#[tokio::test]
async fn a_plugin_installs_enabled_for_no_agent_and_uninstalls_clean() {
    let _one = ENV.lock().await;
    let (profile, data, src) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    std::env::set_var("SEQUENCE_DATA", data.path());
    folder(src.path());
    let api = api();
    let dir = src.path().to_string_lossy().into_owned();
    let key = vec![SecretValue {
        key: "API_KEY".into(),
        value: "s3cret".into(),
        place: Place::Env,
    }];

    // No secret given: refused, nothing left behind.
    assert!(api.plugin_install(dir.clone(), None).await.is_err());
    assert!(!data.path().join("plugins").join("example").exists());
    assert!(api.connectors_list(None).unwrap().connectors.is_empty());

    let c = api.plugin_install(dir, Some(key)).await.unwrap();
    assert_eq!(c.extra["plugin"]["id"], "example");
    assert!(data.path().join("plugins/example/1/bin/plugin").is_file());
    assert_eq!(api.connectors_list(None).unwrap().connectors.len(), 1);

    assert!(api.plugin_uninstall("example".into()).unwrap().removed);
    assert!(!data.path().join("plugins/example").exists());
    assert!(api.connectors_list(None).unwrap().connectors.is_empty());
    assert!(
        !api.plugin_uninstall("example".into()).unwrap().removed,
        "a second uninstall finds nothing"
    );
}

/// A git source installs through the same verified path: a local `*.git` repository is cloned into a temp folder
/// (real `git`, local files only — no network), previewed and installed like a folder.
#[tokio::test]
async fn a_plugin_installs_from_a_git_url() {
    let _one = ENV.lock().await;
    let (profile, data, work) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    std::env::set_var("SEQUENCE_DATA", data.path());
    let repo = work.path().join("plugin.git");
    std::fs::create_dir_all(&repo).unwrap();
    folder(&repo);
    let git = |args: &[&str]| {
        let mut c = std::process::Command::new("git");
        c.args(["-c", "user.email=t@t", "-c", "user.name=t"])
            .args(args)
            .current_dir(&repo);
        sequence_core::process::hide_console(&mut c);
        assert!(c.status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "--quiet"]);
    git(&["add", "-A"]);
    git(&["commit", "--quiet", "-m", "x"]);
    let url = repo.to_string_lossy().into_owned();

    let api = api();
    let p = api.plugin_preview(url.clone()).unwrap();
    assert_eq!((p.id.as_str(), p.version.as_str()), ("example", "1"));
    let key = vec![SecretValue {
        key: "API_KEY".into(),
        value: "s3cret".into(),
        place: Place::Env,
    }];
    let c = api.plugin_install(url, Some(key)).await.unwrap();
    assert_eq!(c.extra["plugin"]["id"], "example");
    assert!(data.path().join("plugins/example/1/bin/plugin").is_file());

    // A source that does not clone errors and stages nothing.
    let gone = work.path().join("gone.git").to_string_lossy().into_owned();
    assert!(api.plugin_install(gone, None).await.is_err());
}

/// A git source may name one subdirectory of the clone, `<url ending .git>:<subdir>` (the reason-plugins
/// layout: one repo, `plugins/<id>/` folders): the subdir is the install folder, verified and staged like a
/// folder, and a `kind: "events"` plugin there lands its connector and feed source rows. A subdir without a
/// `plugin.json` fails closed naming the subdir; a bad subdir is refused before any clone runs.
#[tokio::test]
async fn a_plugin_installs_from_a_git_subdir() {
    let _one = ENV.lock().await;
    let (profile, data, work) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    std::env::set_var("SEQUENCE_DATA", data.path());
    let repo = work.path().join("plugins-repo.git");
    let sub = repo.join("plugins/feedsub");
    std::fs::create_dir_all(sub.join("bin")).unwrap();
    let body = b"#!/bin/sh\n";
    std::fs::write(sub.join("bin/plugin"), body).unwrap();
    let sha: String = Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let m = json!({
        "id": "feedsub", "name": "Feed Sub", "version": "1", "kind": "events",
        "sync": {"tool": "pull", "args": {}, "map": {"id": "id", "text": "body"}},
        "tools": [{"name": "pull", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": [], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": sha}]
    });
    std::fs::write(sub.join("plugin.json"), m.to_string()).unwrap();
    // A second plugin folder in the same repo is left alone.
    std::fs::create_dir_all(repo.join("plugins/other")).unwrap();
    let git = |args: &[&str]| {
        let mut c = std::process::Command::new("git");
        c.args(["-c", "user.email=t@t", "-c", "user.name=t"])
            .args(args)
            .current_dir(&repo);
        sequence_core::process::hide_console(&mut c);
        assert!(c.status().unwrap().success(), "git {args:?}");
    };
    git(&["init", "--quiet"]);
    git(&["add", "-A"]);
    git(&["commit", "--quiet", "-m", "x"]);
    let base = repo.to_string_lossy().into_owned();
    let url = format!("{base}:plugins/feedsub");

    let api = api();
    let p = api.plugin_preview(url.clone()).unwrap();
    assert_eq!(
        (p.id.as_str(), p.kind),
        ("feedsub", seq_mcp::PluginKind::Events)
    );
    let c = api.plugin_install(url, None).await.unwrap();
    assert_eq!(c.extra["plugin"]["id"], "feedsub");
    assert!(data.path().join("plugins/feedsub/1/bin/plugin").is_file());
    let row = sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(data.path()))
        .unwrap()
        .source_named("feedsub")
        .unwrap()
        .expect("an events plugin lands a feed source");
    assert_eq!(row.kind, "events");
    assert!(row.config.contains("\"tool\":\"pull\""), "{}", row.config);

    // A subdir without plugin.json fails closed naming the subdir; nothing stages or registers.
    let e = api
        .plugin_preview(format!("{base}:plugins/other"))
        .unwrap_err();
    assert!(e.contains("plugins/other"), "{e}");
    let e = api
        .plugin_install(format!("{base}:plugins/missing"), None)
        .await
        .unwrap_err();
    assert!(e.contains("plugins/missing"), "{e}");
    // A bad subdir is refused before any clone runs.
    let e = api.plugin_preview(format!("{base}:../escape")).unwrap_err();
    assert!(e.contains("subdir"), "{e}");
    assert_eq!(api.connectors_list(None).unwrap().connectors.len(), 1);
}

/// `Api::plugin_catalog` lists the shipped entries for the picker, and an id the catalog does not have is
/// refused by name — before any clone runs, so no network.
#[tokio::test]
async fn the_catalog_lists_and_an_unknown_id_is_refused() {
    let api = api();
    let entries = api.plugin_catalog();
    let e = entries.iter().find(|e| e.id == "example").expect("example");
    assert!(!e.name.is_empty() && e.url.ends_with(":plugins/example") && !e.note.is_empty());

    let e = api.plugin_preview("zzz".into()).unwrap_err();
    assert!(e.contains("zzz"), "{e}");
    let e = api.plugin_install("zzz".into(), None).await.unwrap_err();
    assert!(e.contains("zzz"), "{e}");
}

/// A `kind: "events"` plugin folder whose staged entry is a real MCP stdio server (sh + awk:
/// answers `initialize`, ignores `initialized`, answers `tools/call` with the reply file the
/// `REPLY_FILE` secret names, so a test changes what the feed holds between passes).
#[cfg(unix)]
fn events_folder(dir: &std::path::Path) {
    let body = br#"#!/bin/sh
exec awk -v i='{"jsonrpc":"2.0","id":1,"result":{}}' -v r="$REPLY_FILE" 'NR==1{print i; fflush()} NR==3{while((getline l < r)>0) print l; close(r); fflush()}'
"#;
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/plugin"), body).unwrap();
    let sha: String = Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let m = json!({
        "id": "feedplug", "name": "Feed Plug", "version": "1", "kind": "events",
        "sync": {"tool": "pull", "args": {}, "map": {"id": "id", "title": "title", "text": "body"}},
        "tools": [{"name": "pull", "description": "Reads", "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": ["REPLY_FILE"], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": sha}]
    });
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

/// What the plugin's server holds now: the tools/call reply carrying one text part, the items JSON.
#[cfg(unix)]
fn feed_reply(events: Value) -> String {
    json!({"jsonrpc":"2.0","id":2,"result":{
        "content":[{"type":"text","text": events.to_string()}]}})
    .to_string()
}

#[cfg(unix)]
fn thread_bodies(store: &sequence_core::Store, tid: i64) -> Vec<String> {
    store
        .transcript(tid, 50)
        .unwrap()
        .into_iter()
        .map(|s| s.body)
        .collect()
}

/// The feed slice: the poll pulls the plugin's declared read tool through the connector path
/// (read-only, fail closed), stores what is new under its `events` corpus source — the cursor and
/// the dedupe — and posts each new event once to the plugin's feed thread, which the Activity feed
/// then lists like any reply. Nothing is ever sent back: the import is one way.
#[cfg(unix)]
#[tokio::test]
async fn an_events_feed_posts_each_new_event_to_its_thread_once() {
    let _one = ENV.lock().await;
    let (profile, data, src, home) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, profile.path());
    std::env::set_var("SEQUENCE_DATA", data.path());
    events_folder(src.path());
    let reply = data.path().join("reply.json");
    std::fs::write(
        &reply,
        feed_reply(json!([
            {"id": "e1", "title": "Deploy failed", "body": "run 91 is red"},
            {"id": "e2", "title": "Issue opened", "body": "refund window"}
        ])),
    )
    .unwrap();

    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    // Launch specs in the debug profile's credential store, where the feed's pull reads them.
    let mut db = sequence_core::Store::memory_db().unwrap();
    db.set_connector_specs(Arc::new(seq_shell::connectors::Vault));
    let store = Arc::new(Mutex::new(db));
    let api = Api {
        store: store.clone(),
        trace_db_path: None,
        hub: hub.clone(),
        socket: std::path::PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    };
    api.plugin_install(
        src.path().to_string_lossy().into_owned(),
        Some(vec![SecretValue {
            key: "REPLY_FILE".into(),
            value: reply.to_string_lossy().into_owned(),
            place: Place::Env,
        }]),
    )
    .await
    .unwrap();
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub,
        Arc::new(sequence_core::runs::RunRegistry::default()),
        data.path().join("approvals.sock"),
        data.path().join("seqd-not-built.exe"),
        Arc::new(seq_shell::NoEvents),
        data.path().to_path_buf(),
        home.path().to_path_buf(),
        Box::new(Vec::new),
    );

    live.events_poll_pass().await;
    let feed_tid = {
        let s = store.lock().unwrap();
        s.threads()
            .unwrap()
            .into_iter()
            .find(|t| t.title == "Feed Plug")
            .map(|t| t.id)
    }
    .expect("the first event makes the feed thread, titled by the connector");
    let bodies = thread_bodies(&store.lock().unwrap(), feed_tid);
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    assert!(bodies[0].contains("Deploy failed") && bodies[0].contains("run 91 is red"));
    // The pull is idempotent: a same answer posts nothing again.
    live.events_poll_pass().await;
    assert_eq!(
        thread_bodies(&store.lock().unwrap(), feed_tid).len(),
        2,
        "the same events are stored once"
    );
    // A third event the source did not have is one new post.
    std::fs::write(
        &reply,
        feed_reply(json!([
            {"id": "e1", "title": "Deploy failed", "body": "run 91 is red"},
            {"id": "e2", "title": "Issue opened", "body": "refund window"},
            {"id": "e3", "title": "Checks green", "body": "run 92 passed"}
        ])),
    )
    .unwrap();
    live.events_poll_pass().await;
    let bodies = thread_bodies(&store.lock().unwrap(), feed_tid);
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    assert!(bodies[2].contains("Checks green"));
    // The corpus row holds what the feed saw, keyed by the events' own ids; the Activity feed
    // lists the posts as replies under the plugin's name.
    let counts =
        sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(data.path()))
            .unwrap()
            .counts()
            .unwrap();
    assert_eq!(counts.1, 3, "three documents under the events source");
    let feed = store.lock().unwrap().activity_feed(10).unwrap();
    assert!(
        feed.iter()
            .any(|i| i.author.as_deref() == Some("plugin:feedplug")
                && i.snippet.contains("Checks green")),
        "{feed:?}"
    );
    // Fail closed: the plugin goes, its feed source goes with it, and the poll posts nothing more.
    api.plugin_uninstall("feedplug".into()).unwrap();
    live.events_poll_pass().await;
    let gone =
        sequence_core::corpus::CorpusStore::open(sequence_core::corpus::db_path(data.path()))
            .unwrap()
            .source_named("feedplug")
            .unwrap();
    assert!(gone.is_none(), "uninstall removes the feed row: {gone:?}");
    assert_eq!(thread_bodies(&store.lock().unwrap(), feed_tid).len(), 3);
}
