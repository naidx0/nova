#![cfg(target_os = "linux")]
//! Who keeps it running: the service manager of this user, where there is one, else a small Nova that stays beside the engine.
//! Neither needs a right of an administrator.

use crate::{Nova, Said, talk};
use nova_setup::Places;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const NAME: &str = "nova.service";
/// Said to the Nova that stays beside the engine where no service manager does.
pub const KEEPS: &str = "--keeps";
/// How long it waits before it starts the engine again, as `RestartSec` has it.
const PAUSE: Duration = Duration::from_secs(if cfg!(feature = "pretend") { 1 } else { 5 });

fn file() -> Option<PathBuf> {
    // One of a try must never be the one of the person.
    (!Places::is_try()).then(std::env::home_dir).flatten().map(|it| it.join(".config/systemd/user").join(NAME))
}

fn text(door: &Path) -> String {
    let starts = starts_this(door);
    // The system ends one command of an agent that takes too much memory, and by itself this one would end all sessions then.
    format!(
        "[Unit]\nDescription=Nova\n\n[Service]\n{starts}\nRestart=on-failure\nRestartSec=5\n\
         OOMPolicy=continue\nKillMode=mixed\nTimeoutStopSec=30\n\n[Install]\nWantedBy=default.target\n"
    )
}

fn starts_this(door: &Path) -> String {
    // A percent sign means something there, and so do quotes.
    let door = door.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%");
    format!("ExecStart=\"{door}\" serve")
}

/// One of this name that starts something else. OpenStack has a program called Nova as well.
fn of_others(nova: &Nova) -> Option<PathBuf> {
    let starts = starts_this(&nova.home.door());
    file().filter(|it| match fs::read(it) {
        Ok(text) => !String::from_utf8_lossy(&text).lines().any(|line| line == starts),
        Err(why) => why.kind() != std::io::ErrorKind::NotFound,
    })
}

/// The word of the system's own program, for this user.
fn asks(program: &str, words: &[&str]) -> bool {
    let mut run = Command::new(program);
    run.args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Whoever became this user with `su` has no way to its manager by itself.
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        run.env("XDG_RUNTIME_DIR", format!("/run/user/{}", rustix::process::getuid().as_raw()));
    }
    nova_first::status(&mut run).is_ok_and(|it| it.success())
}

fn user(words: &[&str]) -> bool {
    asks("systemctl", &[&["--user"], words].concat())
}

/// There when Nova told the system to run what is this user's also while nobody is signed in.
fn lingers(nova: &Nova) -> PathBuf {
    nova.data().join("lingers")
}

/// By the number of the user: without it the system asks who is signed in here, and after `su` that is nobody.
fn lets_it_stay(nova: &Nova) -> bool {
    let is = || {
        let said =
            nova_first::output(Command::new("loginctl").args(["show-user", "--property=Linger", "--value"]).arg(me()));
        said.is_ok_and(|it| it.stdout.starts_with(b"yes"))
    };
    is() || asks("loginctl", &["enable-linger", &me()]) && is() && fs::write(lingers(nova), "").is_ok()
}

fn me() -> String {
    rustix::process::getuid().as_raw().to_string()
}

/// Whether systemd runs this computer.
#[cfg(not(feature = "pretend"))]
fn is_systemd() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// A test has one that pretends.
#[cfg(feature = "pretend")]
fn is_systemd() -> bool {
    std::env::var_os("NOVA_SYSTEMD").is_some()
}

/// Why it does not start by itself, and what a person can do about it.
pub fn more(nova: &Nova, called: &str) -> Option<String> {
    if let Some(at) = of_others(nova) {
        return Some(format!(
            "Another program has a service of the name nova here, and Nova leaves it alone: {}",
            at.display()
        ));
    }
    let it = file().is_some() && is_systemd();
    it.then(|| {
        format!(
            "Somebody who may use sudo can change that: sudo loginctl enable-linger {}\nThen write: {called} stop && {called} start",
            me()
        )
    })
}

/// Whether it starts again with this computer.
pub fn is_there(nova: &Nova) -> bool {
    file().is_some_and(|it| fs::read_to_string(it).is_ok_and(|it| it == text(&nova.home.door())))
        && user(&["is-enabled", "--quiet", NAME])
}

/// Starts it, and says whether it will start again with this computer.
pub fn starts(nova: &Nova) -> Said<bool> {
    if let Some(file) = file()
        && is_systemd()
        && of_others(nova).is_none()
    {
        let stays = lets_it_stay(nova);
        // Its manager needs a moment to begin when nobody was signed in.
        let there = (0..50).any(|_| {
            let there = user(&["show-environment"]);
            if !there {
                sleep(Duration::from_millis(100));
            }
            there
        });
        if there {
            let wrong = |e: std::io::Error| format!("The service of Nova could not be written: {e}");
            fs::create_dir_all(file.parent().unwrap_or(&file)).map_err(wrong)?;
            nova_first::whole(&file, text(&nova.home.door()).as_bytes()).map_err(wrong)?;
            if user(&["daemon-reload"]) && user(&["enable", NAME]) && user(&["restart", NAME]) {
                return Ok(stays);
            }
            goes(nova);
        }
    }
    let mut keeps = serve(nova);
    nova_first::alone(|| keeps.arg(KEEPS).spawn()).map_err(|why| format!("Nova could not be started: {why}"))?;
    Ok(false)
}

fn serve(nova: &Nova) -> Command {
    let mut run = Command::new(nova.home.door());
    run.arg("serve").current_dir(&nova.home.places.root).process_group(0);
    run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    run
}

/// What the service manager does with `Restart=on-failure`: whatever ends the engine, it begins again, so a version that dies
/// early comes to the one before. It goes when the engine ended well, which is when the person or the system stopped it.
pub fn keeps(nova: &Nova) -> Said<ExitCode> {
    let wrong = |e: std::io::Error| e.to_string();
    let one = fs::File::create(nova.data().join("keeps")).map_err(wrong)?;
    // There is one from before, and that starts it within a moment.
    if one.try_lock().is_err() {
        return Ok(ExitCode::SUCCESS);
    }
    while !nova.stopped().exists() {
        // Two at once would count as a version that dies early.
        if !talk::run(talk::is_there(nova.data()))? && nova_first::status(&mut serve(nova)).map_err(wrong)?.success() {
            break;
        }
        let until = Instant::now() + PAUSE;
        while Instant::now() < until && !nova.stopped().exists() {
            sleep(Duration::from_millis(100));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Nothing of it stays with the system.
pub fn goes(nova: &Nova) {
    let Some(file) = file().filter(|it| it.exists() && of_others(nova).is_none()) else { return };
    let _ = user(&["disable", NAME]);
    let _ = fs::remove_file(file);
    let _ = user(&["daemon-reload"]);
    if lingers(nova).exists() {
        let _ = asks("loginctl", &["disable-linger", &me()]);
        let _ = fs::remove_file(lingers(nova));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_to_the_program_stands_in_the_service_as_it_is() {
        let text = text(Path::new("/home/a b/100%/no\"va"));
        assert!(text.contains("\nExecStart=\"/home/a b/100%%/no\\\"va\" serve\n"), "{text}");
        assert!(text.contains("\nOOMPolicy=continue\n"), "one command that takes too much memory ends all sessions");
        assert!(!text.contains("User="), "it is the service of an ordinary user");
    }
}
