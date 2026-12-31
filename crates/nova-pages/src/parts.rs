//! The names under which files come down until they are whole.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

pub struct Parts;

impl Parts {
    /// The one of this program for this folder.
    pub fn of(data: &Path) -> Arc<Self> {
        Arc::new(Self::new(data))
    }

    fn new(_: &Path) -> Self {
        Self
    }

    /// A name for the parts of this file, beside it.
    pub fn part(&self, file: &Path, kind: Option<&std::ffi::OsStr>) -> PathBuf {
        let mut part = file.with_file_name(format!(".nova-{}", Uuid::now_v7()));
        if let Some(kind) = kind {
            part.set_extension(kind);
        }
        part
    }

    /// The whole file has only this name, so it is no part any more.
    pub fn keeps(&self, _: &Path) {}

    #[cfg(test)]
    fn writes(&self, _: char, _: &Path) -> bool {
        false
    }
}

#[cfg(test)]
fn clears(_: &Path) {}

pub fn is_gone(part: &Path) -> bool {
    matches!(part.try_exists(), Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct World {
        data: tempfile::TempDir,
        pages: PathBuf,
        down: PathBuf,
    }

    fn world() -> World {
        let data = tempfile::tempdir().expect("a folder");
        let (pages, down) = (data.path().join("pages"), data.path().join("down"));
        fs::create_dir(&down).expect("a folder");
        World { data, pages, down }
    }

    impl World {
        /// As at the start of another Nova with this data.
        fn starts(&self) {
            clears(&self.pages.join("parts"));
        }

        fn lists(&self) -> usize {
            fs::read_dir(self.pages.join("parts")).map_or(0, |all| all.count())
        }
    }

    fn comes(parts: &Parts, down: &Path) -> PathBuf {
        let part = parts.part(&down.join("numbers.csv"), Some("csv".as_ref()));
        assert!(part.extension().is_some_and(|kind| kind == "csv"), "its kind stays: {}", part.display());
        fs::write(&part, "half").expect("a part");
        part
    }

    #[test]
    fn what_an_ended_program_left_goes_and_nothing_else() {
        let w = world();
        let (ended, runs) = (Parts::new(&w.pages), Parts::new(&w.pages));
        let (left, whole, comes_still) = (comes(&ended, &w.down), comes(&ended, &w.down), comes(&runs, &w.down));
        ended.keeps(&whole);
        // Of nobody who wrote it down, as of a Nova with other data.
        let other = w.down.join(format!(".nova-{}.csv", Uuid::now_v7()));
        let own = w.down.join("own.csv");
        [&other, &own].into_iter().for_each(|it| fs::write(it, "mine").expect("a file"));
        ended.writes('-', &own);
        w.starts();
        assert!(left.exists(), "it still ran");
        drop(ended);
        w.starts();
        assert!(!left.exists(), "the half file stays for ever");
        for stays in [&whole, &comes_still, &other, &own] {
            assert!(stays.exists(), "{} is gone", stays.display());
        }
        assert_eq!(w.lists(), 1, "only of the one that runs");
    }

    #[test]
    fn a_part_on_a_disk_that_is_away_goes_when_it_is_back() {
        let w = world();
        let ended = Parts::new(&w.pages);
        let left = comes(&ended, &w.down);
        drop(ended);
        let away = w.data.path().join("away");
        fs::rename(&w.down, &away).expect("away");
        w.starts();
        fs::rename(&away, &w.down).expect("back");
        assert!(left.exists());
        w.starts();
        assert!(!left.exists(), "it was forgotten");
        assert_eq!(w.lists(), 0);
    }

    /// A page goes to another window with its download, and the first window closes.
    #[test]
    fn what_comes_down_stays_while_one_window_of_the_program_is_there() {
        let w = world();
        let (first, second) = (Parts::of(&w.pages), Parts::of(&w.pages));
        let part = comes(&first, &w.down);
        drop(first);
        w.starts();
        assert!(part.exists(), "it still came down");
        second.keeps(&part);
        drop(second);
        w.starts();
        assert!(part.exists(), "it was whole");
    }

    /// Its name could be that of a file of somebody.
    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_line_break_in_its_name_is_one_folder() {
        let w = world();
        let named = PathBuf::from(format!("{}\n-{}", w.down.display(), w.down.display()));
        fs::create_dir_all(&named).expect("a folder");
        let ended = Parts::new(&w.pages);
        let left = comes(&ended, &named);
        let other = w.down.join(left.file_name().expect("its name"));
        fs::write(&other, "mine").expect("a file");
        drop(ended);
        w.starts();
        assert_eq!((left.exists(), other.exists()), (false, true));
    }
}
