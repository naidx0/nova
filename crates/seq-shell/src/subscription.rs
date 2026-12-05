//! The Plugins page's subscription connectors (p1): the connectors the person's AI subscriptions
//! already carry — claude.ai-hosted servers the CLI's own `claude mcp list` reports, and the MCP
//! servers Codex's and Cursor's own config files hold (`mcp_import`). "Connect" marks the connector
//! as Nova's in the connectors store and starts a background import that asks the person's own CLI
//! headless (`claude -p ... --output-format json`, only that connector's tools allowed) for its rows,
//! kept in the company corpus. The CLI is only ever spawned; its own files are never read.
use crate::{mcp_import, Api, R};
use sequence_core::connectors::{self as cx, Connector, Draft, Kind};
use sequence_core::corpus::{self, CorpusStore, Document};
use sequence_core::process::run_bounded;
use sequence_core::sync::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// `claude mcp list` gets this long to answer, the import call this long to pull its rows.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(120);
/// Output caps: the list, and the import's whole answer.
const LIST_MAX: usize = 64 * 1024;
const IMPORT_MAX: usize = 4 << 20;
/// Documents one import keeps at most.
const DOCS_MAX: usize = 100;
/// The corpus kind of a pushed subscription import: no adapter pulls it, `sync_all` leaves it alone.
pub const CORPUS_KIND: &str = "subscription";
/// The name a claude.ai-hosted connector carries in `claude mcp list`.
const HOSTED_PREFIX: &str = "claude_ai_";
/// The small model the import call runs on: connector schemas load into every headless call.
const IMPORT_MODEL: &str = "haiku";

/// What a subscription connector is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SubKind {
    Slack,
    GitHub,
    Gmail,
    Drive,
    Calendar,
    Other,
}

/// One connector a person's AI subscription already carries, as the Plugins page lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SubConnector {
    /// "<source>:<name slug>", what [`Api::subscription_connect`] takes.
    pub id: String,
    pub name: String,
    /// "claude", "codex" or "cursor": whose subscription (or config) it came from.
    pub source: &'static str,
    pub kind: SubKind,
    /// Nova connected it: the connectors store holds its record.
    pub connected: bool,
    /// "ready" when the CLI can call it now; "ask_to_connect" when the CLI lists it but its own
    /// status says it is not connected (the person connects it inside the CLI first).
    pub state: &'static str,
    /// When its import last ran to the end, milliseconds since 1970.
    pub imported_at: Option<i64>,
}

/// The page's read: what was detected, and why a source gave nothing.
#[derive(Debug, Default, Serialize)]
pub struct SubScan {
    pub connectors: Vec<SubConnector>,
    /// Why a source reported nothing ("Claude Code is not installed", "Sign in to Claude Code"):
    /// a string next to the list, never an error that blocks the page.
    pub reason: Option<String>,
}

/// One import task's state, as `subscription_import_status` reports it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportStatus {
    pub task: String,
    /// The connector id (as `subscription_connectors` gave it) this task imports.
    pub connector: String,
    /// "running", "done" or "failed".
    pub state: &'static str,
    /// Plain words: what landed, or why nothing did.
    pub detail: String,
    /// Documents the import stored.
    pub docs: usize,
    /// When it settled, milliseconds since 1970.
    pub done_at: Option<i64>,
}

/// The imports this process started, by task id, so `subscription_import_status` reads any of them.
static IMPORTS: LazyLock<Mutex<BTreeMap<String, ImportStatus>>> = LazyLock::new(Mutex::default);
static NEXT_TASK: AtomicU64 = AtomicU64::new(1);

fn now() -> i64 {
    crate::routines::now_ms()
}

/// The name the row stores for "is this Nova connector the subscription one": `id` as the page gave it.
fn sub_tag(c: &Connector) -> Option<&Value> {
    c.extra.get("subscription")
}

fn imported_at(c: &Connector) -> Option<i64> {
    sub_tag(c)?.get("imported_at")?.as_i64()
}

fn kind_of(name: &str) -> SubKind {
    let n = name.to_ascii_lowercase();
    if n.contains("slack") {
        SubKind::Slack
    } else if n.contains("github") {
        SubKind::GitHub
    } else if n.contains("gmail") {
        SubKind::Gmail
    } else if n.contains("drive") {
        SubKind::Drive
    } else if n.contains("calendar") {
        SubKind::Calendar
    } else {
        SubKind::Other
    }
}

/// The detected `claude` binary, when there is one.
fn claude_cli(live: &crate::live::Live) -> Option<PathBuf> {
    live.detected()
        .into_iter()
        .find(|c| c.kind == "claude")
        .map(|c| c.path)
}

/// One `name: target (transport) - status` line of `claude mcp list` that names a hosted connector:
/// (server name without the `claude_ai_` prefix, its URL, whether the CLI calls it connected). Claude Code names
/// them "claude.ai Google Drive" (older builds `claude_ai_Google_Drive`); both read as `Google_Drive`, the name its
/// tools carry.
pub(crate) fn hosted_line(line: &str) -> Option<(String, String, bool)> {
    let (name, rest) = line.split_once(':')?;
    let name = name.trim();
    let server = match name.strip_prefix(HOSTED_PREFIX) {
        Some(s) => s.to_string(),
        None => name.strip_prefix("claude.ai ")?.trim().replace(' ', "_"),
    };
    if server.is_empty() {
        return None;
    }
    let (url, connected) = target_status(rest)?;
    Some((server, url, connected))
}

/// One line of `claude mcp list` that names a server in Claude Code's own config, not a claude.ai connector: (its
/// name, as `claude mcp remove` takes it, its URL or command, whether the CLI calls it connected).
pub(crate) fn own_line(line: &str) -> Option<(String, String, bool)> {
    let (name, rest) = line.split_once(':')?;
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_whitespace) || name.starts_with(HOSTED_PREFIX) {
        return None;
    }
    let (url, connected) = target_status(rest)?;
    Some((name.to_string(), url, connected))
}

/// A list line's target, its URL or command without the transport, and whether its status is connected.
fn target_status(rest: &str) -> Option<(String, bool)> {
    // The status follows the last " - "; a bare dash inside the URL never parses as one.
    let (target, status) = rest.rsplit_once(" - ")?;
    let connected = status
        .trim()
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .eq_ignore_ascii_case("connected");
    let target = target.trim();
    let url = match target.rsplit_once('(') {
        Some((u, _)) => u.trim().to_string(),
        None => target.to_string(),
    };
    Some((url, connected))
}

/// `claude_ai_Google_Calendar` is shown as "Google Calendar".
pub(crate) fn display_name(server: &str) -> String {
    server.replace('_', " ")
}

/// The CLI's own `mcp list` output, or the last line it failed with.
async fn mcp_list(claude: PathBuf, cwd: PathBuf) -> Result<String, String> {
    run_cli(claude, &["mcp", "list"], &[], cwd).await
}

/// An agent CLI's own command (`mcp list`, `mcp remove <name>`) with `env` set, bounded as `mcp list` is: its output,
/// or the last line it failed with.
pub(crate) async fn run_cli(
    bin: PathBuf,
    args: &[&str],
    env: &[(&str, PathBuf)],
    cwd: PathBuf,
) -> Result<String, String> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let env: Vec<(String, PathBuf)> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    crate::rt::spawn_blocking(move || {
        let mut c = std::process::Command::new(bin);
        c.args(&args).envs(env).current_dir(cwd);
        sequence_core::process::hide_console(&mut c);
        let out = run_bounded(c, LIST_TIMEOUT, LIST_MAX)
            .map_err(|e| format!("it could not start: {e}"))?;
        if out.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        let said = String::from_utf8_lossy(&out.stderr)
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| {
                if out.timed_out {
                    "it did not answer in time".into()
                } else {
                    "the list failed".into()
                }
            });
        Err(said)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The hosted connectors `claude mcp list` reports, or why it gave none.
pub(crate) async fn hosted(
    live: &crate::live::Live,
) -> (Vec<(String, String, bool)>, Option<String>) {
    match claude_list(live).await {
        Ok(text) => (text.lines().filter_map(hosted_line).collect(), None),
        Err(e) => (vec![], Some(e)),
    }
}

/// Claude Code's own `mcp list`, every line of it, or why there is none.
pub(crate) async fn claude_list(live: &crate::live::Live) -> Result<String, String> {
    let bin = claude_cli(live).ok_or("Claude Code is not installed.")?;
    mcp_list(bin, live.data.clone())
        .await
        .map_err(|e| format!("Claude Code: {e}"))
}

/// The connectors Codex's and Cursor's own config files hold, through the existing import scan.
fn config_rows(
    live: &crate::live::Live,
    existing: &[Connector],
) -> (Vec<SubConnector>, Vec<String>) {
    let env = |k: &str| std::env::var(k).ok();
    let codex_home = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let mut out = vec![];
    let mut reasons = vec![];
    for source in [mcp_import::Source::Codex, mcp_import::Source::Cursor] {
        let scan = mcp_import::scan(
            source,
            &source.path(&live.home, codex_home.as_deref()),
            &env,
            existing,
        );
        out.extend(scan.servers.iter().map(|f| {
            SubConnector {
                id: format!("{}:{}", source.id(), cx::slug(&f.name)),
                name: f.name.clone(),
                source: source.id(),
                kind: kind_of(&f.name),
                connected: existing
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&f.name)),
                state: "ready",
                imported_at: existing
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(&f.name))
                    .and_then(imported_at),
            }
        }));
        if let Some(e) = scan.error {
            reasons.push(format!("{}: {e}", source.label()));
        }
    }
    (out, reasons)
}

/// What the import asks the CLI for, by kind. The answer's shape never varies.
fn prompt_for(kind: SubKind, name: &str) -> String {
    let task = match kind {
        SubKind::Slack => "list my Slack channels, one item per channel, its text the most recent messages as \"author: message\" lines",
        SubKind::GitHub => "list my GitHub repositories, one item per repository, its text its description and recent activity",
        SubKind::Gmail => "list my most recent email threads, one item per thread, its text the subject and a short summary",
        SubKind::Drive => "list my most recent files, one item per file, its text a short summary of what it holds",
        SubKind::Calendar => "list my upcoming calendar events, one item per event, its text the title, time and attendees",
        SubKind::Other => "list what you can reach through this connector, one item per thing",
    };
    format!(
        "Using your {name} connector tools only, {task}. Answer with only a JSON object, no other \
         text: {{\"items\":[{{\"id\":\"a stable id\",\"title\":\"...\",\"author\":\"...\",\"ts\":0,\
         \"url\":\"...\",\"text\":\"...\"}}]}}, at most {DOCS_MAX} items, ts in milliseconds since \
         1970 (0 when unknown)."
    )
}

/// The `{"items":[...]}` the model was asked for, as documents; markdown fences around it are dropped.
fn items_of(text: &str) -> Result<Vec<Document>, String> {
    let t = text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let v: Value = crate::json_from_str(t).map_err(|_| "the answer was not JSON".to_string())?;
    let items = v["items"]
        .as_array()
        .ok_or("the JSON answer holds no items list")?;
    Ok(items
        .iter()
        .take(DOCS_MAX)
        .enumerate()
        .map(|(i, it)| {
            let s = |k: &str| it[k].as_str().unwrap_or_default().to_string();
            let id = s("id");
            Document {
                ext_id: if id.is_empty() {
                    format!("item-{i}")
                } else {
                    id
                },
                title: sequence_core::proof::redact_secrets(&s("title")),
                author: s("author"),
                ts: it["ts"].as_i64().unwrap_or(0),
                url: s("url"),
                acl: String::new(),
                text: sequence_core::proof::redact_secrets(&s("text")),
            }
        })
        .collect())
}

/// The whole import on a blocking thread: the headless call, the parse, the corpus write, then the
/// connector row's `imported_at`. Its status answers `subscription_import_status` after.
#[allow(clippy::too_many_arguments)]
fn import_blocking(
    task: String,
    connector: String,
    connector_row: String,
    server: String,
    kind: SubKind,
    name: String,
    claude: PathBuf,
    store: Arc<Mutex<sequence_core::Store>>,
    data: PathBuf,
) -> ImportStatus {
    let settled = |state: &'static str, detail: String, docs: usize| ImportStatus {
        task: task.clone(),
        connector: connector.clone(),
        state,
        detail,
        docs,
        done_at: Some(now()),
    };
    let fail = |detail: String| settled("failed", detail, 0);
    let mut c = std::process::Command::new(claude);
    c.args([
        "-p".to_string(),
        prompt_for(kind, &name),
        "--output-format".into(),
        "json".into(),
        "--allowedTools".into(),
        format!("mcp__{}", server.replace(' ', "_")),
        "--model".into(),
        IMPORT_MODEL.into(),
    ])
    .current_dir(&data);
    sequence_core::process::hide_console(&mut c);
    let out = match run_bounded(c, IMPORT_TIMEOUT, IMPORT_MAX) {
        Ok(o) => o,
        Err(e) => return fail(format!("Claude Code could not start: {e}")),
    };
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.success() {
        let said = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if out.timed_out {
                    "the import call did not answer in time".into()
                } else {
                    "the import call failed".into()
                }
            });
        return fail(format!("Claude Code: {said}"));
    }
    // The result object is the whole answer; anything extra the CLI printed is not parsed.
    let line = stdout
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default();
    let answer: Value = match crate::json_from_str(line.trim()) {
        Ok(v) => v,
        Err(_) => return fail("Claude Code's answer was not JSON.".into()),
    };
    if answer["is_error"].as_bool() == Some(true) {
        let said = answer["result"].as_str().unwrap_or("it reported an error");
        return fail(format!("Claude Code: {said}"));
    }
    let Some(result) = answer["result"].as_str() else {
        return fail("Claude Code's answer held no result text.".into());
    };
    let docs = match items_of(result) {
        Ok(d) => d,
        Err(e) => return fail(format!("Claude Code's answer was not usable JSON: {e}")),
    };
    let mut corpus = match CorpusStore::open(corpus::db_path(&data)) {
        Ok(c) => c,
        Err(e) => return fail(format!("The corpus did not open: {e}")),
    };
    let src = match corpus.source(
        CORPUS_KIND,
        &connector,
        &json!({"subscription": connector}).to_string(),
        "",
    ) {
        Ok(s) => s,
        Err(e) => return fail(format!("The corpus source did not register: {e}")),
    };
    let mut seen = vec![];
    for doc in &docs {
        seen.push(doc.ext_id.clone());
        if let Err(e) = corpus.put_doc(&src, doc) {
            return fail(format!("The corpus refused a document: {e}"));
        }
    }
    // A finished import says what the connector holds now: what it no longer returns is gone.
    let _ = corpus.drop_missing(src.id, &seen);
    let _ = corpus.finish_sync(src.id, now(), "");
    let kept = {
        let store = store.lock().unwrap();
        match store.connector(&connector_row) {
            Ok(Some(mut c)) => {
                if let Some(sub) = sub_tag(&c).cloned() {
                    let mut sub = sub;
                    sub["imported_at"] = json!(now());
                    c.extra.insert("subscription".into(), sub);
                }
                let _ = store.put_connector(&c);
                true
            }
            _ => false,
        }
    };
    let n = docs.len();
    if !kept {
        return fail("The connector row is gone.".into());
    }
    settled(
        "done",
        format!("Imported {n} document{}.", if n == 1 { "" } else { "s" }),
        n,
    )
}

/// The connector row for a subscription id, made when it is new and tagged as this subscription's.
/// A row of the same name the person added another way is tagged rather than refused.
fn subscription_row(
    store: &sequence_core::Store,
    id: &str,
    source: &str,
    name: &str,
    url: &str,
    server: &str,
) -> Result<Connector, String> {
    let all = store.connectors().map_err(|e| e.to_string())?;
    if let Some(c) = all
        .iter()
        .find(|c| sub_tag(c).and_then(|s| s["id"].as_str()) == Some(id))
    {
        return Ok(c.clone());
    }
    let tag = json!({"id": id, "source": source, "server": server});
    if let Some(c) = all.iter().find(|c| c.name.eq_ignore_ascii_case(name)) {
        let mut c = c.clone();
        c.extra.insert("subscription".into(), tag);
        store.put_connector(&c).map_err(|e| e.to_string())?;
        return Ok(c);
    }
    let mut c = cx::add(
        store,
        &crate::connectors::Vault,
        &Draft {
            name: name.to_string(),
            kind: Kind::Http,
            url: url.to_string(),
            ..Default::default()
        },
        &[],
    )?;
    c.extra.insert("subscription".into(), tag);
    store.put_connector(&c).map_err(|e| e.to_string())?;
    Ok(c)
}

fn next_task() -> String {
    format!("sub-import-{}", NEXT_TASK.fetch_add(1, Ordering::Relaxed))
}

fn record(status: ImportStatus) {
    IMPORTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(status.task.clone(), status);
}

impl Api {
    /// The connectors the person's AI subscriptions already carry. A missing CLI, a signed-out one
    /// or a broken config file reports an empty list plus `reason`, never an error that blocks the
    /// page.
    pub async fn subscription_connectors(&self) -> R<SubScan> {
        let Some(live) = self.live.get().cloned() else {
            return Ok(SubScan {
                connectors: vec![],
                reason: Some("The app is still starting.".into()),
            });
        };
        let existing = self
            .ui_store()
            .lock()
            .unwrap()
            .connectors()
            .map_err(crate::e)?;
        let (hosted_rows, why) = hosted(&live).await;
        let mut out: Vec<SubConnector> = hosted_rows
            .into_iter()
            .map(|(server, _url, ok)| {
                let name = display_name(&server);
                let id = format!("claude:{}", cx::slug(&name));
                let row = existing
                    .iter()
                    .find(|c| sub_tag(c).and_then(|s| s["id"].as_str()) == Some(id.as_str()));
                SubConnector {
                    id,
                    name,
                    source: "claude",
                    kind: kind_of(&server),
                    connected: row.is_some(),
                    state: if ok { "ready" } else { "ask_to_connect" },
                    imported_at: row.and_then(imported_at),
                }
            })
            .collect();
        // A hosted connector the list does not show Connected still counts for the row's state.
        let mut reasons: Vec<String> = why.into_iter().collect();
        let (rows, why) = config_rows(&live, &existing);
        out.extend(rows);
        reasons.extend(why);
        Ok(SubScan {
            connectors: out,
            reason: if reasons.is_empty() {
                None
            } else {
                Some(reasons.join(" | "))
            },
        })
    }

    /// "Connect with your subscription": mark the connector Nova's and import it in the background.
    /// Returns the task id `subscription_import_status` reads. A connector the CLI no longer lists
    /// is an error; so is a CLI that cannot answer at all.
    pub async fn subscription_connect(&self, id: String) -> R<String> {
        let Some(live) = self.live.get().cloned() else {
            return Err("The app is still starting.".into());
        };
        let (source, slug) = id
            .split_once(':')
            .ok_or("That id is not one the list gave.")?;
        match source {
            "claude" => self.connect_hosted(&live, &id, slug).await,
            "codex" | "cursor" => self.connect_config(&live, source, slug, &id).await,
            _ => Err(format!("\"{source}\" is not a subscription source.")),
        }
    }

    /// How a connect's import is doing.
    pub fn subscription_import_status(&self, task: String) -> R<ImportStatus> {
        IMPORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&task)
            .cloned()
            .ok_or_else(|| "That import task is gone or never ran.".into())
    }

    /// A claude.ai-hosted connector: the CLI's own list resolves it, then the headless import runs.
    async fn connect_hosted(
        &self,
        live: &Arc<crate::live::Live>,
        id: &str,
        slug: &str,
    ) -> R<String> {
        let Some(bin) = claude_cli(live) else {
            return Err("Claude Code is not installed.".into());
        };
        let text = mcp_list(bin.clone(), live.data.clone())
            .await
            .map_err(|e| format!("Claude Code: {e}"))?;
        let Some((server, url, _ok)) = text
            .lines()
            .filter_map(hosted_line)
            .find(|(server, _, _)| cx::slug(&display_name(server)) == slug)
        else {
            return Err("That connector is not in Claude Code's list any more.".into());
        };
        let name = display_name(&server);
        let server = format!("{HOSTED_PREFIX}{server}");
        let row = {
            let store = self.store.lock().unwrap();
            subscription_row(&store, id, "claude", &name, &url, &server)?
        };
        crate::connectors::changed(self);
        let task = next_task();
        record(ImportStatus {
            task: task.clone(),
            connector: id.to_string(),
            state: "running",
            detail: "Asking Claude Code for what it holds.".into(),
            docs: 0,
            done_at: None,
        });
        let (task2, store, data, events, id) = (
            task.clone(),
            self.store.clone(),
            live.data.clone(),
            self.events.clone(),
            id.to_string(),
        );
        crate::rt::spawn(async move {
            let task3 = task2.clone();
            let status = crate::rt::spawn_blocking(move || {
                import_blocking(
                    task2,
                    id,
                    row.id.clone(),
                    server,
                    kind_of(&name),
                    name,
                    bin,
                    store,
                    data,
                )
            })
            .await
            .unwrap_or_else(|e| ImportStatus {
                task: task3,
                connector: String::new(),
                state: "failed",
                detail: format!("The import thread failed: {e}"),
                docs: 0,
                done_at: Some(now()),
            });
            record(status);
            let _ = events.send("connectors://changed", json!({}));
        });
        Ok(task)
    }

    /// A Codex or Cursor connector: the existing config-file import adds it to the store (its
    /// secrets to the credential store, enabled for no agent). No headless pull exists for these:
    /// the task it returns is already settled.
    async fn connect_config(
        &self,
        live: &Arc<crate::live::Live>,
        source: &str,
        slug: &str,
        id: &str,
    ) -> R<String> {
        let source = mcp_import::Source::from_id(source)
            .ok_or_else(|| format!("\"{source}\" is not a subscription source."))?;
        let home = live.home.clone();
        let codex_home = std::env::var_os("CODEX_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let slug = slug.to_string();
        let id = id.to_string();
        let store = self.store.clone();
        let detail = crate::rt::spawn_blocking(move || -> Result<String, String> {
            let env = |k: &str| std::env::var(k).ok();
            let path = source.path(&home, codex_home.as_deref());
            let existing = store.lock().unwrap().connectors().map_err(crate::e)?;
            let scan = mcp_import::scan(source, &path, &env, &existing);
            let Some(f) = scan.servers.iter().find(|f| cx::slug(&f.name) == slug) else {
                return Err("That connector is not in the file any more.".into());
            };
            let name = f.name.clone();
            let done = {
                let store = store.lock().unwrap();
                mcp_import::import(
                    &store,
                    &crate::connectors::Vault,
                    source,
                    &path,
                    &env,
                    std::slice::from_ref(&name),
                    &[],
                )?
            };
            match done.added.first() {
                Some(c) => Ok(format!("Added {} to your connectors.", c.name)),
                None => Err(done
                    .skipped
                    .first()
                    .map(|s| s.reason.clone())
                    .unwrap_or_else(|| "It was not imported.".into())),
            }
        })
        .await
        .map_err(|e| e.to_string())?;
        let task = next_task();
        let (state, detail) = match detail {
            Ok(d) => ("done", d),
            Err(e) => ("failed", e),
        };
        record(ImportStatus {
            task: task.clone(),
            connector: id,
            state,
            detail,
            docs: 0,
            done_at: Some(now()),
        });
        crate::connectors::changed(self);
        Ok(task)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real `claude mcp list` (Claude Code on a Mac, Nov 29 2026; the person's other servers renamed) names
    /// claude.ai's connectors "claude.ai Gmail", not "claude_ai_Gmail": each is read, connected, under the server
    /// name its tools carry (`mcp__claude_ai_Google_Drive__...`); a local server is no hosted connector.
    #[test]
    fn a_real_mcp_list_names_its_hosted_connectors() {
        let list = include_str!("../../../tests/fixtures/claude/mcp-list.txt");
        let got: Vec<_> = list.lines().filter_map(hosted_line).collect();
        let names: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(names, ["Figma", "Google_Drive", "Google_Calendar", "Gmail"]);
        assert!(got.iter().all(|g| g.2), "each says Connected");
        assert_eq!(got[3].1, "https://gmailmcp.googleapis.com/mcp/v1");
        assert_eq!(display_name(&got[1].0), "Google Drive");
        let old = hosted_line(
            "claude_ai_Gmail: https://gmailmcp.googleapis.com/mcp/v1 (HTTP) - ✔ Connected",
        );
        assert_eq!(
            old.map(|g| g.0),
            Some("Gmail".to_string()),
            "the older name still reads"
        );
        let waits = hosted_line(
            "claude.ai Gmail: https://gmailmcp.googleapis.com/mcp/v1 - ! Needs authentication",
        );
        assert_eq!(
            waits.map(|g| g.2),
            Some(false),
            "not connected until the person signs in"
        );
    }
}
