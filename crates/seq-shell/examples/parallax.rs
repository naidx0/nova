//! JSON adapter for trusted local snapshots. See docs/CORE-API.md.
use seq_shell::{witness::*, Api};
use sequence_core::parallax::{Regression, Spec};
use serde::Deserialize;
use serde_json::Value;
use std::{io, path::PathBuf, process::ExitCode};

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Compare {
        working: Spec,
        broken: Spec,
        budget: usize,
    },
    Git {
        repo: PathBuf,
        working_rev: String,
        broken_rev: String,
        check_argv: Vec<String>,
        budget: usize,
    },
    Replay(Regression),
    Distinguish {
        cases: Vec<(u64, Value, Value, Value)>,
    },
    Choose {
        witness: Witness<Value, Value>,
        choice: Choice,
        when: When,
        preserve: Preserve,
        within_ms: WithinMs,
    },
    Verify {
        probe: Probe<Value, Value>,
        out: Value,
        before: State,
        after: State,
        elapsed_ms: u64,
    },
}

fn write(value: impl serde::Serialize) -> io::Result<ExitCode> {
    serde_json::to_writer(io::stdout().lock(), &value)?;
    Ok(ExitCode::SUCCESS)
}

fn verdict(passed: bool) -> io::Result<ExitCode> {
    println!("{passed}");
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> io::Result<ExitCode> {
    match serde_json::from_reader(io::stdin().lock())? {
        Request::Compare {
            working,
            broken,
            budget,
        } => write(Api::parallax_investigate(&working, &broken, budget)?),
        Request::Git {
            repo,
            working_rev,
            broken_rev,
            check_argv,
            budget,
        } => write(Api::parallax_investigate_git(
            &repo,
            &working_rev,
            &broken_rev,
            &check_argv,
            budget,
        )?),
        Request::Replay(probe) => verdict(Api::parallax_replay(&probe)?),
        Request::Distinguish { cases } => write(Api::witness_distinguish(cases)),
        Request::Choose {
            witness,
            choice,
            when,
            preserve,
            within_ms,
        } => write(Api::witness_choose(
            witness, choice, when, preserve, within_ms,
        )),
        Request::Verify {
            probe,
            out,
            before,
            after,
            elapsed_ms,
        } => verdict(Api::witness_verify(
            &probe,
            &out,
            &before,
            &after,
            elapsed_ms.into(),
        )),
    }
}
