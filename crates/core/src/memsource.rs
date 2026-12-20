//! Memory sources: a connector that declares itself one (its `memory` field: the MCP tool that searches it, the argument
//! the words go in, and the tool that saves to it) is asked by a turn's recall while it is switched on for that turn's
//! agent, and its hits rank with the local notes by reciprocal rank fusion, each marked with its name
//! ([`crate::recall::RemoteHit`], [`Store::mem_recall_turn_with`]). Writes stay local unless the source's own `save`
//! setting is on; then the person's own new notes go to it too, once each. The core holds the declarations, the
//! fusion, the outbox and the reading of a tool's answer; the shell makes the calls (`seq_shell::memsources`).
use crate::connectors::Connector;
use crate::memlayers::MemEntry;
use crate::recall::RemoteHit;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The connector field that declares a memory source.
pub const FIELD: &str = "memory";
/// The most hits one source adds to a turn.
pub const HITS_MAX: usize = 5;

/// What a connector declares to be a memory source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decl {
    /// The MCP tool that searches it.
    pub tool: String,
    /// The argument the turn's words go in.
    #[serde(default = "query")]
    pub arg: String,
    /// The MCP tool that saves a note to it, when it takes notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_tool: Option<String>,
    /// The argument a saved note's text goes in.
    #[serde(default = "content")]
    pub save_arg: String,
    /// Whether the person's own new notes also go to it. Off unless the person turns it on.
    #[serde(default)]
    pub save: bool,
}

fn query() -> String {
    "query".into()
}
fn content() -> String {
    "content".into()
}

/// One memory source: the connector it is and what it declared.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub connector: Connector,
    pub decl: Decl,
}

impl Source {
    pub fn id(&self) -> &str {
        &self.connector.id
    }
    pub fn name(&self) -> &str {
        &self.connector.name
    }
}

/// A connector's declaration, if it is a memory source.
pub fn decl(c: &Connector) -> Option<Decl> {
    serde_json::from_value(c.extra.get(FIELD)?.clone()).ok()
}

/// Whether a connector is switched on for any agent (a turn of that agent could use it).
pub fn enabled(c: &Connector) -> bool {
    c.all_agents || c.providers.values().any(|on| *on) || c.teammates.values().any(|on| *on)
}

fn cursor_key(id: &str) -> String {
    format!("mem.source.{id}.sent")
}

/// The hits a search tool's answer holds, marked with `source`: its structured `results` or `memories` when it gives
/// them, else each line of its text (a bullet or a number before it dropped), at most [`HITS_MAX`].
pub fn hits(source: &str, result: &Value) -> Vec<RemoteHit> {
    let structured = [&result["structuredContent"], result]
        .into_iter()
        .flat_map(|v| [&v["results"], &v["memories"]])
        .find_map(|v| v.as_array());
    let texts = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["text"].as_str());
    let from_json = structured.cloned().or_else(|| {
        texts.clone().find_map(|t| {
            let v: Value = serde_json::from_str(t).ok()?;
            let found = [&v["results"], &v["memories"]]
                .into_iter()
                .find_map(|a| a.as_array().cloned());
            found.or_else(|| v.as_array().cloned())
        })
    });
    let mut out: Vec<RemoteHit> = match from_json {
        Some(items) => items
            .iter()
            .filter_map(|r| {
                let text = ["memory", "chunk", "content", "text"]
                    .iter()
                    .find_map(|k| r[*k].as_str())
                    .or(r.as_str())?;
                let at = [&r["system"]["updatedAt"], &r["updatedAt"]]
                    .into_iter()
                    .find_map(|v| v.as_str())
                    .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                    .map_or(0, |t| t.as_millisecond());
                Some(RemoteHit {
                    id: r["id"].as_str().unwrap_or(text).to_string(),
                    text: text.trim().to_string(),
                    source: source.into(),
                    at,
                })
            })
            .collect(),
        None => texts
            .flat_map(str::lines)
            .map(|l| {
                l.trim()
                    .trim_start_matches(['-', '*'])
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')')
                    .trim()
            })
            .filter(|l| l.len() > 2)
            .map(|l| RemoteHit {
                id: l.to_string(),
                text: l.to_string(),
                source: source.into(),
                at: 0,
            })
            .collect(),
    };
    out.retain(|h| !h.text.is_empty());
    out.truncate(HITS_MAX);
    out
}

impl Store {
    /// The memory sources a turn asks: every connector that declares one and is switched on for an agent.
    pub fn memory_sources(&self) -> Result<Vec<Source>, String> {
        Ok(self
            .connectors()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(enabled)
            .filter_map(|c| decl(&c).map(|decl| Source { connector: c, decl }))
            .collect())
    }

    /// Turns a source's "Also save" on or off. Turned on, it sends only notes written after now.
    pub fn memory_source_save(&self, id: &str, on: bool) -> Result<Decl, String> {
        let mut c = self
            .connectors()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("No connector {id}."))?;
        let mut d = decl(&c).ok_or_else(|| format!("{} is not a memory source.", c.name))?;
        if on && d.save_tool.is_none() {
            return Err(format!("{} does not take notes.", c.name));
        }
        if on && !d.save {
            let newest: i64 = self
                .conn
                .query_row("SELECT IFNULL(MAX(id),0) FROM mem_entries", [], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;
            self.set_kv(&cursor_key(id), &newest.to_string())
                .map_err(|e| e.to_string())?;
        }
        d.save = on;
        c.extra.insert(
            FIELD.into(),
            serde_json::to_value(&d).map_err(|e| e.to_string())?,
        );
        self.put_connector(&c).map_err(|e| e.to_string())?;
        Ok(d)
    }

    /// The notes source `id` is sent next: with its "Also save" on, the person's own live notes (never a workspace's,
    /// which stays among its members) written after the last one sent, oldest first, at most `limit`.
    pub fn memory_source_outbox(&self, id: &str, limit: usize) -> Result<Vec<MemEntry>, String> {
        let on = self
            .memory_sources()?
            .iter()
            .any(|s| s.id() == id && s.decl.save && s.decl.save_tool.is_some());
        if !on {
            return Ok(vec![]);
        }
        let after: i64 = self
            .kv(&cursor_key(id))
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(i64::MAX);
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {} FROM mem_entries WHERE id > ?1 AND deleted_at IS NULL AND superseded_by IS NULL
                 AND owner_kind='person' AND owner_id='me' AND layer='person' AND local_only=0
                 AND (valid_until IS NULL OR valid_until > ?3) ORDER BY id LIMIT ?2",
                crate::memlayers::COLS
            ))
            .map_err(|e| e.to_string())?;
        let v = st
            .query_map(
                rusqlite::params![after, limit as i64, crate::store::now()],
                crate::memlayers::row,
            )
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())?;
        Ok(v)
    }

    /// Source `id` took the notes up to `upto`.
    pub fn memory_source_sent(&self, id: &str, upto: i64) -> Result<(), String> {
        let now: i64 = self
            .kv(&cursor_key(id))
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        self.set_kv(&cursor_key(id), &now.max(upto).to_string())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{validate, Draft, Kind};
    use crate::memlayers::{Layer, MemOpts, Place, Who};
    use serde_json::json;

    /// An HTTP connector named `name`, switched on for Claude when `on`, declaring `memory` when given.
    fn connector(s: &Store, name: &str, on: bool, memory: Option<Value>) -> Connector {
        let d = Draft {
            name: name.into(),
            kind: Kind::Http,
            url: format!("https://{}.example/mcp", name.to_lowercase()),
            ..Draft::default()
        };
        let mut c = validate(&d, &[], &s.connectors().unwrap()).unwrap();
        c.providers.insert("claude".into(), on);
        if let Some(m) = memory {
            c.extra.insert(FIELD.into(), m);
        }
        s.put_connector(&c).unwrap();
        c
    }

    /// A connector is a memory source when it declares one and is switched on for an agent; not otherwise.
    #[test]
    fn a_switched_on_connector_that_declares_memory_is_a_source() {
        let s = Store::memory_db().unwrap();
        let decl = json!({ "tool": "search_memory", "save_tool": "add_memory" });
        connector(&s, "Recall", true, Some(decl.clone()));
        connector(&s, "Off", false, Some(decl));
        connector(&s, "Plain", true, None);
        let all = s.memory_sources().unwrap();
        assert_eq!(all.iter().map(|x| x.name()).collect::<Vec<_>>(), ["Recall"]);
        let d = &all[0].decl;
        assert_eq!(
            (
                d.tool.as_str(),
                d.arg.as_str(),
                d.save_tool.as_deref(),
                d.save
            ),
            ("search_memory", "query", Some("add_memory"), false),
            "writes stay local by default"
        );
    }

    /// A search tool's answer reads as hits: structured results, JSON in its text, or one hit per line of text.
    #[test]
    fn a_search_answer_reads_as_hits_marked_with_the_source() {
        let structured = json!({ "structuredContent": { "results": [{ "id": "m1", "memory": "Launch is May 4", "system": { "updatedAt": "2026-11-01T10:00:00Z" } }] } });
        let h = hits("Supermemory", &structured);
        assert_eq!(
            (h[0].id.as_str(), h[0].text.as_str(), h[0].source.as_str()),
            ("m1", "Launch is May 4", "Supermemory")
        );
        assert!(h[0].at > 0);
        let in_text = json!({ "content": [{ "type": "text", "text": "{\"memories\":[{\"id\":\"a\",\"content\":\"Prefers tea\"}]}" }] });
        assert_eq!(hits("S", &in_text)[0].text, "Prefers tea");
        let lines = json!({ "content": [{ "type": "text", "text": "Found 2 memories:\n1. Prefers tea\n- Lives in Lisbon\n" }] });
        let texts: Vec<String> = hits("S", &lines).into_iter().map(|h| h.text).collect();
        assert_eq!(
            texts,
            ["Found 2 memories:", "Prefers tea", "Lives in Lisbon"]
        );
        let many = json!({ "results": (0..9).map(|i| json!({ "id": i.to_string(), "memory": format!("m{i}") })).collect::<Vec<_>>() });
        assert_eq!(hits("S", &many).len(), HITS_MAX);
        assert!(hits("S", &json!({})).is_empty());
    }

    /// "Also save" is off until turned on; on, only the person's own notes written after go, once each.
    #[test]
    fn also_save_sends_only_new_personal_notes_once() {
        let s = Store::memory_db().unwrap();
        let w = s.create_workspace("Acme", "me").unwrap().id;
        let c = connector(
            &s,
            "Recall",
            true,
            Some(json!({ "tool": "search_memory", "save_tool": "add_memory" })),
        );
        let me = Who::Person("me".into());
        s.mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "before",
            &MemOpts::default(),
        )
        .unwrap();
        assert!(
            s.memory_source_outbox(&c.id, 10).unwrap().is_empty(),
            "off: nothing goes"
        );
        assert!(s.memory_source_save(&c.id, true).unwrap().save);
        let mine = s
            .mem_remember(
                &me,
                &Place::default(),
                Layer::Person,
                "after",
                &MemOpts::default(),
            )
            .unwrap();
        s.mem_remember(
            &me,
            &Place::workspace(&w),
            Layer::Workspace,
            "team plan",
            &MemOpts::default(),
        )
        .unwrap();
        s.mem_remember(
            &Who::Person("other".into()),
            &Place::default(),
            Layer::Person,
            "another person's note",
            &MemOpts::default(),
        )
        .unwrap();
        s.mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "expired note",
            &MemOpts {
                valid_until: Some(1),
                ..MemOpts::default()
            },
        )
        .unwrap();
        s.mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "device only",
            &MemOpts {
                local_only: true,
                ..MemOpts::default()
            },
        )
        .unwrap();
        let out: Vec<String> = s
            .memory_source_outbox(&c.id, 10)
            .unwrap()
            .into_iter()
            .map(|e| e.text)
            .collect();
        assert_eq!(out, ["after"]);
        s.memory_source_sent(&c.id, mine.id).unwrap();
        assert!(
            s.memory_source_outbox(&c.id, 10).unwrap().is_empty(),
            "once"
        );
        let plain = connector(&s, "Plain", true, None);
        assert!(s.memory_source_save(&plain.id, true).is_err());
        let reads = connector(&s, "Reads", true, Some(json!({ "tool": "search" })));
        assert!(
            s.memory_source_save(&reads.id, true).is_err(),
            "a source with no save tool takes no notes"
        );
    }
}
