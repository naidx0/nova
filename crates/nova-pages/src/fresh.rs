//! A file with passwords that the person saves from another browser while Nova waits for it. Nova only says that it came and
//! how many it holds: who takes them reads the file then, with `others::from_file`.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::others::{Holds, from_file, holds};

/// The clock of a disk goes in steps, on some of two seconds.
const STEP: Duration = Duration::from_secs(2);

/// So long somebody may take in the other browser.
const LONG: Duration = Duration::from_secs(10 * 60);

/// Where a browser puts what somebody saves, as this system says. A person can have it on another disk. Nothing where the
/// system does not say.
pub fn folder() -> Option<PathBuf> {
    #[cfg(windows)]
    return crate::win::programs::downloads();
    #[cfg(target_os = "macos")]
    return crate::mac::files::downloads();
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

/// How large a file is and when it was written.
type Stands = (u64, SystemTime);

/// A folder, from the moment on in which the person was asked to save the file there.
pub struct Fresh {
    folder: PathBuf,
    since: SystemTime,
    ends: Instant,
    /// Those that were there. One that goes away leaves its name to the next.
    before: HashSet<OsString>,
    /// How each new one stood at the last look, and whether it was read like that.
    now: HashMap<OsString, (Stands, bool)>,
}

/// One that came since.
#[derive(Clone, Debug, PartialEq)]
pub struct Came {
    pub file: PathBuf,
    /// So many passwords are in it.
    pub many: usize,
}

impl Fresh {
    /// Nothing where the folder cannot be read: then what lies in it already could not be told from what comes.
    pub fn from_now(folder: &Path) -> Option<Self> {
        let since = SystemTime::now() - STEP;
        let before = std::fs::read_dir(folder).ok()?.map(|it| it.map(|it| it.file_name()));
        let before = before.collect::<Result<_, _>>().ok()?;
        Some(Self { folder: folder.into(), since, ends: Instant::now() + LONG, before, now: HashMap::new() })
    }

    /// Nobody waits for it any more.
    pub fn is_over(&self) -> bool {
        Instant::now() >= self.ends
    }

    /// To be asked again and again. Each file once, and once more when it has changed since. Of all others only the name is
    /// looked at. Reads for a while, so never where the window draws.
    pub fn looks(&mut self) -> Option<Came> {
        if self.is_over() {
            return None;
        }
        // One that cannot be looked through now says nothing of what went away.
        let there: Vec<_> = std::fs::read_dir(&self.folder).ok()?.collect::<Result<_, _>>().ok()?;
        let names: HashSet<_> = there.iter().map(std::fs::DirEntry::file_name).collect();
        self.before.retain(|it| names.contains(it));
        self.now.retain(|it, _| names.contains(it));
        for it in there {
            let (name, file) = (it.file_name(), it.path());
            let is_table = file.extension().is_some_and(|it| it.eq_ignore_ascii_case("csv"));
            if !is_table || self.before.contains(&name) {
                continue;
            }
            // Of the thing itself, and not of where a link leads.
            let Ok(about) = std::fs::symlink_metadata(&file) else { continue };
            let Some(written) = about.modified().ok().filter(|_| about.is_file()) else { continue };
            // An old one that only has another name or place now.
            if written < self.since {
                continue;
            }
            let stands = (about.len(), written);
            match self.now.get_mut(&name) {
                Some((was, true)) if *was == stands => {}
                Some((was, read)) if *was == stands => {
                    *read = true;
                    // Its beginning says what it is, and only then the rest is read.
                    if holds(&file) != Holds::Passwords {
                        continue;
                    }
                    let many = from_file(&file).ok().and_then(|it| it.logins).map_or(0, |it| it.0.len());
                    if many > 0 {
                        return Some(Came { file, many });
                    }
                }
                _ => _ = self.now.insert(name, (stands, false)),
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const TWO: &str =
        "name,url,username,password,note\nBread,https://bread.example/,me,one,\nNews,https://news.example/,me,two,\n";
    const ONE: &str = "name,url,username,password,note\nBread,https://bread.example/,me,one,\n";

    fn here() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn came(folder: &tempfile::TempDir, name: &str, many: usize) -> Option<Came> {
        Some(Came { file: folder.path().join(name), many })
    }

    /// Looks until there is nothing more to wait for: what lies still is known at the second look.
    fn all(fresh: &mut Fresh) -> Vec<Came> {
        (0..5).filter_map(|_| fresh.looks()).collect()
    }

    /// The machines that run this have it where everybody has it.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_folder_to_look_in_is_the_one_that_the_system_names() {
        assert_eq!(folder(), Some(std::env::home_dir().unwrap().join("Downloads")));
    }

    #[test]
    fn a_new_file_of_passwords_is_told_once_with_how_many_it_holds() {
        let folder = here();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        assert_eq!(fresh.looks(), None);
        std::fs::write(folder.path().join("Chrome Passwords.csv"), TWO).unwrap();
        assert_eq!(all(&mut fresh), came(&folder, "Chrome Passwords.csv", 2).into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn one_that_was_there_before_is_never_told_whatever_becomes_of_it() {
        let folder = here();
        let old = folder.path().join("Chrome Passwords.csv");
        std::fs::write(&old, ONE).unwrap();
        let an_hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        let times = std::fs::FileTimes::new().set_modified(an_hour_ago);
        std::fs::File::options().write(true).open(&old).unwrap().set_times(times).unwrap();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        assert_eq!(all(&mut fresh), []);
        std::fs::write(&old, TWO).unwrap();
        assert_eq!(all(&mut fresh), [], "written over it is still the one that was there");
        std::fs::File::options().write(true).open(&old).unwrap().set_times(times).unwrap();
        std::fs::rename(&old, folder.path().join("old.csv")).unwrap();
        assert_eq!(all(&mut fresh), [], "and under another name");
        // And the next one beside it is told.
        std::fs::write(folder.path().join("Chrome Passwords (1).csv"), TWO).unwrap();
        assert_eq!(all(&mut fresh), came(&folder, "Chrome Passwords (1).csv", 2).into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn one_that_is_saved_where_an_old_one_was_thrown_away_is_new() {
        let folder = here();
        let file = folder.path().join("Chrome Passwords.csv");
        std::fs::write(&file, ONE).unwrap();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(all(&mut fresh), []);
        std::fs::write(&file, TWO).unwrap();
        assert_eq!(all(&mut fresh), came(&folder, "Chrome Passwords.csv", 2).into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn one_that_still_grows_waits_and_one_that_grew_later_is_told_again() {
        let folder = here();
        let file = folder.path().join("Chrome Passwords.csv");
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        std::fs::write(&file, "").unwrap();
        assert_eq!(all(&mut fresh), [], "nothing is in it yet");
        std::fs::write(&file, &TWO[..40]).unwrap();
        assert_eq!(fresh.looks(), None);
        std::fs::write(&file, ONE).unwrap();
        assert_eq!(fresh.looks(), None, "it has just grown");
        assert_eq!(fresh.looks(), came(&folder, "Chrome Passwords.csv", 1));
        std::fs::write(&file, TWO).unwrap();
        assert_eq!(all(&mut fresh), came(&folder, "Chrome Passwords.csv", 2).into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn what_is_no_file_of_passwords_is_passed_over() {
        let folder = here();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        for (name, words) in [
            ("numbers.csv", "day,bread\nMonday,4\n"),
            ("empty.csv", "name,url,username,password,note\n"),
            (
                "Bookmarks.html",
                "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"https://bread.example/\">Bread</A></DL>",
            ),
            ("Chrome Passwords.csv.crdownload", TWO),
            ("letter.txt", TWO),
        ] {
            std::fs::write(folder.path().join(name), words).unwrap();
        }
        std::fs::create_dir(folder.path().join("folder.csv")).unwrap();
        assert_eq!(all(&mut fresh), []);
        std::fs::write(folder.path().join("PASSWORDS.CSV"), ONE).unwrap();
        assert_eq!(all(&mut fresh), came(&folder, "PASSWORDS.CSV", 1).into_iter().collect::<Vec<_>>());
    }

    /// A way to somewhere else is no file that was saved here.
    #[cfg(unix)]
    #[test]
    fn a_link_that_comes_is_not_followed() {
        let (folder, elsewhere) = (here(), here());
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        std::fs::write(elsewhere.path().join("mine.csv"), TWO).unwrap();
        std::os::unix::fs::symlink(elsewhere.path().join("mine.csv"), folder.path().join("mine.csv")).unwrap();
        assert_eq!(all(&mut fresh), []);
    }

    /// What one saved for something else is nobody's to read, and neither is what lay there.
    #[cfg(unix)]
    #[test]
    fn no_other_file_is_opened() {
        use std::os::unix::fs::MetadataExt;
        let folder = here();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let write = |name: &str| {
            let file = folder.path().join(name);
            std::fs::write(&file, TWO).unwrap();
            let times = std::fs::FileTimes::new().set_accessed(old);
            std::fs::File::options().write(true).open(&file).unwrap().set_times(times).unwrap();
            file
        };
        let mut closed = vec![write("before.csv")];
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        closed.extend(["letter.txt", "picture.png", "new.csv.crdownload"].map(write));
        let opened = write("new.csv");
        assert_eq!(all(&mut fresh), came(&folder, "new.csv", 2).into_iter().collect::<Vec<_>>());
        for file in &closed {
            assert_eq!(std::fs::metadata(file).unwrap().atime(), 1_000_000, "{file:?} was read");
        }
        assert_ne!(std::fs::metadata(opened).unwrap().atime(), 1_000_000, "a reading is seen here");
    }

    #[test]
    fn after_ten_minutes_nobody_looks_any_more() {
        let folder = here();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        assert!(!fresh.is_over());
        std::fs::write(folder.path().join("Chrome Passwords.csv"), TWO).unwrap();
        assert_eq!(fresh.looks(), None);
        fresh.ends -= Duration::from_secs(9 * 60);
        assert!(!fresh.is_over());
        fresh.ends -= Duration::from_secs(60);
        assert!(fresh.is_over());
        assert_eq!(all(&mut fresh), []);
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_not_waited_for() {
        assert!(Fresh::from_now(&here().path().join("nowhere")).is_none());
        // And one that goes away meanwhile brings nothing and breaks nothing.
        let folder = here();
        let mut fresh = Fresh::from_now(folder.path()).unwrap();
        folder.close().unwrap();
        assert_eq!(all(&mut fresh), []);
    }
}
