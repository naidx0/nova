//! The small pictures that are being made: a few at a time and the newest first, for that is the one somebody looks at.
//! Nothing of it outlives the window.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::time::Duration;

use super::read::{Got, Seen};

/// Reading files, and beside it the programs of the system, which can hold up nobody but each other.
const MOST: [usize; 2] = [4, 2];
/// A good film takes the system half a second. A broken one it draws for ever.
const SECONDS: u32 = 10;
/// So many wait at the most, which is more than a window shows.
const WAITS: usize = 64;
const LOOKS: Duration = Duration::from_millis(20);

type Job = Box<dyn FnOnce(&Draws) + Send>;

/// Whoever makes one has it too. The window ends it.
#[derive(Clone, Default)]
pub struct Draws(Arc<Mutex<All>>);

#[derive(Default)]
struct All {
    waits: [Vec<Job>; 2],
    at_work: [usize; 2],
    /// The programs that draw now, each with the folder that it draws into.
    run: Vec<(Child, PathBuf)>,
    over: bool,
}

impl Draws {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn soon(&self, by_the_system: bool, job: impl FnOnce(&Self) + Send + 'static) {
        let (line, mut all) = (usize::from(by_the_system), self.all());
        if all.over {
            return;
        }
        all.waits[line].push(Box::new(job));
        // Whoever scrolls past thousands looks at the last of them.
        let left = (all.waits[line].len() > WAITS).then(|| all.waits[line].remove(0));
        if all.at_work[line] == MOST[line] {
            drop(all);
            return drop(left);
        }
        all.at_work[line] += 1;
        let mine = self.clone();
        std::thread::spawn(move || {
            loop {
                let mut all = mine.all();
                let Some(job) = all.waits[line].pop() else {
                    all.at_work[line] -= 1;
                    return;
                };
                drop(all);
                // One file that nobody can read takes no place from the others.
                _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mine)));
            }
        });
    }

    /// With the window all of them end.
    pub fn end(&self) {
        let mut all = self.all();
        all.over = true;
        all.waits = Default::default();
        for (mut child, folder) in all.run.drain(..) {
            _ = child.kill();
            _ = child.wait();
            _ = std::fs::remove_dir_all(folder);
        }
    }

    /// A film and a paper as the folders of a Mac show them: no page opens for it, and nothing plays.
    pub fn by_the_system(&self, path: &Path) -> Option<Got> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        static SWEPT: Once = Once::new();
        if !cfg!(target_os = "macos") || !path.exists() {
            return None;
        }
        SWEPT.call_once(sweeps);
        let folder = std::env::temp_dir().join(format!("{NAME}{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed)));
        {
            let mut all = self.all();
            if all.over || std::fs::create_dir(&folder).is_err() {
                return None;
            }
            match nova_first::alone(|| program(path, &folder, SECONDS).spawn()) {
                Ok(child) => all.run.push((child, folder.clone())),
                Err(_) => _ = std::fs::remove_dir_all(&folder),
            }
        }
        loop {
            {
                let mut all = self.all();
                let at = all.run.iter().position(|it| it.1 == folder)?;
                if !matches!(all.run[at].0.try_wait(), Ok(None)) {
                    all.run.remove(at);
                    break;
                }
            }
            std::thread::sleep(LOOKS);
        }
        let made = std::fs::read_dir(&folder).ok().and_then(|it| it.flatten().next());
        let got = made.and_then(|it| Seen::read(&it.path(), 512).ok());
        _ = std::fs::remove_dir_all(&folder);
        got.map(Got::Picture)
    }
}

const NAME: &str = "nova-small-";

/// Its time runs in the program itself, so it ends also when nobody is left who could end it.
fn program(path: &Path, folder: &Path, seconds: u32) -> Command {
    let mut draws = Command::new("/usr/bin/qlmanage");
    draws
        .args(["-t", "-s", "512", "-o"])
        .args([folder, path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "macos")]
    // SAFETY: between the two programs it only sets a clock, which takes no memory and no lock.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut draws, move || {
            libc::alarm(seconds);
            Ok(())
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = seconds;
    draws
}

/// What windows that were killed have left.
fn sweeps() {
    for it in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let name = it.file_name();
        let whose = name.to_str().and_then(|it| it.strip_prefix(NAME)?.split_once('-')?.0.parse::<u32>().ok());
        if whose.is_some_and(|pid| !lives(pid)) {
            _ = std::fs::remove_dir_all(it.path());
        }
    }
}

#[cfg(target_os = "macos")]
fn lives(pid: u32) -> bool {
    // SAFETY: signal nought is none: it only asks whether there is such a program.
    let told = unsafe { libc::kill(pid as i32, 0) };
    told == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(not(target_os = "macos"))]
fn lives(_: u32) -> bool {
    true
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    #[test]
    fn a_film_that_never_ends_is_ended_by_its_own_clock_also_without_us() {
        let room = tempfile::tempdir().unwrap();
        let film = room.path().join("broken.mp4");
        std::fs::write(&film, b"").unwrap();
        let ended = program(&film, room.path(), 1).status().unwrap();
        assert_eq!(ended.signal(), Some(libc::SIGALRM));
    }

    #[test]
    fn what_a_killed_window_left_goes_with_the_next_picture() {
        let folder = |pid| std::env::temp_dir().join(format!("{NAME}{pid}-0"));
        // No program has a number as high as this one.
        let (dead, ours) = (folder(99_999_999), folder(std::process::id()));
        [&dead, &ours].iter().for_each(|it| std::fs::create_dir_all(it.join("x")).unwrap());
        sweeps();
        let left = (dead.exists(), ours.exists());
        _ = std::fs::remove_dir_all(ours);
        assert_eq!(left, (false, true));
    }
}
