//! Pure aggregation for end-of-run verification.
//!
//! This module does not select or execute checks. Callers must pass only checks the person has
//! explicitly configured for settle-time execution, and must preserve execution failures as
//! statuses rather than dropping them. In particular, push/merge gates are not settle checks.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Finished,
    Failed,
    Stopped,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Passed,
    Failed,
    TimedOut,
    CouldNotStart,
    OutputLimit,
    NotRun,
}

pub fn status_from_gate_run(run: &crate::control::NewGateRun) -> CheckStatus {
    match run.outcome.as_str() {
        "pass" if run.exit_code == Some(0) => CheckStatus::Passed,
        "timeout" => CheckStatus::TimedOut,
        "error" => CheckStatus::CouldNotStart,
        "fail" if run.output.contains("Stopped after output exceeded") => CheckStatus::OutputLimit,
        "fail" => CheckStatus::Failed,
        _ => CheckStatus::CouldNotStart,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckEvidence {
    pub id: String,
    pub name: String,
    pub status: CheckStatus,
    pub exit_code: Option<i32>,
    /// Stable evidence reference, such as a persisted gate-run id.
    pub evidence_id: Option<String>,
    /// A short, user-facing reason for a not-run/error state.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimVerdict {
    Verified,
    Contradicted,
    Unsupported,
    MissingEvidence,
}

/// Keep what the agent asserted separate from the evidence-backed judgement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimEvidence {
    pub claim: String,
    pub verdict: ClaimVerdict,
    pub evidence_ids: Vec<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOutputEvidence {
    pub text: String,
    pub evidence_ids: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentEvidence {
    pub doc: String,
    pub name: String,
    pub kind: String,
    pub versions: Option<usize>,
    pub bytes: Option<u64>,
    pub verdict: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettleVerdict {
    Verified,
    Failed,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleSummary {
    pub run_status: RunStatus,
    pub verdict: SettleVerdict,
    pub checks: Vec<CheckEvidence>,
    pub claims: Vec<ClaimEvidence>,
    /// Bounded, redacted text emitted by this run. It is informational and never a claim verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_output: Option<RunOutputEvidence>,
    pub documents: Vec<DocumentEvidence>,
    /// Check ids that failed, timed out, could not start, exceeded output limits, or were not run.
    pub unmet_checks: Vec<String>,
    /// Evidence references explicitly requested by the caller but unavailable at settle time.
    pub missing_evidence: Vec<String>,
    /// Whether the run's last edit was checked (the completion gate); absent for a run the gate did not watch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<crate::proof::Completion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedSettleSummary {
    pub thread_id: i64,
    pub run_id: String,
    pub summary: SettleSummary,
    pub created_at: i64,
}

impl SettleSummary {
    /// Aggregate already-collected settle evidence into a run verdict.
    ///
    /// A trusted caller must resolve claim proof and run attribution before calling this method.
    /// This builder requires a proof-judged claim with an explicit nonblank evidence reference,
    /// but does not validate opaque reference contents or their run ownership.
    pub fn build(
        run_status: RunStatus,
        mut checks: Vec<CheckEvidence>,
        mut claims: Vec<ClaimEvidence>,
        mut missing_evidence: Vec<String>,
    ) -> Self {
        for check in &mut checks {
            check.name = crate::proof::redact(&check.name);
            check.detail = check
                .detail
                .take()
                .map(|detail| crate::proof::redact(&detail));
        }
        for claim in &mut claims {
            claim.claim = crate::proof::redact(&claim.claim);
            claim.detail = claim
                .detail
                .take()
                .map(|detail| crate::proof::redact(&detail));
            if claim.verdict == ClaimVerdict::Verified && claim.claim.trim().is_empty() {
                claim.verdict = ClaimVerdict::MissingEvidence;
                claim
                    .detail
                    .get_or_insert_with(|| "Claim text is blank".into());
            } else if claim.verdict == ClaimVerdict::Verified
                && !claim
                    .evidence_ids
                    .iter()
                    .any(|id| has_nonblank_reference(id))
            {
                claim.verdict = ClaimVerdict::MissingEvidence;
                claim.detail.get_or_insert_with(|| {
                    "No nonblank evidence reference was recorded for this claim".into()
                });
            }
        }
        for missing in &mut missing_evidence {
            *missing = crate::proof::redact(missing);
        }
        let unmet_checks = checks
            .iter()
            .filter(|check| {
                check.status != CheckStatus::Passed
                    || !check
                        .evidence_id
                        .as_deref()
                        .is_some_and(has_nonblank_reference)
            })
            .map(|check| check.id.clone())
            .collect::<Vec<_>>();

        let failed = run_status == RunStatus::Failed
            || checks.iter().any(|check| {
                matches!(
                    check.status,
                    CheckStatus::Failed
                        | CheckStatus::TimedOut
                        | CheckStatus::CouldNotStart
                        | CheckStatus::OutputLimit
                )
            })
            || claims
                .iter()
                .any(|claim| claim.verdict == ClaimVerdict::Contradicted);

        let incomplete = run_status != RunStatus::Finished
            || checks.is_empty()
            || !missing_evidence.is_empty()
            || checks
                .iter()
                .any(|check| {
                    check.status != CheckStatus::Passed
                        || !check
                            .evidence_id
                            .as_deref()
                            .is_some_and(has_nonblank_reference)
                })
            || claims.iter().any(|claim| {
                matches!(
                    claim.verdict,
                    ClaimVerdict::Unsupported | ClaimVerdict::MissingEvidence
                )
            })
            // A passing settle gate is evidence about that check, not about the run's claims.
            // A trusted caller must resolve attribution and supply the already proof-judged
            // claim and explicit links from this run. This aggregation does not validate opaque
            // evidence ids or their run ownership itself.
            // Documents are descriptive until attributable claim proof is available.
            || !claims
                .iter()
                .any(|claim| {
                    claim.verdict == ClaimVerdict::Verified
                        && !claim.claim.trim().is_empty()
                        && claim.evidence_ids.iter().any(|id| has_nonblank_reference(id))
                });

        let verdict = if failed {
            SettleVerdict::Failed
        } else if incomplete {
            SettleVerdict::Unverified
        } else {
            SettleVerdict::Verified
        };

        Self {
            run_status,
            verdict,
            checks,
            claims,
            run_output: None,
            documents: Vec::new(),
            unmet_checks,
            missing_evidence,
            completion: None,
        }
    }

    pub fn with_documents(mut self, documents: Vec<DocumentEvidence>) -> Self {
        self.documents = documents
            .into_iter()
            .map(|mut document| {
                document.name = crate::proof::redact(&document.name);
                document.kind = crate::proof::redact(&document.kind);
                document.verdict = crate::proof::redact(&document.verdict);
                document
            })
            .collect();
        self
    }

    /// Attach the run's bounded output. It is informational and never changes the verdict, which already requires a
    /// verified claim with evidence ([`run_evidence_from_snapshot`] judges claims against this run's own commands).
    /// The run's completion record: a run that edited after its last check is never Verified, whatever else passed.
    pub fn with_completion(mut self, completion: Option<crate::proof::Completion>) -> Self {
        if completion.as_ref().is_some_and(|c| !c.verified)
            && self.verdict == SettleVerdict::Verified
        {
            self.verdict = SettleVerdict::Unverified;
        }
        self.completion = completion;
        self
    }

    pub fn with_run_output(mut self, run_output: Option<RunOutputEvidence>) -> Self {
        let run_output = run_output.map(|mut output| {
            output.text = crate::proof::keep_output(&output.text);
            output.detail = crate::proof::redact(&output.detail);
            output
        });
        self.run_output = run_output;
        self
    }
}

fn has_nonblank_reference(reference: &str) -> bool {
    !reference.trim().is_empty()
}

pub fn claim_evidence_from_docs(docs: &[crate::proof::DocProof]) -> Vec<ClaimEvidence> {
    let mut claims = Vec::new();
    for doc in docs {
        for claim in &doc.claims {
            let verdict = match claim.verdict {
                crate::proof::Verdict::Verified => ClaimVerdict::Verified,
                crate::proof::Verdict::Contradicted => ClaimVerdict::Contradicted,
                crate::proof::Verdict::Unsupported => ClaimVerdict::Unsupported,
            };
            let item = ClaimEvidence {
                claim: claim.text.clone(),
                verdict,
                evidence_ids: claim.evidence.clone(),
                detail: Some(claim.why.clone()),
            };
            if !claims.contains(&item) {
                claims.push(item);
            }
        }
    }
    claims
}

pub fn document_evidence_from_docs(docs: &[crate::proof::DocProof]) -> Vec<DocumentEvidence> {
    docs.iter()
        .map(|doc| DocumentEvidence {
            doc: doc.doc.clone(),
            name: doc.name.clone(),
            kind: doc.kind.to_string(),
            versions: doc.versions,
            bytes: doc.bytes,
            verdict: doc.roll.verdict.to_string(),
        })
        .collect()
}

/// Project only rows associated with one run into a conservative settlement view. This does not
/// invoke the heuristic proof judge: run text is informational, while artifacts identify the
/// exact stored version that was associated with the run.
pub fn run_evidence_from_snapshot(
    snapshot: &crate::store::RunProofSnapshot,
    run_status: RunStatus,
) -> (
    Vec<ClaimEvidence>,
    Option<RunOutputEvidence>,
    Vec<DocumentEvidence>,
    Vec<String>,
) {
    const MAX_RUN_TEXT_BYTES: usize = 64 * 1024;
    const MAX_RUN_TEXT_MESSAGES: usize = 256;
    let mut run_output = None;
    let mut missing = Vec::new();
    if run_status == RunStatus::Open {
        return (
            Vec::new(),
            None,
            Vec::new(),
            vec!["The run is still open; run evidence is not settled".into()],
        );
    }
    let mut run_text = String::new();
    let mut text_message_ids = Vec::new();
    let mut saw_text = false;
    let mut text_exceeded_limit = false;
    for message in snapshot.messages.iter().filter(|m| m.role == "agent") {
        if message.kind == "text" {
            match crate::json_from_str::<serde_json::Value>(&message.body) {
                Ok(value) if value.get("type").and_then(|v| v.as_str()) == Some("text") => {
                    match value.get("delta").and_then(|v| v.as_str()) {
                        Some(text) if !text.is_empty() => {
                            saw_text = true;
                            if !text_exceeded_limit {
                                let over_bytes =
                                    run_text.len().saturating_add(text.len()) > MAX_RUN_TEXT_BYTES;
                                let over_count = text_message_ids.len() >= MAX_RUN_TEXT_MESSAGES;
                                if over_bytes || over_count {
                                    text_exceeded_limit = true;
                                    run_text.clear();
                                    text_message_ids.clear();
                                } else {
                                    run_text.push_str(text);
                                    text_message_ids.push(format!("message:{}", message.id));
                                }
                            }
                        }
                        _ => missing.push(format!("Run message {} has no text delta", message.id)),
                    }
                }
                _ => missing.push(format!(
                    "Run message {} has malformed text event JSON",
                    message.id
                )),
            }
        } else if crate::json_from_str::<serde_json::Value>(&message.body).is_err() {
            missing.push(format!(
                "Run message {} has malformed {} JSON",
                message.id, message.kind
            ));
        }
    }
    let mut claims = Vec::new();
    if text_exceeded_limit {
        missing.push("Run text exceeded the settlement size limit and was omitted".into());
    } else if !run_text.trim().is_empty() {
        claims = run_claims(snapshot, &run_text);
        run_output = Some(RunOutputEvidence {
            text: crate::proof::keep_output(&run_text),
            evidence_ids: text_message_ids,
            detail: "Run output is informational; only claims backed by this run's own commands are verified"
                .into(),
        });
    }
    if !saw_text {
        missing.push("No run-associated text output was recorded".into());
    }
    for message in snapshot.messages.iter().filter(|m| m.kind == "step") {
        let status = crate::json_from_str::<serde_json::Value>(&message.body)
            .ok()
            .and_then(|value| {
                value
                    .get("status")
                    .and_then(|status| status.as_str())
                    .map(str::to_owned)
            });
        let proof_expected = status.as_deref() != Some("running");
        if proof_expected && !snapshot.proofs.iter().any(|p| p.msg_id == message.id) {
            missing.push(format!(
                "Run step message {} has no associated proof record",
                message.id
            ));
        }
    }
    let documents = snapshot
        .artifacts
        .iter()
        .map(|a| DocumentEvidence {
            doc: format!("artifact:{}", a.id),
            name: if a.title.is_empty() {
                crate::proof::redact(&a.key)
            } else {
                crate::proof::redact(&a.title)
            },
            kind: crate::proof::redact(&a.kind),
            versions: Some(1),
            bytes: Some(a.size.max(0) as u64),
            verdict: format!(
                "Unverified: associated artifact version {} (content may be deduplicated)",
                a.version
            ),
        })
        .collect();
    if snapshot.artifacts.is_empty() {
        missing.push("No artifact version was associated with this run".into());
    }
    for proof in &snapshot.proofs {
        let kind = snapshot
            .messages
            .iter()
            .find(|message| message.id == proof.msg_id && message.kind == "step")
            .and_then(|message| crate::json_from_str::<serde_json::Value>(&message.body).ok())
            .and_then(|event| {
                event
                    .get("kind")
                    .and_then(|kind| kind.as_str())
                    .map(str::to_owned)
            });
        if kind.as_deref() == Some("term") && (proof.exit_code.is_none() || proof.cut) {
            missing.push(format!(
                "Run proof step for message {} is incomplete",
                proof.msg_id
            ));
        }
    }
    (claims, run_output, documents, missing)
}

/// The run's own finished `term` steps joined with their uncut proofs, oldest first; `runs::child_receipt` reads the
/// same records to grade how far a child's result was checked.
pub(crate) fn run_commands(snapshot: &crate::store::RunProofSnapshot) -> Vec<crate::proof::Run> {
    use crate::proof::{At, Run, Tier};
    let steps: Vec<(i64, serde_json::Value)> = snapshot
        .messages
        .iter()
        .filter(|m| m.kind == "step")
        .filter_map(|m| crate::json_from_str(&m.body).ok().map(|v| (m.id, v)))
        .collect();
    let step_kind =
        |v: &serde_json::Value| v.get("kind").and_then(|k| k.as_str()).map(str::to_owned);
    let edits: Vec<i64> = steps
        .iter()
        .filter(|(_, v)| step_kind(v).as_deref() == Some("edit"))
        .map(|(id, _)| *id)
        .collect();
    let (first_edit, last_edit) = (edits.iter().min().copied(), edits.iter().max().copied());
    let mut runs = Vec::new();
    for (id, step) in &steps {
        if step_kind(step).as_deref() != Some("term") {
            continue;
        }
        let Some(command) = step
            .get("target")
            .and_then(|t| t.as_str())
            .filter(|c| !c.trim().is_empty())
        else {
            continue;
        };
        let Some(proof) = snapshot.proofs.iter().find(|p| p.msg_id == *id && !p.cut) else {
            continue;
        };
        let at = match (first_edit, last_edit) {
            (Some(_), Some(last)) if *id > last => At::Head,
            (Some(first), Some(_)) if *id < first => At::Base,
            (None, None) => At::Head,
            _ => At::During,
        };
        runs.push(Run {
            evidence: format!("message:{id}"),
            command: command.to_owned(),
            at,
            tier: Tier::Observed,
            exit_code: proof.exit_code,
            ts: *id,
        });
    }
    crate::sort::by_key(&mut runs, |r| r.ts);
    runs
}

/// The agent's own "tests pass"-style sentences in this run, judged only against the commands this run ran (its step
/// messages with a proof record). Evidence ids are this run's message ids, so another run's command can never back a
/// claim. A command after the run's last edit counts as after the change; before its first edit, as before it.
fn run_claims(snapshot: &crate::store::RunProofSnapshot, run_text: &str) -> Vec<ClaimEvidence> {
    use crate::proof::{At, Claim, ClaimKind, Facts, Verdict};
    let said = crate::proof::said_claims(run_text);
    if said.is_empty() {
        return Vec::new();
    }
    let runs = run_commands(snapshot);
    let mut claims: Vec<Claim> = Vec::new();
    for r in runs
        .iter()
        .filter(|r| r.at == At::Head && crate::proof::is_check(&r.command))
    {
        let seen = claims.iter().any(|c| match &c.kind {
            ClaimKind::Passes { command } => crate::proof::same_command(command, &r.command),
            _ => false,
        });
        if !seen {
            claims.push(Claim {
                id: format!("passes:{}", claims.len()),
                text: format!("{} passes after the last change", r.command),
                kind: ClaimKind::Passes {
                    command: r.command.clone(),
                },
            });
        }
    }
    let checks = claims.len();
    for (need, quote) in said {
        claims.push(Claim {
            id: format!("said:{need:?}"),
            text: format!("The agent said: \u{201c}{quote}\u{201d}"),
            kind: ClaimKind::Said { need, quote },
        });
    }
    let facts = Facts {
        runs,
        ..Facts::default()
    };
    crate::proof::judge_all(&claims, &facts)
        .into_iter()
        .skip(checks)
        .map(|r| ClaimEvidence {
            claim: r.text,
            verdict: match r.verdict {
                Verdict::Verified => ClaimVerdict::Verified,
                Verdict::Contradicted => ClaimVerdict::Contradicted,
                Verdict::Unsupported => ClaimVerdict::Unsupported,
            },
            evidence_ids: r.evidence,
            detail: Some(r.why),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_snapshot_projection_keeps_attribution_and_never_verifies_claims_or_artifacts() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        let text = store
            .add_run_message(
                "run-a",
                thread,
                "agent",
                "text",
                r#"{"type":"text","delta":"Done"}"#,
            )
            .unwrap();
        store
            .add_run_message(
                "run-a",
                thread,
                "agent",
                "text",
                r#"{"type":"text","delta":" "}"#,
            )
            .unwrap();
        store
            .add_run_message(
                "run-a",
                thread,
                "agent",
                "text",
                r#"{"type":"text","delta":"password=sekret"}"#,
            )
            .unwrap();
        let typed = store
            .add_run_message(
                "run-a",
                thread,
                "agent",
                "widget",
                r#"{"type":"widget","kind":"table","data":{"rows":[1]}}"#,
            )
            .unwrap();
        store
            .add_run_message(
                "run-b",
                thread,
                "agent",
                "text",
                r#"{"type":"text","delta":"Other run."}"#,
            )
            .unwrap();
        let artifact_a = store
            .add_run_artifact(
                "run-a",
                thread,
                "report",
                "sk-ant-api03-abcdefghijklmnopqrstuv",
                "report.md",
                "sk-ant-api03-abcdefghijklmnopqrstuv",
                "markdown",
                "same",
            )
            .unwrap();
        store
            .add_run_artifact(
                "run-b",
                thread,
                "report",
                "sk-ant-api03-abcdefghijklmnopqrstuv",
                "report.md",
                "sk-ant-api03-abcdefghijklmnopqrstuv",
                "markdown",
                "same",
            )
            .unwrap();
        store
            .add_artifact(
                thread,
                "legacy",
                "Legacy",
                "legacy.md",
                "text",
                "markdown",
                "not associated",
            )
            .unwrap();
        let snapshot = store.run_proof_snapshot("run-a", thread).unwrap();
        let (claims, run_output, documents, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        // Changed contract (one reply rule): run-a's three text pieces, which its widget ended, are folded into one
        // message when the widget's write sweeps them, as the log carries them. The snapshot holds it and the widget.
        assert_eq!(snapshot.messages.len(), 2);
        assert!(claims.is_empty(), "run prose is not inferred to be a claim");
        assert_eq!(
            run_output.as_ref().unwrap().text,
            "Done password=[redacted]"
        );
        assert_eq!(run_output.as_ref().unwrap().evidence_ids.len(), 1);
        assert_eq!(documents.len(), 1);
        assert!(documents[0].verdict.contains("Unverified"));
        assert!(documents[0].verdict.contains("version 1"));
        assert_eq!(documents[0].doc, format!("artifact:{}", artifact_a.id));
        assert_eq!(documents[0].name, "[redacted]");
        assert_eq!(documents[0].kind, "[redacted]");
        assert!(missing.is_empty());
        let snapshot_b = store.run_proof_snapshot("run-b", thread).unwrap();
        let (_, _, docs_b, _) = run_evidence_from_snapshot(&snapshot_b, RunStatus::Finished);
        assert_eq!(docs_b.len(), 1, "the legacy artifact is excluded");
        assert_eq!(
            docs_b[0].doc,
            format!("artifact:{}", artifact_a.id),
            "both runs reference the exact deduplicated version"
        );
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:1"))],
            claims,
            missing,
        )
        .with_documents(documents)
        .with_run_output(run_output);
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
        assert_ne!(text, typed);
        let failed = SettleSummary::build(
            RunStatus::Failed,
            vec![check(CheckStatus::Failed, Some("gate:2"))],
            Vec::new(),
            Vec::new(),
        )
        .with_run_output(Some(RunOutputEvidence {
            text: "partial output".into(),
            evidence_ids: vec![format!("message:{text}")],
            detail: "Run output is informational; claims remain unverified".into(),
        }));
        assert_eq!(failed.verdict, SettleVerdict::Failed);
    }

    /// A step of `run` with its proof record (exit code), returning the step's message id.
    fn add_step_with_proof(
        store: &crate::Store,
        run: &str,
        thread: i64,
        kind: &str,
        target: &str,
        exit_code: Option<i32>,
    ) -> i64 {
        let body = serde_json::json!({
            "type": "step",
            "kind": kind,
            "label": "Ran",
            "target": target,
            "status": if exit_code.unwrap_or(0) == 0 { "done" } else { "failed" },
        })
        .to_string();
        let id = store
            .add_run_message(run, thread, "agent", "step", &body)
            .unwrap();
        store
            .add_step_proof(&crate::proofdb::StepRecord {
                thread_id: thread,
                msg_id: id,
                doc: String::new(),
                tool_id: None,
                agent: "claude".into(),
                model: "test".into(),
                exit_code,
                output_sha256: None,
                duration_ms: Some(1),
                output: None,
                output_bytes: Some(0),
                cut: false,
            })
            .unwrap();
        id
    }

    fn add_text(store: &crate::Store, run: &str, thread: i64, delta: &str) {
        let body = serde_json::json!({ "type": "text", "delta": delta }).to_string();
        store
            .add_run_message(run, thread, "agent", "text", &body)
            .unwrap();
    }

    fn add_artifact(store: &crate::Store, run: &str, thread: i64) {
        store
            .add_run_artifact(
                run,
                thread,
                "lib",
                "lib.rs",
                "src/lib.rs",
                "code",
                "rust",
                "fn a() {}",
            )
            .unwrap();
    }

    #[test]
    fn a_said_claim_backed_by_this_runs_own_passing_command_verifies_the_run() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        add_step_with_proof(&store, "run", thread, "edit", "src/lib.rs", None);
        add_artifact(&store, "run", thread);
        let test = add_step_with_proof(&store, "run", thread, "term", "cargo test", Some(0));
        add_text(&store, "run", thread, "Fixed it. All tests pass.");
        let snapshot = store.run_proof_snapshot("run", thread).unwrap();
        let (claims, run_output, documents, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(claims.len(), 1, "{claims:?}");
        assert_eq!(claims[0].verdict, ClaimVerdict::Verified);
        assert!(claims[0].claim.contains("All tests pass"));
        assert_eq!(claims[0].evidence_ids, vec![format!("message:{test}")]);
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:1"))],
            claims,
            missing,
        )
        .with_documents(documents)
        .with_run_output(run_output);
        assert_eq!(summary.verdict, SettleVerdict::Verified);
    }

    #[test]
    fn a_said_claim_is_contradicted_by_this_runs_failing_command_and_not_backed_by_another_run() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        // run-a's last test run failed; run-b's passed. run-a says the tests pass.
        add_step_with_proof(&store, "run-a", thread, "edit", "src/lib.rs", None);
        add_artifact(&store, "run-a", thread);
        add_step_with_proof(&store, "run-a", thread, "term", "cargo test", Some(1));
        add_step_with_proof(&store, "run-b", thread, "term", "cargo test", Some(0));
        add_text(&store, "run-a", thread, "All tests pass.");
        let snapshot = store.run_proof_snapshot("run-a", thread).unwrap();
        let (claims, run_output, documents, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert_eq!(claims.len(), 1, "{claims:?}");
        assert_eq!(claims[0].verdict, ClaimVerdict::Contradicted);
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:1"))],
            claims,
            missing,
        )
        .with_documents(documents)
        .with_run_output(run_output);
        assert_eq!(summary.verdict, SettleVerdict::Failed);

        // A run that only says so, with no command of its own, stays unverified even though run-b's test passed.
        add_artifact(&store, "run-c", thread);
        add_text(&store, "run-c", thread, "All tests pass.");
        let snapshot = store.run_proof_snapshot("run-c", thread).unwrap();
        let (claims, run_output, documents, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert_eq!(claims.len(), 1, "{claims:?}");
        assert_eq!(claims[0].verdict, ClaimVerdict::Unsupported);
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:1"))],
            claims,
            missing,
        )
        .with_documents(documents)
        .with_run_output(run_output);
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
    }

    #[test]
    fn malformed_and_missing_step_evidence_is_visible() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        let step = store
            .add_run_message(
                "run",
                thread,
                "agent",
                "step",
                r#"{"type":"step","kind":"term","status":"done"}"#,
            )
            .unwrap();
        let running = store
            .add_run_message(
                "run",
                thread,
                "agent",
                "step",
                r#"{"type":"step","kind":"term","status":"running"}"#,
            )
            .unwrap();
        store
            .add_run_message("run", thread, "agent", "step", "{bad json")
            .unwrap();
        store
            .add_run_message("run", thread, "agent", "text", "{bad json")
            .unwrap();
        let snapshot = store.run_proof_snapshot("run", thread).unwrap();
        let (claims, run_output, _, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert!(claims.is_empty());
        assert!(run_output.is_none());
        assert!(missing
            .iter()
            .any(|m| m.contains(&format!("step message {step}"))
                && m.contains("no associated proof")));
        assert!(!missing
            .iter()
            .any(|m| m.contains(&format!("step message {running}"))));
        assert!(missing
            .iter()
            .any(|m| m.contains("malformed text event JSON")));
        assert!(missing.iter().any(|m| m.contains("malformed step JSON")));
    }

    #[test]
    fn finished_read_edit_and_empty_command_proofs_are_complete() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        let add_finished_step = |kind: &str, exit_code: Option<i32>, output_bytes: Option<u64>| {
            let body = serde_json::json!({
                "type": "step",
                "kind": kind,
                "status": "done",
            })
            .to_string();
            let id = store
                .add_run_message("run", thread, "agent", "step", &body)
                .unwrap();
            store
                .add_step_proof(&crate::proofdb::StepRecord {
                    thread_id: thread,
                    msg_id: id,
                    doc: String::new(),
                    tool_id: None,
                    agent: "claude".into(),
                    model: "test".into(),
                    exit_code,
                    output_sha256: None,
                    duration_ms: Some(1),
                    output: None,
                    output_bytes,
                    cut: false,
                })
                .unwrap();
        };
        add_finished_step("read", None, None);
        add_finished_step("edit", None, None);
        add_finished_step("term", Some(0), Some(0));

        let snapshot = store.run_proof_snapshot("run", thread).unwrap();
        let (_, _, _, missing) = run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert!(!missing
            .iter()
            .any(|m| m.contains("proof step") && m.contains("incomplete")));
        assert!(!missing.iter().any(|m| m.contains("no associated proof")));
    }

    #[test]
    fn joined_text_redacts_split_secrets_and_omits_oversized_output() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        for delta in ["token sk-ant-api03-", "abcdefghijklmnopqrstuv end"] {
            let body = serde_json::json!({ "type": "text", "delta": delta }).to_string();
            store
                .add_run_message("split", thread, "agent", "text", &body)
                .unwrap();
        }
        let snapshot = store.run_proof_snapshot("split", thread).unwrap();
        let (_, run_output, _, _) = run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        let run_output = run_output.unwrap();
        assert!(run_output.text.contains("[redacted]"));
        assert!(!run_output.text.contains("abcdefghijklmnopqrstuv"));

        for (run, delta) in [
            ("large", "x".repeat(40 * 1024)),
            ("large", "y".repeat(30 * 1024)),
        ] {
            let body = serde_json::json!({ "type": "text", "delta": delta }).to_string();
            store
                .add_run_message(run, thread, "agent", "text", &body)
                .unwrap();
        }
        let snapshot = store.run_proof_snapshot("large", thread).unwrap();
        let (_, run_output, _, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Finished);
        assert!(run_output.is_none());
        assert!(missing
            .iter()
            .any(|m| m.contains("exceeded the settlement size limit")));
    }

    #[test]
    fn open_run_has_no_claims_or_documents_even_when_rows_are_associated() {
        let store = crate::Store::memory_db().unwrap();
        let thread = store.create_thread("settle", "claude", None).unwrap();
        store
            .add_run_message(
                "run",
                thread,
                "agent",
                "text",
                r#"{"type":"text","delta":"partial"}"#,
            )
            .unwrap();
        store
            .add_run_artifact(
                "run",
                thread,
                "report",
                "Report",
                "report.md",
                "text",
                "markdown",
                "partial",
            )
            .unwrap();
        let snapshot = store.run_proof_snapshot("run", thread).unwrap();
        let (claims, run_output, documents, missing) =
            run_evidence_from_snapshot(&snapshot, RunStatus::Open);
        assert!(claims.is_empty());
        assert!(run_output.is_none());
        assert!(documents.is_empty());
        assert!(missing.iter().any(|m| m.contains("still open")));
        let summary = SettleSummary::build(RunStatus::Open, vec![], claims, missing)
            .with_documents(documents);
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
    }

    #[test]
    fn run_output_field_is_backward_compatible_and_roundtrips() {
        let legacy = SettleSummary::build(RunStatus::Finished, Vec::new(), Vec::new(), Vec::new());
        let mut old_json = serde_json::to_value(&legacy).unwrap();
        old_json.as_object_mut().unwrap().remove("run_output");
        let decoded: SettleSummary = serde_json::from_value(old_json).unwrap();
        assert_eq!(decoded.run_output, None);

        let current = legacy.with_run_output(Some(RunOutputEvidence {
            text: "finished".into(),
            evidence_ids: vec!["message:7".into()],
            detail: "Run output is informational; claims remain unverified".into(),
        }));
        let encoded = serde_json::to_value(&current).unwrap();
        let decoded: SettleSummary = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, current);
    }

    fn check(status: CheckStatus, evidence_id: Option<&str>) -> CheckEvidence {
        CheckEvidence {
            id: "tests".into(),
            name: "Tests".into(),
            status,
            exit_code: (status == CheckStatus::Passed).then_some(0),
            evidence_id: evidence_id.map(str::to_owned),
            detail: None,
        }
    }

    /// The completion gate's record rides on the summary (stored and sent with `thread://settlement`): a run that edited
    /// after its last check is never Verified, a checked one keeps its verdict, and a summary without one reads as before.
    #[test]
    fn an_unchecked_edit_keeps_the_run_from_verified_and_the_record_round_trips() {
        let verified = || {
            SettleSummary::build(
                RunStatus::Finished,
                vec![check(CheckStatus::Passed, Some("gate:12"))],
                vec![ClaimEvidence {
                    claim: "The build succeeds".into(),
                    verdict: ClaimVerdict::Verified,
                    evidence_ids: vec!["step:m18".into()],
                    detail: None,
                }],
                vec![],
            )
        };
        let mut unchecked = crate::proof::Completion::default();
        for ev in [
            serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": "cargo test", "status": "done" }),
            serde_json::json!({ "type": "step", "kind": "edit", "label": "Edited", "target": "src/a.rs", "status": "done" }),
        ] {
            unchecked.observe(&serde_json::from_value(ev).unwrap());
        }
        assert!(!unchecked.verified);
        let s = verified().with_completion(Some(unchecked.clone()));
        assert_eq!(s.verdict, SettleVerdict::Unverified);
        let text = serde_json::to_value(&s).unwrap();
        assert_eq!(text["completion"]["verified"], false);
        assert_eq!(text["completion"]["last_check"], "cargo test");
        assert_eq!(serde_json::from_value::<SettleSummary>(text).unwrap(), s);
        let checked = crate::proof::Completion {
            last_check: Some("cargo test".into()),
            ..Default::default()
        };
        assert_eq!(
            verified().with_completion(Some(checked)).verdict,
            SettleVerdict::Verified
        );
        let old = serde_json::to_value(verified()).unwrap();
        assert!(old.get("completion").is_none());
        assert_eq!(
            serde_json::from_value::<SettleSummary>(old)
                .unwrap()
                .completion,
            None
        );
    }

    #[test]
    fn no_configured_checks_is_unverified() {
        let summary = SettleSummary::build(RunStatus::Finished, vec![], vec![], vec![]);
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
        assert!(summary.unmet_checks.is_empty());
    }

    #[test]
    fn pass_with_evidence_verifies_but_failure_and_timeout_fail() {
        let passed = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![ClaimEvidence {
                claim: "The build succeeds".into(),
                verdict: ClaimVerdict::Verified,
                evidence_ids: vec!["step:m18".into()],
                detail: None,
            }],
            vec![],
        );
        assert_eq!(passed.verdict, SettleVerdict::Verified);

        for status in [CheckStatus::Failed, CheckStatus::TimedOut] {
            let failed = SettleSummary::build(
                RunStatus::Finished,
                vec![check(status, Some("gate:12"))],
                vec![],
                vec![],
            );
            assert_eq!(failed.verdict, SettleVerdict::Failed, "{status:?}");
            assert_eq!(failed.unmet_checks, ["tests"]);
        }
    }

    #[test]
    fn gates_and_documents_without_attributable_claims_do_not_verify_the_run() {
        let no_claims = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![],
            vec![],
        );
        assert_eq!(no_claims.verdict, SettleVerdict::Unverified);

        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![],
            vec![],
        )
        .with_documents(vec![DocumentEvidence {
            doc: "release-notes".into(),
            name: "Release notes".into(),
            kind: "markdown".into(),
            versions: Some(1),
            bytes: Some(100),
            verdict: "supported".into(),
        }]);

        assert_eq!(summary.verdict, SettleVerdict::Unverified);
        assert_eq!(summary.documents.len(), 1);
    }

    #[test]
    fn absent_evidence_and_unmatched_claims_cannot_be_promoted_to_pass() {
        let no_evidence = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, None)],
            vec![],
            vec!["artifact:release-notes".into()],
        );
        assert_eq!(no_evidence.verdict, SettleVerdict::Unverified);
        assert_eq!(no_evidence.unmet_checks, ["tests"]);

        let claim = ClaimEvidence {
            claim: "All tests pass".into(),
            verdict: ClaimVerdict::Unsupported,
            evidence_ids: vec![],
            detail: Some("No matching test command was observed".into()),
        };
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![claim.clone()],
            vec![],
        );
        assert_eq!(summary.verdict, SettleVerdict::Unverified);
        assert_eq!(summary.claims[0].claim, "All tests pass");
        assert_eq!(summary.claims[0].verdict, ClaimVerdict::Unsupported);

        // A reference alone cannot promote unsupported (including foreign) proof.
        let foreign = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![ClaimEvidence {
                claim: "The build succeeds".into(),
                verdict: ClaimVerdict::Unsupported,
                evidence_ids: vec!["step:from-another-run".into()],
                detail: Some("The evidence is not attributable to this run".into()),
            }],
            vec![],
        );
        assert_eq!(foreign.verdict, SettleVerdict::Unverified);

        let unsupported_verified = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![ClaimEvidence {
                claim: "The build succeeds".into(),
                verdict: ClaimVerdict::Verified,
                evidence_ids: vec![],
                detail: None,
            }],
            vec![],
        );
        assert_eq!(unsupported_verified.verdict, SettleVerdict::Unverified);
        assert_eq!(
            unsupported_verified.claims[0].verdict,
            ClaimVerdict::MissingEvidence
        );

        let blank_reference = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![ClaimEvidence {
                claim: "The build succeeds".into(),
                verdict: ClaimVerdict::Verified,
                evidence_ids: vec!["   ".into(), "\t".into()],
                detail: None,
            }],
            vec![],
        );
        assert_eq!(blank_reference.verdict, SettleVerdict::Unverified);
        assert_eq!(
            blank_reference.claims[0].verdict,
            ClaimVerdict::MissingEvidence
        );

        let blank_claim = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![
                ClaimEvidence {
                    claim: "  ".into(),
                    verdict: ClaimVerdict::Verified,
                    evidence_ids: vec!["step:m18".into()],
                    detail: None,
                },
                ClaimEvidence {
                    claim: "The tests pass".into(),
                    verdict: ClaimVerdict::Verified,
                    evidence_ids: vec!["step:m19".into()],
                    detail: None,
                },
            ],
            vec![],
        );
        assert_eq!(blank_claim.verdict, SettleVerdict::Unverified);
        assert_eq!(blank_claim.claims[0].verdict, ClaimVerdict::MissingEvidence);
    }

    #[test]
    fn blank_check_references_are_unmet_and_keep_the_summary_unverified() {
        for reference in ["", " \t"] {
            let summary = SettleSummary::build(
                RunStatus::Finished,
                vec![check(CheckStatus::Passed, Some(reference))],
                vec![ClaimEvidence {
                    claim: "The build succeeds".into(),
                    verdict: ClaimVerdict::Verified,
                    evidence_ids: vec!["step:m18".into()],
                    detail: None,
                }],
                vec![],
            );

            assert_eq!(summary.verdict, SettleVerdict::Unverified, "{reference:?}");
            assert_eq!(summary.unmet_checks, ["tests"], "{reference:?}");
        }
    }

    #[test]
    fn contradicted_claim_fails_even_when_check_passes() {
        let claim = ClaimEvidence {
            claim: "The build succeeds".into(),
            verdict: ClaimVerdict::Contradicted,
            evidence_ids: vec!["step:m18".into()],
            detail: None,
        };
        let summary = SettleSummary::build(
            RunStatus::Finished,
            vec![check(CheckStatus::Passed, Some("gate:12"))],
            vec![claim],
            vec![],
        );
        assert_eq!(summary.verdict, SettleVerdict::Failed);
    }

    #[test]
    fn stopped_and_open_runs_are_unverified_and_unrun_checks_are_visible() {
        for status in [RunStatus::Stopped, RunStatus::Open] {
            let summary = SettleSummary::build(
                status,
                vec![check(CheckStatus::NotRun, None)],
                vec![],
                vec![],
            );
            assert_eq!(summary.run_status, status);
            assert_eq!(summary.verdict, SettleVerdict::Unverified);
            assert_eq!(summary.unmet_checks, ["tests"]);
        }
    }

    #[test]
    fn failed_run_is_reported_as_failed_even_if_no_check_started() {
        let summary = SettleSummary::build(
            RunStatus::Failed,
            vec![check(CheckStatus::NotRun, None)],
            vec![],
            vec![],
        );
        assert_eq!(summary.run_status, RunStatus::Failed);
        assert_eq!(summary.verdict, SettleVerdict::Failed);
        assert_eq!(summary.unmet_checks, ["tests"]);
    }
}
