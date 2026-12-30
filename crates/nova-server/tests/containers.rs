//! The whole way of a Nova without a window, in containers: `tools/server.py` says what that is.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::{path::Path, process::Command};

const PROGRAMS: [&str; 4] = [
    env!("CARGO_BIN_EXE_nova"),
    env!("CARGO_BIN_EXE_pretend-relay"),
    env!("CARGO_BIN_EXE_pretend-window"),
    env!("CARGO_BIN_EXE_pretend-sign"),
];

#[test]
fn two_of_them_pair_work_break_start_anew_update_and_go() {
    let docker = Command::new("docker").arg("info").output().is_ok_and(|it| it.status.success());
    if !docker && std::env::var_os("CI").is_none() {
        eprintln!("There is no Docker here, so nothing was tried.");
        return;
    }
    let folder = Path::new(PROGRAMS[0]).parent().unwrap();
    assert!(PROGRAMS.iter().all(|it| Path::new(it).parent() == Some(folder)));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let done =
        Command::new("python3").arg(root.join("tools/server.py")).arg("--programs").arg(folder).output().unwrap();
    let said = String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    println!("{said}");
}
