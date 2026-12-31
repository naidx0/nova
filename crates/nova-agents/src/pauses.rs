//! What agents build shares the memory of this computer. Each build takes all cores for itself, for none knows of the others,
//! and eight compilers at once held 17 of 24 GB. So while memory is short only the oldest compilers go on, and the younger
//! ones pause where they are. Nothing is ended, and nothing is asked of a build or put in its environment. The oldest always
//! goes on, so no build waits for ever, and once there is room again all of them go on by themselves.

use crate::runs::{self, Ran};
use std::time::Instant;

/// The compilers that pause now.
#[derive(Default)]
pub struct Pauses {}

impl Pauses {
    /// Looks at what `all` sessions run, and gives how many compilers wait from now on. `short`: memory is.
    pub fn look(&mut self, _short: bool, _all: &[&Ran], _cores: usize, _now: Instant) -> usize {
        0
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
