//! JSON adapter for trusted local snapshots. See docs/CORE-API.md.
use seq_shell::parallax::{investigate, replay};
use sequence_core::parallax::{Regression, Spec};
use serde::Deserialize;
use std::{io, process::ExitCode};

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Compare {
        working: Spec,
        broken: Spec,
        budget: usize,
    },
    Replay(Regression),
}

fn main() -> io::Result<ExitCode> {
    match serde_json::from_reader(io::stdin().lock())? {
        Request::Compare {
            working,
            broken,
            budget,
        } => {
            let brief = investigate(&working, &broken, budget.min(512))?;
            serde_json::to_writer(io::stdout().lock(), &brief)?;
            Ok(ExitCode::SUCCESS)
        }
        Request::Replay(probe) => {
            let passed = replay(&probe)?;
            println!("{passed}");
            Ok(if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
    }
}
