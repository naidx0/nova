//! Token totals of one run, summed from the CLI's own logs of only that run's sessions: the Claude transcripts of one
//! project slug folder, or the Codex rollouts whose `session_meta.cwd` is the run's folder, from the run's start on.
//! Delegated helpers that ran in the same folder are part of the run and count. An unknown model leaves the price
//! `None` (unpriced), never $0.
use crate::{LogRoot, Result, Usage};
use serde::{Deserialize, Serialize};

/// What one run cost in tokens and, when every model is priced, in API-equivalent dollars.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RunTokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Model calls counted.
    pub requests: usize,
    /// Calls on a model the price snapshot does not know. When this is not zero, `usd` is `None`.
    pub unpriced: usize,
    /// The sum of every call's API-equivalent price; `None` when nothing was counted or a call is unpriced.
    pub usd: Option<f64>,
}

impl RunTokens {
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

/// Which sessions of a log root are one run's.
#[derive(Debug, Clone)]
pub struct RunFilter<'a> {
    /// Claude: the project slug folder under `projects/`. Codex: the working folder `session_meta.cwd` records.
    pub project: &'a str,
    /// Epoch ms the run started; rows from before it belong to an earlier session in the same folder.
    pub since: i64,
}

/// One folder written two ways is the same folder: `\\?\` prefix, slash direction, a trailing separator, and on
/// Windows letter case do not tell them apart.
pub fn same_folder(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        let s = s.strip_prefix("\\\\?\\").unwrap_or(s).replace('\\', "/");
        let s = s.trim_end_matches('/');
        if cfg!(windows) {
            s.to_ascii_lowercase()
        } else {
            s.to_string()
        }
    }
    norm(a) == norm(b)
}

/// Sum the usage of `root` that belongs to the run `filter` describes. Every row read lands in a fresh in-memory
/// database first, so the dedupe rules of a full scan apply (a Claude message logged twice counts once).
pub fn run_tokens(root: &LogRoot, filter: &RunFilter) -> Result<RunTokens> {
    let usage = Usage::memory(jiff::tz::TimeZone::UTC)?;
    // Claude keeps one folder per project: read only that one, never the account's other projects.
    let scoped = if root.provider == "claude" {
        LogRoot {
            provider: root.provider.clone(),
            account_id: root.account_id.clone(),
            dir: root.dir.join(filter.project),
        }
    } else {
        root.clone()
    };
    usage.scan(&scoped)?;
    let mut t = RunTokens::default();
    let mut usd = 0.0;
    for e in usage.events(filter.since, None)? {
        let mine = if root.provider == "claude" {
            e.project == filter.project
        } else {
            same_folder(&e.project, filter.project)
        };
        if !mine {
            continue;
        }
        t.input += e.input;
        t.output += e.output;
        t.cache_read += e.cache_read;
        t.cache_write += e.cache_write;
        t.requests += 1;
        match e.cost_usd {
            Some(c) => usd += c,
            None => t.unpriced += 1,
        }
    }
    t.usd = (t.requests > 0 && t.unpriced == 0).then_some(usd);
    Ok(t)
}
