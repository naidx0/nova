//! Places: which repo and files each live run touches (ticket 465, docs/design/praxos-study.md).
//! Per run the store keeps the repo root the run's working folder resolves to (`run_repos`) and the
//! files its write/edit and read tools touch (`places`), decayed the way Praxos decays its places:
//! an edit is kept about [`EDIT_MS`] (8 h), a read about [`READ_MS`] (2 h). The data publishes
//! nowhere; [`Store::places_list`] feeds the chat lanes.
use crate::chatapi::ApiError;
use crate::event::{AgentEvent, StepKind};
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How long an edit touch stays a live place.
pub const EDIT_MS: i64 = 8 * 3_600_000;
/// How long a read touch stays a live place.
pub const READ_MS: i64 = 2 * 3_600_000;

pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS run_repos(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL, cwd TEXT NOT NULL DEFAULT '', repo TEXT NOT NULL DEFAULT '',
  at INTEGER NOT NULL, PRIMARY KEY(thread_id, run_id));
CREATE TABLE IF NOT EXISTS places(
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL, path TEXT NOT NULL, kind TEXT NOT NULL, at INTEGER NOT NULL,
  PRIMARY KEY(thread_id, run_id, kind, path));
CREATE INDEX IF NOT EXISTS places_at ON places(at);
"#;

/// What a step did to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Touch {
    /// A write/edit tool (`StepKind::Edit`).
    Edit,
    /// A read tool (`StepKind::Read`).
    Read,
}

/// One file a run touched, with its newest touch's time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlaceFile {
    pub path: String,
    pub kind: Touch,
    pub at: i64,
}

/// What one run works in and on, while any of it is still live.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunPlace {
    pub thread_id: i64,
    pub run_id: String,
    /// The folder the run works in ("" when the thread recorded none).
    pub cwd: String,
    /// The repo root `cwd` resolves to ("" when it is no repository).
    pub repo: String,
    /// The newest touch, else the run's first recorded event.
    pub touched_at: i64,
    pub files: Vec<PlaceFile>,
}

impl Store {
    /// Note what an event touched: the run's repo on its first event, the file on a write/edit or
    /// read step. Best effort, like the run log sink: a places hiccup never fails a persist.
    pub(crate) fn note_place(&self, thread_id: i64, run_id: Option<&str>, ev: &AgentEvent) {
        let _ = self.note_place_inner(thread_id, run_id, ev);
    }

    fn note_place_inner(
        &self,
        thread_id: i64,
        run_id: Option<&str>,
        ev: &AgentEvent,
    ) -> Result<(), rusqlite::Error> {
        if let Some(run_id) = run_id.filter(|r| !r.is_empty()) {
            let known = self
                .conn
                .prepare("SELECT 1 FROM run_repos WHERE thread_id=?1 AND run_id=?2")?
                .exists(params![thread_id, run_id])?;
            if !known {
                let (cwd, repo) = self.run_repo(thread_id)?;
                self.conn.execute(
                    "INSERT OR IGNORE INTO run_repos(thread_id,run_id,cwd,repo,at) VALUES(?1,?2,?3,?4,?5)",
                    params![thread_id, run_id, cwd, repo, now()],
                )?;
            }
        }
        if let AgentEvent::Step { kind, target, .. } = ev {
            let touch = match kind {
                StepKind::Edit => "edit",
                StepKind::Read => "read",
                _ => "",
            };
            let path = slashes(target.trim());
            if !touch.is_empty() && !path.is_empty() {
                self.conn.execute(
                    "INSERT INTO places(thread_id,run_id,path,kind,at) VALUES(?1,?2,?3,?4,?5)
                     ON CONFLICT(thread_id,run_id,kind,path) DO UPDATE SET at=excluded.at",
                    params![thread_id, run_id.unwrap_or(""), path, touch, now()],
                )?;
            }
        }
        Ok(())
    }

    /// The run's working folder and the repo root it resolves to: the worktree and its checkout when
    /// the thread works in one, else the project folder and `git rev-parse --show-toplevel`.
    fn run_repo(&self, thread_id: i64) -> Result<(String, String), rusqlite::Error> {
        let row = self
            .conn
            .prepare("SELECT project, worktree, worktree_repo FROM threads WHERE id=?1")?
            .query_row(params![thread_id], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .optional()?;
        let Some((project, worktree, repo)) = row else {
            return Ok((String::new(), String::new()));
        };
        if let Some(wt) = worktree.filter(|w| !w.is_empty()) {
            return Ok((slashes(&wt), slashes(&repo.unwrap_or_default())));
        }
        let cwd = slashes(&project.unwrap_or_default());
        let repo = repo_root(&cwd);
        Ok((cwd, repo))
    }

    /// `places_list`: every run whose repo or files are still live at `now_ms`, newest touch first.
    /// Decayed rows are pruned here, so the tables stay the size of what is live.
    pub fn places_list(&self, now_ms: i64) -> Result<Vec<RunPlace>, ApiError> {
        let edit_after = now_ms - EDIT_MS;
        let read_after = now_ms - READ_MS;
        self.conn.execute(
            "DELETE FROM places WHERE (kind='edit' AND at<?1) OR (kind='read' AND at<?2)",
            params![edit_after, read_after],
        )?;
        self.conn
            .execute("DELETE FROM run_repos WHERE at<?1", params![edit_after])?;
        let mut runs: BTreeMap<(i64, String), RunPlace> = BTreeMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT thread_id, run_id, cwd, repo, at FROM run_repos")?;
        let repo_rows = stmt.query_map([], |r| {
            Ok(RunPlace {
                thread_id: r.get(0)?,
                run_id: r.get(1)?,
                cwd: r.get(2)?,
                repo: r.get(3)?,
                touched_at: r.get(4)?,
                files: vec![],
            })
        })?;
        for row in repo_rows {
            let p = row?;
            runs.insert((p.thread_id, p.run_id.clone()), p);
        }
        drop(stmt);
        let mut stmt = self.conn.prepare(
            "SELECT thread_id, run_id, path, kind, at FROM places
             WHERE (kind='edit' AND at>=?1) OR (kind='read' AND at>=?2)",
        )?;
        let file_rows = stmt.query_map(params![edit_after, read_after], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for row in file_rows {
            let (thread_id, run_id, path, kind, at) = row?;
            let p = runs
                .entry((thread_id, run_id.clone()))
                .or_insert_with(|| RunPlace {
                    thread_id,
                    run_id,
                    cwd: String::new(),
                    repo: String::new(),
                    touched_at: 0,
                    files: vec![],
                });
            p.touched_at = p.touched_at.max(at);
            p.files.push(PlaceFile {
                path,
                kind: if kind == "edit" {
                    Touch::Edit
                } else {
                    Touch::Read
                },
                at,
            });
        }
        let mut out: Vec<RunPlace> = runs.into_values().collect();
        for p in out.iter_mut() {
            p.files
                .sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
        }
        crate::sort::by(&mut out, &|a, b| {
            b.touched_at
                .cmp(&a.touched_at)
                .then_with(|| a.thread_id.cmp(&b.thread_id))
                .then_with(|| a.run_id.cmp(&b.run_id))
        });
        Ok(out)
    }
}

fn slashes(p: &str) -> String {
    p.replace('\\', "/")
}

/// `git rev-parse --show-toplevel` of `cwd`, or "" when it is no repository (a run outside a repo,
/// git missing, or a folder gone). Forward slashes, `\\?\` and a trailing slash stripped.
fn repo_root(cwd: &str) -> String {
    let dir = Path::new(cwd);
    if cwd.is_empty() || !dir.is_dir() {
        return String::new();
    }
    let top = crate::worktree::git_with(
        dir,
        &["rev-parse", "--show-toplevel"],
        crate::diffstat::TIMEOUT,
        &[],
        4096,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    .unwrap_or_default();
    if top.is_empty() {
        return String::new();
    }
    let resolved = std::fs::canonicalize(&top).unwrap_or_else(|_| PathBuf::from(&top));
    slashes(
        resolved
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .trim_end_matches('/'),
    )
}
