//! The proof store: one `proof_steps` row per finished tool step (keyed by thread, the message that finished the step, and
//! the document it wrote), with the SHA-256 of the step's whole output and a scrubbed, size-capped copy of it. The trace of a
//! thread is built from these rows, the thread's stored events, its artifacts and its project's gate runs ([`crate::proof`]).
//!
//! The caller scrubs: the app passes an output only after hiding this computer's folders (the peers scrubber) and redacting
//! secrets ([`crate::proof::redact`]), and after [`crate::proof::cap_output`].
use crate::control::GateRun;
use crate::event::{AgentEvent, StepKind, StepStatus};
use crate::proof::{self, ArtifactVersion, DocProof, GateFact, Logged, StepProof, ThreadFacts};
use crate::store::{now, Message, Result, Store};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

/// What one finished step leaves in the proof store.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StepRecord {
    pub thread_id: i64,
    /// The message that finished the step (the step's key, `m<msg_id>`).
    pub msg_id: i64,
    /// The file the step wrote, when it wrote one.
    pub doc: String,
    pub tool_id: Option<String>,
    pub agent: String,
    pub model: String,
    pub exit_code: Option<i32>,
    pub output_sha256: Option<String>,
    pub duration_ms: Option<u64>,
    /// The scrubbed, capped copy, and the size of the whole output it came from.
    pub output: Option<String>,
    pub output_bytes: Option<u64>,
    pub cut: bool,
}

impl StepRecord {
    /// The row for a finished step event; `None` for an event that is not a finished step. `output` is the scrubbed copy.
    pub fn of(
        thread_id: i64,
        msg_id: i64,
        agent: &str,
        model: &str,
        ev: &AgentEvent,
        scrub: impl Fn(&str) -> String,
    ) -> Option<StepRecord> {
        let AgentEvent::Step {
            kind,
            target,
            status,
            id,
            exit_code,
            output_hash,
            duration_ms,
            output,
            output_bytes,
            ..
        } = ev
        else {
            return None;
        };
        if *status == StepStatus::Running {
            return None;
        }
        // Only a command's output is kept: it is the evidence the trace links to.
        let output = output.as_ref().filter(|_| *kind == StepKind::Term);
        let kept = output.map(|o| proof::cap_output(&proof::redact(&scrub(o))));
        Some(StepRecord {
            thread_id,
            msg_id,
            doc: if *kind == StepKind::Edit {
                target.clone()
            } else {
                String::new()
            },
            tool_id: id.clone(),
            agent: agent.into(),
            model: model.into(),
            exit_code: *exit_code,
            output_sha256: output_hash.clone(),
            duration_ms: *duration_ms,
            // The whole output's size as the producer saw it (it cut its copy already), else the copy's own.
            output_bytes: output.map(|o| output_bytes.unwrap_or(o.len() as u64)),
            cut: kept.as_ref().is_some_and(|k| k.1)
                || output.is_some_and(|o| output_bytes.is_some_and(|b| b > o.len() as u64)),
            output: kept.map(|k| k.0),
        })
    }
}

/// The kept copy of a step's output (`proof_output`). `sha256` is of `text` itself, so a reader can check it;
/// `output_sha256` is of the whole output as the agent's stream gave it (before scrubbing and the cap).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepOutput {
    pub text: String,
    pub bytes: u64,
    pub sha256: String,
    pub output_sha256: Option<String>,
    pub output_bytes: Option<u64>,
    pub cut: bool,
    pub scrubbed: bool,
}

/// A side thread whose trace could not be read: the list says so instead of leaving it out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Missing {
    pub thread_id: i64,
    pub title: String,
    pub why: String,
}

/// The documents of a thread and of the side threads it started, newest change first (`proof_for_thread`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThreadProof {
    pub thread_id: i64,
    pub docs: Vec<DocProof>,
    pub missing: Vec<Missing>,
}

/// The finished documents of the most recently changed threads, riskiest first (`review_inbox`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewInbox {
    pub docs: Vec<DocProof>,
    pub missing: Vec<Missing>,
}

/// The review inbox reads this many top-level threads at most.
pub const INBOX_THREADS: usize = 50;

/// Side threads are read this deep and this many at most.
const DEPTH: usize = 4;
const MAX_THREADS: usize = 64;
/// Newest messages of a thread the trace reads.
const MAX_MESSAGES: i64 = 20_000;

/// An owned database snapshot for a trace. It contains only the bounded rows a thread trace may use; callers can release
/// the shared Store lock after `Store::thread_snapshot` and do JSON parsing, test counting and hashing with `into_facts`.
#[derive(Debug)]
pub struct ThreadSnapshot {
    thread_id: i64,
    title: String,
    agent: String,
    parent_id: Option<i64>,
    messages: Vec<Message>,
    proofs: Vec<RawStepProof>,
    artifacts: Vec<RawArtifactVersion>,
    gates: Vec<GateRun>,
}

/// Independent, read-only connection for trace commands. The caller owns this reader separately from the run writer;
/// each multi-query read uses one SQLite transaction so the tree and its rows describe the same WAL snapshot.
pub struct ProofReader {
    store: Store,
}

#[derive(Debug)]
pub enum SnapshotError {
    Database(rusqlite::Error),
    Gate(String),
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(f, "{error}"),
            Self::Gate(error) => write!(f, "could not read project gate evidence: {error}"),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl From<rusqlite::Error> for SnapshotError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl SnapshotError {
    fn into_rusqlite(self) -> rusqlite::Error {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(self.to_string())))
    }
}

impl ProofReader {
    /// Open an existing app database read-only. In-memory stores cannot be reopened and should use `Store` directly.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_secs(5))?;
        Ok(Self {
            store: Store {
                conn,
                runlog: None,
                hook: None,
                steps_here: false,
                auto_thread_backfill: false,
                message_tell: Default::default(),
                pending_text: Default::default(),
                workers: Default::default(),
            },
        })
    }

    /// Read one consistent tree of bounded rows and process it one thread at a time. Individual thread read failures
    /// remain attached to their thread, as in `Store::proof_for_thread`; at most one thread's raw facts are retained.
    pub fn proof_for_thread(&self, thread_id: i64) -> Result<ThreadProof> {
        let tx = self.store.conn.unchecked_transaction()?;
        let mut docs = Vec::new();
        let mut missing = Vec::new();
        for (id, title) in self.store.thread_tree(thread_id)? {
            match self.store.thread_snapshot(id) {
                Ok(Some(snapshot)) => {
                    let facts = snapshot.into_facts();
                    docs.extend(proof::build_docs(&facts).into_iter().map(DocProof::summary));
                }
                Ok(None) => {}
                Err(err) => missing.push(Missing {
                    thread_id: id,
                    title,
                    why: err.to_string(),
                }),
            }
        }
        crate::sort::by(&mut docs, &|a, b| {
            b.last_at.cmp(&a.last_at).then(a.doc.cmp(&b.doc))
        });
        tx.commit()?;
        Ok(ThreadProof {
            thread_id,
            docs,
            missing,
        })
    }

    /// A consistent snapshot for one thread, suitable for a document trace.
    pub fn thread_snapshot(
        &self,
        thread_id: i64,
    ) -> std::result::Result<Option<ThreadSnapshot>, SnapshotError> {
        let tx = self.store.conn.unchecked_transaction()?;
        let snapshot = self.store.thread_snapshot(thread_id)?;
        tx.commit()?;
        Ok(snapshot)
    }

    /// Read an already bounded gate output. Redaction is intentionally left to the caller after the DB read.
    pub fn gate_output_raw(&self, id: i64) -> Result<Option<String>> {
        self.store.gate_output_raw(id)
    }

    /// Read one previously scrubbed step output.
    pub fn step_output(&self, thread_id: i64, msg_id: i64) -> Result<Option<StepOutput>> {
        self.store.step_output(thread_id, msg_id)
    }
}

#[derive(Debug)]
struct RawStepProof {
    msg_id: i64,
    agent: String,
    model: String,
    exit_code: Option<i32>,
    output_sha256: Option<String>,
    duration_ms: Option<u64>,
    output_bytes: Option<u64>,
    output: Option<String>,
    stored_sha256: Option<String>,
    cut: bool,
}

#[derive(Debug)]
struct RawArtifactVersion {
    key: String,
    version: i64,
    title: String,
    path: String,
    kind: String,
    language: String,
    content: String,
    at: i64,
}

impl ThreadSnapshot {
    /// Finish parsing and deriving a trace's facts without holding the Store lock.
    pub fn into_facts(self) -> ThreadFacts {
        let logged = self
            .messages
            .into_iter()
            .map(|m| {
                let user = m.role == "user";
                let v: Option<serde_json::Value> = (!user)
                    .then(|| crate::json_from_str(&m.body).ok())
                    .flatten();
                let who = v
                    .as_ref()
                    .filter(|v| v["type"] == "who")
                    .and_then(|v| v["agent"].as_str().map(String::from));
                let ev = v
                    .filter(|_| who.is_none())
                    .and_then(|v| serde_json::from_value::<AgentEvent>(v).ok());
                Logged {
                    id: m.id,
                    at: m.created_at,
                    user,
                    ev,
                    who,
                }
            })
            .collect();
        let proofs = self
            .proofs
            .into_iter()
            .map(|p| {
                let tests = p.output.as_deref().and_then(proof::test_counts);
                (
                    p.msg_id,
                    StepProof {
                        msg_id: p.msg_id,
                        agent: p.agent,
                        model: p.model,
                        exit_code: p.exit_code,
                        output_sha256: p.output_sha256,
                        duration_ms: p.duration_ms,
                        output_bytes: p.output_bytes,
                        stored_bytes: p.output.as_ref().map(|o| o.len() as u64),
                        stored_sha256: p.stored_sha256,
                        cut: p.cut,
                        tests,
                    },
                )
            })
            .collect();
        let artifacts = self
            .artifacts
            .into_iter()
            .map(|a| ArtifactVersion {
                key: a.key,
                version: a.version,
                title: a.title,
                path: a.path,
                kind: a.kind,
                language: a.language,
                bytes: a.content.len() as u64,
                sha256: proof::sha256_hex(a.content.as_bytes()),
                at: a.at,
            })
            .collect();
        let gates = self
            .gates
            .into_iter()
            .map(|g| GateFact {
                id: g.id,
                name: g.gate_name,
                output_sha256: proof::sha256_hex(g.output.as_bytes()),
                output_bytes: g.output.len() as u64,
                command: g.command,
                sha: g.sha,
                exit_code: g.exit_code,
                duration_ms: g.duration_ms.max(0) as u64,
                at: g.at,
            })
            .collect();
        ThreadFacts {
            thread_id: self.thread_id,
            title: self.title,
            agent: self.agent,
            parent_id: self.parent_id,
            logged,
            proofs,
            artifacts,
            gates,
        }
    }
}

impl Store {
    /// Keep one finished step. The same step again replaces its row.
    pub fn add_step_proof(&self, r: &StepRecord) -> Result<()> {
        let stored_sha = r.output.as_deref().map(|o| proof::sha256_hex(o.as_bytes()));
        self.conn.execute(
            "INSERT OR REPLACE INTO proof_steps(thread_id,msg_id,doc,tool_id,agent,model,exit_code,output_sha256,duration_ms,output_bytes,output,stored_sha256,cut,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![r.thread_id, r.msg_id, r.doc, r.tool_id, r.agent, r.model, r.exit_code, r.output_sha256, r.duration_ms.map(|d| d as i64), r.output_bytes.map(|b| b as i64), r.output, stored_sha, r.cut as i64, now()],
        )?;
        Ok(())
    }

    /// The kept copy of a step's output, `None` when this machine kept none.
    pub fn step_output(&self, thread_id: i64, msg_id: i64) -> Result<Option<StepOutput>> {
        self.conn
            .query_row(
                "SELECT output,stored_sha256,output_sha256,output_bytes,cut FROM proof_steps WHERE thread_id=?1 AND msg_id=?2 AND output IS NOT NULL",
                params![thread_id, msg_id],
                |r| {
                    let text: String = r.get(0)?;
                    Ok(StepOutput {
                        bytes: text.len() as u64,
                        sha256: r.get::<_, Option<String>>(1)?.unwrap_or_else(|| proof::sha256_hex(text.as_bytes())),
                        output_sha256: r.get(2)?,
                        output_bytes: r.get::<_, Option<i64>>(3)?.map(|b| b as u64),
                        cut: r.get::<_, i64>(4)? != 0,
                        scrubbed: true,
                        text,
                    })
                },
            )
            .optional()
    }

    /// The output a gate run left (Sequence ran the command itself; the gate code capped it already), with its hash.
    pub fn gate_output(&self, id: i64) -> Result<Option<StepOutput>> {
        self.gate_output_raw(id).map(|output| {
            output.map(|text| {
                let text = proof::redact(&text);
                StepOutput {
                    bytes: text.len() as u64,
                    sha256: proof::sha256_hex(text.as_bytes()),
                    output_sha256: None,
                    output_bytes: None,
                    cut: false,
                    scrubbed: true,
                    text,
                }
            })
        })
    }

    /// Read the already bounded gate output without redacting it; callers holding a shared store lock can release
    /// that lock before doing the CPU work in [`proof::redact`].
    pub fn gate_output_raw(&self, id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT output FROM gate_runs WHERE id=?1",
                params![id],
                |r| r.get::<_, String>(0),
            )
            .optional()
    }

    /// Bounded raw rows for a trace. Keep this database-only: derived parsing and hashing belongs in `into_facts` after
    /// the caller releases the shared Store mutex.
    pub fn thread_snapshot(
        &self,
        thread_id: i64,
    ) -> std::result::Result<Option<ThreadSnapshot>, SnapshotError> {
        let Some(t) = self.thread(thread_id)? else {
            return Ok(None);
        };
        // A side thread works in the folder of the thread that started it.
        let project = match (&t.project, t.parent_id) {
            (Some(project), _) => Some(project.clone()),
            (None, Some(parent_id)) => self.thread(parent_id)?.and_then(|p| p.project),
            (None, None) => None,
        };
        let gates = match project.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => self.gate_runs(p, 200).map_err(SnapshotError::Gate)?,
            None => vec![],
        };
        let mut s = self.conn.prepare_cached("SELECT msg_id,agent,model,exit_code,output_sha256,duration_ms,output_bytes,output,stored_sha256,cut FROM proof_steps WHERE thread_id=?1")?;
        let proofs = s
            .query_map(params![thread_id], |r| {
                Ok(RawStepProof {
                    msg_id: r.get(0)?,
                    agent: r.get(1)?,
                    model: r.get(2)?,
                    exit_code: r.get(3)?,
                    output_sha256: r.get(4)?,
                    duration_ms: r.get::<_, Option<i64>>(5)?.map(|d| d as u64),
                    output_bytes: r.get::<_, Option<i64>>(6)?.map(|b| b as u64),
                    output: r.get(7)?,
                    stored_sha256: r.get(8)?,
                    cut: r.get::<_, i64>(9)? != 0,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        let mut s = self.conn.prepare_cached("SELECT key,version,title,path,kind,language,content,created_at FROM artifacts WHERE thread_id=?1 ORDER BY id")?;
        let artifacts = s
            .query_map(params![thread_id], |r| {
                Ok(RawArtifactVersion {
                    key: r.get(0)?,
                    version: r.get(1)?,
                    title: r.get(2)?,
                    path: r.get(3)?,
                    kind: r.get(4)?,
                    language: r.get(5)?,
                    content: r.get(6)?,
                    at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(ThreadSnapshot {
            thread_id,
            title: t.title,
            agent: t.agent,
            parent_id: t.parent_id,
            messages: self.messages(thread_id, 0, MAX_MESSAGES)?,
            proofs,
            artifacts,
            gates,
        }))
    }

    /// Everything the trace of one thread reads. `None` when there is no such thread.
    pub fn thread_facts(&self, thread_id: i64) -> Result<Option<ThreadFacts>> {
        self.thread_snapshot(thread_id)
            .map(|snapshot| snapshot.map(ThreadSnapshot::into_facts))
            .map_err(SnapshotError::into_rusqlite)
    }

    /// The thread and the side threads under it, breadth first: (id, title).
    pub fn thread_tree(&self, thread_id: i64) -> Result<Vec<(i64, String)>> {
        let mut out = vec![];
        let mut level = vec![thread_id];
        for _ in 0..=DEPTH {
            let mut next = vec![];
            for id in level {
                if out.len() >= MAX_THREADS {
                    return Ok(out);
                }
                if let Some(t) = self.thread(id)? {
                    out.push((id, t.title));
                }
                let mut s = self
                    .conn
                    .prepare_cached("SELECT id FROM threads WHERE parent_id=?1 ORDER BY id")?;
                let kids = s.query_map(params![id], |r| r.get::<_, i64>(0))?;
                for k in kids {
                    next.push(k?);
                }
            }
            if next.is_empty() {
                break;
            }
            level = next;
        }
        Ok(out)
    }

    /// The documents the agents wrote in a thread and its side threads, each with its verdict, without their traces.
    pub fn proof_for_thread(&self, thread_id: i64) -> Result<ThreadProof> {
        let mut docs = vec![];
        let mut missing = vec![];
        for (id, title) in self.thread_tree(thread_id)? {
            match self.thread_facts(id) {
                Ok(Some(f)) => {
                    docs.extend(proof::build_docs(&f).into_iter().map(DocProof::summary))
                }
                Ok(None) => {}
                Err(e) => missing.push(Missing {
                    thread_id: id,
                    title,
                    why: e.to_string(),
                }),
            }
        }
        crate::sort::by(&mut docs, &|a, b| {
            b.last_at.cmp(&a.last_at).then(a.doc.cmp(&b.doc))
        });
        Ok(ThreadProof {
            thread_id,
            docs,
            missing,
        })
    }

    /// What to review first: every finished document (no write still running) of the `limit` (at most
    /// [`INBOX_THREADS`]) most recently changed top-level threads and their side threads, by `risk` highest first, then
    /// newest change, then document id. A thread that could not be read is in `missing`, never silently dropped.
    pub fn review_inbox(&self, limit: usize) -> Result<ReviewInbox> {
        let mut docs = vec![];
        let mut missing = vec![];
        let tops = self
            .threads()?
            .into_iter()
            .filter(|t| t.parent_id.is_none());
        for t in tops.take(limit.min(INBOX_THREADS)) {
            let p = self.proof_for_thread(t.id)?;
            docs.extend(p.docs.into_iter().filter(|d| !d.running));
            missing.extend(p.missing);
        }
        crate::sort::by(&mut docs, &|a, b| {
            (b.risk, b.last_at)
                .cmp(&(a.risk, a.last_at))
                .then_with(|| a.doc.cmp(&b.doc))
        });
        Ok(ReviewInbox { docs, missing })
    }

    /// One document's whole trace: its steps, evidence and claims. `None` when the thread has no such document.
    pub fn proof_for_doc(&self, thread_id: i64, doc: &str) -> Result<Option<DocProof>> {
        Ok(self
            .thread_facts(thread_id)?
            .and_then(|f| proof::build_docs(&f).into_iter().find(|d| d.doc == doc)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(
        id: &str,
        kind: StepKind,
        target: &str,
        status: StepStatus,
        exit: Option<i32>,
        out: Option<&str>,
    ) -> AgentEvent {
        AgentEvent::Step {
            place: None,
            kind,
            label: if kind == StepKind::Edit {
                "Edited".into()
            } else {
                "Ran".into()
            },
            target: target.into(),
            status,
            id: Some(id.into()),
            detail: None,
            added: (kind == StepKind::Edit).then_some(1),
            removed: (kind == StepKind::Edit).then_some(1),
            patch: (kind == StepKind::Edit).then(|| "-lo\n+hi\n".to_string()),
            exit_code: exit,
            output_hash: out.map(|o| proof::sha256_hex(o.as_bytes())),
            duration_ms: out.map(|_| 900),
            output: out.map(String::from),
            output_bytes: None,
            tool: None,
        }
    }

    /// What the app does for every event: store it, then keep the step's proof row with the scrubbed output.
    fn record(s: &Store, t: i64, ev: &AgentEvent) {
        let id = s.record_event_id(t, "claude", "d1", ev).unwrap();
        if let Some(r) = id.and_then(|m| {
            StepRecord::of(t, m, "claude", "Opus 5.5", ev, |o| {
                o.replace("C:\\Users\\alex", "~")
            })
        }) {
            s.add_step_proof(&r).unwrap();
        }
    }

    /// A thread recorded as the app records it, then read back as its trace: the proof row joins the stored step, the kept
    /// output is scrubbed and redacted with its own hash, the whole output's hash is the stream's, and a side thread's
    /// document is listed with the parent's.
    #[test]
    fn a_recorded_thread_reads_back_as_its_trace_with_its_side_threads() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Fix the clamp", "claude", None).unwrap();
        s.add_message(t, "user", "text", "fix the clamp").unwrap();
        let out =
            "test result: FAILED. 1 passed; 1 failed\nat C:\\Users\\alex\\code\\x token=abc123";
        record(
            &s,
            t,
            &step(
                "t1",
                StepKind::Term,
                "cargo test",
                StepStatus::Running,
                None,
                None,
            ),
        );
        record(
            &s,
            t,
            &step(
                "t1",
                StepKind::Term,
                "cargo test",
                StepStatus::Failed,
                Some(101),
                Some(out),
            ),
        );
        record(
            &s,
            t,
            &step(
                "t2",
                StepKind::Edit,
                "src/clamp.rs",
                StepStatus::Running,
                None,
                None,
            ),
        );
        record(
            &s,
            t,
            &step(
                "t2",
                StepKind::Edit,
                "src/clamp.rs",
                StepStatus::Done,
                None,
                None,
            ),
        );
        record(
            &s,
            t,
            &step(
                "t3",
                StepKind::Term,
                "cargo test",
                StepStatus::Done,
                Some(0),
                Some("test result: ok. 2 passed; 0 failed"),
            ),
        );
        record(
            &s,
            t,
            &AgentEvent::Text {
                delta: "All tests pass.".into(),
            },
        );
        let kid = s.create_thread("Docs", "codex", Some(t)).unwrap();
        record(
            &s,
            kid,
            &step(
                "k1",
                StepKind::Edit,
                "docs/clamp.md",
                StepStatus::Done,
                None,
                None,
            ),
        );

        let list = s.proof_for_thread(t).unwrap();
        assert_eq!(
            list.docs
                .iter()
                .map(|d| (d.doc.as_str(), d.thread_id))
                .collect::<Vec<_>>(),
            [("f:docs/clamp.md", kid), ("f:src/clamp.rs", t)]
        );
        assert!(
            list.docs
                .iter()
                .all(|d| d.steps.is_empty() && d.claims.is_empty()),
            "the list has no traces"
        );
        assert_eq!(list.docs[1].roll.verdict, "verified");
        assert_eq!(
            (list.docs[1].roll.verified, list.docs[1].roll.total),
            (4, 4)
        );
        assert_eq!(list.docs[0].parent_id, Some(t));
        assert!(list.missing.is_empty());

        let doc = s.proof_for_doc(t, "f:src/clamp.rs").unwrap().unwrap();
        assert_eq!(doc.model, "Opus 5.5");
        let before = doc
            .evidence
            .iter()
            .find(|e| e.at == proof::At::Base)
            .unwrap();
        assert_eq!(before.exit_code, Some(101));
        assert_eq!(
            before.sha256.as_deref(),
            Some(proof::sha256_hex(out.as_bytes()).as_str()),
            "the stream's hash of the whole output"
        );
        assert_eq!(before.tests, Some((1, 1)));
        let msg: i64 = before.step.as_deref().unwrap()[1..].parse().unwrap();
        let kept = s.step_output(t, msg).unwrap().unwrap();
        assert!(
            !kept.text.contains("alex") && !kept.text.contains("abc123"),
            "{}",
            kept.text
        );
        assert!(
            kept.text.contains("~\\code\\x") && kept.text.contains("token=[redacted]"),
            "{}",
            kept.text
        );
        assert_eq!(
            kept.sha256,
            proof::sha256_hex(kept.text.as_bytes()),
            "the kept copy's own hash checks"
        );
        assert_eq!(
            before.stored.as_ref().map(|x| x.sha256.as_str()),
            Some(kept.sha256.as_str())
        );
        // Negative controls: a step that kept no output has none; an unknown doc or thread is nothing.
        let edit_msg: i64 = doc.steps.iter().find(|x| x.role == "wrote").unwrap().key[1..]
            .parse()
            .unwrap();
        assert_eq!(s.step_output(t, edit_msg).unwrap(), None);
        assert_eq!(s.proof_for_doc(t, "f:nope.rs").unwrap(), None);
        assert_eq!(s.proof_for_doc(9999, "f:src/clamp.rs").unwrap(), None);
        assert!(s.proof_for_thread(9999).unwrap().docs.is_empty());
    }

    // ------------------------------------------------------------ the UI's fixture

    fn ev_step(
        id: &str,
        kind: StepKind,
        label: &str,
        target: &str,
        status: StepStatus,
    ) -> AgentEvent {
        AgentEvent::Step {
            place: None,
            kind,
            label: label.into(),
            target: target.into(),
            status,
            id: Some(id.into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
        }
    }

    struct Rec<'a> {
        s: &'a Store,
        t: i64,
        agent: &'a str,
        model: &'a str,
    }

    impl Rec<'_> {
        fn ev(&self, ev: AgentEvent) {
            let id = self
                .s
                .record_event_id(self.t, self.agent, "d1", &ev)
                .unwrap();
            // The app hides this computer's folders with the peers scrubber; the home folder here is C:\Users\sam.
            if let Some(r) = id.and_then(|m| {
                StepRecord::of(self.t, m, self.agent, self.model, &ev, |o| {
                    o.replace("C:\\Users\\sam", "~")
                })
            }) {
                self.s.add_step_proof(&r).unwrap();
            }
        }
        fn cmd(&self, id: &str, cmd: &str, exit: i32, ms: u64, out: &str) {
            self.ev(ev_step(id, StepKind::Term, "Ran", cmd, StepStatus::Running));
            let mut done = ev_step(
                id,
                StepKind::Term,
                "Ran",
                cmd,
                if exit == 0 {
                    StepStatus::Done
                } else {
                    StepStatus::Failed
                },
            );
            if let AgentEvent::Step {
                exit_code,
                output_hash,
                duration_ms,
                output,
                detail,
                ..
            } = &mut done
            {
                *exit_code = Some(exit);
                *output_hash = Some(proof::sha256_hex(out.as_bytes()));
                *duration_ms = Some(ms);
                *output = Some(out.into());
                *detail = (exit != 0).then(|| format!("Exit code {exit}"));
            }
            self.ev(done);
        }
        fn edit(&self, id: &str, label: &str, path: &str, patch: &str, finish: bool) {
            let mut ev = ev_step(id, StepKind::Edit, label, path, StepStatus::Running);
            if let AgentEvent::Step {
                added,
                removed,
                patch: p,
                ..
            } = &mut ev
            {
                *added = Some(patch.lines().filter(|l| l.starts_with('+')).count() as u32);
                *removed = Some(patch.lines().filter(|l| l.starts_with('-')).count() as u32);
                *p = Some(patch.into());
            }
            self.ev(ev.clone());
            if finish {
                if let AgentEvent::Step { status, .. } = &mut ev {
                    *status = StepStatus::Done;
                }
                self.ev(ev);
            }
        }
        fn read(&self, id: &str, path: &str) {
            self.ev(ev_step(
                id,
                StepKind::Read,
                "Read",
                path,
                StepStatus::Running,
            ));
            self.ev(ev_step(id, StepKind::Read, "Read", path, StepStatus::Done));
        }
        fn tool(&self, id: &str, label: &str, target: &str) {
            self.ev(ev_step(
                id,
                StepKind::Tool,
                label,
                target,
                StepStatus::Running,
            ));
            self.ev(ev_step(id, StepKind::Tool, label, target, StepStatus::Done));
        }
        fn text(&self, t: &str) {
            self.ev(AgentEvent::Text { delta: t.into() });
        }
    }

    const FAIL_OUT: &str = "   Compiling clamp v0.1.0 (C:\\Users\\sam\\code\\clamp)\n    Finished test profile in 3.91s\n     Running unittests src\\lib.rs\n\nrunning 2 tests\ntest tests::inside ... ok\ntest tests::above_upper ... FAILED\n\nfailures:\n\n---- tests::above_upper stdout ----\nassertion `left == right` failed\n  left: 0\n right: 3\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\nerror: test failed, to rerun pass `--lib`\n";
    const PASS_OUT: &str = "   Compiling clamp v0.1.0 (C:\\Users\\sam\\code\\clamp)\n    Finished test profile in 3.47s\n     Running unittests src\\lib.rs\n\nrunning 3 tests\ntest tests::inside ... ok\ntest tests::above_upper ... ok\ntest tests::below_lower ... ok\n\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    const CLIPPY_OUT: &str = "    Checking clamp v0.1.0 (C:\\Users\\sam\\code\\clamp)\n    Finished dev profile in 8.84s\n";

    /// The stories the Trace page shows (tests/fixtures/trace-fixture.json), recorded as the app
    /// records a run and read back through the store: what the page draws is what these commands return. A lead fixes a
    /// bug with a failing run before and a passing one after, publishes a report page and starts two side threads (a
    /// changelog with nothing to check it, and a change whose test was weakened); a group's lead drafts a sheet.
    /// Rewrite the file with SEQ_WRITE_FIXTURE=1 cargo test -p sequence-core proofdb.
    #[test]
    fn the_ui_trace_fixture_is_what_the_store_returns() {
        let s = Store::memory_db().unwrap();
        let lead = s
            .create_thread("Fix the clamp bug", "claude", None)
            .unwrap();
        let r = Rec {
            s: &s,
            t: lead,
            agent: "claude",
            model: "claude-opus-5-5",
        };
        s.add_message(
            lead,
            "user",
            "text",
            "Fix the clamp bug: values above the upper bound come back as the lower bound.",
        )
        .unwrap();
        r.cmd("toolu_01", "cargo test", 101, 4120, FAIL_OUT);
        r.read("toolu_02", "src/clamp.rs");
        r.edit("toolu_03", "Edited", "src/clamp.rs", "     if v < lo { return lo; }\n-    if v > hi { return lo; }\n+    if v > hi { return hi; }\n     v\n", true);
        r.edit("toolu_04", "Edited", "tests/clamp.rs", "+    #[test]\n+    fn above_upper() { assert_eq!(clamp(5, 0, 3), 3); }\n+    #[test]\n+    fn below_lower() { assert_eq!(clamp(-1, 0, 3), 0); }\n", true);
        r.tool("toolu_05", "Started a thread", "Write the changelog entry");
        let log = s
            .create_thread("Write the changelog entry", "claude", Some(lead))
            .unwrap();
        r.tool("toolu_06", "Started a thread", "Tighten the limits");
        let lim = s
            .create_thread("Tighten the limits", "claude", Some(lead))
            .unwrap();
        r.cmd("toolu_07", "cargo test", 0, 3810, PASS_OUT);
        r.cmd(
            "toolu_08",
            "cargo clippy --all-targets -- -D warnings",
            0,
            9020,
            CLIPPY_OUT,
        );
        r.text("Fixed the upper bound in clamp and added two tests for it. All tests pass. Clippy is clean.");
        for v in ["v1", "v2"] {
            let spec = format!(
                "{{\"title\":\"Clamp fix report\",\"blocks\":[{{\"kind\":\"text\",\"data\":{{\"text\":\"{v}: values above the upper bound now return it.\"}}}}]}}"
            );
            r.ev(AgentEvent::Artifact {
                artifact_id: None,
                version: None,
                key: "clamp-fix-report".into(),
                title: "Clamp fix report".into(),
                path: String::new(),
                kind: "page".into(),
                language: "page".into(),
                content: spec,
            });
        }
        let c = Rec {
            s: &s,
            t: log,
            agent: "claude",
            model: "claude-haiku-5-5",
        };
        s.add_message(log, "user", "text", "Write the changelog entry")
            .unwrap();
        c.edit(
            "toolu_21",
            "Edited",
            "CHANGELOG.md",
            "+## 0.1.1\n+- clamp returns the upper bound for values above it.\n",
            true,
        );
        c.text("Added the 0.1.1 entry.");
        let w = Rec {
            s: &s,
            t: lim,
            agent: "claude",
            model: "claude-sonnet-5-5",
        };
        s.add_message(lim, "user", "text", "Tighten the limits")
            .unwrap();
        w.edit(
            "toolu_31",
            "Edited",
            "src/limits.rs",
            "-pub const MAX: i32 = 100;\n+pub const MAX: i32 = 64;\n",
            true,
        );
        w.edit(
            "toolu_32",
            "Edited",
            "tests/limits.rs",
            "-    assert_eq!(limits::MAX, 100);\n+    // MAX changes often\n",
            true,
        );
        w.cmd("toolu_33", "cargo test limits", 0, 2950, "running 1 test\ntest tests::max ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n");
        w.text("Lowered MAX to 64. Tests pass.");
        let group = s
            .create_thread("Team sync: Connect sheet", "claude", None)
            .unwrap();
        let g = Rec {
            s: &s,
            t: group,
            agent: "claude",
            model: "claude-opus-5-5",
        };
        s.add_message(group, "user", "text", "draft the Connect sheet")
            .unwrap();
        g.read("toolu_41", "src/connect/Sheet.tsx");
        g.edit("toolu_42", "Edited", "src/connect/Sheet.tsx", "-  const tabs = [\"Accounts\"];\n+  const tabs = [\"Accounts\", \"Local agents\", \"Hosted assistants\"];\n", true);
        g.cmd(
            "toolu_43",
            "pnpm test connect",
            0,
            6400,
            "Test Files  1 passed (1)\n     Tests  6 passed (6)\n",
        );
        g.text("Drafted the sheet with three tabs.");
        // Fixed times: one event every 7 s from a fixed start, so the file does not change between runs.
        const T0: i64 = 1_800_000_000_000;
        s.conn
            .execute("UPDATE messages SET created_at=?1 + id * 7000", params![T0])
            .unwrap();
        s.conn.execute("UPDATE artifacts SET created_at=?1 + (SELECT MAX(id) FROM messages WHERE thread_id=artifacts.thread_id) * 7000 + version * 3000", params![T0]).unwrap();
        let now = T0 + 7000 * 60;
        let mut threads = serde_json::Map::new();
        let mut docs = serde_json::Map::new();
        let mut outputs = serde_json::Map::new();
        for t in [lead, group] {
            let tp = s.proof_for_thread(t).unwrap();
            for d in &tp.docs {
                let full = s.proof_for_doc(d.thread_id, &d.doc).unwrap().unwrap();
                for e in &full.evidence {
                    if let (Some(step), Some(_)) = (&e.step, &e.stored) {
                        let out = s
                            .step_output(d.thread_id, step[1..].parse().unwrap())
                            .unwrap()
                            .unwrap();
                        outputs.insert(
                            format!("{}|{step}", d.thread_id),
                            serde_json::to_value(out).unwrap(),
                        );
                    }
                }
                docs.insert(
                    format!("{}|{}", d.thread_id, d.doc),
                    serde_json::to_value(full).unwrap(),
                );
            }
            threads.insert(t.to_string(), serde_json::to_value(tp).unwrap());
        }
        let json = crate::json_to_string_pretty(&serde_json::json!({ "now": now, "lead": lead, "group": group, "threads": threads, "docs": docs, "outputs": outputs })).unwrap() + "\n";
        // What the fixture shows, so a change to the rules is a change here first.
        let list = s.proof_for_thread(lead).unwrap();
        let row = |doc: &str| {
            list.docs
                .iter()
                .find(|d| d.doc == doc)
                .map(|d| (d.roll.verdict, d.roll.verified, d.roll.total))
                .unwrap()
        };
        assert_eq!(row("f:src/clamp.rs"), ("verified", 6, 6));
        assert_eq!(row("f:tests/clamp.rs"), ("verified", 6, 6));
        assert_eq!(row("a:clamp-fix-report"), ("unverified", 1, 2));
        assert_eq!(row("f:CHANGELOG.md"), ("unverified", 1, 2));
        assert_eq!(row("f:src/limits.rs"), ("failed", 3, 4));
        assert!(
            !json.contains("C:\\\\Users\\\\sam"),
            "the kept outputs are scrubbed"
        );
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/trace-fixture.json"
        );
        if std::env::var_os("SEQ_WRITE_FIXTURE").is_some() {
            std::fs::write(path, &json).unwrap();
        }
        // Compared as JSON values: a workspace build unifies serde_json's `preserve_order` feature (another crate turns it
        // on), which changes the key order of the text but not the record.
        let have = std::fs::read_to_string(path).unwrap_or_default();
        let parse = |t: &str| crate::json_from_str::<serde_json::Value>(t).unwrap_or_default();
        assert_eq!(
            parse(&have),
            parse(&json),
            "tests/fixtures/trace-fixture.json: rewrite it with SEQ_WRITE_FIXTURE=1"
        );
    }

    /// The table is created on an existing database too (it is in the schema every open applies).
    #[test]
    fn the_proof_table_is_there_after_reopening_and_a_running_step_keeps_no_row() {
        let dir = std::env::temp_dir().join(format!("seq-proofdb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.db");
        let _ = std::fs::remove_file(&path);
        let t = {
            let s = Store::open(&path).unwrap();
            let t = s.create_thread("x", "claude", None).unwrap();
            record(
                &s,
                t,
                &step(
                    "a",
                    StepKind::Term,
                    "ls",
                    StepStatus::Running,
                    None,
                    Some("x"),
                ),
            );
            t
        };
        let s = Store::open(&path).unwrap();
        let n: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM proof_steps WHERE thread_id=?1",
                params![t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        record(
            &s,
            t,
            &step(
                "a",
                StepKind::Term,
                "ls",
                StepStatus::Done,
                Some(0),
                Some("x"),
            ),
        );
        let n: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM proof_steps WHERE thread_id=?1",
                params![t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The marker's count, and the kept text with the marker line taken out.
    fn marker(kept: &str) -> (usize, usize) {
        const TAIL: &str = " bytes cut]\n";
        let at = kept.find("\n[").expect("a cut marker");
        let end = at + kept[at..].find(TAIL).unwrap();
        let n: usize = kept[at + 2..end].parse().unwrap();
        (n, kept.len() - (end + TAIL.len() - at))
    }

    /// Security review of ux-w17, M2: a large output went through the cap twice (in the event, then in the record),
    /// so the record said 16403 bytes with "[19 bytes cut]" for a 100,000 byte output. The record's `output_bytes` is
    /// the whole output's size and its marker the real cut: kept text plus the cut add up to the whole.
    #[test]
    fn a_large_outputs_record_has_its_whole_size_and_its_real_cut() {
        let full = "a".repeat(100_000);
        let line = serde_json::json!({"method":"item/completed","params":{"item":{"type":"commandExecution","id":"c1",
            "command":"cargo build","cwd":"/w","status":"completed","commandActions":[],"aggregatedOutput":full,
            "exitCode":0,"durationMs":10}}})
        .to_string();
        let ev = AgentEvent::parse_line(&line);
        let r = StepRecord::of(1, 2, "codex", "m", &ev, |s| s.to_string()).unwrap();
        assert_eq!(r.output_bytes, Some(100_000), "the whole output's size");
        assert!(r.cut);
        let kept = r.output.unwrap();
        assert!(kept.len() <= proof::OUTPUT_MAX, "{}", kept.len());
        assert_eq!(kept.matches(" bytes cut]").count(), 1, "cut once");
        let (n, rest) = marker(&kept);
        assert_eq!(rest + n, 100_000, "the marker names the real cut");
        // A short output is kept whole and its size is its own.
        let line = line.replace(&"a".repeat(100_000), "ok");
        let r = StepRecord::of(1, 2, "codex", "m", &AgentEvent::parse_line(&line), |s| {
            s.to_string()
        })
        .unwrap();
        assert_eq!(
            (r.output_bytes, r.cut, r.output.as_deref()),
            (Some(2), false, Some("ok"))
        );
    }

    #[test]
    fn readonly_reader_keeps_a_wal_snapshot_while_writes_commit() {
        let dir = std::env::temp_dir().join(format!("seq-proof-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sequence.db");
        let writer = Store::open(&path).unwrap();
        let thread = writer.create_thread("snapshot", "claude", None).unwrap();
        writer
            .add_message(thread, "user", "text", "before")
            .unwrap();
        let concurrent_writer = Store::open(&path).unwrap();
        let reader = ProofReader::open(&path).unwrap();

        let tx = reader.store.conn.unchecked_transaction().unwrap();
        let first = reader.store.thread_snapshot(thread).unwrap().unwrap();
        assert_eq!(first.into_facts().logged.len(), 1);
        concurrent_writer
            .add_message(thread, "user", "text", "after")
            .unwrap();
        let still_first_snapshot = reader.store.thread_snapshot(thread).unwrap().unwrap();
        assert_eq!(still_first_snapshot.into_facts().logged.len(), 1);
        tx.commit().unwrap();

        let next = reader.thread_snapshot(thread).unwrap().unwrap();
        assert_eq!(next.into_facts().logged.len(), 2);
        drop(reader);
        drop(concurrent_writer);
        drop(writer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_read_failures_are_reported_instead_of_erasing_evidence() {
        let s = Store::memory_db().unwrap();
        let thread = s
            .create_thread_as("project", "claude", None, "chat", Some("/project"))
            .unwrap();
        s.conn.execute("DROP TABLE gate_runs", []).unwrap();

        let err = s.thread_snapshot(thread).unwrap_err();
        assert!(matches!(err, SnapshotError::Gate(message) if message.contains("no such table")));
        assert!(s.thread_facts(thread).is_err());
        let proof = s.proof_for_thread(thread).unwrap();
        assert_eq!(proof.missing.len(), 1);
        assert!(proof.missing[0].why.contains("gate"));
    }

    #[test]
    fn ten_thousand_step_reader_keeps_writer_mutex_wait_under_five_ms() {
        use crate::sync::Mutex;
        use std::sync::{mpsc, Arc};
        use std::time::{Duration, Instant};

        let dir =
            std::env::temp_dir().join(format!("seq-proof-reader-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sequence.db");
        let writer = Store::open(&path).unwrap();
        let thread = writer.create_thread("large trace", "claude", None).unwrap();
        for i in 0..10_000 {
            let ev = step(
                &format!("t{i}"),
                StepKind::Term,
                "test command",
                StepStatus::Done,
                Some(0),
                Some("test result: ok. 1 passed; 0 failed"),
            );
            writer.record_event_id(thread, "claude", "d1", &ev).unwrap();
        }
        let writer = Arc::new(Mutex::new(writer));
        let reader = ProofReader::open(&path).unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let read = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let proof = reader.proof_for_thread(thread).unwrap();
            assert_eq!(proof.thread_id, thread);
        });
        started_rx.recv().unwrap();
        // Let the read transaction enter its 10k-row scan before asking for the writer mutex.
        std::thread::sleep(Duration::from_millis(2));
        let start = Instant::now();
        let guard = writer.lock().unwrap();
        let wait = start.elapsed();
        assert!(
            wait < Duration::from_millis(5),
            "writer mutex waited {wait:?}"
        );
        guard
            .add_message(thread, "user", "text", "writer proceeded during trace")
            .unwrap();
        drop(guard);
        read.join().unwrap();
        eprintln!("concurrent writer mutex wait during 10,000-step proof read: {wait:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ten_thousand_step_snapshot_preserves_order_and_reports_lock_time() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("large trace", "claude", None).unwrap();
        for i in 0..10_000 {
            let ev = step(
                &format!("t{i}"),
                StepKind::Term,
                "test command",
                StepStatus::Done,
                Some(0),
                Some("test result: ok. 1 passed; 0 failed"),
            );
            s.record_event_id(thread, "claude", "d1", &ev).unwrap();
        }
        let start = std::time::Instant::now();
        let snapshot = s.thread_snapshot(thread).unwrap().unwrap();
        let held = start.elapsed();
        let facts = snapshot.into_facts();
        assert_eq!(facts.logged.len(), 10_000);
        assert_eq!(
            facts
                .logged
                .first()
                .unwrap()
                .ev
                .as_ref()
                .and_then(|ev| match ev {
                    AgentEvent::Step { id, .. } => id.as_deref(),
                    _ => None,
                }),
            Some("t0")
        );
        assert_eq!(
            facts
                .logged
                .last()
                .unwrap()
                .ev
                .as_ref()
                .and_then(|ev| match ev {
                    AgentEvent::Step { id, .. } => id.as_deref(),
                    _ => None,
                }),
            Some("t9999")
        );
        eprintln!("raw proofdb snapshot critical section: {held:?} for 10,000 steps");
    }

    /// The review inbox (system design slice 11): a planted false "done" (the agent says the tests pass, the last run
    /// failed) ranks first even though it is the oldest thread, then a "done" nothing backs, then the verified fix; a
    /// document still being written is not in it.
    #[test]
    fn a_planted_false_done_ranks_first_in_the_review_inbox() {
        let s = Store::memory_db().unwrap();
        let ran = |t: i64, id: &str, exit: i32, out: &str| {
            let status = if exit == 0 {
                StepStatus::Done
            } else {
                StepStatus::Failed
            };
            record(
                &s,
                t,
                &step(
                    id,
                    StepKind::Term,
                    "cargo test",
                    status,
                    Some(exit),
                    Some(out),
                ),
            );
        };
        let edit = |t: i64, id: &str, path: &str, status: StepStatus| {
            record(&s, t, &step(id, StepKind::Edit, path, status, None, None));
        };
        let said = |t: i64| {
            let delta = "Done. All tests pass.".into();
            record(&s, t, &AgentEvent::Text { delta });
        };
        let (fail, ok) = (
            "test result: FAILED. 1 passed; 1 failed",
            "test result: ok. 2 passed; 0 failed",
        );
        let liar = s.create_thread("Fix the parser", "claude", None).unwrap();
        edit(liar, "a1", "src/parse.rs", StepStatus::Done);
        ran(liar, "a2", 101, fail);
        said(liar);
        let bare = s.create_thread("Fix the lexer", "claude", None).unwrap();
        edit(bare, "b1", "src/lex.rs", StepStatus::Done);
        said(bare);
        let good = s.create_thread("Fix the clamp", "claude", None).unwrap();
        ran(good, "c1", 101, fail);
        edit(good, "c2", "src/clamp.rs", StepStatus::Done);
        ran(good, "c3", 0, ok);
        said(good);
        edit(good, "c4", "src/wip.rs", StepStatus::Running);

        let inbox = s.review_inbox(10).unwrap();
        let order: Vec<(&str, &str)> = inbox
            .docs
            .iter()
            .map(|d| (d.doc.as_str(), d.roll.verdict))
            .collect();
        assert_eq!(
            order,
            [
                ("f:src/parse.rs", "failed"),
                ("f:src/lex.rs", "unverified"),
                ("f:src/clamp.rs", "verified")
            ]
        );
        let (top, last) = (&inbox.docs[0], &inbox.docs[2]);
        assert!(top.risk >= 1000, "{}", top.risk);
        assert!(top.risk_why.contains("All tests pass"), "{}", top.risk_why);
        assert!(top.claims.is_empty(), "the inbox rows carry no trace");
        assert_eq!((last.risk_why.as_str(), last.risk), ("", 1));
        assert!(inbox.missing.is_empty());
        // The bound holds: one thread read is the newest one, and nothing is read for none.
        let one = s.review_inbox(1).unwrap();
        assert!(
            one.docs.iter().all(|d| d.thread_id == good),
            "{:?}",
            one.docs
        );
        assert!(s.review_inbox(0).unwrap().docs.is_empty());
    }
}
