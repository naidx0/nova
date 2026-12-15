//! The person's brain (docs/research/RESEARCH-personal-brain.md, slice 1): what the person said in their own Claude Code
//! chats and what their memory files hold, imported into a separate `brain.db` and searched on demand by the read-only
//! `query_user_brain` tool. Nothing here calls a model or the network, and nothing writes to the folders it reads.
//!
//! Every line keeps who wrote it ([`Author`]): the person, a curated memory file, an assistant, an agent's prompt (a
//! sub-agent's brief, a session Nova itself drove) or the harness. Only the person's lines and curated notes can answer;
//! an agent's text is never quoted back as the person's preference. Secrets are redacted before anything is stored.
pub mod import_claude;
pub mod import_codex;
pub mod import_memory;
pub mod import_store;
pub mod query;
pub mod store;

pub use import_codex::import_codex;
pub use import_store::import_from_store;
pub use query::{Answer, BrainAsk, BrainReply, Confidence, Here, Quote, Status};
pub use store::BrainStore;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The brain's own database file in the data folder, beside (never inside) the store.
pub const BRAIN_DB: &str = "brain.db";

/// The brain database of the data folder `data`.
pub fn db_path(data: &Path) -> PathBuf {
    data.join(BRAIN_DB)
}

/// Who wrote a stored line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// The person typed it.
    Human,
    /// A memory file: notes kept from the person's corrections and rules.
    Curated,
    /// An assistant's reply, or a summary an agent wrote.
    Assistant,
    /// A prompt an agent or a program wrote: a sub-agent's brief, a peer session's message, a session Nova drove, or a
    /// line with no positive sign of the person.
    AgentPrompt,
    /// Text the CLI itself put in the transcript: command output, reminders, notifications.
    Harness,
}

impl Author {
    pub fn as_str(self) -> &'static str {
        match self {
            Author::Human => "human",
            Author::Curated => "curated",
            Author::Assistant => "assistant",
            Author::AgentPrompt => "agent_prompt",
            Author::Harness => "harness",
        }
    }
    pub fn parse(s: &str) -> Option<Author> {
        Some(match s {
            "human" => Author::Human,
            "curated" => Author::Curated,
            "assistant" => Author::Assistant,
            "agent_prompt" => Author::AgentPrompt,
            "harness" => Author::Harness,
            _ => return None,
        })
    }
    /// The person's own words: the only authors that can answer a question.
    pub fn is_owner(self) -> bool {
        matches!(self, Author::Human | Author::Curated)
    }
    /// How much a match by this author counts in the ranking (the query writes the same weights in its SQL).
    pub fn weight(self) -> f64 {
        match self {
            Author::Curated => 1.5,
            Author::Human => 1.2,
            Author::Assistant => 0.6,
            Author::AgentPrompt => 0.3,
            Author::Harness => 0.1,
        }
    }
}

/// The most bytes one stored chunk holds; a longer line is split on paragraphs and keeps its line number.
pub const CHUNK_MAX: usize = 1500;

/// What one import did. Counts are of this run only.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ImportReport {
    /// Transcript and memory files found.
    pub files: u64,
    /// Files skipped because their size and modification time had not changed.
    pub unchanged: u64,
    /// Files read from the start again because they no longer began as imported.
    pub rewritten: u64,
    pub lines: u64,
    pub bytes: u64,
    pub chunks_added: u64,
    pub chunks_removed: u64,
    pub redactions: u64,
    /// Chunks added, by author.
    pub authors: BTreeMap<String, u64>,
    /// Lines not kept, by record type or reason.
    pub skipped: BTreeMap<String, u64>,
    pub millis: u64,
}

impl ImportReport {
    pub(crate) fn skip(&mut self, why: &str) {
        *self.skipped.entry(why.to_string()).or_default() += 1;
    }
    pub(crate) fn added(&mut self, author: Author, redactions: u64) {
        self.chunks_added += 1;
        self.redactions += redactions;
        *self.authors.entry(author.as_str().to_string()).or_default() += 1;
    }
}

/// Import everything under a Claude Code `projects` folder: each project's session transcripts (and their
/// `subagents/` transcripts), each project's `memory/*.md`, and the user `CLAUDE.md` beside the folder. Only those
/// files are opened. A file whose size and time have not changed is not read and costs no write; a transcript that grew
/// is read from where the last import stopped.
pub fn import(store: &mut BrainStore, projects: &Path) -> rusqlite::Result<ImportReport> {
    let start = std::time::Instant::now();
    let mut report = ImportReport::default();
    // A full path first, links unresolved: a relative `projects` has no folder to name as its root (#902).
    let full = std::path::absolute(projects);
    let projects = full.as_deref().unwrap_or(projects);
    let base = projects.parent().unwrap_or(projects);
    let (transcripts, notes) = walk(projects, &mut report);
    for path in &transcripts {
        report.files += 1;
        import_claude::import_file(store, base, path, &cite(base, path), &mut report)?;
    }
    // Seen without following a link: a linked `CLAUDE.md` is refused (and reported) by the read itself (#896).
    let global = base.join("CLAUDE.md");
    let there = std::fs::symlink_metadata(&global).is_ok_and(|m| !m.is_dir());
    let notes = there.then_some(global).into_iter().chain(notes);
    let never = crate::history_import::Never::under(base);
    for path in notes {
        report.files += 1;
        import_memory::import_file(store, &never, &path, &cite(base, &path), &mut report)?;
    }
    import_memory::purge_refused(store, base, &never, &mut report)?;
    report.millis = start.elapsed().as_millis() as u64;
    Ok(report)
}

/// The path a quote cites: relative to the folder that holds `projects`, with forward slashes.
fn cite(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The transcripts and memory files under `projects` (in folder order; each file is imported on its own): `<p>/*.jsonl`, `*.jsonl` in a `subagents` folder at most
/// a few levels down, and `<p>/memory/*.md`. Links are not followed: a `memory` folder that is one is counted as skipped,
/// by the setup preview's own rule (#902).
fn walk(projects: &Path, report: &mut ImportReport) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut jsonl, mut md) = (vec![], vec![]);
    for p in dirs(projects) {
        for f in files(&p) {
            if ext(&f, "jsonl") {
                jsonl.push(f);
            }
        }
        let memory = p.join("memory");
        if crate::setup_import::is_link(&memory) {
            report.skip("link");
        } else {
            md.extend(files(&memory).into_iter().filter(|f| ext(f, "md")));
        }
        let mut todo: Vec<(PathBuf, u32)> = dirs(&p)
            .into_iter()
            .filter(|d| d.file_name().is_some_and(|n| n != "memory"))
            .map(|d| (d, 1))
            .collect();
        while let Some((d, depth)) = todo.pop() {
            if d.file_name().is_some_and(|n| n == "subagents") {
                jsonl.extend(files(&d).into_iter().filter(|f| ext(f, "jsonl")));
            }
            if depth < 4 {
                todo.extend(dirs(&d).into_iter().map(|c| (c, depth + 1)));
            }
        }
    }
    (jsonl, md)
}

fn ext(p: &Path, e: &str) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e))
}

fn entries(d: &Path, want_dir: bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(d) else {
        return vec![];
    };
    let out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            e.file_type()
                .is_ok_and(|t| !t.is_symlink() && if want_dir { t.is_dir() } else { t.is_file() })
        })
        .map(|e| e.path())
        .collect();
    out
}
pub(crate) fn dirs(d: &Path) -> Vec<PathBuf> {
    entries(d, true)
}
fn files(d: &Path) -> Vec<PathBuf> {
    entries(d, false)
}

/// `text` redacted ([`crate::proof::redact`]: keys, tokens, private keys, `password=` values, email addresses) and how
/// many secrets that took out.
pub fn scrub(text: &str) -> (String, u64) {
    let clean = crate::proof::redact(text);
    let n = clean
        .matches(crate::proof::REDACTED)
        .count()
        .saturating_sub(text.matches(crate::proof::REDACTED).count());
    (clean, n as u64)
}

/// `text` in pieces of at most [`CHUNK_MAX`] bytes: split on blank lines, then on lines, then on character boundaries.
pub fn split(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.len() <= CHUNK_MAX {
        return if text.is_empty() {
            vec![]
        } else {
            vec![text.to_string()]
        };
    }
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    let push = |piece: &str, sep: &str, cur: &mut String, out: &mut Vec<String>| {
        if !cur.is_empty() && cur.len() + sep.len() + piece.len() > CHUNK_MAX {
            out.push(std::mem::take(cur));
        }
        if !cur.is_empty() {
            cur.push_str(sep);
        }
        cur.push_str(piece);
    };
    for para in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        if para.len() <= CHUNK_MAX {
            push(para, "\n\n", &mut cur, &mut out);
            continue;
        }
        for line in para.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
            let mut rest = line;
            while rest.len() > CHUNK_MAX {
                let mut at = CHUNK_MAX;
                while !rest.is_char_boundary(at) {
                    at -= 1;
                }
                push(&rest[..at], "\n", &mut cur, &mut out);
                rest = &rest[at..];
            }
            push(rest, "\n", &mut cur, &mut out);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Milliseconds since the epoch of an RFC 3339 time (`2026-10-29T10:00:00.000Z`), or 0.
pub(crate) fn parse_ts(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>()
        .map(|t| t.as_millisecond())
        .unwrap_or(0)
}

/// Modification time of a file in milliseconds, or 0.
pub(crate) fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_splits_under_the_cap_and_loses_no_word() {
        let para = "word ".repeat(200);
        let text = format!("{para}\n\n{para}\n\n{}", "x".repeat(4000));
        let parts = split(&text);
        assert!(parts.len() >= 3, "{}", parts.len());
        assert!(parts.iter().all(|p| p.len() <= CHUNK_MAX));
        let words = |s: &str| s.split_whitespace().filter(|w| *w == "word").count();
        assert_eq!(parts.iter().map(|p| words(p)).sum::<usize>(), 400);
        assert_eq!(
            parts.iter().map(|p| p.matches('x').count()).sum::<usize>(),
            4000
        );
        assert_eq!(split("  short  "), vec!["short".to_string()]);
        assert!(split("   ").is_empty());
    }

    /// A temp `projects` folder of the test's own, with project `-Users-sam-app`'s `memory` a link to a folder of
    /// notes kept somewhere else, and project `-Users-sam-web` with a real `memory` folder and one note.
    #[cfg(unix)]
    fn a_linked_and_a_real_memory_folder(real: bool) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix("seq-brain-902-")
            .tempdir()
            .unwrap();
        let (projects, elsewhere) = (dir.path().join("agent/projects"), dir.path().join("kept"));
        std::fs::create_dir_all(projects.join("-Users-sam-app")).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(
            elsewhere.join("notes.md"),
            "# Elsewhere\nnot this folder's\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(&elsewhere, projects.join("-Users-sam-app/memory")).unwrap();
        if real {
            let mem = projects.join("-Users-sam-web/memory");
            std::fs::create_dir_all(&mem).unwrap();
            std::fs::write(mem.join("notes.md"), "# Tabs\nuse tabs\n").unwrap();
        }
        (dir, projects)
    }

    /// #902: a `memory` entry that is a link to a folder of notes is not entered, and the import says it skipped it.
    #[cfg(unix)]
    #[test]
    fn a_linked_memory_folder_imports_nothing_and_is_reported_as_skipped() {
        let (_dir, projects) = a_linked_and_a_real_memory_folder(false);
        let mut store = BrainStore::memory().unwrap();
        let r = import(&mut store, &projects).unwrap();
        assert_eq!(
            (r.files, r.chunks_added, r.skipped.get("link")),
            (0, 0, Some(&1))
        );
        assert_eq!(store.texts().unwrap(), Vec::<String>::new());
    }

    /// The control: a real `memory` folder beside the linked one still imports.
    #[cfg(unix)]
    #[test]
    fn a_real_memory_folder_beside_a_linked_one_still_imports() {
        let (_dir, projects) = a_linked_and_a_real_memory_folder(true);
        let mut store = BrainStore::memory().unwrap();
        import(&mut store, &projects).unwrap();
        let texts = store.texts().unwrap();
        assert!(texts.contains(&"# Tabs\nuse tabs".to_string()), "{texts:?}");
    }

    #[test]
    fn scrub_counts_only_the_secrets_it_took_out() {
        let key = format!("sk-ant-{}", "a1".repeat(12));
        let (clean, n) = scrub(&format!("use {key} and [redacted] here"));
        assert_eq!(n, 1);
        assert!(!clean.contains(&key));
        assert_eq!(scrub("nothing secret"), ("nothing secret".to_string(), 0));
    }
}
