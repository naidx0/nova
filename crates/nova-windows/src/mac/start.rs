//! The programs of a Mac, and opening one of them.

use std::path::{Path, PathBuf};
use std::process::Command;

use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSBundle, NSFileManager, NSString};

use super::see;
use crate::{Installed, WindowId, one_by_one};

pub fn installed() -> Vec<Installed> {
    let mut folders: Vec<PathBuf> = vec!["/Applications".into(), "/System/Applications".into()];
    folders.extend(std::env::home_dir().map(|it| it.join("Applications")));
    inside(&folders)
}

/// Those in the folders and one folder deeper, as the makers of large ones do it.
fn inside(folders: &[PathBuf]) -> Vec<Installed> {
    let there = |it: &Path| {
        let mut all: Vec<_> = std::fs::read_dir(it).into_iter().flatten().flatten().map(|it| it.path()).collect();
        all.sort();
        all
    };
    let is_program = |it: &PathBuf| it.extension().is_some_and(|it| it == "app");
    let (mut all, more): (Vec<_>, Vec<_>) = folders.iter().flat_map(|it| there(it)).partition(is_program);
    all.extend(more.iter().flat_map(|it| there(it)).filter(is_program));
    all.into_iter().filter_map(about).collect()
}

fn about(file: PathBuf) -> Option<Installed> {
    let at = NSString::from_str(file.to_str()?);
    let id = NSBundle::bundleWithPath(&at)?.bundleIdentifier()?.to_string();
    // As the Finder writes it, in the language of the person.
    let name = NSFileManager::defaultManager().displayNameAtPath(&at).to_string();
    let name = name.strip_suffix(".app").unwrap_or(&name).to_owned();
    let nova = id.starts_with("app.trysequence.nova");
    (!nova && !name.is_empty()).then(|| Installed { name, runs: file.clone(), file, whole: !one_by_one(&id) })
}

/// Behind what the person does.
pub fn starts(it: &Installed) -> Result<(), String> {
    match nova_first::status(Command::new("/usr/bin/open").args(["-g", "-a"]).arg(&it.file)) {
        Ok(how) if how.success() => Ok(()),
        _ => Err(format!("{} did not open.", it.name)),
    }
}

pub fn is_of(window: WindowId, it: &Installed) -> bool {
    let runs = || {
        let process = see::one(window)?.process;
        let at = NSRunningApplication::runningApplicationWithProcessIdentifier(process)?.bundleURL()?.path()?;
        PathBuf::from(at.to_string()).canonicalize().ok()
    };
    runs().is_some_and(|runs| it.runs.canonicalize().is_ok_and(|it| it == runs))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn program(at: &Path, id: &str) {
        std::fs::create_dir_all(at.join("Contents")).unwrap();
        let about = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key>\
             <string>{id}</string></dict></plist>"
        );
        std::fs::write(at.join("Contents/Info.plist"), about).unwrap();
    }

    #[test]
    fn the_programs_of_a_mac_are_found_one_folder_deep_and_told_by_what_the_system_calls_them() {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        program(&at.join("Ledger.app"), "org.example.ledger");
        program(&at.join("Suite/Paper.app"), "org.example.paper");
        program(&at.join("Shell.app"), "com.googlecode.iterm2");
        program(&at.join("Nova.app"), "app.trysequence.nova");
        std::fs::create_dir(at.join("Broken.app")).unwrap();
        let all = inside(&[at.into()]);
        let all: Vec<_> = all.iter().map(|it| (&*it.name, it.whole)).collect();
        assert_eq!(all, [("Ledger", true), ("Shell", false), ("Paper", true)]);
    }

    #[test]
    fn a_program_of_a_mac_opens_and_its_window_is_known_by_its_file() {
        let all = installed();
        let it = all.iter().find(|it| it.file.ends_with("Calculator.app")).unwrap();
        let other =
            all.iter().find(|it| it.file != Path::new(&it.name) && !it.file.ends_with("Calculator.app")).unwrap();
        let before: Vec<_> = see::open().iter().map(|it| it.id).collect();
        starts(it).unwrap();
        let until = Instant::now() + Duration::from_secs(40);
        let new = loop {
            if let Some(new) = see::open().into_iter().find(|open| !before.contains(&open.id) && is_of(open.id, it)) {
                break new;
            }
            assert!(Instant::now() < until, "it opened no window");
            std::thread::sleep(Duration::from_millis(200));
        };
        let of_other = is_of(new.id, other);
        super::super::quits(new.of.unwrap().process);
        assert!(!of_other);
    }
}
