//! JSON adapter for trusted local snapshots. See docs/CORE-API.md.
use seq_shell::parallax::{Reply, Request};
use std::{io, process::ExitCode};

fn main() -> io::Result<ExitCode> {
    let request: Request = serde_json::from_reader(io::stdin().lock())?;
    let reply = request.run()?;
    serde_json::to_writer(io::stdout().lock(), &reply)?;
    Ok(if matches!(reply, Reply::Passed(false)) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
