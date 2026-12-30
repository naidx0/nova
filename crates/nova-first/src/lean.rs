//! On a Mac the system keeps the memory that a program gave back spread over many half empty pages. Told at the start of the
//! program it packs them closer: the window has 25 MB less at rest, for as much work. Nobody can say it later.

use std::process::Command;

/// Its name at the system. The description of the packed app says it to the window (`LSEnvironment`).
const LEAN: &str = "MallocSpaceEfficient";

/// One of our own programs, that is to be so too.
pub fn lean(command: &mut Command) -> &mut Command {
    if cfg!(target_os = "macos") { command.env(LEAN, "1") } else { command }
}

/// The first thing in `main`: this program heard it. What it starts for others, an agent, a terminal, decides for itself.
///
/// # Safety
/// No other thread runs yet.
pub unsafe fn heard() {
    // SAFETY: promised by the caller.
    unsafe { std::env::remove_var(LEAN) };
}

#[cfg(target_os = "macos")]
#[test]
fn only_our_own_programs_are_told_to_be_lean() {
    let says = |command: &mut Command| {
        let out = command.args(["-c", &format!("echo ${LEAN}")]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    // SAFETY: a test has a process of its own, and reads nothing else of these at the same time.
    unsafe { std::env::set_var(LEAN, "1") };
    assert_eq!(says(&mut Command::new("/bin/sh")), "1", "else it would be passed on");
    // SAFETY: as above.
    unsafe { heard() };
    assert_eq!(says(&mut Command::new("/bin/sh")), "");
    assert_eq!(says(lean(&mut Command::new("/bin/sh"))), "1");
}
