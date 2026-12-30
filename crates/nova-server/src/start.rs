#![cfg(target_os = "linux")]
//! Starting and stopping it, as the person does.

use crate::{Nova, Said, keys, log, service, talk, update};
use nova_setup::Brought;
use std::{
    fs::{self, DirBuilder},
    os::unix::fs::DirBuilderExt,
    process::ExitCode,
    time::Duration,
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
                println!("Nova {} is here already. It is newer, so it stays.", there.version);
            }
            Brought::Older(_) | Brought::Same(_) => {}
        }
    }
    DirBuilder::new().recursive(true).mode(0o700).create(nova.data()).map_err(wrong)?;
    let runs = talk::run(talk::is_there(nova.data()))?;
    if runs && in_file {
        return Err(format!("Nova runs with the keys it has. Stop it first: {} stop", name(nova)));
    }
    let keys = if runs { None } else { keys::ready(nova, in_file)? };
    fs::remove_file(nova.stopped())
        .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        .map_err(wrong)?;
    let now = home.now().map_err(wrong)?;
    let id = now.now.ok_or("Nova is not in its place. Get it anew.")?;
    if runs && newer {
        return update::changes(nova, id.version, false);
    }
    if now.tried.is_none() {
        home.shown(&home.program(id)).map_err(wrong)?;
    }
    let (me, by_itself) = (name(nova), if runs { service::is_there(nova) } else { service::starts(nova)? });
    // A new version that does not run has its time, and then the one before.
    if !waits(nova, 90) {
        return Err(format!("Nova did not start. This is the end of its log:\n\n{}", log::last(nova, 8)));
    }
    let version = home.now().ok().and_then(|it| it.now).unwrap_or(id).version;
    println!("Nova {version} runs{}.", if runs { " already" } else { "" });
    if let Some(keys) = keys {
        println!("{keys}");
    }
    if by_itself {
        println!("It starts again with this computer.");
    } else {
        println!("Nothing here starts it again with this computer. After that, write: {me} start");
        if let Some(more) = service::more() {
            println!("{more}\nThen write: {me} stop && {me} start");
        }
    }
    println!("To use it from Nova on your own computer: {me} pair");
    Ok(ExitCode::SUCCESS)
}

pub fn stop(nova: &Nova) -> Said<ExitCode> {
    let runs = talk::run(talk::is_there(nova.data()))?;
    if nova.data().is_dir() {
        fs::write(nova.stopped(), "").map_err(|e| e.to_string())?;
    }
    if !runs {
        println!("Nova does not run.");
        return Ok(ExitCode::SUCCESS);
    }
    if !talk::run(talk::stop(nova.data()))? {
        return Err("Nova did not stop. Its log may say why: nova log".into());
    }
    println!("Nova is stopped, also after a new start of this computer. To start it: {} start", name(nova));
    Ok(ExitCode::SUCCESS)
}
