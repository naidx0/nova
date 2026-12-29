//! Private host for window/tests/returning.py. Only the driver under test is available.
use nova_agents::{Acp, Agent, Claude, Codex, Omp};
use std::{path::PathBuf, sync::Arc};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let folder = PathBuf::from(args.next().expect("test folder"));
    let program = nova_model::files::real(args.next().expect("fake driver program")).map_err(|e| e.to_string())?;
    let agent: Arc<dyn Agent> = match program.file_stem().and_then(|s| s.to_str()) {
        Some("fake-codex") => Arc::new(Codex { program, home: None }),
        Some("fake-claude") => Arc::new(Claude::new(program)),
        Some("fake-omp") => Arc::new(Omp { program }),
        Some("fake-acp") => {
            Arc::new(Acp { name: "sample".into(), label: "Sample".into(), program, args: vec![], held: None })
        }
        _ => return Err("Expected a nova-agents fake".into()),
    };
    nova_host::run(nova_host::Options {
        folder,
        name: "Test".into(),
        agents: vec![agent],
        limits: Default::default(),
        tools: None,
        outside: vec![],
        keys: None,
    })
    .await
}
