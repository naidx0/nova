//! `seqd usage check`: an audit of the person's real data against what the usage surfaces promise (the usage truth
//! plan). Read-only: `accounts.db`, `usage.db` and `ui-settings.json` are only read, and nothing is created.
//!
//! It is its own reading of the files, not the app's code path, so it can catch what that path gets wrong:
//! - **out of set**: a limit read in the last day for an account that is not in the usage set (no `accounts.db` row,
//!   or its provider turned off in Settings): something probed or scanned it.
//! - **stale**: an account whose newest probe said Ok but whose newest probed reading is older than that probe.
//! - **mixed**: a probed window older than the account's newest probed reading: a probe's answer is the whole set,
//!   so it is left over from an earlier answer (an earlier sign-in).

use std::collections::BTreeSet;
use std::path::Path;

use crate::{LimitVia, ProbeReason, Usage};

/// A reading this old is not shown as a number (the app's `AS_OF_FOR`).
const DAY: i64 = 24 * 3_600_000;
/// Probe and reading times of one answer sit this close (the probe is recorded after its readings are stored).
const SLACK: i64 = 60_000;

/// One account of the usage set and the windows the surfaces may draw for it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckedAccount {
    pub id: String,
    pub provider: String,
    pub label: String,
    /// `label  used%  age` per window, newest reading per window.
    pub windows: Vec<String>,
    pub probe: Option<(ProbeReason, i64)>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Report {
    pub accounts: Vec<CheckedAccount>,
    pub problems: Vec<String>,
}

/// The providers turned off in Settings (`providers.off` in `ui-settings.json`, one per line).
fn providers_off(data: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(data.join("ui-settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["providers.off"].as_str().map(String::from))
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// `(id, provider, label)` of every `accounts.db` row, read only. No file: none.
fn accounts(data: &Path) -> Vec<(String, String, String)> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(db) = rusqlite::Connection::open_with_flags(data.join("accounts.db"), flags) else {
        return vec![];
    };
    db.prepare("SELECT id, provider, label FROM accounts ORDER BY created_at, id")
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default()
}

/// Audits `data` (Nova's data folder) at `now`.
pub fn check(data: &Path, now: i64) -> crate::Result<Report> {
    let off = providers_off(data);
    let set: Vec<(String, String, String)> = accounts(data)
        .into_iter()
        .filter(|(_, p, _)| !off.contains(p))
        .collect();
    let mut r = Report::default();
    let path = data.join("usage.db");
    if !path.exists() {
        return Ok(r);
    }
    let usage = Usage::open_read_only(&path, jiff::tz::TimeZone::UTC)?;
    let all = usage.limits(None, now)?;
    let in_set: BTreeSet<&str> = set.iter().map(|(id, _, _)| id.as_str()).collect();
    let mut out_of_set: BTreeSet<String> = BTreeSet::new();
    for s in all
        .iter()
        .filter(|s| now - s.observed_at <= DAY && !in_set.contains(s.account_id.as_str()))
    {
        out_of_set.insert(format!(
            "out of set: {} {} read {} ago",
            s.provider,
            s.account_id,
            age(now - s.observed_at)
        ));
    }
    r.problems.extend(out_of_set);
    for (id, provider, label) in &set {
        let mine: Vec<_> = all
            .iter()
            .filter(|s| &s.account_id == id && &s.provider == provider)
            .collect();
        let probe = usage.probe_reason(id);
        let probed: Vec<_> = mine
            .iter()
            .filter(|s| s.via == Some(LimitVia::Probe))
            .collect();
        let newest = probed.iter().map(|s| s.observed_at).max();
        if let (Some((ProbeReason::Ok, at)), Some(n)) = (probe, newest) {
            if at - n > SLACK {
                r.problems.push(format!(
                    "stale: {provider} {label}: probe Ok {} ago, newest reading {} ago",
                    age(now - at),
                    age(now - n)
                ));
            }
        }
        if let Some(n) = newest {
            for s in probed.iter().filter(|s| n - s.observed_at > SLACK) {
                r.problems.push(format!(
                    "mixed: {provider} {label}: {} from {} before the newest answer",
                    s.label(),
                    age(n - s.observed_at)
                ));
            }
        }
        r.accounts.push(CheckedAccount {
            id: id.clone(),
            provider: provider.clone(),
            label: label.clone(),
            windows: mine
                .iter()
                .map(|s| {
                    format!(
                        "{}  {:.0}%  {} ago{}",
                        s.label(),
                        s.used_pct,
                        age(now - s.observed_at),
                        if s.source == crate::Source::Estimate {
                            "  (lapsed)"
                        } else {
                            ""
                        }
                    )
                })
                .collect(),
            probe,
        });
    }
    Ok(r)
}

fn age(ms: i64) -> String {
    let m = ms.max(0) / 60_000;
    match m {
        0..=59 => format!("{m}m"),
        60..=2879 => format!("{}h", m / 60),
        _ => format!("{}d", m / 1440),
    }
}
