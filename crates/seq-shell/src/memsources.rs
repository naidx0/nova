//! Asks the memory sources (`sequence_core::memsource`: a connector that declares itself one, such as the Supermemory
//! catalogue entry, while it is switched on for the turn's agent) through their MCP server: a turn's recall calls each
//! one's search tool with the turn's words and fuses the hits with the local notes; with a source's "Also save" on, the
//! person's own new notes go to its save tool. Nothing is asked of a connector that declares no memory or is off. A
//! source's sign-in lives where the connector's always does (the OS credential store); a call reads it as a header and
//! never writes it anywhere. HTTP connectors only: a stdio plugin that declares memory is not asked yet.
use sequence_core::connectors::{Connector, Kind, Place, Secrets};
use sequence_core::memsource::{self, Source};
use sequence_core::recall::RemoteHit;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// The longest a turn waits for a source: a slow one never holds a turn up for long.
pub const TURN_WAIT: Duration = Duration::from_secs(3);
/// The longest a save waits.
pub const SAVE_WAIT: Duration = Duration::from_secs(10);
/// The most notes one save sends to a source.
pub const SAVE_MAX: usize = 20;

/// The connector's headers from the credential store; `None` while one is missing (not signed in).
fn headers(c: &Connector, vault: &(dyn Secrets + Sync)) -> Option<Vec<(String, String)>> {
    c.secrets
        .iter()
        .filter(|k| k.place == Place::Header)
        .map(|k| Some((k.key.clone(), vault.get(&c.id, &k.key).ok()??)))
        .collect()
}

/// One `tools/call` on connector `c`'s MCP server: `initialize`, then the call; its `result` or a plain error that
/// never carries a header value.
pub async fn call(
    c: &Connector,
    vault: &(dyn Secrets + Sync),
    tool: &str,
    args: Value,
    wait: Duration,
) -> Result<Value, String> {
    if c.kind != Kind::Http {
        return Err(format!(
            "{} runs on this computer; only a server is asked for memory.",
            c.name
        ));
    }
    let h = headers(c, vault).ok_or_else(|| format!("{} is not signed in.", c.name))?;
    let b = seq_http_bridge::Bridge::new(&c.url, &h, wait)?;
    let scrub = |e: String| h.iter().fold(e, |e, (_, v)| e.replace(v.as_str(), "***"));
    let reply = |msgs: Vec<Value>, id: u64| -> Result<Value, String> {
        let v = msgs
            .into_iter()
            .find(|m| m["id"] == json!(id))
            .ok_or("the server did not answer")?;
        match v.get("error") {
            Some(e) => Err(format!(
                "the server refused: {}",
                e["message"].as_str().unwrap_or("error")
            )),
            None => Ok(v["result"].clone()),
        }
    };
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sequence","version":"1"}}});
    reply(b.send(&init).await.map_err(scrub)?, 1).map_err(scrub)?;
    b.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await
        .map_err(scrub)?;
    let r = reply(
        b.send(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}})).await.map_err(scrub)?,
        2,
    )
    .map_err(scrub)?;
    if r["isError"] == json!(true) {
        return Err(scrub(format!("{} answered an error", c.name)));
    }
    Ok(r)
}

/// What one source finds for `query`.
pub async fn search(
    s: &Source,
    vault: &(dyn Secrets + Sync),
    query: &str,
    wait: Duration,
) -> Result<Vec<RemoteHit>, String> {
    let r = call(
        &s.connector,
        vault,
        &s.decl.tool,
        json!({ s.decl.arg.clone(): query }),
        wait,
    )
    .await?;
    Ok(memsource::hits(s.name(), &r))
}

/// What the memory sources add to a turn of `prompt`, best of each first: the ones the turn's own run gets as a
/// connector (`enabled_for`: its agent's switch, or its teammate's). A source that is slow or refuses adds nothing
/// (said on stderr). The store is not held while they answer.
pub async fn for_turn(
    store: &Mutex<Store>,
    vault: &(dyn Secrets + Sync),
    prompt: &str,
    agent: &str,
    teammate: Option<&str>,
) -> Vec<RemoteHit> {
    let sources = store.lock().unwrap().memory_sources().unwrap_or_default();
    let mut out = vec![];
    for s in sources.iter().filter(|s| {
        s.connector.kind == Kind::Http
            && sequence_core::connectors::enabled_for(&s.connector, agent, teammate, 0)
    }) {
        match search(s, vault, prompt, TURN_WAIT).await {
            Ok(h) => out.extend(h),
            Err(e) => eprintln!("[memory] {}: {e}", s.name()),
        }
    }
    out
}

/// Sends each source with "Also save" on the person's own notes written since the last save (at most [`SAVE_MAX`]),
/// moving its cursor past each one it took. Returns how many went.
pub async fn save_new(store: &Mutex<Store>, vault: &(dyn Secrets + Sync)) -> Result<usize, String> {
    let sources = store.lock().unwrap().memory_sources()?;
    let mut sent = 0;
    for s in sources.iter().filter(|s| s.decl.save) {
        let Some(tool) = s.decl.save_tool.as_deref() else {
            continue;
        };
        let out = store
            .lock()
            .unwrap()
            .memory_source_outbox(s.id(), SAVE_MAX)?;
        for e in out {
            call(
                &s.connector,
                vault,
                tool,
                json!({ s.decl.save_arg.clone(): e.text }),
                SAVE_WAIT,
            )
            .await?;
            store.lock().unwrap().memory_source_sent(s.id(), e.id)?;
            sent += 1;
        }
    }
    Ok(sent)
}

/// [`save_new`] in the background, after a turn; a failure waits for the next turn.
pub fn save_soon(store: Arc<Mutex<Store>>) {
    crate::rt::spawn(async move {
        if let Err(e) = save_new(&store, &crate::connectors::Vault).await {
            eprintln!("[memory] save to a memory source: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::connectors::MemSecrets;
    use sequence_core::memlayers::{Layer, MemOpts, Place as At, Who};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    type Seen = Arc<Mutex<Vec<(String, Value, String)>>>;

    /// A fake MCP memory server on this computer: answers `initialize`, takes notifications (202), and answers a
    /// `tools/call` of `search_memory` with `found` (or 401 to any bearer but `good`); keeps each call's method, params
    /// and Authorization.
    fn fake(good: &'static str, found: Value) -> (String, Seen) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        let seen: Seen = Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    continue;
                }
                let (mut auth, mut len) = (String::new(), 0usize);
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').unwrap_or_default();
                    match k.to_ascii_lowercase().as_str() {
                        "authorization" => auth = v.trim().to_string(),
                        "content-length" => len = v.trim().parse().unwrap_or(0),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let msg: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let method = msg["method"].as_str().unwrap_or_default().to_string();
                log.lock()
                    .unwrap()
                    .push((method.clone(), msg["params"].clone(), auth.clone()));
                let (status, out) = if auth != format!("Bearer {good}") {
                    ("401 Unauthorized", String::new())
                } else if msg.get("id").is_none() {
                    ("202 Accepted", String::new())
                } else {
                    let result = match method.as_str() {
                        "initialize" => {
                            json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "serverInfo": { "name": "fake", "version": "1" } })
                        }
                        _ if msg["params"]["name"] == "search_memory" => found.clone(),
                        _ => json!({ "content": [{ "type": "text", "text": "Saved." }] }),
                    };
                    (
                        "200 OK",
                        json!({ "jsonrpc": "2.0", "id": msg["id"], "result": result }).to_string(),
                    )
                };
                let _ = write!(c, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}", out.len());
            }
        });
        (url, seen)
    }

    fn answer() -> Value {
        json!({ "content": [{ "type": "text", "text": "{\"results\":[{\"id\":\"m1\",\"memory\":\"The launch is on May 4\"},{\"id\":\"m2\",\"memory\":\"Pricing has a free tier\"}]}" }] })
    }

    /// Supermemory connected the catalogue's way with a planted token, then pointed at the fake server.
    fn connected(store: &Mutex<Store>, vault: &MemSecrets, url: &str, token: &str) -> Connector {
        let s = store.lock().unwrap();
        let mut c =
            crate::connectors::connect(&s, vault, "supermemory", Some(token), &["claude"]).unwrap();
        c.url = url.to_string();
        s.put_connector(&c).unwrap();
        c
    }

    /// The Supermemory catalogue entry declares itself a memory source; connected with a planted token, the token is
    /// only in the credential store: no file of the app's data folder holds it (the scan finds a planted copy).
    #[test]
    fn supermemory_connects_as_a_memory_source_and_its_token_never_touches_disk() {
        const PLANTED: &str = "sm_planted_FAKE_4f9c2b7e1d";
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path().join("sequence.db")).unwrap();
        s.set_connector_specs(std::sync::Arc::new(MemSecrets::default()));
        let store = Mutex::new(s);
        let vault = MemSecrets::default();
        let c = connected(&store, &vault, "https://mcp.supermemory.ai/mcp", PLANTED);
        let sources = store.lock().unwrap().memory_sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(
            (sources[0].id(), sources[0].decl.tool.as_str()),
            (c.id.as_str(), "search_memory")
        );
        assert_eq!(sources[0].decl.save_tool.as_deref(), Some("add_memory"));
        assert!(!sources[0].decl.save, "writes stay local");
        assert_eq!(
            vault.get(&c.id, "Authorization").unwrap().as_deref(),
            Some(format!("Bearer {PLANTED}").as_str())
        );
        drop(store);
        let has = |p: &std::path::Path| {
            std::fs::read(p)
                .unwrap()
                .windows(PLANTED.len())
                .any(|w| w == PLANTED.as_bytes())
        };
        let files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        assert!(!files.is_empty());
        for f in &files {
            assert!(!has(f), "{} holds the token", f.display());
        }
        let control = dir.path().join("control.json");
        std::fs::write(&control, format!("{{\"k\":\"{PLANTED}\"}}")).unwrap();
        assert!(has(&control), "the scan finds a planted copy");
    }

    /// A turn's recall asks every memory source with the turn's words and fuses its hits, marked with its name; a source
    /// switched off is not asked, and one that refuses adds nothing.
    #[test]
    fn a_turns_recall_asks_the_memory_sources_and_fuses_their_hits() {
        let (url, seen) = fake("tok-ok", answer());
        let store = Mutex::new(Store::memory_db().unwrap());
        let t = {
            let s = store.lock().unwrap();
            s.mem_remember(
                &Who::Person("me".into()),
                &At::default(),
                Layer::Person,
                "Deploys go through Vercel",
                &MemOpts::default(),
            )
            .unwrap();
            s.create_thread_as("Chat", "claude", None, "chat", None)
                .unwrap()
        };
        let vault = MemSecrets::default();
        assert!(
            crate::rt::block_on(for_turn(&store, &vault, "launch deploys", "claude", None))
                .is_empty()
        );
        assert!(
            seen.lock().unwrap().is_empty(),
            "nothing is asked before a source is connected"
        );
        let mut c = connected(&store, &vault, &url, "tok-ok");
        let remote =
            crate::rt::block_on(for_turn(&store, &vault, "launch deploys", "claude", None));
        assert_eq!(
            remote.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(),
            ["The launch is on May 4", "Pricing has a free tier"]
        );
        let calls = seen.lock().unwrap().clone();
        let (_, params, auth) = calls.iter().find(|c| c.0 == "tools/call").unwrap();
        assert_eq!(
            (
                params["name"].as_str(),
                params["arguments"]["query"].as_str()
            ),
            (Some("search_memory"), Some("launch deploys"))
        );
        assert_eq!(auth, "Bearer tok-ok");
        {
            let s = store.lock().unwrap();
            let r = s
                .mem_recall_turn_with("launch deploys", 24_000, t, None, None, &remote)
                .unwrap();
            let block = r.block(None).0;
            assert!(
                block.contains("- supermemory: The launch is on May 4"),
                "{block}"
            );
            assert!(block.contains("Deploys go through Vercel"), "{block}");
            assert_eq!(s.mem_requests(1).unwrap()[0].remote, 2);
        }
        vault
            .put(&c.id, "Authorization", "Bearer tok-wrong")
            .unwrap();
        assert!(
            crate::rt::block_on(for_turn(&store, &vault, "launch", "claude", None)).is_empty(),
            "a refusal adds nothing"
        );
        c.providers.insert("claude".into(), false);
        store.lock().unwrap().put_connector(&c).unwrap();
        let before = seen.lock().unwrap().len();
        crate::rt::block_on(for_turn(&store, &vault, "launch", "claude", None));
        assert_eq!(
            seen.lock().unwrap().len(),
            before,
            "switched off: not asked"
        );
        // Control: off for Claude is off for Claude's turns only. Connect switched it on for every agent, so
        // Codex's turn still asks it.
        crate::rt::block_on(for_turn(&store, &vault, "launch", "codex", None));
        assert!(
            seen.lock().unwrap().len() > before,
            "off for one agent: another agent's turn still asks"
        );
        // Off for every agent (the Tools switch): no turn asks it.
        sequence_core::connectors::switch_agents(&mut c, false);
        store.lock().unwrap().put_connector(&c).unwrap();
        let before = seen.lock().unwrap().len();
        for agent in ["claude", "codex", "opencode"] {
            crate::rt::block_on(for_turn(&store, &vault, "launch", agent, None));
        }
        assert_eq!(
            seen.lock().unwrap().len(),
            before,
            "off for every agent: not asked"
        );
    }

    /// "Also save" sends the person's notes written after it was turned on to the source's save tool, once each.
    #[test]
    fn also_save_sends_new_notes_to_the_sources_save_tool_once() {
        let (url, seen) = fake("tok-ok", answer());
        let store = Mutex::new(Store::memory_db().unwrap());
        let vault = MemSecrets::default();
        let c = connected(&store, &vault, &url, "tok-ok");
        let me = Who::Person("me".into());
        store
            .lock()
            .unwrap()
            .mem_remember(
                &me,
                &At::default(),
                Layer::Person,
                "not sent",
                &MemOpts::default(),
            )
            .unwrap();
        assert_eq!(
            crate::rt::block_on(save_new(&store, &vault)).unwrap(),
            0,
            "off by default"
        );
        store
            .lock()
            .unwrap()
            .memory_source_save(&c.id, true)
            .unwrap();
        store
            .lock()
            .unwrap()
            .mem_remember(
                &me,
                &At::default(),
                Layer::Person,
                "Prefers short replies",
                &MemOpts::default(),
            )
            .unwrap();
        assert_eq!(crate::rt::block_on(save_new(&store, &vault)).unwrap(), 1);
        assert_eq!(
            crate::rt::block_on(save_new(&store, &vault)).unwrap(),
            0,
            "once"
        );
        let calls = seen.lock().unwrap().clone();
        let saved: Vec<&Value> = calls
            .iter()
            .filter(|c| c.0 == "tools/call")
            .map(|c| &c.1)
            .collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            (
                saved[0]["name"].as_str(),
                saved[0]["arguments"]["content"].as_str()
            ),
            (Some("add_memory"), Some("Prefers short replies"))
        );
    }
}
