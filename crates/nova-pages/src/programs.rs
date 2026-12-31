//! A program that is on this computer, and its own sign, read from the program itself. Nova ships no sign of a browser.

use std::path::{Path, PathBuf};

/// A small picture: dots of red, green, blue and what covers, the first three already times the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub side: u32,
    pub dots: Vec<u8>,
}

/// Where the browser of this name is, as `others::Other` calls it. Nothing for one that is not here, also when it left its
/// folders behind.
pub fn place(browser: &str) -> Option<PathBuf> {
    system::place(browser).filter(|it| it.exists())
}

/// In so many dots a side. Nothing for a program without a sign of its own: the one that the system has for all of these says
/// nothing. Takes a while, so never where the window draws.
pub fn sign(program: &Path, side: u32) -> Option<Sign> {
    if !program.exists() {
        return None;
    }
    system::sign(program, side).filter(|it| it.dots.as_chunks::<4>().0.iter().any(|dot| dot[3] > 0))
}

/// Starts this browser, or the one that runs already, and asks it for this address. Whether it goes there it says to nobody:
/// Chrome shows an empty tab in place of a page of its own.
pub fn opens(program: &Path, address: &str) -> std::io::Result<()> {
    if !program.exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    #[cfg(target_os = "macos")]
    let mut starts = {
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg("-a").arg(program);
        open
    };
    #[cfg(not(target_os = "macos"))]
    let mut starts = std::process::Command::new(program);
    // Without a window of its own.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut starts, 0x0800_0000);
    let mut runs = nova_first::alone(|| starts.arg(address).spawn())?;
    // Whoever is not waited for stays in the list of the system after its end.
    std::thread::spawn(move || runs.wait());
    Ok(())
}

#[cfg(windows)]
use crate::win::programs as system;

#[cfg(target_os = "macos")]
use crate::mac::programs as system;

/// Here no browser is looked for.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::{Path, PathBuf, Sign};

    pub fn place(_browser: &str) -> Option<PathBuf> {
        None
    }

    pub fn sign(_program: &Path, _side: u32) -> Option<Sign> {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_program_that_is_not_there_has_no_place_and_no_sign() {
        assert_eq!(place("Nobody's browser"), None);
        assert_eq!(place(""), None);
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(sign(&folder.path().join("chrome.exe"), 32), None);
        assert_eq!(sign(&folder.path().join("Chrome.app"), 32), None);
    }

    /// A Mac starts programs by the system, which gives a script nothing.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_browser_is_asked_for_an_address_and_one_that_is_gone_is_said() {
        let folder = tempfile::tempdir().unwrap();
        let said = folder.path().join("said");
        let program = folder.path().join(if cfg!(windows) { "its browser.cmd" } else { "its browser" });
        #[cfg(windows)]
        std::fs::write(&program, format!("@echo %1> \"{}\"", said.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&program, format!("#!/bin/sh\necho \"$1\" > '{}'\n", said.display())).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        opens(&program, "chrome://password-manager/settings").unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let words = || std::fs::read_to_string(&said).unwrap_or_default().trim().trim_matches('"').to_owned();
        while words().is_empty() {
            assert!(std::time::Instant::now() < end, "it was never started");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(words(), "chrome://password-manager/settings");
        assert!(opens(&folder.path().join("nobody"), "about:blank").is_err());
    }

    /// Every Windows has it, and each Mac this one.
    #[cfg(any(windows, target_os = "macos"))]
    fn known() -> PathBuf {
        if cfg!(windows) { r"C:\Windows\explorer.exe" } else { "/System/Library/CoreServices/Finder.app" }.into()
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_sign_of_a_program_comes_in_its_own_colours() {
        let it = sign(&known(), 64).unwrap();
        assert_eq!((it.side, it.dots.len()), (64, 64 * 64 * 4));
        let dots = || it.dots.as_chunks::<4>().0.iter();
        assert!(dots().any(|dot| dot[3] == 255), "something of it covers");
        assert!(dots().any(|dot| dot[3] == 0), "and its corners do not");
        assert!(dots().all(|dot| dot[..3].iter().all(|it| *it <= dot[3])), "each colour is times what covers");
        // The one is a yellow folder that stands in something blue, the other a blue face.
        let blue = |dot: &[u8; 4]| dot[2] > dot[0].saturating_add(40);
        let yellow = |dot: &[u8; 4]| dot[0] > dot[2].saturating_add(40);
        let (blues, yellows) = (dots().filter(|it| blue(it)).count(), dots().filter(|it| yellow(it)).count());
        assert_eq!(blues > yellows, cfg!(target_os = "macos"), "{blues} blue and {yellows} yellow: each in its place");
        if cfg!(windows) {
            let low = dots().enumerate().filter(|(n, dot)| blue(dot) && n / 64 >= 32).count();
            assert!(low * 2 > blues, "{low} of {blues} are in the lower half: it does not stand on its head");
        }
    }

    /// The program of these tests has none on Windows. On a Mac it is a folder that only calls itself a program.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_program_without_a_sign_of_its_own_has_none() {
        let folder = tempfile::tempdir().unwrap();
        let program = if cfg!(windows) {
            std::env::current_exe().unwrap()
        } else {
            let program = folder.path().join("Plain.app");
            std::fs::create_dir_all(program.join("Contents/MacOS")).unwrap();
            let about = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>example.plain</string></dict></plist>"#;
            std::fs::write(program.join("Contents/Info.plist"), about).unwrap();
            program
        };
        assert_eq!(sign(&program, 32), None);
        let words = folder.path().join("words.txt");
        std::fs::write(&words, "no program").unwrap();
        assert_eq!(sign(&words, 32), None);
    }

    /// GitHub's machines have Edge, as every Windows. Where it is not there is nothing to see.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_browser_that_is_here_shows_its_own_sign() {
        let all: Vec<_> = ["Chrome", "Edge", "Brave", "Arc"].into_iter().filter_map(place).collect();
        assert!(!cfg!(windows) || !all.is_empty(), "Edge is on every Windows");
        let signs: Vec<_> = all.iter().map(|it| sign(it, 32).unwrap_or_else(|| panic!("{it:?} has a sign"))).collect();
        for (n, it) in signs.iter().enumerate() {
            assert!(!signs[..n].contains(it), "two browsers with one sign");
        }
    }
}
