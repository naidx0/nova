//! A team check that fails at the end of a turn goes back to the agent as its next turn, at most [`FIX_TURNS`] times
//! in a row. The checks are the project's gates opted in to run at settle (`run_on_settle`); the settlement still
//! records every result. Measured first (docs/evals/RULES-2026-11-19.md): with the rules written down, 20% of runs
//! still broke one, every miss an obligation ("a test with every fix"); with the check fed back after edits, 0%, at
//! the same cost. This is that loop for every agent Nova runs, not only Claude Code's hooks.
use crate::live::Live;
use sequence_core::settle::{CheckStatus, RunStatus, SettleSummary};

/// Fix turns in a row before the checks only report. A person's own turn starts the count again.
pub const FIX_TURNS: u32 = 2;
/// Who the fix turns are from, on the stored prompt and the queue.
pub const WHO: &str = "Team checks";
/// The most bytes of one check's output a fix turn quotes (its tail, where the failure is).
const OUTPUT_MAX: usize = 1500;

pub fn key(tid: i64) -> String {
    format!("thread.check_fix.{tid}")
}

/// The fix turn for a settled turn, or `None`: only a finished run, and only checks the agent can fix (failed or
/// timed out). A check that could not start or was not run is a setup problem for the person, not the agent.
pub fn fix_prompt(s: &SettleSummary) -> Option<String> {
    if s.run_status != RunStatus::Finished {
        return None;
    }
    let failed: Vec<String> = s
        .checks
        .iter()
        .filter(|c| matches!(c.status, CheckStatus::Failed | CheckStatus::TimedOut))
        .map(|c| {
            let how = match (c.status, c.exit_code) {
                (CheckStatus::TimedOut, _) => "timed out".to_string(),
                (_, Some(code)) => format!("exit {code}"),
                _ => "failed".to_string(),
            };
            let out = c.detail.as_deref().unwrap_or("").trim();
            let start = out.len().saturating_sub(OUTPUT_MAX);
            let start = (start..=out.len())
                .find(|i| out.is_char_boundary(*i))
                .unwrap_or(out.len());
            format!("- {} ({how}):\n{}", c.name, &out[start..])
        })
        .collect();
    (!failed.is_empty()).then(|| {
        format!(
            "The team's checks failed after your last turn:\n{}\n\nFix the cause, then run the check again. \
             Do not skip, disable or loosen a check or a test to make it pass.",
            failed.join("\n")
        )
    })
}

/// What one settlement does to the run of fix turns: `(rounds after it, the fix turn to send)`. Clean resets to 0.
pub fn next(rounds: u32, s: &SettleSummary) -> (u32, Option<String>) {
    match fix_prompt(s) {
        None if s.run_status == RunStatus::Finished => (0, None),
        None => (rounds, None),
        Some(_) if rounds >= FIX_TURNS => (rounds, None),
        Some(text) => (rounds + 1, Some(text)),
    }
}

impl Live {
    /// After a turn settles: send the fix turn its failed checks call for, within [`FIX_TURNS`].
    pub fn check_fix(&self, tid: i64, s: &SettleSummary) -> Option<&'static str> {
        let rounds = {
            let st = self.store.lock().unwrap();
            st.kv(&key(tid))
                .ok()
                .flatten()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        };
        let (after, text) = next(rounds, s);
        if after != rounds {
            let _ = self
                .store
                .lock()
                .unwrap()
                .set_kv(&key(tid), &after.to_string());
        }
        text.and_then(|t| self.send_fix_turn(tid, t, WHO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::settle::{CheckEvidence, SettleVerdict};

    fn summary(run: RunStatus, checks: &[(CheckStatus, Option<i32>, &str)]) -> SettleSummary {
        SettleSummary {
            run_status: run,
            verdict: SettleVerdict::Unverified,
            checks: checks
                .iter()
                .enumerate()
                .map(|(i, (status, exit_code, out))| CheckEvidence {
                    id: format!("g{i}"),
                    name: format!("Check {i}"),
                    status: *status,
                    exit_code: *exit_code,
                    evidence_id: None,
                    detail: Some(out.to_string()),
                })
                .collect(),
            claims: vec![],
            run_output: None,
            documents: vec![],
            unmet_checks: vec![],
            missing_evidence: vec![],
            completion: None,
        }
    }

    #[test]
    fn a_failed_or_timed_out_check_of_a_finished_run_becomes_the_fix_turn() {
        let s = summary(
            RunStatus::Finished,
            &[
                (CheckStatus::Passed, Some(0), "ok"),
                (CheckStatus::Failed, Some(1), "src/a.js: no test change"),
                (CheckStatus::TimedOut, None, ""),
            ],
        );
        let text = fix_prompt(&s).unwrap();
        assert!(
            text.contains("- Check 1 (exit 1):\nsrc/a.js: no test change"),
            "{text}"
        );
        assert!(text.contains("- Check 2 (timed out)"), "{text}");
        assert!(!text.contains("Check 0"), "{text}");
        assert!(text.contains("Do not skip, disable or loosen"), "{text}");
    }

    #[test]
    fn nothing_to_fix_when_the_run_did_not_finish_or_the_check_could_not_start() {
        let failed = [(CheckStatus::Failed, Some(1), "x")];
        for run in [RunStatus::Failed, RunStatus::Stopped, RunStatus::Open] {
            assert_eq!(fix_prompt(&summary(run, &failed)), None, "{run:?}");
        }
        let setup = [
            (CheckStatus::CouldNotStart, None, "no such command"),
            (CheckStatus::NotRun, None, ""),
        ];
        assert_eq!(fix_prompt(&summary(RunStatus::Finished, &setup)), None);
    }

    #[test]
    fn the_output_quoted_is_the_tail_and_cut_on_a_character_boundary() {
        let long = format!("{}{}", "é".repeat(2000), "THE END");
        let text = fix_prompt(&summary(
            RunStatus::Finished,
            &[(CheckStatus::Failed, Some(2), &long)],
        ))
        .unwrap();
        assert!(text.contains("THE END"));
        assert!(text.len() < OUTPUT_MAX + 400, "{}", text.len());
    }

    #[test]
    fn fix_turns_stop_at_the_cap_and_a_clean_settle_starts_the_count_again() {
        let red = summary(RunStatus::Finished, &[(CheckStatus::Failed, Some(1), "x")]);
        let green = summary(RunStatus::Finished, &[(CheckStatus::Passed, Some(0), "")]);
        let stopped = summary(RunStatus::Stopped, &[(CheckStatus::Failed, Some(1), "x")]);
        let (r1, t1) = next(0, &red);
        let (r2, t2) = next(r1, &red);
        let (r3, t3) = next(r2, &red);
        assert_eq!(
            (r1, t1.is_some(), r2, t2.is_some(), r3, t3.is_some()),
            (1, true, 2, true, 2, false)
        );
        assert_eq!(next(r3, &green), (0, None));
        // A stopped run neither sends nor resets: the person pressed stop.
        assert_eq!(next(1, &stopped), (1, None));
    }
}
