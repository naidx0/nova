//! The person's own chats as an agent in one of their chats reads them ("can you see my chats in this app" must not
//! come back declined). Read-only: `list` the newest chats, `search` titles and
//! messages, `read` one chat's newest messages. Every answer names each chat by id and title so the agent can cite where
//! a line came from, and every text passes through [`crate::proof::redact`] like a memory read. Only this person's store
//! is read (peer chats live elsewhere), and who may call it at all is the harness's question: never a peer's run, never a
//! run nobody here asked (`seq_mcp::Caps::chats`).
use crate::proof::redact;
use crate::store::{Store, Thread};
use serde_json::{json, Value};

/// Rows an answer gives by default, and at most.
pub const DEFAULT_ROWS: usize = 10;
pub const MAX_ROWS: usize = 30;
/// Messages `read` gives by default, and at most.
pub const DEFAULT_MESSAGES: usize = 20;
pub const MAX_MESSAGES: usize = 50;
/// The newest chats whose messages a search reads (every chat's title and preview are read), and how many of each.
const SCAN_CHATS: usize = 100;
const SCAN_MESSAGES: i64 = 200;
/// Characters of a preview or snippet, and of one message `read` returns.
const SNIPPET: usize = 200;
const MESSAGE: usize = 800;

/// What a run nobody watches may read once its starter opted it in: the chats of one project (by folder), or one chat
/// and its side threads. Everything else is refused in `list`, `search` and `read`.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatScope {
    Project(String),
    Thread(i64),
}

impl ChatScope {
    fn allows(&self, t: &Thread) -> bool {
        match self {
            ChatScope::Project(p) => t.project.as_deref() == Some(p.as_str()),
            ChatScope::Thread(id) => t.id == *id || t.parent_id == Some(*id),
        }
    }
}

/// One `chats` call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ask {
    /// `None` for the person's own seat: every chat. `Some` for an opted-in run nobody watches.
    pub scope: Option<ChatScope>,
    pub action: String,
    pub query: Option<String>,
    pub chat_id: Option<i64>,
    pub limit: Option<u32>,
}

/// One line of single spaces, at most `n` characters, secrets and addresses replaced.
fn clip(s: &str, n: usize) -> String {
    let one = redact(&s.split_whitespace().collect::<Vec<_>>().join(" "));
    if one.chars().count() <= n {
        one
    } else {
        format!("{}...", one.chars().take(n).collect::<String>())
    }
}

fn words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(String::from)
        .collect()
}

fn hits(text: &str, words: &[String]) -> usize {
    let t = text.to_lowercase();
    words.iter().filter(|w| t.contains(w.as_str())).count()
}

/// A chat as an answer names it: id, title, agent, status, when it last moved, and the folder by name (never a path).
fn row(t: &Thread) -> Value {
    let mut v = json!({
        "chat_id": t.id,
        "title": clip(&t.title, SNIPPET),
        "agent": t.agent,
        "status": t.status,
        "updated_at": t.updated_at,
    });
    if let Some(p) = t.project.as_deref() {
        let name = std::path::Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.is_empty() {
            v["project"] = Value::from(name);
        }
    }
    if let Some(parent) = t.parent_id {
        v["parent"] = Value::from(parent);
    }
    v
}

/// Answer one call for an agent working in chat `from` (left out of `list` and `search`: it already has that one).
pub fn call(s: &Store, from: Option<i64>, a: &Ask) -> Result<Value, String> {
    let rows = a
        .limit
        .map(|n| (n as usize).clamp(1, MAX_ROWS))
        .unwrap_or(DEFAULT_ROWS);
    let others = || -> Result<Vec<Thread>, String> {
        Ok(s.threads()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|t| t.kind != "review" && Some(t.id) != from)
            .filter(|t| a.scope.as_ref().is_none_or(|sc| sc.allows(t)))
            .collect())
    };
    match a.action.trim() {
        "list" => {
            let all = others()?;
            let top: Vec<&Thread> = all.iter().filter(|t| t.parent_id.is_none()).collect();
            let chats: Vec<Value> = top
                .iter()
                .take(rows)
                .map(|t| {
                    let mut v = row(t);
                    if let Some(p) = &t.preview {
                        v["last"] = Value::from(clip(p, SNIPPET));
                    }
                    v
                })
                .collect();
            Ok(json!({ "total": top.len(), "chats": chats }))
        }
        "search" => {
            let q = a.query.as_deref().unwrap_or_default();
            let ws = words(q);
            if ws.is_empty() {
                return Err("chats search needs query: the words to look for".into());
            }
            let mut found: Vec<(usize, Value)> = vec![];
            for (i, t) in others()?.iter().enumerate() {
                let head = format!("{} {}", t.title, t.preview.as_deref().unwrap_or_default());
                let mut score = hits(&head, &ws) * 2;
                let mut snippet = t.preview.clone();
                if i < SCAN_CHATS {
                    let msgs = s.text_messages(t.id, SCAN_MESSAGES).unwrap_or_default();
                    if let Some((n, m)) = msgs
                        .iter()
                        .rev()
                        .map(|m| (hits(&m.body, &ws), m))
                        .max_by_key(|(n, _)| *n)
                    {
                        if n > 0 {
                            score += n;
                            snippet = Some(m.body.clone());
                        }
                    }
                }
                if score > 0 {
                    let mut v = row(t);
                    if let Some(sn) = snippet {
                        v["snippet"] = Value::from(clip(&sn, SNIPPET));
                    }
                    found.push((score, v));
                }
            }
            // Best match first; a stable sort keeps the newer of two equal matches first.
            crate::sort::by_key(&mut found, |(n, _)| std::cmp::Reverse(*n));
            let chats: Vec<Value> = found.into_iter().take(rows).map(|(_, v)| v).collect();
            Ok(json!({ "query": q, "chats": chats }))
        }
        "read" => {
            let id = a
                .chat_id
                .ok_or("chats read needs chat_id: from list or search")?;
            let t = s
                .thread(id)
                .map_err(|e| e.to_string())?
                .filter(|t| t.kind != "review")
                .ok_or_else(|| format!("there is no chat {id}"))?;
            if a.scope.as_ref().is_some_and(|sc| !sc.allows(&t)) {
                return Err(format!("chat {id} is outside what this run may read"));
            }
            let n = a
                .limit
                .map(|n| (n as usize).clamp(1, MAX_MESSAGES))
                .unwrap_or(DEFAULT_MESSAGES);
            let messages: Vec<Value> = s
                .text_messages(id, n as i64)
                .map_err(|e| e.to_string())?
                .iter()
                .map(|m| json!({ "role": m.role, "text": clip(&m.body, MESSAGE), "at": m.created_at }))
                .collect();
            let mut v = row(&t);
            v["source"] = Value::from(format!("chat {id} \"{}\"", clip(&t.title, SNIPPET)));
            v["messages"] = Value::from(messages);
            Ok(v)
        }
        other => Err(format!(
            "chats has no action {other:?}: use list, search or read"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(action: &str) -> Ask {
        Ask {
            action: action.into(),
            ..Ask::default()
        }
    }

    /// Three chats of the person's: the one the agent works in, a private chat about a launch with a key and an address
    /// in it, and a side thread of it.
    fn world() -> (Store, i64, i64, i64) {
        let s = Store::memory_db().unwrap();
        let launch = s.create_thread("Launch plan", "claude", None).unwrap();
        s.add_message(
            launch,
            "user",
            "text",
            "What did we pick for the launch date?",
        )
        .unwrap();
        s.add_message(
            launch,
            "agent",
            "text",
            "We picked Friday. Mail ana@example.com, key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
        )
        .unwrap();
        let side = s
            .create_thread("Check the copy", "codex", Some(launch))
            .unwrap();
        s.add_message(side, "agent", "text", "The launch copy reads well.")
            .unwrap();
        let here = s
            .create_thread("Can you see my chats", "claude", None)
            .unwrap();
        s.add_message(here, "user", "text", "can you see my chats in this app")
            .unwrap();
        (s, here, launch, side)
    }

    #[test]
    fn a_review_thread_never_appears_in_chat_search_or_direct_reads() {
        let (s, here, lead, side) = world();
        let run = s
            .create_thread_as("Private", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(run, "agent", "text", "Launch privatepatch")
            .unwrap();
        s.set_thread_kind(run, "review").unwrap();
        let results = call(
            &s,
            Some(here),
            &Ask {
                query: Some("launch".into()),
                ..ask("search")
            },
        )
        .unwrap();
        assert!(results.to_string().contains("Check the copy"), "{results}");
        assert!(!results.to_string().contains("privatepatch"), "{results}");
        let read = |id| {
            call(
                &s,
                Some(here),
                &Ask {
                    chat_id: Some(id),
                    ..ask("read")
                },
            )
        };
        assert!(read(side).is_ok());
        assert!(read(run).is_err());
    }

    #[test]
    fn list_gives_the_persons_other_chats_with_ids_newest_first() {
        let (s, here, launch, side) = world();
        let v = call(&s, Some(here), &ask("list")).unwrap();
        let ids: Vec<i64> = v["chats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["chat_id"].as_i64().unwrap())
            .collect();
        // The chat the agent works in is left out; a side thread is not a chat of its own in the list.
        assert_eq!(ids, vec![launch], "{v}");
        assert!(!ids.contains(&here) && !ids.contains(&side));
        assert_eq!(v["chats"][0]["title"], "Launch plan");
        assert_eq!(v["total"], 1);
        // Control: from no chat, every top-level chat is listed.
        let all = call(&s, None, &ask("list")).unwrap();
        assert_eq!(all["total"], 2, "{all}");
    }

    #[test]
    fn search_finds_a_message_in_a_private_chat_redacted_and_cited() {
        let (s, here, launch, side) = world();
        let v = call(
            &s,
            Some(here),
            &Ask {
                query: Some("launch picked friday".into()),
                ..ask("search")
            },
        )
        .unwrap();
        let first = &v["chats"][0];
        assert_eq!(first["chat_id"], launch, "{v}");
        assert_eq!(first["title"], "Launch plan");
        let snip = first["snippet"].as_str().unwrap();
        assert!(snip.contains("picked Friday"), "{snip}");
        assert!(
            !snip.contains("sk-ant-") && !snip.contains("ana@example.com"),
            "{snip}"
        );
        assert!(snip.contains(crate::proof::REDACTED), "{snip}");
        // The side thread matches "launch" too; the chat the agent works in never comes back, though it says "chats".
        let ids: Vec<i64> = v["chats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["chat_id"].as_i64().unwrap())
            .collect();
        assert!(ids.contains(&side) && !ids.contains(&here), "{ids:?}");
        // Nothing matches: no rows, no error.
        let none = call(
            &s,
            Some(here),
            &Ask {
                query: Some("zebra".into()),
                ..ask("search")
            },
        )
        .unwrap();
        assert_eq!(none["chats"], json!([]));
        assert!(call(&s, Some(here), &ask("search"))
            .unwrap_err()
            .contains("needs query"));
    }

    /// Security review of ticket 134: an opted-in run nobody watches reads only inside its scope. Scoped allow: its own
    /// thread (and side threads) or its project's chats. Out of scope: list and search leave the rest out, read refuses.
    #[test]
    fn a_scoped_run_reads_inside_its_scope_and_is_refused_outside_it() {
        let (s, here, launch, side) = world();
        s.set_thread_project(launch, Some("/w/proj")).unwrap();
        s.set_thread_project(here, Some("/w/other")).unwrap();
        let scoped = |scope, a: &str, id| Ask {
            scope: Some(scope),
            chat_id: id,
            query: Some("launch".into()),
            ..ask(a)
        };
        let by_thread = ChatScope::Thread(launch);
        let by_project = ChatScope::Project("/w/proj".into());
        for scope in [by_thread, by_project] {
            let ok = call(&s, None, &scoped(scope.clone(), "read", Some(launch))).unwrap();
            assert_eq!(ok["chat_id"], launch);
            let found = call(&s, None, &scoped(scope.clone(), "search", None)).unwrap();
            assert!(found["chats"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["chat_id"] != here));
            let listed = call(&s, None, &scoped(scope.clone(), "list", None)).unwrap();
            assert_eq!(listed["total"], 1, "{listed}");
            let err = call(&s, None, &scoped(scope, "read", Some(here))).unwrap_err();
            assert!(err.contains("outside"), "{err}");
        }
        let side_ok = call(
            &s,
            None,
            &scoped(ChatScope::Thread(launch), "read", Some(side)),
        );
        assert!(side_ok.is_ok(), "a side thread of the scoped chat");
        // No scope (the person's own seat) reads everything.
        let all = call(&s, None, &ask("list")).unwrap();
        assert_eq!(all["total"], 2);
    }

    #[test]
    fn read_gives_a_chats_newest_messages_with_its_source() {
        let (s, here, launch, _) = world();
        let v = call(
            &s,
            Some(here),
            &Ask {
                chat_id: Some(launch),
                ..ask("read")
            },
        )
        .unwrap();
        assert_eq!(
            v["source"],
            "chat 1 \"Launch plan\"".replace('1', &launch.to_string())
        );
        let msgs = v["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "user");
        let said = msgs[1]["text"].as_str().unwrap();
        assert!(
            said.starts_with("We picked Friday") && !said.contains("sk-ant-"),
            "{said}"
        );
        let one = call(
            &s,
            Some(here),
            &Ask {
                chat_id: Some(launch),
                limit: Some(1),
                ..ask("read")
            },
        )
        .unwrap();
        assert_eq!(one["messages"].as_array().unwrap().len(), 1);
        assert!(call(
            &s,
            Some(here),
            &Ask {
                chat_id: Some(9999),
                ..ask("read")
            }
        )
        .unwrap_err()
        .contains("no chat 9999"));
        assert!(call(&s, Some(here), &ask("read"))
            .unwrap_err()
            .contains("needs chat_id"));
        assert!(call(&s, Some(here), &ask("delete"))
            .unwrap_err()
            .contains("no action"));
    }

    #[test]
    fn every_action_leaves_the_store_as_it_was() {
        let (s, here, launch, _) = world();
        let snap = |s: &Store| -> String {
            s.threads()
                .unwrap()
                .iter()
                .map(|t| {
                    let m = s.messages(t.id, 0, 1000).unwrap();
                    format!(
                        "{}:{}:{}:{}:{}",
                        t.id,
                        t.title,
                        t.updated_at,
                        t.status,
                        m.len()
                    )
                })
                .collect::<Vec<_>>()
                .join("|")
        };
        let before = snap(&s);
        call(&s, Some(here), &ask("list")).unwrap();
        call(
            &s,
            Some(here),
            &Ask {
                query: Some("launch".into()),
                ..ask("search")
            },
        )
        .unwrap();
        call(
            &s,
            Some(here),
            &Ask {
                chat_id: Some(launch),
                ..ask("read")
            },
        )
        .unwrap();
        assert_eq!(snap(&s), before);
    }
}
