//! A look: what is different between two moments, in an order that explains it, with who did it and why.

use crate::{
    Book, HOLDS, Inner, Job, LOOKS, Step,
    act::Turn,
    came::{self, Away},
    git::{Result, no},
    lines::{self, Origins},
    out,
    patch::{self, File, Hunk, Patch, Side},
    repo::{LARGE, Moment, Repo},
    steps,
};
use nova_model::{
    Ms, NoCode, RunId, ThingId, Wrote,
    changes::{Became, Because, By, CanCommit, FileChange, Holds, Is, Kept, Line, Look, Needs, Part, Span},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use uuid::Uuid;

/// The most of anything that goes to a window at once, in bytes. More comes when it asks on.
const PORTION: usize = 512 << 10;
/// Files with more lines than this are not searched for who wrote what.
const SEARCHED: usize = 8 << 20;

/// What a thread changed, as far as that is sure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surely {
    pub files: Vec<Wrote>,
    /// Files that somebody else had a hand in, or may have had.
    pub unsure: u32,
}

/// What a person sees, as it was at one moment.
pub struct Shown {
    pub look: Look,
    pub files: Vec<FileChange>,
    /// Where each file of the list stands in the patch. One that is too large to be compared stands nowhere.
    pub from: Vec<Option<usize>>,
    pub patch: Patch,
    pub before: Moment,
    pub now: Moment,
    /// The commit at which the folder stood at this look. That of `now` is older when the turn is over and it went on.
    pub head: Option<String>,
    kept: BTreeMap<String, Option<Vec<u32>>>,
    /// What may be in another branch than the one that is here. Nothing when the folder stayed on its own.
    pub away: Option<Away>,
}

/// The names of what became of each file: with the same ones two looks show the same.
pub(crate) fn became(files: &[FileChange]) -> Uuid {
    let all: Vec<&str> = files.iter().map(|f| &*f.id).collect();
    Uuid::new_v5(&Uuid::NAMESPACE_OID, all.join("\0").as_bytes())
}

/// The looks of all folders in which somebody may still read on, the last used at the end.
#[derive(Default)]
pub(crate) struct Looks(Mutex<Vec<Held>>);

/// A folder, and whether that was a repository. One that got its git later has another book.
pub(crate) type Of<'a> = (&'a Path, bool);

struct Held {
    root: PathBuf,
    is_repo: bool,
    id: String,
    asked: (ThingId, Span),
    became: Uuid,
    /// Nothing once it was let go.
    shown: Option<Arc<Shown>>,
    used: Instant,
}

/// What was asked for, and what it shows if that is still here.
type Used = ((ThingId, Span), Option<Arc<Shown>>);

impl Held {
    fn of(&self) -> Of<'_> {
        (&self.root, self.is_repo)
    }
}

impl Looks {
    fn all(&self) -> MutexGuard<'_, Vec<Held>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Somebody reads in it.
    fn used(&self, of: Of, id: &str) -> Option<Used> {
        let mut all = self.all();
        let at = all.iter().position(|it| it.id == id && it.of() == of)?;
        let mut it = all.remove(at);
        it.used = Instant::now();
        let found = (it.asked, it.shown.clone());
        all.push(it);
        Some(found)
    }

    fn put(&self, of: Of, asked: (ThingId, Span), shown: &Arc<Shown>) {
        let id = &shown.look.id;
        let mut all = self.all();
        all.retain(|it| it.id != *id || it.of() != of);
        let (root, is_repo, became) = (of.0.to_owned(), of.1, became(&shown.files));
        if all.iter().filter(|it| it.of() == of).count() >= LOOKS
            && let Some(first) = all.iter().position(|it| it.of() == of)
        {
            all.remove(first);
        }
        all.push(Held {
            root,
            is_repo,
            id: id.clone(),
            asked,
            became,
            shown: Some(shown.clone()),
            used: Instant::now(),
        });
        // The newest stays, however large it is.
        let mut left = HOLDS;
        for it in all.iter_mut().rev().skip(1) {
            let Some(size) = it.shown.as_ref().map(|it| it.size()) else { continue };
            match left.checked_sub(size) {
                Some(rest) => left = rest,
                None => it.shown = None,
            }
        }
    }

    /// What the files were in it.
    pub fn became(&self, of: Of, id: &str) -> Option<Uuid> {
        self.all().iter().find(|it| it.id == id && it.of() == of).map(|it| it.became)
    }

    /// The states that whoever reads in one of them still asks for.
    pub fn names(&self) -> Vec<String> {
        let all = self.all();
        let moments = all.iter().filter_map(|it| it.shown.as_ref()).flat_map(|it| [&it.before, &it.now]);
        moments.flat_map(|it| it.raw.values().chain([&it.tree]).cloned()).collect()
    }

    /// The folder that it is of.
    pub fn of(&self, id: &str) -> Option<(PathBuf, bool)> {
        self.all().iter().find(|it| it.id == id).map(|it| (it.root.clone(), it.is_repo))
    }

    /// Nothing is left of this folder.
    pub fn forget(&self, root: &Path) {
        self.all().retain(|it| it.root != root);
    }

    /// How many are here, and how many bytes they have.
    pub fn holds(&self) -> (usize, usize) {
        let all = self.all();
        let here = all.iter().filter_map(|it| it.shown.as_ref());
        here.fold((0, 0), |(many, bytes), it| {
            (many + 1, bytes + it.patch.holds() + it.files.capacity() * size_of::<FileChange>())
        })
    }

    /// Lets go of those in which nobody read for so long. Whether others are still here.
    pub fn rests(&self, after: Duration) -> bool {
        let mut all = self.all();
        all.iter_mut().filter(|it| it.used.elapsed() >= after).for_each(|it| it.shown = None);
        all.iter().any(|it| it.shown.is_some())
    }
}

/// Who changed a line.
#[derive(Clone, Copy, PartialEq)]
enum Who {
    /// Place in the steps that tell of this file.
    Step(usize),
    /// Another thread.
    Other,
    Unclear,
    Later,
}

/// Every path that is different, with what was and is there.
pub fn turns(repo: &Repo, old: &str, new: &str) -> Result<Vec<Turn>> {
    let out = repo.mine.run(&["diff-tree", "-r", "--raw", "-z", "--no-renames", old, new], b"")?;
    Ok(patch::raw(&mut &out[..]).into_iter().map(|it| (it.path, it.sides)).collect())
}

/// Every path that is different, and the name of what is there now.
pub fn names(repo: &Repo, old: &str, new: &str) -> Result<Vec<(String, String)>> {
    let id = |it: Option<Side>| it.map_or_else(|| out::NOTHING.into(), |it| it.id);
    Ok(turns(repo, old, new)?.into_iter().map(|(path, [_, new])| (path, id(new))).collect())
}

/// Every path that is different, with its lines. What has none, like a picture, counts as nothing.
pub fn counts(repo: &Repo, old: &str, new: &str) -> Result<Vec<Wrote>> {
    let out = repo.mine.run(&["diff-tree", "-r", "-z", "--numstat", "--no-renames", old, new], b"")?;
    let all = out.split(|b| *b == 0).filter_map(|line| {
        let line = String::from_utf8_lossy(line);
        let mut fields = line.splitn(3, '\t');
        let mut count = || Some(fields.next()?.parse().unwrap_or_default());
        let (added, removed) = (count()?, count()?);
        Some(Wrote { path: fields.next()?.into(), added, removed, new: false })
    });
    Ok(all.collect())
}

/// Reading order for what nobody explained: what does the work, then what checks and tells of it, then what a program
/// wrote.
pub fn rank(path: &str) -> u32 {
    let low = path.to_ascii_lowercase();
    let name = low.rsplit('/').next().unwrap_or(&low);
    let made = ["cargo.lock", "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "go.sum", "poetry.lock"];
    if made.contains(&name) || name.ends_with(".lock") || name.contains(".min.") || name.ends_with(".snap") {
        3
    } else if is_test(&low) || low.split('/').any(|p| p == "docs") || name.ends_with(".md") {
        2
    } else {
        1
    }
}

pub fn is_test(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    let name = low.rsplit('/').next().unwrap_or(&low);
    let beside = low.split('/').any(|it| matches!(it, "test" | "tests" | "__tests__" | "spec"));
    beside || name.contains("test") || name.contains(".spec.")
}

impl Shown {
    /// About so many bytes in memory.
    fn size(&self) -> usize {
        let parts: usize = self.files.iter().map(|f| f.parts.len()).sum();
        // Names of files as they lay there, each with what it was.
        let raw = self.before.raw.len() + self.now.raw.len();
        self.patch.size() + (self.files.len() + parts) * 512 + raw * 150
    }

    fn is_kept(&self, part: &Hunk, at: usize) -> bool {
        match self.kept.get(&part.id) {
            Some(None) => true,
            Some(Some(some)) => some.contains(&((at - part.rows.start) as u32)),
            None => false,
        }
    }

    pub fn is_kept_at(&self, file: &File, at: usize) -> bool {
        file.parts.iter().any(|p| p.rows.contains(&at) && self.is_kept(p, at))
    }

    /// As many lines as fit, counted over all parts of the file.
    fn lines(&self, file: u32, from: u32, count: u32) -> Vec<Line> {
        let Some(Some(at)) = self.from.get(file as usize) else { return vec![] };
        let file = &self.patch.files[*at];
        let all = file.rows();
        // Whole runs of changed lines, so that what is different inside of a line is found.
        let start = (all.start + from as usize).min(all.end);
        let end = (start + count as usize).min(all.end);
        let same = |at: usize| self.patch.rows[at].is == Is::Same;
        let from = (all.start..start).rev().take(400).take_while(|at| !same(*at)).last().unwrap_or(start);
        let to = (end..all.end).take(400).take_while(|at| !same(*at)).last().map_or(end, |at| at + 1);
        let mut lines = self.patch.lines(from..to, |at| self.is_kept_at(file, at));
        lines.truncate(end - from);
        lines.drain(..start - from);
        let mut size = 0;
        let fits = lines.iter().take_while(|l| {
            size += l.text.len() + 60;
            size < PORTION
        });
        let fits = fits.count().max(1);
        lines.truncate(fits);
        lines
    }
}

/// How many of these go into one answer.
fn that_fit(files: &[FileChange]) -> usize {
    let mut size = 0;
    let fits = files.iter().take_while(|f| {
        size += 300 + f.path.len() + f.parts.len() * 240 + f.whys.iter().map(|w| w.words.len() + 120).sum::<usize>();
        size < PORTION
    });
    fits.count().max(1).min(files.len())
}

impl Book {
    /// What changed, now. `message` is what a commit could say.
    pub fn look(&self, thing: ThingId, span: Span, message: &str) -> Result<Look> {
        let shown = self.shown(thing, span)?;
        let mut look = shown.look.clone();
        look.commit.message = message.into();
        look.files = shown.files[..that_fit(&shown.files)].to_vec();
        Ok(look)
    }

    pub(crate) fn shown(&self, thing: ThingId, span: Span) -> Result<Arc<Shown>> {
        let mut inner = self.inner();
        inner.finish_commit();
        let (mut before, mut now, lies, job, last) = inner.ends_of(thing, span)?;
        let Inner { repo, own: known, state, .. } = &mut *inner;
        let own = if job.is_some() || state.origin.is_some() && span != Span::Branch {
            came::work(repo, &before, &now, known)?
        } else {
            None
        };
        let (mut came, mut by) = (0, None);
        if let Some(own) = own {
            (before, now, came, by) = (own.before, own.now, own.came, Some(own.by));
        }
        // It ended on another branch, so all of it may be of that one.
        let ended = job.as_ref().and_then(|it| it.after.as_ref()).filter(|it| it.at == now.at);
        let stands = at_last(repo);
        let head = if ended.is_some() { stands.head.clone() } else { now.head.clone() };
        let gone = ended.filter(|it| came::left(repo, it, &stands)).map(|it| it.head.clone());
        let away = if by.is_some() || gone.is_some() {
            Some(came::away(repo, &before, gone.flatten(), [&before.tree, &now.tree, &lies], by, known)?)
        } else {
            None
        };
        let of = named(span, job.as_ref());
        let missed = job.is_none() && span == Span::Last && inner.missed(thing);
        let id = format!(
            "{thing}{of:?}{missed}{last}{}{}{:?}{:?}{:?}{}",
            before.tree, now.tree, before.large, now.large, now.head, inner.state.turn
        );
        // The same work, and the folder stands elsewhere.
        let id = format!("{id}{came}{away:?}{head:?}");
        let steps = inner
            .state
            .jobs
            .iter()
            .map(|j| j.steps.len() + 1 + usize::from(j.after.is_some()) + usize::from(j.late))
            .sum::<usize>();
        // What is still to be sent is another when somebody sent, fetched, switched or set something by hand. Git has said all
        // that this is made from.
        let branch = inner.repo.here(false).branch.clone();
        let Inner { repo, gh, state, .. } = &mut *inner;
        let there = format!("{branch:?}{:?}", out::goes_out(repo, gh.is_some(), &state.urls));
        let commits = format!("{:?}{}", inner.repo.unfinished(), inner.says_who());
        // What cannot be read is in no tree, and is said all the same.
        let not = format!("{:?}{:?}", now.locked, now.closed);
        let id = Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("{id}{steps}{there}{commits}{not}").as_bytes())
            .simple()
            .to_string();
        if let Some((_, Some(known))) = self.looks.used(self.of(), &id) {
            return Ok(known);
        }
        let mut shown = inner.see(id, span, (before, now), head, job, away)?;
        (shown.look.last, shown.look.came) = (last, came);
        if missed {
            shown.look.notes.insert(0, MISSED.into());
        }
        let shown = Arc::new(shown);
        self.looks.put(self.of(), (thing, span), &shown);
        Ok(shown)
    }

    /// One that was let go is made again: what it was made from lies in git. Where that is another one now it is an old one.
    pub(crate) fn known(&self, look: &str) -> Result<Arc<Shown>> {
        match self.looks.used(self.of(), look) {
            Some((_, Some(shown))) => return Ok(shown),
            Some(((thing, span), None)) => {
                let shown = self.shown(thing, span)?;
                if shown.look.id == look {
                    return Ok(shown);
                }
            }
            None => {}
        }
        no(NoCode::Late, OLD)
    }

    pub fn files(&self, look: &str, from: u32) -> Result<Vec<FileChange>> {
        let shown = self.known(look)?;
        let rest = shown.files.get(from as usize..).unwrap_or_default();
        Ok(if rest.is_empty() { vec![] } else { rest[..that_fit(rest)].to_vec() })
    }

    pub fn lines(&self, look: &str, file: u32, from: u32, count: u32) -> Result<Vec<Line>> {
        Ok(self.known(look)?.lines(file, from, count.min(2_000)))
    }

    /// The first and the last of these turns that changed something, as far as that is remembered.
    pub fn turns(&self, runs: &[RunId]) -> Option<[RunId; 2]> {
        let it = self.inner();
        let mut all = runs.iter().filter(|run| it.state.jobs.iter().any(|job| job.run == **run)).copied();
        let first = all.next()?;
        Some([first, all.last().unwrap_or(first)])
    }

    /// What is surely of this thread, and of how many files more nobody can tell.
    pub fn own(&self, thing: ThingId, span: Span) -> Result<Surely> {
        let shown = self.shown(thing, span)?;
        let (own, others): (Vec<_>, Vec<_>) = shown.files.iter().partition(|it| it.surely);
        let wrote = |it: &FileChange| Wrote {
            path: it.path.clone(),
            added: it.added,
            removed: it.removed,
            new: it.became == Became::New,
        };
        Ok(Surely { files: own.into_iter().map(wrote).collect(), unsure: others.len() as u32 })
    }

    /// All of it in the way that a patch is read, up to about `most` bytes, and a name for it.
    pub fn words(&self, thing: ThingId, span: Span, most: usize) -> Result<(String, String)> {
        let shown = self.shown(thing, span)?;
        let name = match &shown.files[..] {
            [] => return no(NoCode::Invalid, "Nothing changed here."),
            [file] => file.path.clone(),
            files => format!("{} files", files.len()),
        };
        let (mut out, patch) = (String::new(), &shown.patch);
        for (file, from) in shown.files.iter().zip(&shown.from) {
            out += &format!("{} +{} -{}\n", file.path, file.added, file.removed);
            let parts = if let Some(at) = from { &patch.files[*at].parts[..] } else { &[] };
            for part in parts {
                out += &format!("@@ {} {}\n", part.new, part.inside);
                for row in &patch.rows[part.rows.clone()] {
                    if out.len() > most {
                        break;
                    }
                    let line = String::from_utf8_lossy(patch.words(row));
                    out += &format!("{}{}\n", [' ', '+', '-'][row.is as usize], line.trim_end_matches('\r'));
                }
            }
            out.push('\n');
        }
        Ok((format!("{name}, +{} -{}", shown.look.added, shown.look.removed), out))
    }
}

pub const OLD: &str = "This changed since it was shown.";
const MISSED: &str = "Nova could not note how this folder was before the last turn. So this is all that is in no commit yet, whoever did it.";
const LATE: &str =
    "The agent was at work before Nova had noted how this folder was. What it changed first may be missing here.";
const GOES: &str = "The agent still works. This is how it is so far.";
const CUT_OFF: &str = "The agent was cut off here. This is how it was left.";

const NOT_KEPT: &str = "Keep something first. Only what you keep is committed.";

/// Where the folder stands now, after all that git's log says.
fn at_last(repo: &mut Repo) -> Moment {
    Moment { head: repo.here(false).head.clone(), at: Ms::MAX, ..Moment::default() }
}

/// What a look calls itself: the last job by its own name, for it is not the last for ever.
fn named(span: Span, job: Option<&Job>) -> Span {
    if matches!(span, Span::Since(_) | Span::Plan(..)) { span } else { job.map_or(span, |j| Span::Job(j.run)) }
}

impl Inner {
    fn missed(&self, thing: ThingId) -> bool {
        self.state.missed.contains(&thing)
    }

    /// The last job of a thread that changed something. One that goes on and has changed nothing yet is it only when there
    /// is no other.
    fn last(&self, thing: ThingId, now: &Moment) -> Option<&Job> {
        let mut all = self.state.jobs.iter().rev().filter(|j| j.thing == thing);
        let newest = all.next()?;
        let same = newest.before.tree == now.tree && newest.before.large == now.large;
        let begun = newest.after.is_none() && newest.steps.is_empty() && same;
        all.next().filter(|_| begun).or(Some(newest))
    }

    /// A job and those of the same thread after it, as if they were one.
    fn with_later(&self, first: &Job, until: Option<RunId>) -> Job {
        let mut all = first.clone();
        if until == Some(first.run) {
            return all;
        }
        for job in self.state.jobs.iter().skip_while(|j| j.run != first.run).skip(1).filter(|j| j.thing == first.thing)
        {
            all.after.clone_from(&job.after);
            all.steps.extend_from_slice(&job.steps);
            if until == Some(job.run) {
                break;
            }
        }
        all
    }

    /// The two moments of a span, the folder as it lies, the job when it is one, and whether that is the last.
    fn ends_of(&mut self, thing: ThingId, span: Span) -> Result<(Moment, Moment, String, Option<Job>, bool)> {
        let now = self.repo.moment()?;
        let lies = now.tree.clone();
        // Before anything is asked of commits: it says whether what is known of them still holds.
        self.repo.here(false);
        let job = match span {
            Span::At(_) => return no(NoCode::Invalid, "This is no job."),
            // In a copy for one helper all of it is one thing.
            Span::Last if self.state.origin.is_none() && !self.missed(thing) => self.last(thing, &now).cloned(),
            Span::Job(run) | Span::Since(run) | Span::Plan(run, _) => {
                match self.state.jobs.iter().find(|j| j.run == run) {
                    Some(job) if span == Span::Job(run) => Some(job.clone()),
                    Some(job) => {
                        Some(self.with_later(job, if let Span::Plan(_, last) = span { Some(last) } else { None }))
                    }
                    None => return no(NoCode::Missing, "Nova does not remember what this changed."),
                }
            }
            Span::Last | Span::Folder | Span::Branch => None,
        };
        let Some(job) = job else {
            if let Some(origin) = self.state.origin.as_ref().filter(|_| span != Span::Branch) {
                return Ok((origin.began.clone(), now, lies, None, false));
            }
            let base = match span {
                Span::Branch => out::left_from(&mut self.repo)?,
                _ => now.head.clone(),
            };
            let tree = match base {
                Some(commit) => self.repo.tree_of(&commit)?,
                None => Repo::empty(&now.tree),
            };
            return Ok((Moment { tree, head: now.head.clone(), ..Moment::default() }, now, lies, None, false));
        };
        let ends = if let Span::Plan(_, last) = span { last } else { job.run };
        let last = matches!(span, Span::Since(_)) || self.last(thing, &now).is_some_and(|j| j.run == ends);
        // What came after it in this folder is another job's.
        // Or it went to another branch: a turn that is over keeps what it showed.
        let over = job.after.as_ref().filter(|a| {
            let later = self.state.jobs.iter().any(|j| j.before.at >= a.at);
            later || came::went(&self.repo, &job.before, a) || self.went_on(a)
        });
        Ok((self.state.jobs.before(&job), over.cloned().unwrap_or(now), lies, Some(job), last))
    }

    /// Whether the folder went to other commits since then than those that were made in it.
    fn went_on(&mut self, since: &Moment) -> bool {
        let now = at_last(&mut self.repo);
        came::went(&self.repo, since, &now)
    }

    pub(crate) fn see(
        &mut self,
        id: String,
        span: Span,
        (before, now): (Moment, Moment),
        stood: Option<String>,
        job: Option<Job>,
        away: Option<Away>,
    ) -> Result<Shown> {
        let patch = Patch::between(&self.repo, &before.tree, &now.tree)?;
        let mut look = Look { id, span: named(span, job.as_ref()), ..Look::default() };
        if job.is_none() && span == Span::Last {
            look.span = Span::Folder;
        }
        look.folder = self.repo.root.file_name().unwrap_or_default().to_string_lossy().into_owned();
        look.branch.clone_from(&self.repo.here(false).branch);
        self.notes(&mut look, &now, job.as_ref());

        let mut head = self.in_head(&patch, &before, now.head.as_deref())?;
        // The person may have committed it since.
        if stood != now.head {
            head.extend(self.in_head(&patch, &before, stood.as_deref())?);
        }
        let steps = self.steps_for(&before, job.as_ref());
        let others = self.others(job.as_ref());
        let ended = job.as_ref().and_then(|j| j.after.as_ref());
        let after: Option<BTreeMap<String, String>> = match ended.filter(|a| a.tree != now.tree && a.at != now.at) {
            Some(after) => Some(names(&self.repo, &before.tree, &after.tree)?.into_iter().collect()),
            None => None,
        };
        let texts = self.texts(&patch, steps.iter().chain(&others).copied(), after.as_ref())?;
        let bytes = patch.files.iter().filter(|f| matches!(f.holds, Holds::Binary | Holds::Picture));
        let sizes = self.repo.sizes(bytes.flat_map(|f| [&f.old, &f.new]).flatten().map(|s| &*s.id));
        let mut left_out = 0;
        let mut files: Vec<(u32, u64, FileChange, Option<usize>)> = vec![];
        for (at, file) in patch.files.iter().enumerate() {
            let mine: Vec<&Step> =
                steps.iter().filter(|s| s.path == file.path || s.path == file.from()).copied().collect();
            let theirs: Vec<&Step> = others.iter().filter(|s| s.path == file.path).copied().collect();
            if !theirs.is_empty() && mine.is_empty() {
                left_out += 1;
                continue;
            }
            let mut it = self.file(&patch, file, &head, &sizes);
            if let Some(branch) = away.as_ref().and_then(|away| away.of(file)) {
                it.note = Some(if branch.is_empty() {
                    "The folder has something else here now.".into()
                } else {
                    format!("This is in the branch {branch} and not in this folder.")
                });
                it.away = Some(branch.to_owned());
                it.kept = false;
                it.parts.iter_mut().for_each(|part| part.kept = Kept::No);
            }
            if job.is_some() {
                let told = if mine.is_empty() { By::Unclear } else { By::Agent };
                let since = after.as_ref().map(|all| all.get(&file.path).cloned());
                self.who(&patch, file, &mut it, (&mine, &theirs), told, since.as_ref(), &texts);
                if !theirs.is_empty() {
                    it.note = Some("Another session says that it changed this file too.".into());
                }
            } else {
                self.who(&patch, file, &mut it, (&mine, &[]), By::Any, None, &texts);
            }
            let first = mine.first().map(|s| steps.iter().position(|o| std::ptr::eq(*o, *s)).unwrap_or(0) as u64);
            let place = rank(&file.path);
            let place = if first.is_some() && place < 3 { 0 } else { place };
            files.push((place, first.unwrap_or(0), it, Some(at)));
        }
        for path in before.large.keys().chain(now.large.keys()).collect::<BTreeSet<_>>() {
            let (was, is) = (before.large.get(path), now.large.get(path));
            if was == is || files.iter().any(|f| f.2.path == *path) {
                continue;
            }
            files.push((3, 0, self.large(path, was, is), None));
        }
        files.sort_by(|a, b| (a.0, a.1, &a.2.path).cmp(&(b.0, b.1, &b.2.path)));
        if left_out > 0 {
            let what = if left_out == 1 { "1 file that".to_owned() } else { format!("{left_out} files that") };
            look.notes.push(format!("{what} another session changed at the same time are not in here."));
        }
        let (mut files, from): (Vec<_>, Vec<_>) = files.into_iter().map(|(_, _, f, from)| (f, from)).unzip();
        look.steps = steps::steps(&patch, &mut files, &from);
        look.count = files.len() as u32;
        look.added = files.iter().map(|f| f.added).sum();
        look.removed = files.iter().map(|f| f.removed).sum();
        look.moved = patch.moved().len() as u32 / 2;
        // Nothing can be done here with what is only in another branch.
        let here = || files.iter().filter(|f| f.away.is_none());
        look.parts = here().map(|f| f.parts.len().max(1) as u32).sum();
        let count = |f: &FileChange, is: &dyn Fn(&String) -> bool| match f.parts.len() {
            0 => usize::from(is(&f.id)),
            _ => f.parts.iter().filter(|p| is(&p.id)).count(),
        };
        let all = |is: &dyn Fn(&String) -> bool| here().map(|f| count(f, is)).sum::<usize>() as u32;
        look.kept = all(&|id| self.state.waits(id));
        look.committed = all(&|id| self.state.done.get(id) == Some(&None));
        look.dropped = self.state.undo.iter().filter(|u| u.base == before.tree).map(|u| u.dropped).sum();
        look.undo = self.state.undo.last().map(|u| u.words.clone());
        let no = self.no_commit();
        let open = |f: &FileChange| {
            let parts = f.parts.iter().any(|p| p.kept != Kept::Committed);
            f.holds != Holds::Large && !f.committed && (parts || f.parts.is_empty())
        };
        let all = no.is_none() && here().any(open);
        look.commit = CanCommit {
            message: String::new(),
            no: no.or_else(|| (look.kept == 0).then(|| NOT_KEPT.into())),
            all,
            needs: self.needs(),
        };
        look.out = out::goes_out(&mut self.repo, self.gh.is_some(), &self.state.urls);
        let kept = self.state.kept.clone();
        Ok(Shown { look, files, from, patch, before, now, head: stood, kept, away })
    }

    /// Why nothing at all can be committed here.
    pub(crate) fn no_commit(&self) -> Option<String> {
        if self.repo.git_dir.is_none() {
            return Some("This folder has no history yet, so nothing can be committed.".into());
        }
        if let Some(what) = self.repo.unfinished() {
            return Some(format!("A {what} is not finished here. Finish it first, then commit."));
        }
        // A commit there would go with the copy.
        if self.state.origin.is_some() {
            return Some("This is a copy. Take it over, then commit in the project.".into());
        }
        (self.needs() == Needs::Name).then(|| "Git puts a name on each commit, and does not know yours.".into())
    }

    /// The settings name somebody plainly. In all other cases git puts a name together from what it finds, or does not.
    fn says_who(&self) -> bool {
        let Ok(Some(set)) = self.repo.git.settings() else { return false };
        let plain = |name| set.get(name).is_some_and(|it| it.contains(char::is_alphanumeric));
        let others = ["GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL", "GIT_COMMITTER_DATE"];
        plain("user.name")
            && plain("user.email")
            && !set.has("committer.name")
            && !set.has("committer.email")
            && others.iter().all(|it| std::env::var_os(it).is_none())
    }

    fn needs(&self) -> Needs {
        if self.repo.git_dir.is_none() {
            return Needs::History;
        }
        let named = self.named.load(Relaxed)
            || self.says_who()
            || self.repo.git.run(&["var", "GIT_COMMITTER_IDENT"], b"").is_ok();
        self.named.store(named, Relaxed);
        if named { Needs::Nothing } else { Needs::Name }
    }

    fn notes(&self, look: &mut Look, now: &Moment, job: Option<&Job>) {
        let since = matches!(look.span, Span::Since(_) | Span::Plan(..));
        let mut say = |words: String| look.notes.push(words);
        if let Some(what) = self.repo.unfinished() {
            say(format!("A {what} is not finished in this folder."));
        }
        if let Some(job) = job {
            if job.late {
                say(LATE.into());
            }
            if job.after.is_none() {
                let last = self.state.jobs.iter().rfind(|j| j.thing == job.thing).filter(|_| since);
                let goes = self.going.contains(&last.unwrap_or(job).run);
                say(if goes { GOES } else { CUT_OFF }.into());
            } else if job.after.as_ref().is_some_and(|a| a.at == now.at) {
                let later = self.state.jobs.iter().any(|j| j.run != job.run && j.before.at >= now.at);
                if later {
                    say("This is how it was when the job ended. Others have worked here since.".into());
                }
            }
        }
        if !now.locked.is_empty() {
            let names = now.locked.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            say(format!("Not everything could be read: {names}. Another program may hold it."));
        }
        if !now.closed.is_empty() {
            let names = now.closed.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            say(format!(
                "Not shown: {names}. This folder's own git settings name a program for it, and Nova does not start that. \
                 If you trust it, name it in your own settings, with git config --global."
            ));
        }
    }

    /// Everything agents said about files, oldest first: for a job its own, else what was said since the last commit.
    fn steps_for<'a>(&'a self, before: &Moment, job: Option<&'a Job>) -> Vec<&'a Step> {
        let jobs = self.state.jobs.iter();
        let mut steps: Vec<&Step> = match job {
            Some(job) => job.steps.iter().collect(),
            None => jobs.filter(|j| j.before.head == before.head).flat_map(|j| &j.steps).collect(),
        };
        steps.sort_by_key(|s| s.at);
        steps
    }

    /// What agents of other threads said that they changed while this job ran.
    fn others<'a>(&'a self, job: Option<&Job>) -> Vec<&'a Step> {
        let Some(job) = job else { return vec![] };
        let end = job.after.as_ref().map_or(i64::MAX, |a| a.at);
        let others = self.state.jobs.iter().filter(|j| j.thing != job.thing);
        let during = |s: &&Step| s.at >= job.before.at && s.at <= end;
        others.flat_map(|j| &j.steps).filter(during).collect()
    }

    /// Which of the changed files are in the last commit as they are now.
    fn in_head(&self, patch: &Patch, before: &Moment, head: Option<&str>) -> Result<BTreeSet<String>> {
        let Some(head) = head else { return Ok(BTreeSet::new()) };
        // Compared with the last commit the patch says it itself, but for another repository in here.
        let plain = |f: &File| [&f.old, &f.new].into_iter().flatten().all(|it| it.mode != "160000");
        if patch.files.iter().all(plain) && self.repo.knows_tree(head).is_some_and(|it| it == before.tree) {
            let id = |it: &Option<Side>| it.as_ref().map(|it| it.id.clone());
            let same = |f: &&File| id(&f.old).filter(|_| f.was.is_none()) == id(&f.new);
            let files = patch.files.iter().filter(|f| !f.path.contains('\n'));
            return Ok(files.filter(same).map(|f| f.path.clone()).collect());
        }
        let ask: String =
            patch.files.iter().filter(|f| !f.path.contains('\n')).map(|f| format!("{head}:{}\n", f.path)).collect();
        if ask.is_empty() {
            return Ok(BTreeSet::new());
        }
        let out = self.repo.mine.run(&["cat-file", "--batch-check=%(objectname)"], ask.as_bytes())?;
        let ids = String::from_utf8_lossy(&out).into_owned();
        let files = patch.files.iter().filter(|f| !f.path.contains('\n')).zip(ids.lines());
        let same = |(file, id): &(&File, &str)| match &file.new {
            Some(new) => new.id == *id,
            None => id.ends_with(" missing"),
        };
        Ok(files.filter(same).map(|(f, _)| f.path.clone()).collect())
    }

    /// All versions of the files that an agent told of.
    fn texts<'a>(
        &self,
        patch: &Patch,
        steps: impl Iterator<Item = &'a Step> + Clone,
        after: Option<&BTreeMap<String, String>>,
    ) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut ids = BTreeSet::new();
        for file in patch.files.iter().filter(|f| !f.parts.is_empty()) {
            let mine = || steps.clone().filter(|s| s.path == file.path || s.path == file.from());
            let since = after.and_then(|a| a.get(&file.path));
            if mine().next().is_some() || since.is_some() {
                ids.extend(mine().flat_map(|s| [&s.was, &s.is]).flatten().cloned());
                ids.extend(since.cloned());
                ids.extend([&file.old, &file.new].into_iter().flatten().map(|s| s.id.clone()));
            }
        }
        self.repo.objects(ids.iter().map(|id| &**id))
    }

    fn file(&self, patch: &Patch, file: &File, head: &BTreeSet<String>, sizes: &HashMap<String, u64>) -> FileChange {
        let kept = |id: &str| match self.state.kept.get(id) {
            None => Kept::No,
            Some(None) if self.state.done.get(id) == Some(&None) => Kept::Committed,
            Some(None) => Kept::All,
            Some(Some(_)) => Kept::Some,
        };
        let part = |p: &Hunk| Part {
            id: p.id.clone(),
            old: p.old,
            new: p.new,
            lines: p.rows.len() as u32,
            added: p.added,
            removed: p.removed,
            runs: patch.runs(p),
            inside: p.inside.clone(),
            why: None,
            step: 0,
            by: By::Any,
            kept: kept(&p.id),
        };
        let mode = |side: &Option<Side>| side.as_ref().map(|s| s.mode.clone());
        let (old, new) = (mode(&file.old), mode(&file.new));
        let note = if file.became == Became::Gone && self.repo.place(&file.path).is_file() {
            Some("It is still in the folder, but git does not follow it any more.".into())
        } else if file.holds == Holds::Repository {
            Some("Another repository stands at another commit.".into())
        } else if file.became == Became::OtherKind {
            Some("It became a link, or stopped being one.".into())
        } else {
            match (old.as_deref(), new.as_deref()) {
                (Some("100644"), Some("100755")) => Some("It can be run as a program now.".into()),
                (Some("100755"), Some("100644")) => Some("It can no longer be run as a program.".into()),
                _ => None,
            }
        };
        let size = matches!(file.holds, Holds::Binary | Holds::Picture).then(|| {
            let size = |side: &Option<Side>| side.as_ref().and_then(|s| sizes.get(&s.id)).map_or(0, |size| *size);
            (size(&file.old), size(&file.new))
        });
        FileChange {
            id: file.id.clone(),
            path: file.path.clone(),
            was: file.was.clone(),
            became: file.became,
            holds: file.holds,
            size,
            added: file.added,
            removed: file.removed,
            moved: file.moved,
            lines: file.rows().len() as u32,
            parts: file.parts.iter().map(part).collect(),
            whys: vec![],
            note,
            step: 0,
            committed: head.contains(&file.path) || file.parts.is_empty() && self.state.done.contains_key(&file.id),
            kept: if file.parts.is_empty() {
                kept(&file.id) != Kept::No
            } else {
                file.parts.iter().all(|p| matches!(kept(&p.id), Kept::All | Kept::Committed))
            },
            away: None,
            surely: false,
        }
    }

    fn large(&self, path: &str, was: Option<&(u64, i64)>, is: Option<&(u64, i64)>) -> FileChange {
        let became = match (was, is) {
            (None, Some(_)) => Became::New,
            (Some(_), None) => Became::Gone,
            _ => Became::Changed,
        };
        FileChange {
            id: Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("{path}{was:?}{is:?}").as_bytes()).simple().to_string(),
            path: path.into(),
            became,
            holds: Holds::Large,
            size: Some((was.map_or(0, |s| s.0), is.map_or(0, |s| s.0))),
            note: Some(uncopied(was.into_iter().chain(is).map(|s| s.0).max().unwrap_or(0))),
            ..FileChange::default()
        }
    }

    /// Says for each part who changed it and why. `since` is what the file was when the job had ended.
    #[expect(clippy::too_many_arguments, reason = "one caller, and all of it is needed at once")]
    fn who(
        &self,
        patch: &Patch,
        file: &File,
        it: &mut FileChange,
        (steps, others): (&[&Step], &[&Step]),
        told: By,
        since: Option<&Option<String>>,
        texts: &BTreeMap<String, Vec<u8>>,
    ) {
        // Nothing at the path when the job ended means that it was then as it had been before.
        let since = since.map(|id| id.clone().or_else(|| file.old.as_ref().map(|s| s.id.clone())));
        let since = since.filter(|id| *id != file.new.as_ref().map(|s| s.id.clone()));
        for step in steps.iter().filter(|s| !s.why.is_empty()) {
            if !it.whys.iter().any(|w| w.words == step.why) {
                it.whys.push(Because { words: step.why.clone(), item: step.item, at: step.at });
            }
        }
        let place = |step: &Step| it.whys.iter().position(|w| w.words == step.why).map(|p| p as u32);
        let text = |id: &Option<String>| match id {
            Some(id) => texts.get(id).map(Vec::as_slice),
            None => Some(&b""[..]),
        };
        let old = text(&file.old.as_ref().map(|s| s.id.clone()));
        let new = text(&file.new.as_ref().map(|s| s.id.clone()));
        let found = old.zip(new).filter(|(a, b)| a.len() + b.len() < SEARCHED).and_then(|(old, new)| {
            let mut versions = vec![];
            let mine = steps.iter().enumerate().map(|(at, s)| (Who::Step(at), *s));
            let mut all: Vec<(Who, &Step)> = mine.chain(others.iter().map(|s| (Who::Other, *s))).collect();
            all.sort_by_key(|(_, s)| s.at);
            for (who, step) in all {
                // In a job that is how it began, and others may have written since.
                if step.was.is_some()
                    && who != Who::Other
                    && (told == By::Any || versions.is_empty() || others.is_empty())
                {
                    versions.push((Who::Unclear, text(&step.was)?));
                }
                versions.push((who, text(&step.is)?));
            }
            if let Some(since) = &since {
                versions.push((Who::Unclear, text(since)?));
            }
            versions.push((if since.is_some() { Who::Later } else { Who::Unclear }, new));
            lines::origins(old, &versions)
        });
        // An empty file and a picture have no lines: there it is enough that all of it is as the last step left it.
        let whole = || {
            let id = |it: &Option<Side>| it.as_ref().map(|s| s.id.clone());
            let goes =
                |was: Option<String>, step: &&Step| (step.was.is_none() || step.was == was).then(|| step.is.clone());
            file.parts.is_empty() && steps.iter().try_fold(id(&file.old), goes) == Some(id(&file.new))
        };
        let alone = !steps.is_empty() && others.is_empty() && since.is_none();
        it.surely = alone && (found.is_some() || whole());
        for (part, hunk) in it.parts.iter_mut().zip(&file.parts) {
            let Some(found) = &found else {
                part.by = told;
                part.why = steps.last().copied().and_then(&place);
                continue;
            };
            let who = who_of(patch, hunk.rows.clone(), found);
            it.surely &= !who.is_empty() && who.iter().all(|w| matches!(w, Who::Step(_)));
            let step = who.iter().find_map(|w| match w {
                Who::Step(at) => Some(steps[*at]),
                _ => None,
            });
            part.why = step.and_then(&place);
            part.by = match told {
                By::Any => By::Any,
                _ if step.is_some() => By::Agent,
                _ if !who.is_empty() && who.iter().all(|w| *w == Who::Later) => By::Later,
                _ if !who.is_empty() && who.iter().all(|w| *w == Who::Other) => By::Other,
                _ => By::Unclear,
            };
        }
    }
}

fn who_of(patch: &Patch, rows: Range<usize>, found: &Origins<Who>) -> Vec<Who> {
    let who = |at: usize| {
        let row = &patch.rows[at];
        let lines = match row.is {
            Is::Same => return None,
            Is::Added => &found.came,
            Is::Removed => &found.gone,
        };
        *lines.get(row.n as usize - 1)?
    };
    rows.filter_map(who).collect()
}

/// Why a file is known by its size alone: it is too large itself, or too much else changed in the same moment.
fn uncopied(size: u64) -> String {
    let why = if size > LARGE { format!("Larger than {} MB", LARGE >> 20) } else { "Too much changed at once".into() };
    format!("{why}: Nova keeps no copy, so it cannot be shown, kept or dropped here.")
}

#[test]
fn a_small_file_is_not_called_large_when_the_rest_was_too_much() {
    assert!(uncopied(LARGE + 1).starts_with("Larger than 32 MB: "));
    assert!(uncopied(LARGE).starts_with("Too much changed at once: "));
}
