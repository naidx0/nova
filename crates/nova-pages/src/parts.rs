//! The names under which files come down, so that what an ended program left is deleted at the next start. Each program that runs
//! has a list of its own and holds it locked: one that nobody holds is of a program that is gone. No folder is looked through.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use uuid::Uuid;

pub struct Parts {
    folder: PathBuf,
    /// Made with the first file that comes.
    list: RefCell<Option<File>>,
}

impl Parts {
    /// Deletes what programs before this one left, beside the work: a folder can lie on a slow disk.
    pub fn new(data: &Path) -> Self {
        let folder = data.join("parts");
        let its = folder.clone();
        std::thread::spawn(move || clears(&its));
        Self { folder, list: RefCell::default() }
    }

    /// A name for the parts of this file, beside it.
    pub fn part(&self, file: &Path, kind: Option<&std::ffi::OsStr>) -> PathBuf {
        let mut part = file.with_file_name(format!(".nova-{}", Uuid::now_v7()));
        if let Some(kind) = kind {
            part.set_extension(kind);
        }
        self.writes('-', &part);
        part
    }

    /// The whole file has only this name, so it is no part any more.
    pub fn keeps(&self, part: &Path) {
        if !self.writes('+', part)
            && let Some(list) = &*self.list.borrow()
        {
            _ = list.set_len(0);
        }
    }

    fn writes(&self, how: char, part: &Path) -> bool {
        let mut list = self.list.borrow_mut();
        if list.is_none() {
            let made = fs::create_dir_all(&self.folder).and_then(|()| {
                File::options()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(self.folder.join(Uuid::now_v7().to_string()))
            });
            *list = made.ok().filter(|it| it.try_lock().is_ok());
        }
        list.as_mut().is_some_and(|list| list.write_all(format!("{how}{}\n", part.display()).as_bytes()).is_ok())
    }
}

fn clears(folder: &Path) {
    for list in fs::read_dir(folder).into_iter().flatten().flatten().map(|it| it.path()) {
        let mut lines = String::new();
        // One that says nothing yet was made this moment, by a program that is about to lock it.
        let ended = File::options()
            .read(true)
            .write(true)
            .open(&list)
            .is_ok_and(|mut it| it.try_lock().is_ok() && it.read_to_string(&mut lines).is_ok_and(|n| n > 0));
        if !ended {
            continue;
        }
        let kept: Vec<_> = lines.lines().filter_map(|it| it.strip_prefix('+')).collect();
        let parts = lines.lines().filter_map(|it| it.strip_prefix('-')).filter(|it| !kept.contains(it)).map(Path::new);
        // On a disk that is away it waits for a later start.
        if parts.filter(|it| ours(it)).fold(true, |all, it| gone(it) && all) {
            _ = fs::remove_file(list);
        }
    }
}

fn ours(part: &Path) -> bool {
    let name = part.file_name().unwrap_or_default().to_string_lossy();
    let id = name.strip_prefix(".nova-").and_then(|it| it.split('.').next());
    part.is_absolute() && id.is_some_and(|it| Uuid::parse_str(it).is_ok())
}

fn gone(part: &Path) -> bool {
    fs::remove_file(part).is_ok() || is_gone(part)
}

/// That it is not there says something only while its folder is.
pub fn is_gone(part: &Path) -> bool {
    matches!(part.try_exists(), Ok(false)) && part.parent().is_some_and(Path::is_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let data = tempfile::tempdir().expect("a folder");
        let (pages, down) = (data.path().join("pages"), data.path().join("down"));
        fs::create_dir(&down).expect("a folder");
        (data, pages, down)
    }

    fn comes(parts: &Parts, down: &Path) -> PathBuf {
        let part = parts.part(&down.join("numbers.csv"), Some("csv".as_ref()));
        fs::write(&part, "half").expect("a part");
        part
    }

    #[test]
    fn what_an_ended_program_left_goes_and_nothing_else() {
        let (_data, pages, down) = world();
        let (ended, runs) = (Parts::new(&pages), Parts::new(&pages));
        let (left, whole, comes_still) = (comes(&ended, &down), comes(&ended, &down), comes(&runs, &down));
        ended.keeps(&whole);
        // Of nobody who wrote it down, as of a Nova with other data.
        let other = down.join(format!(".nova-{}.csv", Uuid::now_v7()));
        let own = down.join("own.csv");
        [&other, &own].into_iter().for_each(|it| fs::write(it, "mine").expect("a file"));
        ended.writes('-', &own);
        clears(&pages.join("parts"));
        assert!(left.exists(), "it still ran");
        drop(ended);
        clears(&pages.join("parts"));
        assert!(!left.exists());
        for stays in [&whole, &comes_still, &other, &own] {
            assert!(stays.exists(), "{} is gone", stays.display());
        }
        assert_eq!(fs::read_dir(pages.join("parts")).expect("the lists").count(), 1, "only of the one that runs");
    }

    #[test]
    fn a_part_on_a_disk_that_is_away_goes_when_it_is_back() {
        let (data, pages, down) = world();
        let ended = Parts::new(&pages);
        let left = comes(&ended, &down);
        drop(ended);
        let away = data.path().join("away");
        fs::rename(&down, &away).expect("away");
        clears(&pages.join("parts"));
        fs::rename(&away, &down).expect("back");
        assert!(left.exists());
        clears(&pages.join("parts"));
        assert!(!left.exists());
    }
}
