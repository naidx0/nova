//! A day told as a sequence of user actions. Strip other actions before giving
//! anyone an incident. Setup failures can never stand in for the original fault.
use crate::{Result, clock, repeat, world::Paired};
use std::{collections::BTreeSet, process::ExitCode};

pub fn run(
    args: &[String],
    cases: &[(&str, &str)],
    actions: usize,
    walk: impl Fn(&Paired, u64, &str, &[usize], bool) -> Result<()>,
) -> ExitCode {
    let day = &args[0];
    let case = args.get(2).map_or(cases[0].0, String::as_str);
    let Some(seed) = args.get(1).and_then(|s| s.parse::<u64>().ok()) else {
        eprintln!("expected a seed");
        return ExitCode::from(2);
    };
    if args.len() > 4 || !cases.iter().any(|(name, _)| *name == case) {
        eprintln!(
            "expected nova-play {day} SEED [{}] [ACTION,...]",
            cases.iter().map(|pair| pair.0).collect::<Vec<_>>().join("|")
        );
        return ExitCode::from(2);
    }
    let mut all: Vec<_> = (0..actions).collect();
    if let Some(keep) = args.get(3) {
        let set: Option<BTreeSet<_>> = keep.split(',').filter(|n| *n != "-").map(|n| n.parse::<usize>().ok()).collect();
        let Some(indices) = set.filter(|set| set.iter().all(|&i| i < actions)) else {
            eprintln!("invalid action");
            return ExitCode::from(2);
        };
        all.retain(|n| indices.contains(n));
    }
    let attempt = || {
        let paired = clock(Paired::new(true))?;
        let play = |trial: &[usize], tell| walk(&paired, seed, case, trial, tell);
        let Err(why) = play(&all, true) else {
            println!("PASS");
            return Ok(());
        };
        eprintln!("FAIL {} {}", why.kind, why.detail);
        if why.kind == "setup" || crate::probe() {
            return Err(why);
        }
        let replay = |trial: &[usize]| {
            let ids = trial.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
            let ids = if ids.is_empty() { "-" } else { &ids };
            format!("nova-play {day} {seed} {case} {ids}")
        };
        let short = repeat(all, &why, |trial| play(trial, false), replay)?;
        println!("minimal={} replay {}", short.len(), replay(&short));
        Err(why)
    };
    match attempt() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) if matches!(why.kind, "setup" | "player") => {
            eprintln!("{} {}", why.kind, why.detail);
            ExitCode::from(2)
        }
        Err(_) => ExitCode::FAILURE,
    }
}
