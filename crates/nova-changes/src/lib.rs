//! What changed in a folder and why, what of it a person keeps or drops, and what goes into a commit.
//!
//! `repo` remembers how a folder looked, `patch` says what is different between two such moments, `lines` who wrote what,
//! `steps` what that means, `edit` makes the bytes of a file with some lines put back, `act` does what the person asks,
//! `out` commits and sends.
//! All work goes through git's own program. Everything here may take long: call it where nothing waits for it.

mod act;
mod both;
mod copy;
mod edit;
mod git;
mod goal;
mod lines;
mod out;
mod patch;
pub mod pull;
mod repo;
mod see;
mod settings;
mod steps;

pub use git::{Gh, Heard, NO_GH, Own, Program, Result, Said, find};
pub use patch::is_picture;
pub use repo::LARGE;

use git::no;
use nova_model::{ItemId, Ms, NO_GIT, NoCode, RunId, ThingId, Wrote, changes::Pull, files};
use repo::{Moment, Repo, now};
use see::Shown;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

/// Jobs and steps back that are remembered for one folder.
const JOBS: usize = 100;
const BACK: usize = 200;
/// Looks that stay in memory: what a window reads line by line.
const LOOKS: usize = 6;
/// So many files that a command wrote are told at the end of a turn. More than that nobody reads there.
const WROTE: usize = 500;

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
    /// Whether git here can bring back what changed in a copy.
    merges: OnceLock<bool>,
}

impl Shelf {
    /// `tools` is asked again as long as there is no git: somebody may bring it while Nova runs.
    pub fn new(home: PathBuf, tools: impl Fn() -> Option<Tools> + Send + Sync + 'static) -> Self {
        Self {
            home,
            tools: Box::new(tools),
            books: Mutex::default(),
            opening: Mutex::default(),
            merges: OnceLock::new(),
        }
    }

    /// The book of the repository that this folder is in. Two folders of one repository have the same.
    pub fn book(&self, folder: &Path) -> Result<Arc<Book>> {
        let known = || {
            let book = self.books.lock().unwrap_or_else(PoisonError::into_inner).get(folder).cloned();
            book.filter(|b| b.still_there(folder))
        };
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
        if !folder.is_dir() {
            return no(NoCode::Missing, format!("The folder {} is not there.", folder.display()));
        }
        let repo = Repo::open(folder, &tools.git, &self.home)?;
        let mut books = self.books.lock().unwrap_or_else(PoisonError::into_inner);
        let same = books.values().find(|b| b.root == repo.root && b.is_repo == repo.git_dir.is_some()).cloned();
        let book = same.unwrap_or_else(|| Arc::new(Book::new(repo, tools.gh)));
        books.insert(folder.into(), book.clone());
        Ok(book)
    }

    /// The book that this look was made from.
    pub fn with(&self, look: &str) -> Result<Arc<Book>> {
        let books = self.books.lock().unwrap_or_else(PoisonError::into_inner);
        books.values().find(|b| b.known(look).is_ok()).cloned().map_or_else(|| no(NoCode::Late, see::OLD), Ok)
    }
}

/// One repository, or a folder without one.
pub struct Book {
    pub root: PathBuf,
    is_repo: bool,
    inner: Mutex<Inner>,
    /// Reading goes on while something else is worked out. Last used at the end.
    looks: Mutex<Vec<Arc<Shown>>>,
    /// The pull request as GitHub told it last.
    pull: Mutex<Option<Pull>>,
}

struct Inner {
    repo: Repo,
    gh: Option<Arc<dyn Gh>>,
    state: State,
    /// Turns that go on now. One without an end that is not among them was cut off.
    going: HashSet<RunId>,
    /// Git knows who commits. Asked until it does.
    named: std::sync::atomic::AtomicBool,
    /// Only to measure: the last look and when it began.
    last: Option<(std::time::Instant, Moment)>,
}

/// Only to measure: how often git was asked how all lies.
pub static LOOKS_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Inner {
    /// One look that began after somebody asked is as good as an own one.
    fn shared(&mut self, asked: std::time::Instant) -> Result<Moment> {
        let on = std::env::var("NOVA_SHARE").is_ok_and(|it| it == "1");
        if on && let Some((began, moment)) = &self.last && *began >= asked {
            return Ok(Moment { at: repo::now(), ..moment.clone() });
        }
        let began = std::time::Instant::now();
        LOOKS_AT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let moment = self.repo.moment()?;
        self.last = Some((began, moment.clone()));
        Ok(moment)
    }
}

/// What outlives the host, in one file.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    stage: uuid::Uuid,
    /// Counts what was decided, so that two looks with other decisions have other names.
    turn: u64,
    /// Oldest first.
    jobs: Vec<Job>,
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
    before: Moment,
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
    fn new(repo: Repo, gh: Option<Arc<dyn Gh>>) -> Self {
        let file = repo.own.join("state.json");
        // One that cannot be read is put aside: what was decided is lost, no work is.
        let mut state = match fs::read(&file).map(|b| serde_json::from_slice(&b)) {
            Ok(Ok(state)) => state,
            Ok(Err(_)) => {
                let _ = fs::rename(&file, repo.own.join("state.broken.json"));
                State::default()
            }
            Err(_) => State::default(),
        };
        if !state.stage.is_nil() {
            let _ = fs::remove_dir_all(state.parts(&repo));
        }
        state.stage = uuid::Uuid::now_v7();
        let (root, is_repo) = (repo.root.clone(), repo.git_dir.is_some());
        Self {
            root,
            is_repo,
            inner: Mutex::new(Inner { repo, gh, state, going: HashSet::new(), named: Default::default(), last: None }),
            looks: Mutex::default(),
            pull: Mutex::default(),
        }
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
        let asked = std::time::Instant::now();
        let mut it = self.inner();
        let before = it.shared(asked);
        it.state.missed.retain(|other| *other != thing);
        let before = match before {
            Ok(before) => before,
            Err(e) => {
                it.state.missed.push(thing);
                it.save()?;
                return Err(e);
            }
        };
        it.going.insert(run);
        it.state.jobs.push(Job { run, thing, before, after: None, steps: vec![], late: false });
        let many = it.state.jobs.len().saturating_sub(JOBS);
        it.state.jobs.drain(..many);
        it.save()
    }

    /// The agent said that it changed something. Without a path it did not say what: then git is asked.
    pub fn step(&self, run: RunId, item: Option<ItemId>, path: Option<&Path>, why: &str) -> Result<()> {
        let mut it = self.inner();
        let Some(job) = it.state.jobs.iter().rposition(|j| j.run == run) else { return Ok(()) };
        let before = it.state.jobs[job].before.tree.clone();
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
                let changed = see::names(&it.repo, &before, &now.tree)?;
                changed.into_iter().filter(|(path, id)| !known(path, id)).map(|(path, _)| path).collect()
            }
        };
        for path in paths {
            let first = !it.state.jobs[job].steps.iter().any(|s| s.path == path);
            let was = if first { it.repo.in_tree(&before, &path) } else { None };
            let (is, why) = (it.repo.version(&path), why.trim().to_owned());
            it.state.jobs[job].steps.push(Step { item, at: now(), path, was, is, why });
        }
        it.save()
    }

    /// This turn was at work already when it was noted how the folder was.
    pub fn late(&self, run: RunId) {
        let mut it = self.inner();
        it.state.jobs.iter_mut().filter(|j| j.run == run).for_each(|j| j.late = true);
        let _ = it.save();
    }

    /// The turn is over. Gives what is different though no step says so: a command wrote it.
    pub fn ends(&self, run: RunId) -> Result<Vec<Wrote>> {
        let asked = std::time::Instant::now();
        let mut it = self.inner();
        it.going.remove(&run);
        let Some(job) = it.state.jobs.iter().rposition(|j| j.run == run) else { return Ok(vec![]) };
        let after = it.shared(asked)?;
        let done = &mut it.state.jobs[job];
        let same = done.before.tree == after.tree && done.before.large == after.large;
        if same && (done.late || done.steps.is_empty()) {
            let job = it.state.jobs.remove(job);
            if job.late {
                it.state.missed.push(job.thing);
            }
            return it.save().map(|()| vec![]);
        }
        done.after = Some(after);
        it.save()?;
        it.wrote(&it.state.jobs[job])
    }
}

impl Inner {
    /// What is different after this job and in none of its steps, in reading order. Nothing when another one was at work
    /// here meanwhile: nobody knows whose it is then.
    fn wrote(&self, job: &Job) -> Result<Vec<Wrote>> {
        let Some(after) = &job.after else { return Ok(vec![]) };
        let meanwhile = |other: &Job| {
            other.run != job.run
                && other.before.at < after.at
                && other.after.as_ref().map_or(self.going.contains(&other.run), |its| its.at > job.before.at)
        };
        if self.state.jobs.iter().any(meanwhile) {
            return Ok(vec![]);
        }
        let mut all = see::counts(&self.repo, &job.before.tree, &after.tree)?;
        all.retain(|file| !job.steps.iter().any(|step| step.path == file.path));
        all.sort_by_key(|file| see::rank(&file.path));
        all.truncate(WROTE);
        Ok(all)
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
        let many = self.state.undo.len().saturating_sub(BACK);
        self.state.undo.drain(..many);
        let file = self.repo.own.join("state.json");
        let part = self.repo.own.join("state.part");
        let write = || {
            let mut to = fs::File::create(&part)?;
            to.write_all(&serde_json::to_vec(&self.state)?)?;
            to.sync_all()?;
            fs::rename(&part, &file)
        };
        write().or_else(|e: std::io::Error| no(NoCode::Failed, format!("Nova could not write down what changed: {e}")))
    }
}
