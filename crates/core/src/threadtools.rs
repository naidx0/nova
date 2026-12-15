//! The thread tools a Pilot reaches from inside a thread through Sequence's own MCP server (`seqd mcp thread`, Nova
//! MCP slice 1, factory-status/NOVA-MCP-DESIGN.md): read the thread, post into it, open a sub-thread under it. Every
//! call is scoped to one thread and one Pilot ([`Scope`], passed as env when the CLI is launched for a turn), checked
//! against that thread's permissions, and leaves one quiet activity row in the thread (`kind = "activity"`), never the
//! tool's output. Sub-threads fold under their parent (`parent_id`) and nest at most [`MAX_DEPTH`] deep.
use crate::group::{ChatMember, MemberKind};
use crate::groupchat::{chat_id_of, member_teammate, Handoff};
use crate::store::Store;
use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};

/// The env a Pilot's CLI passes to `seqd mcp thread`: the thread it works in and its member id.
pub const ENV_THREAD: &str = "SEQUENCE_THREAD_ID";
pub const ENV_PILOT: &str = "SEQUENCE_PILOT_ID";
/// The name before the rename: still read, and still exported with the same value for one release (plugin manifests and scripts read it).
pub const ENV_PILOT_LEGACY: &str = "SEQUENCE_CAPTAIN_ID";
/// "1": the Pilot may read the thread but not post or open sub-threads (a read-only Pilot's run).
pub const ENV_READ_ONLY: &str = "SEQUENCE_THREAD_READ_ONLY";
/// The MCP server's name in a CLI's config (`mcpServers.sequence`).
pub const SERVER: &str = "sequence";
/// How deep sub-threads nest under a top-level thread: a child is depth 1, its child depth 2, nothing deeper.
pub const MAX_DEPTH: usize = 2;
/// The most lines one `thread_read` returns; the cursor pages through the rest.
pub const READ_LIMIT: i64 = 200;
/// The most of one message body `thread_read` returns; a longer one is cut in the middle and marked.
pub const READ_BODY_BYTES: usize = 6 * 1024;
/// The most the serialized `messages` of one `thread_read` page weigh; the page stops early and `note`
/// names the cursor that continues the rest.
pub const READ_PAGE_BYTES: usize = 32 * 1024;
/// "1": the run's Pilot has full autonomy (T55): `approval_ask` is answered on its own and logged (Nova MCP slice 2).
pub const ENV_ON_ITS_OWN: &str = "SEQUENCE_THREAD_ON_ITS_OWN";
/// The app's harness socket and the run the CLI was started for: `seqd mcp thread` tells the app what it wrote and
/// asks it to start agents there (Nova MCP slice 2). The run's secret rides in `SEQ_RUN_TOKEN`, as for `seqd mcp`.
pub const ENV_SOCKET: &str = "SEQUENCE_SOCKET";
/// "1": the run's own steps show in this thread, each harness call among them, so the tools leave no activity row
/// beside it (the same call would be drawn twice). A group member's run acts in its channel and keeps the row.
pub const ENV_STEPS_HERE: &str = "SEQUENCE_THREAD_STEPS_HERE";
pub const ENV_RUN: &str = "SEQUENCE_RUN_ID";
/// The kit cards a `thread_post` card can name: a question with options to pick, an approval, a Pilot's answer. The
/// ticket card (`card = "ticket"`, with its status and owner) comes only from `tickets_create`.
pub const CARD_KINDS: [&str; 4] = ["question", "approval", "answer", "form"];
/// The question card's tag for an `approval_ask` card: `ask:<card message id>`; the person's pick is stored against it.
pub const ASK_TAG: &str = "ask:";
/// The approval card's choices when the card names none.
pub const APPROVAL_OPTIONS: [&str; 2] = ["Approve", "Deny"];

/// Who calls and where: every tool call carries both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub thread_id: i64,
    pub pilot: String,
    pub read_only: bool,
    /// Full autonomy: an `approval_ask` is answered on its own (its first option) and logged.
    pub on_its_own: bool,
}

impl Scope {
    /// The scope from the env of a `seqd mcp thread` process (refused in one line when the thread or Pilot is missing).
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Scope, String> {
        let thread_id = get(ENV_THREAD)
            .and_then(|v| v.trim().parse::<i64>().ok())
            .ok_or_else(|| format!("{ENV_THREAD} is not set to a thread id"))?;
        let pilot = get(ENV_PILOT)
            .filter(|v| !v.trim().is_empty())
            .or_else(|| get(ENV_PILOT_LEGACY))
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("{ENV_PILOT} is not set"))?;
        Ok(Scope {
            thread_id,
            pilot: pilot.trim().to_string(),
            read_only: get(ENV_READ_ONLY).is_some_and(|v| v == "1"),
            on_its_own: get(ENV_ON_ITS_OWN).is_some_and(|v| v == "1"),
        })
    }
}

/// One stored line of a thread as a tool reads it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: i64,
    pub role: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub body: String,
}

/// What `thread_post` puts into the thread: exactly one of a message, a card, or a reaction.
#[derive(Debug, Clone, PartialEq)]
pub enum Post {
    Message(String),
    /// `kind`: one of [`CARD_KINDS`], or empty for a plain card; `options` are the question or approval card's choices.
    Card {
        kind: String,
        title: String,
        body: String,
        options: Vec<String>,
        /// A `form` card's questions ([`crate::asks::check_fields`]); null for the other kinds.
        fields: Value,
    },
    Reaction {
        message_id: i64,
        emoji: String,
    },
}

impl Store {
    /// The thread's lines after `after` (a message id; 0 from the start), oldest first, at most `limit`, without the
    /// activity rows the tools themselves leave.
    pub fn thread_lines_since(
        &self,
        thread_id: i64,
        after: i64,
        limit: i64,
    ) -> rusqlite::Result<Vec<Line>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,role,kind,author,body FROM messages WHERE thread_id=?1 AND id>?2 AND kind<>'activity'
             ORDER BY id LIMIT ?3",
        )?;
        let r = s.query_map(params![thread_id, after, limit], |r| {
            Ok(Line {
                id: r.get(0)?,
                role: r.get(1)?,
                kind: r.get(2)?,
                author: r.get(3)?,
                body: r.get(4)?,
            })
        })?;
        r.collect()
    }

    /// The activity rows of a thread (what Pilots did through the thread tools), oldest first: (author, text).
    pub fn thread_activity(&self, thread_id: i64) -> rusqlite::Result<Vec<(String, String)>> {
        let mut s = self.conn.prepare_cached(
            "SELECT COALESCE(author,''),body FROM messages WHERE thread_id=?1 AND kind='activity' ORDER BY id",
        )?;
        let r = s.query_map(params![thread_id], |r| {
            let body: String = r.get(1)?;
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            Ok((
                r.get(0)?,
                v["text"].as_str().unwrap_or_default().to_string(),
            ))
        })?;
        r.collect()
    }

    /// How many threads a thread sits under (0: a top-level thread).
    pub fn thread_depth(&self, thread_id: i64) -> rusqlite::Result<usize> {
        let mut depth = 0;
        let mut at = self.thread(thread_id)?.and_then(|t| t.parent_id);
        while let Some(p) = at {
            depth += 1;
            if depth > 64 {
                break; // a cycle in the store must not hang a tool call
            }
            at = self.thread(p)?.and_then(|t| t.parent_id);
        }
        Ok(depth)
    }

    pub(crate) fn activity(&self, scope: &Scope, tool: &str, text: &str) -> rusqlite::Result<i64> {
        self.activity_to(scope, tool, text, None)
    }

    /// An activity row that opened a thread (a sub-thread, a subagent's): its `thread` lets the step open it.
    pub(crate) fn activity_to(
        &self,
        scope: &Scope,
        tool: &str,
        text: &str,
        thread: Option<i64>,
    ) -> rusqlite::Result<i64> {
        if self.steps_here {
            return Ok(0);
        }
        let mut row = json!({"type": "activity", "tool": tool, "text": text});
        if let Some(t) = thread {
            row["thread"] = json!(t);
        }
        self.add_message_by(
            scope.thread_id,
            "system",
            "activity",
            &row.to_string(),
            Some(&scope.pilot),
        )
    }

    /// The thread exists and the Pilot may act in it: a member when the thread has agent members, and not read-only
    /// for a write.
    pub(crate) fn tool_check(&self, scope: &Scope, write: bool) -> Result<Vec<ChatMember>, String> {
        if self.thread(scope.thread_id).map_err(err)?.is_none() {
            return Err(format!("Thread {} does not exist.", scope.thread_id));
        }
        let members = self
            .chat_members(&chat_id_of(scope.thread_id))
            .map_err(err)?;
        let agents: Vec<_> = members
            .iter()
            .filter(|m| m.kind == MemberKind::Agent)
            .collect();
        // A Pilot is `mate:<id>` or `tm:<id>` depending on how it joined: either names the same teammate.
        let me = member_teammate(&scope.pilot).unwrap_or(&scope.pilot);
        let member = |m: &&ChatMember| m.id == scope.pilot || member_teammate(&m.id) == Some(me);
        if !agents.is_empty() && !agents.iter().any(member) {
            return Err(format!(
                "{} is not a member of thread {}.",
                scope.pilot, scope.thread_id
            ));
        }
        if write && scope.read_only {
            return Err("This Pilot is read-only in this thread.".into());
        }
        Ok(members)
    }

    /// `thread_read`: the lines since `after`, the members and the handoffs; the next cursor is the last id read. A
    /// body over [`READ_BODY_BYTES`] is cut in the middle and marked; the page stops at [`READ_PAGE_BYTES`] of
    /// serialized messages and `note` names the cursor that continues the rest.
    pub fn tool_thread_read(&self, scope: &Scope, after: i64) -> Result<Value, String> {
        let members = self.tool_check(scope, false)?;
        let mut used = 0usize;
        let mut lines = Vec::new();
        let mut stopped = false;
        for mut l in self
            .thread_lines_since(scope.thread_id, after, READ_LIMIT)
            .map_err(err)?
        {
            if l.body.len() > READ_BODY_BYTES {
                l.body = format!("{}\n\n(cut at 6 KB)", cut_body(&l.body, READ_BODY_BYTES));
            }
            // +1: its comma or bracket in the serialized array.
            let size = crate::json_to_string(&l).map_err(err)?.len() + 1;
            if used + size > READ_PAGE_BYTES && !lines.is_empty() {
                stopped = true;
                break;
            }
            used += size;
            lines.push(l);
        }
        let handoffs: Vec<Handoff> = self.handoffs(scope.thread_id).map_err(err)?;
        let cursor = lines.last().map_or(after, |l| l.id);
        self.activity(scope, "thread_read", "read the thread")
            .map_err(err)?;
        let mut v = json!({
            "thread_id": scope.thread_id,
            "messages": lines,
            "members": members,
            "handoffs": handoffs,
            "cursor": cursor,
        });
        if stopped {
            v["note"] = json!(format!(
                "page capped near 32 KB: call thread_read again with \"cursor\": {cursor} for the rest"
            ));
        }
        Ok(v)
    }

    /// `thread_post`: a message, a card or a reaction into the calling thread, under the Pilot's name.
    pub fn tool_thread_post(&self, scope: &Scope, post: Post) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let (id, text) = match post {
            Post::Message(text) => {
                if text.trim().is_empty() {
                    return Err("Write something first.".into());
                }
                let id = self
                    .add_message_by(
                        scope.thread_id,
                        "assistant",
                        "text",
                        text.trim(),
                        Some(&scope.pilot),
                    )
                    .map_err(err)?;
                if let Err(e) = self.log_pilot_post(scope.thread_id, id, &scope.pilot, text.trim())
                {
                    eprintln!(
                        "sequence: thread {}: post not in the room log: {e}",
                        scope.thread_id
                    );
                }
                (id, "posted")
            }
            Post::Card {
                kind,
                title,
                body,
                options,
                fields,
            } => {
                if title.trim().is_empty() {
                    return Err("A card needs a title.".into());
                }
                let kind = kind.trim().to_lowercase();
                if !kind.is_empty() && !CARD_KINDS.contains(&kind.as_str()) {
                    return Err(format!(
                        "A card is one of {}, or plain.",
                        CARD_KINDS.join(", ")
                    ));
                }
                let options: Vec<&str> = options
                    .iter()
                    .map(|o| o.trim())
                    .filter(|o| !o.is_empty())
                    .collect();
                if kind == "question" && options.is_empty() {
                    return Err("A question card needs options.".into());
                }
                let mut row = json!({"type": "card", "card": kind, "title": title.trim(), "body": body, "options": options});
                if kind == "form" {
                    row["fields"] = crate::asks::check_fields(&fields)?;
                    row["ask"] = json!(true);
                }
                let id = self
                    .add_message_by(
                        scope.thread_id,
                        "assistant",
                        "card",
                        &row.to_string(),
                        Some(&scope.pilot),
                    )
                    .map_err(err)?;
                (id, "posted a card")
            }
            Post::Reaction { message_id, emoji } => {
                // A teammate's direct message draws no reactions (686): one stored there would sit unseen.
                if self.dm_teammate(scope.thread_id).map_err(err)?.is_some() {
                    return Err("A direct message takes no reactions; answer in words.".into());
                }
                if emoji.trim().is_empty() {
                    return Err("A reaction needs an emoji.".into());
                }
                let on_thread = self
                    .thread_lines_since(scope.thread_id, message_id - 1, 1)
                    .map_err(err)?
                    .first()
                    .is_some_and(|l| l.id == message_id);
                if !on_thread {
                    return Err(format!(
                        "Message {message_id} is not in thread {}.",
                        scope.thread_id
                    ));
                }
                self.put_reaction(scope.thread_id, message_id, &scope.pilot, emoji.trim())
                    .map_err(err)?;
                (message_id, "reacted")
            }
        };
        self.activity(scope, "thread_post", text).map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "message_id": id}))
    }

    /// The newest message id of a thread (0: none): `seqd mcp thread` tells the app the rows after it that a call wrote.
    pub fn thread_max_id(&self, thread_id: i64) -> rusqlite::Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1",
            params![thread_id],
            |r| r.get(0),
        )
    }

    /// The person's pick on an `approval_ask` card (`ask` is the card's message id), stored in the card's thread.
    pub fn card_answer(
        &self,
        thread_id: i64,
        ask: i64,
        pick: &str,
        by: &str,
    ) -> rusqlite::Result<i64> {
        let row = json!({"type": "card_answer", "ask": ask, "pick": pick});
        self.add_message_by(thread_id, "user", "card_answer", &row.to_string(), Some(by))
    }

    /// The person's answers to `form` card `ask`, checked against the card's own fields and stored once.
    pub fn form_answer(
        &self,
        thread_id: i64,
        ask: i64,
        answers: &Value,
        by: &str,
    ) -> Result<i64, String> {
        let body: Option<String> = self
            .conn
            .query_row(
                "SELECT body FROM messages WHERE thread_id=?1 AND id=?2 AND kind='card'",
                params![thread_id, ask],
                |r| r.get(0),
            )
            .ok();
        let card: Value = crate::json_from_str(&body.unwrap_or_default()).unwrap_or_default();
        if card["card"] != "form" {
            return Err("That is not a form in this thread.".into());
        }
        if self.form_answers_of(thread_id, ask).map_err(err)?.is_some() {
            return Err("That form is already answered.".into());
        }
        let answers = crate::asks::check_answers(&card["fields"], answers)?;
        let row = json!({"type": "card_answer", "ask": ask, "answers": answers});
        self.add_message_by(thread_id, "user", "card_answer", &row.to_string(), Some(by))
            .map_err(err)
    }

    /// The answers stored for form `ask` in `thread_id`, if it was answered.
    pub fn form_answers_of(&self, thread_id: i64, ask: i64) -> rusqlite::Result<Option<Value>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND id>?2 AND kind='card_answer' ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id, ask], |r| r.get::<_, String>(0))?;
        for body in rows {
            let v: Value = crate::json_from_str(&body?).unwrap_or_default();
            if v["ask"].as_i64() == Some(ask) && v["answers"].is_object() {
                return Ok(Some(v["answers"].clone()));
            }
        }
        Ok(None)
    }

    /// The pick stored for card `ask` in `thread_id`, if it was answered.
    pub fn card_answer_of(&self, thread_id: i64, ask: i64) -> rusqlite::Result<Option<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND id>?2 AND kind='card_answer' ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id, ask], |r| r.get::<_, String>(0))?;
        for body in rows {
            let v: Value = crate::json_from_str(&body?).unwrap_or_default();
            if v["ask"].as_i64() == Some(ask) {
                return Ok(v["pick"].as_str().map(String::from));
            }
        }
        Ok(None)
    }

    /// The picks stored for `approval_ask` cards after `after_id`: card message id to the option picked.
    pub fn card_picks_after(
        &self,
        thread_id: i64,
        after_id: i64,
    ) -> rusqlite::Result<std::collections::HashMap<i64, String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND id>?2 AND kind='card_answer' ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id, after_id], |r| r.get::<_, String>(0))?;
        let mut out = std::collections::HashMap::new();
        for body in rows {
            let v: Value = crate::json_from_str(&body?).unwrap_or_default();
            if let (Some(ask), Some(pick)) = (v["ask"].as_i64(), v["pick"].as_str()) {
                out.insert(ask, pick.to_string());
            }
        }
        Ok(out)
    }

    /// `approval_ask`: the kit question card in the calling thread, tagged so the person's pick comes back to the
    /// Pilot. Full autonomy answers it on its own (its first option) and logs it as the other approvals are logged
    /// ([`crate::approval::ON_ITS_OWN`]). Returns `{ask_id, answer}` (`answer` null until the person picks).
    pub fn tool_approval_ask(
        &self,
        scope: &Scope,
        question: &str,
        options: &[String],
    ) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let question = question.trim();
        if question.is_empty() {
            return Err("Ask a question first.".into());
        }
        let mut options: Vec<String> = options
            .iter()
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty())
            .collect();
        if options.is_empty() {
            options = APPROVAL_OPTIONS.iter().map(|o| o.to_string()).collect();
        }
        let row = json!({"type": "card", "card": "question", "title": question, "body": "", "options": options, "ask": true});
        let id = self
            .add_message_by(
                scope.thread_id,
                "assistant",
                "card",
                &row.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
        let answer = if scope.on_its_own {
            let pick = options[0].clone();
            self.card_answer(scope.thread_id, id, &pick, &scope.pilot)
                .map_err(err)?;
            let logged = json!({"type": "step", "kind": "tool", "label": crate::approval::ON_ITS_OWN, "target": question, "status": "done"});
            self.add_message_by(
                scope.thread_id,
                "agent",
                "event",
                &logged.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
            Some(pick)
        } else {
            None
        };
        self.activity(scope, "approval_ask", "asked the person")
            .map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "ask_id": id, "answer": answer}))
    }

    /// Whether the calling Pilot may start an agent in a sub-thread here: a writer in the thread, and the sub-thread
    /// within [`MAX_DEPTH`] (refused in one line). Returns the sub-thread's depth.
    pub fn tool_spawn_check(&self, scope: &Scope) -> Result<usize, String> {
        self.tool_check(scope, true)?;
        let depth = self.thread_depth(scope.thread_id).map_err(err)? + 1;
        if depth > MAX_DEPTH {
            return Err(format!(
                "Sub-threads nest at most {MAX_DEPTH} deep; this one would be depth {depth}."
            ));
        }
        Ok(depth)
    }

    /// `agent_spawn`'s rows in the calling thread once the app started the agent: the member joining (`kind =
    /// "spawned"`, drawn with a Working dot while its sub-thread runs) and the quiet activity row.
    pub fn note_spawned(&self, scope: &Scope, spawned: &Spawned) -> Result<i64, String> {
        let row = json!({"type": "spawned", "pilot": spawned.pilot, "name": spawned.name, "agent": spawned.agent, "task": spawned.task, "thread": spawned.thread_id, "handle": spawned.handle});
        let id = self
            .add_message_by(
                scope.thread_id,
                "assistant",
                "spawned",
                &row.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
        self.activity_to(
            scope,
            "agent_spawn",
            "started a subagent",
            Some(spawned.thread_id),
        )
        .map_err(err)?;
        Ok(id)
    }

    /// A new turn sent into sub-thread `child` of `thread_id` (`thread {action: message}`), as `agent_spawn` notes
    /// its start: when a Pilot works in `child`, one `kind = "messaged"` row in `thread_id` by `by` naming that Pilot
    /// and the sub-thread, so the chat can show who was messaged and open their talk. `None` when no Pilot works there.
    pub fn note_messaged(
        &self,
        thread_id: i64,
        by: Option<&str>,
        child: i64,
    ) -> rusqlite::Result<Option<i64>> {
        let Some(mate) = self.thread_teammate(child) else {
            return Ok(None);
        };
        let row = json!({"type": "messaged", "pilot": crate::groupchat::mate_member_id(&mate.id), "name": mate.name, "thread": child});
        self.add_message_by(thread_id, "assistant", "messaged", &row.to_string(), by)
            .map(Some)
    }

    /// `thread_child`: a sub-thread under the calling thread with `goal`, folded under it, and a handoff row
    /// "opened Sub-thread: <goal>" in the calling thread. Refused past [`MAX_DEPTH`].
    pub fn tool_thread_child(&self, scope: &Scope, goal: &str) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("A sub-thread needs a goal.".into());
        }
        let depth = self.thread_depth(scope.thread_id).map_err(err)? + 1;
        if depth > MAX_DEPTH {
            return Err(format!(
                "Sub-threads nest at most {MAX_DEPTH} deep; this one would be depth {depth}."
            ));
        }
        let parent = self.thread(scope.thread_id).map_err(err)?;
        let project = parent.as_ref().and_then(|t| t.project.clone());
        let child = self
            .create_thread_as(
                goal,
                &scope.pilot,
                Some(scope.thread_id),
                "handoff",
                project.as_deref(),
            )
            .map_err(err)?;
        let provider = member_teammate(&scope.pilot)
            .and_then(|id| self.teammate(id).ok().flatten())
            .map(|t| t.agent)
            .or_else(|| parent.as_ref().map(|t| t.agent.clone()))
            .unwrap_or_else(|| scope.pilot.clone());
        if let Some(mark) = crate::team::inherited_model_marker(self, scope.thread_id, &provider) {
            self.add_message(child, "agent", "model", &mark)
                .map_err(err)?;
        }
        self.add_message_by(child, "user", "text", goal, Some(&scope.pilot))
            .map_err(err)?;
        let task = format!("opened Sub-thread: {goal}");
        let row = json!({"type": "handoff", "from": scope.pilot, "to": scope.pilot, "task": task, "thread": child});
        self.add_message_by(
            scope.thread_id,
            "assistant",
            "handoff",
            &row.to_string(),
            Some(&scope.pilot),
        )
        .map_err(err)?;
        self.activity_to(scope, "thread_child", "opened a sub-thread", Some(child))
            .map_err(err)?;
        Ok(json!({"thread_id": child, "parent_id": scope.thread_id, "depth": depth}))
    }

    /// `memory_query`: the notes this thread's turns are given that match `query` (the seat's person,
    /// project, chat, workspace and granted layers, by [`Store::mem_search`], as a harness's
    /// `memory_read_scoped` reads them), at most `limit`. Returns `{thread_id, rows: [{source, key,
    /// text}]}`; `source` is the layer the note lives on.
    pub fn tool_memory_query(
        &self,
        scope: &Scope,
        query: &str,
        limit: i64,
    ) -> Result<Value, String> {
        self.tool_check(scope, false)?;
        let (who, place) = self.mem_brain_seat(scope.thread_id);
        let rows: Vec<Value> = self
            .mem_search_in(scope.thread_id, &who, &place, query.trim())
            .map_err(err)?
            .into_iter()
            .take(limit.clamp(1, 50) as usize)
            .map(|(e, unverified)| {
                let key = if e.topic.is_empty() { e.key } else { e.topic };
                let text = if unverified {
                    format!("[unverified] {}", e.text)
                } else {
                    e.text
                };
                json!({"source": e.layer.as_str(), "key": key, "text": text})
            })
            .collect();
        self.activity(scope, "memory_query", "looked up memory")
            .map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "rows": rows}))
    }

    /// `tickets_create`: the ticket card in the calling thread (`card = "ticket"`, status open, owned by the calling
    /// Pilot). Returns `{thread_id, ticket_id}`: the card's message id.
    pub fn tool_tickets_create(
        &self,
        scope: &Scope,
        title: &str,
        body: &str,
    ) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let title = title.trim();
        if title.is_empty() {
            return Err("A ticket needs a title.".into());
        }
        let row = json!({"type": "card", "card": "ticket", "title": title, "body": body.trim(), "options": [], "status": "open", "owner": scope.pilot});
        let id = self
            .add_message_by(
                scope.thread_id,
                "assistant",
                "card",
                &row.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
        self.activity(scope, "tickets_create", "opened a ticket")
            .map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "ticket_id": id}))
    }

    /// `goal_set`: the calling thread's goal (the open one changes, else a new one starts), the one the tray over the
    /// chat box shows, so the Pilot can name what the thread is for. Returns `{thread_id, goal}`.
    pub fn tool_goal_set(
        &self,
        scope: &Scope,
        title: &str,
        steps: Vec<crate::goals::GoalStep>,
    ) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let goal = self
            .goal_set(scope.thread_id, title, steps)
            .map_err(|e| e.to_string())?;
        self.activity(scope, "goal_set", "set the goal")
            .map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "goal": goal}))
    }
}

/// An agent `agent_spawn` started: who (its member id, name and agent CLI), on what, in which sub-thread, and the
/// handle `agent_wait` takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spawned {
    pub pilot: String,
    pub name: String,
    pub agent: String,
    pub task: String,
    pub thread_id: i64,
    pub handle: String,
}

/// `body` cut to about `max` bytes: ~2/3 of the head and ~1/3 of the tail kept (a paste's end usually
/// has the verdict), `"\n[...]\n"` between them, never inside a char.
fn cut_body(body: &str, max: usize) -> String {
    const GAP: &str = "\n[...]\n";
    let keep = max.saturating_sub(GAP.len());
    let mut head = (keep * 2 / 3).min(body.len());
    while !body.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = body.len() - (keep - head);
    while !body.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}{GAP}{}", &body[..head], &body[tail..])
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(thread_id: i64) -> Scope {
        Scope {
            thread_id,
            pilot: "mate:ada".into(),
            read_only: false,
            on_its_own: false,
        }
    }

    #[test]
    fn scope_comes_from_env_and_refuses_without_a_thread() {
        let env = |k: &str| match k {
            ENV_THREAD => Some("7".to_string()),
            ENV_PILOT => Some("mate:ada".to_string()),
            _ => None,
        };
        assert_eq!(Scope::from_env(env).unwrap(), scope(7));
        let none = |_: &str| None;
        assert!(Scope::from_env(none).unwrap_err().contains(ENV_THREAD));
    }

    #[test]
    fn post_read_child_leave_one_activity_row_each() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let sc = scope(t);
        let posted = s
            .tool_thread_post(&sc, Post::Message("Hello from Ada".into()))
            .unwrap();
        let read = s.tool_thread_read(&sc, 0).unwrap();
        assert_eq!(read["messages"][0]["body"], "Hello from Ada");
        assert_eq!(read["messages"][0]["author"], "mate:ada");
        assert_eq!(read["cursor"], posted["message_id"]);
        let child = s.tool_thread_child(&sc, "Check the pricing page").unwrap();
        let id = child["thread_id"].as_i64().unwrap();
        let th = s.thread(id).unwrap().unwrap();
        assert_eq!(
            th.parent_id,
            Some(t),
            "the sub-thread folds under its parent"
        );
        let h = s.handoffs(t).unwrap();
        assert_eq!(h[0].task, "opened Sub-thread: Check the pricing page");
        assert_eq!(h[0].thread_id, id);
        let rows: Vec<String> = s
            .thread_activity(t)
            .unwrap()
            .into_iter()
            .map(|r| r.1)
            .collect();
        assert_eq!(rows, ["posted", "read the thread", "opened a sub-thread"]);
        // The step that opened it names it, so the transcript's row can open that thread when pressed.
        let opened = s
            .messages(t, 0, 100)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "activity")
            .map(|m| serde_json::from_str::<Value>(&m.body).unwrap())
            .find(|v| v["text"] == "opened a sub-thread")
            .expect("the activity row is stored");
        assert_eq!(
            opened["thread"].as_i64(),
            Some(id),
            "the opened step carries its sub-thread"
        );
        // A read after the cursor sees only what came since, never the activity rows.
        let later = s
            .tool_thread_read(&sc, read["cursor"].as_i64().unwrap())
            .unwrap();
        let kinds: Vec<&str> = later["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["handoff"]);
    }

    /// A run whose own steps show in this thread already draws each harness call ("Read the thread");
    /// a second activity row for the same call drew the action twice in one turn.
    #[test]
    fn a_run_whose_steps_show_here_leaves_no_second_activity_row() {
        let mut s = Store::memory_db().unwrap();
        s.set_steps_shown_here(true);
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let sc = scope(t);
        s.tool_thread_read(&sc, 0).unwrap();
        s.tool_thread_post(&sc, Post::Message("Hello from Ada".into()))
            .unwrap();
        let child = s.tool_thread_child(&sc, "Check the pricing page").unwrap();
        assert!(
            s.thread_activity(t).unwrap().is_empty(),
            "the run's steps are the record"
        );
        // What the call made still lands: the post and the sub-thread's row that opens it.
        assert_eq!(
            s.handoffs(t).unwrap()[0].thread_id,
            child["thread_id"].as_i64().unwrap()
        );
        assert!(s
            .messages(t, 0, 100)
            .unwrap()
            .iter()
            .any(|m| m.body == "Hello from Ada"));
    }

    #[test]
    fn thread_read_stops_at_the_total_budget_and_continues() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let sc = scope(t);
        for i in 0..20 {
            s.add_message(t, "user", "text", &format!("note {i} {}", "x".repeat(4000)))
                .unwrap();
        }
        let first = s.tool_thread_read(&sc, 0).unwrap();
        let page = first["messages"].as_array().unwrap();
        assert!(
            page.len() < 20,
            "the page stops at its byte budget: {}",
            page.len()
        );
        assert!(page.len() > 1);
        assert!(
            crate::json_to_string(&first["messages"]).unwrap().len() <= READ_PAGE_BYTES + 8,
            "one page is bounded"
        );
        let note = first["note"].as_str().unwrap_or_default();
        assert!(
            note.contains("cursor"),
            "the marker says how to continue: {note}"
        );
        // Every page stops at the budget; the cursor pages through all of them.
        let mut seen = page.len();
        let mut cursor = first["cursor"].as_i64().unwrap();
        loop {
            let v = s.tool_thread_read(&sc, cursor).unwrap();
            let msgs = v["messages"].as_array().unwrap();
            seen += msgs.len();
            let next = v["cursor"].as_i64().unwrap();
            if v.as_object().unwrap().get("note").is_none() {
                assert_eq!(seen, 20);
                break;
            }
            assert!(next > cursor, "the cursor keeps moving");
            cursor = next;
        }
    }

    #[test]
    fn one_huge_message_is_cut_per_message() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let sc = scope(t);
        let huge = format!("{}tail verdict line", "h".repeat(60_000));
        s.add_message(t, "user", "text", &huge).unwrap();
        let read = s.tool_thread_read(&sc, 0).unwrap();
        let body = read["messages"][0]["body"].as_str().unwrap();
        assert!(
            body.len() <= READ_BODY_BYTES + 64,
            "cut to the per-message cap: {} bytes",
            body.len()
        );
        assert!(body.contains("\n[...]\n"), "head and tail kept");
        assert!(body.contains("tail verdict line"));
        assert!(body.contains("cut"), "the cut is named");
    }

    #[test]
    fn small_results_are_unchanged() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let sc = scope(t);
        s.add_message(t, "user", "text", "ship it").unwrap();
        s.tool_thread_post(&sc, Post::Message("done".into()))
            .unwrap();
        let v = s.tool_thread_read(&sc, 0).unwrap();
        let keys: std::collections::BTreeSet<&str> =
            v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            ["thread_id", "messages", "members", "handoffs", "cursor"]
                .into_iter()
                .collect()
        );
        assert_eq!(v["messages"][0]["body"], "ship it");
        assert_eq!(v["messages"][1]["body"], "done");
    }

    #[test]
    fn depth_three_is_refused_in_one_line() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let one = s.tool_thread_child(&scope(t), "one").unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        let two = s.tool_thread_child(&scope(one), "two").unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        let e = s.tool_thread_child(&scope(two), "three").unwrap_err();
        assert_eq!(
            e,
            "Sub-threads nest at most 2 deep; this one would be depth 3."
        );
        assert!(!e.contains('\n'));
        assert!(
            s.thread_activity(two).unwrap().is_empty(),
            "a refused call leaves no row"
        );
    }

    #[test]
    fn writes_are_scoped_to_members_and_read_only() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        s.create_chat(&chat_id_of(t), "Launch").unwrap();
        s.add_chat_member(
            &chat_id_of(t),
            &ChatMember {
                id: "mate:bo".into(),
                kind: MemberKind::Agent,
                name: "Bo".into(),
                agent: Some("codex".into()),
                origin: None,
                account: None,
                role: None,
                grant: None,
                pilot: None,
            },
        )
        .unwrap();
        let e = s
            .tool_thread_post(&scope(t), Post::Message("hi".into()))
            .unwrap_err();
        assert_eq!(e, format!("mate:ada is not a member of thread {t}."));
        let bo = Scope {
            thread_id: t,
            pilot: "mate:bo".into(),
            read_only: true,
            on_its_own: false,
        };
        assert!(s.tool_thread_read(&bo, 0).is_ok());
        assert!(s
            .tool_thread_child(&bo, "x")
            .unwrap_err()
            .contains("read-only"));
        let msg = s.add_message(t, "user", "text", "ship it").unwrap();
        let bo = Scope {
            read_only: false,
            on_its_own: false,
            ..bo
        };
        s.tool_thread_post(
            &bo,
            Post::Reaction {
                message_id: msg,
                emoji: "👍".into(),
            },
        )
        .unwrap();
        assert!(s
            .tool_thread_post(
                &bo,
                Post::Reaction {
                    message_id: msg + 99,
                    emoji: "👍".into()
                }
            )
            .is_err());
    }

    /// 686: a teammate's direct message draws no reactions, so a Pilot's reaction there is refused in one line and leaves
    /// nothing stored; words still post. Control: the same reaction in a chat that is no DM is stored.
    #[test]
    fn a_reaction_in_a_teammates_direct_chat_is_refused_in_one_line() {
        let s = Store::memory_db().unwrap();
        let react = |message_id| Post::Reaction {
            message_id,
            emoji: "👍".into(),
        };
        let dm = s.create_thread("Ada", "claude", None).unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(dm), "ada")
            .unwrap();
        let msg = s.add_message(dm, "user", "text", "Thanks").unwrap();
        assert_eq!(
            s.tool_thread_post(&scope(dm), react(msg)).unwrap_err(),
            "A direct message takes no reactions; answer in words."
        );
        assert!(s.thread_reactions(dm, "me").unwrap().is_empty());
        assert!(
            s.thread_activity(dm).unwrap().is_empty(),
            "a refused call leaves no row"
        );
        s.tool_thread_post(&scope(dm), Post::Message("Any time.".into()))
            .unwrap();
        let chat = s.create_thread("Launch", "claude", None).unwrap();
        let line = s.add_message(chat, "user", "text", "ship it").unwrap();
        s.tool_thread_post(&scope(chat), react(line)).unwrap();
        assert_eq!(s.thread_reactions(chat, "me").unwrap()[&line].len(), 1);
    }

    fn card(kind: &str, title: &str, options: &[&str]) -> Post {
        Post::Card {
            kind: kind.into(),
            title: title.into(),
            body: String::new(),
            options: options.iter().map(|o| o.to_string()).collect(),
            fields: Value::Null,
        }
    }

    #[test]
    fn a_form_stores_its_checked_fields_and_takes_one_checked_answer() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let form = |fields: Value| Post::Card {
            kind: "form".into(),
            title: "Set up the plan".into(),
            body: String::new(),
            options: vec![],
            fields,
        };
        assert!(s
            .tool_thread_post(&scope(t), form(Value::Null))
            .unwrap_err()
            .contains("A form needs"));
        let fields = json!([{"id": "plan", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]}, {"id": "now", "label": "Start today?", "type": "toggle"}]);
        let ask = s.tool_thread_post(&scope(t), form(fields.clone())).unwrap()["message_id"]
            .as_i64()
            .unwrap();
        let row: Value = crate::json_from_str(
            &s.thread_lines_since(t, 0, 10)
                .unwrap()
                .into_iter()
                .find(|m| m.id == ask)
                .unwrap()
                .body,
        )
        .unwrap();
        assert_eq!(
            (row["card"].as_str(), &row["fields"], row["ask"].as_bool()),
            (Some("form"), &fields, Some(true))
        );
        assert_eq!(s.form_answers_of(t, ask).unwrap(), None);
        assert!(s
            .form_answer(t, ask, &json!({"plan": "Team"}), "me")
            .unwrap_err()
            .contains("now is not answered"));
        assert_eq!(s.form_answers_of(t, ask).unwrap(), None);
        s.form_answer(t, ask, &json!({"plan": "Team", "now": true}), "me")
            .unwrap();
        assert_eq!(
            s.form_answers_of(t, ask).unwrap(),
            Some(json!({"plan": "Team", "now": true}))
        );
        assert!(s
            .form_answer(t, ask, &json!({"plan": "Pro", "now": false}), "me")
            .unwrap_err()
            .contains("already answered"));
        let question = s
            .tool_thread_post(&scope(t), card("question", "Which?", &["a", "b"]))
            .unwrap()["message_id"]
            .as_i64()
            .unwrap();
        assert!(s
            .form_answer(t, question, &json!({}), "me")
            .unwrap_err()
            .contains("not a form"));
    }

    #[test]
    fn a_card_names_its_kit_card_and_a_question_needs_options() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        s.tool_thread_post(&scope(t), card("question", "Which plan?", &["Pro", "Team"]))
            .unwrap();
        let line = s.thread_lines_since(t, 0, 10).unwrap().remove(0);
        let v: Value = crate::json_from_str(&line.body).unwrap();
        assert_eq!(
            (v["card"].as_str(), v["options"][1].as_str()),
            (Some("question"), Some("Team"))
        );
        assert_eq!(
            s.tool_thread_post(&scope(t), card("poll", "x", &[]))
                .unwrap_err(),
            // The form joined the kit cards (docs/genui-plan.md slice 4), so the refusal names it.
            "A card is one of question, approval, answer, form, or plain."
        );
        assert!(s
            .tool_thread_post(&scope(t), card("question", "x", &[" "]))
            .is_err());
    }

    #[test]
    fn approval_ask_waits_for_the_pick_and_full_autonomy_answers_and_logs_it() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let asked = s
            .tool_approval_ask(&scope(t), "Ship it?", &["Ship".into(), "Hold".into()])
            .unwrap();
        assert!(asked["answer"].is_null());
        let ask = asked["ask_id"].as_i64().unwrap();
        assert_eq!(s.card_answer_of(t, ask).unwrap(), None);
        s.card_answer(t, ask, "Hold", "me").unwrap();
        assert_eq!(s.card_answer_of(t, ask).unwrap().as_deref(), Some("Hold"));
        let full = Scope {
            on_its_own: true,
            ..scope(t)
        };
        let auto = s.tool_approval_ask(&full, "Merge it?", &[]).unwrap();
        assert_eq!(auto["answer"], "Approve");
        let ask = auto["ask_id"].as_i64().unwrap();
        assert_eq!(
            s.card_answer_of(t, ask).unwrap().as_deref(),
            Some("Approve")
        );
        let logged = s
            .thread_lines_since(t, ask, 10)
            .unwrap()
            .into_iter()
            .any(|l| l.body.contains(crate::approval::ON_ITS_OWN) && l.body.contains("Merge it?"));
        assert!(logged, "logged like the other approvals on their own");
    }

    #[test]
    fn a_spawn_from_depth_two_is_refused_in_one_line() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        assert_eq!(s.tool_spawn_check(&scope(t)), Ok(1));
        let one = s.tool_thread_child(&scope(t), "one").unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        let two = s.tool_thread_child(&scope(one), "two").unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        assert_eq!(s.tool_spawn_check(&scope(one)), Ok(2));
        assert_eq!(
            s.tool_spawn_check(&scope(two)).unwrap_err(),
            "Sub-threads nest at most 2 deep; this one would be depth 3."
        );
    }

    /// A sub-thread opened by `thread_child` never has a blank model. It inherits the parent's
    /// explicit model first, else the default model settings give this agent.
    #[test]
    fn a_thread_child_inherits_a_model_and_never_leaves_it_blank() {
        let s = Store::memory_db().unwrap();
        s.app_settings_set(
            None,
            &json!({"default_model": {"provider": "claude", "model": "haiku"}}),
        )
        .unwrap();
        let parent = s.create_thread("Launch", "claude", None).unwrap();
        let workspace = s.create_workspace("Studio", "me").unwrap().id;
        s.conn
            .execute(
                "UPDATE threads SET workspace=?1 WHERE id=?2",
                rusqlite::params![workspace, parent],
            )
            .unwrap();
        s.app_settings_set(
            Some(&workspace),
            &json!({"default_model": {"provider": "claude", "model": "sonnet"}}),
        )
        .unwrap();
        let child = s
            .tool_thread_child(&scope(parent), "draw the tree")
            .unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        assert_eq!(
            crate::team::asked_of(&s, child),
            (Some("sonnet".into()), None)
        );
        assert_eq!(
            crate::team::model_of(&s, child).as_deref(),
            Some("Sonnet 5.5")
        );

        // A parent's explicit choice wins over the app default.
        let run = crate::providers::delegate_args("claude", Some("opus"), Some("low")).unwrap();
        let explicit = s.create_thread("Explicit", "claude", None).unwrap();
        s.add_message(
            explicit,
            "agent",
            "model",
            &crate::team::model_marker(&run).unwrap(),
        )
        .unwrap();
        let child = s
            .tool_thread_child(&scope(explicit), "continue there")
            .unwrap()["thread_id"]
            .as_i64()
            .unwrap();
        assert_eq!(
            crate::team::asked_of(&s, child),
            (run.model.clone(), run.effort.clone())
        );
    }

    #[test]
    fn memory_query_reads_this_chats_notes_only_and_a_ticket_is_a_card_owned_by_the_pilot() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let other = s.create_thread("Elsewhere", "claude", None).unwrap();
        let tags = |th| s.memory_tags_for_thread(th).unwrap();
        s.remember_tagged(
            "notes",
            "deploy",
            "Deploy from the release branch",
            "ada",
            &tags(t),
        )
        .unwrap();
        s.remember_tagged("notes", "deploy-b", "Deploy on Fridays", "bo", &tags(other))
            .unwrap();
        // Changed contract (ticket 1556): reads are layered; flat notes join `mem_entries` through the
        // one-time import production runs at store open.
        s.import_memory(false).unwrap();
        let v = s.tool_memory_query(&scope(t), "deploy", 8).unwrap();
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{v}");
        assert_eq!(rows[0]["text"], "Deploy from the release branch");
        assert_eq!(rows[0]["source"], "chat");
        let made = s
            .tool_tickets_create(&scope(t), "Fix the pricing page", "The Pro plan reads $0.")
            .unwrap();
        let id = made["ticket_id"].as_i64().unwrap();
        let card = s.thread_lines_since(t, id - 1, 1).unwrap().remove(0);
        assert_eq!((card.id, card.kind.as_str()), (id, "card"));
        let c: Value = crate::json_from_str(&card.body).unwrap();
        assert_eq!(
            (
                c["card"].as_str(),
                c["status"].as_str(),
                c["owner"].as_str()
            ),
            (Some("ticket"), Some("open"), Some("mate:ada"))
        );
        let rows: Vec<String> = s
            .thread_activity(t)
            .unwrap()
            .into_iter()
            .map(|r| r.1)
            .collect();
        assert_eq!(rows, ["looked up memory", "opened a ticket"]);
        assert!(s.tool_tickets_create(&scope(t), " ", "").is_err());
    }

    /// An agent names the thread's goal with `goal_set`: it is the thread's goal (the tray's), set again it changes in
    /// place, and it leaves one quiet row; a bad title or a read-only scope is refused with nothing written.
    #[test]
    fn goal_set_names_the_threads_goal_and_leaves_one_row() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let step = |text: &str| crate::goals::GoalStep {
            id: String::new(),
            text: text.into(),
            owner: None,
            state: Default::default(),
        };
        let v = s
            .tool_goal_set(
                &scope(t),
                "Signup form live",
                vec![step("Draft the form"), step("Ship it")],
            )
            .unwrap();
        assert_eq!(v["goal"]["title"], "Signup form live", "{v}");
        let g = s.goal_get(t).unwrap().expect("the thread's goal");
        assert_eq!((g.title.as_str(), g.steps.len()), ("Signup form live", 2));
        s.tool_goal_set(&scope(t), "Signup form shipped", vec![])
            .unwrap();
        let again = s.goal_get(t).unwrap().unwrap();
        assert_eq!(
            (again.id, again.title.as_str()),
            (g.id, "Signup form shipped"),
            "set again, the open goal changes"
        );
        assert!(s.tool_goal_set(&scope(t), "  ", vec![]).is_err());
        let ro = Scope {
            read_only: true,
            ..scope(t)
        };
        assert!(s.tool_goal_set(&ro, "Other", vec![]).is_err());
        assert_eq!(
            s.goal_get(t).unwrap().unwrap().title,
            "Signup form shipped",
            "a refused call writes nothing"
        );
        let rows: Vec<String> = s
            .thread_activity(t)
            .unwrap()
            .into_iter()
            .map(|r| r.1)
            .collect();
        assert_eq!(rows, ["set the goal", "set the goal"]);
    }

    /// A turn one Pilot sends into another Pilot's sub-thread is stored in the sender's thread as a `messaged` row
    /// naming that Pilot and the sub-thread; a sub-thread no Pilot works in leaves none.
    #[test]
    fn a_message_into_a_pilots_sub_thread_is_noted_in_the_senders_thread() {
        let s = Store::memory_db().unwrap();
        let ada: crate::teammates::Teammate =
            serde_json::from_value(json!({"id": "ada", "name": "Ada", "agent": "claude"})).unwrap();
        s.put_teammate(&ada).unwrap();
        let lead = s.create_thread("Planner", "claude", None).unwrap();
        let theirs = s
            .create_thread_as("Open items", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(theirs, "agent", "teammate", &crate::teammates::marker(&ada))
            .unwrap();
        let id = s
            .note_messaged(lead, Some("mate:planner"), theirs)
            .unwrap()
            .expect("a Pilot works there");
        let row = s
            .messages(lead, 0, 100)
            .unwrap()
            .into_iter()
            .find(|m| m.id == id)
            .unwrap();
        assert_eq!(row.kind, "messaged");
        let v: Value = serde_json::from_str(&row.body).unwrap();
        assert_eq!(
            (
                v["pilot"].as_str(),
                v["name"].as_str(),
                v["thread"].as_i64()
            ),
            (Some("mate:ada"), Some("Ada"), Some(theirs))
        );
        assert_eq!(
            s.message_authors(lead).unwrap(),
            [(id, "mate:planner".to_string())]
        );
        let plain = s
            .create_thread_as("Fix signup", "codex", Some(lead), "chat", None)
            .unwrap();
        assert_eq!(
            s.note_messaged(lead, None, plain).unwrap(),
            None,
            "control: no Pilot works in a plain sub-thread"
        );
        assert_eq!(
            s.messages(lead, 0, 100)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "messaged")
                .count(),
            1
        );
    }
}
