//! What runs for a session beside its agent: servers and commands that the agent started and that go on without its turn.
//! Everything an agent starts carries the session's mark in its environment, and gives it on to what it starts itself. So it
//! is found also when whoever started it has ended, or when the engine has, and nothing else is ever taken for it.

pub use crate::serves::{Line, lines};
use crate::{process::Tree, serves::Doors};
use nova_model::files;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, OnceLock, PoisonError, Weak},
    thread::sleep,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(windows)]
mod beside;
#[cfg(windows)]
pub use beside::{Beside, beside, end_those};
#[cfg(all(test, windows))]
pub(crate) use beside::{kind, windows};

/// The mark, and behind it the id of the session.
pub const SESSION: &str = "NOVA_SESSION";

/// OMP has one helper for all its talks on this computer. The first of them starts it, so it has the mark of that one. What
/// it runs has the mark of whoever asked for it.
const SHARED: &str = "__omp_worker_daemon";

/// How long they have to end by themselves, and how long until the system has taken away what was ended.
const LEAVES: Duration = Duration::from_millis(1_000);
const GONE: Duration = Duration::from_millis(700);

/// One program of this computer, as it is now. `born` in milliseconds: a number is given again, with another birth.
/// Zero where the system does not say it: then nobody knows whose it is, and it is never ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Proc {
    pub id: u32,
    pub parent: u32,
    /// Those that a shell started for one command. Windows has none: it is its own number there.
    pub group: u32,
    pub born: i64,
}

/// One command that was started for a session, with all that it started.
#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    pub session: Uuid,
    pub root: Proc,
    /// The root's own line, a word each.
    pub line: Vec<String>,
    /// Where it listens, the lowest first.
    pub ports: Vec<u16>,
    /// The agent's program is still there and started it itself. It may be a helper of that program and no command.
    pub near: bool,
    /// Nova knows that it is the session's own. What only carries its word on Windows can be the person's: that ends when they
    /// say so, and with nothing else.
    pub sure: bool,
    pub all: Vec<Proc>,
}

impl Proc {
    /// The same program, whoever is its parent by now.
    fn is(&self, other: &Self) -> bool {
        self.born != 0 && (self.id, self.born) == (other.id, other.born)
    }
}

/// When the program that has this number now began. Whoever keeps a number keeps this with it.
pub fn born(id: u32) -> Option<i64> {
    system::birth(id).filter(|it| *it != 0)
}

impl Ran {
    pub fn of(root: Proc) -> Self {
        Self { session: Uuid::nil(), root, line: vec![], ports: vec![], near: false, sure: true, all: vec![root] }
    }

    /// With its line, and where it listens.
    fn seen(mut self, doors: &Doors) -> Self {
        self.line = system::line(self.root.id);
        self.ports = self.all.iter().flat_map(|it| doors.of(it.id)).collect();
        self.ports.sort_unstable();
        self.ports.dedup();
        self
    }

    /// The same one a while later. Its first program may have ended, and the others go on.
    pub(crate) fn goes_on_in(&self, now: &Self) -> bool {
        self.all.iter().any(|was| now.all.iter().any(|it| was.is(it)))
    }

    /// Whether this command stands in its line.
    pub fn says(&self, command: &str) -> bool {
        let command = bare(command);
        !command.is_empty() && bare(&self.line.join(" ")).contains(&command)
    }

    /// Whether somebody has a line open to where it listens. `lines`: those of all its programs and of `me`, who only looks
    /// after it. What its own programs say to each other is nobody's question.
    pub fn is_used(&self, lines: &[Line], me: u32) -> bool {
        let its = |id: u32| self.all.iter().any(|it| it.id == id);
        let within = |port: u16| lines.iter().any(|it| (it.id == me || its(it.id)) && it.own == port);
        lines.iter().any(|it| its(it.id) && self.ports.contains(&it.own) && !within(it.far))
    }

    /// How long it runs, when the system says it.
    pub fn age(&self) -> Option<Duration> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
        (self.root.born > 0).then(|| now.saturating_sub(Duration::from_millis(self.root.born as u64)))
    }
}

/// Only its letters: a shell puts quotes and signs of its own around what it was given.
pub fn bare(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '\\' | '`')).collect()
}

/// A program that Nova started, until the system has taken all of it away.
struct Program {
    /// Whose agent it is. Nothing: Nova itself asks it something.
    session: Option<Uuid>,
    tree: Weak<Tree>,
    own: Own,
}

/// What ran before the first prompt: the program's own helpers.
pub(crate) type Own = Arc<OnceLock<Vec<u32>>>;

static PROGRAMS: Mutex<Vec<Program>> = Mutex::new(vec![]);

pub(crate) fn session_in(env: &[(String, String)]) -> Option<Uuid> {
    env.iter().find(|it| it.0 == SESSION).and_then(|it| it.1.parse().ok())
}

pub(crate) fn begins(session: Option<Uuid>, tree: &Arc<Tree>) -> Own {
    let own = Own::default();
    #[cfg(windows)]
    session.iter().for_each(|it| tree.looks_beside(*it));
    #[cfg(target_os = "macos")]
    if let (Some(session), Some(id)) = (session, tree.program()) {
        starts::watch(id, session);
    }
    let mut all = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|it| it.tree.strong_count() > 0);
    all.push(Program { session, tree: Arc::downgrade(tree), own: own.clone() });
    own
}

fn trees() -> Vec<(Option<Uuid>, Arc<Tree>)> {
    let all = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().filter_map(|it| Some((it.session, it.tree.upgrade()?))).collect()
}

/// How many programs are here that Nova started for agents, also those that it only asks something.
pub(crate) fn many() -> usize {
    trees().len()
}

/// The program of each agent by its number, and on Windows all that it started.
pub fn programs() -> Vec<(Uuid, Vec<u32>)> {
    let one = |(session, tree): (Option<Uuid>, Arc<Tree>)| {
        let more = if cfg!(windows) { tree.members().unwrap_or_default() } else { vec![] };
        Some((session?, tree.program().into_iter().chain(more).collect()))
    };
    trees().into_iter().filter_map(one).collect()
}

/// Whether any agent's program is there. Without one, and without a job, nobody has to look.
pub fn some() -> bool {
    trees().iter().any(|it| it.0.is_some())
}

/// The sessions whose program an engine that is gone has left, and that is just about to end. Asked before this engine has
/// started one of its own.
#[cfg(unix)]
pub fn left() -> Vec<Uuid> {
    let of = |it: &Proc| {
        let line = system::line(it.id);
        let mut words = line.iter().skip_while(|it| *it != crate::process::WATCHES).skip(2);
        words.next()?.parse().ok()
    };
    system::procs().iter().filter_map(of).collect()
}

/// This engine ends by itself. A job goes with it, and what is beside one would stay until the next engine begins. Also for one
/// that is just being ended: nobody waits for that.
#[cfg(windows)]
pub fn leaves() {
    trees().iter().filter(|it| it.0.is_some()).for_each(|it| it.1.end_all());
}

/// Until the system has taken away all that Nova has ended so far. A program is still there for a moment after its end, and
/// holds its files.
pub async fn gone() {
    for (_, tree) in trees().into_iter().filter(|it| it.1.is_ended()) {
        tree.gone().await;
    }
}

/// Who has something that runs from below a folder.
#[derive(Debug, Default, PartialEq)]
pub struct Who {
    /// The sessions whose agent's program that is, or was started by it.
    pub agents: Vec<Uuid>,
    /// Those of which something goes on there without that program.
    pub left: Vec<Uuid>,
    /// Nobody whom Nova knows: a terminal, say.
    pub others: bool,
}

/// Looks through every program of this computer. One belongs to a folder when its own file lies there, or a file that stands
/// in its line, as with a script. One of another person says nothing of itself. What Nova itself asks a program is no work of
/// anybody and not among them, and what was ended belongs to whom it did until it is gone.
pub fn who(folder: &std::path::Path) -> Who {
    let from = from(folder);
    let (who, others) = known(&from);
    if others.is_empty() {
        return who;
    }
    // One that was on its way out in that moment is gone by now, and one that had just begun is known.
    let (who, again) = known(&from);
    Who { others: again.iter().any(|it| others.contains(it)), ..who }
}

/// The same, with the number and the birth of each that belongs to nobody.
fn known(from: &impl Fn(u32) -> bool) -> (Who, Vec<(u32, i64)>) {
    fn takes(there: &mut Vec<(u32, i64)>, ids: impl Iterator<Item = u32>) -> bool {
        let (ids, all): (HashSet<u32>, _) = (ids.collect(), there.len());
        there.retain(|it| !ids.contains(&it.0));
        there.len() < all
    }
    // Before the look at what there is: one that ends meanwhile is still known.
    let (mut who, trees) = (Who::default(), trees());
    let procs = system::procs();
    let mut there: Vec<_> = procs.iter().filter(|it| from(it.id)).map(|it| (it.id, it.born)).collect();
    for (session, tree) in trees {
        let group = procs.iter().filter(|it| cfg!(unix) && tree.program() == Some(it.group)).map(|it| it.id);
        let below = system::members(&tree, &procs).unwrap_or_default();
        if takes(&mut there, group.chain(below).chain(tree.ended())) {
            who.agents.extend(session);
        }
    }
    if !there.is_empty() {
        for it in all() {
            if takes(&mut there, it.all.iter().map(|it| it.id)) {
                who.left.push(it.session);
            }
        }
    }
    for all in [&mut who.agents, &mut who.left] {
        all.sort_unstable();
        all.dedup();
    }
    (who, there)
}

/// Whether the process with this number runs from below this folder.
fn from(folder: &std::path::Path) -> impl Fn(u32) -> bool {
    let folder = files::real(folder).ok();
    // Hundreds of programs have the same few files, and each is asked of the disk.
    let seen = std::cell::RefCell::new(HashMap::new());
    move |id| {
        let Some(folder) = &folder else { return false };
        let below = |file: &str| {
            if !std::path::Path::new(file).is_absolute() {
                return false;
            }
            if let Some(known) = seen.borrow().get(file) {
                return *known;
            }
            let is = files::real(file).is_ok_and(|it| files::bare(&it).starts_with(files::bare(folder)));
            seen.borrow_mut().insert(file.to_owned(), is);
            is
        };
        let says = |word: &String| below(word) || word.split('"').any(below) || word.split_whitespace().any(below);
        // Windows alone says a name that may only lead to the file.
        let own =
            |file: String| if cfg!(windows) { below(&file) } else { std::path::Path::new(&file).starts_with(folder) };
        system::file(id).is_some_and(own) || system::line(id).iter().any(says)
    }
}

/// The programs of this computer and where they listen, looked at once for many questions.
pub struct Look {
    #[cfg(target_os = "macos")]
    asked: Instant,
    procs: Vec<Proc>,
    /// What tells each from a later one with its number.
    #[cfg(all(unix, not(target_os = "macos")))]
    nodes: HashMap<u32, u64>,
    /// Asked for once somebody runs whose ports count. Windows has one list of all.
    doors: OnceLock<Doors>,
}

/// How often the system was asked for all that runs. For tests.
#[doc(hidden)]
pub static LOOKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Look {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn now() -> Self {
        LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            #[cfg(target_os = "macos")]
            asked: Instant::now(),
            procs: system::procs(),
            doors: OnceLock::new(),
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn now() -> Self {
        LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nodes = system::nodes();
        Self { procs: system::strangers::with(&nodes), nodes, doors: OnceLock::new() }
    }

    /// Whether this one was there. When not even who asks was, the system did not say what runs.
    pub fn sees(&self, id: u32) -> bool {
        self.procs.iter().any(|it| it.id == id)
    }

    fn doors(&self) -> &Doors {
        self.doors.get_or_init(Doors::now)
    }
}

impl Look {
    /// All but this program, who started it, what it started itself, and those that are `known`.
    pub fn others(&self, known: &HashSet<u32>) -> Vec<Proc> {
        let me = std::process::id();
        let own: HashSet<u32> = below(&self.procs, |id| id == me).iter().map(|it| it.id).collect();
        let by = |id: u32| self.procs.iter().find(|it| it.id == id).map(|it| it.parent);
        let over: HashSet<u32> = std::iter::successors(Some(me), |id| by(*id)).take(64).collect();
        let other = |it: &&Proc| !over.contains(&it.id) && !own.contains(&it.id) && !known.contains(&it.id);
        self.procs.iter().filter(other).copied().collect()
    }

    /// Only this one and what it started, as if nobody else used this computer.
    #[cfg(test)]
    pub(crate) fn below(mut self, id: u32) -> Self {
        let itself = self.procs.iter().filter(|it| it.id == id).copied();
        self.procs = itself.chain(below(&self.procs, |it| it == id)).collect();
        self
    }

    /// Those that started no other that is still there.
    pub(crate) fn idle(&self) -> impl Iterator<Item = &Proc> {
        let over: HashSet<u32> = self.procs.iter().map(|it| it.parent).collect();
        self.procs.iter().filter(move |it| !over.contains(&it.id))
    }

    /// Who started it, who started that one, and so on.
    pub(crate) fn over(&self, it: &Proc) -> impl Iterator<Item = &Proc> {
        let up = |it: &Proc| self.procs.iter().find(|up| up.id == it.parent && up.id != it.id);
        std::iter::successors(up(it), move |it| up(it)).take(64)
    }

    /// Whether each on the way from this one up to `top` is still there. What went on by itself has another parent by now.
    pub(crate) fn hangs_on(&self, it: &Proc, top: u32) -> bool {
        it.parent == top || self.over(it).any(|it| it.parent == top)
    }

    /// The groups of these that something ties to the rest of their session. Without that tie the system ends a group in
    /// which one stands still. Nothing: there is one that this program cannot keep tied, for it is in another session.
    #[cfg(unix)]
    pub(crate) fn ties(&self, all: &[Proc]) -> Option<Vec<u32>> {
        // SAFETY: only asks for a number.
        let session = |id: u32| unsafe { libc::getsid(id as i32) };
        let groups: HashSet<u32> = all.iter().map(|it| it.group).collect();
        let tied = |group: &u32| {
            self.procs.iter().filter(|it| it.group == *group).any(|it| {
                let over = self.procs.iter().find(|over| over.id == it.parent && over.group != it.group);
                over.is_some_and(|over| session(over.id) == session(it.id))
            })
        };
        let tied: Vec<u32> = groups.into_iter().filter(tied).collect();
        let ours = |group: &u32| self.procs.iter().any(|it| it.group == *group && session(it.id) == session(0));
        tied.iter().all(ours).then_some(tied)
    }

    /// Windows has no such groups. What pauses there ends with the job of its agent when this program is killed, and what is in
    /// none would stand still for good: so is all that runs in a program of the Store, which has a job of its own.
    #[cfg(windows)]
    pub(crate) fn ties(&self, all: &[Proc]) -> Option<Vec<u32>> {
        let jobs: Vec<_> = trees().into_iter().filter(|it| it.0.is_some()).map(|it| it.1).collect();
        all.iter().all(|it| system::is_in(it, &jobs)).then(Vec::new)
    }

    /// Where this one listens, the lowest first.
    pub fn ports(&self, id: u32) -> Vec<u16> {
        let mut all = self.doors().of(id);
        all.sort_unstable();
        all.dedup();
        all
    }

    /// This one and all that it started.
    pub fn whole(&self, id: u32) -> Vec<u32> {
        std::iter::once(id).chain(below(&self.procs, |it| it == id).iter().map(|it| it.id)).collect()
    }

    /// Whether the system answered. It names this program, too.
    pub fn is_whole(&self) -> bool {
        self.procs.iter().any(|it| it.id == std::process::id())
    }
}

/// Lets one stand still, or go on. The name is that of `ticks`. Whether it does now.
pub(crate) fn pauses((id, ticks): (u32, i64), on: bool) -> bool {
    system::stands(id, ticks, on)
}

/// As if somebody had set the clock of this computer, for this thread.
#[cfg(all(test, unix, not(target_os = "macos")))]
pub(crate) fn sets_the_clock(by: i64) {
    system::SET.set(by);
}

/// What tells it from a later one with its number for as long as the computer runs, whoever sets its clock meanwhile.
pub(crate) fn ticks(id: u32) -> Option<i64> {
    system::ticks(id).filter(|it| *it != 0)
}

/// The file of this program.
pub fn file(id: u32) -> Option<String> {
    system::file(id)
}

/// What it was started with. Keys may stand there: whoever reads it says nothing of it.
pub fn line(id: u32) -> Vec<String> {
    system::line(id)
}

/// What it was started with beside its line, each with a zero behind it. Nothing where the system does not say it.
pub(crate) fn environment(id: u32) -> Option<Vec<u8>> {
    system::environment(id).filter(|it| !it.is_empty())
}

/// All that runs for sessions now.
pub fn all() -> Vec<Ran> {
    all_in(&Look::now())
}

pub fn all_in(look: &Look) -> Vec<Ran> {
    let procs = &*look.procs;
    let by_id: HashMap<u32, &Proc> = procs.iter().map(|it| (it.id, it)).collect();
    // What belongs to an agent itself: its program, the group of that, and what it had started before anybody said anything.
    let (mut marks, mut own, mut groups, mut programs) =
        (HashMap::new(), HashSet::new(), HashSet::new(), HashSet::new());
    let theirs: Vec<_> = {
        let all = PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().filter_map(|it| Some((it.session?, it.tree.upgrade()?, it.own.clone()))).collect()
    };
    for (session, tree, its) in theirs {
        system::of_tree(&tree, session, procs, &mut marks, &mut programs);
        match its.get() {
            Some(ids) => own.extend(ids.iter().copied()),
            // Nobody said anything to it yet.
            None => own.extend(below(procs, |id| programs.contains(&id)).iter().map(|it| it.id)),
        }
    }
    #[cfg(windows)]
    beside::look(procs);
    #[cfg(windows)]
    let sure: HashSet<u32> = marks.keys().copied().collect();
    #[cfg(target_os = "macos")]
    let started = starts::theirs(look.asked, procs);
    // Also one that whoever started it has left, so that nothing leads to the agent any more.
    #[cfg(target_os = "macos")]
    own.extend(started.iter().filter(|it| it.own).map(|it| it.id));
    // And what those helpers start, whenever that is.
    let helpers: HashSet<u32> = own.difference(&programs).copied().collect();
    own.extend(below(procs, |id| helpers.contains(&id)).iter().map(|it| it.id));
    programs
        .iter()
        .filter_map(|id| by_id.get(id))
        .filter(|it| cfg!(unix) && it.group == it.id)
        .for_each(|it| _ = groups.insert(it.group));
    let read = procs.iter().filter_map(|it| Some((it.id, system::mark(it, !by_id.contains_key(&it.parent))?)));
    let (of_all, read): (HashMap<_, _>, HashMap<_, _>) =
        read.partition(|(id, _)| system::line(*id).iter().any(|word| word == SHARED));
    own.extend(of_all.keys());
    let ours = |it: &Proc| {
        it.id == std::process::id() || programs.contains(&it.id) || own.contains(&it.id) || groups.contains(&it.group)
    };
    marks.extend(read);
    #[cfg(target_os = "macos")]
    for starts::Started { id, session, .. } in started {
        if by_id.get(&id).is_some_and(|it| !ours(it)) {
            marks.entry(id).or_insert(session);
        }
    }
    // Some programs of the system do not show their environment, a shell above all. Then the mark is that of what it started,
    // of whoever started it, or of its group. An agent's program leads a group of its own, so this never leads to the engine.
    let me = std::process::id();
    for it in procs {
        let Some(mark) = marks.get(&it.id).copied().filter(|_| cfg!(unix) && !ours(it)) else { continue };
        let mut at = it;
        while let Some(over) = by_id
            .get(&at.parent)
            .filter(|over| over.group == it.group && over.id != me && !marks.contains_key(&over.id))
        {
            marks.insert(over.id, mark);
            at = over;
        }
    }
    let marked = marks.clone();
    let up = |it: &Proc| {
        let mut at = it.parent;
        // Nobody knows whose it is once the way leads through the helper of all.
        for _ in 0..64 {
            if of_all.contains_key(&at) {
                return None;
            }
            if let Some(mark) = marked.get(&at) {
                return Some(*mark);
            }
            at = by_id.get(&at)?.parent;
        }
        None
    };
    // The mark of each group that has one and no second.
    let mut shared: HashMap<u32, Option<Uuid>> = HashMap::new();
    for (it, mark) in procs.iter().filter_map(|it| Some((it, marked.get(&it.id)?))) {
        shared.entry(it.group).and_modify(|one| *one = one.filter(|one| one == mark)).or_insert(Some(*mark));
    }
    for it in procs.iter().filter(|it| !marked.contains_key(&it.id)) {
        let near = || {
            let mark = shared.get(&it.group).copied().flatten();
            mark.filter(|_| by_id.get(&me).is_none_or(|me| me.group != it.group))
        };
        if let Some(mark) = up(it).or_else(|| if cfg!(unix) { near() } else { None }) {
            marks.insert(it.id, mark);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let below: HashSet<u32> = below(procs, |id| id == me).iter().map(|it| it.id).collect();
        let strange = |it: &&Proc| !marks.contains_key(&it.id) && !ours(it) && !below.contains(&it.id);
        system::strangers::are(procs.iter().filter(strange), &look.nodes);
    }
    #[cfg(windows)]
    if marks.keys().any(|id| !sure.contains(id)) {
        let theirs = beside::persons(procs, |id| marks.contains_key(&id) && !sure.contains(&id));
        marks.retain(|id, _| !theirs.contains(id));
    }
    let mine: HashMap<u32, &Proc> =
        procs.iter().filter(|it| marks.contains_key(&it.id) && !ours(it)).map(|it| (it.id, it)).collect();
    #[cfg(windows)]
    let known = |it: &Proc| sure.contains(&it.id);
    #[cfg(unix)]
    let known = |_: &Proc| true;
    let root = |it: &Proc| {
        let (mut top, mark) = (*it, marks[&it.id]);
        for _ in 0..64 {
            match mine.get(&top.parent) {
                Some(up) if marks[&up.id] == mark && known(up) == known(&top) => top = **up,
                _ => break,
            }
        }
        top
    };
    let mut commands: HashMap<(Uuid, u32), Ran> = HashMap::new();
    for it in mine.values() {
        let (top, session) = (root(it), marks[&it.id]);
        let one = commands.entry((session, top.group)).or_insert_with(|| Ran { session, all: vec![], ..Ran::of(top) });
        // The one that all of a group began with, or else the oldest.
        let first = |it: &Proc| (it.id != it.group, it.born, it.id);
        if first(&top) < first(&one.root) {
            one.root = top;
        }
        one.all.push(**it);
    }
    let mut all: Vec<Ran> = commands.into_values().map(|it| it.seen(look.doors())).collect();
    for one in &mut all {
        one.near = programs.contains(&one.root.parent);
        one.sure = known(&one.root);
        one.all.sort_by_key(|it| (it.born, it.id));
    }
    all.sort_by_key(|it| (it.session, it.root.born, it.root.id));
    all
}

/// What this program runs, say the shell of a terminal: all below it, and `itself` too when it is no more than one command.
/// Nothing when its number belongs to another by now.
pub fn within(look: &Look, session: Uuid, (program, born): (u32, i64), itself: bool) -> Option<Ran> {
    let top = look.procs.iter().find(|it| it.id == program && it.born == born && born != 0)?;
    let mut all = below(&look.procs, |id| id == program);
    // In the group of a shell are only its helpers for the prompt.
    all.retain(|it| itself || cfg!(windows) || it.group != top.group);
    if itself {
        all.push(*top)
    }
    #[cfg(windows)]
    {
        let owned = beside::owned(&look.procs);
        all.retain(|it| !owned.contains(&top.id) || owned.contains(&it.id));
    }
    let root = if itself { *top } else { *all.iter().min_by_key(|it| (it.id != it.group, it.born, it.id))? };
    Some(Ran { session, all, ..Ran::of(root) }.seen(look.doors()))
}

/// The commands that an agent's program runs now, each with all that it started. `known`: its own helpers, whose children
/// count too. Nothing: the system does not say it.
pub fn commands(tree: &Tree, known: &[u32]) -> Option<Vec<Ran>> {
    let procs = system::procs();
    let mut there: HashSet<u32> = system::members(tree, &procs)?.into_iter().collect();
    known.iter().copied().chain(tree.program()).for_each(|id| _ = there.remove(&id));
    let doors = Doors::now();
    let first = procs.iter().filter(|it| there.contains(&it.id) && !there.contains(&it.parent));
    let one = |it: &Proc| {
        // On Windows something of the person's can stand under it, and that is none of `there`.
        let under = below(&procs, |id| id == it.id).into_iter().filter(|it| cfg!(unix) || there.contains(&it.id));
        let all = std::iter::once(*it).chain(under).collect();
        Ran { near: true, all, ..Ran::of(*it) }.seen(&doors)
    };
    Some(first.map(one).collect())
}

/// All that run now, for what an agent's program has outside of its job.
#[cfg(windows)]
pub(crate) fn procs() -> Vec<Proc> {
    system::procs()
}

/// This program and all below it.
#[cfg(unix)]
pub(crate) fn under(program: u32, born: Option<i64>) -> Option<Vec<u32>> {
    let procs = system::procs();
    (!procs.is_empty()).then(|| ids_under(program, born, &procs))
}

#[cfg(unix)]
fn ids_under(program: u32, born: Option<i64>, procs: &[Proc]) -> Vec<u32> {
    // It has ended, and somebody else has its number.
    if procs.iter().any(|it| it.id == program && Some(it.born) != born) {
        return vec![];
    }
    std::iter::once(program).chain(below(procs, |id| id == program).iter().map(|it| it.id)).collect()
}

/// This program, all below it and all of its group. Nothing when its number belongs to somebody else.
#[cfg(unix)]
pub(crate) fn whole(program: u32, born: Option<i64>) -> Vec<Proc> {
    let procs = system::procs();
    let ids = ids_under(program, born, &procs);
    // It may be on its way out, and in no list any more.
    let itself = Proc { id: program, parent: 0, group: program, born: born.unwrap_or(0) };
    let mut all = if ids.is_empty() { vec![] } else { vec![itself] };
    let theirs = |it: &Proc| !ids.is_empty() && (ids.contains(&it.id) || it.group == program);
    all.extend(procs.into_iter().filter(|it| it.id != program && theirs(it)));
    all
}

/// Whether the system has taken this one away, with all that it had open.
#[cfg(unix)]
pub(crate) fn is_over(it: &Proc) -> bool {
    system::is_over(it)
}

/// Ends it at once with all that it started so far, and does not look what came of it.
pub(crate) fn cut(ran: &Ran) {
    ran.all.iter().for_each(|it| system::end(it, true));
}

fn below(procs: &[Proc], top: impl Fn(u32) -> bool) -> Vec<Proc> {
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    procs.iter().for_each(|it| children.entry(it.parent).or_default().push(it));
    let mut all: Vec<Proc> = procs.iter().filter(|it| !top(it.id) && top(it.parent)).copied().collect();
    let (mut seen, mut at): (HashSet<u32>, _) = (all.iter().map(|it| it.id).collect(), 0);
    while let Some(it) = all.get(at) {
        let more: Vec<_> = children
            .get(&it.id)
            .into_iter()
            .flatten()
            .filter(|it| !top(it.id) && seen.insert(it.id))
            .map(|it| **it)
            .collect();
        all.extend(more);
        at += 1;
    }
    all
}

/// Ends it with all that it started, also what it starts meanwhile. First it may end by itself. Whether nothing of it is
/// left. It waits up to two seconds.
pub fn stop(ran: &Ran) -> bool {
    let mut all: HashSet<Proc> = ran.all.iter().copied().collect();
    let left = |all: &mut HashSet<Proc>| {
        let procs = system::procs();
        let known = |all: &HashSet<Proc>, it: &Proc| all.iter().any(|old| old.is(it));
        let tops: HashSet<u32> = procs.iter().filter(|it| known(all, it)).map(|it| it.id).collect();
        let more = below(&procs, |id| tops.contains(&id));
        #[cfg(windows)]
        let more = {
            let theirs = beside::persons(&procs, |id| more.iter().any(|it| it.id == id && !known(all, it)));
            let owned = beside::owned(&procs);
            let is = |it: &Proc| !theirs.contains(&it.id) && (!owned.contains(&ran.root.id) || owned.contains(&it.id));
            more.into_iter().filter(|it| known(all, it) || is(it)).collect::<Vec<_>>()
        };
        all.extend(more);
        procs.into_iter().filter(|it| known(all, it)).collect::<Vec<_>>()
    };
    for (hard, wait) in [(false, LEAVES), (true, GONE)] {
        let until = Instant::now() + wait;
        let there = left(&mut all);
        there.iter().for_each(|it| system::end(it, hard));
        loop {
            let there = left(&mut all);
            if there.is_empty() && all.iter().all(system::is_over) {
                return true;
            }
            if hard {
                there.iter().for_each(|it| system::end(it, true));
            }
            if Instant::now() > until {
                break;
            }
            sleep(Duration::from_millis(25));
        }
    }
    left(&mut all).is_empty()
}

/// What the pretend agent started. On Windows it ends with this, as what a real one starts ends with its program.
pub struct Started(#[allow(dead_code, reason = "held for its end")] Arc<Tree>);

/// Starts a command as an agent's shell does that lets go of it, for the pretend agent.
pub fn pretends(command: &str, folder: &std::path::Path, env: &[(String, String)]) -> std::io::Result<Started> {
    let (shell, flag) = if cfg!(windows) { ("cmd", "/c") } else { ("sh", "-c") };
    let mut it = tokio::process::Command::new(shell);
    it.args([flag, command]).current_dir(folder).envs(env.iter().cloned());
    it.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    it.process_group(0);
    #[cfg(windows)]
    it.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = nova_first::alone(|| it.spawn())?;
    let tree = Arc::new(Tree::apart(&child)?);
    if let (true, Some(session)) = (cfg!(windows), session_in(env)) {
        _ = begins(Some(session), &tree).set(vec![]);
    }
    // A Mac hides the environment of its own shell. What a real agent starts the system tells of, and this is told of here.
    #[cfg(target_os = "macos")]
    if let (Some(session), Some(id)) = (session_in(env), child.id())
        && let Some(it) = starts::identity(id)
    {
        starts::began(id, it.own, it.parent, session, false);
    }
    tokio::spawn(async move { child.wait().await });
    Ok(Started(tree))
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |it| it.as_millis() as i64)
}

/// The mark that stands in this environment.
#[cfg(unix)]
fn mark_in(environment: &[u8]) -> Option<Uuid> {
    let words = environment.split(|c| *c == 0).filter_map(|it| std::str::from_utf8(it).ok());
    words.filter_map(|it| it.strip_prefix(SESSION)?.strip_prefix('=')).find_map(|it| it.parse().ok())
}

/// Asked once of each: nobody changes it later. Only the first moment does not count, when it may not be the program yet
/// that it is about to become.
fn once(it: &Proc, read: impl FnOnce() -> Option<Uuid>) -> Option<Uuid> {
    type ProcessMarks = HashMap<(u32, i64), Option<Uuid>>;
    static KNOWN: std::sync::LazyLock<Mutex<ProcessMarks>> = std::sync::LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(mark) = known.get(&(it.id, it.born)) {
        return *mark;
    }
    let mark = read();
    if now() - it.born > 2_000 {
        if known.len() > 4_000 {
            known.clear();
        }
        known.insert((it.id, it.born), mark);
    }
    mark
}

/// What an agent started. The shell over a command can be gone in a few thousandths of a second, and a Mac hides the
/// environment of its own programs. What stays behind still has the group that the shell led.
///
/// The number of a program is given again, and what is found here can be ended. So nothing counts by its number: the system
/// has an identity for each program that it never gives again, and says that of whoever started it also when that one is
/// gone. What cannot be proven by it is nobody's.
#[cfg(target_os = "macos")]
pub(crate) mod starts {
    use super::*;
    use std::{
        mem::{MaybeUninit, zeroed},
        ptr::{null, null_mut},
    };

    #[derive(Clone, Copy, PartialEq)]
    pub(super) struct Identity {
        pub own: u64,
        pub parent: u64,
    }

    /// Nothing: it is gone, or the system does not say it.
    pub(super) fn identity(id: u32) -> Option<Identity> {
        // `PROC_PIDUNIQIDENTIFIERINFO` of the system's source: a name of 16 bytes, its own, that of whoever started it, and
        // three more words. The one asks for one that has ended and waits to be taken away, too.
        const WHAT: i32 = 17;
        let mut it = MaybeUninit::<[u64; 7]>::uninit();
        let size = size_of_val(&it) as i32;
        // SAFETY: the size is that of the room, and it is read only when all of it was written.
        let it = unsafe {
            if libc::proc_pidinfo(id as i32, WHAT, 1, it.as_mut_ptr().cast(), size) != size {
                return None;
            }
            it.assume_init()
        };
        (it[2] != 0).then_some(Identity { own: it[2], parent: it[3] })
    }

    /// One that an agent's program started, and what is known of its group.
    struct Start {
        session: Uuid,
        /// Which program of an agent it was. A session can have a second one after it.
        agent: u64,
        /// It was there before anybody said anything, so it is the agent's own.
        own: bool,
        leader: u64,
        /// Those of its group at the last look.
        known: HashSet<u64>,
        since: Instant,
    }

    /// A program that is there and that one of these started, or that is in the group of it.
    pub struct Started {
        pub id: u32,
        pub session: Uuid,
        /// Of the agent itself.
        pub own: bool,
    }

    #[derive(Default)]
    struct Starts {
        agents: HashMap<u32, (u64, Uuid)>,
        /// By the number of the one that was started, which is that of its group when it leads one.
        began: HashMap<u32, Start>,
    }

    static STARTS: Mutex<Option<Starts>> = Mutex::new(None);

    fn with<T>(does: impl FnOnce(&mut Starts) -> T) -> T {
        does(STARTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
    }

    /// What this very program started and what is still there: the number and the identity.
    fn children(agent: u32, itself: u64) -> Vec<(u32, u64)> {
        let mut ids = [0i32; 1_024];
        // SAFETY: the size is that of the room, in bytes.
        let got = unsafe { libc::proc_listchildpids(agent as i32, ids.as_mut_ptr().cast(), size_of_val(&ids) as i32) };
        let one = |id: &i32| {
            let it = identity(*id as u32)?;
            (it.parent == itself).then_some((*id as u32, it.own))
        };
        ids.iter().take(got.max(0) as usize).filter(|id| **id > 1).filter_map(one).collect()
    }

    pub(super) fn began(id: u32, leader: u64, agent: u64, session: Uuid, own: bool) {
        with(|it| {
            if it.began.get(&id).is_none_or(|old| old.leader != leader) {
                let start =
                    Start { session, agent, own, leader, known: HashSet::from([leader]), since: Instant::now() };
                it.began.insert(id, start);
            }
        });
    }

    /// The system says when this one starts another. Without that a mark that can be read is still found.
    pub fn watch(agent: u32, session: Uuid) {
        static QUEUE: OnceLock<Option<i32>> = OnceLock::new();
        let queue = *QUEUE.get_or_init(|| {
            // SAFETY: takes nothing. It stays open as long as this program runs.
            let queue = Some(unsafe { libc::kqueue() }).filter(|it| *it >= 0)?;
            // SAFETY: as above. No program that is started gets it.
            unsafe { libc::fcntl(queue, libc::F_SETFD, libc::FD_CLOEXEC) };
            std::thread::Builder::new().name("starts".into()).spawn(move || listens(queue)).ok()?;
            Some(queue)
        });
        let (Some(queue), Some(it)) = (queue, identity(agent)) else { return };
        with(|all| all.agents.insert(agent, (it.own, session)));
        // SAFETY: a record of numbers, and one that is all zero is a valid one.
        let mut wants: libc::kevent = unsafe { zeroed() };
        (wants.ident, wants.filter) = (agent as usize, libc::EVFILT_PROC);
        (wants.flags, wants.fflags) = (libc::EV_ADD | libc::EV_CLEAR, libc::NOTE_FORK | libc::NOTE_EXIT);
        // No address: it comes back with what is said, so that is about this very program.
        wants.udata = std::ptr::without_provenance_mut(it.own as usize);
        // SAFETY: one record goes in and none comes out.
        unsafe { libc::kevent(queue, &raw const wants, 1, null_mut(), 0, null()) };
    }

    fn listens(queue: i32) {
        loop {
            // SAFETY: as above.
            let mut came: libc::kevent = unsafe { zeroed() };
            // SAFETY: there is room for the one record that it may write.
            let got = unsafe { libc::kevent(queue, null(), 0, &raw mut came, 1, null()) };
            if got < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return;
            }
            if got < 1 {
                continue;
            }
            let (agent, own) = (came.ident as u32, came.udata.addr() as u64);
            let Some(session) = with(|it| it.agents.get(&agent).filter(|it| it.0 == own).map(|it| it.1)) else {
                continue;
            };
            if came.fflags & libc::NOTE_FORK != 0 {
                children(agent, own).into_iter().for_each(|(id, leader)| began(id, leader, own, session, false));
            }
            if came.fflags & libc::NOTE_EXIT != 0 {
                with(|it| it.agents.retain(|_, it| it.0 != own));
            }
        }
    }

    /// Now somebody says the first thing to it. What it started until here is its own.
    pub fn speaks(agent: u32) {
        let Some((own, session)) = with(|it| it.agents.get(&agent).copied()) else { return };
        children(agent, own).into_iter().for_each(|(id, leader)| began(id, leader, own, session, true));
        with(|it| it.began.values_mut().filter(|it| it.agent == own).for_each(|it| it.own = true));
    }

    #[cfg(test)]
    pub(super) fn knows(number: u32) -> bool {
        with(|it| it.began.contains_key(&number))
    }

    /// Those of `procs` that were started for a session. `asked`: a moment before `procs` was. A group is taken when the one
    /// that led it is there, or one that was in it at the last look, or one that any of these started: as long as somebody is
    /// in it nobody else gets its number. Of all others nothing is kept.
    pub fn theirs(asked: Instant, procs: &[Proc]) -> Vec<Started> {
        let numbers: HashSet<u32> = with(|it| it.began.keys().copied().collect());
        let mut groups: HashMap<u32, Vec<(u32, Option<Identity>)>> = HashMap::new();
        for it in procs.iter().filter(|it| numbers.contains(&it.group) || numbers.contains(&it.id)) {
            let one = (it.id, identity(it.id));
            groups.entry(it.group).or_default().push(one);
            // It may lead no group, or not yet.
            if it.id != it.group && numbers.contains(&it.id) {
                groups.entry(it.id).or_default().push((0, one.1));
            }
        }
        let mut all = vec![];
        with(|it| {
            it.began.retain(|number, start| {
                if start.since >= asked {
                    return true;
                }
                let Some(there) = groups.get(number).filter(|it| !it.is_empty()) else { return false };
                let is = |it: &Identity| start.known.contains(&it.own) || start.known.contains(&it.parent);
                if !there.iter().filter_map(|it| it.1.as_ref()).any(is) {
                    // One that ended a moment ago says nothing. The next look knows more.
                    return there.iter().any(|it| it.1.is_none());
                }
                start.known = there.iter().filter_map(|it| Some(it.1?.own)).chain([start.leader]).collect();
                let (session, own) = (start.session, start.own);
                all.extend(there.iter().filter(|it| it.0 != 0).map(|it| Started { id: it.0, session, own }));
                true
            });
        });
        all
    }
}

#[cfg(unix)]
mod unix {
    use super::*;

    pub fn of_tree(
        tree: &Tree,
        session: Uuid,
        _: &[Proc],
        marks: &mut HashMap<u32, Uuid>,
        programs: &mut HashSet<u32>,
    ) {
        let Some(program) = tree.program() else { return };
        marks.insert(program, session);
        programs.insert(program);
    }

    pub fn members(tree: &Tree, procs: &[Proc]) -> Option<Vec<u32>> {
        tree.program().filter(|_| !procs.is_empty()).map(|it| ids_under(it, tree.born(), procs))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn is_over(it: &Proc) -> bool {
        born(it.id).is_none_or(|born| born != it.born)
    }

    pub fn end(it: &Proc, hard: bool) {
        if born(it.id) != Some(it.born) {
            return;
        }
        // SAFETY: takes numbers only. That it is still the same program was looked at right before.
        unsafe { libc::kill(it.id as i32, if hard { libc::SIGKILL } else { libc::SIGTERM }) };
        if !hard {
            // One that pauses hears it only when it goes on.
            // SAFETY: as above.
            unsafe { libc::kill(it.id as i32, libc::SIGCONT) };
        }
    }

    pub fn stands(id: u32, own: i64, on: bool) -> bool {
        // SAFETY: as above.
        ticks(id) == Some(own) && unsafe { libc::kill(id as i32, if on { libc::SIGSTOP } else { libc::SIGCONT }) } == 0
    }
}

#[cfg(target_os = "macos")]
mod system {
    pub use super::unix::*;
    use super::*;
    use std::ptr::null_mut;

    /// Whether it is there, still closes what it has open, or only waits to be taken away.
    #[derive(PartialEq)]
    enum Stands {
        There,
        Ends,
        Ended,
    }

    /// All that are there, of other people too, such as what `sudo` runs. One question for all of them is a tenth of the work
    /// of one for each.
    pub fn procs() -> Vec<Proc> {
        let all = asks(&mut [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_ALL]).unwrap_or_default();
        let there = all.chunks_exact(RECORD).map(read).filter(|it| it.1 == Stands::There && it.0.id > 1);
        there.map(|it| it.0).collect()
    }

    /// `kinfo_proc` of the system, in bytes.
    const RECORD: usize = 648;

    /// Since when it is there, in seconds and millionths, then its signs, how it stands, its number, that of whoever started
    /// it and that of its group.
    fn read(record: &[u8]) -> (Proc, Stands) {
        const EXITS: i32 = 0x2000;
        let number = |at: usize| i32::from_ne_bytes(record[at..at + 4].try_into().unwrap());
        let seconds = i64::from_ne_bytes(record[..8].try_into().unwrap());
        let stands = match (u32::from(record[36]), number(32) & EXITS) {
            (libc::SZOMB, _) => Stands::Ended,
            (_, EXITS) => Stands::Ends,
            _ => Stands::There,
        };
        let born = seconds * 1_000 + i64::from(number(8)) / 1_000;
        (Proc { id: number(40) as u32, parent: number(560) as u32, group: number(564) as u32, born }, stands)
    }

    fn record(id: u32) -> Option<(Proc, Stands)> {
        let said = asks(&mut [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, id as i32])?;
        said.get(..RECORD).map(read)
    }

    /// What the system says to this, all of it.
    fn asks(what: &mut [i32]) -> Option<Vec<u8>> {
        let mut says = |room: *mut u8, size: &mut usize| {
            // SAFETY: the size is that of the room, in bytes; without room it says how much it needs.
            unsafe { libc::sysctl(what.as_mut_ptr(), what.len() as u32, room.cast(), size, null_mut(), 0) == 0 }
        };
        // It may be more by now than it was a moment ago.
        for _ in 0..4 {
            let mut size = 0;
            if !says(null_mut(), &mut size) {
                return None;
            }
            let mut room = vec![0u8; size + size / 8 + 256];
            size = room.len();
            if says(room.as_mut_ptr(), &mut size) {
                room.truncate(size);
                return Some(room);
            }
        }
        None
    }

    /// One that is ending is in no list any more, and still closes what it has open. The record of the system has it until
    /// that is done.
    pub fn is_over(it: &Proc) -> bool {
        record(it.id).is_none_or(|(now, stands)| stands == Stands::Ended || it.born != 0 && now.born != it.born)
    }

    pub fn birth(id: u32) -> Option<i64> {
        Some(record(id)?.0.born)
    }

    /// The moment is kept with each program, and nothing changes it.
    pub fn ticks(id: u32) -> Option<i64> {
        birth(id)
    }

    pub fn mark(it: &Proc, _: bool) -> Option<Uuid> {
        if it.born == 0 { None } else { once(it, || mark_in(&environment(it.id)?)) }
    }

    pub fn environment(id: u32) -> Option<Vec<u8>> {
        Some(said(id)?.1)
    }

    pub fn file(id: u32) -> Option<String> {
        let mut room = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the size is that of the room.
        let long = unsafe { libc::proc_pidpath(id as i32, room.as_mut_ptr().cast(), room.len() as u32) };
        (long > 0).then(|| String::from_utf8_lossy(&room[..long as usize]).into_owned())
    }

    pub fn line(id: u32) -> Vec<String> {
        said(id).map(|it| it.0).unwrap_or_default()
    }

    /// What it was started with, and its environment: how many words, its file, zeros, the words, the environment.
    fn said(id: u32) -> Option<(Vec<String>, Vec<u8>)> {
        let mut all = asks(&mut [libc::CTL_KERN, libc::KERN_PROCARGS2, id as i32])?;
        let many = i32::from_ne_bytes(all.get(..4)?.try_into().ok()?).max(0) as usize;
        let file = all[4..].iter().position(|c| *c == 0)? + 4;
        let mut at = file + all[file..].iter().position(|c| *c != 0)?;
        let mut words = vec![];
        for _ in 0..many {
            let end = at + all.get(at..)?.iter().position(|c| *c == 0)?;
            words.push(String::from_utf8_lossy(&all[at..end]).into_owned());
            at = end + 1;
        }
        Some((words, all.split_off(at.min(all.len()))))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    pub use super::unix::*;
    // The one above has this name too.
    pub use super::unix::is_over;
    use super::*;
    use std::{fs, os::unix::fs::DirEntryExt};

    #[cfg(test)]
    thread_local! {
        /// How many programs this thread asked who they are.
        pub static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    pub fn birth(id: u32) -> Option<i64> {
        Some(proc()(id)?.born)
    }

    /// Since the computer started. The moment that it started at is worked out from its clock, and moves with that.
    pub fn ticks(id: u32) -> Option<i64> {
        fs::read_to_string(format!("/proc/{id}/stat"))
            .ok()?
            .rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(19)?
            .parse()
            .ok()
    }

    #[cfg(test)]
    thread_local! {
        /// So far this thread takes the clock of the computer to have been set.
        pub static SET: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    }

    fn proc() -> impl Fn(u32) -> Option<Proc> {
        // SAFETY: only asks how long one tick is.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1);
        let boot = fs::read_to_string("/proc/stat").unwrap_or_default();
        let boot: i64 = boot.lines().find_map(|it| it.strip_prefix("btime ")?.trim().parse().ok()).unwrap_or(0);
        #[cfg(test)]
        let boot = boot + SET.get();
        move |id: u32| {
            #[cfg(test)]
            ASKED.with(|it| it.set(it.get() + 1));
            let stat = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
            // The name in brackets may hold anything.
            let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
            let number = |at: usize| rest.get(at)?.parse::<i64>().ok();
            let there = rest.first().is_some_and(|it| *it != "Z");
            there.then_some(Proc {
                id,
                parent: number(1)? as u32,
                group: number(2)? as u32,
                born: boot * 1_000 + number(19)? * 1_000 / ticks,
            })
        }
    }

    pub fn procs() -> Vec<Proc> {
        nodes().into_keys().filter_map(proc()).collect()
    }

    /// The number of each program, and that of its folder. The system never gives that one to another program.
    pub fn nodes() -> HashMap<u32, u64> {
        let all = fs::read_dir("/proc").into_iter().flatten().flatten();
        let one = |it: fs::DirEntry| Some((it.file_name().to_str()?.parse().ok()?, it.ino()));
        all.filter_map(one).filter(|it| it.0 > 1).collect()
    }

    /// Those with which no session has anything to do: hundreds, of which each would be asked again every other second who
    /// it is. That is known until it ends or somebody else becomes its parent.
    pub mod strangers {
        use super::*;

        /// Beyond that all are asked again: one may move into another group.
        const KNOWN: Duration = Duration::from_secs(60);

        type Strangers = Option<(Instant, HashMap<u32, (u64, Proc)>)>;
        static STRANGERS: Mutex<Strangers> = Mutex::new(None);

        /// All programs. Only those that are no known strangers are asked.
        pub fn with(nodes: &HashMap<u32, u64>) -> Vec<Proc> {
            let mut known = STRANGERS.lock().unwrap_or_else(PoisonError::into_inner);
            known.take_if(|it| it.0.elapsed() > KNOWN);
            let Some((_, known)) = &mut *known else { return nodes.keys().copied().filter_map(proc()).collect() };
            known.retain(|id, it| nodes.get(id) == Some(&it.0));
            // Whose parent has ended has another one now, and its number may already be that of a program of ours.
            loop {
                let there: HashSet<u32> = known.keys().copied().collect();
                known.retain(|_, it| it.1.parent <= 1 || there.contains(&it.1.parent));
                if known.len() == there.len() {
                    break;
                }
            }
            let asked = nodes.keys().copied().filter(|id| !known.contains_key(id)).filter_map(proc());
            asked.chain(known.values().map(|it| it.1)).collect()
        }

        /// One that has just begun may still become another.
        pub fn are<'a>(all: impl Iterator<Item = &'a Proc>, nodes: &HashMap<u32, u64>) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let old = now.map_or(0, |it| it.as_millis() as i64) - 2_000;
            let all = all.filter(|it| it.born < old).filter_map(|it| Some((it.id, (*nodes.get(&it.id)?, *it))));
            let mut known = STRANGERS.lock().unwrap_or_else(PoisonError::into_inner);
            known.get_or_insert_with(|| (Instant::now(), HashMap::new())).1 = all.collect();
        }
    }

    pub fn mark(it: &Proc, _: bool) -> Option<Uuid> {
        once(it, || mark_in(&environment(it.id)?))
    }

    pub fn environment(id: u32) -> Option<Vec<u8>> {
        fs::read(format!("/proc/{id}/environ")).ok()
    }

    pub fn file(id: u32) -> Option<String> {
        fs::read_link(format!("/proc/{id}/exe")).ok()?.into_os_string().into_string().ok()
    }

    pub fn line(id: u32) -> Vec<String> {
        let line = fs::read(format!("/proc/{id}/cmdline")).unwrap_or_default();
        line.split(|c| *c == 0).filter(|it| !it.is_empty()).map(|it| String::from_utf8_lossy(it).into_owned()).collect()
    }
}

/// There all that an agent starts is in the job of its program and ends with it, but for what is of the Store: see `beside`.
#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::{
        Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
        Win32::{
            Foundation::{FILETIME, HANDLE, UNICODE_STRING},
            System::Threading::{
                GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME,
                PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            },
        },
    };

    pub fn of_tree(
        tree: &Tree,
        session: Uuid,
        procs: &[Proc],
        marks: &mut HashMap<u32, Uuid>,
        programs: &mut HashSet<u32>,
    ) {
        members(tree, procs).unwrap_or_default().into_iter().for_each(|id| _ = marks.insert(id, session));
        programs.extend(tree.program());
    }

    /// All in its job, and what it has outside of that: one whose starter has ended is found no other way.
    pub fn members(tree: &Tree, procs: &[Proc]) -> Option<Vec<u32>> {
        tree.sees(procs).ok().filter(|_| !procs.is_empty())
    }

    /// So many programs were opened, for a test.
    #[cfg(test)]
    static OPENED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn open(id: u32, rights: u32) -> Option<OwnedHandle> {
        #[cfg(test)]
        OPENED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // SAFETY: the handle is checked, and closed when it goes.
        unsafe {
            let it = OpenProcess(rights, 0, id);
            (!it.is_null()).then(|| OwnedHandle::from_raw_handle(it))
        }
    }

    fn born(it: &OwnedHandle) -> Option<i64> {
        let mut times = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [made, gone, kernel, user] = &mut times;
        // SAFETY: the handle is open, and each pointer is to a local.
        let got = unsafe { GetProcessTimes(it.as_raw_handle(), made, gone, kernel, user) };
        let at = (i64::from(made.dwHighDateTime) << 32) | i64::from(made.dwLowDateTime);
        (got != 0 && gone.dwLowDateTime == 0 && gone.dwHighDateTime == 0).then(|| moment(at))
    }

    /// Of tenths of a microsecond since 1601.
    fn moment(at: i64) -> i64 {
        at / 10_000 - 11_644_473_600_000
    }

    pub fn birth(id: u32) -> Option<i64> {
        born(&open(id, PROCESS_QUERY_LIMITED_INFORMATION)?)
    }

    /// The moment is kept with each program, and nothing changes it.
    pub fn ticks(id: u32) -> Option<i64> {
        birth(id)
    }

    pub fn procs() -> Vec<Proc> {
        let all = nova_first::seen().into_iter().filter(|it| it.id > 4);
        let mut all: Vec<Proc> =
            all.map(|it| Proc { id: it.id, parent: it.parent, group: it.id, born: moment(it.born) }).collect();
        // A number is given again: nobody was started by one that is younger.
        let births: HashMap<u32, i64> = all.iter().map(|it| (it.id, it.born)).collect();
        all.iter_mut()
            .filter(|it| births.get(&it.parent).is_some_and(|born| *born > it.born))
            .for_each(|it| it.parent = 0);
        all
    }

    /// Read only of one `left` alone: for any other whoever started it says whose it is.
    pub fn mark(it: &Proc, left: bool) -> Option<Uuid> {
        if left { once(it, || nova_first::told(it.id, SESSION)?.parse().ok()) } else { None }
    }

    pub fn environment(_: u32) -> Option<Vec<u8>> {
        None
    }

    pub fn file(id: u32) -> Option<String> {
        let it = open(id, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut room = vec![0u16; 1 << 15];
        let mut long = room.len() as u32;
        // SAFETY: the handle is open, and the size is that of the room.
        let got = unsafe { QueryFullProcessImageNameW(it.as_raw_handle(), 0, room.as_mut_ptr(), &raw mut long) };
        (got != 0).then(|| String::from_utf16_lossy(&room[..long as usize]))
    }

    /// All in one word, as Windows keeps it.
    pub fn line(id: u32) -> Vec<String> {
        let Some(it) = open(id, PROCESS_QUERY_LIMITED_INFORMATION) else { return vec![] };
        let mut room = vec![0usize; 8 << 10];
        let mut size = 0;
        // SAFETY: the size is that of the room, in bytes. What comes back is a record whose pointer leads into the room.
        unsafe {
            let bytes = size_of_val(&*room) as u32;
            if NtQueryInformationProcess(
                it.as_raw_handle(),
                ProcessCommandLineInformation,
                room.as_mut_ptr().cast(),
                bytes,
                &raw mut size,
            ) < 0
            {
                return vec![];
            }
            let line = &*room.as_ptr().cast::<UNICODE_STRING>();
            if line.Buffer.is_null() {
                return vec![];
            }
            vec![String::from_utf16_lossy(std::slice::from_raw_parts(line.Buffer, usize::from(line.Length) / 2))]
        }
    }

    /// The list of programs has one until all that it had open is closed.
    pub fn is_over(_: &Proc) -> bool {
        true
    }

    /// Nothing there hears a gentle word.
    pub fn end(it: &Proc, _: bool) {
        let Some(open) = open(it.id, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE) else { return };
        if born(&open) == Some(it.born) {
            // SAFETY: the handle is open, and it is the same program that was found.
            unsafe { TerminateProcess(open.as_raw_handle(), 1) };
        }
    }

    /// Whether it is in one of these jobs itself, also in one of its own inside of that.
    pub fn is_in(it: &Proc, jobs: &[Arc<Tree>]) -> bool {
        let Some(open) = open(it.id, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
        born(&open) == Some(it.born) && jobs.iter().any(|job| job.has(&open))
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(it: HANDLE) -> i32;
        fn NtResumeProcess(it: HANDLE) -> i32;
    }

    /// The system counts how often one was told to pause, so each is told once, and once to go on.
    pub fn stands(id: u32, birth: i64, on: bool) -> bool {
        let Some(open) = open(id, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SUSPEND_RESUME) else { return false };
        let it = open.as_raw_handle();
        // SAFETY: the handle is open, and it is the same program that was found.
        born(&open) == Some(birth) && unsafe { if on { NtSuspendProcess(it) } else { NtResumeProcess(it) } } >= 0
    }

    /// While an agent works it looks every two seconds, and each time it opened every program of the computer to ask when it
    /// began. What is ended goes by that moment, so it has to be the same one.
    #[cfg(test)]
    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_look_at_all_programs_opens_none_of_them_and_knows_when_each_began() {
        use std::{os::windows::process::CommandExt as _, sync::atomic::Ordering::SeqCst};
        let mut child = std::process::Command::new("cmd");
        child.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        child.args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
        let mut child = child.spawn().unwrap();
        let was = OPENED.load(SeqCst);
        let all = procs();
        let opened = OPENED.load(SeqCst) - was;
        let its = all.iter().find(|it| it.id == child.id()).copied();
        // Of those that this test may open.
        let says: Vec<_> = all.iter().filter_map(|it| Some((it.id, it.born, birth(it.id)?))).collect();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(its.unwrap().parent, std::process::id());
        assert!(says.len() > 5 && says.iter().all(|it| it.1 == it.2), "{says:?}");
        // The system takes it from its list a moment after it says that it has ended.
        let until = Instant::now() + Duration::from_secs(5);
        while procs().iter().any(|it| it.id == child.id()) {
            assert!(Instant::now() < until, "its number is still there, and the program is not");
            sleep(Duration::from_millis(5));
        }
        assert_eq!(opened, 0, "of {} programs", all.len());
    }
}

/// The first talk starts the helper, and later ones ask that very one for what they run. Seen of the real one, 19.9.0: Stop
/// in one project ended the site of another.
#[cfg(all(test, unix))]
#[test]
fn what_omp_runs_for_another_talk_is_no_command_of_the_first() {
    use std::{os::unix::process::CommandExt, process::Command};
    let [first, second] = [Uuid::now_v7(), Uuid::now_v7()];
    // Of the second one nobody can read whose it is, as a Mac has it with its own programs.
    let does = "import os, subprocess, sys
runs = lambda env: subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(6)'], env=env, start_new_session=True)
all = [runs({**os.environ, sys.argv[2]: sys.argv[3]}), runs({})]
[it.wait() for it in all]";
    let mut helper = Command::new("/usr/bin/env");
    helper
        .args(["python3", "-c", does, "__omp_worker_daemon", SESSION, &second.to_string()])
        .env(SESSION, first.to_string());
    let mut helper = helper.process_group(0).spawn().unwrap();
    let of = |session| all().into_iter().filter(|it| it.session == session).collect::<Vec<_>>();
    let end = Instant::now() + Duration::from_secs(15);
    while of(second).is_empty() {
        assert!(Instant::now() < end, "it never ran");
        sleep(Duration::from_millis(30));
    }
    let (theirs, firsts) = (of(second), of(first));
    assert!(theirs.iter().all(stop));
    helper.wait().unwrap();
    assert_eq!(theirs.len(), 1, "{theirs:?}");
    assert!(firsts.is_empty(), "Stop in the first one would end it: {firsts:?}");
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{net::TcpStream, process::Command};

    fn port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    #[ignore = "numbers, by hand"]
    fn what_one_look_for_a_program_costs() {
        let folder = tempfile::tempdir().unwrap();
        let mut all: Vec<_> = (0..200)
            .map(|_| {
                let began = Instant::now();
                assert_eq!(who(folder.path()), Who::default());
                began.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        all.sort_by(f64::total_cmp);
        println!(
            "{} programs: p50 {:.1} ms, p95 {:.1} ms, most {:.1} ms",
            system::procs().len(),
            all[100],
            all[190],
            all[199]
        );
    }

    fn until(what: &str, is: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !is() {
            assert!(Instant::now() < end, "never: {what}");
            sleep(Duration::from_millis(30));
        }
    }

    /// `sudo` runs as somebody else. If it were not seen, a command that goes on would be said to have ended.
    #[test]
    fn a_program_of_somebody_else_is_seen_too() {
        let said = Command::new("/bin/ps").args(["-axo", "pid=,uid="]).output().unwrap().stdout;
        let said = String::from_utf8(said).unwrap();
        let first = |line: &str| {
            line.split_whitespace().collect::<Vec<_>>()[..] == [line.split_whitespace().next().unwrap(), "0"]
        };
        let first: HashSet<u32> = said
            .lines()
            .filter(|it| first(it))
            .map(|it| it.split_whitespace().next().unwrap().parse().unwrap())
            .collect();
        let seen: Vec<_> = system::procs().into_iter().filter(|it| first.contains(&it.id)).collect();
        assert!(!seen.is_empty(), "the system has some of its own");
        assert!(seen.iter().all(|it| it.born > 0), "nobody could tell it from another with its number: {seen:?}");
    }

    /// Between a look and the end of a program its number can go to another one, which is the person's.
    #[test]
    fn one_that_got_the_number_of_another_is_never_ended() {
        let mut theirs = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let id = theirs.id();
        let real = born(id).unwrap();
        let is = |born| Proc { id, parent: 1, group: id, born };
        for old in [real - 1, 0] {
            cut(&Ran::of(is(old)));
            stop(&Ran::of(is(old)));
            assert!(within(&Look::now(), Uuid::nil(), (id, old), true).is_none());
            assert!(ids_under(id, Some(old), &system::procs()).is_empty());
        }
        assert_eq!(theirs.try_wait().unwrap(), None, "it was ended");
        assert!(within(&Look::now(), Uuid::nil(), (id, real), true).is_some());
        // One whose parent has gone since is still the same.
        assert!(stop(&Ran::of(is(real))));
        assert!(theirs.wait().unwrap().code().is_none());
    }

    /// The shell that started it is gone, its number belongs to nobody, and the one that listens is a child of a child.
    #[test]
    fn a_server_is_found_and_ended_with_its_children_when_nobody_is_left_who_started_it() {
        let [one, two] = [Uuid::now_v7(), Uuid::now_v7()];
        let doors = [port(), port()];
        /// Groups of programs, each with the shell as its first.
        struct Ends(Vec<u32>);
        impl Drop for Ends {
            fn drop(&mut self) {
                self.0
                    .iter()
                    .for_each(|it| _ = Command::new("/bin/kill").args(["-9", "--", &format!("-{it}")]).status());
            }
        }
        let mut ends = Ends(vec![]);
        for (session, door) in [one, two].into_iter().zip(doors) {
            let serve =
                format!("(sh -c '/usr/bin/python3 -m http.server {door} --bind 127.0.0.1; true' >/dev/null 2>&1 &)");
            let mut shell = Command::new("sh");
            shell.args(["-c", &serve]).env(SESSION, session.to_string());
            let mut shell = std::os::unix::process::CommandExt::process_group(&mut shell, 0).spawn().unwrap();
            ends.0.push(shell.id());
            assert!(shell.wait().unwrap().success());
        }
        let open = |door: u16| TcpStream::connect(("127.0.0.1", door)).is_ok();
        until("both listen", || doors.iter().all(|it| open(*it)));
        let find = |session| all().into_iter().find(|it| it.session == session);
        let ran = find(one).unwrap();
        assert_eq!(ran.ports, [doors[0]]);
        assert!(!ran.near && ran.all.len() >= 2, "{ran:?}");
        let began = Instant::now();
        assert!(stop(&ran));
        assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
        assert_eq!(doors.map(open), [false, true], "only that one: {doors:?}");
        assert!(find(one).is_none());
        assert!(stop(&find(two).unwrap()));
    }

    /// The shell of an agent: it starts each command as the first of a group of its own, and that one is soon gone.
    struct Agent(std::process::Child);
    impl Agent {
        fn new() -> Self {
            let does = "set -m; while read what; do /bin/sh -c \"$what\" & done; wait";
            let mut it = Command::new("/bin/sh");
            it.args(["-c", does]).stdin(std::process::Stdio::piped());
            Self(std::os::unix::process::CommandExt::process_group(&mut it, 0).spawn().unwrap())
        }
        fn starts(&mut self, seconds: u32) {
            let line = format!("/bin/sleep {seconds} & /bin/sleep 0.1\n");
            std::io::Write::write_all(self.0.stdin.as_mut().unwrap(), line.as_bytes()).unwrap();
        }
    }
    impl Drop for Agent {
        fn drop(&mut self) {
            _ = self.0.kill();
            _ = self.0.wait();
        }
    }
    fn of(session: Uuid) -> Vec<Ran> {
        all().into_iter().filter(|it| it.session == session).collect()
    }
    /// The one `sleep` of so many seconds, once whoever started it is gone.
    fn sleeps(seconds: u32) -> Proc {
        let find = || {
            let is = |it: &Proc| it.parent == 1 && system::line(it.id) == ["/bin/sleep", &seconds.to_string()];
            system::procs().into_iter().find(is)
        };
        until("it sleeps", || find().is_some());
        find().unwrap()
    }

    /// The next message can start a new program of the agent. What the one before it left still runs for the session.
    #[test]
    fn what_a_program_left_stays_when_the_session_has_a_second_one() {
        let session = Uuid::now_v7();
        let (mut first, mut second) = (Agent::new(), Agent::new());
        starts::watch(first.0.id(), session);
        starts::speaks(first.0.id());
        first.starts(61);
        // For a moment it is still the shell that becomes it.
        until("it is known", || of(session).iter().any(|it| it.line == ["/bin/sleep", "61"]));
        drop(first);
        starts::watch(second.0.id(), session);
        second.starts(62);
        let helper = sleeps(62);
        starts::speaks(second.0.id());
        let ran = of(session);
        assert_eq!(ran.iter().map(|it| it.line.join(" ")).collect::<Vec<_>>(), ["/bin/sleep 61"]);
        assert!(stop(&ran[0]));
        system::end(&helper, true);
    }

    /// The programs of Apple show nobody what they were started with, and most others do. So a helper of its own that an
    /// agent leaves behind counted as a command of the session.
    #[test]
    fn a_helper_that_shows_whose_it_is_is_no_command() {
        const HERE: &str = "NOVA_TEST_HELPER";
        if std::env::var_os(HERE).is_some() {
            return std::thread::sleep(Duration::from_secs(20));
        }
        let (session, me) = (Uuid::now_v7(), std::env::current_exe().unwrap());
        let mut agent = Agent::new();
        starts::watch(agent.0.id(), session);
        let name = "runs::tests::a_helper_that_shows_whose_it_is_is_no_command";
        let line = format!("{SESSION}={session} {HERE}=1 '{}' --exact {name} & /bin/sleep 0.1\n", me.display());
        std::io::Write::write_all(agent.0.stdin.as_mut().unwrap(), line.as_bytes()).unwrap();
        let find = || system::procs().into_iter().find(|it| it.parent == 1 && system::mark(it, true) == Some(session));
        until("the helper runs alone", || find().is_some());
        starts::speaks(agent.0.id());
        let ran = of(session);
        system::end(&find().unwrap(), true);
        assert!(ran.is_empty(), "{ran:?}");
    }

    /// The number of a command of long ago is given again, to a program of the person, and nobody looked meanwhile. If it
    /// counted, it would be ended with the session.
    #[test]
    fn who_gets_the_number_of_a_command_again_is_nobodys() {
        let session = Uuid::now_v7();
        let mut other = Agent::new();
        let me = other.0.id();
        let real = starts::identity(me).unwrap().own;
        // One less than the real one can be this test, and that did start it.
        let nobody = u64::MAX;
        // It leads its group itself, and is another one than the one that was started.
        starts::began(me, nobody, 1, session, false);
        assert!(of(session).is_empty());
        starts::began(me, real, 1, session, false);
        assert_eq!(of(session).len(), 1, "that very one is");
        // Now its first is gone, and somebody it started is all that is left.
        other.starts(63);
        let left = sleeps(63);
        starts::began(left.group, nobody, 1, session, false);
        let all = of(session);
        assert!(all.iter().all(|it| !it.all.contains(&left)), "{all:?}");
        // Seen as somebody else's it is not kept, so it does not count later either.
        assert!(starts::knows(me) && !starts::knows(left.group));
        system::end(&left, true);
    }

    /// While it closes what it has open the list of programs leaves one out already. Who starts it again would hear that the
    /// port is taken.
    #[test]
    fn what_was_ended_has_given_its_port_back() {
        for n in 0..20 {
            let door = port();
            let mut serves = Command::new("/usr/bin/nc").args(["-lk", "127.0.0.1", &door.to_string()]).spawn().unwrap();
            until("it listens", || TcpStream::connect(("127.0.0.1", door)).is_ok());
            let root = system::procs().into_iter().find(|it| it.id == serves.id()).unwrap();
            system::end(&root, false);
            while !system::is_over(&root) {}
            let open = TcpStream::connect(("127.0.0.1", door)).is_ok();
            serves.wait().unwrap();
            assert!(!open, "{n}: {door} is still taken");
        }
    }

    /// `cargo test -p nova-agents -- --ignored --nocapture what_one_look_at_all_costs`
    #[test]
    #[ignore]
    fn what_one_look_at_all_costs() {
        all();
        let mut took: Vec<_> = (0..100)
            .map(|_| {
                let at = Instant::now();
                all();
                at.elapsed()
            })
            .collect();
        took.sort();
        println!("{} programs: middle {:?}, 95 of 100 below {:?}", system::procs().len(), took[50], took[95]);
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// No list is no answer: nobody may take it for "nothing runs".
    #[test]
    fn a_look_without_this_very_program_is_none() {
        let mut look = Look::now();
        assert!(look.is_whole());
        look.procs.clear();
        assert!(!look.is_whole());
    }

    /// Hundreds of programs have nothing to do with Nova. Each is asked once who it is, and who came, went or lost its
    /// parent since is seen as before.
    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn a_look_asks_a_program_of_nobody_only_once() {
        use std::os::unix::process::CommandExt;
        // A shell of its own over fifty that sleep, so that none is below this test.
        let mut starts = std::process::Command::new("sh");
        starts.args(["-c", "sh -c 'for i in $(seq 50); do sleep 60 & done; echo $$; wait' & sleep 0.2"]);
        let said = {
            let mut it = starts.process_group(0).stdout(std::process::Stdio::piped()).spawn().unwrap();
            let mut said = String::new();
            use std::io::BufRead;
            std::io::BufReader::new(it.stdout.take().unwrap()).read_line(&mut said).unwrap();
            it.wait().unwrap();
            said
        };
        let shell: u32 = said.trim().parse().unwrap();
        struct Ends(u32);
        impl Drop for Ends {
            fn drop(&mut self) {
                let group = system::procs().into_iter().find(|it| it.id == self.0 || it.parent == self.0);
                // SAFETY: only signals the group that this test made.
                group.into_iter().for_each(|it| _ = unsafe { libc::kill(-(it.group as i32), libc::SIGKILL) });
            }
        }
        let _ends = Ends(shell);
        let sleeps = |look: &Look| look.procs.iter().filter(|it| it.parent == shell).copied().collect::<Vec<_>>();
        let end = Instant::now() + Duration::from_secs(15);
        while sleeps(&Look::now()).len() < 50 {
            assert!(Instant::now() < end, "they never came");
            sleep(Duration::from_millis(30));
        }
        // Until then one may still become something else.
        sleep(Duration::from_millis(2_500));
        all();

        let before = system::ASKED.with(std::cell::Cell::get);
        let look = Look::now();
        let asked = system::ASKED.with(std::cell::Cell::get) - before;
        let theirs = sleeps(&look);
        assert_eq!(theirs.len(), 50);
        assert!(look.procs.len() >= asked + 50, "{asked} of {} were asked again", look.procs.len());
        for it in &theirs {
            assert_eq!(system::birth(it.id), Some(it.born));
        }

        // SAFETY: a program of this test.
        unsafe { libc::kill(theirs[0].id as i32, libc::SIGKILL) };
        let end = Instant::now() + Duration::from_secs(15);
        while sleeps(&Look::now()).len() != 49 {
            assert!(Instant::now() < end, "one that ended is still there");
            sleep(Duration::from_millis(30));
        }
        // SAFETY: as above.
        unsafe { libc::kill(shell as i32, libc::SIGKILL) };
        let last = theirs[1].id;
        let parent = |look: &Look| look.procs.iter().find(|it| it.id == last).map(|it| it.parent);
        while parent(&Look::now()) == Some(shell) {
            assert!(Instant::now() < end, "its parent is gone, and it still stands there");
            sleep(Duration::from_millis(30));
        }
        assert!(parent(&Look::now()).is_some());
    }

    /// The system gives the number of one that ended to another. Only who may say which number comes next can wait for it.
    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    #[ignore = "needs the right to say which number comes next"]
    fn who_gets_the_number_of_a_program_of_nobody_is_seen_as_another() {
        let starts = || {
            let said = std::process::Command::new("sh").args(["-c", "sleep 60 >/dev/null & echo $!"]).output().unwrap();
            String::from_utf8(said.stdout).unwrap().trim().parse::<u32>().unwrap()
        };
        let first = starts();
        sleep(Duration::from_millis(2_500));
        all();
        let of = |id: u32| Look::now().procs.into_iter().find(|it| it.id == id);
        let before = of(first).unwrap();
        // SAFETY: a program of this test.
        let ends = |id: u32| unsafe { libc::kill(id as i32, libc::SIGKILL) };
        ends(first);
        while std::path::Path::new(&format!("/proc/{first}")).exists() {
            sleep(Duration::from_millis(10));
        }
        // The shell gets the number before it.
        std::fs::write("/proc/sys/kernel/ns_last_pid", (first - 2).to_string()).unwrap();
        let second = starts();
        let after = of(second);
        ends(second);
        assert_eq!(second, first, "another program was faster, once more");
        assert!(after.unwrap().born > before.born);
    }
}
