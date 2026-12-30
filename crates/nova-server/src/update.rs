#![cfg(target_os = "linux")]
//! Newer versions: they come by themselves, wait beside the one that runs, and count once no session works. See
//! `nova_setup` for how one that does not run makes room for the one before.

use crate::{Nova, Said, log, start, talk, web};
use nova_setup::{Fault, Id, Places, Source, Trial, Version};
use std::{
    cell::Cell,
    fs::File,
    process::ExitCode,
    sync::mpsc,
    thread::{self, sleep},
    time::{Duration, Instant},
};

/// The first look leaves the start alone.
const FIRST: Duration = Duration::from_secs(60);
/// How long a start waits for the next piece of a version that may mend this one, and for all of it.
const SILENT: Duration = Duration::from_secs(5);
const MOST: Duration = Duration::from_secs(45);
const AGAIN: Duration = Duration::from_secs(3600);
/// How often it looks whether the person fetched one by hand, or brought one.
const WAITS: Duration = Duration::from_secs(if cfg!(feature = "pretend") { 1 } else { 30 });
/// How long a change may take, with a version that does not run and the way back.
const CHANGES: Duration = Duration::from_secs(150);

/// Looks once. One at a time: two would write into the same half of a file.
fn looks(nova: &Nova, comes: &dyn Fn(Version, u8)) -> Said<Option<Version>> {
    // A program of a test asks nobody in the world.
    if cfg!(feature = "pretend") && !Places::is_try() {
        return Ok(None);
    }
    let source = Source::of(&nova.home).ok_or("Nova does not know where newer versions are.")?;
    let one = File::create(nova.data().join("looks")).map_err(|e| e.to_string())?;
    one.lock().map_err(|e| e.to_string())?;
    source.watch(&nova.home, &web::get, &sleep, comes).map_err(|why| why.to_string())
}

/// One that waits, or that somebody brought, and is not the one that runs here.
fn other(nova: &Nova) -> Option<Id> {
    let now = nova.home.now().ok()?;
    let ready = now.ready.filter(|_| nova.home.looks());
    ready
        .or(now.now)
        .filter(|id| nova.home.program(*id) != nova.me && std::fs::exists(nova.home.program(*id)).is_ok_and(|it| it))
}

/// One look. What it found is there for the next start, whatever becomes of this one.
fn once(nova: &Nova, comes: &dyn Fn(Version, u8)) -> Said<Option<Version>> {
    let found = looks(nova, comes);
    if let Ok(Some(version)) = found {
        log::says(&format!("Nova {version} is here. It waits until no session works."));
    }
    found
}

/// One look before the engine begins, as long as something comes. Then it goes on beside the engine, and what is here by then
/// is not fetched again at the next start.
pub fn first(nova: &Nova) {
    let (comes, hears) = mpsc::channel();
    let nova = nova.clone();
    thread::spawn(move || {
        let found = once(&nova, &|_, _| {
            let _ = comes.send(());
        });
        if let Err(why) = found {
            log::says(&why);
        }
    });
    let until = Instant::now() + MOST;
    while Instant::now() < until && hears.recv_timeout(SILENT).is_ok() {}
}

/// Beside the engine, for as long as it runs: it says that this version is there, and later makes room for a newer one.
pub fn watches(nova: &Nova) {
    let nova = nova.clone();
    thread::spawn(move || {
        let data = nova.data().to_owned();
        // The engine, and the way to it from other computers: without that nobody could mend it.
        let there = talk::run(async {
            while !(talk::answers(&data).await && talk::is_there(&data.join("road")).await) {
                // The person said stop while this one was beginning, and nobody heard it then.
                if nova.stopped().exists() {
                    talk::stop(&data).await;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        if let Err(why) = there.and_then(|()| nova.home.shown(&nova.me).map_err(|e| e.to_string())) {
            log::says(&why);
        }
        if Trial::of(&nova.me).is_some_and(|it| it.fault == Some(Fault::Dies)) {
            sleep(Duration::from_secs(1));
            std::process::abort();
        }
        if nova.stopped().exists() {
            let _ = talk::run(talk::stop(&data));
        }
        let (mut looked, mut said) = (Instant::now(), String::new());
        let mut first = !Places::is_try();
        loop {
            sleep(WAITS);
            if looked.elapsed() >= if first { FIRST } else { AGAIN } {
                (looked, first) = (Instant::now(), false);
                match once(&nova, &|_, _| ()) {
                    Ok(_) => said.clear(),
                    // Once, and not each hour of a night without a line.
                    Err(why) if why != said => {
                        log::says(&why);
                        said = why;
                    }
                    Err(_) => {}
                }
            }
            if let Some(id) = other(&nova) {
                let _ = talk::run(talk::makes_room(&data, &nova.home.program(id), false, |_, _| ()));
            }
        }
    });
}

pub fn update(nova: &Nova, now: bool) -> Said<ExitCode> {
    if !nova.home.looks() {
        return Err("Updates are off, so nothing was looked for. To turn them on: nova updates on".into());
    }
    let was = Cell::new(None);
    let comes = |version: Version, part: u8| {
        if was.replace(Some(part / 10)) != Some(part / 10) {
            println!("Nova {version} comes: {part}%");
        }
    };
    if let Some(version) = looks(nova, &comes)? {
        return changes(nova, version, now);
    }
    let mine = nova.home.now().ok().and_then(|it| it.now).map_or(nova.version, |it| it.version);
    println!("Nova {mine} is the newest one.");
    Ok(ExitCode::SUCCESS)
}

/// The engine that runs makes room for this version. It says how that went.
pub fn changes(nova: &Nova, version: Version, now: bool) -> Said<ExitCode> {
    let data = nova.data();
    if !talk::run(talk::is_there(data))? {
        println!("Nova {version} is here and counts from the next start on.");
        return Ok(ExitCode::SUCCESS);
    }
    let there = nova.home.now().map_err(|e| e.to_string())?;
    let id = there.ready.or(there.now).ok_or("Nova is not in its place any more.")?;
    talk::run(talk::makes_room(data, &nova.home.program(id), now, |threads, terminals| {
        let what = match (threads, terminals) {
            (1, _) => "1 session works".into(),
            (0, _) => "a terminal has something to do".into(),
            (n, _) => format!("{n} sessions work"),
        };
        println!("Nova {version} is here and waits, because {what}. It goes on by itself if you leave here now.");
        println!("To not wait, and cut that off: nova update --now");
    }))?;
    let until = Instant::now() + CHANGES;
    while Instant::now() < until {
        if nova.stopped().exists() {
            return Err("Nova was stopped meanwhile. The next start goes on with it.".into());
        }
        let is = nova.home.now().map_err(|e| e.to_string())?;
        if nova.home.is_bad() == Some(version) {
            let back = is.now.map_or(nova.version, |it| it.version);
            return Err(format!(
                "Nova {version} did not run here, so it is {back} again. Nothing of your work is lost."
            ));
        }
        if is.now.is_some_and(|it| it.version == version) && is.tried.is_none() && start::waits(nova, 1) {
            println!("Nova {version} runs.");
            return Ok(ExitCode::SUCCESS);
        }
        sleep(Duration::from_millis(100));
    }
    Err(format!("Nova {version} did not begin. The log may say why: nova log"))
}

pub fn by_itself(nova: &Nova, on: bool) -> Said<ExitCode> {
    nova.home.look_or_not(on).map_err(|e| e.to_string())?;
    println!("{}", if on { "Newer versions come by themselves." } else { "Newer versions do not come any more." });
    Ok(ExitCode::SUCCESS)
}
