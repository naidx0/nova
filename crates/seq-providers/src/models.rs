//! Model discovery: ask each installed agent CLI which models it offers, instead of trusting a
//! static list. Claude Code answers the stream-json `initialize` control request, Codex answers the
//! app-server `model/list` RPC, and an ACP agent advertises `models` in the `session/new` result.
//!
//! Nothing here reads a credential: the CLI is spawned like any session (account env applied), asked one
//! question and killed. The Claude `initialize` response also carries account details; only
//! `models` is read from it. Results are cached in a small JSON file, keyed by the CLI version, so
//! the picker opens instantly and a CLI update refreshes the list.
use crate::{proc, AccountEnv, Error, Result, SessionSpec};
use sequence_core::providers::{safe_model_id, Model, Provider, Registry, Speed};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// How long one CLI may take to answer. The first Claude start loads plugins and skills (about 3 s here).
pub const DISCOVER_TIMEOUT: Duration = Duration::from_secs(25);
/// A cached list is reused for this long while the CLI version is unchanged.
pub const CACHE_TTL_MS: i64 = 6 * 60 * 60 * 1000;

/// The UI separates parts with " | " (a dot is drawn in CSS, never typed). Vendor copy uses a
/// middle dot between the parts, so it is split and rejoined, and stray control characters go.
pub fn clean_text(s: &str) -> String {
    s.split('\u{b7}')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('\u{d7}', "x")
}

/// Keep the order the provider advertises. A level can become a CLI flag value.
fn effort_levels(levels: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    levels
        .into_iter()
        .filter(|level| safe_model_id(level) && seen.insert(level.clone()))
        .collect()
}

/// Context window of a Claude model by its resolved id, from the model docs: Fable, Sonnet 5 and
/// later, Haiku 5.5 and Opus 4.7 and later have 1M without a suffix.
pub fn claude_context(resolved: &str, value: &str) -> u64 {
    if value.ends_with("[1m]") {
        return 1_000_000;
    }
    let r = resolved.trim_start_matches("claude-");
    let ver = |p: &str| -> Option<(u32, u32)> {
        let rest = r.strip_prefix(p)?.trim_start_matches('-');
        let mut it = rest.split(['-', '[']);
        let major = it.next()?.parse().ok()?;
        // A minor is one or two digits; `claude-opus-4-20250514` has a date there, not a minor version.
        let minor = it
            .next()
            .filter(|m| m.len() <= 2)
            .and_then(|m| m.parse().ok())
            .unwrap_or(0);
        Some((major, minor))
    };
    let big = r.starts_with("fable")
        || ver("opus").is_some_and(|v| v >= (4, 7))
        || ver("sonnet").is_some_and(|v| v >= (5, 0))
        || ver("haiku").is_some_and(|v| v >= (5, 5));
    if big {
        1_000_000
    } else {
        200_000
    }
}

fn claude_model(v: &Value) -> Option<Model> {
    let id = v["value"].as_str()?.to_string();
    if !safe_model_id(&id) {
        return None;
    }
    let resolved = v["resolvedModel"].as_str().unwrap_or("");
    let desc_raw = v["description"].as_str().unwrap_or("");
    let mut parts = desc_raw
        .split('\u{b7}')
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    let display = v["displayName"].as_str().unwrap_or(&id);
    let generic = id == "default" || display.starts_with("Default");
    // "Opus 5.5 | Best for ..." names the model: use it as the row title, keep the rest as the note.
    let named = !generic && first.to_lowercase().starts_with(&display.to_lowercase());
    let name = if generic {
        "Default".to_string()
    } else if named {
        first.to_string()
    } else {
        display.to_string()
    };
    let note = if named || generic {
        clean_text(&rest.join("\u{b7}"))
    } else {
        clean_text(desc_raw)
    };
    let label = generic.then(|| first.to_string()).filter(|l| !l.is_empty());
    // Claude Code's one speed beyond its default: fast mode, which the model says it takes.
    let speeds = if v["supportsFastMode"].as_bool() == Some(true) {
        vec![Speed {
            id: "fast".into(),
            name: "Fast".into(),
            desc: "Faster replies, billed at a higher rate".into(),
        }]
    } else {
        vec![]
    };
    let supports = v["supportsEffort"].as_bool().unwrap_or(false);
    let efforts = if supports {
        effort_levels(
            v["supportedEffortLevels"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default(),
        )
    } else {
        vec![]
    };
    // Documented defaults: medium on the 5.5 line, xhigh on Opus 4.7, high elsewhere.
    let want = if let Some(level) = v["defaultEffortLevel"]
        .as_str()
        .filter(|level| efforts.iter().any(|e| e == level))
    {
        level
    } else if resolved.contains("-5-5") || resolved.contains("opus-5") {
        "medium"
    } else if resolved.contains("opus-4-7") {
        "xhigh"
    } else {
        "high"
    };
    let recommended = efforts
        .iter()
        .find(|e| e.as_str() == want)
        .or_else(|| efforts.iter().find(|e| e.as_str() == "high"))
        .or(efforts.first())
        .cloned();
    Some(Model {
        speeds,
        context: claude_context(resolved, &id),
        id,
        name,
        desc: if generic && note.is_empty() {
            first.to_string()
        } else {
            note
        },
        efforts,
        recommended,
        label,
    })
}

/// Aliases Claude Code accepts that its `initialize` list does not carry: `opusplan`, and the `[1m]`
/// variant of an alias that does not already have the 1M window.
fn claude_extras(have: &[Model], resolved: &BTreeMap<String, String>) -> Vec<Model> {
    let mut out = vec![];
    let pick = |id: &str| have.iter().find(|m| m.id == id);
    if pick("opusplan").is_none() {
        if let Some(o) = pick("opus") {
            out.push(Model {
                id: "opusplan".into(),
                name: "Opus Plan".into(),
                desc: "Opus plans, Sonnet builds".into(),
                label: None,
                // Part of its run is Sonnet's, which takes no fast mode.
                speeds: vec![],
                ..o.clone()
            });
        }
    }
    for base in ["opus", "sonnet"] {
        let id = format!("{base}[1m]");
        if let (Some(b), None) = (pick(base), pick(&id)) {
            let r = resolved.get(base).map(String::as_str).unwrap_or("");
            if claude_context(r, base) < 1_000_000 {
                out.push(Model {
                    id,
                    name: format!("{} 1M", b.name),
                    desc: format!("{} with the 1M window", b.name),
                    context: 1_000_000,
                    label: None,
                    speeds: vec![],
                    ..b.clone()
                });
            }
        }
    }
    out
}

/// Parse the `models` array of a Claude `initialize` response.
pub fn parse_claude_models(models: &Value) -> Vec<Model> {
    let arr = models.as_array().cloned().unwrap_or_default();
    let mut resolved = BTreeMap::new();
    for m in &arr {
        if let (Some(v), Some(r)) = (m["value"].as_str(), m["resolvedModel"].as_str()) {
            resolved.insert(v.to_string(), r.to_string());
        }
    }
    let mut out: Vec<Model> = arr.iter().filter_map(claude_model).collect();
    let extras = claude_extras(&out, &resolved);
    out.extend(extras);
    out
}

/// A Codex model's service tiers, by the ids and names `model/list` gives (`serviceTiers`; the deprecated
/// `additionalSpeedTiers`, named by id, only when a server sends nothing else). An id that is not a safe value is dropped.
fn codex_speeds(m: &Value) -> Vec<Speed> {
    let listed: Vec<Speed> = (m["serviceTiers"].as_array().into_iter().flatten())
        .filter_map(|t| {
            let id = t["id"].as_str()?;
            Some(Speed {
                id: id.into(),
                name: clean_text(t["name"].as_str().unwrap_or(id)),
                desc: clean_text(t["description"].as_str().unwrap_or("")),
            })
        })
        .collect();
    let speeds = if m["serviceTiers"].is_array() {
        listed
    } else {
        (m["additionalSpeedTiers"].as_array().into_iter().flatten())
            .filter_map(|t| {
                let id = t.as_str()?;
                let mut name = id.to_string();
                if let Some(c) = name.get_mut(..1) {
                    c.make_ascii_uppercase();
                }
                Some(Speed {
                    id: id.into(),
                    name,
                    desc: String::new(),
                })
            })
            .collect()
    };
    speeds
        .into_iter()
        .filter(|s| safe_model_id(&s.id))
        .collect()
}

/// Parse a Codex `model/list` page (`data`).
pub fn parse_codex_models(data: &Value) -> Vec<Model> {
    data.as_array()
        .map(|a| {
            a.iter()
                .filter(|m| !m["hidden"].as_bool().unwrap_or(false))
                .filter_map(|m| {
                    let id = m["model"].as_str().or(m["id"].as_str())?.to_string();
                    if !safe_model_id(&id) {
                        return None;
                    }
                    let default = m["defaultReasoningEffort"].as_str();
                    let efforts = effort_levels(
                        m["supportedReasoningEfforts"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|e| e["reasoningEffort"].as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    );
                    let recommended = default
                        .filter(|d| efforts.iter().any(|e| e == d))
                        .map(String::from)
                        .or_else(|| efforts.iter().find(|e| *e == "medium").cloned());
                    let name = m["displayName"].as_str().unwrap_or(&id).replace('-', " ");
                    let speeds = codex_speeds(m);
                    Some(Model {
                        speeds,
                        name,
                        desc: clean_text(m["description"].as_str().unwrap_or("")),
                        context: 272_000,
                        efforts,
                        recommended,
                        label: None,
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse the `models` object of an ACP `session/new` result (`availableModels`).
pub fn parse_acp_models(models: &Value) -> Vec<Model> {
    models["availableModels"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    let id = m["modelId"].as_str()?.to_string();
                    if !safe_model_id(&id) {
                        return None;
                    }
                    Some(Model {
                        speeds: vec![],
                        name: m["name"].as_str().unwrap_or(&id).to_string(),
                        desc: clean_text(m["description"].as_str().unwrap_or("")),
                        context: 1_000_000,
                        efforts: vec![],
                        recommended: None,
                        label: None,
                        id,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a whole `session/new` result: `models.availableModels` plus the agent's `configOptions`
/// (Devin and other agents publish their choices only there). A select in the `model` category is a
/// model list; a `thought_level` select is the session's effort levels, its `currentValue` the
/// recommended one; a select without a category falls back to what its id and name look like.
pub fn parse_acp_session(result: &Value) -> Vec<Model> {
    // A select's options are a flat {value, name, description} list or grouped {group, options}.
    fn flat(o: &Value) -> Vec<&Value> {
        match o["options"].as_array() {
            Some(a) if a.iter().all(|x| x.get("value").is_some()) => a.iter().collect(),
            Some(a) => a
                .iter()
                .flat_map(|g| g["options"].as_array().into_iter().flatten())
                .collect(),
            _ => vec![],
        }
    }
    let kind = |o: &Value| -> Option<&'static str> {
        match o["category"].as_str() {
            Some("model") => Some("model"),
            Some("thought_level") => Some("effort"),
            Some(_) => None,
            None => {
                let w = format!(
                    "{}{}",
                    o["id"].as_str().unwrap_or(""),
                    o["name"].as_str().unwrap_or("")
                )
                .to_lowercase();
                if w.contains("model") {
                    Some("model")
                } else if w.contains("thought") || w.contains("effort") || w.contains("reason") {
                    Some("effort")
                } else {
                    None
                }
            }
        }
    };
    let mut efforts: Vec<String> = vec![];
    let mut recommended: Option<String> = None;
    let mut out = parse_acp_models(&result["models"]);
    for o in result["configOptions"].as_array().into_iter().flatten() {
        if o["type"].as_str() != Some("select") {
            continue;
        }
        match kind(o) {
            Some("effort") if efforts.is_empty() => {
                efforts = effort_levels(
                    flat(o)
                        .iter()
                        .filter_map(|x| x["value"].as_str().map(String::from))
                        .collect(),
                );
                recommended = o["currentValue"]
                    .as_str()
                    .filter(|id| efforts.iter().any(|e| e == id))
                    .map(String::from);
            }
            Some("model") => {
                for x in flat(o) {
                    let Some(id) = x["value"].as_str() else {
                        continue;
                    };
                    if !safe_model_id(id) || out.iter().any(|m| m.id == id) {
                        continue;
                    }
                    out.push(Model {
                        speeds: vec![],
                        name: x["name"].as_str().unwrap_or(id).to_string(),
                        desc: clean_text(x["description"].as_str().unwrap_or("")),
                        context: 1_000_000,
                        efforts: vec![],
                        recommended: None,
                        label: None,
                        id: id.into(),
                    });
                }
            }
            _ => {}
        }
    }
    // The thought level is a session-level choice: every model carries the same levels.
    for m in &mut out {
        m.efforts = efforts.clone();
        m.recommended = recommended.clone();
    }
    out
}

/// One request/response line exchange with a freshly spawned CLI.
/// How long a program that has exited is read for what it already wrote ([`Wire::until_or_exit`]).
const EXITED_DRAIN: Duration = Duration::from_secs(2);
/// How often [`Wire::until_or_exit`] asks whether the program has exited.
const EXIT_POLL: Duration = Duration::from_millis(50);

/// The first line of `lines` that `pick` takes; Closed at its end.
async fn read_until<T>(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    pick: &mut impl FnMut(&Value) -> Option<T>,
) -> Result<T> {
    while let Some(line) = lines.next_line().await.map_err(Error::Spawn)? {
        if let Ok(v) = crate::json_from_str::<Value>(line.trim()) {
            if let Some(t) = pick(&v) {
                return Ok(t);
            }
        }
    }
    Err(Error::Closed)
}

struct Wire {
    child: Box<dyn process_wrap::tokio::ChildWrapper>,
    stdin: tokio::process::ChildStdin,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
}

impl Wire {
    fn open(spec: &SessionSpec, args: &[String]) -> Result<Wire> {
        let mut child = proc::spawn(spec, args)?;
        let stdin = child.stdin().take().ok_or(Error::Closed)?;
        let stdout = child.stdout().take().ok_or(Error::Closed)?;
        Ok(Wire {
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
        })
    }
    async fn send(&mut self, v: Value) -> Result<()> {
        let mut s = v.to_string();
        s.push('\n');
        self.stdin
            .write_all(s.as_bytes())
            .await
            .map_err(|_| Error::Closed)?;
        self.stdin.flush().await.map_err(|_| Error::Closed)
    }
    /// Read lines until `pick` accepts one.
    async fn until<T>(&mut self, mut pick: impl FnMut(&Value) -> Option<T>) -> Result<T> {
        while let Some(line) = self.lines.next_line().await.map_err(Error::Spawn)? {
            if let Ok(v) = crate::json_from_str::<Value>(line.trim()) {
                if let Some(t) = pick(&v) {
                    return Ok(t);
                }
            }
        }
        Err(Error::Closed)
    }
    /// [`Wire::until`], ended also by the program's own exit: after it exits, what it already wrote is read for at most
    /// [`EXITED_DRAIN`], then the wait ends as closed. Waiting only for stdout to close waits on every process holding
    /// the pipe (a child the program left behind, or one another thread started at the same moment).
    async fn until_or_exit<T>(&mut self, mut pick: impl FnMut(&Value) -> Option<T>) -> Result<T> {
        let Wire { child, lines, .. } = self;
        // Polled, not `wait()`: a process-group child's wait also reaps every process left in its group, the very
        // children this is not to wait on. An error from `try_wait` means the program is already reaped: gone too.
        let gone = async {
            while let Ok(None) = child.try_wait() {
                tokio::time::sleep(EXIT_POLL).await;
            }
        };
        tokio::select! {
            r = read_until(lines, &mut pick) => return r,
            () = gone => {}
        }
        match tokio::time::timeout(EXITED_DRAIN, read_until(lines, &mut pick)).await {
            Ok(r) => r,
            Err(_) => Err(Error::Closed),
        }
    }
    fn close(mut self) {
        drop(self.stdin);
        let _ = self.child.start_kill();
    }
}

fn rpc_result(v: &Value, id: u64) -> Option<std::result::Result<Value, String>> {
    if v["id"].as_u64() != Some(id) || v.get("method").is_some() {
        return None;
    }
    Some(match v.get("error") {
        Some(e) => Err(e.to_string()),
        None => Ok(v["result"].clone()),
    })
}

fn spec_for(program: &Path, account: &AccountEnv, cwd: &Path) -> SessionSpec {
    let mut spec = SessionSpec::new(program, account.clone());
    spec.cwd = cwd.to_path_buf();
    spec
}

async fn within<T>(
    what: &'static str,
    f: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(DISCOVER_TIMEOUT, f)
        .await
        .map_err(|_| Error::Timeout(what))?
}

/// Claude Code's stream-json `initialize` response: its models, its account (`email`, `subscriptionType`, `tokenSource`,
/// `apiKeySource`, `apiProvider`) and its commands. Local IPC only: no prompt is sent, so nothing reaches Anthropic.
pub async fn claude_initialize(program: &Path, account: &AccountEnv, cwd: &Path) -> Result<Value> {
    let spec = spec_for(program, account, cwd);
    let args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(String::from)
    .to_vec();
    let mut w = Wire::open(&spec, &args)?;
    let r = within("claude initialize", async {
        w.send(json!({"type":"control_request","request_id":"seq-models","request":{"subtype":"initialize"}})).await?;
        w.until(|v| {
            (v["type"] == "control_response" && v["response"]["request_id"] == "seq-models")
                .then(|| v["response"].clone())
        })
        .await
    })
    .await;
    w.close();
    let r = r?;
    if r["subtype"] != "success" {
        return Err(Error::Protocol("claude initialize refused".into()));
    }
    Ok(r["response"].clone())
}

/// Claude Code: the stream-json `initialize` control request (the Agent SDK's `supportedModels()`).
pub async fn discover_claude(
    program: &Path,
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Vec<Model>> {
    let r = claude_initialize(program, account, cwd).await?;
    let list = parse_claude_models(&r["models"]);
    if list.is_empty() {
        return Err(Error::Protocol("claude listed no models".into()));
    }
    Ok(list)
}

/// Codex's `model/list`, paged (at most 10 pages), on an app-server session that has said `initialized`; request ids
/// start at `first_id`.
async fn codex_models(w: &mut Wire, first_id: u64) -> Result<Vec<Model>> {
    let mut out: Vec<Model> = vec![];
    let mut cursor = Value::Null;
    for page in 0..10u64 {
        let id = first_id + page;
        w.send(json!({"jsonrpc":"2.0","id":id,"method":"model/list","params":{"limit":100,"cursor":cursor,"includeHidden":false}})).await?;
        let res = w
            .until(|v| rpc_result(v, id))
            .await?
            .map_err(Error::Protocol)?;
        out.extend(parse_codex_models(&res["data"]));
        match res["nextCursor"].as_str() {
            Some(c) => cursor = json!(c),
            None => break,
        }
    }
    Ok(out)
}

/// Codex: `initialize`, then `model/list` (paged).
pub async fn discover_codex(
    program: &Path,
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Vec<Model>> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, &["app-server".to_string()])?;
    let r = within("codex model/list", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"sequence-next","version":env!("CARGO_PKG_VERSION")}}})).await?;
        w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)?;
        w.send(json!({"jsonrpc":"2.0","method":"initialized"})).await?;
        codex_models(&mut w, 2).await
    })
    .await;
    w.close();
    let list = r?;
    if list.is_empty() {
        return Err(Error::Protocol("codex listed no models".into()));
    }
    Ok(list)
}

/// Pi's thinking levels as Sequence's effort names. `off` is a session state, not an effort the picker offers;
/// `xhigh` and `max` count only when the model's `thinkingLevelMap` opts in (Pi rejects them otherwise).
fn pi_efforts(model: &Value) -> Vec<String> {
    if model["reasoning"].as_bool() != Some(true) {
        return vec![];
    }
    let map = &model["thinkingLevelMap"];
    let mut levels = vec![];
    for level in ["minimal", "low", "medium", "high"] {
        if !map.get(level).is_some_and(|v| v.is_null()) {
            levels.push(level.to_string());
        }
    }
    for level in ["xhigh", "max"] {
        if map.get(level).is_some_and(|v| !v.is_null()) {
            levels.push(level.to_string());
        }
    }
    levels
}

fn pi_context(model: &Value) -> u64 {
    model["contextWindow"]
        .as_u64()
        .or_else(|| model["context_window"].as_u64())
        .unwrap_or(200_000)
}

/// Parse Pi's `get_available_models` inventory. Ids are Pi's `provider/model` slugs; `default` first means Pi's own
/// configured model, which Sequence leaves untouched. `state` is Pi's `get_state` answer, so the active model can carry
/// its configured thinking level as the recommended one.
pub fn parse_pi_models(inventory: &Value, state: &Value) -> Vec<Model> {
    let arr = inventory["models"].as_array().cloned().unwrap_or_default();
    let active = &state["model"];
    let active_provider = active["provider"].as_str().unwrap_or("");
    let active_id = active["id"].as_str().unwrap_or("");
    let active_thinking = state["thinkingLevel"].as_str();
    let active_record = arr.iter().find(|m| {
        m["provider"].as_str() == Some(active_provider) && m["id"].as_str() == Some(active_id)
    });
    let active_efforts = active_record.map(pi_efforts).unwrap_or_default();
    let mut out = vec![Model {
        id: "default".into(),
        name: "Pi default".into(),
        desc: "Pi's configured model".into(),
        context: active_record.map(pi_context).unwrap_or(200_000),
        efforts: active_efforts.clone(),
        recommended: active_thinking
            .filter(|level| active_efforts.iter().any(|e| e == level))
            .map(String::from),
        label: None,
        speeds: vec![],
    }];
    let mut seen = std::collections::BTreeSet::new();
    for m in &arr {
        let (Some(provider), Some(id)) = (m["provider"].as_str(), m["id"].as_str()) else {
            continue;
        };
        if provider.is_empty() || id.is_empty() {
            continue;
        }
        let slug = format!("{provider}/{id}");
        if !safe_model_id(&slug) || !seen.insert(slug.clone()) {
            continue;
        }
        let is_active = provider == active_provider && id == active_id;
        let efforts = pi_efforts(m);
        out.push(Model {
            speeds: vec![],
            name: m["name"].as_str().unwrap_or(&slug).to_string(),
            desc: clean_text(m["description"].as_str().unwrap_or("")),
            context: pi_context(m),
            recommended: is_active
                .then_some(active_thinking)
                .flatten()
                .filter(|level| efforts.iter().any(|e| e == level))
                .map(String::from),
            efforts,
            label: None,
            id: slug,
        });
    }
    out
}

fn pi_response(v: &Value, id: &str) -> Option<std::result::Result<Value, String>> {
    if v["type"].as_str() != Some("response") || v["id"].as_str() != Some(id) {
        return None;
    }
    Some(if v["success"].as_bool() == Some(true) {
        Ok(v["data"].clone())
    } else {
        Err(v["error"]
            .as_str()
            .unwrap_or("Pi command failed")
            .to_string())
    })
}

/// Pi: a short-lived offline RPC process (`--no-session`) answers `get_state` and `get_available_models`; no prompt
/// or network runs here. The process is killed as soon as the inventory answers.
pub async fn discover_pi(program: &Path, account: &AccountEnv, cwd: &Path) -> Result<Vec<Model>> {
    let spec = spec_for(program, account, cwd);
    let args = ["--mode", "rpc", "--no-session", "--offline"]
        .map(String::from)
        .to_vec();
    let mut w = Wire::open(&spec, &args)?;
    let r = within("pi model inventory", async {
        w.send(json!({"type":"get_state","id":"seq-pi-state"}))
            .await?;
        let state = w
            .until_or_exit(|v| pi_response(v, "seq-pi-state"))
            .await?
            .map_err(Error::Protocol)?;
        w.send(json!({"type":"get_available_models","id":"seq-pi-models"}))
            .await?;
        let inventory = w
            .until_or_exit(|v| pi_response(v, "seq-pi-models"))
            .await?
            .map_err(Error::Protocol)?;
        Ok((inventory, state))
    })
    .await;
    w.close();
    let (inventory, state) = r?;
    if !inventory.get("models").is_some_and(|m| m.is_array()) {
        return Err(Error::Protocol("pi listed no model inventory".into()));
    }
    Ok(parse_pi_models(&inventory, &state))
}

pub async fn discover_acp_auth(
    program: &Path,
    args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Vec<crate::acp::AuthMethodInfo>> {
    Ok(acp_handshake(program, args, account, cwd)
        .await?
        .auth_methods)
}

/// What an ACP agent answered to `initialize`: the proof it runs the protocol, before the app shows it ready.
#[derive(Clone, Debug, PartialEq)]
pub struct AcpHandshake {
    pub protocol_version: u16,
    /// The agent's name and version from `agentInfo`, when it sent one.
    pub agent: Option<String>,
    /// `agentCapabilities.loadSession`: a session can be resumed.
    pub load_session: bool,
    /// `agentCapabilities.promptCapabilities.image`: a prompt can carry images.
    pub images: bool,
    pub auth_methods: Vec<crate::acp::AuthMethodInfo>,
}

/// The ACP `initialize` handshake alone (no session, nothing signed in), after T3 Code's provider snapshot probe (MIT,
/// T3 Tools Inc.): an agent that does not answer it is not ready, however it was found.
pub async fn acp_handshake(
    program: &Path,
    args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<AcpHandshake> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, args)?;
    let r = within("acp initialize", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}})).await?;
        w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)
    }).await;
    w.close();
    let response: agent_client_protocol::schema::v1::InitializeResponse =
        serde_json::from_value(r?).map_err(|e| Error::Protocol(e.to_string()))?;
    let caps = &response.agent_capabilities;
    Ok(AcpHandshake {
        protocol_version: serde_json::to_value(response.protocol_version)
            .ok()
            .and_then(|v| v.as_u64())
            .map_or(0, |v| v as u16),
        agent: response
            .agent_info
            .as_ref()
            .map(|i| format!("{} {}", i.name, i.version).trim().to_string()),
        load_session: caps.load_session,
        images: caps.prompt_capabilities.image,
        auth_methods: crate::acp::auth_infos(&response.auth_methods, &spec),
    })
}

/// The status probe's ACP exchange (T3 Code's `provider-acp-registry` probe, MIT, T3 Tools Inc.): the `initialize`
/// answer, then `session/new`'s answer or its JSON-RPC error, then the agent is stopped. Unlike [`discover_acp`] it
/// records nothing: the caller decides what the answers mean.
pub async fn acp_probe(
    program: &Path,
    args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<(Value, std::result::Result<Value, String>)> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, args)?;
    let r = within("acp session/new", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientInfo":{"name":"sequence-nova","version":env!("CARGO_PKG_VERSION")},"clientCapabilities":{}}})).await?;
        let init = w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)?;
        w.send(json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":cwd.to_string_lossy(),"mcpServers":[]}})).await?;
        Ok((init, w.until(|v| rpc_result(v, 2)).await?))
    })
    .await;
    w.close();
    r
}

/// ACP agents: `initialize`, `session/new`; the result's `models` and `configOptions` when advertised.
pub async fn discover_acp(
    program: &Path,
    args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Vec<Model>> {
    acp_models(&acp_session_new(program, args, account, cwd).await?)
}

fn acp_models(answer: &Value) -> Result<Vec<Model>> {
    let list = parse_acp_session(answer);
    if list.is_empty() {
        return Err(Error::Protocol("agent advertised no models".into()));
    }
    Ok(list)
}

/// `initialize` and one `session/new`, then the agent is stopped: the session's answer.
async fn acp_session_new(
    program: &Path,
    args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Value> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, args)?;
    let r = within("acp session/new", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}})).await?;
        w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)?;
        w.send(json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":cwd.to_string_lossy(),"mcpServers":[]}})).await?;
        let new = w.until(|v| rpc_result(v, 2)).await?;
        // What this listing learned about the sign-in, for a status that must not spawn the agent itself.
        let code = new.as_ref().err().and_then(|e| serde_json::from_str::<Value>(e).ok()).and_then(|e| e["code"].as_i64());
        if new.is_ok() || code.is_some() {
            crate::acp::note_auth(program, &account.account_id, code == Some(-32000));
        }
        new.map_err(Error::Protocol)
    })
    .await;
    w.close();
    r
}

/// What [`check_acp`] learned from an agent that answered.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AcpCheck {
    /// The name and version it gave at `initialize` (`agentInfo`), when it gave them.
    pub agent: Option<String>,
    pub version: Option<String>,
    /// The models its first session offered; none when it needs a sign-in first (it still passes).
    pub models: Vec<Model>,
}

/// The check an added agent gets before it is used (OpenBot's Check): start `program args` in `cwd` (an empty folder of
/// the caller's), send `initialize`, open one `session/new` with no MCP servers, stop it. An agent that never answers
/// `initialize` fails with its program's name and what it printed last (a CLI started as its terminal UI asks a question
/// and quits); one whose `session/new` fails (a sign-in first) passes with no models.
pub async fn check_acp(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(String, String)],
) -> Result<AcpCheck> {
    let mut spec = SessionSpec::new(program, AccountEnv::default());
    spec.cwd = cwd.to_path_buf();
    spec.account.env = env.to_vec().into();
    let who = program
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (mut child, tail) = proc::spawn_tailed(&spec, args).map_err(Error::Spawn)?;
    let stdin = child.stdin().take().ok_or(Error::Closed)?;
    let stdout = child.stdout().take().ok_or(Error::Closed)?;
    let mut w = Wire {
        child,
        stdin,
        lines: BufReader::new(stdout).lines(),
    };
    let init = within("ACP initialize", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}})).await?;
        w.until_or_exit(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)
    })
    .await;
    let init = match init {
        Ok(v) => v,
        Err(e) => {
            w.close();
            let said = tail.settled(std::time::Duration::from_secs(2)).await;
            return Err(Error::Protocol(match said.is_empty() {
                true => format!("{who} did not answer as an ACP agent ({e})"),
                false => format!("{who} did not answer as an ACP agent. It printed: {said}"),
            }));
        }
    };
    let info = &init["agentInfo"];
    let text = |k: &str| info[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    let session = within("ACP session/new", async {
        w.send(json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":cwd.to_string_lossy(),"mcpServers":[]}})).await?;
        w.until(|v| rpc_result(v, 2)).await?.map_err(Error::Protocol)
    })
    .await;
    w.close();
    Ok(AcpCheck {
        agent: text("title").or_else(|| text("name")),
        version: text("version"),
        models: session.map(|r| parse_acp_session(&r)).unwrap_or_default(),
    })
}

/// Discover for a provider id. ACP agents need their launch args (for example `--acp`).
pub async fn discover(
    provider: &str,
    program: &Path,
    acp_args: &[String],
    account: &AccountEnv,
    cwd: &Path,
) -> Result<Vec<Model>> {
    match provider {
        "claude" => discover_claude(program, account, cwd).await,
        "codex" => discover_codex(program, account, cwd).await,
        "pi" => discover_pi(program, account, cwd).await,
        // The same answer lists the agent's own permission modes: kept, so its mode pill shows before a first run.
        _ => {
            let answer = acp_session_new(program, acp_args, account, cwd).await?;
            crate::modes::note_session_answer(provider, &answer);
            acp_models(&answer)
        }
    }
}

// ---------- limits ----------

/// What a limits probe heard: the CLI's own answers, unparsed (the caller reads them, `seq_usage` stores them).
#[derive(Debug, Clone, PartialEq)]
pub enum LimitsAnswer {
    /// Claude: the `initialize` response (its `account`) and the `get_usage` response.
    Claude { init: Value, usage: Value },
    /// Codex: `account/read`, `config/read` (`None` when it failed or timed out) and `account/rateLimits/read`
    /// (`None` when not asked: only a sign-in whose route spends the native ChatGPT quota is asked). An error is
    /// `Err` with its message.
    Codex {
        account: std::result::Result<Value, String>,
        config: Option<Value>,
        limits: Option<std::result::Result<Value, String>>,
    },
    /// Antigravity: how its Google sign-in read, the account it belongs to, then the quota summary from each endpoint that answered and, when
    /// none gave a window, the older models answer.
    Antigravity {
        auth: AgyAuth,
        /// The Google account behind the token (a hash of its userinfo id, or of the token when userinfo did not
        /// answer); `None` when no token was sent.
        account: Option<String>,
        summaries: Vec<Value>,
        models: Vec<Value>,
    },
    /// Gemini CLI: how its Google sign-in read, the account it belongs to, and each Code Assist `retrieveUserQuota`
    /// answer.
    Gemini {
        auth: AgyAuth,
        account: Option<String>,
        quotas: Vec<Value>,
    },
}

/// What an Antigravity sign-in came to before any quota was asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum AgyAuth {
    /// A token was sent.
    Ok,
    /// Not a Google sign-in (an API key, Vertex): no plan quota.
    NotGoogle,
    /// No saved Google sign-in was found.
    SignedOut,
    /// The CLI itself opened a test session, but its plan quota was not reported to Nova.
    SignedInNoQuota,
    /// No token file, and the person has not pressed "Use my Antigravity sign-in" yet: the page offers the button.
    /// The read it allows lives only in `seq-shell/src/antigravity_limits.rs` (tos_lint's one exception).
    NeedsKeychain,
    /// The saved sign-in expired; the CLI renews it on its next turn.
    Expired,
}

/// The base URL Codex sends model requests to: `Some(None)` is Codex's own OpenAI default, `None` a route that
/// cannot be read. Ported from T3 Code's `codexRouteBaseUrl` (`CodexProvider.ts`, MIT, T3 Tools Inc.).
fn codex_route_base_url(config: &Value) -> Option<Option<String>> {
    if !config.is_object() {
        return None;
    }
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let provider = config["model_provider"].as_str().unwrap_or("openai");
    if provider == "openai" {
        return Some(text(&config["openai_base_url"]));
    }
    let p = &config["model_providers"][provider];
    p.is_object().then(|| text(&p["base_url"]))
}

/// Whether Codex's config routes to OpenAI itself (its default, or https to api.openai.com or chatgpt.com).
pub fn codex_routes_to_native_openai(config: &Value) -> bool {
    match codex_route_base_url(config) {
        None => false,
        Some(None) => true,
        Some(Some(url)) => url
            .strip_prefix("https://")
            .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""))
            .map(|host| host.rsplit_once('@').map_or(host, |(_, h)| h))
            .map(|host| host.split(':').next().unwrap_or(""))
            .is_some_and(|h| {
                h.eq_ignore_ascii_case("api.openai.com") || h.eq_ignore_ascii_case("chatgpt.com")
            }),
    }
}

/// Whether this sign-in spends the ChatGPT plan's quota, so its limits mean something: an OpenAI sign-in that is not
/// an API key, on a native route. T3 Code's `codexRoutesSpendNativeQuota` (`CodexProvider.ts`, MIT, T3 Tools Inc.).
pub fn codex_spends_native_quota(account: &Value, config: &Value) -> bool {
    account["requiresOpenaiAuth"].as_bool() == Some(true)
        && account["account"]["type"].as_str() != Some("apiKey")
        && codex_routes_to_native_openai(config)
}

/// Claude Code's plan limits, asked for on their own: `initialize`, then the `get_usage` control request with
/// `skip_behaviors` (the transcript scan it skips outlasts any deadline on a few GB of logs). Ported from T3 Code's
/// capabilities probe (`apps/server/src/provider/ClaudeProvider.ts`, `usage_EXPERIMENTAL...({ skipBehaviors: true })`,
/// MIT, T3 Tools Inc.). No prompt is sent, so nothing reaches the model.
pub async fn probe_claude_limits(
    program: &Path,
    account: &AccountEnv,
    cwd: &Path,
) -> Result<LimitsAnswer> {
    let spec = spec_for(program, account, cwd);
    let args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
    ]
    .map(String::from)
    .to_vec();
    let mut w = Wire::open(&spec, &args)?;
    let control = |id: &'static str| {
        move |v: &Value| {
            (v["type"] == "control_response" && v["response"]["request_id"] == id)
                .then(|| v["response"].clone())
        }
    };
    let r = within("claude get_usage", async {
        w.send(json!({"type":"control_request","request_id":"seq-limits-init","request":{"subtype":"initialize"}}))
            .await?;
        let init = w.until(control("seq-limits-init")).await?;
        w.send(json!({"type":"control_request","request_id":"seq-limits-usage","request":{"subtype":"get_usage","skip_behaviors":true}}))
            .await?;
        let usage = tokio::time::timeout(CLAUDE_USAGE_TIMEOUT, w.until(control("seq-limits-usage")))
            .await
            .map_err(|_| Error::Timeout("claude get_usage"))??;
        Ok((init, usage))
    })
    .await;
    w.close();
    let (init, usage) = r?;
    if init["subtype"] != "success" {
        return Err(Error::Protocol("claude initialize refused".into()));
    }
    if usage["subtype"] != "success" {
        return Err(Error::Protocol(
            usage["error"]
                .as_str()
                .unwrap_or("claude get_usage refused")
                .to_string(),
        ));
    }
    Ok(LimitsAnswer::Claude {
        init: init["response"].clone(),
        usage: usage["response"].clone(),
    })
}

/// Codex's `account/read` answer, after `initialize` and `initialized` over `codex app-server`: the status probe's
/// sign-in check (T3 Code's `CodexProvider.ts`, MIT, T3 Tools Inc.), then `model/list` on the same session when it is
/// not signed out.
pub async fn codex_account(
    program: &Path,
    account: &AccountEnv,
    cwd: &Path,
) -> Result<(Value, Vec<Model>)> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, &["app-server".to_string()])?;
    let r = within("codex account/read", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"sequence-next","version":env!("CARGO_PKG_VERSION")}}})).await?;
        w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)?;
        w.send(json!({"jsonrpc":"2.0","method":"initialized"})).await?;
        w.send(json!({"jsonrpc":"2.0","id":2,"method":"account/read","params":{}})).await?;
        let read = w.until(|v| rpc_result(v, 2)).await?.map_err(Error::Protocol)?;
        // Signed out where OpenAI sign-in is required: no model list to ask for. A refused list is no models, not a
        // failed check.
        let signed_out = read["account"].is_null() && read["requiresOpenaiAuth"] == true;
        let models = if signed_out {
            Vec::new()
        } else {
            codex_models(&mut w, 3).await.unwrap_or_default()
        };
        Ok((read, models))
    })
    .await;
    w.close();
    r
}

/// Codex's plan limits: `initialize`, `account/read` (signed in? with what?), `config/read` (where do requests go?,
/// 3 s), then `account/rateLimits/read` only when the sign-in spends the native ChatGPT quota, as T3 Code's Codex
/// provider snapshot does (`CodexProvider.ts`, MIT, T3 Tools Inc.).
pub async fn probe_codex_limits(
    program: &Path,
    account: &AccountEnv,
    cwd: &Path,
) -> Result<LimitsAnswer> {
    let spec = spec_for(program, account, cwd);
    let mut w = Wire::open(&spec, &["app-server".to_string()])?;
    let r = within("codex account/rateLimits/read", async {
        w.send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"sequence-next","version":env!("CARGO_PKG_VERSION")}}})).await?;
        w.until(|v| rpc_result(v, 1)).await?.map_err(Error::Protocol)?;
        w.send(json!({"jsonrpc":"2.0","method":"initialized"})).await?;
        w.send(json!({"jsonrpc":"2.0","id":2,"method":"account/read","params":{}})).await?;
        let account = w.until(|v| rpc_result(v, 2)).await?;
        w.send(json!({"jsonrpc":"2.0","id":3,"method":"config/read","params":{"includeLayers":false}})).await?;
        let config = tokio::time::timeout(CODEX_CONFIG_TIMEOUT, w.until(|v| rpc_result(v, 3)))
            .await
            .ok()
            .and_then(|r| r.ok())
            .and_then(|r| r.ok())
            .map(|c| c["config"].clone());
        let native = match (&account, &config) {
            (Ok(a), Some(c)) => codex_spends_native_quota(a, c),
            _ => false,
        };
        let limits = if native {
            w.send(json!({"jsonrpc":"2.0","id":4,"method":"account/rateLimits/read","params":{}})).await?;
            Some(w.until(|v| rpc_result(v, 4)).await?)
        } else {
            None
        };
        Ok(LimitsAnswer::Codex { account, config, limits })
    })
    .await;
    w.close();
    r
}

/// How long Claude's `get_usage` may take once `initialize` answered (T3 Code's 4 s usage deadline).
const CLAUDE_USAGE_TIMEOUT: Duration = Duration::from_secs(4);

/// How long `config/read` may take before the probe goes on without it (T3 Code's `CODEX_CONFIG_PROBE_TIMEOUT_MS`).
const CODEX_CONFIG_TIMEOUT: Duration = Duration::from_secs(3);

// ---------- cache ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CacheEntry {
    pub at_ms: i64,
    pub version: Option<String>,
    pub models: Vec<Model>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Cache {
    pub providers: BTreeMap<String, CacheEntry>,
    /// Each ACP agent's own permission modes as its last session answer listed them, by provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modes: BTreeMap<String, ModesEntry>,
}

/// An ACP agent's modes and the CLI version that listed them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModesEntry {
    pub version: Option<String>,
    pub modes: crate::modes::ProviderModes,
}

impl Cache {
    /// A file held for a moment (on Windows a scanner or a save's rename) is read again for up to about half a
    /// second; a cache that is not there, or that does not parse, is the default at once.
    pub fn load(path: &Path) -> Cache {
        for _ in 0..50 {
            match std::fs::read_to_string(path) {
                Ok(s) => return crate::json_from_str(&s).unwrap_or_default(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        Cache::default()
    }
    /// Encode first, then write a temp file beside the cache and rename it over it: a failed encode never touches the
    /// file, and a reader sees the old cache or the new one, never an empty or half-written file (ticket 1163).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let body = crate::json_to_vec_pretty(self).map_err(std::io::Error::other)?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        static TEMPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = TEMPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{}-{n}.tmp", std::process::id()));
        let tmp = path.with_file_name(name);
        let done = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, path));
        match done {
            // Counted once the file is in place: a reader at the new count reads the new cache.
            Ok(()) => {
                SAVES.fetch_add(1, std::sync::atomic::Ordering::Release);
            }
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        done
    }
    /// The modes `provider` listed at exactly this CLI version.
    pub fn modes_for(
        &self,
        provider: &str,
        version: Option<&str>,
    ) -> Option<&crate::modes::ProviderModes> {
        self.modes
            .get(provider)
            .filter(|e| e.version.as_deref() == version)
            .map(|e| &e.modes)
    }

    /// Keep `modes` as what its provider listed at `version`.
    pub fn keep_modes(&mut self, version: Option<String>, modes: crate::modes::ProviderModes) {
        self.modes
            .insert(modes.provider.clone(), ModesEntry { version, modes });
    }

    /// A fresh entry for this CLI version, if there is one.
    pub fn fresh(&self, provider: &str, version: Option<&str>, now_ms: i64) -> Option<&CacheEntry> {
        self.providers.get(provider).filter(|e| {
            now_ms - e.at_ms < CACHE_TTL_MS
                && e.version.as_deref() == version
                && !e.models.is_empty()
        })
    }
}

/// The static registry with each provider's model list replaced by what the cache holds (when the CLI
/// version still matches, or the entry is the best that is known) and the detected version attached.
pub fn merged(base: &Registry, cache: &Cache, versions: &BTreeMap<String, String>) -> Registry {
    let providers = base
        .providers
        .iter()
        .map(|p| {
            let mut p: Provider = p.clone();
            p.version = versions.get(&p.id).cloned();
            if let Some(e) = cache.providers.get(&p.id).filter(|e| !e.models.is_empty()) {
                p.models = e.models.clone();
                // Caches written before effort validation may contain internal driver markers.
                for m in &mut p.models {
                    m.efforts = effort_levels(std::mem::take(&mut m.efforts));
                    m.recommended = m.recommended.take().filter(|id| m.efforts.contains(id));
                }
                p.source = "cli".into();
            }
            p
        })
        .collect();
    Registry {
        effort_labels: base.effort_labels.clone(),
        providers,
    }
    .with_exact_labels()
}

static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many models caches this process saved, each counted once its file was in place: a name read from the models
/// stays right until it moves.
pub fn saves() -> u64 {
    SAVES.load(std::sync::atomic::Ordering::Acquire)
}

/// Where the cache lives under an app data directory.
pub fn cache_path(data: &Path) -> PathBuf {
    data.join("models-cache.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T3 Code's routing cases: OpenAI's default and its own hosts spend the plan's quota; a proxy, plain http, an
    /// unknown provider or an unreadable config do not; an API key never does.
    #[test]
    fn only_a_chatgpt_sign_in_on_openai_spends_the_plan_quota() {
        let native = |c: Value| codex_routes_to_native_openai(&c);
        assert!(native(json!({})));
        assert!(native(json!({ "openai_base_url": null })));
        assert!(native(
            json!({ "openai_base_url": "https://api.openai.com/v1" })
        ));
        assert!(native(
            json!({ "openai_base_url": "https://chatgpt.com/backend-api" })
        ));
        assert!(!native(
            json!({ "openai_base_url": "http://api.openai.com/v1" })
        ));
        assert!(!native(
            json!({ "openai_base_url": "https://api.openai.com.evil.io/v1" })
        ));
        assert!(!native(
            json!({ "openai_base_url": "https://proxy.example.com" })
        ));
        assert!(!native(json!({ "model_provider": "ollama" })));
        assert!(native(
            json!({ "model_provider": "azure", "model_providers": { "azure": {} } })
        ));
        assert!(!native(
            json!({ "model_provider": "azure", "model_providers": { "azure": { "base_url": "https://x.azure.com" } } })
        ));
        assert!(!native(Value::Null));
        let chatgpt = json!({ "account": { "type": "chatgpt" }, "requiresOpenaiAuth": true });
        let key = json!({ "account": { "type": "apiKey" }, "requiresOpenaiAuth": true });
        assert!(codex_spends_native_quota(&chatgpt, &json!({})));
        assert!(!codex_spends_native_quota(&key, &json!({})));
        assert!(!codex_spends_native_quota(
            &json!({ "requiresOpenaiAuth": false }),
            &json!({})
        ));
    }

    /// An ACP agent's modes are kept in the models cache under the CLI version that listed them: read back for that
    /// version, never for another, and an older cache without them still loads.
    #[test]
    fn the_cache_keeps_an_acp_agents_modes_by_its_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.json");
        let listed = crate::modes::ProviderModes {
            provider: "gemini".into(),
            modes: vec![crate::modes::ModeOption {
                id: "code".into(),
                label: "Code".into(),
                detail: String::new(),
                kind: crate::modes::ModeKind::Other,
            }],
            default: "code".into(),
        };
        let mut cache = Cache::default();
        cache.keep_modes(Some("1.2.0".into()), listed.clone());
        cache.save(&path).unwrap();
        let back = Cache::load(&path);
        assert_eq!(back.modes_for("gemini", Some("1.2.0")), Some(&listed));
        assert_eq!(
            back.modes_for("gemini", Some("1.3.0")),
            None,
            "a newer CLI is asked again"
        );
        assert_eq!(back.modes_for("grok", Some("1.2.0")), None);
        std::fs::write(&path, r#"{"providers":{}}"#).unwrap();
        assert!(Cache::load(&path).modes.is_empty(), "an older cache loads");
    }

    #[test]
    fn antigravity_delegation_accepts_current_ids_and_acp_discoveries() {
        let mut cache = Cache::default();
        cache.providers.insert(
            "antigravity".into(),
            CacheEntry {
                at_ms: 0,
                version: None,
                models: parse_acp_session(&json!({"models":{"availableModels":[
                    {"modelId":"gemini-4-neon-high","name":"Gemini 4 Neon High"},
                    {"modelId":"agy-next","name":"Future model"}
                ]}, "configOptions":[
                    {"type":"select","category":"thought_level","options":[{"value":"deep"}]}
                ]})),
            },
        );
        let reg = merged(
            sequence_core::providers::registry(),
            &cache,
            &BTreeMap::new(),
        );
        let delegate = |id: &str| {
            sequence_core::providers::delegate_args_for_in_registry(
                &reg,
                "antigravity",
                Some(id),
                None,
                false,
            )
        };
        assert!(seq_usage::pricing::price("gemini-helium-high").is_none());
        assert_eq!(
            delegate("agy-next-deep").unwrap().args,
            ["seq-acp:model=agy-next-deep"]
        );
        for id in [
            "gemini-helium-high",
            "gemini-helium-medium",
            "gemini-helium-low",
            "gemini-helium-xhigh",
            "gemini-hydrogen-high",
            "gemini-carbon-medium",
            "gemini-4-neon-xhigh",
            "gemini-4-hydrogen-low",
            "gemini-4-carbon-high",
            "gemini-4-argon-medium",
            "agy-next",
        ] {
            assert_eq!(delegate(id).unwrap().args, [format!("seq-acp:model={id}")]);
        }
        assert_eq!(
            delegate("Future model").unwrap().model.as_deref(),
            Some("agy-next")
        );
        for bad in [
            "agy-invented",
            "agy-next-invalid",
            "gemini-helium-max",
            "gemini-helium-high;",
        ] {
            assert!(delegate(bad).unwrap_err().contains("has no model"));
        }
    }

    /// 1035: a CLI list that names a model by its bare family ("Fable") reaches the pickers by its exact name.
    #[test]
    fn a_cached_bare_family_is_shown_by_its_exact_name() {
        let base = sequence_core::providers::registry();
        let mut fable = base.providers[0].models[0].clone();
        (fable.id, fable.name, fable.desc, fable.label) = (
            "fable".into(),
            "Fable".into(),
            "Fable 5.1, hardest tasks".into(),
            None,
        );
        let mut cache = Cache::default();
        cache.providers.insert(
            base.providers[0].id.clone(),
            CacheEntry {
                at_ms: 0,
                version: None,
                models: vec![fable],
            },
        );
        let r = merged(base, &cache, &BTreeMap::new());
        let m = &r.providers[0].models[0];
        assert_eq!(m.label.clone().unwrap_or(m.name.clone()), "Fable 5.1");
    }

    #[test]
    fn middle_dots_never_survive() {
        let t = clean_text("Opus 5.5 \u{b7} Best for work \u{b7} ~2\u{d7} usage");
        assert_eq!(t, "Opus 5.5, Best for work, ~2x usage");
        assert!(!t.contains('\u{b7}'));
    }

    /// Speeds are the CLI's own, model by model: Codex's `serviceTiers` by id and name (the deprecated
    /// `additionalSpeedTiers` only when a server sends nothing else), Claude Code's `supportsFastMode` as its one Fast.
    /// A model that advertises none offers none, `opusplan` (part of it runs on Sonnet) offers none, and an id that
    /// is not a safe value is dropped.
    #[test]
    fn speeds_are_only_what_the_cli_advertises() {
        use sequence_core::providers::Speed;
        let speed = |id: &str, name: &str, desc: &str| Speed {
            id: id.into(),
            name: name.into(),
            desc: desc.into(),
        };
        let codex = |extra: Value| {
            let mut m = json!({"id": "m", "model": "m", "displayName": "M", "description": "", "hidden": false,
                "defaultReasoningEffort": "low", "supportedReasoningEfforts": []});
            m.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse_codex_models(&json!([m])).remove(0).speeds
        };
        assert_eq!(
            codex(json!({
                "serviceTiers": [
                    {"id": "priority", "name": "Fast", "description": "1.5x speed"},
                    {"id": "x y", "name": "Unsafe", "description": ""}
                ],
                "additionalSpeedTiers": ["ignored"]
            })),
            [speed("priority", "Fast", "1.5x speed")]
        );
        assert_eq!(
            codex(json!({"additionalSpeedTiers": ["fast"]})),
            [speed("fast", "Fast", "")],
            "the older list, named by its id"
        );
        assert_eq!(codex(json!({})), []);
        assert_eq!(codex(json!({"serviceTiers": []})), []);

        let claude = parse_claude_models(&json!([
            {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus",
             "description": "Opus 5.5 \u{b7} Best", "supportsFastMode": true},
            {"value": "sonnet", "resolvedModel": "claude-sonnet-4-6", "displayName": "Sonnet",
             "description": "Sonnet 4.6 \u{b7} Routine", "supportsFastMode": false},
            {"value": "haiku", "resolvedModel": "claude-haiku-4-5", "displayName": "Haiku",
             "description": "Haiku 4.5 \u{b7} Quick"}
        ]));
        let of = |id: &str| claude.iter().find(|m| m.id == id).unwrap().speeds.clone();
        assert_eq!(
            of("opus"),
            [speed(
                "fast",
                "Fast",
                "Faster replies, billed at a higher rate"
            )]
        );
        assert_eq!(of("sonnet"), []);
        assert_eq!(of("haiku"), []);
        assert_eq!(of("opusplan"), [], "Opus plans, Sonnet builds");
    }

    #[test]
    fn only_advertised_claude_aliases_have_speeds() {
        let models = parse_claude_models(&json!([
            {"value":"opus", "resolvedModel":"claude-opus-4-6", "supportsFastMode":true},
            {"value":"sonnet[1m]", "supportsFastMode":true}
        ]));
        let speeds = |id: &str| &models.iter().find(|m| m.id == id).unwrap().speeds;
        assert_eq!(speeds("opus")[0].id, "fast");
        assert_eq!(speeds("sonnet[1m]")[0].id, "fast");
        assert!(speeds("opusplan").is_empty());
        assert!(speeds("opus[1m]").is_empty());
    }

    #[test]
    fn levels_follow_the_model_instead_of_a_five_stop_limit() {
        // Preserve provider order even when the model offers more than five levels.
        let six = ["low", "medium", "high", "xhigh", "max", "ultra"].map(String::from);
        assert_eq!(effort_levels(six.to_vec()), six);
        let seven = ["minimal", "low", "medium", "high", "xhigh", "max", "x"].map(String::from);
        let c = effort_levels(seven.to_vec());
        assert_eq!(c, seven);
        assert!(c.contains(&"minimal".to_string()));
    }

    #[test]
    fn provider_levels_keep_their_order_and_only_a_valid_default() {
        let models = parse_claude_models(&json!([{
            "value":"example", "supportsEffort":true, "defaultEffortLevel":"deep",
            "supportedEffortLevels":["brief","deep","brief","","--bad","not a flag","high"]
        }]));
        assert_eq!(models[0].efforts, ["brief", "deep", "high"]);
        assert_eq!(models[0].recommended.as_deref(), Some("deep"));
        let models = parse_acp_session(&json!({"configOptions":[
            {"type":"select","category":"model","options":[{"value":"example"}]},
            {"type":"select","category":"thought_level","currentValue":"retired",
             "options":[{"value":"normal"},{"value":"deep"},{"value":"normal"}]}
        ]}));
        assert_eq!(models[0].efforts, ["normal", "deep"]);
        assert_eq!(models[0].recommended, None);
    }

    #[test]
    fn claude_context_follows_the_docs() {
        assert_eq!(claude_context("claude-opus-5-5", "opus"), 1_000_000);
        assert_eq!(claude_context("claude-opus-4-7", "x"), 1_000_000);
        assert_eq!(claude_context("claude-opus-4-6", "x"), 200_000);
        assert_eq!(
            claude_context("claude-opus-4-6", "claude-opus-4-6[1m]"),
            1_000_000
        );
        assert_eq!(claude_context("claude-sonnet-4-6", "sonnet"), 200_000);
        assert_eq!(claude_context("claude-sonnet-5-5", "sonnet"), 1_000_000);
        assert_eq!(claude_context("claude-haiku-4-5", "haiku"), 200_000);
        assert_eq!(claude_context("claude-fable-5-1", "fable"), 1_000_000);
    }

    /// The save count moves only once the new cache is in place, so a reader at the new count reads the new file: a
    /// save whose file never lands (the rename fails) moves nothing.
    #[test]
    fn the_save_count_moves_once_the_file_is_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let path = cache_path(tmp.path());
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("held"), "").unwrap();
        let before = saves();
        assert!(
            Cache::default().save(&path).is_err(),
            "control: a folder where the file goes"
        );
        assert_eq!(saves(), before, "a save that never landed");
        std::fs::remove_dir_all(&path).unwrap();
        Cache::default().save(&path).unwrap();
        assert!(path.is_file());
        assert_eq!(saves(), before + 1, "the save that landed");
    }

    /// 1163: a picker that reads the cache while a refresh saves it never sees an empty or half-written file (which
    /// `Cache::load` turns into the default, so the picker falls back to the built-in list).
    #[test]
    fn a_load_during_saves_never_sees_a_truncated_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let path = cache_path(dir);
        let mut model = sequence_core::providers::registry().providers[0].models[0].clone();
        model.desc = "x".repeat(4096);
        let mut cache = Cache::default();
        cache.providers.insert(
            "claude".into(),
            CacheEntry {
                at_ms: 1,
                version: None,
                models: vec![model; 64],
            },
        );
        cache.save(&path).unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        let bad = std::thread::scope(|s| {
            let reader = s.spawn(|| {
                let (mut bad, mut reads) = (0, 0u64);
                while !done.load(std::sync::atomic::Ordering::SeqCst) || reads < 100 {
                    if Cache::load(&path) != cache {
                        bad += 1;
                    }
                    reads += 1;
                }
                bad
            });
            for _ in 0..2000 {
                cache.save(&path).unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            reader.join().unwrap()
        });
        let left: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(bad, 0, "loads that did not return the saved providers");
        assert_eq!(left.len(), 1, "no temp file is left behind: {left:?}");
    }

    /// 1163 on Windows: a scanner (Defender) or a save's rename can hold the cache file for a moment; a load in that
    /// moment still returns the saved cache, not the default, and a cache that is not there is the default at once.
    #[cfg(windows)]
    #[test]
    fn a_load_while_the_file_is_held_for_a_moment_still_returns_the_cache() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let path = cache_path(tmp.path());
        let mut cache = Cache::default();
        cache.providers.insert(
            "claude".into(),
            CacheEntry {
                at_ms: 1,
                version: None,
                models: vec![],
            },
        );
        cache.save(&path).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(
            std::fs::read_to_string(&path).is_err(),
            "the hold shuts readers out"
        );
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(held);
        });
        assert_eq!(Cache::load(&path), cache);
        release.join().unwrap();
        let t = std::time::Instant::now();
        assert_eq!(Cache::load(&tmp.path().join("none.json")), Cache::default());
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "no cache is no wait"
        );
    }
}
