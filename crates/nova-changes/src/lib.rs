//! What changed in a folder and why, what of it a person keeps or drops, and what goes into a commit.
//!
//! `repo` remembers how a folder looked, `patch` says what is different between two such moments, `lines` who wrote what,
//! `steps` what that means, `edit` makes the bytes of a file with some lines put back, `act` does what the person asks,
//! `out` commits and sends, `noted` writes down what is remembered.
//! All work goes through git's own program. Everything here may take long: call it where nothing waits for it.

mod act;
mod both;
mod came;
mod clear;
mod copy;
mod edit;
mod git;
mod goal;
mod here;
mod index;
mod lines;
mod noted;
mod out;
mod pairs;
mod parcel;
mod patch;
pub mod pull;
mod repo;
mod see;
mod settings;
mod steps;

pub use git::{Gh, Heard, NO_GH, Own, Program, Result, Said, find};
pub use parcel::{Weighs, is_key};
pub use patch::is_picture;
pub use repo::LARGE;

use came::Last;
use git::no;
use noted::{Jobs, Note, Pen};
use nova_model::{ItemId, Ms, NO_GIT, NoCode, RunId, ThingId, Wrote, changes::Pull, files};
use repo::{Moment, Repo, now};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

/// Jobs and steps back that are remembered for one folder.
const JOBS: usize = 100;
const BACK: usize = 200;
/// Looks of one folder that are known by their name: what a window reads line by line.
const LOOKS: usize = 6;
/// So many bytes of them stay in memory beside the last one, of all folders together. One of a new lock file has millions.
const HOLDS: usize = 8 << 20;
/// So many files that a command wrote are told at the end of a turn. More than that nobody reads there.
pub const WROTE: usize = 500;

/// As on a busy computer: it stays at this place as long as a file beside `home` names it.
#[cfg(feature = "pretend")]
fn holds(home: &Path, at: &str) {
    while fs::read_to_string(home.with_file_name("holds")).is_ok_and(|it| it == at) {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The programs that do the work. `gh` is only needed for a pull request.
#[derive(Clone)]
pub struct Tools {
    pub git: PathBuf,
    pub gh: Option<Arc<dyn Gh>>,
}

impl Tools {
    pub fn find() -> Option<Self> {
        Some(Self { git: find("git")?, gh: find("gh").map(|gh| Arc::new(Own(gh)) as _) })
    }
}

/// Everything that Nova remembers about changes, one `Book` for each repository.
pub struct Shelf {
    home: PathBuf,
    tools: Box<dyn Fn() -> Option<Tools> + Send + Sync>,
    books: Mutex<HashMap<PathBuf, Arc<Book>>>,
    /// Git looks at these for the first time. Whoever wants another folder does not wait for it.
    opening: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    copies: Mutex<Copies>,
    /// One of them is whole now, or gone.
    settled: Condvar,
    looks: Arc<see::Looks>,
    /// Whether git here can bring back what changed in a copy.
    merges: OnceLock<bool>,
}

/// Those that are just made or cleared away, by where they lie, and how often that was begun.
#[derive(Default)]
struct Copies {
    going: HashSet<PathBuf>,
    begun: u64,
}

/// As long as this lives a copy is not whole, and only who has it opens that.
struct Alone<'a>(&'a Shelf, PathBuf);

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        self.0.copies.lock().unwrap_or_else(PoisonError::into_inner).going.remove(&self.1);
        self.0.settled.notify_all();
    }
}

impl Shelf {
    /// `tools` is asked again as long as there is no git: somebody may bring it while Nova runs.
    pub fn new(home: PathBuf, tools: impl Fn() -> Option<Tools> + Send + Sync + 'static) -> Self {
        Self {
            home,
            tools: Box::new(tools),
            books: Mutex::default(),
            opening: Mutex::default(),
            copies: Mutex::default(),
            settled: Condvar::new(),
            looks: Arc::default(),
            merges: OnceLock::new(),
        }
    }

    /// The book of the repository that this folder is in. Two folders of one repository have the same.
    pub fn book(&self, folder: &Path) -> Result<Arc<Book>> {
        self.opens(folder, false)
    }

    /// `makes`: for who makes this copy or clears it away. All others wait until it is whole: half of one looks like a folder of
    /// its own, whose files Nova would keep and look for elsewhere.
    fn opens(&self, folder: &Path, makes: bool) -> Result<Arc<Book>> {
        let half = |it: &mut Copies| !makes && folder.ancestors().any(|at| it.going.contains(at));
        let known = || {
            let book = self.books.lock().unwrap_or_else(PoisonError::into_inner).get(folder).cloned();
            book.filter(|b| b.still_there(folder))
        };
        loop {
            let copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
            let begun = self.settled.wait_while(copies, half).unwrap_or_else(PoisonError::into_inner).begun;
            if let Some(book) = known() {
                return Ok(book);
            }
            let opening =
                self.opening.lock().unwrap_or_else(PoisonError::into_inner).entry(folder.into()).or_default().clone();
            let _alone = opening.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(book) = known() {
                return Ok(book);
            }
            let Some(tools) = (self.tools)() else { return no(NoCode::Failed, NO_GIT) };
            let repo = if folder.is_dir() {
                Repo::open(folder, &tools.git, &self.home)
            } else {
                no(NoCode::Missing, format!("The folder {} is not there.", folder.display()))
            };
            let mut books = self.books.lock().unwrap_or_else(PoisonError::into_inner);
            // One was begun meanwhile, so this may be what lay there before.
            if self.copies.lock().unwrap_or_else(PoisonError::into_inner).begun != begun {
                continue;
            }
            let repo = repo?;
            let same = books.values().find(|b| b.root == repo.root && b.is_repo == repo.git_dir.is_some()).cloned();
            let book = same.unwrap_or_else(|| Arc::new(Book::new(repo, tools.gh, self.looks.clone())));
            books.insert(folder.into(), book.clone());
            return Ok(book);
        }
    }

    /// Nobody else opens the copy that lies here until this goes.
    fn alone(&self, at: &Path) -> Alone<'_> {
        let copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        let mut copies =
            self.settled.wait_while(copies, |it| it.going.contains(at)).unwrap_or_else(PoisonError::into_inner);
        copies.going.insert(at.into());
        copies.begun += 1;
        Alone(self, at.into())
    }

    /// The book that this look was made from.
    pub fn with(&self, look: &str) -> Result<Arc<Book>> {
        let of = self.looks.of(look);
        let books = self.books.lock().unwrap_or_else(PoisonError::into_inner);
        let book = of.and_then(|(root, is_repo)| books.values().find(|b| b.of() == (&root, is_repo)).cloned());
        book.map_or_else(|| no(NoCode::Late, see::OLD), Ok)
    }

    /// Lets go of the looks in which nobody read for so long. They are made again for whoever reads on. Whether others are
    /// still in memory.
    pub fn rests(&self, after: Duration) -> bool {
        self.looks.rests(after)
    }

    /// How many looks stay for whoever reads on in them, and how many bytes those have.
    pub fn holds(&self) -> (usize, usize) {
        self.looks.holds()
    }
}

/// One repository, or a folder without one.
pub struct Book {
    pub root: PathBuf,
    is_repo: bool,
    inner: Mutex<Inner>,
    /// Reading goes on while something else is worked out. Those of all books.
    looks: Arc<see::Looks>,
    /// The pull request as GitHub told it last.
    pull: Mutex<Option<Pull>>,
}

struct Inner {
    repo: Repo,
    gh: Option<Arc<dyn Gh>>,
    state: State,
    pen: Pen,
    /// Turns that go on now. One without an end that is not among them was cut off.
    going: HashSet<RunId>,
    /// Git knows who commits. Asked until it does.
    named: std::sync::atomic::AtomicBool,
    /// Of a turn that went to another branch: which of it is its own.
    own: Last,
}

/// What was put aside because it could not be read.
const BROKEN: &str = "state.broken.json";

/// What outlives the host, in one file.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Another name each time that all of it is written.
    whole: uuid::Uuid,
    stage: uuid::Uuid,
    /// Counts what was decided, so that two looks with other decisions have other names.
    turn: u64,
    jobs: Jobs,
    /// Of the last turn of these nobody knows how the folder was before.
    missed: Vec<ThingId>,
    /// Parts by their id, whole or some of their lines.
    kept: BTreeMap<String, Option<Vec<u32>>>,
    /// What of them is in a commit already.
    done: BTreeMap<String, Option<Vec<u32>>>,
    undo: Vec<Undo>,
    /// A commit whose files the person's index does not know yet: the one before it and itself.
    sync: Option<(Option<String>, String)>,
    /// Pull requests by their branch.
    urls: BTreeMap<String, String>,
    /// This is a copy that a helper has for itself.
    origin: Option<copy::Origin>,
}

impl State {
    /// Beside the files even when Nova keeps its books on another disk.
    fn parts(&self, repo: &Repo) -> PathBuf {
        repo.root.join(format!(".nova-part-{}", self.stage))
    }

    /// Whether this is kept from now on, and which lines of it. Gives what was decided before.
    fn decide(&mut self, id: &str, now: Option<Option<Vec<u32>>>) -> Option<Option<Vec<u32>>> {
        match now {
            Some(now) => self.kept.insert(id.into(), now),
            None => self.kept.remove(id),
        }
    }

    fn take_back(&mut self, kept: BTreeMap<String, Option<Option<Vec<u32>>>>) {
        kept.into_iter().for_each(|(id, was)| _ = self.decide(&id, was));
    }

    /// Whether something of a part, or a file without parts, was kept and is in no commit yet.
    fn waits(&self, id: &str) -> bool {
        match (self.kept.get(id), self.done.get(id)) {
            (None, _) | (_, Some(None)) => false,
            (Some(Some(kept)), Some(Some(done))) => kept.iter().any(|line| !done.contains(line)),
            _ => true,
        }
    }
}

/// One turn of an agent.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Job {
    run: RunId,
    thing: ThingId,
    /// Without `raw` in memory: `Jobs::before` gives it.
    before: Moment,
    #[serde(skip)]
    lay: u32,
    /// Nothing while it runs, or when the host died in it.
    after: Option<Moment>,
    steps: Vec<Step>,
    /// It may have changed something before `before`.
    #[serde(default)]
    late: bool,
}

/// The agent said that it changed a file.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Step {
    item: Option<ItemId>,
    at: Ms,
    path: String,
    /// What was there before the first step on it, and what is there now.
    was: Option<String>,
    is: Option<String>,
    why: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Undo {
    words: String,
    /// What was compared with when it happened, and how many parts were dropped.
    base: String,
    dropped: u32,
    files: Vec<Before>,
    /// Decisions as they were.
    kept: BTreeMap<String, Option<Option<Vec<u32>>>>,
    /// The job that it was, when a copy was taken over. Without an end that was cut off, and goes on from there.
    #[serde(default)]
    run: Option<RunId>,
}

/// A file before and after something was dropped, byte for byte.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Before {
    path: String,
    was: Option<patch::Side>,
    is: Option<patch::Side>,
}

impl Book {
    fn new(repo: Repo, gh: Option<Arc<dyn Gh>>, looks: Arc<see::Looks>) -> Self {
        let mut state = State::read(&repo.own);
        if !state.stage.is_nil() {
            let _ = fs::remove_dir_all(state.parts(&repo));
        }
        state.stage = uuid::Uuid::now_v7();
        let (root, is_repo) = (repo.root.clone(), repo.git_dir.is_some());
        Self {
            root,
            is_repo,
            inner: Mutex::new(Inner {
                repo,
                gh,
                state,
                pen: Pen::default(),
                going: HashSet::new(),
                named: Default::default(),
                own: Last::default(),
            }),
            looks,
            pull: Mutex::default(),
        }
    }

    fn of(&self) -> see::Of<'_> {
        (&self.root, self.is_repo)
    }

    /// Whether git would still say the same of this folder: that the nearest `.git` above it is the one of this book.
    fn still_there(&self, folder: &Path) -> bool {
        let Ok(folder) = files::real(folder) else { return false };
        let top = folder.ancestors().find(|it| files::has_git(it));
        top.map(files::bare) == self.is_repo.then(|| files::bare(&self.root))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first look at a folder is the dear one. This is it, for whoever asks next.
    pub fn look_ahead(&self) {
        let _ = self.inner().repo.moment();
    }

    /// A turn is about to begin: remembers how everything lies now.
    pub fn begins(&self, thing: ThingId, run: RunId) -> Result<()> {
        let mut it = self.inner();
        let before = match it.repo.moment() {
            Ok(before) => before,
            Err(e) => {
                it.state.missed.retain(|other| *other != thing);
                it.state.missed.push(thing);
                it.save()?;
                return Err(e);
            }
        };
        it.going.insert(run);
        it.repo.begins(&before.tree);
        let begins = it.state.begins(thing, run, before);
        it.note(vec![begins], true)
    }

    /// The agent said that it changed something. Without a path it did not say what: then git is asked.
    pub fn step(&self, run: RunId, item: Option<ItemId>, path: Option<&Path>, why: &str) -> Result<()> {
        let mut it = self.inner();
        let Some(job) = it.state.jobs.iter().rposition(|j| j.run == run) else { return Ok(()) };
        let began = it.state.jobs[job].before.clone();
        let before = began.tree.clone();
        let paths = match path.map(|p| it.below(p)) {
            Some(Some(path)) => vec![path],
            // Outside of this repository.
            Some(None) => return Ok(()),
            None => {
                let now = it.repo.moment()?;
                let known = |path: &str, id: &str| {
                    let last = it.state.jobs.iter().flat_map(|j| &j.steps).rfind(|s| s.path == path);
                    last.is_some_and(|s| s.is.as_deref() == Some(id))
                };
                let own = came::work(&it.repo, &began, &now, &mut Last::default())?
                    .map_or_else(|| [before.clone(), now.tree], |own| [own.before.tree, own.now.tree]);
                let changed = see::names(&it.repo, &own[0], &own[1])?;
                changed.into_iter().filter(|(path, id)| !known(path, id)).map(|(path, _)| path).collect()
            }
        };
        let mut notes = vec![];
        // Each has a time of its own, so that they are shown in their order. Two can come within one of these. One that is much later
        // than now is from before somebody set the clock back.
        let soon = now() + 1_000;
        let steps = it.state.jobs.iter().flat_map(|j| &j.steps).map(|s| s.at).filter(|at| *at < soon);
        let mut last = steps.max().unwrap_or_default();
        for path in paths {
            let first = !it.state.jobs[job].steps.iter().any(|s| s.path == path);
            let was = if first { it.repo.was(&before, &path) } else { None };
            let (is, why) = (it.repo.version(&path), why.trim().to_owned());
            last = now().max(last + 1);
            notes.push(Note::Step(run, Step { item, at: last, path, was, is, why }));
        }
        it.note(notes, false)
    }

    /// This turn was at work already when it was noted how the folder was.
    pub fn late(&self, run: RunId) {
        let _ = self.inner().note(vec![Note::Late(run)], false);
    }

    /// The turn is over. Gives what is different though no step says so: a command wrote it.
    pub fn ends(&self, run: RunId) -> Result<Vec<Wrote>> {
        let mut all = self.over(run)?.unwrap_or_default();
        all.truncate(WROTE);
        Ok(all)
    }

    /// The same, all of them, and nothing at all where nobody knows it: how the folder was is not noted, or another turn was at work in it.
    pub fn over(&self, run: RunId) -> Result<Option<Vec<Wrote>>> {
        let mut it = self.inner();
        it.going.remove(&run);
        // Whoever hears that the turn is over may take the folder away.
        it.repo.hushes();
        let there = |it: &Inner| it.state.jobs.iter().rposition(|j| j.run == run);
        let Some(before) = there(&it).map(|job| it.state.jobs[job].before.clone()) else { return Ok(None) };
        let mut after = it.repo.moment()?;
        // All lies as it did, and git's log says that the folder was elsewhere meanwhile.
        if before.tree == after.tree && (before.log.is_none() || before.log != after.log) {
            let own = came::work(&it.repo, &before, &after, &mut Last::default())?;
            after.made = own.is_some_and(|own| own.before.tree != own.now.tree);
        }
        it.note(vec![State::ends(run, after)], true)?;
        // One that changed nothing is not remembered.
        let wrote = there(&it).map_or(Ok(Some(vec![])), |job| it.wrote(&it.state.jobs[job]));
        it.lets_go();
        wrote
    }

    /// A turn that was about to begin never did: what is different since then is nobody's work in it. As one that changed
    /// nothing it is not remembered.
    pub fn never_was(&self, run: RunId) -> Result<()> {
        let mut it = self.inner();
        it.going.remove(&run);
        it.repo.hushes();
        it.lets_go();
        let before = it.state.jobs.iter().rfind(|j| j.run == run).map(|j| j.before.clone());
        before.map_or(Ok(()), |before| it.note(vec![State::ends(run, before)], true))
    }

    /// When a file of code that this turn changed, by a step or with one of these, was last another one: its folder knows, also of
    /// what a command wrote. In a turn that changed no code each file counts. For what is gone the folder says it in which it
    /// was, or the nearest one that is there. Nothing: there is none.
    pub fn changed_at(&self, run: RunId, wrote: &[Wrote]) -> Option<Ms> {
        let it = self.inner();
        let job = it.state.jobs.iter().rfind(|j| j.run == run);
        let steps = job.into_iter().flat_map(|j| &j.steps).map(|s| &s.path);
        let at = |path: &String| {
            let place = it.repo.place(path);
            let there = place.ancestors().find_map(|it| std::fs::symlink_metadata(it).ok())?;
            changed(&there)
        };
        let all: Vec<_> = steps.chain(wrote.iter().map(|it| &it.path)).collect();
        let code = |it: &&&String| nova_model::proof::is_code(it);
        let any = !all.iter().any(|it| code(&it));
        all.iter().filter(|it| any || code(it)).filter_map(|it| at(it)).max()
    }
}

/// When this was last another one, or came there: what is given another name keeps the time of its words.
fn changed(it: &std::fs::Metadata) -> Option<Ms> {
    let at = it.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as Ms;
    #[cfg(unix)]
    let at = at.max(
        std::os::unix::fs::MetadataExt::ctime(it) * 1_000 + std::os::unix::fs::MetadataExt::ctime_nsec(it) / 1_000_000,
    );
    Some(at)
}

impl Inner {
    /// Of turns that go on no more nobody asks what the files were when they began.
    fn lets_go(&mut self) {
        let Self { repo, state, going, .. } = self;
        repo.goes_on(|tree| state.jobs.iter().any(|it| it.before.tree == *tree && going.contains(&it.run)));
    }

    /// What is different after this job and in none of its steps, in reading order. Nothing at all when another one was at work
    /// here meanwhile: nobody knows whose it is then.
    fn wrote(&self, job: &Job) -> Result<Option<Vec<Wrote>>> {
        let Some(after) = &job.after else { return Ok(None) };
        let meanwhile = |other: &Job| {
            other.run != job.run
                && other.before.at < after.at
                && other.after.as_ref().map_or(self.going.contains(&other.run), |its| its.at > job.before.at)
        };
        if self.state.jobs.iter().any(meanwhile) {
            return Ok(None);
        }
        let told = |path: &str| job.steps.iter().any(|step| step.path == path);
        if self.repo.changed_since(&job.before.tree).is_some_and(|mut all| all.all(told)) {
            return Ok(Some(vec![]));
        }
        let own = came::work(&self.repo, &job.before, after, &mut Last::default())?;
        let (before, after) = own.as_ref().map_or((&job.before, after), |own| (&own.before, &own.now));
        let mut all = see::counts(&self.repo, &before.tree, &after.tree)?;
        all.retain(|file| !told(&file.path));
        all.sort_by_key(|file| see::rank(&file.path));
        for file in all.iter_mut().take(WROTE) {
            file.new = self.repo.was(&job.before.tree, &file.path).is_none();
        }
        Ok(Some(all))
    }

    /// A path that an agent named, as git names it.
    fn below(&self, path: &Path) -> Option<String> {
        let whole = self.repo.root.join(path);
        // The folder may be known by another name, say through a link.
        let real = || Some(files::bare(&files::real(whole.parent()?).ok()?).join(whole.file_name()?));
        let below = whole.strip_prefix(&self.repo.root).ok().map(Path::to_path_buf);
        let below = below.or_else(|| real()?.strip_prefix(files::bare(&self.repo.root)).ok().map(Path::to_path_buf))?;
        let parts: Option<Vec<&str>> = below
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .map(|c| match c {
                std::path::Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        parts.map(|p| p.join("/")).filter(|p| !p.is_empty())
    }

    /// Looks from before have other names than those from now on.
    fn decided(&mut self) -> Result<()> {
        self.state.turn += 1;
        self.save()
    }

    fn save(&mut self) -> Result<()> {
        self.state.write(&self.repo.own, &mut self.pen)
    }

    fn note(&mut self, notes: Vec<Note>, sure: bool) -> Result<()> {
        self.state.note(&self.repo.own, &mut self.pen, notes, sure)
    }
}
