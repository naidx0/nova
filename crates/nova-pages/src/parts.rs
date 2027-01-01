//! The names under which files come down until they are whole, so that what an ended program left is deleted at a later start.
//! Each program that runs has a list of its own and holds it locked: one that nobody holds is of a program that is gone. No
//! folder is looked through.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use uuid::Uuid;

use crate::line::lock;

/// Not locked yet. Under any other name nobody but its writer or one who clears has it.
const NEW: &str = "new";

/// A page can go to another window with its download, so all windows of this program have the same one.
static OURS: Mutex<Vec<Weak<Parts>>> = Mutex::new(vec![]);

pub struct Parts {
    folder: PathBuf,
    /// Made with the first file that comes.
    list: Mutex<Option<File>>,
}

impl Parts {
    /// The one of this program for this folder. The first deletes what programs before it left, beside the work: a folder can
    /// lie on a slow disk.
    pub fn of(data: &Path) -> Arc<Self> {
        let mut all = lock(&OURS);
        all.retain(|it| it.strong_count() > 0);
        if let Some(it) = all.iter().filter_map(Weak::upgrade).find(|it| it.folder == data.join("parts")) {
            return it;
        }
        let it = Arc::new(Self::new(data));
        all.push(Arc::downgrade(&it));
        let its = it.folder.clone();
        std::thread::spawn(move || clears(&its, &has_disks));
        it
    }

    fn new(data: &Path) -> Self {
        Self { folder: data.join("parts"), list: Mutex::default() }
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
        if self.writes('+', part) {
            return;
        }
        // Rather all of them stay for ever than that a whole one goes.
        if let Some(mut list) = lock(&self.list).as_ref() {
            _ = list.set_len(0).and_then(|()| list.rewind());
        }
    }

    /// False when it could not be written down. What has no words is never in the list.
    fn writes(&self, how: char, part: &Path) -> bool {
        let Ok(part) = serde_json::to_string(part) else { return true };
        let mut list = lock(&self.list);
        if list.is_none() {
            *list = self.begins().ok();
        }
        // What was whole and goes at a later start would be lost, also when the power went.
        let safe = |list: &mut File| if how == '+' { list.sync_data() } else { Ok(()) };
        list.as_mut()
            .is_some_and(|list| list.write_all(format!("{how}{part}\n").as_bytes()).and_then(|()| safe(list)).is_ok())
    }

    fn begins(&self) -> std::io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        let name = self.folder.join(Uuid::now_v7().to_string());
        let new = name.with_extension(NEW);
        let list = File::options().read(true).write(true).create_new(true).open(&new)?;
        list.try_lock()?;
        fs::rename(new, name)?;
        Ok(list)
    }
}

/// `disks`: whether other disks come and go in this folder.
fn clears(folder: &Path, disks: &dyn Fn(&Path) -> bool) {
    for name in fs::read_dir(folder).into_iter().flatten().flatten().map(|it| it.path()) {
        if name.extension().is_some_and(|it| it == NEW) {
            continue;
        }
        let Ok(mut list) = File::options().read(true).write(true).open(&name) else { continue };
        let mut lines = String::new();
        if list.try_lock().is_err() || list.read_to_string(&mut lines).is_err() {
            continue;
        }
        let of =
            |how: char| lines.lines().filter_map(move |it| serde_json::from_str::<PathBuf>(it.strip_prefix(how)?).ok());
        let kept: Vec<_> = of('+').collect();
        // On a disk that is away it waits for a later start. A folder that was deleted does not come back.
        let all = of('-').filter(|it| !kept.contains(it) && ours(it)).fold(true, |all, it| gone(&it, disks) && all);
        if all {
            _ = fs::remove_file(name);
        }
    }
}

fn ours(part: &Path) -> bool {
    let name = part.file_name().unwrap_or_default().to_string_lossy();
    let id = name.strip_prefix(".nova-").and_then(|it| it.split('.').next());
    part.is_absolute() && id.is_some_and(|it| Uuid::parse_str(it).is_ok())
}

fn gone(part: &Path, disks: &dyn Fn(&Path) -> bool) -> bool {
    if fs::remove_file(part).is_ok() || is_gone(part) {
        return true;
    }
    // Its folder is not there either. Up to the first one that is, none may be unclear.
    let missing = |it: &&Path| matches!(it.try_exists(), Ok(false));
    let there = part.ancestors().find(|it| !missing(it)).filter(|it| it.is_dir());
    there.is_some_and(|it| !disks(it))
}

/// Whether other disks come and go in this folder: what is missing there may be back tomorrow. On Windows a disk that is away
/// has no folder at all.
fn has_disks(folder: &Path) -> bool {
    let is = |it: &Path, all: &[&str]| all.iter().any(|one| it == Path::new(one));
    is(folder, &["/", "/Volumes", "/mnt", "/media", "/run/media"])
        || folder.parent().is_some_and(|it| is(it, &["/media", "/run/media"]))
}

/// That it is not there says something only while its folder is.
pub fn is_gone(part: &Path) -> bool {
    matches!(part.try_exists(), Ok(false)) && part.parent().is_some_and(Path::is_dir)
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
            clears(&self.pages.join("parts"), &|_| false);
        }

        /// The same, and in the folder with the data other disks come and go.
        fn starts_among_disks(&self) {
            clears(&self.pages.join("parts"), &|it| it == self.data.path());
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
        w.starts_among_disks();
        fs::rename(&away, &w.down).expect("back");
        assert!(left.exists());
        w.starts_among_disks();
        assert!(!left.exists(), "it was forgotten");
        assert_eq!(w.lists(), 0);
    }

    /// The person threw the folder away, and the one above it too. Its disk is there, so nothing comes back.
    #[test]
    fn a_list_goes_when_its_folder_was_deleted() {
        let w = world();
        let deep = w.down.join("deep");
        fs::create_dir(&deep).expect("a folder");
        let (one, other) = (Parts::new(&w.pages), Parts::new(&w.pages));
        (comes(&one, &w.down), comes(&other, &deep));
        drop((one, other));
        fs::remove_dir_all(&w.down).expect("gone");
        w.starts();
        assert_eq!(w.lists(), 0);
    }

    #[test]
    fn a_disk_comes_and_goes_in_these_folders_alone() {
        for there in ["/", "/Volumes", "/mnt", "/media", "/media/me", "/run/media/me"] {
            assert!(has_disks(there.as_ref()), "{there}");
        }
        for there in ["/Users/me", "/home/me/Downloads", "/Volumes/Stick", "/media/me/stick", "/run"] {
            assert!(!has_disks(there.as_ref()), "{there}");
        }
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
