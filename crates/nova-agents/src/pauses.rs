//! What agents build shares the memory of this computer. Each build takes all cores for itself, for none knows of the others,
//! and eight compilers at once held 17 of 24 GB. So while memory is short only some compilers go on, the oldest at first,
//! and the others pause where they are. Nothing is ended, and nothing is asked of a build or put in its environment. They take
//! turns, for an agent ends a command that takes too long, and once there is room again all of them go on by themselves.

use crate::runs::{self, Look, Proc, Ran};
use nova_model::{Ms, files};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// So long it takes until one sees what the last change brought. Where programs come and go there are several looks in it.
const STEP: Ms = 2_000;
/// A command that stood so much longer than another has the place of that one, and so has a compiler that stood so long. Most are done before, and give theirs away by themselves. Sooner it would
/// only bring all of them into the memory: then four builds held as much as without any pause.
const LONG: Ms = 30_000;
/// And so long one goes on at least.
const TURN: Ms = 10_000;
/// While somebody waits there is a look every two seconds. Longer: the computer slept.
const SLEPT: Ms = 30_000;
/// Without an answer for so long all go on.
const ANSWERS: Duration = Duration::from_secs(2);
/// And when the engine says nothing for so long: it cannot read who runs for whom.
const SILENT: Duration = Duration::from_secs(10);
/// A program that began a moment ago has not started any other yet, and waits for nobody.
const YOUNG: Ms = 2_000;

/// Compilers and linkers, by the names of their files. What only starts one of them holds nothing. The one of Swift and that
/// of Visual Studio are not here: others wait for what they make for all projects together, and nobody sees when. Below
/// `rustdoc` run tests, and one that measures time would fail.
const COMPILE: [&str; 14] = [
    "rustc",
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

/// Its number, and what tells it from a later one with that number.
type Name = (u32, i64);

/// One compiler, and all that it started.
#[derive(Clone)]
struct Build {
    /// It pauses first, so that it starts nothing meanwhile.
    all: Vec<Name>,
    /// The command of an agent that it belongs to.
    of: Name,
    /// The groups that somebody has to keep tied while it pauses.
    #[cfg_attr(windows, allow(dead_code, reason = "Windows has none"))]
    groups: Vec<u32>,
    /// Others may wait for what it holds, or nobody would let it go on after this engine. So it never pauses.
    needed: bool,
}

impl Build {
    fn name(&self) -> Name {
        self.all[0]
    }
}

/// What one look at the computer found.
#[derive(Default)]
struct Seen {
    /// The oldest first.
    builds: Vec<Build>,
    /// All commands of agents, also those that compile nothing just now.
    commands: HashSet<Name>,
}

/// How one stands, and since when.
#[derive(Clone, Copy)]
struct Stands {
    still: bool,
    since: Ms,
}

/// How long a command stood in all, with nothing of it that went on, and whether it does now.
#[derive(Clone, Copy, Default)]
struct Stood {
    long: Ms,
    still: bool,
}

/// The compilers that pause now.
#[derive(Default)]
struct Pauses {
    /// So many go on. Nothing: all of them.
    most: Option<usize>,
    changed: Ms,
    looked: Ms,
    /// All compilers there are while memory is short.
    known: HashMap<Name, Stands>,
    /// The commands that stood, for as long as they are there: a build is many compilers one after the other.
    stood: HashMap<Name, Stood>,
    /// The programs that were told to pause.
    held: HashSet<Name>,
    #[cfg(unix)]
    guard: Option<guard::Guard>,
    #[cfg(unix)]
    ties: HashMap<u32, guard::Tie>,
}

impl Pauses {
    /// Gives how many compilers wait from now on. `short`: memory is. `at`: the time of the clock, which goes on while the
    /// computer sleeps.
    fn look(&mut self, short: bool, seen: &Seen, cores: usize, at: Ms) -> usize {
        if self.most.is_some() && !(0..SLEPT).contains(&(at - self.looked)) {
            self.ends();
        }
        let passed = if self.most.is_some() { at - self.looked } else { 0 };
        self.looked = at;
        self.stood.retain(|it, _| seen.commands.contains(it));
        let builds = &seen.builds;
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
        self.turns(builds, most, at, passed);
        let wait: Vec<&Build> =
            builds.iter().filter(|it| self.known.get(&it.name()).is_some_and(|it| it.still)).collect();
        self.holds(&wait);
        wait.iter().filter(|it| self.held.contains(&it.name())).count()
    }

    /// Who goes on now. One that ends gives its place to the command that stood longest, and so does one that had its turn.
    /// `passed`: since the last time.
    fn turns(&mut self, builds: &[Build], most: usize, at: Ms, passed: Ms) {
        self.stood.values_mut().filter(|it| it.still).for_each(|it| it.long += passed);
        let begins = self.known.is_empty();
        self.known.retain(|name, _| builds.iter().any(|it| it.name() == *name));
        for it in builds {
            let one = self.known.entry(it.name()).or_insert(Stands { still: !begins, since: at });
            if it.needed && one.still {
                *one = Stands { still: false, since: at };
            }
        }
        let stood: HashMap<Name, Ms> = self.stood.iter().map(|(name, it)| (*name, it.long)).collect();
        let long = |it: &Build| stood.get(&it.of).copied().unwrap_or(0);
        let needed = builds.iter().filter(|it| it.needed).count();
        let places = places(most, needed);
        let may = |it: &&Build| !it.needed;
        let (mut waits, mut goes): (Vec<&Build>, Vec<&Build>) =
            builds.iter().filter(may).partition(|it| self.known[&it.name()].still);
        // Who stood least pauses first, and the youngest of those.
        goes.sort_by_key(|it| Reverse(long(it)));
        for it in goes.split_off(places.min(goes.len())) {
            self.known.insert(it.name(), Stands { still: true, since: at });
        }
        let since = |known: &HashMap<Name, Stands>, it: &Build| at - known[&it.name()].since;
        // Not first a command of which nothing goes on: measured, that brings all builds into the memory at once.
        waits.sort_by_key(|it| (Reverse(long(it)), Reverse(since(&self.known, it))));
        let free = places.saturating_sub(goes.len()).min(waits.len());
        for next in waits.drain(..free) {
            self.known.insert(next.name(), Stands { still: false, since: at });
            goes.push(next);
        }
        // The youngest first, where they began together.
        let mut over: Vec<&Build> = goes.into_iter().filter(|it| since(&self.known, it) >= TURN).rev().collect();
        over.sort_by_key(|it| (long(it), Reverse(since(&self.known, it))));
        let mut pairs = vec![];
        for next in waits {
            let more = |it: &Build| long(next) - long(it);
            let gives = |it: &&Build| more(it) >= LONG || since(&self.known, next) >= LONG && more(it) >= 0;
            if let Some(n) = over.iter().position(gives) {
                pairs.push((over.remove(n).name(), next.name()));
            }
        }
        for (over, next) in pairs {
            self.known.insert(over, Stands { still: true, since: at });
            self.known.insert(next, Stands { still: false, since: at });
        }
        self.stood.values_mut().for_each(|it| it.still = false);
        for it in builds {
            let still = builds.iter().filter(|one| one.of == it.of).all(|one| self.known[&one.name()].still);
            self.stood.entry(it.of).or_default().still = still;
        }
    }

    fn ends(&mut self) {
        self.most = None;
        self.known.clear();
        self.stood.values_mut().for_each(|it| it.still = false);
        self.holds(&[]);
    }

    #[cfg(test)]
    fn stands(&self, id: u32) -> bool {
        self.held.iter().any(|it| it.0 == id)
    }

    /// These pause from now on, and no other.
    fn holds(&mut self, wait: &[&Build]) {
        #[cfg(unix)]
        let wait: Vec<&&Build> = {
            let tied = |it: &&&Build| it.groups.iter().all(|group| guard::ties(&mut self.ties, *group));
            wait.iter().filter(tied).collect()
        };
        let names: Vec<Name> = wait.iter().flat_map(|it| it.all.iter().copied()).collect();
        self.held.retain(|it| names.contains(it) || !runs::pauses(*it, false) && runs::ticks(it.0) == Some(it.1));
        let new: Vec<_> = names.iter().copied().filter(|it| !self.held.contains(it)).collect();
        #[cfg(unix)]
        {
            // Whoever still pauses keeps its tie.
            self.ties.retain(|group, _| wait.iter().any(|it| it.groups.contains(group)));
            if names.is_empty() {
                self.guard = None;
            } else if !new.is_empty() && !guard::knows(&mut self.guard, &names) {
                // Nobody would let them go on after this engine.
                self.held.retain(|it| !runs::pauses(*it, false));
                return;
            }
        }
        self.held.extend(new.into_iter().filter(|it| runs::pauses(*it, true)));
    }
}

impl Drop for Pauses {
    fn drop(&mut self) {
        self.holds(&[]);
    }
}

/// Where a program is.
pub type Folder = fn(u32) -> Option<PathBuf>;

/// One look of the engine.
pub struct Asked {
    pub short: bool,
    pub look: Arc<Look>,
    /// What the sessions of this engine run.
    pub all: Vec<Ran>,
    /// The time of the clock.
    pub at: Ms,
    pub folder: Folder,
    /// Called when some begin to wait, for then the next look has to come soon.
    pub tells: Box<dyn FnOnce() + Send>,
}

enum Heard {
    Look(Asked),
    Seen(Seen, Asked),
    /// Nobody can say any more who runs for whom.
    Nothing,
    End,
}

/// Lets compilers pause on a thread of its own. Who they wait for is asked of the disk, and one of the network that is gone
/// never answers: then all go on, and nobody who asks for a look waits for it.
#[derive(Default)]
pub struct Pausing {
    to: Mutex<Option<Sender<Heard>>>,
    now: Arc<Now>,
}

#[derive(Default)]
struct Now {
    waits: AtomicU32,
    /// Somebody waits, or it is not yet known.
    busy: AtomicBool,
}

impl Pausing {
    /// Comes back at once.
    pub fn look(&self, short: bool, asked: impl FnOnce() -> Asked) {
        if !short && !self.now.busy.load(SeqCst) {
            return;
        }
        let mut to = self.to.lock().unwrap_or_else(PoisonError::into_inner);
        if to.is_none() {
            *to = begins(self.now.clone());
        }
        if let Some(to) = &*to {
            self.now.busy.store(true, SeqCst);
            _ = to.send(Heard::Look(asked()));
        }
    }

    /// How many compilers wait.
    pub fn waits(&self) -> u32 {
        self.now.waits.load(SeqCst)
    }

    /// All go on.
    pub fn lets_go(&self) {
        if let Some(to) = &*self.to.lock().unwrap_or_else(PoisonError::into_inner) {
            _ = to.send(Heard::Nothing);
        }
    }
}

impl Drop for Pausing {
    fn drop(&mut self) {
        if let Some(to) = self.to.get_mut().unwrap_or_else(PoisonError::into_inner) {
            _ = to.send(Heard::End);
        }
    }
}

/// Without a thread nobody pauses.
fn begins(now: Arc<Now>) -> Option<Sender<Heard>> {
    let ((to, heard), (asks, asked)) = (channel(), channel::<Asked>());
    let back = to.clone();
    let sees = move || {
        for it in asked {
            let seen = sees(&it.look, &it.all.iter().collect::<Vec<_>>(), it.folder);
            if back.send(Heard::Seen(seen, it)).is_err() {
                return;
            }
        }
    };
    let named = |name: &str| thread::Builder::new().name(name.into());
    named("nova-pauses-asks").spawn(sees).ok()?;
    named("nova-pauses").spawn(move || keeps(&heard, &asks, &now)).ok()?;
    Some(to)
}

fn keeps(heard: &Receiver<Heard>, asks: &Sender<Asked>, now: &Now) {
    let cores = thread::available_parallelism().map_or(1, |it| it.get());
    let (mut pauses, mut last) = (Pauses::default(), Instant::now());
    // Since when there is no answer, and whether that is too long.
    let mut open: Option<(Instant, bool)> = None;
    loop {
        let answer = open.filter(|it| !it.1).map(|it| it.0 + ANSWERS);
        let until = answer.into_iter().chain(pauses.most.map(|_| last + SILENT)).min();
        let next = match until {
            Some(until) => heard.recv_timeout(until.saturating_duration_since(Instant::now())),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut tells = None;
        let waits = match next {
            Ok(Heard::Look(it)) => {
                last = Instant::now();
                if open.is_none() && asks.send(it).is_ok() {
                    open = Some((last, false));
                }
                continue;
            }
            Ok(Heard::Seen(seen, it)) => {
                let late = open.take().is_none_or(|it| it.1);
                tells = Some(it.tells);
                if late { 0 } else { pauses.look(it.short, &seen, cores, it.at) }
            }
            Ok(Heard::Nothing) | Err(RecvTimeoutError::Timeout) => {
                pauses.ends();
                open = open.map(|it| (it.0, true));
                0
            }
            Ok(Heard::End) | Err(RecvTimeoutError::Disconnected) => return,
        };
        now.busy.store(pauses.most.is_some() || open.is_some(), SeqCst);
        if now.waits.swap(waits as u32, SeqCst) == 0
            && waits > 0
            && let Some(tells) = tells
        {
            tells();
        }
    }
}

/// Everything that has to be asked of other programs and of the disk.
fn sees(look: &Look, all: &[&Ran], folder: impl Fn(u32) -> Option<PathBuf>) -> Seen {
    let name = |id: u32| Some((id, runs::ticks(id)?));
    let commands = all.iter().filter_map(|it| name(it.root.id)).collect();
    let builds: Vec<(&Ran, Vec<Proc>)> = builds(all, runs::file);
    // What went on by itself is nobody's command any more: a server that an agent's build started works for the person too.
    let hangs = |it: &&(&Ran, Vec<Proc>)| look.hangs_on(&it.1[0], std::process::id());
    let builds: Vec<_> = builds.iter().filter(hangs).collect();
    let waiting = if builds.is_empty() { vec![] } else { waiting(look, &folder) };
    let one = |(ran, all): &(&Ran, Vec<Proc>)| {
        let top = name(all[0].id)?;
        let rest = all[1..].iter().filter_map(|it| name(it.id));
        let groups = look.ties(all);
        let needed = groups.is_none() || is_needed(all, look, &waiting, &folder);
        let of = name(ran.root.id)?;
        Some(Build { all: [top].into_iter().chain(rest).collect(), of, groups: groups.unwrap_or_default(), needed })
    };
    Seen { builds: builds.into_iter().filter_map(one).collect(), commands }
}

/// So many of those that nobody waits for go on. What others wait for goes on whatever the number is, and could take all
/// places for as long as a build is long.
fn places(most: usize, needed: usize) -> usize {
    most.saturating_sub(needed).max(most.div_ceil(4))
}

/// So many go on from now on. While memory is short one for each core, and never fewer: a compiler that stands keeps its place in
/// its cargo, which starts no other for it, and a build alone has no more than there are cores. So nothing of it ever pauses.
/// Once there is room it is twice as many with each step, until nobody waits.
fn next(most: Option<usize>, short: bool, many: usize, cores: usize) -> Option<usize> {
    match most {
        Some(_) if short => Some(cores),
        Some(it) => Some(it * 2).filter(|it| *it < many),
        None => Some(cores).filter(|it| short && *it < many),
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
    // Where the clock was set back one may be born later than now.
    look.idle().filter(|it| !(0..YOUNG).contains(&(now - it.born)) && is_cargo(it.id)).map(place).collect()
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
fn builds<'a>(all: &[&'a Ran], file: impl Fn(u32) -> Option<String>) -> Vec<(&'a Ran, Vec<Proc>)> {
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
            builds.push((*ran, build));
        }
    }
    builds.sort_by_key(|it| (it.1[0].born, it.1[0].id));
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
        collections::{HashMap, hash_map::Entry},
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

    /// One in a group of a command that only waits. It is a child of the engine, so the group stays tied to its session when
    /// the shell ends that began it. Else the system would end all of the group with SIGHUP, because one in it stands still.
    pub struct Tie(Child);

    /// Whether there is one in this group.
    pub fn ties(all: &mut HashMap<u32, Tie>, group: u32) -> bool {
        // It may have been ended together with its group.
        if all.get_mut(&group).is_some_and(|it| !matches!(it.0.try_wait(), Ok(None))) {
            all.remove(&group);
        }
        if let Entry::Vacant(none) = all.entry(group) {
            let mut it = Command::new("/bin/sh");
            it.args(["-c", "read -r end"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            let Ok(it) = nova_first::alone(|| it.process_group(group as i32).spawn()) else { return false };
            none.insert(Tie(it));
        }
        true
    }

    impl Drop for Tie {
        /// Not by a word: where somebody made its whole group stand still it hears none, and all that pause would wait with it.
        fn drop(&mut self) {
            _ = self.0.kill();
            _ = self.0.wait();
        }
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
    #[cfg(windows)]
    use crate::process::Tree;
    #[cfg(unix)]
    use std::process::Child;
    use std::{
        fs,
        process::{Command, Stdio},
        thread::sleep,
    };
    use uuid::Uuid;

    /// Where a pretended program writes that it goes on.
    const HERE: &str = "NOVA_TEST_GOES_ON";
    /// And where a pretended engine says which two it started.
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

    /// As an agent starts it: on Windows all of that is in a job, and nothing else pauses there.
    fn starts(it: Command) -> Child {
        #[cfg(windows)]
        return Child::of(it, true);
        #[cfg(unix)]
        outside(it)
    }

    /// As what runs in a program of the Store of Windows, for that is in no job of Nova.
    fn outside(mut it: Command) -> Child {
        it.stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        return Child::of(it, false);
        #[cfg(unix)]
        it.spawn().unwrap()
    }

    #[cfg(windows)]
    struct Child(tokio::process::Child, #[allow(dead_code, reason = "held for its end")] Option<Arc<Tree>>);

    #[cfg(windows)]
    impl Child {
        fn of(mut it: Command, in_a_job: bool) -> Self {
            static ROOM: std::sync::LazyLock<tokio::runtime::Runtime> =
                std::sync::LazyLock::new(|| tokio::runtime::Runtime::new().unwrap());
            let _in = ROOM.enter();
            it.stdout(Stdio::null()).stderr(Stdio::null());
            let it = tokio::process::Command::from(it).spawn().unwrap();
            let job = in_a_job.then(|| Arc::new(Tree::apart(&it).unwrap()));
            job.iter().for_each(|it| _ = runs::begins(Some(Uuid::now_v7()), it));
            Self(it, job)
        }

        fn id(&self) -> u32 {
            self.0.id().unwrap()
        }

        fn kill(&mut self) -> std::io::Result<()> {
            self.0.start_kill()
        }

        fn wait(&mut self) -> std::io::Result<()> {
            while self.0.try_wait()?.is_none() {
                sleep(Duration::from_millis(1));
            }
            Ok(())
        }
    }

    /// One that runs under this name, and says all the time that it goes on.
    struct Runs {
        child: Child,
        on: PathBuf,
    }

    impl Runs {
        fn new(folder: &Path, name: &str, n: usize) -> Self {
            Self::by(starts, folder, name, n)
        }

        fn by(starts: fn(Command) -> Child, folder: &Path, name: &str, n: usize) -> Self {
            let file = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if !file.exists() {
                fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
            }
            let on = folder.join(format!("{name}-{n}"));
            let mut it = Command::new(file);
            it.args(["--exact", "pauses::tests::a_pretended_program"]).env(HERE, &on);
            let it = Self { child: starts(it), on };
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
            writes(&self.on)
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
        let ids = |all: Vec<(&Ran, Vec<Proc>)>| -> Vec<Vec<u32>> {
            all.into_iter().map(|it| it.1.into_iter().map(|it| it.id).collect()).collect()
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
        assert!(!compiles("/x/rustdoc"), "below it run tests, and some of those measure time");
    }

    /// Measured: with fewer than there are cores the builds took twice as long, held as much, and each waited longer.
    #[test]
    fn as_many_go_on_as_there_are_cores_and_with_room_they_come_back_by_steps() {
        let of = |many| next(None, true, many, 10);
        assert_eq!([0, 1, 2, 9, 10].map(of), [None; 5], "a core for each");
        assert_eq!([11, 12, 20, 80].map(of), [Some(10); 4]);
        assert_eq!([1, 2, 4].map(|cores| next(None, true, 9, cores)), [Some(1), Some(2), Some(4)]);
        assert_eq!([9, 3, 0].map(|many| next(Some(10), true, many, 10)), [Some(10); 3], "the others have their places");
        assert_eq!(next(Some(20), true, 30, 10), Some(10), "it was short, there was room, and it is short again");
        assert_eq!([4, 8, 16].map(|most| next(Some(most), false, 30, 16)), [Some(8), Some(16), None]);
        assert_eq!(next(None, false, 30, 16), None);
    }

    /// Measured: one build alone took 456 s in place of 261, for two of its four compilers stood. They keep their places in that
    /// cargo, which starts no others for them, and half of the computer had nothing to do.
    #[test]
    fn a_build_that_runs_alone_never_pauses() {
        for cores in [1_usize, 2, 4, 10] {
            let mut pauses = Pauses::default();
            // Crates end and others begin, and it has never more than there are cores.
            for (n, many) in [cores, 1, cores.div_ceil(2), cores, 2.min(cores), cores].into_iter().enumerate() {
                let at = n as Ms * super::STEP;
                let builds: Vec<Build> = (0..many as u32).map(|it| one(10 * n as u32 + it, 100, false)).collect();
                pauses.most = next(pauses.most, true, many, cores);
                if let Some(most) = pauses.most {
                    pauses.turns(&builds, most, at, super::STEP);
                }
                let still = pauses.known.values().filter(|it| it.still).count();
                assert_eq!(still, 0, "of {many} compilers on {cores} cores");
            }
        }
    }

    /// The engine's look, of programs that this test found itself. A cargo of somebody else that waits just then would let all
    /// of them go on, and on Windows the one that runs the tests is over them.
    fn look(pauses: &mut Pauses, short: bool, ran: &[&Ran], cores: usize, at: Ms) -> usize {
        looks_at(pauses, short, ran, cores, at, |_| None)
    }

    fn looks_at(pauses: &mut Pauses, short: bool, ran: &[&Ran], cores: usize, at: Ms, folder: Folder) -> usize {
        pauses.look(short, &sees(&Look::now().below(std::process::id()), ran, folder), cores, at)
    }

    /// One of so many compilers in a model, of this command.
    fn one(id: u32, of: u32, needed: bool) -> Build {
        Build { all: vec![(id, 1)], of: (of, 1), groups: vec![], needed }
    }

    /// Goes on from look to look, two seconds each, with what `builds` says there is then. How long each command stood in all.
    fn model(
        most: usize,
        seconds: Ms,
        mut builds: impl FnMut(Ms, &HashMap<Name, Stands>) -> Vec<Build>,
    ) -> HashMap<u32, Ms> {
        let mut pauses = Pauses::default();
        for at in (0..seconds * 1_000).step_by(2_000) {
            let builds = builds(at, &pauses.known);
            pauses.turns(&builds, most, at, 2_000);
        }
        pauses.stood.iter().map(|(name, it)| (name.0, it.long)).collect()
    }

    /// One builds in the folder of the project with ten compilers, and a second waits there for its end. A helper with a copy
    /// of its own has nothing to do with either.
    #[test]
    fn what_others_wait_for_never_has_all_places() {
        let stood = model(4, 120, |_, _| (0..10).map(|n| one(n, 100, true)).chain([one(50, 200, false)]).collect());
        assert!(stood[&200] <= 4_000, "it stood {} ms of two minutes", stood[&200]);
        let of = |needed| [1, 2, 4, 10].map(|most| places(most, needed));
        assert_eq!((of(0), of(1), of(99)), ([1, 2, 4, 10], [1, 1, 3, 9], [1, 1, 1, 3]));
    }

    /// A build is many compilers one after the other, and an agent ends the whole command after two minutes.
    #[test]
    fn a_command_stands_half_a_minute_and_not_each_of_its_compilers() {
        // Four others that never end have all four places, and six crates with ten seconds of work each come one by one.
        let (mut crates, mut done, mut ended) = (0, 0, None);
        let stood = model(4, 300, |at, known| {
            if known.get(&(50 + crates, 1)).is_some_and(|it| !it.still) {
                done += 2_000;
            }
            if done == 10_000 {
                (crates, done) = (crates + 1, 0);
            }
            if crates == 6 {
                ended.get_or_insert(at);
            }
            (0..4).map(|n| one(n, 100 + n, false)).chain((crates < 6).then(|| one(50 + crates, 200, false))).collect()
        });
        let ended = ended.unwrap();
        assert!(ended <= 110_000, "sixty seconds of work took {ended} ms");
        assert!(stood[&200] <= 40_000, "it stood {} ms", stood[&200]);
    }

    /// So many under this name, the oldest first.
    fn some(folder: &Path, name: &str, many: usize) -> Vec<Runs> {
        some_by(starts, folder, name, many)
    }

    fn some_by(starts: fn(Command) -> Child, folder: &Path, name: &str, many: usize) -> Vec<Runs> {
        let one = |n| {
            // Linux counts births in hundredths of a second.
            sleep(Duration::from_millis(30));
            Runs::by(starts, folder, name, n)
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

        assert_eq!(look(&mut pauses, false, &ran, 3, 0), 0);
        assert_eq!(who(&all), [true; 5], "there is memory, and nothing changes");

        assert_eq!(look(&mut pauses, true, &ran, 3, 0), 2);
        assert_eq!(who(&all), [true, true, true, false, false]);
        assert!(other.goes_on(), "it compiles nothing");
        // Programs come and go, and each time there is a look.
        assert_eq!(look(&mut pauses, true, &ran, 3, 100), 2);
        assert_eq!(look(&mut pauses, true, &ran, 3, STEP), 2);

        // The oldest is done, and who stood longest has its place.
        assert_eq!(look(&mut pauses, true, &ran[1..], 3, STEP + 100), 1);
        assert_eq!(who(&all)[1..], [true, true, true, false]);

        assert_eq!(look(&mut pauses, false, &ran[1..], 3, 2 * STEP), 0);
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
        // So many that one look with room again does not let all of them go on by itself.
        let all = some(folder.path(), "rustc", 6);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let ran: Vec<&Ran> = ran.iter().collect();
        for later in [8 * 3_600_000, -3_600_000] {
            let mut pauses = Pauses::default();
            assert_eq!(look(&mut pauses, true, &ran, 2, 0), 4);
            assert_eq!(look(&mut pauses, true, &ran, 2, 2_000), 4);
            assert_eq!(look(&mut pauses, false, &ran, 2, later), 0, "at the first look");
            assert_eq!(who(&all), [true; 6]);
        }
    }

    /// Linux works the birth of a program out from the clock. Who was told to pause under the old one would have been dropped
    /// without a word, and stood for good.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn who_sets_the_clock_leaves_nobody_that_stands_for_good() {
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "rustc", 5);
        let ran = || builds(&all.iter().collect::<Vec<_>>());
        for by in [5_000, -90_000] {
            let mut pauses = Pauses::default();
            assert_eq!(look(&mut pauses, true, &ran().iter().collect::<Vec<_>>(), 2, 0), 3);
            assert_eq!(who(&all), [true, true, false, false, false]);
            runs::sets_the_clock(by);
            // Two are done, and the next two have their places.
            assert_eq!(look(&mut pauses, true, &ran()[2..].iter().collect::<Vec<_>>(), 2, 2_000), 1);
            assert_eq!(who(&all)[2..], [true, true, false]);
        }
    }

    /// What a session runs, from all that this computer runs.
    #[cfg(unix)]
    fn of_session(session: Uuid) -> (Look, Vec<Ran>) {
        let look = Look::now();
        let all = runs::all_in(&look).into_iter().filter(|it| it.session == session).collect();
        (look.below(std::process::id()), all)
    }

    #[cfg(unix)]
    fn pause_all(pauses: &mut Pauses, session: Uuid, at: Ms) -> usize {
        let (look, all) = of_session(session);
        pauses.look(true, &sees(&look, &all.iter().collect::<Vec<_>>(), |_| None), 1, at)
    }

    fn until(what: &str, is: impl FnMut() -> bool) {
        within(20, what, is);
    }

    fn within(seconds: u64, what: &str, mut is: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(seconds);
        while !is() {
            assert!(Instant::now() < until, "never: {what}");
            sleep(Duration::from_millis(20));
        }
    }

    /// A shell with a group of its own and in the session of this test, that starts these: each a pretended program under the
    /// name before the colon, which starts the one behind it.
    #[cfg(unix)]
    fn shell(folder: &Path, session: Uuid, line: &str) -> Shell {
        shell_in(folder, session, line, false)
    }

    /// `own`: in a session of its own too.
    #[cfg(unix)]
    fn shell_in(folder: &Path, session: Uuid, line: &str, own: bool) -> Shell {
        use std::os::unix::process::CommandExt as _;
        for name in ["cargo", "rustc", "sccache"] {
            if !folder.join(name).exists() {
                fs::copy(std::env::current_exe().unwrap(), folder.join(name)).unwrap();
            }
        }
        // `starts <what says so> <who> <what it starts>`
        let starts = format!(
            "starts() {{ {HERE}={0}/$1 {STARTS}={0}/$3 exec {0}/$2 --exact pauses::tests::a_pretended_program; }}; {line}",
            folder.display()
        );
        let mut it = Command::new("/bin/sh");
        it.args(["-c", &starts]).env(runs::SESSION, session.to_string()).current_dir(folder);
        it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if own {
            // SAFETY: a call that is allowed between the two, and takes nothing.
            unsafe { it.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
        } else {
            it.process_group(0);
        }
        Shell(it.spawn().unwrap())
    }

    #[cfg(unix)]
    struct Shell(Child);

    #[cfg(unix)]
    impl Shell {
        fn signals(&self, what: i32) {
            // SAFETY: only signals the group that this test made.
            unsafe { libc::kill(-(self.0.id() as i32), what) };
        }
    }

    #[cfg(unix)]
    impl Drop for Shell {
        fn drop(&mut self) {
            self.signals(libc::SIGKILL);
            _ = self.0.wait();
        }
    }

    /// Ends all of a session with the end of a test.
    #[cfg(unix)]
    struct Ends(Uuid);

    #[cfg(unix)]
    impl Drop for Ends {
        fn drop(&mut self) {
            of_session(self.0).1.iter().for_each(|it| _ = runs::stop(it));
        }
    }

    /// Whether somebody writes into this file.
    fn writes(file: &Path) -> bool {
        let says = || fs::read_to_string(file).unwrap_or_default();
        let (mut was, mut changes) = (says(), 0);
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            sleep(Duration::from_millis(20));
            // While it writes there is nothing in it, and it may have paused just then.
            let now = says();
            if was.is_empty() {
                was = now;
            } else if !now.is_empty() && now != was {
                (was, changes) = (now, changes + 1);
            }
            // One that was told to pause just before still ends what it was writing.
            if changes == 2 {
                return true;
            }
        }
        false
    }

    /// A server that a build of an agent started, as that of `sccache`, goes on by itself and compiles for everybody, the
    /// person in their own terminal too.
    #[cfg(unix)]
    #[test]
    fn below_what_went_on_by_itself_nothing_pauses() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::now_v7();
        let _ends = Ends(session);
        let _shell = shell(folder.path(), session, "(starts own cargo rustc) & wait");
        until("the compiler of the command", || writes(&folder.path().join("own.child")));
        let mut left = shell(folder.path(), session, "(starts server sccache rustc) & true");
        left.0.wait().unwrap();
        until("the compiler of the server", || writes(&folder.path().join("server.child")));
        until("both are seen", || of_session(session).1.iter().map(|it| it.all.len()).sum::<usize>() >= 5);
        let mut pauses = Pauses::default();
        for at in 0..3 {
            pause_all(&mut pauses, session, at * 2_000);
            assert!(writes(&folder.path().join("server.child")), "it is nobody's command any more");
        }
    }

    /// An agent ends its own command: `cargo` hears it and is gone, and its compiler hears it only when it goes on. In a
    /// session of its own, as agents start them, for there the system lets nobody go on by itself.
    #[cfg(unix)]
    #[test]
    fn a_compiler_whose_cargo_is_gone_goes_on_and_hears_that_it_shall_end() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::now_v7();
        let _ends = Ends(session);
        let first = shell(folder.path(), session, "(starts a cargo rustc) & wait");
        until("the first", || writes(&folder.path().join("a.child")));
        let mut second = shell_in(folder.path(), session, "(starts b cargo rustc) & wait", true);
        until("the second", || writes(&folder.path().join("b.child")));
        let mut pauses = Pauses::default();
        assert_eq!(pause_all(&mut pauses, session, 0), 1);
        assert!(!writes(&folder.path().join("b.child")), "the youngest");
        second.signals(libc::SIGTERM);
        second.0.wait().unwrap();
        pause_all(&mut pauses, session, 2_000);
        until("nothing is left of it", || of_session(session).1.iter().all(|it| it.root.group == first.0.id()));
    }

    /// `cargo build & sleep 1`: the shell ends, and its group stands alone with one that pauses. Then the system sends SIGHUP
    /// to all of it.
    #[cfg(unix)]
    #[test]
    fn a_group_with_one_that_pauses_outlives_its_shell() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::now_v7();
        let _ends = Ends(session);
        let _first = shell(folder.path(), session, "(starts a cargo rustc) & wait");
        until("the first", || writes(&folder.path().join("a.child")));
        let line = "(starts b cargo rustc) & while [ ! -e over ]; do sleep 0.05; done";
        let mut second = shell(folder.path(), session, line);
        until("the second", || writes(&folder.path().join("b.child")));
        let mut pauses = Pauses::default();
        assert_eq!(pause_all(&mut pauses, session, 0), 1);
        assert!(!writes(&folder.path().join("b.child")), "the youngest");
        fs::write(folder.path().join("over"), "").unwrap();
        second.0.wait().unwrap();
        sleep(Duration::from_millis(200));
        pause_all(&mut pauses, session, 2_000);
        until("it goes on without its shell", || writes(&folder.path().join("b.child")));
    }

    #[cfg(unix)]
    static GONE: AtomicBool = AtomicBool::new(true);

    /// A disk of the network that is gone, for as long as `GONE` says so.
    #[cfg(unix)]
    fn never_says(_: u32) -> Option<PathBuf> {
        while GONE.load(SeqCst) {
            sleep(Duration::from_millis(10));
        }
        None
    }

    /// Windows says nobody where a program is, so there no disk is asked.
    #[cfg(unix)]
    #[test]
    fn a_disk_that_never_answers_holds_up_nobody_and_all_go_on() {
        let folder = tempfile::tempdir().unwrap();
        let root = files::real(folder.path()).unwrap();
        let cores = thread::available_parallelism().unwrap().get();
        let all = some(&root, "cc1plus", cores + 3);
        let pausing = Pausing::default();
        let asks = |short, folder: Folder| {
            let began = Instant::now();
            pausing.look(short, || Asked {
                short,
                look: Arc::new(Look::now().below(std::process::id())),
                all: builds(&all.iter().collect::<Vec<_>>()),
                at: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as Ms,
                folder,
                tells: Box::new(|| ()),
            });
            began.elapsed()
        };
        asks(true, |_| None);
        until("some wait", || pausing.waits() > 0);
        assert!(who(&all).contains(&false));
        // Somebody's cargo waits, and where it does nobody can say.
        let _waits = cargo(&root, &root.join("far"), 0, &[], None);
        sleep(Duration::from_millis(2_100));
        let took = asks(true, never_says);
        assert!(took < Duration::from_millis(500), "a Stop would have waited {took:?}");
        until("all go on", || pausing.waits() == 0);
        assert_eq!(who(&all), vec![true; cores + 3]);
        asks(true, |_| None);
        sleep(Duration::from_millis(500));
        assert_eq!(pausing.waits(), 0, "it has not answered yet");
        GONE.store(false, SeqCst);
        drop(_waits);
        until("it answers again", || {
            asks(true, |_| None);
            sleep(Duration::from_millis(300));
            pausing.waits() > 0
        });
    }

    /// The engine could not read its store and says so, or it stands still itself and says nothing.
    #[test]
    fn an_engine_that_says_nothing_leaves_nobody_that_waits() {
        let folder = tempfile::tempdir().unwrap();
        let cores = thread::available_parallelism().unwrap().get();
        let all = some(folder.path(), "cc1plus", cores + 3);
        let pausing = Pausing::default();
        for says in [true, false] {
            pausing.look(true, || Asked {
                short: true,
                look: Arc::new(Look::now().below(std::process::id())),
                all: builds(&all.iter().collect::<Vec<_>>()),
                at: 0,
                folder: |_| None,
                tells: Box::new(|| ()),
            });
            until("some wait", || pausing.waits() > 0);
            assert!(who(&all).contains(&false));
            if says {
                pausing.lets_go();
            }
            until("all go on", || pausing.waits() == 0);
            assert_eq!(who(&all), vec![true; cores + 3]);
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
        let it = Runs { child: starts(it), on };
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
        let [shop, mill, site] = ["shop", "mill", "site"].map(|it| root.join(it));
        let out = |of: &Path| of.join("target/debug/deps").display().to_string();
        let all: Vec<Runs> = [&shop, &mill, &site]
            .into_iter()
            .enumerate()
            .inspect(|_| sleep(Duration::from_millis(30)))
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
        let all_go = || (0, vec![true; 3]);
        let pause = |at| {
            let mut pauses = Pauses::default();
            // One core, so one of the three goes on, and beside it whom somebody waits for.
            let waits = looks_at(&mut pauses, true, &ran, 1, at, where_it_is);
            (waits, who(&all))
        };
        assert_eq!(pause(0), (2, vec![true, false, false]), "each has a folder of its own");
        // Another one in the folder of the youngest, for which nothing runs: it may wait for that one.
        let fourth = cargo(&root, &site.join("src"), 3, &[], None);
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { all_go() } else { (1, vec![true, false, true]) });
        drop(fourth);
        // From elsewhere, and only its environment says that it builds there.
        let fifth = cargo(&root, &root.join("copy"), 4, &[], Some(&shop.join("target")));
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { all_go() } else { (1, vec![true, true, false]) });
        drop(fifth);
        // One of which one knows that it builds somewhere else.
        let sixth = cargo(&root, &root.join("other"), 5, &[], None);
        sleep(Duration::from_millis(2_500));
        assert_eq!(pause(0), if cfg!(windows) { all_go() } else { (2, vec![true, false, false]) });
        drop(sixth);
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

    /// No test by itself: an engine that lets one pause and is ended before it can let it go on. What it starts does not end
    /// with it.
    #[test]
    fn a_pretended_engine() {
        let Some(folder) = std::env::var_os(WHOM).map(PathBuf::from) else { return };
        let all = some_by(outside, &folder, "rustc", 2);
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let mut pauses = Pauses::default();
        look(&mut pauses, true, &ran.iter().collect::<Vec<_>>(), 1, 0);
        let all: Vec<String> = all.iter().map(|it| it.child.id().to_string()).collect();
        fs::write(folder.join("is"), all.join(" ")).unwrap();
        fs::rename(folder.join("is"), folder.join("paused")).unwrap();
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
            let seen = sees(&look.below(std::process::id()), &all.iter().collect::<Vec<_>>(), |_| None);
            if seen.builds.len() == 2 {
                assert_eq!(pauses.look(true, &seen, 1, 0), 1);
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

    /// Windows puts what is of its Store, PowerShell 7 among it, into a job of its own, and all that runs in it. So that does not
    /// end with the engine, and nobody is there any more who lets it go on. Here the two are in no job of the engine either.
    #[cfg(windows)]
    #[test]
    fn a_killed_engine_leaves_no_compiler_asleep_that_is_not_in_its_job() {
        let folder = tempfile::tempdir().unwrap();
        let mut engine = this();
        engine.args(["--exact", "pauses::tests::a_pretended_engine"]).env(WHOM, folder.path());
        let mut engine = engine.spawn().unwrap();
        until("it looked", || folder.path().join("paused").exists());
        engine.kill().unwrap();
        engine.wait().unwrap();
        let on = [0, 1].map(|n| writes(&folder.path().join(format!("rustc-{n}"))));
        for id in fs::read_to_string(folder.path().join("paused")).unwrap().split(' ') {
            let id = id.parse().unwrap();
            let it = runs::born(id).map(|born| Ran::of(Proc { id, parent: 0, group: 0, born }));
            it.iter().for_each(|it| _ = runs::stop(it));
        }
        assert_eq!(on, [true; 2], "one of them stands still for good");
    }

    /// A cargo makes a job for itself and all that it starts, inside of that of its agent. With that one it ends all the same.
    #[cfg(windows)]
    #[test]
    fn a_compiler_in_a_job_of_its_cargo_pauses_too() {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        let folder = tempfile::tempdir().unwrap();
        let all = some(folder.path(), "rustc", 2);
        // SAFETY: the job is checked and then owned here, and the program is open as long as `all`.
        let _inner = unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            assert!(!job.is_null());
            let job = OwnedHandle::from_raw_handle(job);
            assert_ne!(AssignProcessToJobObject(job.as_raw_handle(), all[1].child.0.raw_handle().unwrap()), 0);
            job
        };
        let ran = builds(&all.iter().collect::<Vec<_>>());
        let mut pauses = Pauses::default();
        assert_eq!(look(&mut pauses, true, &ran.iter().collect::<Vec<_>>(), 1, 0), 1);
        assert_eq!(who(&all), [true, false]);
    }

    /// Waits for each shell as an agent does for its command, so that nothing of it is left behind in the list.
    #[cfg(unix)]
    fn waits_for(shell: &Shell) {
        let id = shell.0.id() as i32;
        // SAFETY: waits for a child of this program.
        thread::spawn(move || unsafe { libc::waitpid(id, std::ptr::null_mut(), 0) });
    }

    /// A Stop of one that pauses is over as soon as that of any other, and says so.
    #[cfg(unix)]
    #[test]
    fn a_stop_of_a_command_that_pauses_is_over_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::now_v7();
        let _ends = Ends(session);
        let took = |name: &str| {
            let second = shell(folder.path(), session, &format!("(starts {name} cargo rustc) & wait"));
            waits_for(&second);
            until("the second", || writes(&folder.path().join(format!("{name}.child"))));
            second
        };
        let stops = |of: &Shell| {
            let (_, all) = of_session(session);
            let ran = all.into_iter().find(|it| it.root.group == of.0.id()).unwrap();
            let began = Instant::now();
            (runs::stop(&ran), began.elapsed() < Duration::from_millis(500), began.elapsed())
        };
        let _first = took("a");
        let usual = stops(&took("b"));
        assert!(usual.0 && usual.1, "one that goes on: {usual:?}");
        let second = took("c");
        let mut pauses = Pauses::default();
        assert_eq!(pause_all(&mut pauses, session, 0), 1);
        let still = stops(&second);
        assert!(still.0 && still.1, "one that pauses: {still:?}");
    }

    /// A command lets its whole group stand still, as `kill -STOP 0` does. Whoever pauses elsewhere still goes on again.
    #[cfg(unix)]
    #[test]
    fn a_group_that_was_stopped_holds_up_nobody_else() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::now_v7();
        let _ends = Ends(session);
        let all: Vec<_> = ["a", "b", "c", "d"]
            .iter()
            .map(|name| {
                let it = shell(folder.path(), session, &format!("(starts {name} cargo rustc) & wait"));
                until("it began", || writes(&folder.path().join(format!("{name}.child"))));
                it
            })
            .collect();
        let (over, hears) = channel();
        let (to, asks) = channel::<(bool, Ms)>();
        thread::spawn(move || {
            let mut pauses = Pauses::default();
            for (short, at) in asks {
                let (look, all) = of_session(session);
                let seen = sees(&look, &all.iter().collect::<Vec<_>>(), |_| None);
                _ = over.send(pauses.look(short, &seen, 1, at));
            }
        });
        let looks = |short: bool, at: Ms| {
            to.send((short, at)).unwrap();
            hears.recv_timeout(Duration::from_secs(5)).ok()
        };
        assert_eq!(looks(true, 0), Some(3));
        all[1].signals(libc::SIGSTOP);
        // There is room again, and they come back by steps.
        let steps: Vec<_> = (1..4).map(|n| looks(false, n * 2_000)).collect();
        let on = writes(&folder.path().join("d.child"));
        all.iter().for_each(|it| it.signals(libc::SIGCONT));
        assert!(on, "the last one stands for good: {steps:?}");
    }

    /// On Windows it takes them along.
    #[cfg(unix)]
    #[test]
    fn a_killed_engine_leaves_no_compiler_that_waits_for_ever() {
        // What it started ends when its folder is gone.
        let folder = tempfile::tempdir().unwrap();
        let mut engine = this();
        engine.args(["--exact", "pauses::tests::a_pretended_engine"]).env(WHOM, folder.path());
        let mut engine = engine.spawn().unwrap();
        until("one pauses", || folder.path().join("paused").exists());
        assert!(writes(&folder.path().join("rustc-0")) && !writes(&folder.path().join("rustc-1")));
        engine.kill().unwrap();
        engine.wait().unwrap();
        within(5, "it goes on", || writes(&folder.path().join("rustc-1")));
    }
}
