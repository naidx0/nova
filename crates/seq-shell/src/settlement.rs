//! End-of-turn settle checks. Only explicitly opted-in gates are executed here; push/merge trigger
//! gates remain unrelated unless `run_on_settle` is set by the person.

use sequence_core::control::Gate;
use sequence_core::settle::{
    CheckEvidence, CheckStatus, ClaimEvidence, DocumentEvidence, RunStatus, SettleSummary,
};
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;

/// Each finished run's completion record (the turn guard's `Host::completed`), until its settle summary takes it.
static COMPLETED: std::sync::LazyLock<
    Mutex<std::collections::HashMap<String, sequence_core::proof::Completion>>,
> = std::sync::LazyLock::new(Mutex::default);

/// Keep a finished run's completion record for its settle summary ([`settle`]).
pub fn completed(run_id: &str, record: &sequence_core::proof::Completion) {
    COMPLETED
        .lock()
        .unwrap()
        .insert(run_id.to_string(), record.clone());
}

const MAX_SETTLE_CHECKS: usize = sequence_core::control::MAX_SETTLE_CHECKS;
const MAX_SETTLE_TIMEOUT_SECS: u32 = sequence_core::control::MAX_SETTLE_TIMEOUT_SECS;

#[derive(Debug, Clone, serde::Serialize)]
pub struct SettlementNotice {
    pub thread_id: i64,
    pub run_id: String,
    pub summary: SettleSummary,
    pub persisted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistence_error: Option<String>,
    /// A chat turn whose reply ends with the app rule's `App:` line: that line's local URL
    /// (`seq_providers::brief::app_url`), what the preview pane opens. Absent for every other turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_url: Option<String>,
}

fn status(run_status: &seq_providers::failover::Outcome) -> RunStatus {
    match run_status {
        seq_providers::failover::Outcome::Finished => RunStatus::Finished,
        seq_providers::failover::Outcome::Stopped => RunStatus::Stopped,
        seq_providers::failover::Outcome::Failed(_)
        | seq_providers::failover::Outcome::Limit(_) => RunStatus::Failed,
    }
}

fn not_run(gate: &Gate, detail: &str) -> CheckEvidence {
    CheckEvidence {
        id: gate.id.clone(),
        name: gate.name.clone(),
        status: CheckStatus::NotRun,
        exit_code: None,
        evidence_id: None,
        detail: Some(detail.to_string()),
    }
}

fn claims_and_documents(
    store: &Arc<Mutex<Store>>,
    thread_id: i64,
    run_id: &str,
    run_status: RunStatus,
) -> (
    Vec<ClaimEvidence>,
    Option<sequence_core::settle::RunOutputEvidence>,
    Vec<DocumentEvidence>,
    Vec<String>,
) {
    if run_status == RunStatus::Open {
        return (
            Vec::new(),
            None,
            Vec::new(),
            vec!["The run is still open; run evidence is not settled".into()],
        );
    }
    match store.lock().unwrap().run_proof_snapshot(run_id, thread_id) {
        Ok(snapshot) => sequence_core::settle::run_evidence_from_snapshot(&snapshot, run_status),
        Err(error) => (
            Vec::new(),
            None,
            Vec::new(),
            vec![format!("Run evidence could not be read: {error}")],
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    store: &Arc<Mutex<Store>>,
    thread_id: i64,
    run_id: &str,
    run_status: RunStatus,
    checks: Vec<CheckEvidence>,
    claims: Vec<ClaimEvidence>,
    run_output: Option<sequence_core::settle::RunOutputEvidence>,
    documents: Vec<DocumentEvidence>,
    mut missing_evidence: Vec<String>,
) -> SettlementNotice {
    let completion = COMPLETED.lock().unwrap().remove(run_id);
    let mut summary = SettleSummary::build(run_status, checks, claims, missing_evidence.clone())
        .with_documents(documents)
        .with_run_output(run_output)
        .with_completion(completion.clone());
    let persisted = match store
        .lock()
        .unwrap()
        .record_settle_summary(thread_id, run_id, &summary)
    {
        Ok(_) => true,
        Err(error) => {
            missing_evidence.push(format!("Settle summary could not be saved: {error}"));
            summary = SettleSummary::build(
                summary.run_status,
                summary.checks.clone(),
                summary.claims.clone(),
                missing_evidence,
            )
            .with_documents(summary.documents.clone())
            .with_run_output(summary.run_output.clone())
            .with_completion(completion);
            false
        }
    };
    let persistence_error = (!persisted).then(|| {
        summary
            .missing_evidence
            .last()
            .cloned()
            .unwrap_or_else(|| "Settle summary could not be saved".into())
    });
    SettlementNotice {
        thread_id,
        run_id: run_id.to_string(),
        summary,
        persisted,
        persistence_error,
        app_url: None,
    }
}

/// The project whose gates settle reads and whose runs it records: the checkout a side thread's worktree was made from,
/// else the folder the turn ran in. The gate command still runs in that folder.
fn gate_project(store: &Arc<Mutex<Store>>, thread_id: i64, folder: &str) -> String {
    match store.lock().unwrap().thread_worktree(thread_id) {
        Ok(Some((_, repo))) => crate::project_key(Some(repo)),
        _ => crate::project_key(Some(folder.to_string())),
    }
}

/// Run explicitly opted-in checks after all agent events have been pumped to Store. Non-finished
/// runs keep their configured checks as `not_run`; no check is inferred from an agent's prose.
pub async fn settle(
    store: Arc<Mutex<Store>>,
    thread_id: i64,
    run_id: &str,
    project: Option<String>,
    run_outcome: &seq_providers::failover::Outcome,
) -> SettlementNotice {
    let run_status = status(run_outcome);
    let mut checks = Vec::new();
    let mut missing_evidence = Vec::new();
    let project = project.filter(|p| !p.trim().is_empty());
    let project_root = project.as_ref().map(std::fs::canonicalize);
    // The gates belong to the project; the folder the check runs in may be a side thread's worktree.
    let gate_project = project
        .as_ref()
        .map(|folder| gate_project(&store, thread_id, folder));
    let gates = if let Some(project) = &gate_project {
        match store.lock().unwrap().gates(project) {
            Ok(gates) => gates
                .into_iter()
                .filter(|gate| gate.enabled && gate.run_on_settle)
                .collect::<Vec<_>>(),
            Err(error) => {
                missing_evidence.push(format!(
                    "Configured settle checks could not be read: {error}"
                ));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let timeout_budget: u32 = gates.iter().map(|gate| gate.timeout_secs).sum();
    if gates.len() > MAX_SETTLE_CHECKS || timeout_budget > MAX_SETTLE_TIMEOUT_SECS {
        let detail = if gates.len() > MAX_SETTLE_CHECKS {
            format!("Too many settle checks are configured; the maximum is {MAX_SETTLE_CHECKS}")
        } else {
            format!(
                "Settle checks exceed the {MAX_SETTLE_TIMEOUT_SECS} second total timeout budget"
            )
        };
        checks.extend(gates.iter().map(|gate| not_run(gate, &detail)));
        missing_evidence.push(detail);
    } else if run_status != RunStatus::Finished {
        let why = match run_status {
            RunStatus::Stopped => "The run was stopped before checks could run",
            RunStatus::Failed => "The run failed before checks could run",
            RunStatus::Open => "The run is still open",
            RunStatus::Finished => unreachable!(),
        };
        checks.extend(gates.iter().map(|gate| not_run(gate, why)));
    } else if let Some(project) = gate_project {
        let root = match project_root {
            Some(Ok(root)) if root.is_dir() => root,
            Some(Ok(_)) => {
                missing_evidence.push("The active project root is not a directory".into());
                for gate in gates {
                    checks.push(CheckEvidence {
                        id: gate.id,
                        name: gate.name,
                        status: CheckStatus::CouldNotStart,
                        exit_code: None,
                        evidence_id: None,
                        detail: Some("The active project root is not a directory".into()),
                    });
                }
                let (claims, run_output, documents, errors) =
                    claims_and_documents(&store, thread_id, run_id, run_status);
                missing_evidence.extend(errors);
                return finish(
                    &store,
                    thread_id,
                    run_id,
                    run_status,
                    checks,
                    claims,
                    run_output,
                    documents,
                    missing_evidence,
                );
            }
            Some(Err(error)) => {
                let detail = format!("The active project root could not be resolved: {error}");
                missing_evidence.push(detail.clone());
                for gate in gates {
                    checks.push(CheckEvidence {
                        id: gate.id,
                        name: gate.name,
                        status: CheckStatus::CouldNotStart,
                        exit_code: None,
                        evidence_id: None,
                        detail: Some(detail.clone()),
                    });
                }
                let (claims, run_output, documents, errors) =
                    claims_and_documents(&store, thread_id, run_id, run_status);
                missing_evidence.extend(errors);
                return finish(
                    &store,
                    thread_id,
                    run_id,
                    run_status,
                    checks,
                    claims,
                    run_output,
                    documents,
                    missing_evidence,
                );
            }
            None => unreachable!(),
        };
        for gate in gates {
            let dir: PathBuf = root.clone();
            let run_gate = gate.clone();
            let run = crate::rt::spawn_blocking(move || {
                sequence_core::gatehook::run_settle_check(&dir, &run_gate)
            })
            .await;
            let result = match run {
                Ok(Ok(run)) => run,
                Ok(Err(error)) => {
                    checks.push(CheckEvidence {
                        id: gate.id,
                        name: gate.name,
                        status: CheckStatus::CouldNotStart,
                        exit_code: None,
                        evidence_id: None,
                        detail: Some(error),
                    });
                    continue;
                }
                Err(error) => {
                    checks.push(CheckEvidence {
                        id: gate.id,
                        name: gate.name,
                        status: CheckStatus::CouldNotStart,
                        exit_code: None,
                        evidence_id: None,
                        detail: Some(format!("Check worker failed: {error}")),
                    });
                    continue;
                }
            };
            let check_status = sequence_core::settle::status_from_gate_run(&result);
            let evidence_id = match store.lock().unwrap().gate_record_run_with_snapshot(
                &project,
                &result,
                Some((&gate.name, &gate.command)),
            ) {
                Ok(id) => Some(format!("gate:{id}")),
                Err(error) => {
                    missing_evidence
                        .push(format!("{} result could not be stored: {error}", gate.name));
                    None
                }
            };
            checks.push(CheckEvidence {
                id: gate.id,
                name: gate.name,
                status: check_status,
                exit_code: result.exit_code,
                evidence_id,
                detail: (check_status != CheckStatus::Passed).then_some(result.output),
            });
        }
    }

    let (claims, run_output, documents, proof_errors) =
        claims_and_documents(&store, thread_id, run_id, run_status);
    missing_evidence.extend(proof_errors);
    finish(
        &store,
        thread_id,
        run_id,
        run_status,
        checks,
        claims,
        run_output,
        documents,
        missing_evidence,
    )
}

/// A linked-computer result has no verified local project root, so it can be summarized but never
/// runs the owner's project commands. The empty check list intentionally yields `unverified`.
pub fn settle_without_project(
    store: &Arc<Mutex<Store>>,
    thread_id: i64,
    run_id: &str,
    run_status: RunStatus,
) -> SettlementNotice {
    let (claims, run_output, documents, missing_evidence) =
        claims_and_documents(store, thread_id, run_id, run_status);
    finish(
        store,
        thread_id,
        run_id,
        run_status,
        Vec::new(),
        claims,
        run_output,
        documents,
        missing_evidence,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::settle::{CheckEvidence, SettleVerdict};

    #[test]
    fn remote_or_unknown_project_summary_never_runs_local_checks() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = store
            .lock()
            .unwrap()
            .create_thread("remote", "codex", None)
            .unwrap();
        store
            .lock()
            .unwrap()
            .add_artifact(
                thread_id,
                "history",
                "Earlier turn output",
                "",
                "text",
                "text",
                "This artifact is not attributed to the current run.",
            )
            .unwrap();
        let notice = settle_without_project(&store, thread_id, "remote-run", RunStatus::Finished);
        assert!(notice.persisted);
        assert!(notice.summary.checks.is_empty());
        assert!(notice.summary.claims.is_empty());
        assert!(notice.summary.documents.is_empty());
        assert!(notice
            .summary
            .missing_evidence
            .iter()
            .any(|item| item.contains("No artifact version was associated with this run")));
        assert_eq!(notice.summary.verdict, SettleVerdict::Unverified);
        assert_eq!(
            store
                .lock()
                .unwrap()
                .latest_settle_summary(thread_id)
                .unwrap()
                .unwrap()
                .summary,
            notice.summary
        );
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-settle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn settle_gate(command: &str) -> Gate {
        Gate {
            id: String::new(),
            name: "Repo status".into(),
            event: "push".into(),
            branch: "*".into(),
            command: command.into(),
            timeout_secs: 20,
            blocking: true,
            enabled: true,
            run_on_settle: true,
        }
    }

    // Ticket 18: a side thread works in a git worktree, so the folder the turn ran in is not the project the gates were
    // saved for. Settle looks them up under the checkout the worktree was made from and still runs them in the worktree.
    #[test]
    fn a_worktree_side_thread_settles_with_its_projects_gates_run_in_the_worktree() {
        let repo = temp_dir("repo");
        let worktree = temp_dir("worktree");
        let unrelated = temp_dir("unrelated");
        let repo_s = repo.to_string_lossy().into_owned();
        let worktree_s = worktree.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = {
            let s = store.lock().unwrap();
            let id = s.create_thread("side", "claude", None).unwrap();
            s.set_thread_worktree(id, Some((&worktree_s, &repo_s)))
                .unwrap();
            // Passes only where the worktree's own marker file is: it proves where the command ran.
            std::fs::write(worktree.join("marker.txt"), "x").unwrap();
            s.gate_put(&repo_s, &settle_gate("test -f marker.txt"))
                .unwrap();
            // Negative control: a gate of an unrelated folder never runs for this thread.
            s.gate_put(
                &unrelated.to_string_lossy(),
                &Gate {
                    name: "Unrelated".into(),
                    ..settle_gate("exit 0")
                },
            )
            .unwrap();
            id
        };
        let notice = crate::rt::block_on(settle(
            store.clone(),
            thread_id,
            "run-1",
            Some(worktree_s.clone()),
            &seq_providers::failover::Outcome::Finished,
        ));
        let checks: Vec<_> = notice
            .summary
            .checks
            .iter()
            .map(|c| (c.name.as_str(), c.status))
            .collect();
        assert_eq!(checks, vec![("Repo status", CheckStatus::Passed)]);
        // Its result is the project's history, not the worktree folder's.
        let s = store.lock().unwrap();
        assert_eq!(s.gate_runs(&repo_s, 5).unwrap().len(), 1);
        assert!(s.gate_runs(&worktree_s, 5).unwrap().is_empty());
        drop(s);
        for dir in [repo, worktree, unrelated] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_thread_without_a_worktree_still_settles_with_the_gates_of_its_folder() {
        let repo = temp_dir("plain");
        let other = temp_dir("plain-other");
        let repo_s = repo.to_string_lossy().into_owned();
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let thread_id = {
            let s = store.lock().unwrap();
            s.gate_put(&repo_s, &settle_gate("exit 0")).unwrap();
            s.create_thread("lead", "claude", None).unwrap()
        };
        let run = |folder: &PathBuf| {
            crate::rt::block_on(settle(
                store.clone(),
                thread_id,
                "run-2",
                Some(folder.to_string_lossy().into_owned()),
                &seq_providers::failover::Outcome::Finished,
            ))
        };
        assert_eq!(run(&repo).summary.checks.len(), 1);
        assert!(run(&other).summary.checks.is_empty());
        for dir in [repo, other] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn persistence_failure_downgrades_a_passing_summary() {
        let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
        let notice = finish(
            &store,
            999_999,
            "missing-thread-run",
            RunStatus::Finished,
            vec![CheckEvidence {
                id: "gate-1".into(),
                name: "Typecheck".into(),
                status: CheckStatus::Passed,
                exit_code: Some(0),
                evidence_id: Some("gate:1".into()),
                detail: None,
            }],
            Vec::new(),
            None,
            Vec::new(),
            Vec::new(),
        );
        assert!(!notice.persisted);
        assert!(notice.persistence_error.is_some());
        assert_eq!(notice.summary.verdict, SettleVerdict::Unverified);
        assert!(!notice.summary.missing_evidence.is_empty());
    }
}
