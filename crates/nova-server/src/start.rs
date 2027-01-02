#![cfg(target_os = "linux")]
//! Starting and stopping it, as the person does.

use crate::{
    Nova, Said, keys, log, service,
    talk::{self, LEAVES},
    update,
};
use nova_setup::Brought;
use rustix::process::{Pid, Signal, kill_process};
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    path::Path,
    process::ExitCode,
    time::{Duration, Instant},
};

/// How it is called here: by its name when the shell finds that, else by the whole way to it.
pub fn name(nova: &Nova) -> String {
    let places = &nova.home.places;
    let door = nova.home.door();
    let mine = fs::read_link(places.shortcuts.join("nova")).is_ok_and(|it| it == door);
    let found =
        std::env::var_os("PATH").is_some_and(|all| std::env::split_paths(&all).any(|it| it == places.shortcuts));
    if mine && found { "nova".into() } else { door.display().to_string() }
}

/// Whether it answers within so many seconds.
pub fn waits(nova: &Nova, seconds: u32) -> bool {
    let data = nova.data().to_owned();
    let there = async {
        for _ in 0..seconds * 10 {
            if talk::is_there(&data).await && talk::answers(&data).await {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        false
    };
    talk::run(there).unwrap_or(false)
}

pub fn start(nova: &Nova, in_file: bool) -> Said<ExitCode> {
    let wrong = |e: std::io::Error| e.to_string();
    let home = &nova.home;
    let mut newer = false;
    if !home.is_home(&nova.me).map_err(wrong)? {
        match home.bring(&nova.me, nova.version).map_err(wrong)? {
            Brought::New(_) => newer = true,
            Brought::Older(there) if there.version > nova.version => {
                println!("Nova {} is already installed. It's newer, so it stays.", there.version);
            }
            Brought::Older(_) | Brought::Same(_) => {}
        }
    }
    DirBuilder::new().recursive(true).mode(0o700).create(nova.data()).map_err(wrong)?;
    let runs = talk::run(talk::is_there(nova.data()))?;
    if runs && in_file {
        return Err(format!("Nova is already running with its current keys. Stop it first: {} stop", name(nova)));
    }
    let keys = if runs { None } else { keys::ready(nova, in_file)? };
    fs::remove_file(nova.stopped())
        .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        .map_err(wrong)?;
    let now = home.now().map_err(wrong)?;
    let id = now.now.ok_or("Can't find Nova's files. Install it again.")?;
    if runs && newer {
        return update::changes(nova, id.version, false);
    }
    if now.tried.is_none() {
        home.shown(&home.program(id)).map_err(wrong)?;
    }
    let (me, by_itself) = (name(nova), if runs { service::is_there(nova) } else { service::starts(nova)? });
    // A new version that does not run has its time, and then the one before.
    if !waits(nova, 90) {
        return Err(format!("Nova didn't start. End of its log:\n\n{}", log::last(nova, 8)));
    }
    let version = home.now().ok().and_then(|it| it.now).unwrap_or(id).version;
    println!("Nova {version} is{} running.", if runs { " already" } else { "" });
    if let Some(keys) = keys {
        println!("{keys}");
    }
    if by_itself {
        println!("It starts automatically with this computer.");
    } else {
        println!("It won't start automatically with this computer. After a restart, run: {me} start");
        if let Some(more) = service::more(nova, &me) {
            println!("{more}");
        }
    }
    println!("To use it from Nova on your own computer: {me} pair");
    Ok(ExitCode::SUCCESS)
}

/// The programs that serve from this place, also one that is just beginning and does not answer yet.
fn serve(nova: &Nova) -> Vec<Pid> {
    let Ok(root) = nova_model::files::real(&nova.home.places.root) else { return vec![] };
    let its = |at: &Path| {
        let words = fs::read(at.join("cmdline")).unwrap_or_default();
        // The system names the file of a program that begins a moment before its words. It can be one that will serve.
        let begins = words.iter().all(|it| *it == 0);
        (begins || words.split(|it| *it == 0).nth(1) == Some(b"serve"))
            && fs::read_link(at.join("exe")).is_ok_and(|it| it.starts_with(&root))
    };
    let all = fs::read_dir("/proc").into_iter().flatten().flatten().map(|it| it.path()).filter(|it| its(it));
    all.filter_map(|it| Pid::from_raw(it.file_name()?.to_str()?.parse().ok()?)).collect()
}

/// Nothing serves from here any more. `stopped` is written before, so whoever begins just now sees that and leaves. True when
/// it is so.
pub fn ends(nova: &Nova) -> Said<bool> {
    let begun = Instant::now();
    let mut told = false;
    loop {
        let engine = !talk::run(talk::stop(nova.data()))?;
        let left = serve(nova);
        if left.is_empty() || begun.elapsed() > LEAVES * 2 {
            return Ok(left.is_empty() && !engine);
        }
        // It hangs before it could look.
        if begun.elapsed() > LEAVES && !std::mem::replace(&mut told, true) {
            for it in left {
                let _ = kill_process(it, Signal::TERM);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn stop(nova: &Nova) -> Said<ExitCode> {
    let runs = !serve(nova).is_empty() || talk::run(talk::is_there(nova.data()))?;
    if nova.data().is_dir() {
        fs::write(nova.stopped(), "").map_err(|e| e.to_string())?;
    }
    if !ends(nova)? {
        return Err("Nova didn't stop. The log may say why: nova log".into());
    }
    if !runs {
        println!("Nova isn't running.");
        return Ok(ExitCode::SUCCESS);
    }
    println!("Nova is stopped and stays stopped after a restart. To start it: {} start", name(nova));
    Ok(ExitCode::SUCCESS)
}
