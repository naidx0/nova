#![cfg(target_os = "linux")]
//! What it wrote down, for the person who looks why something is not as it should be. No word of a session, no code and no
//! key stands in it.

use crate::{Nova, Said};
use std::{
    fs::{self, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    process::ExitCode,
};

/// Longer than this it begins anew, and the one before stays beside it.
const LONG: u64 = 1 << 20;
const SHOWN: usize = 200;

pub fn file(nova: &Nova) -> PathBuf {
    nova.data().join("engine.log")
}

/// From here on everything that this program and the engine in it say goes there.
pub fn begins(nova: &Nova) -> io::Result<()> {
    let file = file(nova);
    if fs::metadata(&file).is_ok_and(|it| it.len() > LONG) {
        fs::rename(&file, file.with_extension("log.1"))?;
    }
    let to = OpenOptions::new().create(true).append(true).mode(0o600).open(file)?;
    rustix::stdio::dup2_stdout(&to)?;
    rustix::stdio::dup2_stderr(&to)?;
    Ok(())
}

pub fn says(words: &str) {
    eprintln!("{} {words}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
}

/// The last lines of it.
pub fn last(nova: &Nova, lines: usize) -> String {
    let all = String::from_utf8_lossy(&fs::read(file(nova)).unwrap_or_default()).into_owned();
    let skip = all.lines().count().saturating_sub(lines);
    all.lines().skip(skip).map(|it| format!("{it}\n")).collect()
}

pub fn show(nova: &Nova) -> Said<ExitCode> {
    print!("{}", last(nova, SHOWN));
    eprintln!("All of it: {}", file(nova).display());
    Ok(ExitCode::SUCCESS)
}
