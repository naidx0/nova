//! Files of ours that hold more than what was just said: whole, or as they were before.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// So many can write the same file at once, or have left half of one there.
const BESIDE: u32 = 100;
/// Nobody writes on one for so long.
const LEFT: Duration = Duration::from_secs(24 * 60 * 60);

/// The whole file or the one that was there before, also when the power goes.
pub fn whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    puts(file, bytes, |part| patient(|| fs::rename(part, file)))
}

/// The same for who has more to do in the moment when the new one takes its place: `takes` renames it. What it leaves goes.
pub fn puts(file: &Path, bytes: &[u8], takes: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let (mut new, part) = beside(file)?;
    let went = new.write_all(bytes).and_then(|()| settles(&new)).and_then(|()| {
        drop(new);
        takes(&part)
    });
    went.inspect_err(|_| _ = fs::remove_file(&part))
}

/// One that nobody else has. What lies there already is of somebody who writes too, or a link that leads who knows where.
fn beside(file: &Path) -> io::Result<(File, PathBuf)> {
    let mut last = io::ErrorKind::AlreadyExists.into();
    for part in halves(file) {
        match File::create_new(&part) {
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => last = why,
            new => return Ok((new?, part)),
        }
    }
    Err(last)
}

fn halves(file: &Path) -> impl Iterator<Item = PathBuf> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    (0..BESIDE)
        .map(move |n| file.with_file_name(if n == 0 { format!(".{name}.part") } else { format!(".{name}.{n}.part") }))
}

/// Takes away the halves that one of us left who was ended in the middle. A link is none of ours.
pub fn clears(file: &Path) {
    for part in halves(file) {
        let old = |it: &fs::Metadata| it.modified().is_ok_and(|it| it.elapsed().is_ok_and(|it| it > LEFT));
        if fs::symlink_metadata(&part).is_ok_and(|it| it.is_file() && old(&it)) {
            _ = fs::remove_file(part);
        }
    }
}

/// It is on the disk before whatever comes after it. A Mac has a way for only that: 1 ms, where all of it for good takes 5.
fn settles(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_BARRIERFSYNC) } != -1 {
            return Ok(());
        }
    }
    // Not every disk knows it.
    file.sync_all()
}

/// Tries for a moment what another program (one that looks for viruses, say) may be holding on to.
pub fn patient<T>(mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        match act() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && Instant::now() < until => {
                sleep(Duration::from_millis(20));
            }
            // Windows: another program has it open.
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) && Instant::now() < until => {
                sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let it = std::env::temp_dir().join(format!("nova-whole-{name}-{}", std::process::id()));
        fs::create_dir_all(&it).unwrap();
        it
    }

    /// A folder in its way is as good as a full disk: the new one cannot be written.
    #[test]
    fn what_cannot_be_written_leaves_the_one_before() {
        let folder = folder("before");
        let (file, taken) = (folder.join("all.txt"), folder.join("taken"));
        whole(&file, b"first").unwrap();
        whole(&file, b"second").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        fs::create_dir(&taken).unwrap();
        whole(&taken, b"third").unwrap_err();
        puts(&file, b"third", |_| Err(io::ErrorKind::StorageFull.into())).unwrap_err();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2, "nothing half is left");
        fs::remove_dir_all(folder).unwrap();
    }

    /// Two wrote the same one beside it, and the first put half of what the second wrote into its place.
    #[test]
    fn many_who_write_one_file_leave_it_whole() {
        let folder = folder("many");
        let file = folder.join("all.txt");
        whole(&file, &[0; 400_000]).unwrap();
        std::thread::scope(|all| {
            let writes = |n: u8| (0..60).try_for_each(|_| whole(&file, &vec![n; 400_000]));
            let writers: Vec<_> = (1..5).map(|n| all.spawn(move || writes(n))).collect();
            while !writers.iter().all(|it| it.is_finished()) {
                let it = fs::read(&file).unwrap();
                assert!(it.len() == 400_000 && it.iter().all(|n| *n == it[0]), "half of one: {}", it.len());
            }
            writers.into_iter().for_each(|it| it.join().unwrap().unwrap());
        });
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing half is left");
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_beside_it_leads_nowhere() {
        let folder = folder("link");
        let (file, theirs) = (folder.join("all.txt"), folder.join("theirs"));
        fs::write(&theirs, "theirs").unwrap();
        for link in [".all.txt.part", "all.part"] {
            std::os::unix::fs::symlink(&theirs, folder.join(link)).unwrap();
        }
        whole(&file, b"ours").unwrap();
        assert_eq!((fs::read(&file).unwrap(), fs::read(&theirs).unwrap()), (b"ours".to_vec(), b"theirs".to_vec()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_halves_of_ours_that_are_older_than_a_day_go() {
        let folder = folder("halves");
        let file = folder.join("all.txt");
        let lies = |name: &str, hours: u64| {
            let it = File::create_new(folder.join(name)).unwrap();
            it.set_modified(std::time::SystemTime::now() - Duration::from_secs(hours * 60 * 60)).unwrap();
        };
        [".all.txt.part", ".all.txt.7.part", ".all.txt.99.part"].iter().for_each(|it| lies(it, 25));
        lies(".all.txt.1.part", 23);
        let theirs =
            ["all.txt", "all.txt.part", ".all.txt.100.part", ".all.txt.x.part", ".all.txt.07.part", ".other.txt.part"];
        theirs.iter().for_each(|it| lies(it, 1_000));
        fs::create_dir(folder.join(".all.txt.2.part")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("all.txt"), folder.join(".all.txt.3.part")).unwrap();
        clears(&file);
        let mut stay: Vec<_> = theirs.iter().map(|it| it.to_string()).collect();
        stay.extend([".all.txt.1.part".into(), ".all.txt.2.part".into()]);
        #[cfg(unix)]
        stay.push(".all.txt.3.part".into());
        stay.sort();
        let mut there: Vec<_> =
            fs::read_dir(&folder).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap()).collect();
        there.sort();
        assert_eq!(there, stay);
        fs::remove_dir_all(folder).unwrap();
    }

    /// One that looks for viruses has it for a moment.
    #[cfg(windows)]
    #[test]
    fn what_another_program_holds_is_tried_again() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = folder("held");
        let file = folder.join("all.txt");
        whole(&file, b"first").unwrap();
        let held = File::options().read(true).share_mode(0).open(&file).unwrap();
        let goes = std::thread::spawn(move || {
            sleep(Duration::from_millis(300));
            drop(held);
        });
        whole(&file, b"second").unwrap();
        goes.join().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        fs::remove_dir_all(folder).unwrap();
    }
}
