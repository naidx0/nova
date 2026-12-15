//! Differential execution over explicit, non-secret snapshots. The caller owns execution.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io, thread,
};

pub type Map = BTreeMap<String, String>;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spec {
    pub argv: Vec<String>,
    pub env: Map,
    pub config: Map,
    pub files: Map,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Capture {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_ms: u128,
}

impl Capture {
    pub fn matches(&self, other: &Self) -> bool {
        self.code.is_some()
            && self.code == other.code
            && self.stdout == other.stdout
            && self.stderr == other.stderr
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Delta {
    Env(String),
    Config(String),
    File(String),
    Command,
}

/// Extract only changed text. Resolve both refs once so a moving branch cannot mix snapshots.
pub fn git_specs(
    repo: &std::path::Path,
    working_rev: &str,
    broken_rev: &str,
    check_argv: &[String],
) -> io::Result<(Spec, Spec)> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let git = |args: &[&str]| {
        let out =
            crate::worktree::git_with(repo, args, std::time::Duration::from_secs(10), &[], LIMIT)
                .map_err(io::Error::other)?;
        if !out.success() {
            return Err(io::Error::other(format!(
                "git {} failed or exceeded 8 MiB",
                args[0]
            )));
        }
        Ok(out.stdout)
    };
    let resolve = |rev: &str| {
        let bytes = git(&[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{rev}^{{commit}}"),
        ])?;
        String::from_utf8(bytes)
            .map(|s| s.trim().to_owned())
            .map_err(io::Error::other)
    };
    let (working, broken) = (resolve(working_rev)?, resolve(broken_rev)?);
    let snapshot = |from: &str, to: &str| -> io::Result<Spec> {
        // Listing additions and modifications in each direction distinguishes a deletion
        // from a failed blob read. A rename becomes one removal and one addition.
        let names = git(&[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "--diff-filter=AM",
            from,
            to,
            "--",
        ])?;
        let mut spec = Spec {
            argv: check_argv.to_vec(),
            ..Spec::default()
        };
        let mut remaining = LIMIT;
        for name in names.split(|&b| b == 0).filter(|n| !n.is_empty()) {
            let path = std::str::from_utf8(name).map_err(io::Error::other)?;
            let bytes = git(&["show", "--no-textconv", &format!("{to}:{path}")])?;
            if bytes.contains(&0) {
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            remaining = remaining
                .checked_sub(text.len())
                .ok_or_else(|| io::Error::other("snapshot exceeds 8 MiB"))?;
            spec.files.insert(path.into(), text);
        }
        Ok(spec)
    };
    Ok((snapshot(&broken, &working)?, snapshot(&working, &broken)?))
}

pub fn compare(a: &Spec, b: &Spec) -> Vec<Delta> {
    let mut changes = Vec::new();
    for (left, right, kind) in [
        (&a.env, &b.env, Delta::Env as fn(String) -> Delta),
        (&a.config, &b.config, Delta::Config),
        (&a.files, &b.files, Delta::File),
    ] {
        for key in left.keys().chain(right.keys()).collect::<BTreeSet<_>>() {
            if left.get(key) != right.get(key) {
                changes.push(kind(key.clone()));
            }
        }
    }
    if a.argv != b.argv {
        changes.push(Delta::Command);
    }
    changes
}

pub fn substitute(base: &Spec, source: &Spec, changes: &[Delta]) -> Spec {
    let mut result = base.clone();
    for change in changes {
        let (dst, src, key) = match change {
            Delta::Env(k) => (&mut result.env, &source.env, k),
            Delta::Config(k) => (&mut result.config, &source.config, k),
            Delta::File(k) => (&mut result.files, &source.files, k),
            Delta::Command => {
                result.argv.clone_from(&source.argv);
                continue;
            }
        };
        if let Some(value) = src.get(key) {
            dst.insert(key.clone(), value.clone());
        } else {
            dst.remove(key);
        }
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Verdict {
    ConfirmedCause,
    ObservedDifference,
    Inconclusive,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Regression {
    pub spec: Spec,
    pub expected_code: i32,
}

/// One-based span after aligning the common prefix and suffix.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct LineChange {
    pub first: usize,
    pub working_lines: usize,
    pub broken_lines: usize,
}

fn align(a: &str, b: &str) -> Option<LineChange> {
    if a == b {
        return None;
    }
    let a: Vec<_> = a.split_inclusive('\n').collect();
    let b: Vec<_> = b.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    Some(LineChange {
        first: prefix + 1,
        working_lines: a.len() - prefix - suffix,
        broken_lines: b.len() - prefix - suffix,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Brief {
    pub stdout_change: Option<LineChange>,
    pub stderr_change: Option<LineChange>,
    pub working: Capture,
    pub broken: Capture,
    pub findings: Vec<(Delta, Verdict)>,
    pub verdict: Verdict,
    /// A joint intervention. Members need not suffice individually.
    pub cause: Vec<Delta>,
    pub repair: Option<Spec>,
    pub probe: Regression,
    pub runs: usize,
}

type Runner<'a> = dyn Fn(&Spec) -> io::Result<Capture> + Sync + 'a;

fn pair(run: &Runner<'_>, first: &Spec, second: &Spec) -> io::Result<(Capture, Capture)> {
    thread::scope(|scope| {
        let task = scope.spawn(|| run(first));
        let other = run(second);
        Ok((
            task.join()
                .map_err(|_| io::Error::other("capture panicked"))??,
            other?,
        ))
    })
}

/// Budget counts individual captures, including repeats. Reduce passing subsets, then
/// try complements down to single deletions for interactions spanning partitions.
pub fn isolate(
    w: &Spec,
    b: &Spec,
    budget: usize,
    run: impl Fn(&Spec) -> io::Result<Capture> + Sync,
) -> io::Result<Brief> {
    if budget < 2 {
        return Err(io::Error::other("need two baseline captures"));
    }
    let (working, broken) = pair(&run, w, b)?;
    let mut current = compare(w, b);
    let mut brief = Brief {
        stdout_change: align(&working.stdout, &broken.stdout),
        stderr_change: align(&working.stderr, &broken.stderr),
        working,
        broken,
        findings: current
            .iter()
            .cloned()
            .map(|d| (d, Verdict::Inconclusive))
            .collect(),
        verdict: Verdict::Inconclusive,
        cause: vec![],
        repair: None,
        probe: Regression {
            spec: b.clone(),
            expected_code: 0,
        },
        runs: 2,
    };
    if budget < 4
        || current.is_empty()
        || brief.working.code != Some(0)
        || !matches!(brief.broken.code, Some(1..))
    {
        return Ok(brief);
    }
    let (good, bad) = pair(&run, w, b)?;
    brief.runs += 2;
    if !good.matches(&brief.working) || !bad.matches(&brief.broken) {
        return Ok(brief);
    }

    let mut granularity = 2;
    'reduce: while current.len() > 1 {
        let width = current.len().div_ceil(granularity);
        let chunks = current.chunks(width);
        let subsets = chunks.clone().map(<[Delta]>::to_vec);
        let complements = chunks.filter(|_| granularity > 2).map(|removed| {
            current
                .iter()
                .filter(|d| !removed.contains(d))
                .cloned()
                .collect()
        });
        let mut trials = subsets.chain(complements);
        while let Some(left) = trials.next() {
            let right = trials.next();
            let cost = if right.is_some() { 2 } else { 1 };
            if brief.runs + cost > budget {
                return Ok(brief);
            }
            let a = substitute(b, w, &left);
            let (first, second) = if let Some(ref other) = right {
                let (x, y) = pair(&run, &a, &substitute(b, w, other))?;
                (x, Some(y))
            } else {
                (run(&a)?, None)
            };
            brief.runs += cost;
            for (set, out) in std::iter::once((left, first)).chain(right.zip(second)) {
                if out.code.is_none() {
                    return Ok(brief);
                }
                if out.code == Some(0) {
                    current = set;
                    granularity = 2;
                    continue 'reduce;
                }
                if set.len() == 1 && out.code == bad.code {
                    for (delta, status) in &mut brief.findings {
                        if delta == &set[0] {
                            *status = Verdict::ObservedDifference;
                        }
                    }
                }
            }
        }
        if granularity == current.len() {
            break;
        }
        granularity = (granularity * 2).min(current.len());
    }
    if brief.runs + 4 > budget {
        return Ok(brief);
    }
    let fixed = substitute(b, w, &current);
    let regressed = substitute(w, b, &current);
    let (pass, fail) = pair(&run, &fixed, &regressed)?;
    let (again, repeat) = pair(&run, &fixed, &regressed)?;
    brief.runs += 4;
    if pass.matches(&good) && fail.matches(&bad) && pass.matches(&again) && fail.matches(&repeat) {
        brief.verdict = Verdict::ConfirmedCause;
        for (delta, status) in &mut brief.findings {
            if current.contains(delta) {
                *status = Verdict::ConfirmedCause;
            }
        }
        brief.cause = current;
        brief.repair = Some(fixed);
    }
    Ok(brief)
}

#[cfg(test)]
mod tests {
    use crate::parallax::*;
    fn sample(code: i32) -> Capture {
        Capture {
            code: Some(code),
            ..Default::default()
        }
    }
    #[test]
    fn isolates_interaction_and_refuses_partial_evidence() {
        let b = Spec::default();
        let mut w = b.clone();
        for k in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            w.env.insert(k.into(), "1".into());
        }
        let run = |s: &Spec| {
            Ok(sample(i32::from(
                !(s.env.contains_key("b") && s.env.contains_key("f")),
            )))
        };
        let r = isolate(&w, &b, 100, run).unwrap();
        assert_eq!(
            r.cause,
            vec![Delta::Env("b".into()), Delta::Env("f".into())]
        );
        assert_eq!(r.verdict, Verdict::ConfirmedCause);
        assert_eq!(
            isolate(&w, &b, 4, run).unwrap().verdict,
            Verdict::Inconclusive
        );
        assert!(isolate(&w, &b, 100, |_| Ok(sample(1)))
            .unwrap()
            .cause
            .is_empty());
    }
    #[test]
    fn unstable_baseline_never_confirms() {
        use std::sync::atomic::{AtomicI32, Ordering};
        let count = AtomicI32::new(0);
        let mut w = Spec::default();
        w.config.insert("mode".into(), "on".into());
        let r = isolate(&w, &Spec::default(), 20, |s| {
            Ok(sample(if s.config.is_empty() {
                1
            } else {
                count.fetch_add(1, Ordering::Relaxed)
            }))
        })
        .unwrap();
        assert_eq!(r.verdict, Verdict::Inconclusive);
        assert!(r.cause.is_empty());
    }

    #[test]
    fn unrelated_reverse_failure_is_not_confirmation() {
        let mut w = Spec::default();
        w.env.insert("cause".into(), "1".into());
        w.env.insert("noise".into(), "1".into());
        let r = isolate(&w, &Spec::default(), 32, |s| {
            let mut out = sample(i32::from(!s.env.contains_key("cause")));
            if out.code == Some(1) && s.env.contains_key("noise") {
                out.stderr = "another failure".into();
            }
            Ok(out)
        })
        .unwrap();
        assert_eq!(r.verdict, Verdict::Inconclusive);
    }

    #[test]
    fn aligns_insertions_and_reports_tested_noise() {
        let mut w = Spec::default();
        w.env.insert("a".into(), "noise".into());
        w.env.insert("b".into(), "fix".into());
        let r = isolate(&w, &Spec::default(), 32, |s| {
            let mut out = sample(i32::from(!s.env.contains_key("b")));
            out.stdout = if out.code == Some(0) {
                "start\nend"
            } else {
                "start\nerror\nend"
            }
            .into();
            Ok(out)
        })
        .unwrap();
        assert_eq!(
            r.stdout_change,
            Some(LineChange {
                first: 2,
                working_lines: 0,
                broken_lines: 1
            })
        );
        assert_eq!(r.findings[0].1, Verdict::ObservedDifference);
        assert_eq!(r.findings[1].1, Verdict::ConfirmedCause);
    }
}
