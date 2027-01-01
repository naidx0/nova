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

/// What the person opens their links with, by the whole name that the system has for it.
pub fn usual() -> Option<String> {
    system::usual()
}

/// So many dots a side, or as many as it has when these are less. Nothing for a program without a sign of its own: the one that the system has for all of these says
/// nothing. Takes a while, so never where the window draws.
pub fn sign(program: &Path, side: u32) -> Option<Sign> {
    if !program.exists() {
        return None;
    }
    let its = system::sign(program, side).filter(|it| it.dots.as_chunks::<4>().0.iter().any(|dot| dot[3] > 0));
    its.filter(|it| !is_tile(it))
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

/// The picture without a ground that a browser brings along for its own pages, the largest that lies there. Only the program's
/// own part is asked: another one brings the sign of what it was made from.
#[cfg(any(test, target_os = "macos"))]
pub fn logo(program: &Path) -> Option<PathBuf> {
    let part = format!("{} Framework.framework", program.file_stem()?.to_str()?);
    let its = std::fs::read_dir(program.join("Contents/Frameworks").join(part).join("Resources")).ok()?;
    let wide = |it: &PathBuf| -> Option<u32> {
        it.file_name()?.to_str()?.strip_prefix("product_logo_")?.strip_suffix(".png")?.parse().ok()
    };
    its.flatten().map(|it| it.path()).filter_map(|it| Some((wide(&it)?, it))).max().map(|it| it.1)
}

/// A square with round corners, as a Mac draws its programs.
fn is_tile(of: &Sign) -> bool {
    let side = of.side as usize;
    let covers = |x: usize, y: usize| of.dots.get((y * side + x) * 4 + 3).is_some_and(|it| *it > 127);
    let ends = |has: &dyn Fn(usize) -> bool| Some(((0..side).find(|it| has(*it))?, (0..side).rfind(|it| has(*it))?));
    let (Some((left, right)), Some((top, bottom))) =
        (ends(&|x| (0..side).any(|y| covers(x, y))), ends(&|y| (0..side).any(|x| covers(x, y))))
    else {
        return false;
    };
    // A round one begins at 15 of 100 from both sides of a corner, a tile at 8 at most.
    let (x, y) = ((right - left + 1) * 11 / 100, (bottom - top + 1) * 11 / 100);
    [(left + x, top + y), (right - x, top + y), (left + x, bottom - y), (right - x, bottom - y)]
        .into_iter()
        .all(|(x, y)| covers(x, y))
}

#[cfg(windows)]
use crate::win::programs as system;

#[cfg(target_os = "macos")]
use crate::mac::programs as system;

/// Here no browser is looked for.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::{Path, PathBuf, Sign};

    pub fn usual() -> Option<String> {
        None
    }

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

    /// A picture in which `covers` says what is drawn, both from 0 to 1.
    fn drawn(side: u32, covers: impl Fn(f32, f32) -> bool) -> Sign {
        let at = |n: u32| (n as f32 + 0.5) / side as f32;
        let dots =
            (0..side * side).flat_map(|n| if covers(at(n % side), at(n / side)) { [40, 90, 200, 255] } else { [0; 4] });
        Sign { side, dots: dots.collect() }
    }

    #[test]
    fn a_square_with_round_corners_is_a_tile_and_a_sign_that_stands_free_is_none() {
        // `room`: what is left free around it, `bow`: how round its corners are, both in parts of the whole.
        let tile = |room: f32, bow: f32| {
            move |x: f32, y: f32| {
                let from = |it: f32| ((it - 0.5).abs() - (0.5 - room - bow)).max(0.0);
                from(x).hypot(from(y)) <= bow
            }
        };
        for side in [16, 32, 48, 256] {
            for (room, bow) in [(0.0, 0.0), (0.0, 0.22), (0.1, 0.18), (0.1, 0.2), (0.06, 0.24)] {
                assert!(is_tile(&drawn(side, tile(room, bow))), "{side}: {room} {bow}");
            }
            assert!(!is_tile(&drawn(side, |x, y| (x - 0.5).hypot(y - 0.5) <= 0.5)), "a round one, {side}");
            assert!(!is_tile(&drawn(side, |x, y| (x - 0.5).hypot(y - 0.5) <= 0.42)), "a smaller one, {side}");
            assert!(!is_tile(&drawn(side, |x, y| (x - 0.5).abs() * 2.0 <= 1.0 - y * 0.8)), "a shield, {side}");
        }
    }

    /// 16 dots of red and 32 of blue, both round.
    const ROUND: [(&str, &str); 2] = [
        (
            "product_logo_16.png",
            "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAVUlEQVR42mNkwAKe2Rj9xyYudeQcI7oYIzEa8RnERKpmdLVMpGpGN4SJgULASI7tyIBiF4wawMDAhC15EgukjpxjpI4XyHEFTA8TvpxGTGZipDQ7AwCk3SHK4CuiDwAAAABJRU5ErkJggg==",
        ),
        (
            "product_logo_32.png",
            "iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAAmElEQVR42u2XsQ3AIAwE8Q+SiqkyIFNRsUjSRlECMjbGhd1G8n2exkeJOcdZr973VjJx9pEGVBKGVoA5QbAaPtqF1fDRTljAe7thBf9jwBL+xULaPLD++3cLPhrYObSjflcNRIAIEAHAveE0p5VM8QSYOaU1D1U/T2DZwpMFidVoOAKkaiUVFGj4ncSOoCWZs2rmW04t9PwG7t5J6NwOCaYAAAAASUVORK5CYII=",
        ),
    ];

    /// What a browser looks like on a Mac: a program with its own part in it, and maybe one of somebody else.
    fn made(folder: &Path, name: &str, part: &str) -> PathBuf {
        use base64::Engine;
        let program = folder.join(format!("{name}.app"));
        let its = program.join("Contents/Frameworks").join(part).join("Resources");
        std::fs::create_dir_all(&its).unwrap();
        for (file, dots) in ROUND {
            std::fs::write(its.join(file), base64::prelude::BASE64_STANDARD.decode(dots).unwrap()).unwrap();
        }
        for other in ["product_logo_name_200.png", "product_logo_32.txt", "app.icns"] {
            std::fs::write(its.join(other), "").unwrap();
        }
        program
    }

    #[test]
    fn the_largest_picture_without_a_ground_is_taken_and_only_from_the_part_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let program = made(folder.path(), "Made Up", "Made Up Framework.framework");
        let its = program.join("Contents/Frameworks/Made Up Framework.framework/Resources/product_logo_32.png");
        assert_eq!(logo(&program), Some(its));
        assert_eq!(logo(&made(folder.path(), "Another", "Core.framework")), None);
        assert_eq!(logo(&folder.path().join("Nobody.app")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_shows_the_round_sign_of_a_browser_and_never_the_tile_of_a_program() {
        let folder = tempfile::tempdir().unwrap();
        let it = sign(&made(folder.path(), "Made Up", "Made Up Framework.framework"), 48).unwrap();
        // It has 32 and no more, and those are not drawn larger.
        assert_eq!((it.side, it.dots.len()), (32, 32 * 32 * 4));
        let dot = |x: usize, y: usize| &it.dots[(y * 32 + x) * 4..][..4];
        assert_eq!((dot(0, 0)[3], dot(16, 16)[3]), (0, 255));
        assert!(dot(16, 16)[2] > 180 && dot(16, 16)[0] < 90, "{:?}", dot(16, 16));
        assert_eq!(sign(Path::new("/System/Library/CoreServices/Finder.app"), 48), None);
    }

    /// Every Windows has this one. What comes out of the program, before anybody asks whether it is a tile.
    #[cfg(windows)]
    #[test]
    fn the_sign_of_a_program_comes_in_its_own_colours() {
        let it = system::sign(Path::new(r"C:\Windows\explorer.exe"), 64).unwrap();
        assert_eq!((it.side, it.dots.len()), (64, 64 * 64 * 4));
        let dots = || it.dots.as_chunks::<4>().0.iter();
        assert!(dots().any(|dot| dot[3] == 255), "something of it covers");
        assert!(dots().any(|dot| dot[3] == 0), "and its corners do not");
        assert!(dots().all(|dot| dot[..3].iter().all(|it| *it <= dot[3])), "each colour is times what covers");
        // A yellow folder that stands in something blue.
        let blue = |dot: &[u8; 4]| dot[2] > dot[0].saturating_add(40);
        let yellow = |dot: &[u8; 4]| dot[0] > dot[2].saturating_add(40);
        let (blues, yellows) = (dots().filter(|it| blue(it)).count(), dots().filter(|it| yellow(it)).count());
        assert!(yellows >= blues, "{blues} blue and {yellows} yellow: each in its place");
        let low = dots().enumerate().filter(|(n, dot)| blue(dot) && n / 64 >= 32).count();
        assert!(low * 2 > blues, "{low} of {blues} are in the lower half: it does not stand on its head");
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

    /// GitHub's machines have Edge, as every Windows. Where it is not there is nothing to see. Arc has a tile and no more.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_browser_that_is_here_shows_its_own_sign() {
        let all: Vec<_> = ["Chrome", "Edge", "Brave"].into_iter().filter_map(place).collect();
        assert!(!cfg!(windows) || !all.is_empty(), "Edge is on every Windows");
        let signs: Vec<_> = all.iter().map(|it| sign(it, 32).unwrap_or_else(|| panic!("{it:?} has a sign"))).collect();
        for (n, it) in signs.iter().enumerate() {
            assert!(!signs[..n].contains(it), "two browsers with one sign");
        }
    }
}
