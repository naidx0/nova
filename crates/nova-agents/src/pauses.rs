//! What agents build shares the memory of this computer. Each build takes all cores for itself, for none knows of the others,
//! and eight compilers at once held 17 of 24 GB. So while memory is short only the oldest compilers go on, and the younger
//! ones pause where they are. Nothing is ended, and nothing is asked of a build or put in its environment. The oldest always
//! goes on, so no build waits for ever, and once there is room again all of them go on by themselves.

use crate::runs::{self, Proc, Ran};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, Instant},
};

/// So long it takes until one sees what the last change brought. Where programs come and go there are several looks in it.
const STEP: Duration = Duration::from_secs(2);
/// When so long none of those that go on came to its end, one of them may wait for something that never comes. Then one more
/// goes on beside them.
const HANGS: Duration = Duration::from_secs(60);

/// Compilers and linkers, by the names of their files. What only starts one of them holds nothing.
const COMPILE: [&str; 17] = [
    "rustc",
    "rustdoc",
    "clippy-driver",
    "cc1",
    "cc1plus",
    "cc1obj",
    "clang",
    "clang++",
    "clang-cl",
    "swift-frontend",
    "cl",
    "ld",
    "lld",
    "ld.lld",
    "ld64.lld",
    "lld-link",
    "rust-lld",
];

/// The compilers that pause now.
#[derive(Default)]
pub struct Pauses {
    /// So many go on. Nothing: all of them.
    most: Option<usize>,
    changed: Option<Instant>,
    /// And so many more, for those that hang.
    more: usize,
    /// Who went on at the last look, and since when all of them are there.
    went: Vec<(u32, i64)>,
    since: Option<Instant>,
    /// By the number and the birth of each, with all that it started.
    held: HashSet<(u32, i64)>,
    #[cfg(unix)]
    guard: Option<guard::Guard>,
}

impl Pauses {
    /// Looks at what `all` sessions run, and gives how many compilers wait from now on. `short`: memory is.
    pub fn look(&mut self, short: bool, all: &[&Ran], cores: usize, now: Instant) -> usize {
        if !short && self.most.is_none() {
            return 0;
        }
        let builds = builds(all, runs::file);
        if self.changed.is_none_or(|it| now.saturating_duration_since(it) >= STEP) {
            let most = next(self.most, short, builds.len(), cores);
            if most != self.most {
                (self.most, self.changed) = (most, Some(now));
            }
        }
        let name = |it: &Vec<Proc>| (it[0].id, it[0].born);
        if self.most.is_none() {
            (self.more, self.since) = (0, None);
        } else if self.since.is_none() || self.went.iter().any(|went| !builds.iter().any(|it| name(it) == *went)) {
            self.since = Some(now);
        } else if self.since.is_some_and(|it| now.saturating_duration_since(it) >= HANGS) {
            (self.more, self.since) = (self.more + 1, Some(now));
        }
        let most = self.most.map_or(builds.len(), |it| (it + self.more).min(builds.len()));
        let (go, wait) = builds.split_at(most);
        self.went = go.iter().map(name).collect();
        self.holds(&wait.concat());
        wait.iter().filter(|it| self.held.contains(&name(it))).count()
    }

    /// These pause from now on, and no other.
    fn holds(&mut self, wait: &[Proc]) {
        let wait: Vec<_> = wait.iter().map(|it| (it.id, it.born)).collect();
        self.held.retain(|it| wait.contains(it) || !runs::pauses(*it, false) && runs::born(it.0) == Some(it.1));
        let new: Vec<_> = wait.iter().copied().filter(|it| !self.held.contains(it)).collect();
        #[cfg(unix)]
        if wait.is_empty() {
            self.guard = None;
        } else if !new.is_empty() && !guard::knows(&mut self.guard, &wait) {
            // Nobody would let them go on after this engine.
            self.held.retain(|it| !runs::pauses(*it, false));
            return;
        }
        self.held.extend(new.into_iter().filter(|it| runs::pauses(*it, true)));
    }
}

impl Drop for Pauses {
    fn drop(&mut self) {
        self.holds(&[]);
    }
}

/// So many go on from now on. While memory is short first half as many as there are cores, then a quarter, and never none.
/// Then twice as many with each step, until nobody waits.
fn next(most: Option<usize>, short: bool, many: usize, cores: usize) -> Option<usize> {
    match most {
        Some(_) if short => Some((cores / 4).max(1)),
        None if short && many > 0 => Some((cores / 2).max(1)),
        None => None,
        Some(it) => Some(it * 2).filter(|it| *it < many),
    }
}

/// The compilers of these commands, the oldest first, each with what it started: a linker belongs to the one that waits for it.
fn builds(all: &[&Ran], file: impl Fn(u32) -> Option<String>) -> Vec<Vec<Proc>> {
    let mut builds = vec![];
    for ran in all {
        let by_id: HashMap<u32, &Proc> = ran.all.iter().map(|it| (it.id, it)).collect();
        let compile: HashSet<u32> =
            ran.all.iter().map(|it| it.id).filter(|id| file(*id).is_some_and(|it| compiles(&it))).collect();
        // The one furthest up that compiles.
        let of = |it: &Proc| {
            let up = std::iter::successors(Some(it), |it| by_id.get(&it.parent).copied()).take(64);
            up.filter(|it| compile.contains(&it.id)).last().map(|it| it.id)
        };
        let mut each: HashMap<u32, Vec<Proc>> = HashMap::new();
        for it in &ran.all {
            if let Some(top) = of(it) {
                each.entry(top).or_default().push(*it);
            }
        }
        for (top, mut build) in each {
            // Who leads a group was started by a shell that somebody types into. That shell takes one that pauses for one that
            // was put aside, and does not let it go on.
            if cfg!(unix) && by_id[&top].group == top {
                continue;
            }
            // It pauses first, so that it starts nothing meanwhile.
            build.sort_by_key(|it| (it.id != top, it.born, it.id));
            builds.push(build);
        }
    }
    builds.sort_by_key(|it| (it[0].born, it[0].id));
    builds
}

fn compiles(file: &str) -> bool {
    let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    // "clang-19"
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.').trim_end_matches('-');
    COMPILE.contains(&name) || COMPILE.contains(&bare)
}

/// Lets them go on when the engine cannot any more.
#[cfg(unix)]
mod guard {
    use std::{
        io::{self, Write as _},
        os::unix::process::CommandExt as _,
        process::{Child, Command, Stdio},
    };

    pub struct Guard(Child);

    /// It knows them all by their numbers, the last line counts. Only the engine holds the writing end, so with its end this
    /// one hears the end of the pipe.
    const DOES: &str = r#"while read -r all; do held=$all; done; [ -z "$held" ] || kill -CONT $held"#;

    /// Whether it knows that these pause.
    pub fn knows(guard: &mut Option<Guard>, all: &[(u32, i64)]) -> bool {
        let line = all.iter().map(|it| it.0.to_string()).collect::<Vec<_>>().join(" ") + "\n";
        // It may have been ended by somebody.
        (0..2).any(|_| {
            if guard.is_none() {
                *guard = begins().ok();
            }
            let told = guard.as_mut().and_then(|it| it.0.stdin.as_mut()?.write_all(line.as_bytes()).ok());
            if told.is_none() {
                *guard = None;
            }
            told.is_some()
        })
    }

    fn begins() -> io::Result<Guard> {
        let mut it = Command::new("/bin/sh");
        it.args(["-c", DOES]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        Ok(Guard(nova_first::alone(|| it.spawn())?))
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            drop(self.0.stdin.take());
            _ = self.0.wait();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::runs::Proc;
    use std::{
        fs,
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        thread::sleep,
        time::Duration,
    };
    use uuid::Uuid;

    /// Where a pretended program writes that it goes on.
    const HERE: &str = "NOVA_TEST_GOES_ON";
    /// And whom a pretended engine lets pause.
    const WHOM: &str = "NOVA_TEST_PAUSES";
    const STEP: Duration = Duration::from_secs(3);

    fn this() -> Command {
        let mut it = Command::new(std::env::current_exe().unwrap());
        it.stdout(Stdio::null()).stderr(Stdio::null());
        it
    }

    /// No test by itself: what the others start.
    #[test]
    fn a_pretended_program() {
        let Some(on) = std::env::var_os(HERE) else { return };
        let until = Instant::now() + Duration::from_secs(60);
        for n in 0u64.. {
            fs::write(&on, n.to_string()).unwrap();
            if Instant::now() > until {
                return;
            }
            sleep(Duration::from_millis(10));
        }
    }

    /// One that runs under this name, and says all the time that it goes on.
    struct Runs {
        child: Child,
        on: PathBuf,
    }

    impl Runs {
        fn new(folder: &Path, name: &str, n: usize) -> Self {
            let file = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if !file.exists() {
                fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
            }
            let on = folder.join(format!("{name}-{n}"));
            let mut it = Command::new(file);
            it.args(["--exact", "pauses::tests::a_pretended_program"]).env(HERE, &on);
            let child = it.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let it = Self { child, on };
            let until = Instant::now() + Duration::from_secs(20);
            while !it.goes_on() {
                assert!(Instant::now() < until, "it never began");
            }
            it
        }

        fn proc(&self) -> Proc {
            let id = self.child.id();
            Proc { id, parent: std::process::id(), group: 1, born: runs::born(id).unwrap() }
        }

        fn goes_on(&self) -> bool {
            let says = || fs::read_to_string(&self.on).unwrap_or_default();
            let was = says();
            let until = Instant::now() + Duration::from_millis(600);
            while Instant::now() < until {
                sleep(Duration::from_millis(20));
                // While it writes there is nothing in it.
                let now = says();
                if !now.is_empty() && !was.is_empty() && now != was {
                    return true;
                }
            }
            false
        }
    }

    impl Drop for Runs {
        fn drop(&mut self) {
            _ = self.child.kill();
            _ = self.child.wait();
        }
    }

    /// Each in a command of its own, as of so many agents, the first born first.
    fn builds(all: &[&Runs]) -> Vec<Ran> {
        let one = |(n, it): (usize, &&Runs)| {
            let mut it = it.proc();
            it.group = u32::MAX - n as u32;
            Ran { session: Uuid::now_v7(), ..Ran::of(it) }
        };
        all.iter().enumerate().map(one).collect()
    }

    fn who(all: &[Runs]) -> Vec<bool> {
        all.iter().map(Runs::goes_on).collect()
    }

    /// By the number of each: who started it, its group, its birth and its file.
    fn tree(all: &[(u32, u32, u32, i64, &'static str)]) -> (Ran, HashMap<u32, String>) {
        let one = |it: &(u32, u32, u32, i64, &str)| Proc { id: it.0, parent: it.1, group: it.2, born: it.3 };
        let ran = Ran { all: all.iter().map(one).collect(), ..Ran::of(one(&all[0])) };
        (ran, all.iter().map(|it| (it.0, it.4.to_owned())).collect())
    }

    #[test]
    fn a_compiler_is_one_with_its_linker_and_none_that_a_shell_looks_after_pauses() {
        let (one, files) = tree(&[
            (10, 9, 10, 1, "/bin/zsh"),
            (11, 10, 10, 2, "/x/cargo"),
            (12, 11, 10, 5, "/x/bin/rustc"),
            (13, 12, 10, 6, "/usr/bin/clang"),
            (14, 13, 10, 7, "/usr/bin/ld"),
            (15, 11, 10, 3, "/usr/lib/llvm/bin/clang-19"),
            // They typed it into a shell of their own.
            (16, 10, 16, 4, "/x/bin/rustc"),
            (17, 11, 10, 4, "/x/bin/cargo-nextest"),
        ]);
        let ids = |all: Vec<Vec<Proc>>| -> Vec<Vec<u32>> {
            all.into_iter().map(|it| it.into_iter().map(|it| it.id).collect()).collect()
        };
        let mut wanted = vec![vec![15], vec![12, 13, 14]];
        if cfg!(windows) {
            // Nothing leads a group there, and no shell looks after another program.
            wanted.insert(1, vec![16]);
        }
        assert_eq!(ids(super::builds(&[&one], |id| files.get(&id).cloned())), wanted);
        let is = ["C:/x/RUSTC.EXE", "/x/cc1plus", "/x/ld64.lld", "/x/clippy-driver", "/x/clang++-18"];
        assert_eq!(is.map(compiles), [true; 5]);
        assert_eq!(["/x/clangd", "/x/rust-analyzer", "/x/node", "/x/gcc-13", ""].map(compiles), [false; 5]);
    }

    #[test]
    fn a_large_computer_keeps_a_quarter_of_its_cores_and_lets_them_come_back_by_steps() {
        let step = |most, short| next(most, short, 30, 16);
        assert_eq!([None, Some(8), Some(4)].map(|it| step(it, true)), [Some(8), Some(4), Some(4)]);
        assert_eq!([Some(4), Some(8), Some(16), None].map(|it| step(it, false)), [Some(8), Some(16), None, None]);
        assert_eq!(next(None, true, 0, 16), None, "nobody builds");
        assert_eq!(next(None, true, 3, 1), Some(1));
    }

    #[test]
    fn while_memory_is_short_the_youngest_compilers_pause_and_go_on_by_themselves() {
        let folder = tempfile::tempdir().unwrap();
        let all: Vec<_> = (0..4)
            .map(|n| {
                // Linux counts births in hundredths of a second.
                sleep(Duration::from_millis(30));
                Runs::new(folder.path(), "rustc", n)
            })
            .collect();
        let other = Runs::new(folder.path(), "node", 0);
        let ran = builds(&all.iter().chain([&other]).collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let (mut pauses, now) = (Pauses::default(), Instant::now());

        assert_eq!(pauses.look(false, &ran, 4, now), 0);
        assert_eq!(who(&all), [true; 4], "there is memory, and nothing changes");

        assert_eq!(pauses.look(true, &ran, 4, now), 2);
        assert_eq!(who(&all), [true, true, false, false], "half as many as there are cores");
        assert!(other.goes_on(), "it compiles nothing");
        // Programs come and go, and each time there is a look.
        assert_eq!(pauses.look(true, &ran, 4, now), 2, "at once again it is the same look");

        assert_eq!(pauses.look(true, &ran, 4, now + STEP), 3);
        assert_eq!(pauses.look(true, &ran, 4, now + 2 * STEP), 3);
        assert_eq!(who(&all), [true, false, false, false], "the oldest always goes on");

        // The oldest is done, so the next one is the oldest.
        assert_eq!(pauses.look(true, &ran[1..], 4, now + 3 * STEP), 2);
        assert_eq!(who(&all)[1..], [true, false, false]);

        assert_eq!(pauses.look(false, &ran[1..], 4, now + 4 * STEP), 1);
        assert_eq!(pauses.look(false, &ran[1..], 4, now + 5 * STEP), 0);
        assert_eq!(who(&all)[1..], [true; 3], "there is room again");
    }

    /// One that waits for its input, or for something else that never comes, is the oldest one day.
    #[test]
    fn behind_one_that_never_ends_the_others_do_not_wait_for_ever() {
        let folder = tempfile::tempdir().unwrap();
        let all: Vec<_> = (0..3)
            .map(|n| {
                sleep(Duration::from_millis(30));
                Runs::new(folder.path(), "rustc", n)
            })
            .collect();
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let (mut pauses, now) = (Pauses::default(), Instant::now());
        let after = |seconds| now + Duration::from_secs(seconds);
        assert_eq!(pauses.look(true, &ran, 2, now), 2);
        assert_eq!(pauses.look(true, &ran, 2, after(55)), 2);
        assert_eq!(pauses.look(true, &ran, 2, after(65)), 1, "for a minute none came to its end");
        assert_eq!(who(&all), [true, true, false]);
        // That one ends, and the next has its place at once.
        let left = [ran[0], ran[2]];
        assert_eq!(pauses.look(true, &left, 2, after(100)), 0);
        assert!(all[2].goes_on());
        // While they do come to their end it stays as it is.
        assert_eq!(pauses.look(true, &ran, 2, after(110)), 1);
        assert_eq!(pauses.look(true, &ran, 2, after(155)), 1);
    }

    #[test]
    fn one_that_is_no_command_of_an_agent_any_more_goes_on_and_so_do_all_with_the_end_of_it() {
        let folder = tempfile::tempdir().unwrap();
        let all: Vec<_> = (0..3)
            .map(|n| {
                sleep(Duration::from_millis(30));
                Runs::new(folder.path(), "cc1plus", n)
            })
            .collect();
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let (mut pauses, now) = (Pauses::default(), Instant::now());
        assert_eq!(pauses.look(true, &ran, 2, now), 2);
        assert_eq!(who(&all), [true, false, false]);
        assert_eq!(pauses.look(true, &ran[..2], 2, now), 1);
        assert_eq!(who(&all), [true, false, true]);
        drop(pauses);
        assert_eq!(who(&all), [true; 3]);
    }

    /// No test by itself: an engine that lets one pause and is ended before it can let it go on.
    #[test]
    fn a_pretended_engine() {
        let Ok(whom) = std::env::var(WHOM) else { return };
        let one = |it: &str| {
            let id = it.parse().unwrap();
            Ran::of(Proc { id, parent: 1, group: 1, born: runs::born(id).unwrap() })
        };
        let ran: Vec<Ran> = whom.split(' ').map(one).collect();
        let mut pauses = Pauses::default();
        pauses.look(true, &ran.iter().collect::<Vec<_>>(), 2, Instant::now());
        fs::write(std::env::var_os(HERE).unwrap(), "paused").unwrap();
        sleep(Duration::from_secs(60));
    }

    /// On Windows what agents run ends with the engine.
    #[cfg(unix)]
    #[test]
    fn a_killed_engine_leaves_no_compiler_that_waits_for_ever() {
        let folder = tempfile::tempdir().unwrap();
        let all: Vec<_> = (0..2)
            .map(|n| {
                sleep(Duration::from_millis(30));
                Runs::new(folder.path(), "rustc", n)
            })
            .collect();
        let said = folder.path().join("said");
        let whom = format!("{} {}", all[0].child.id(), all[1].child.id());
        let mut engine = this();
        engine.args(["--exact", "pauses::tests::a_pretended_engine"]).env(WHOM, whom).env(HERE, &said);
        let mut engine = engine.spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while !said.exists() {
            assert!(Instant::now() < until, "it never began");
            sleep(Duration::from_millis(10));
        }
        assert_eq!(who(&all), [true, false]);
        engine.kill().unwrap();
        engine.wait().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !all[1].goes_on() {
            assert!(Instant::now() < until, "it waits for ever");
        }
    }
}
