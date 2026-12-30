#![cfg(target_os = "linux")]
//! Taking it off this computer, with everything that it put there.

use crate::{Nova, Said, keys, pair, service, talk};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

fn sure(nova: &Nova, work: bool) -> Said<bool> {
    if !io::stdin().is_terminal() {
        return Err("Nobody is there to ask. To take Nova off without a question: nova off --quiet".into());
    }
    println!("Nova goes from this computer, and what agents are doing now stops.");
    if work {
        println!("Your work in {} goes too, with the keys. This cannot be undone.", nova.data().display());
    } else {
        println!("Your work and the keys stay in {}. All is there again if Nova comes back.", nova.data().display());
    }
    print!("Take it off? Write yes: ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut said = String::new();
    io::stdin().read_line(&mut said).map_err(|e| e.to_string())?;
    Ok(said.trim().eq_ignore_ascii_case("yes"))
}

pub fn off(nova: &Nova, work: bool, quiet: bool) -> Said<ExitCode> {
    let (is_here, has_work) = (nova.home.places.root.exists(), nova.data().exists());
    if !is_here && !(work && has_work) {
        service::goes(nova);
        println!("Nova is not on this computer.");
        if has_work {
            println!("Your work is still in {}.", nova.data().display());
        }
        return Ok(ExitCode::SUCCESS);
    }
    if !quiet && !sure(nova, work)? {
        println!("Nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }
    if talk::run(talk::is_there(nova.data()))? {
        if work {
            talk::run(pair::forget_all(nova))?;
        }
        // Nobody starts it again while it goes.
        fs::write(nova.stopped(), "").map_err(|e| e.to_string())?;
        talk::run(talk::stop(nova.data()))?;
    }
    service::goes(nova);
    if work && let Err(why) = keys::gone(nova) {
        println!("{why} What Nova kept in it stays there, under the name Nova.");
    }
    let gone = nova.home.off(work, |_| Ok(()));
    // It was taken off before, and the work goes now.
    let gone = gone.or_else(|why| if !is_here && why.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(why) });
    gone.map_err(|why| format!("Not all of it went: {why}. Say it once more: nova off"))?;
    println!("Nova is gone from this computer.");
    if !work {
        println!("Your work is still in {}.", nova.data().display());
    }
    Ok(ExitCode::SUCCESS)
}
