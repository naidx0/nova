//! `beside <seconds> <program> <words>`: runs it as Nova runs an agent, and ends it and all it started.

use nova_agents::process::{self, Process};
use std::{path::Path, time::Duration};

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().and_then(|a| a.parse().ok()).expect("seconds");
    let program = process::find(Path::new(&args.next().expect("a program"))).expect("it is there");
    let args: Vec<String> = args.collect();
    let run = async {
        let _it = Process::start(&program, &args, Path::new("."), &[]).expect("it starts");
        tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
    };
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("threads").block_on(run);
}
