#![cfg(target_os = "linux")]
//! Taking it off this computer, with everything that it put there.

use crate::{Nova, Said, keys, pair, service, start::ends, talk};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

fn sure(nova: &Nova, work: bool) -> Said<bool> {
    if !io::stdin().is_terminal() {
        return Err("Nova can't ask for confirmation here. To uninstall without confirmation: nova off --quiet".into());
    }
    println!("This uninstalls Nova from this computer and stops everything agents are doing.");
    if work {
        println!("Your data in {} is deleted too, including the keys. This can't be undone.", nova.data().display());
    } else {
        println!("Your data and the keys stay in {}. Reinstall Nova to use them again.", nova.data().display());
    }
    print!("Uninstall? Type yes: ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut said = String::new();
    io::stdin().read_line(&mut said).map_err(|e| e.to_string())?;
    Ok(said.trim().eq_ignore_ascii_case("yes"))
}

pub fn off(nova: &Nova, work: bool, quiet: bool) -> Said<ExitCode> {
    let (is_here, has_work) = (nova.home.places.root.exists(), nova.data().exists());
    if !is_here && !(work && has_work) {
        service::goes(nova);
        println!("Nova isn't installed on this computer.");
        if has_work {
            println!("Your data is still in {}.", nova.data().display());
        }
        return Ok(ExitCode::SUCCESS);
    }
    if !quiet && !sure(nova, work)? {
        println!("Nothing was changed.");
        return Ok(ExitCode::SUCCESS);
    }
    if work && talk::run(talk::is_there(nova.data()))? {
        talk::run(pair::forget_all(nova))?;
    }
    if has_work {
        // Nobody starts it again while it goes.
        fs::write(nova.stopped(), "").map_err(|e| e.to_string())?;
        ends(nova)?;
    }
    service::goes(nova);
    if work && let Err(why) = keys::gone(nova) {
        println!("{why} What Nova stored there stays, under the name Nova.");
    }
    let gone = nova.home.off(work, |_| Ok(()));
    // It was taken off before, and the work goes now.
    let gone = gone.or_else(|why| if !is_here && why.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(why) });
    gone.map_err(|why| format!("Couldn't remove everything: {why}. Try again: nova off"))?;
    println!("Nova was uninstalled.");
    if !work {
        println!("Your data is still in {}.", nova.data().display());
    }
    Ok(ExitCode::SUCCESS)
}
