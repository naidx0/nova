//! A file with passwords that the person saves from another browser while Nova waits for it. Nova only says that it came and
//! how many it holds: who takes them reads the file then, with `others::from_file`.

use std::path::{Path, PathBuf};

/// A folder, from the moment on in which the person was asked to save the file there.
pub struct Fresh {}

/// One that came since.
#[derive(Clone, Debug, PartialEq)]
pub struct Came {
    pub file: PathBuf,
    /// So many passwords are in it.
    pub many: usize,
}

impl Fresh {
    /// Nothing where the folder cannot be read: then what lies in it already could not be told from what comes.
    pub fn from_now(_folder: &Path) -> Option<Self> {
        Some(Self {})
    }

    /// To be asked again and again. Each file once, and once more when it has changed since.
    pub fn looks(&mut self) -> Option<Came> {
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
