//! What agents build shares the memory of this computer. Each build takes all cores for itself, for none knows of the others,
//! and eight compilers at once held 17 of 24 GB. So while memory is short only some compilers go on, the oldest at first,
//! and the others pause where they are. Nothing is ended, and nothing is asked of a build or put in its environment. They take
//! turns, for an agent ends a command that takes too long, and once there is room again all of them go on by themselves.

use crate::runs::{self, Look, Proc, Ran};
use nova_model::{Ms, files};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// So long it takes until one sees what the last change brought. Where programs come and go there are several looks in it.
const STEP: Ms = 2_000;
/// Whoever stood so long has the place of another. Most are done before, and give theirs away by themselves. Sooner it would
/// only bring all of them into the memory: then four builds held as much as without any pause.
const LONG: Ms = 30_000;
/// And so long one goes on at least.
const TURN: Ms = 10_000;
/// While somebody waits there is a look every two seconds. Longer: the computer slept.
const SLEPT: Ms = 30_000;
/// A program that began a moment ago has not started any other yet, and waits for nobody.
const YOUNG: Ms = 2_000;

/// Compilers and linkers, by the names of their files. What only starts one of them holds nothing. The one of Swift and that
/// of Visual Studio are not here: others wait for what they make for all projects together, and nobody sees when.
const COMPILE: [&str; 15] = [
    "rustc",
    "rustdoc",
    "clippy-driver",
    "cc1",
    "cc1plus",
    "cc1obj",
    "clang",
    "clang++",
    "clang-cl",
    "ld",
    "lld",
    "ld.lld",
    "ld64.lld",
    "lld-link",
    "rust-lld",
];

/// Its number and its birth.
type Name = (u32, Ms);

/// One compiler, and all that it started.
struct Build {
    /// It pauses first, so that it starts nothing meanwhile.
    all: Vec<Proc>,
    /// Others may wait for what it holds, so it never pauses.
    needed: bool,
}

impl Build {
    fn name(&self) -> Name {
        (self.all[0].id, self.all[0].born)
    }
}

/// How one stands, and since when.
#[derive(Clone, Copy)]
struct Stands {
    still: bool,
    since: Ms,
}

/// The compilers that pause now.
#[derive(Default)]
pub struct Pauses {
    /// So many go on. Nothing: all of them.
    most: Option<usize>,
    changed: Ms,
    looked: Ms,
    /// All compilers there are while memory is short.
    known: HashMap<Name, Stands>,
    /// The programs that were told to pause.
    held: HashSet<Name>,
    #[cfg(unix)]
    guard: Option<guard::Guard>,
}

impl Pauses {
    /// Looks at what `all` sessions run, and gives how many compilers wait from now on. `short`: memory is. `at`: the time of
    /// the clock, which goes on while the computer sleeps. `folder`: where a program is.
    pub fn look(
        &mut self,
        short: bool,
        look: &Look,
        all: &[&Ran],
        cores: usize,
        at: Ms,
        folder: impl Fn(u32) -> Option<PathBuf>,
    ) -> usize {
        if self.most.is_some() && !(0..SLEPT).contains(&(at - self.looked)) {
            self.ends();
        }
        self.looked = at;
        if !short && self.most.is_none() {
            return 0;
        }
        let mut builds = builds(all, runs::file);
        let old = self.most;
        if old.is_none() || at - self.changed >= STEP {
            self.most = next(old, short, builds.len(), cores);
            if self.most != old {
                self.changed = at;
            }
        }
        let Some(most) = self.most else {
            self.ends();
            return 0;
        };
        let waiting = if builds.is_empty() { vec![] } else { waiting(look, &folder) };
        builds.iter_mut().for_each(|it| it.needed = is_needed(&it.all, look, &waiting, &folder));
        self.turns(&builds, most, at);
        let still = |it: &&Build| self.known.get(&it.name()).is_some_and(|it| it.still);
        let wait: Vec<Name> =
            builds.iter().filter(still).flat_map(|it| it.all.iter().map(|it| (it.id, it.born))).collect();
        self.holds(&wait);
        builds.iter().filter(|it| self.held.contains(&it.name())).count()
    }

    /// Who goes on now. One that ends gives its place to whoever stood longest, and so does one that had its turn. `builds`:
    /// the oldest first.
    fn turns(&mut self, builds: &[Build], most: usize, at: Ms) {
        let begins = self.known.is_empty();
        self.known.retain(|name, _| builds.iter().any(|it| it.name() == *name));
        for it in builds {
            let one = self.known.entry(it.name()).or_insert(Stands { still: !begins, since: at });
            if it.needed && one.still {
                *one = Stands { still: false, since: at };
            }
        }
        let mut goes: Vec<&Build> = builds.iter().filter(|it| !self.known[&it.name()].still).collect();
        // Behind those that have to go on, and may be more than there are places.
        goes.sort_by_key(|it| !it.needed);
        let mut waits: Vec<Name> = builds.iter().map(Build::name).filter(|it| self.known[it].still).collect();
        waits.sort_by_key(|it| self.known[it].since);
        let mut waits = waits.into_iter().peekable();
        let mut turn = |name: Name, still| _ = self.known.insert(name, Stands { still, since: at });
        while goes.len() > most {
            let Some(last) = goes.pop_if(|it| !it.needed) else { return };
            turn(last.name(), true);
        }
        for _ in goes.len()..most {
            waits.next().into_iter().for_each(|it| turn(it, false));
        }
        // The youngest first, where they began together.
        let since = |it: &Name| at - self.known[it].since;
        let mut over: Vec<Name> =
            goes.iter().rev().filter(|it| !it.needed).map(|it| it.name()).filter(|it| since(it) >= TURN).collect();
        over.sort_by_key(|it| self.known[it].since);
        let pairs: Vec<_> = over.into_iter().zip(waits.filter(|it| since(it) >= LONG)).collect();
        for (over, next) in pairs {
            self.known.insert(over, Stands { still: true, since: at });
            self.known.insert(next, Stands { still: false, since: at });
        }
    }

    fn ends(&mut self) {
        self.most = None;
        self.known.clear();
        self.holds(&[]);
    }

    #[cfg(test)]
    fn stands(&self, id: u32) -> bool {
        self.held.iter().any(|it| it.0 == id)
    }

    /// These pause from now on, and no other.
    fn holds(&mut self, wait: &[Name]) {
        self.held.retain(|it| wait.contains(it) || !runs::pauses(*it, false) && runs::born(it.0) == Some(it.1));
        let new: Vec<_> = wait.iter().copied().filter(|it| !self.held.contains(it)).collect();
        #[cfg(unix)]
        if wait.is_empty() {
            self.guard = None;
        } else if !new.is_empty() && !guard::knows(&mut self.guard, wait) {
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

/// So many go on from now on. While memory is short half of the compilers, at least two, for a single one that takes long
/// would hold up all others, and never more than there are cores. It does not get fewer again when some are done: then cores
/// would stand empty. Once there is room it is twice as many with each step, until nobody waits.
fn next(most: Option<usize>, short: bool, many: usize, cores: usize) -> Option<usize> {
    match most {
        Some(it) if short => Some(it.max(many.div_ceil(2)).min(cores)),
        Some(it) => Some(it * 2).filter(|it| *it < many),
        None if short && many > 0 => Some(many.div_ceil(2).max(2).min(cores)),
        None => None,
    }
}

/// Every cargo of this computer that runs nothing, by where it builds. While one builds, all others wait for the end of it
/// when they build in the same folder. Nothing: nobody can say where.
fn waiting(look: &Look, folder: &impl Fn(u32) -> Option<PathBuf>) -> Vec<Option<PathBuf>> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_millis() as Ms);
    let place = |it: &Proc| {
        let named = names(&runs::line(it.id), &runs::environment(it.id)?)?;
        let from = folder(it.id)?;
        let place = named.map_or(from.clone(), |it| from.join(it));
        Some(files::real(&place).unwrap_or(place))
    };
    look.idle().filter(|it| now - it.born >= YOUNG && is_cargo(it.id)).map(place).collect()
}

/// The folder that the environment of a cargo names for what it makes. Nothing at all: its words name one, and nobody reads
/// those as it does.
fn names(line: &[String], with: &[u8]) -> Option<Option<String>> {
    let elsewhere =
        |it: &String| it == "-C" || ["target-dir", "--config", "--manifest-path"].iter().any(|word| it.contains(word));
    let with = || with.split(|c| *c == 0).filter(|it| it.starts_with(b"CARGO_"));
    // The newest ones have a folder of its own for what is not yet done.
    if line.iter().any(elsewhere) || with().any(|it| it.starts_with(b"CARGO_BUILD_BUILD_DIR=")) {
        return None;
    }
    Some(with().find_map(|it| {
        let it = String::from_utf8_lossy(it);
        Some(it.split_once("TARGET_DIR=")?.1.to_owned())
    }))
}

fn is_cargo(id: u32) -> bool {
    runs::file(id).is_some_and(|it| bare(&it) == "cargo")
}

/// Whether others may wait for what this one holds: the cargo over it has its folder for itself, and a compiler that makes
/// modules has the place of all projects for them. What nobody can see counts as such a one.
fn is_needed(
    build: &[Proc],
    look: &Look,
    waiting: &[Option<PathBuf>],
    folder: &impl Fn(u32) -> Option<PathBuf>,
) -> bool {
    let shares = |it: &Proc| {
        let name = runs::file(it.id).map(|it| bare(&it)).unwrap_or_default();
        // The linker of Visual Studio writes through a server that all of them have together.
        name == "link"
            || name.starts_with("clang")
                && runs::line(it.id)
                    .iter()
                    .any(|it| it.contains("-fmodules") || it.starts_with('@') || it.contains(" @"))
    };
    if build.iter().any(shares) {
        return true;
    }
    if waiting.is_empty() {
        return false;
    }
    let line = runs::line(build[0].id);
    let cargo = look.over(&build[0]).find(|it| is_cargo(it.id));
    if cargo.is_none() && !line.iter().any(|it| it.contains("--out-dir")) {
        return false;
    }
    // Where it builds, seen from where it was started: what both have in common.
    let into = line.iter().position(|it| it == "--out-dir").and_then(|at| line.get(at + 1)).map(Path::new);
    let from = cargo.and_then(|it| folder(it.id));
    let place = from.as_deref().zip(into).and_then(|(from, into)| from.ancestors().find(|it| into.starts_with(it)));
    place.is_none_or(|place| waiting.iter().any(|it| it.as_ref().is_none_or(|it| it.starts_with(place))))
}

/// The compilers of these commands, the oldest first, each with what it started: a linker belongs to the one that waits for it.
fn builds(all: &[&Ran], file: impl Fn(u32) -> Option<String>) -> Vec<Build> {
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
            build.sort_by_key(|it| (it.id != top, it.born, it.id));
            builds.push(Build { all: build, needed: false });
        }
    }
    builds.sort_by_key(|it| (it.all[0].born, it.all[0].id));
    builds
}

/// The name of a file without what stands behind it: "clang-19" is a clang.
fn bare(file: &str) -> String {
    let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.').trim_end_matches('-').to_owned()
}

fn compiles(file: &str) -> bool {
    let bare = bare(file);
    // The digit is part of it: "cc1".
    COMPILE.contains(&&*bare) || bare == "cc" && file.trim_end_matches(".exe").ends_with("cc1")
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
    pub fn knows(guard: &mut Option<Guard>, all: &[super::Name]) -> bool {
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
    use std::{
        fs,
        process::{Child, Command, Stdio},
        thread::sleep,
        time::{Duration, Instant},
    };
    use uuid::Uuid;

    /// Where a pretended program writes that it goes on.
    const HERE: &str = "NOVA_TEST_GOES_ON";
    /// And whom a pretended engine lets pause.
    const WHOM: &str = "NOVA_TEST_PAUSES";
    /// And where a pretended engine with commands of its own says that one of them pauses.
    #[cfg(windows)]
    const COMMANDS: &str = "NOVA_TEST_COMMANDS";
    /// And what a pretended cargo starts, with its words.
    const STARTS: &str = "NOVA_TEST_STARTS";
    const STEP: Ms = 3_000;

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
        if let Ok(line) = std::env::var(STARTS) {
            let mut words = line.split('\n');
            let mut it = Command::new(words.next().unwrap());
            it.args(["--exact", "pauses::tests::a_pretended_program", "--"]).args(words).env_remove(STARTS);
            _ = it.env(HERE, Path::new(&on).with_extension("child")).spawn().unwrap().wait();
            return;
        }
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
            let mut was = says();
            let until = Instant::now() + Duration::from_millis(600);
            while Instant::now() < until {
                sleep(Duration::from_millis(20));
                // While it writes there is nothing in it, and it may have paused just then.
                let now = says();
                if was.is_empty() {
                    was = now;
                } else if !now.is_empty() && now != was {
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
        let ids = |all: Vec<Build>| -> Vec<Vec<u32>> {
            all.into_iter().map(|it| it.all.into_iter().map(|it| it.id).collect()).collect()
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

    /// Measured: with fewer than there are cores the builds took twice as long, held as much, and each waited longer.
    #[test]
    fn half_of_them_go_on_but_never_fewer_than_before_and_with_room_they_come_back_by_steps() {
        let of = |many| next(None, true, many, 10).unwrap_or(0);
        assert_eq!([0, 1, 2, 3, 8, 9, 20, 80].map(of), [0, 2, 2, 2, 4, 5, 10, 10]);
        assert_eq!([1, 2, 4].map(|cores| next(None, true, 9, cores)), [Some(1), Some(2), Some(4)]);
        assert_eq!([9, 3, 0].map(|many| next(Some(5), true, many, 10)), [Some(5); 3], "the others have their places");
        assert_eq!(next(Some(5), true, 30, 10), Some(10));
        assert_eq!([4, 8, 16].map(|most| next(Some(most), false, 30, 16)), [Some(8), Some(16), None]);
        assert_eq!(next(None, false, 30, 16), None);
    }

    /// The engine's look, of programs that this test found itself. A cargo of somebody else that waits just then would let all
    /// of them go on, and on Windows the one that runs the tests is over them.
    fn look(pauses: &mut Pauses, short: bool, ran: &[&Ran], cores: usize, at: Ms) -> usize {
        pauses.look(short, &Look::now().below(std::process::id()), ran, cores, at, |_| None)
    }

    /// So many under this name, the oldest first.
    fn some(folder: &Path, name: &str, many: usize) -> Vec<Runs> {
        let one = |n| {
            // Linux counts births in hundredths of a second.
            sleep(Duration::from_millis(30));
            Runs::new(folder, name, n)
        };
        (0..many).map(one).collect()
    }

    #[test]
    fn while_memory_is_short_the_youngest_compilers_pause_and_go_on_by_themselves() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "rustc", 5);
        let other = Runs::new(folder.path(), "node", 0);
        let ran = builds(&all.iter().chain([&other]).collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let mut pauses = Pauses::default();

        assert_eq!(look(&mut pauses, false, &ran, 4, 0), 0);
        assert_eq!(who(&all), [true; 5], "there is memory, and nothing changes");

        assert_eq!(look(&mut pauses, true, &ran, 4, 0), 2);
        assert_eq!(who(&all), [true, true, true, false, false]);
        assert!(other.goes_on(), "it compiles nothing");
        // Programs come and go, and each time there is a look.
        assert_eq!(look(&mut pauses, true, &ran, 4, 100), 2);
        assert_eq!(look(&mut pauses, true, &ran, 4, STEP), 2);

        // The oldest is done, and who stood longest has its place.
        assert_eq!(look(&mut pauses, true, &ran[1..], 4, STEP + 100), 1);
        assert_eq!(who(&all)[1..], [true, true, true, false]);

        assert_eq!(look(&mut pauses, false, &ran[1..], 4, 2 * STEP), 0);
        assert_eq!(who(&all)[1..], [true; 4], "there is room again");
    }

    /// An agent ends its command after a time of its own, and one that is the oldest may wait for what never comes.
    #[test]
    fn nobody_is_always_the_one_that_waits() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "cc1plus", 5);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let mut pauses = Pauses::default();
        let (mut stood, mut longest, mut went) = ([0; 5], 0, [0; 5]);
        // Two minutes with one look in two seconds, and none of them ever ends.
        for at in (0..120_000).step_by(2_000) {
            assert_eq!(look(&mut pauses, true, &ran, 2, at), 3);
            for (n, it) in all.iter().enumerate() {
                if pauses.stands(it.child.id()) {
                    stood[n] += 2_000;
                    longest = longest.max(stood[n]);
                } else {
                    (stood[n], went[n]) = (0, went[n] + 2_000);
                }
            }
        }
        // Half a minute, and ten seconds more for the third of three that wait for two places. Sooner it would only bring all
        // of them into the memory, and most are done before.
        assert!((30_000..=40_000).contains(&longest), "one stood still for {longest} ms");
        assert!(went.iter().all(|it| (30_000..=60_000).contains(it)), "each has its share: {went:?}");
        let says: Vec<bool> = all.iter().map(|it| !pauses.stands(it.child.id())).collect();
        assert_eq!(who(&all), says, "and so it is");
    }

    #[test]
    fn one_that_is_no_command_of_an_agent_any_more_goes_on_and_so_do_all_with_the_end_of_it() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "cc1plus", 4);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        let mut pauses = Pauses::default();
        assert_eq!(look(&mut pauses, true, &ran, 2, 0), 2);
        assert_eq!(who(&all), [true, true, false, false]);
        assert_eq!(look(&mut pauses, true, &ran[..3], 2, 100), 1);
        assert_eq!(who(&all), [true, true, false, true]);
        drop(pauses);
        assert_eq!(who(&all), [true; 4]);
    }

    /// What pauses hears nothing before it goes on, and the stop of a session would wait for it and then break it off.
    #[test]
    fn one_that_pauses_ends_as_quickly_as_any_other() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "rustc", 4);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let mut pauses = Pauses::default();
        assert_eq!(look(&mut pauses, true, &ran.iter().collect::<Vec<_>>(), 2, 0), 2);
        let began = Instant::now();
        assert!(runs::stop(&ran[3]));
        assert!(began.elapsed() < Duration::from_millis(500), "it took {:?}", began.elapsed());
    }

    /// Between two looks there are two seconds while somebody waits. More: the computer slept, and what was true before it
    /// says nothing any more. A clock that was set back does not hold anybody either.
    #[test]
    fn after_a_sleep_nobody_stands_still_from_before_it() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "rustc", 4);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        for later in [8 * 3_600_000, -3_600_000] {
            let mut pauses = Pauses::default();
            assert_eq!(look(&mut pauses, true, &ran, 2, 0), 2);
            assert_eq!(look(&mut pauses, true, &ran, 2, 2_000), 2);
            assert_eq!(look(&mut pauses, false, &ran, 2, later), 0, "at the first look");
            assert_eq!(who(&all), [true; 4]);
        }
    }

    /// A cargo that starts this one with these words, in this folder.
    fn cargo(folder: &Path, place: &Path, n: usize, words: &[&str], target: Option<&Path>) -> Runs {
        fs::create_dir_all(place).unwrap();
        let rustc = folder.join(format!("rustc{}", std::env::consts::EXE_SUFFIX));
        if !rustc.exists() {
            fs::copy(std::env::current_exe().unwrap(), &rustc).unwrap();
        }
        let file = folder.join(format!("cargo{}", std::env::consts::EXE_SUFFIX));
        if !file.exists() {
            fs::copy(&rustc, &file).unwrap();
        }
        let on = folder.join(format!("cargo-{n}"));
        let mut it = Command::new(file);
        it.args(["--exact", "pauses::tests::a_pretended_program"]).env(HERE, &on).current_dir(place);
        it.env("PWD", place).env_remove("OLDPWD").env_remove("CARGO_TARGET_DIR");
        it.envs(target.map(|it| ("CARGO_TARGET_DIR", it)));
        let on = if words.is_empty() {
            on
        } else {
            it.env(STARTS, [&[rustc.to_str().unwrap()], words].concat().join("\n"));
            on.with_extension("child")
        };
        let it = Runs { child: it.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap(), on };
        let until = Instant::now() + Duration::from_secs(20);
        while !it.goes_on() {
            assert!(Instant::now() < until, "it never began");
        }
        it
    }

    /// While one cargo builds in a folder every other one waits for its end there. Its compilers hold nothing themselves, but
    /// if they stood still the other would stand still with them.
    #[test]
    fn compilers_never_pause_while_another_cargo_may_wait_for_their_folder() {
        let folder = tempfile::tempdir().unwrap();
        let root = files::real(folder.path()).unwrap();
        let [shop, site] = ["shop", "site"].map(|it| root.join(it));
        let out = |of: &Path| of.join("target/debug/deps").display().to_string();
        let all: Vec<Runs> = [&shop, &site]
            .into_iter()
            .enumerate()
            .map(|(n, it)| cargo(&root, it, n, &["--out-dir", &out(it)], None))
            .collect();
        // Each with the compiler that its cargo started.
        let ran = || -> Vec<Ran> {
            let look = Look::now();
            all.iter()
                .map(|it| runs::within(&look, Uuid::nil(), (it.child.id(), it.proc().born), true).unwrap())
                .collect()
        };
        let ran = ran();
        assert!(ran.iter().all(|it| it.all.len() == 2), "{ran:?}");
        let ran: Vec<&Ran> = ran.iter().collect();
        let pause = |at| {
            let mut pauses = Pauses::default();
            // One core, so one of the two has to wait.
            let waits = pauses.look(true, &Look::now(), &ran, 1, at, where_it_is);
            (waits, who(&all))
        };
        assert_eq!(pause(0), (1, vec![true, false]), "each has a folder of its own");
        // A third one in the folder of the second, for which nothing runs: it may wait for that one.
        let third = cargo(&root, &site.join("src"), 2, &[], None);
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { (0, vec![true, true]) } else { (1, vec![false, true]) });
        drop(third);
        // From elsewhere, and only its environment says that it builds there.
        let fourth = cargo(&root, &root.join("copy"), 3, &[], Some(&shop.join("target")));
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { (0, vec![true, true]) } else { (1, vec![true, false]) });
        drop(fourth);
        // One of which one knows that it builds somewhere else.
        let fifth = cargo(&root, &root.join("other"), 4, &[], None);
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { (0, vec![true, true]) } else { (1, vec![true, false]) });
        drop(fifth);
    }

    #[test]
    fn a_cargo_that_was_told_of_another_folder_counts_as_one_of_any_folder() {
        let of = |line: &str, with: &str| {
            let line: Vec<String> = line.split(' ').map(Into::into).collect();
            names(&line, with.replace(' ', "\0").as_bytes())
        };
        assert_eq!(of("cargo test", "PATH=/bin CARGO_HOME=/c"), Some(None));
        assert_eq!(of("cargo test", "CARGO_TARGET_DIR=/all A=b"), Some(Some("/all".into())));
        assert_eq!(of("cargo test", "CARGO_BUILD_TARGET_DIR=out"), Some(Some("out".into())));
        for line in [
            "--target-dir=/all",
            "--config x",
            "--manifest-path /shop/Cargo.toml",
            "--manifest-path=/shop/C",
            "-C /shop",
        ] {
            assert_eq!(of(&format!("cargo test {line}"), ""), None, "{line}");
        }
        assert_eq!(of("cargo test", "CARGO_BUILD_BUILD_DIR=/all"), None, "where newer ones put most of it");
    }

    /// Where a program is, as `nova-terminal` finds it out.
    fn where_it_is(id: u32) -> Option<PathBuf> {
        if cfg!(windows) {
            return None;
        }
        if cfg!(target_os = "linux") {
            return fs::read_link(format!("/proc/{id}/cwd")).ok();
        }
        let said =
            Command::new("/usr/sbin/lsof").args(["-a", "-d", "cwd", "-Fn", "-p", &id.to_string()]).output().ok()?;
        String::from_utf8_lossy(&said.stdout).lines().find_map(|it| it.strip_prefix('n')).map(Into::into)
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
        look(&mut pauses, true, &ran.iter().collect::<Vec<_>>(), 1, 0);
        fs::write(std::env::var_os(HERE).unwrap(), "paused").unwrap();
        sleep(Duration::from_secs(60));
    }

    /// No test by itself: an engine with two commands of an agent, one of which pauses.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_pretended_engine_with_commands() {
        let Some(said) = std::env::var_os(COMMANDS).map(PathBuf::from) else { return };
        let folder = said.parent().unwrap();
        let session = Uuid::now_v7().to_string();
        let line = "rustc.exe --exact pauses::tests::a_pretended_program";
        let starts = |n: usize| {
            let on = folder.join(format!("rustc-{n}")).display().to_string();
            runs::pretends(line, folder, &[(runs::SESSION.into(), session.clone()), (HERE.into(), on)]).unwrap()
        };
        let _commands = [starts(0), starts(1)];
        let mut pauses = Pauses::default();
        loop {
            let look = Look::now();
            let all = runs::all_in(&look);
            if super::builds(&all.iter().collect::<Vec<_>>(), runs::file).len() == 2 {
                assert_eq!(pauses.look(true, &look, &all.iter().collect::<Vec<_>>(), 1, 0, |_| None), 1);
                fs::write(&said, "paused").unwrap();
                sleep(Duration::from_secs(60));
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// There what agents run ends with the engine, and what pauses too: else it would keep its memory for ever.
    #[cfg(windows)]
    #[test]
    fn a_killed_engine_takes_a_compiler_that_waits_along() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("rustc.exe");
        fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        let said = folder.path().join("said");
        let mut engine = this();
        engine.args(["--exact", "pauses::tests::a_pretended_engine_with_commands"]).env(COMMANDS, &said);
        let mut engine = engine.spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while !said.exists() {
            assert!(Instant::now() < until, "it never began");
            sleep(Duration::from_millis(10));
        }
        assert!(fs::remove_file(&file).is_err(), "it runs, and Windows holds the file of what runs");
        engine.kill().unwrap();
        engine.wait().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while fs::remove_file(&file).is_err() {
            assert!(Instant::now() < until, "it is still there");
            sleep(Duration::from_millis(50));
        }
    }

    /// On Windows it takes them along.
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
