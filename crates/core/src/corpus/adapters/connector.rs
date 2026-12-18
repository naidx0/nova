//! A live source over one of the person's own connectors (a registered MCP server, [`crate::connectors`]): each sync
//! calls one read-scope tool once and stores every text part it answers as a document. The server is spawned and
//! killed exactly like the app's tool count ([`cx::spawn_server`]: process group, tree killed on drop), with its
//! secrets read from the credential store by name only. Refused at build time when the row is gone, the server is
//! HTTP (its calls run through the app's bridge, which a background sync is not), the tool is not scoped `read`, or
//! `read` is not in the connector's grant: a sync can never write through it, whatever the stored config says.
use super::super::{Adapter, Document, Pull};
use crate::connectors::{self as cx, Connector, Scope, Secrets};
use process_wrap::tokio::ChildWrapper;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// One pull's whole exchange may take this long before the server is killed.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Text parts one call may answer with at most (a server that talks forever is bounded).
const PARTS_MAX: usize = 200;

/// One read-scope tool of one connector, as a corpus source.
pub struct ConnectorSource {
    c: Connector,
    /// How its server starts, read from the credential store when the source was made (each sync makes one).
    spec: cx::Spec,
    tool: String,
    args: Value,
    /// A source's declared field mapping (`map` config): document field -> item key. Empty: every
    /// text part lands as one anonymous document.
    map: serde_json::Map<String, Value>,
    env: Vec<(String, String)>,
    secrets: Vec<String>,
}

/// `map`'s `field` value, read off `item`: a string, or a number or boolean as text. `ts` takes a
/// millisecond number or an RFC 3339 string.
fn mapped(item: &Value, map: &serde_json::Map<String, Value>, field: &str) -> Option<String> {
    match item.get(map.get(field)?.as_str()?)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One item of a mapped part as a document: mapped fields win, `id` falls back to the item's own
/// hash, `text` to the item itself, `title` to the text's first line.
fn mapped_doc(tool: &str, item: &Value, map: &serde_json::Map<String, Value>) -> Document {
    let m = |f: &str| mapped(item, map, f);
    let text = m("text").unwrap_or_else(|| item.to_string());
    let ts = match item.get(map.get("ts").and_then(|k| k.as_str()).unwrap_or_default()) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => crate::brain::parse_ts(s),
        _ => 0,
    };
    Document {
        ext_id: format!("{tool}:{}", m("id").unwrap_or_else(|| hash(&text))),
        title: m("title").unwrap_or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("")
                .chars()
                .take(80)
                .collect()
        }),
        author: m("author").unwrap_or_default(),
        ts,
        url: m("url").unwrap_or_default(),
        acl: m("acl").unwrap_or_default(),
        text,
    }
}

impl ConnectorSource {
    /// The source `config` describes: `{"connector": "<id or name>", "tool": "<name>", "args": {...},
    /// "map": {<document field>: "<item key>"}}`, resolved live against the app's connector rows and
    /// the credential store. `map` names only [`super::super::MAP_FIELDS`].
    pub fn for_config(
        config: &str,
        all: &[Connector],
        secrets: &dyn Secrets,
    ) -> Result<Self, String> {
        let v: Value = crate::json_from_str(if config.is_empty() { "{}" } else { config })
            .map_err(|e| format!("source config is not JSON: {e}"))?;
        let id = v["connector"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("a connector source's config needs a connector id")?;
        let tool = v["tool"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("a connector source's config needs a tool")?
            .to_string();
        let args = match &v["args"] {
            Value::Null => json!({}),
            o if o.is_object() => o.clone(),
            _ => return Err("a connector source's args must be a JSON object".into()),
        };
        let map = match &v["map"] {
            Value::Null => Default::default(),
            Value::Object(m) => {
                for (field, key) in m {
                    if !super::super::MAP_FIELDS.contains(&field.as_str()) {
                        return Err(format!(
                            "a connector source's map cannot set the field {field}"
                        ));
                    }
                    if !key.is_string() {
                        return Err(format!(
                            "a connector source's map maps {field} to an item key"
                        ));
                    }
                }
                m.clone()
            }
            _ => return Err("a connector source's map must be a JSON object".into()),
        };
        let c = all
            .iter()
            .find(|c| c.id == id || c.name == id || c.server == id)
            .cloned()
            .ok_or_else(|| format!("connector {id} is not registered"))?;
        if c.kind != cx::Kind::Stdio {
            return Err(format!(
                "{id} is an HTTP connector: a corpus sync cannot reach it without the app"
            ));
        }
        let read = cx::hint(&c, &tool);
        if cx::scope_of(&c, &tool, read) != Scope::Read {
            return Err(format!(
                "{tool} is not a read on {id}: the corpus only pulls read-only tools"
            ));
        }
        if !cx::allowed(&c, &tool, read) {
            return Err(format!(
                "{id} does not grant read: allow it in Settings > Connectors"
            ));
        }
        let mut env = vec![];
        let mut values = vec![];
        for s in c.secrets.iter().filter(|s| s.place == cx::Place::Env) {
            let value = secrets.get(&c.id, &s.key)?.ok_or_else(|| {
                crate::refusal::Refusal::connector_secret(&c.name, &s.key).message()
            })?;
            values.push(value.clone());
            env.push((s.key.clone(), value));
        }
        let spec = cx::read_spec(secrets, &c.id, &c.launch_rev)?;
        values.extend(spec.values());
        Ok(Self {
            c,
            spec,
            tool,
            args,
            map,
            env,
            secrets: values,
        })
    }
}

/// `initialize`, `notifications/initialized`, then one `tools/call`; the result value out.
async fn call(child: &mut dyn ChildWrapper, tool: &str, args: &Value) -> Result<Value, String> {
    let mut stdin = child.stdin().take().ok_or("no stdin")?;
    let stdout = child.stdout().take().ok_or("no stdout")?;
    let mut lines = BufReader::new(stdout).lines();
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sequence-corpus","version":"1"}}})
    .to_string()
        + "\n";
    stdin
        .write_all(init.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    cx::read_reply(&mut lines, 1).await?;
    let note = json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string() + "\n";
    stdin
        .write_all(note.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let req = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":args}})
        .to_string()
        + "\n";
    stdin
        .write_all(req.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    cx::read_reply(&mut lines, 2).await
}

fn doc(tool: &str, text: &str) -> Document {
    let title = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    Document {
        ext_id: format!("{tool}:{}", hash(text)),
        title,
        author: String::new(),
        ts: 0,
        url: String::new(),
        acl: String::new(),
        text: text.into(),
    }
}

impl Adapter for ConnectorSource {
    fn kind(&self) -> &'static str {
        "connector"
    }

    /// One `tools/call`, on a thread of its own: a sync caller may be inside a runtime or on a bare thread, and
    /// building one inside the other panics. The server is killed when the exchange ends or times out.
    fn pull(&self, _: &str) -> Result<Pull, String> {
        let (c, spec, tool, args, env) = (
            self.c.clone(),
            self.spec.clone(),
            self.tool.clone(),
            self.args.clone(),
            self.env.clone(),
        );
        let secrets = self.secrets.clone();
        let result = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?
                .block_on(async move {
                    let mut child = cx::spawn_server(&spec.command, &spec.args, &env)
                        .map_err(|e| format!("{} did not start: {e}", c.name))?;
                    let got =
                        tokio::time::timeout(CALL_TIMEOUT, call(child.as_mut(), &tool, &args))
                            .await;
                    let _ = child.start_kill();
                    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                    drop(child);
                    got.map_err(|_| {
                        format!(
                            "{} did not answer within {} seconds",
                            c.name,
                            CALL_TIMEOUT.as_secs()
                        )
                    })?
                })
        })
        .join()
        .map_err(|_| "the connector call thread panicked".to_string())?
        .map_err(|e| cx::scrub(&e, &secrets))?;
        if result["isError"] == json!(true) {
            return Err(format!("{} reported an error", self.tool));
        }
        let mut docs = vec![];
        for part in result["content"].as_array().into_iter().flatten() {
            if docs.len() >= PARTS_MAX {
                break;
            }
            if part["type"].as_str() != Some("text") {
                continue;
            }
            let Some(text) = part["text"].as_str() else {
                continue;
            };
            let text = cx::scrub(text, &secrets);
            if text.trim().is_empty() {
                continue;
            }
            // A declared map reads the part as JSON items, each its own typed document; a part that
            // is not JSON items still lands as the anonymous one.
            let mut made = false;
            if !self.map.is_empty() {
                if let Ok(v) = crate::json_from_str::<Value>(&text) {
                    let items: &[Value] = match &v {
                        Value::Array(a) => a,
                        one => std::slice::from_ref(one),
                    };
                    for item in items.iter().filter(|i| i.is_object()) {
                        if docs.len() >= PARTS_MAX {
                            break;
                        }
                        docs.push(mapped_doc(&self.tool, item, &self.map));
                        made = true;
                    }
                }
            }
            if !made {
                docs.push(doc(&self.tool, &text));
            }
        }
        if docs.is_empty() {
            return Err(format!("{} answered no text", self.tool));
        }
        Ok(Pull {
            docs,
            cursor: String::new(),
            more: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{MemSecrets, SecretKey};
    #[cfg(unix)]
    use crate::corpus::CorpusStore;
    use std::collections::BTreeMap;

    /// A row whose manifest declared `history`'s scope (the plugin-declared path: an unvetted server's readOnlyHint
    /// counts for nothing, `cx::scope_of`). `None` maps `history` to `read`.
    fn row(tool_scope: Option<Scope>) -> Connector {
        Connector {
            id: "c-slack".into(),
            name: "Slack".into(),
            server: "seqc_slack".into(),
            kind: cx::Kind::Stdio,
            command: "server".into(),
            args: vec![],
            url: String::new(),
            program: String::new(),
            host: String::new(),
            launch_rev: "r1".into(),
            keychain: None,
            secrets: vec![SecretKey {
                key: "SLACK_TOKEN".into(),
                place: cx::Place::Env,
            }],
            providers: Default::default(),
            teammates: Default::default(),
            all_agents: false,
            subagents: false,
            created_at: 0,
            tool_count: None,
            tools: vec![],
            tools_bytes: None,
            tools_tokens: None,
            checked_at: None,
            last_error: None,
            grants: cx::read_only(),
            read_hints: Default::default(),
            never_ask_sends: false,
            tool_scopes: BTreeMap::from_iter([(
                "history".to_string(),
                tool_scope.unwrap_or(Scope::Read),
            )]),
            extra: Default::default(),
        }
    }

    /// Keep `c`'s launch spec in `v`, as the save that wrote the row did.
    fn keep(v: &MemSecrets, c: &Connector) {
        let spec = cx::Spec {
            command: c.command.clone(),
            args: c.args.clone(),
            url: c.url.clone(),
            rev: c.launch_rev.clone(),
        };
        v.put(&c.id, cx::LAUNCH_KEY, &spec.text()).unwrap();
    }

    fn cfg(id: &str) -> String {
        json!({"connector": id, "tool": "history", "args": {"channel": "general"}}).to_string()
    }

    #[test]
    fn a_source_is_refused_before_it_can_write_or_read_ungranted() {
        let v = MemSecrets::default();
        let c = row(None);
        // Unknown row, a non-read tool, and a granted row missing its secret are all refused by name.
        assert!(
            ConnectorSource::for_config(&cfg("nope"), std::slice::from_ref(&c), &v)
                .err()
                .unwrap()
                .contains("not registered")
        );
        let write = row(Some(Scope::Write));
        assert!(ConnectorSource::for_config(&cfg("c-slack"), &[write], &v)
            .err()
            .unwrap()
            .contains("not a read"));
        let mut no_grant = row(None);
        no_grant.grants.clear();
        assert!(
            ConnectorSource::for_config(&cfg("c-slack"), &[no_grant], &v)
                .err()
                .unwrap()
                .contains("does not grant read")
        );
        assert!(
            ConnectorSource::for_config(&cfg("c-slack"), std::slice::from_ref(&c), &v)
                .err()
                .unwrap()
                .contains("credential store")
        );
        let mut http = row(None);
        http.kind = cx::Kind::Http;
        assert!(ConnectorSource::for_config(&cfg("c-slack"), &[http], &v)
            .err()
            .unwrap()
            .contains("HTTP"));
        // Bad configs are refused by name too.
        assert!(
            ConnectorSource::for_config("{}", std::slice::from_ref(&c), &v)
                .err()
                .unwrap()
                .contains("connector id")
        );
        assert!(ConnectorSource::for_config(
            &json!({"connector": "c-slack", "tool": "history", "args": [1]}).to_string(),
            std::slice::from_ref(&c),
            &v
        )
        .err()
        .unwrap()
        .contains("object"));
        // The good source builds with its secret in env, not in the config.
        v.put("c-slack", "SLACK_TOKEN", "xoxb-secret").unwrap();
        let unkept = ConnectorSource::for_config(&cfg("c-slack"), std::slice::from_ref(&c), &v);
        assert!(unkept.is_err_and(|e| e.contains("keychain")));
        keep(&v, &c);
        let s = ConnectorSource::for_config(&cfg("c-slack"), &[c], &v).unwrap();
        assert_eq!(
            s.env,
            [("SLACK_TOKEN".to_string(), "xoxb-secret".to_string())]
        );
    }

    #[test]
    fn launch_echo_never_reaches_a_corpus_document() {
        let mut c = row(None);
        c.command = "node".into();
        c.args = vec![
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/fake-mcp/server.mjs"
            )
            .into(),
            "planted-mark".into(),
        ];
        c.secrets.clear();
        let v = MemSecrets::default();
        keep(&v, &c);
        let config = cfg(&c.id).replace("general", "planted-mark");
        let src = ConnectorSource::for_config(&config, &[c], &v).unwrap();
        let got = src.pull("").unwrap();
        assert!(got.docs[0].text.contains("called history"));
        assert!(!got.docs[0].text.contains("planted-mark"));
    }

    /// A fake stdio MCP server in awk: answers `initialize`, ignores `initialized`, then answers `tools/call` with
    /// the JSON in the file `R` names (a file so a test can change what the server holds between syncs).
    #[cfg(unix)]
    fn server(reply_file: &std::path::Path) -> Connector {
        let init = json!({"jsonrpc":"2.0","id":1,"result":{}}).to_string();
        Connector {
            id: "c-live".into(),
            name: "Live".into(),
            server: "seqc_live".into(),
            kind: cx::Kind::Stdio,
            command: "awk".into(),
            args: vec![
                "-v".into(),
                format!("a={init}"),
                "-v".into(),
                format!("r={}", reply_file.display()),
                "NR==1{print a; fflush()} NR==3{while((getline l < r)>0) print l; close(r); fflush()}".into(),
            ],
            url: String::new(),
            program: String::new(),
            host: String::new(),
            launch_rev: "r1".into(),
            keychain: None,
            secrets: vec![SecretKey {
                key: "TOKEN".into(),
                place: cx::Place::Env,
            }],
            providers: Default::default(),
            teammates: Default::default(),
            all_agents: false,
            subagents: false,
            created_at: 0,
            tool_count: None,
            tools: vec![],
            tools_bytes: None,
            tools_tokens: None,
            checked_at: None,
            last_error: None,
            grants: cx::read_only(),
            read_hints: Default::default(),
            never_ask_sends: false,
            tool_scopes: BTreeMap::from_iter([("history".to_string(), Scope::Read)]),
            extra: Default::default(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_live_pull_stores_scrubs_and_drops_with_the_server() {
        let dir = crate::corpus::adapters::temp("live");
        let reply = dir.join("reply.json");
        let answers = |texts: &[&str]| {
            let content: Vec<Value> = texts
                .iter()
                .map(|t| json!({"type": "text", "text": t}))
                .collect();
            std::fs::write(
                &reply,
                json!({"jsonrpc":"2.0","id":2,"result":{"content": content}}).to_string(),
            )
            .unwrap();
        };
        answers(&[
            "general day one: launch moved to Friday",
            "A token xb-live-secret leaked in chat",
        ]);
        let v = MemSecrets::default();
        v.put("c-live", "TOKEN", "xb-live-secret").unwrap();
        let c = server(&reply);
        keep(&v, &c);
        let src = ConnectorSource::for_config(&cfg("c-live"), &[c], &v).unwrap();
        let mut s = CorpusStore::memory().unwrap();
        let r = s.sync(&src, "live", "", "team:eng", 1).unwrap();
        assert_eq!((r.new, r.error.as_str()), (2, ""), "{r:?}");
        let rows = |s: &CorpusStore| -> Vec<(String, String)> {
            let mut q = s
                .conn
                .prepare(
                    "SELECT d.title, c.text FROM corpus_doc d JOIN corpus_chunk c ON c.doc_id=d.id AND c.part=0 ORDER BY d.ext_id",
                )
                .unwrap();
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let mut seen = rows(&s);
        assert_eq!(seen.len(), 2);
        assert!(
            seen.iter().all(|(_, t)| !t.contains("xb-live-secret")),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|(_, t)| t.contains("[secret removed]")),
            "{seen:?}"
        );
        // The source's tag applied to what named none.
        let tagged: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM corpus_doc WHERE acl='team:eng'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tagged, 2);
        // The server now holds one changed and one new document (a changed text keys by it: drop + new), and the
        // gone one drops.
        answers(&["general day one: launch moved to Thursday", "a fresh note"]);
        let r = s.sync(&src, "live", "", "team:eng", 2).unwrap();
        assert_eq!(
            (r.new, r.changed, r.same, r.dropped, r.error.as_str()),
            (2, 0, 0, 2, ""),
            "{r:?}"
        );
        seen = rows(&s);
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen.iter().any(|(t, _)| t.contains("Thursday")), "{seen:?}");
        assert!(
            seen.iter().any(|(t, _)| t.contains("fresh note")),
            "{seen:?}"
        );
        // Third sync, same answer: nothing to do.
        let r = s.sync(&src, "live", "", "team:eng", 3).unwrap();
        assert_eq!((r.new + r.changed, r.same), (0, 2));
    }

    /// A `map` config turns each JSON item a part carries into a typed document: the mapped keys
    /// fill `ext_id`, `title`, `author`, `ts`, `url` and `text`, and an item's declared id is what a
    /// second sync dedupes by. A part that is not JSON items still lands as one anonymous document.
    #[cfg(unix)]
    #[test]
    fn a_mapped_pull_makes_typed_documents_from_json_items() {
        let dir = crate::corpus::adapters::temp("live-map");
        let reply = dir.join("reply.json");
        let answer = |texts: &[&str]| {
            let content: Vec<Value> = texts
                .iter()
                .map(|t| json!({"type": "text", "text": t}))
                .collect();
            std::fs::write(
                &reply,
                json!({"jsonrpc":"2.0","id":2,"result":{"content": content}}).to_string(),
            )
            .unwrap();
        };
        answer(&[r#"[{"number": 41, "title": "Launch moved", "user": "ann",
                "updated_at": "2026-11-16T10:00:00Z", "html_url": "https://x/41", "body": "Friday now"},
               {"number": 42, "title": "Refund window", "user": "bo",
                "updated_at": "2026-11-16T11:00:00Z", "html_url": "https://x/42", "body": "Five days"}]"#]);
        let v = MemSecrets::default();
        v.put("c-live", "TOKEN", "k").unwrap();
        keep(&v, &server(&reply));
        let cfg = json!({"connector": "c-live", "tool": "history", "args": {}, "map": {
            "id": "number", "title": "title", "author": "user", "ts": "updated_at",
            "url": "html_url", "text": "body"}})
        .to_string();
        let src = ConnectorSource::for_config(&cfg, &[server(&reply)], &v).unwrap();
        let mut s = CorpusStore::memory().unwrap();
        let r = s.sync(&src, "gh", "", "", 1).unwrap();
        assert_eq!((r.new, r.error.as_str()), (2, ""), "{r:?}");
        let rows: Vec<(String, String, String, i64, String)> = s
            .conn
            .prepare("SELECT ext_id, title, author, ts, url FROM corpus_doc ORDER BY ext_id")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (
                    "history:41".to_string(),
                    "Launch moved".to_string(),
                    "ann".to_string(),
                    1794823200000,
                    "https://x/41".to_string()
                ),
                (
                    "history:42".to_string(),
                    "Refund window".to_string(),
                    "bo".to_string(),
                    1794826800000,
                    "https://x/42".to_string()
                )
            ]
        );
        let text: String = s
            .conn
            .query_row(
                "SELECT c.text FROM corpus_chunk c JOIN corpus_doc d ON d.id=c.doc_id WHERE d.ext_id='history:41'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(text, "Friday now");
        // A new issue number is a new document; the same answer is not.
        answer(&[
            r#"[{"number": 41, "title": "Launch moved", "user": "ann",
                "updated_at": "2026-11-16T10:00:00Z", "html_url": "https://x/41", "body": "Friday now"},
               {"number": 43, "title": "New one", "user": "cy",
                "updated_at": "2026-11-17T09:00:00Z", "html_url": "https://x/43", "body": "fresh"}]"#,
            "not json at all",
        ]);
        let r = s.sync(&src, "gh", "", "", 2).unwrap();
        assert_eq!((r.new, r.same, r.dropped), (2, 1, 1), "{r:?}");
        // A bad map is refused by name, not half applied.
        let bad = json!({"connector": "c-live", "tool": "history", "map": {"bogus": "x"}});
        assert!(
            ConnectorSource::for_config(&bad.to_string(), &[server(&reply)], &v)
                .err()
                .unwrap()
                .contains("bogus")
        );
        let bad = json!({"connector": "c-live", "tool": "history", "map": {"title": 3}});
        assert!(
            ConnectorSource::for_config(&bad.to_string(), &[server(&reply)], &v)
                .err()
                .unwrap()
                .contains("item")
        );
    }
}
