//! Native continuation (plan slice 7): a thread's last finished vendor session, kept so the next turn can resume it
//! instead of replaying packed history, when no warm session of the thread is kept. On unless
//! `AgentSettings::native_resume` is `false`.
//!
//! The record is the provider, account, canonical folder, opaque configuration fingerprint and session id, written
//! only after a turn finished. One is current per thread; a chat turn on another seat (agent and account) sets it aside
//! for its seat (context handoff), so switching back resumes that seat's own session. The fingerprint covers Sequence's provider arguments, teammate/lead persona, approval
//! mode and Nova connector configuration. It is consumed atomically before startup, so rejected or ambiguous IDs
//! cannot be replayed. Legacy records without a fingerprint are discarded. Only the CLI's own session id is kept,
//! never a credential or raw persona data.

use crate::approval::Mode;
use crate::store::{Store, ThreadStatus};
use rusqlite::{OptionalExtension, Result};

/// Fingerprint provider/persona configuration without persisting its raw description.
pub fn config_fingerprint(identity: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(identity);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a thread may resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumable {
    pub agent: String,
    pub account_id: String,
    pub cwd: String,
    /// Opaque fingerprint of the provider/persona configuration used to create the session.
    /// This is not a credential and must not contain raw profile or prompt text.
    pub config_id: String,
    pub session_id: String,
}

/// A closed local session a chat may reopen. Does not include the vendor session id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeOffer {
    pub thread_id: i64,
    pub agent: String,
    pub cwd: String,
}

/// Who asked to reopen: the person, or a peer in a group chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeOrigin {
    Owner,
    Peer,
}

/// Whether resume may run, must ask, or is only a held prompt (a peer never runs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeDecision {
    HeldPrompt,
    Ask,
    Run,
}

/// A peer can only ever leave a held prompt. An owner is asked unless already Auto/Skip.
pub fn resume_decision(origin: ResumeOrigin, mode: Mode) -> ResumeDecision {
    match origin {
        ResumeOrigin::Peer => ResumeDecision::HeldPrompt,
        ResumeOrigin::Owner => match mode {
            Mode::Ask | Mode::Edits => ResumeDecision::Ask,
            Mode::Auto | Mode::Skip => ResumeDecision::Run,
        },
    }
}

pub(crate) fn key(thread_id: i64) -> String {
    format!("resume.{thread_id}")
}

/// Where a seat's record waits while another seat holds the thread.
fn aside_key(thread_id: i64, agent: &str, account_id: &str) -> String {
    format!("resume.{thread_id}.{agent}:{account_id}")
}

impl Store {
    /// Keep `r` as the session the thread's next turn may resume.
    pub fn record_resume(&self, thread_id: i64, r: &Resumable) -> Result<()> {
        if r.session_id.is_empty() {
            return self.drop_resume(thread_id);
        }
        self.remember_session(&r.agent, &r.session_id)?;
        let line = [&r.agent, &r.account_id, &r.cwd, &r.config_id, &r.session_id]
            .map(|s| s.replace(['\t', '\n'], " "));
        self.set_kv(&key(thread_id), &line.join("\t"))
    }

    /// The session to resume, when the agent, account and folder are those the record was made on.
    pub fn resume_for(
        &self,
        thread_id: i64,
        agent: &str,
        account_id: &str,
        cwd: &str,
        config_id: &str,
    ) -> Result<Option<String>> {
        let Some(line) = self.kv(&key(thread_id))? else {
            return Ok(None);
        };
        let p: Vec<&str> = line.split('\t').collect();
        Ok(match p[..] {
            [a, acc, c, cfg, sid]
                if a == agent
                    && acc == account_id
                    && c == cwd
                    && cfg == config_id
                    && !sid.is_empty() =>
            {
                Some(sid.to_string())
            }
            _ => None,
        })
    }

    /// The stored resumable, without consuming it (`thread_fork` reads it before a session open that consumes
    /// records atomically, so a fork that cannot happen can put it back). `None` when there is none to keep.
    pub fn resume_record(&self, thread_id: i64) -> Result<Option<Resumable>> {
        let Some(line) = self.kv(&key(thread_id))? else {
            return Ok(None);
        };
        Ok(Self::decode_resume(&line))
    }

    // Pre-registry forks may have a resume record but no usage. Include seats set aside on a switch.
    pub(crate) fn include_saved_sessions(
        &self,
        seen: &mut std::collections::HashSet<String>,
    ) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM app_kv WHERE key GLOB 'resume.[0-9]*'")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(record) = Self::decode_resume(&row.get::<_, String>(0)?) {
                seen.insert(format!("{}:{}", record.agent, record.session_id));
            }
        }
        Ok(())
    }

    fn decode_resume(line: &str) -> Option<Resumable> {
        let p: Vec<&str> = line.split('\t').collect();
        match p[..] {
            [a, acc, c, cfg, sid] if !sid.is_empty() => Some(Resumable {
                agent: a.into(),
                account_id: acc.into(),
                cwd: c.into(),
                config_id: cfg.into(),
                session_id: sid.into(),
            }),
            _ => None,
        }
    }

    /// A reopen offer when this thread has a resume record and is not running. Does not consume it.
    pub fn resume_offer(&self, thread_id: i64) -> Result<Option<ResumeOffer>> {
        let Some(record) = self.resume_record(thread_id)? else {
            return Ok(None);
        };
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(None);
        };
        if ThreadStatus::parse(&thread.status) == Some(ThreadStatus::Running) {
            return Ok(None);
        }
        Ok(Some(ResumeOffer {
            thread_id,
            agent: record.agent,
            cwd: record.cwd,
        }))
    }

    /// Atomically consume a compatible resume record before attempting provider startup.
    /// A rejected, crashed, or ambiguous attempt can therefore never replay the same vendor ID.
    /// Incompatible and legacy records are consumed too: a later configuration switch must not
    /// make an old session unexpectedly eligible again.
    pub fn take_resume(
        &self,
        thread_id: i64,
        agent: &str,
        account_id: &str,
        cwd: &str,
        config_id: &str,
    ) -> Result<Option<String>> {
        let raw = self
            .conn
            .query_row(
                "DELETE FROM app_kv WHERE key=?1 RETURNING value",
                [&key(thread_id)],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(line) = raw else { return Ok(None) };
        let p: Vec<&str> = line.split('\t').collect();
        Ok(match p[..] {
            [a, acc, c, cfg, sid]
                if a == agent
                    && acc == account_id
                    && c == cwd
                    && cfg == config_id
                    && !sid.is_empty() =>
            {
                Some(sid.to_string())
            }
            _ => None,
        })
    }

    /// [`Store::take_resume`] for a chat turn (context handoff): a record another seat (agent and account) made is set
    /// aside for that seat instead of consumed, so it resumes its own session when the person picks it again; this
    /// seat's own record, the current one or one set aside earlier, is consumed and matched as `take_resume` does.
    pub fn take_seat_resume(
        &self,
        thread_id: i64,
        agent: &str,
        account_id: &str,
        cwd: &str,
        config_id: &str,
    ) -> Result<Option<String>> {
        let tx = self.conn.unchecked_transaction()?;
        let take = |k: &str| {
            tx.query_row(
                "DELETE FROM app_kv WHERE key=?1 RETURNING value",
                [k],
                |row| row.get::<_, String>(0),
            )
            .optional()
        };
        let current = take(&key(thread_id))?;
        let aside = take(&aside_key(thread_id, agent, account_id))?;
        let mine = match current {
            Some(line) => match line.split('\t').collect::<Vec<_>>()[..] {
                [a, acc, ..] if a == agent && acc == account_id => Some(line),
                [a, acc, _, _, sid] if !sid.is_empty() => {
                    tx.execute(
                        "INSERT INTO app_kv(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        [&aside_key(thread_id, a, acc), &line],
                    )?;
                    aside
                }
                _ => aside,
            },
            None => aside,
        };
        tx.commit()?;
        let Some(line) = mine else { return Ok(None) };
        Ok(match line.split('\t').collect::<Vec<_>>()[..] {
            [a, acc, c, cfg, sid]
                if a == agent
                    && acc == account_id
                    && c == cwd
                    && cfg == config_id
                    && !sid.is_empty() =>
            {
                Some(sid.to_string())
            }
            _ => None,
        })
    }

    /// Forget the thread's current session only (its turn failed, or it ended without an id): the sessions other seats
    /// set aside stay, so switching back still resumes theirs.
    pub fn drop_resume(&self, thread_id: i64) -> Result<()> {
        self.set_kv(&key(thread_id), "")
    }

    /// Forget the thread's session and the sessions other seats set aside (the person cleared the thread, restored a
    /// checkpoint, or turned resume off).
    pub fn clear_resume(&self, thread_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM app_kv WHERE key LIKE ?1",
            [format!("resume.{thread_id}.%")],
        )?;
        self.set_kv(&key(thread_id), "")
    }
}
