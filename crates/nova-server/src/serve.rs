#![cfg(target_os = "linux")]
//! `nova serve`: the engine, for as long as the person wants it. It is one program that begins anew instead of two of which
//! one looks after the other:
//!
//! 1. A newer Nova that waits counts from now on. One that never ran is tried: it is started below this one, which goes
//!    back to the version before when it does not answer in time, and which waits for its end when it does.
//! 2. When another version counts, this program becomes that one. So the service manager always sees the same one.
//! 3. When this is the one, the engine runs here. One that is new and dies early again and again makes room for the one
//!    before, see `lasts`. It ends when it is stopped, or makes room for a newer Nova: then 1.

use crate::{Nova, Said, keys, lasts, log, talk, update};
use nova_setup::{Counts, Fault, Trial};
use std::{
    fs,
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::Path,
    process::{Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use tokio::signal::unix::{SignalKind, signal};

/// Said to a new version that is tried: who started it goes on after it.
pub const UNDER: &str = "--under";
/// The system or the person wants it to end.
static ENDS: AtomicBool = AtomicBool::new(false);

pub fn serve(nova: &Nova, under: bool) -> Said<ExitCode> {
    let wrong = |e: std::io::Error| e.to_string();
    fs::DirBuilder::new().recursive(true).mode(0o700).create(nova.data()).map_err(wrong)?;
    log::begins(nova).map_err(wrong)?;
    if nova.stopped().exists() {
        return Ok(ExitCode::SUCCESS);
    }
    lasts::looks_back(nova)?;
    let trial = Trial::of(&nova.me);
    match trial.and_then(|it| it.fault) {
        Some(Fault::Ends) => return Ok(ExitCode::FAILURE),
        Some(Fault::NoWindow) => thread::sleep(Duration::from_secs(3600)),
        Some(Fault::Dies) | None => {}
    }
    // What was cut off when somebody took it off with the work.
    nova.home.rest_goes(|_| Ok(())).map_err(wrong)?;
    hears_the_system(nova);
    // After a start of the computer nobody may have opened it yet. No other computer could reach this one without the keys.
    if !under && let Some(why) = keys::closed(nova) {
        log::says(&if why == nova_keys::SHUT {
            format!("{why} Nova waits until it's unlocked.")
        } else {
            format!("{why}\nNova waits until then.")
        });
        while keys::closed(nova).is_some() {
            for _ in 0..20 {
                if ENDS.load(Ordering::Relaxed) || nova.stopped().exists() {
                    return Ok(ExitCode::SUCCESS);
                }
                thread::sleep(Duration::from_millis(250));
            }
        }
    }
    let told = || ENDS.load(Ordering::Relaxed) || nova.stopped().exists();
    loop {
        nova.home.take().map_err(wrong)?;
        let counts = nova.home.counts_for(&nova.me, &["serve".into(), UNDER.into()], told).map_err(wrong)?;
        if let Some(words) = nova.home.said() {
            log::says(&words);
        }
        match counts {
            Counts::Here => return engine(nova, under),
            Counts::Other(program) => return Err(becomes(&program)),
            Counts::Tries(mut child) => {
                let how = child.wait().map_err(wrong)?;
                if told() {
                    return Ok(ExitCode::SUCCESS);
                }
                if !how.success() {
                    return Err(format!("Nova stopped unexpectedly: {how}."));
                }
            }
        }
    }
}

/// Only comes back when that did not work, and says why.
fn becomes(program: &Path) -> String {
    let why = Command::new(program).arg("serve").exec();
    format!("Couldn't start {}: {why}", program.display())
}

/// The engine itself, until it leaves.
fn engine(nova: &Nova, under: bool) -> Said<ExitCode> {
    log::says(&format!("Nova {} is starting.", nova.version));
    lasts::begins(nova);
    let args = [vec![nova.data().display().to_string()], pretends()].concat();
    let door = |folder: &Path, _| {
        update::watches(nova);
        Some(nova_road::host_relayed(folder, relays()))
    };
    let done = nova_host::program_with(args.into_iter(), door, Some(update::brings));
    if done == ExitCode::SUCCESS {
        lasts::ends_well(nova);
    }
    if ENDS.load(Ordering::Relaxed) || nova.stopped().exists() {
        log::says("Nova was stopped.");
        return Ok(ExitCode::SUCCESS);
    }
    if done != ExitCode::SUCCESS {
        return Err("Nova couldn't continue.".into());
    }
    if under { Ok(ExitCode::SUCCESS) } else { Err(becomes(&nova.me)) }
}

/// The service manager, a computer that shuts down and Ctrl C end it as the person does: what streams is written down.
fn hears_the_system(nova: &Nova) {
    let (nova, folder) = (nova.clone(), nova.data().to_owned());
    thread::spawn(move || {
        let _ = talk::run(async {
            let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
                return;
            };
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
            ENDS.store(true, Ordering::Relaxed);
            // It may just be beginning and not hear anything yet.
            for _ in 0..40 {
                if talk::is_there(&folder).await {
                    talk::stop(&folder).await;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            lasts::ends_well(&nova);
            std::process::exit(0);
        });
    });
}

#[cfg(not(feature = "pretend"))]
fn pretends() -> Vec<String> {
    vec![]
}

#[cfg(not(feature = "pretend"))]
fn relays() -> nova_road::RelayMode {
    nova_road::RelayMode::Default
}

/// A try has an agent that costs nothing, and a relay of its own.
#[cfg(feature = "pretend")]
fn pretends() -> Vec<String> {
    vec!["--pretend".into()]
}

#[cfg(feature = "pretend")]
fn relays() -> nova_road::RelayMode {
    let own = std::env::var("NOVA_RELAY").ok().and_then(|it| it.parse::<nova_road::RelayUrl>().ok());
    own.map_or(nova_road::RelayMode::Disabled, |it| nova_road::RelayMode::Custom(it.into()))
}
