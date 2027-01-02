//! A copy of a project that one helper has for itself: a worktree of git without a branch, with all that lies in the
//! project at that second. What changed in it comes back as one, over the project as it lies then.

use crate::{
    Inner, Job, Shelf, Undo,
    act::{Turn, going},
    git::{Program, Result, complaint, no},
    repo::{LOOK, Moment, OF, Repo},
    see::{names, turns},
};
use nova_model::{NoCode, RunId, ThingId, files};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{OnceLock, PoisonError},
    thread::{self, sleep},
    time::Duration,
};

/// What the book of a copy knows of where it comes from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Origin {
    project: PathBuf,
    /// How it began. After a clash: the project that was put into it then.
    pub began: Moment,
    /// How files lay that were not as in the beginning, for each tree that somebody may go back to.
    #[serde(default)]
    pub lay: BTreeMap<String, BTreeMap<String, String>>,
    /// That project and the files in which both had changed the same, from right before it is put into the tree.
    clash: Option<(String, Moment, Vec<String>)>,
}

const CLOSED: &str = "needs a program that this project names in its own git settings. Nova does not start that, so it cannot take this file over";

impl Shelf {
    /// Where this folder lies in its repository, or why no copy can be made of it.
    pub fn copies(&self, folder: &Path) -> std::result::Result<PathBuf, &'static str> {
        let top = folder.ancestors().find(|it| files::has_git(it));
        // The second checkout of a repository, or one in which something was committed or fetched.
        let top = top.filter(|it| {
            files::git_dir(it)
                .is_ok_and(|dir| it.join(".git").is_file() || dir.is_some_and(|it| it.join("logs/HEAD").exists()))
        });
        let below = (self.tools)().zip(top.and_then(|top| folder.strip_prefix(top).ok()));
        let (tools, below) = below.ok_or("There is no copy of this project: that needs git and a first commit.")?;
        is_new(&tools.git, &self.merges).then(|| below.into()).ok_or("There is no copy of this project: git on this computer is older than 2.38 and could not bring the changes back.")
    }

    /// Makes one. What a kill left of an earlier one there goes first.
    pub fn copy(&self, project: &Path, to: &Path) -> Result<()> {
        let _alone = self.alone(to);
        self.makes(project, to, false)
    }

    /// Makes another one of a copy, as that lies there now. What changed in the one and in the other goes into the project, each
    /// by itself.
    pub fn copy_too(&self, copy: &Path, to: &Path) -> Result<()> {
        let _alone = self.alone(to);
        self.makes(copy, to, true)
    }

    fn makes(&self, project: &Path, to: &Path, too: bool) -> Result<()> {
        #[cfg(feature = "pretend")]
        crate::holds(&self.home, "a copy");
        self.clears(to)?;
        let book = self.book(project)?;
        let mut it = book.inner();
        let origin = if too { Some(it.origin()?) } else { None };
        let (now, place) = (it.repo.moment()?, to.to_string_lossy());
        it.repo.git.run(&["worktree", "add", "--force", "--detach", "--no-checkout", &*place, "HEAD"], b"")?;
        #[cfg(feature = "pretend")]
        crate::holds(&self.home, "half a copy");
        let own = Repo::own(&whole(to), &self.home);
        let failed = |e| no(NoCode::Failed, format!("The copy of the project could not be written: {e}"));
        // All that lies in any of its copies is kept beside the project.
        let of = match &origin {
            Some(_) => match fs::read_to_string(it.repo.own.join(OF)) {
                Ok(of) => of,
                Err(e) => return failed(e),
            },
            None => it.repo.own.join("objects").display().to_string(),
        };
        fs::create_dir_all(&own).and_then(|()| fs::write(own.join(OF), of)).or_else(failed)?;
        let book = self.opens(to, true)?;
        let mut copy = book.inner();
        // Checkout would expand even the short lines of a mixed file. Restore only the exceptions to the index.
        let ends = if it.repo.converts()? { it.repo.mine.run(&["ls-files", "--eol", "-z"], b"")? } else { vec![] };
        let exact = ends.split(|b| *b == 0).filter_map(|line| {
            let (how, path) = std::str::from_utf8(line).ok()?.split_once('\t')?;
            let mut fields = how.split_ascii_whitespace();
            let (index, work) = (fields.next()?, fields.next()?);
            (work == "w/mixed" || work == "w/crlf" && index == "i/lf" || work == "w/lf" && how.contains("eol=crlf"))
                .then_some(path)
        });
        copy.repo.mine.run(&["-c", "core.autocrlf=false", "read-tree", "--reset", "-u", &now.tree], b"")?;
        for path in now.large.keys().map(String::as_str).chain(exact) {
            let to = copy.repo.place(path);
            to.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::copy(it.repo.place(path), &to))
                .map(drop)
                .or_else(failed)?;
        }
        // For git too it is as the project: what is in no commit there is in none here.
        copy.repo.git.run(&["reset", "--quiet"], b"")?;
        let began = copy.repo.moment()?;
        let new = || Origin { project: it.repo.root.clone(), began, lay: BTreeMap::new(), clash: None };
        copy.state.origin = Some(origin.unwrap_or_else(new));
        copy.save()
    }

    /// How many files are not as they were when it began, and what lies there that cannot go along.
    pub fn changed(&self, at: &Path) -> Result<(usize, Vec<String>)> {
        let book = self.book(at)?;
        let mut copy = book.inner();
        let (now, began) = (copy.of_all()?, copy.origin()?.began);
        let count = names(&copy.repo, &began.tree, &now.tree)?.len() + larger(&began, &now).count();
        Ok((count, copy.repo.apart.clone().unwrap_or_default()))
    }

    /// Lays what changed in a copy over its project, as one that can be undone there. Gives the files in which both
    /// changed the same: then nothing was written in the project, and the copy has both versions in it.
    pub fn take(&self, at: &Path, thing: ThingId, name: &str) -> Result<Vec<String>> {
        let (book, words) = (self.book(at)?, format!("Take over {name}"));
        let mut copy = book.inner();
        let mut origin = copy.origin()?;
        let book = self.book(&origin.project)?;
        let mut it = book.inner();
        let (theirs, ours) = thread::scope(|two| {
            let copy: &mut Inner = &mut copy;
            let theirs = two.spawn(|| copy.of_all());
            let ours = it.repo.moment();
            (theirs.join().unwrap_or_else(|_| no(NoCode::Failed, "Nova could not look at this copy.")), ours)
        });
        let (theirs, ours) = (theirs?, ours?);
        if let Some((tree, began, files)) = &origin.clash {
            // The engine died right after the project was put in.
            if *tree == theirs.tree {
                origin.began = began.clone();
            }
            let open = |path: &&String| fs::read(copy.repo.place(path)).is_ok_and(|text| has_both(&text));
            let open: Vec<_> = files.iter().filter(open).cloned().collect();
            if !open.is_empty() {
                copy.state.origin = Some(origin);
                return copy.save().map(|()| open);
            }
        }
        if let Some(path) = larger(&origin.began, &theirs).next() {
            let words = "is larger than 32 MB, so Nova cannot take it over. Move it to where it belongs by hand";
            return no(NoCode::Invalid, format!("{path} {words}"));
        }
        let Some((tree, clash)) =
            it.lays_over([&origin.began.tree, &theirs.tree], &ours, &theirs.raw, words, Some(thing))?
        else {
            // It stays when something in it cannot go along, and what is taken over is no change any more.
            copy.state.origin = Some(Origin { began: theirs, clash: None, ..origin });
            return copy.save().map(|()| vec![]);
        };
        let began = Moment { large: theirs.large, ..ours };
        origin.clash = Some((tree.clone(), began.clone(), clash.clone()));
        copy.state.origin = Some(origin.clone());
        copy.save()?;
        copy.repo.turns(&tree)?;
        copy.state.origin = Some(Origin { began, ..origin });
        copy.save().map(|()| clash)
    }

    /// Takes what a copy brought out of the project again, and makes the copy anew with it, so that nothing is lost.
    pub fn gives_back(&self, project: &Path, at: &Path, thing: ThingId, name: &str) -> Result<()> {
        let _alone = self.alone(at);
        // A whole one is there when the engine died after this, or when something in it could not go along.
        if self.opens(at, true).is_ok_and(|copy| copy.inner().state.origin.is_none()) || !at.exists() {
            self.makes(project, at, false)?;
        }
        let (copy, book) = (self.opens(at, true)?, self.book(project)?);
        let (mut copy, mut it) = (copy.inner(), book.inner());
        let Some(job) = it.state.jobs.iter().rfind(|job| job.thing == thing && job.after.is_some()).cloned() else {
            return no(NoCode::Missing, "Nova does not remember what this changed.");
        };
        let (now, before, after) = (it.repo.moment()?, it.state.jobs.before(&job), job.after.unwrap_or_default());
        if let Some((_, clash)) =
            it.lays_over([&after.tree, &before.tree], &now, &before.raw, format!("Undo {name}"), None)?
        {
            return no(
                NoCode::Clash,
                format!("{} changed since then, so this cannot be undone here.", clash.join(", ")),
            );
        }
        let origin = copy.origin()?;
        copy.state.origin = Some(Origin { began: it.repo.moment()?, ..origin });
        copy.save()?;
        it.state.jobs.retain(|it| it.run != job.run);
        it.save()
    }

    /// Clears a copy away, with all that Nova knows of it.
    pub fn throw(&self, at: &Path) -> Result<()> {
        let _alone = self.alone(at);
        self.clears(at)
    }

    fn clears(&self, at: &Path) -> Result<()> {
        // Half of one is none: from now on nobody takes it for whole.
        let forgets = |copy: &mut Inner| {
            copy.repo.hushes();
            copy.state.origin.take().inspect(|_| _ = copy.save())
        };
        if let Some(origin) = self.opens(at, true).ok().and_then(|copy| forgets(&mut copy.inner()))
            && let Ok(book) = self.book(&origin.project)
        {
            let place = at.to_string_lossy();
            let _ = book.inner().repo.git.run(&["worktree", "remove", "--force", "--force", &*place], b"");
        }
        let root = whole(at);
        self.books.lock().unwrap_or_else(PoisonError::into_inner).retain(|_, book| book.root != root);
        self.opening.lock().unwrap_or_else(PoisonError::into_inner).retain(|folder, _| !folder.starts_with(at));
        self.looks.forget(&root);
        // A program that worked there may still be on its way out.
        let mut tries = 0..10;
        while let Err(e) = fs::remove_dir_all(at)
            && e.kind() != io::ErrorKind::NotFound
        {
            if tries.next().is_none() {
                return no(NoCode::Failed, format!("The copy {} could not be cleared away: {e}", at.display()));
            }
            sleep(Duration::from_millis(200));
        }
        let _ = fs::remove_dir_all(Repo::own(&root, &self.home));
        Ok(())
    }
}

/// As git names it, also when it is not there any more.
fn whole(at: &Path) -> PathBuf {
    let above = at.parent().and_then(|above| files::real(above).ok());
    above.zip(at.file_name()).map_or_else(|| at.into(), |(above, name)| above.join(name))
}

/// Git here can merge two trees, and one pack holds all that one call writes. Asked once: it does not change while Nova runs.
pub fn is_new(git: &Path, known: &OnceLock<bool>) -> bool {
    *known.get_or_init(|| {
        Program::new(git.into(), Path::new(".")).reads_none().word(&["--version"]).is_ok_and(|it| can_merge(&it))
    })
}

/// `git version 2.39.5 (Apple Git-154)`: `merge-tree --write-tree` came with 2.38, and one pack for all with 2.37.
fn can_merge(version: &str) -> bool {
    let numbers = version.split(' ').nth(2).unwrap_or_default().split('.').map_while(|it| it.parse::<u32>().ok());
    numbers.take(2).ge([2, 38])
}

/// Both versions stand in it, as git writes them one after the other.
fn has_both(text: &[u8]) -> bool {
    text.split(|b| *b == b'\n').any(|line| line.starts_with(b"<<<<<<< "))
}

/// Files that Nova knows only by size and time, where these are others now.
fn larger<'a>(began: &'a Moment, now: &'a Moment) -> impl Iterator<Item = &'a String> {
    now.large.iter().filter(|(path, stamp)| began.large.get(*path) != Some(stamp)).map(|it| it.0)
}

impl Inner {
    pub(crate) fn origin(&self) -> Result<Origin> {
        self.state.origin.clone().map_or_else(|| no(NoCode::Missing, "This copy is not there any more."), Ok)
    }

    /// How a copy is now. What another program holds nobody can take over or call unchanged.
    fn of_all(&mut self) -> Result<Moment> {
        let now = self.repo.moment()?;
        if let Some(path) = now.closed.first() {
            return no(NoCode::Failed, format!("{path} {CLOSED}"));
        }
        let Some(path) = now.locked.first() else { return Ok(now) };
        no(
            NoCode::Failed,
            format!("{path} is open in another program, so Nova cannot read it. Close it there, then take over again"),
        )
    }

    /// Puts what came of `base` in the other tree into this folder too. Or nothing is written, and it gives both in one tree
    /// and where they clash. `raw`: how files lay where they come from. `thing`: it is a job of this one from now on.
    fn lays_over(
        &mut self,
        [base, theirs]: [&str; 2],
        ours: &Moment,
        raw: &BTreeMap<String, String>,
        words: String,
        thing: Option<ThingId>,
    ) -> Result<Option<(String, Vec<String>)>> {
        // One that was cut off in the middle goes on, as the same step back.
        let cut = |job: &Job| Some(job.thing) == thing && job.after.is_none() && !self.going.contains(&job.run);
        let cut = self
            .state
            .undo
            .last()
            .and_then(|it| it.run)
            .filter(|run| self.state.jobs.iter().any(|job| job.run == *run && cut(job)));
        let mut all = turns(&self.repo, base, theirs)?;
        let mine = if base == ours.tree { vec![] } else { turns(&self.repo, base, &ours.tree)? };
        let (these, those) = (going(mine.iter().map(|it| &*it.0)), going(all.iter().map(|it| &*it.0)));
        let meets = |it: &Turn, others: &HashSet<String>| others.contains(&it.0.to_lowercase());
        // Only where both were in the same places git has to make one of it.
        if all.iter().any(|it| meets(it, &these)) || mine.iter().any(|it| meets(it, &those)) {
            let (tree, clash) = self.merges([base, theirs], &ours.tree)?;
            // A picture, or a file that one of them took away: putting one of them there would lose the other.
            let blob = |path: &str| self.repo.mine.run(&["cat-file", "blob", &format!("{tree}:{path}")], b"");
            if let Some(path) = clash.iter().find(|path| !blob(path).is_ok_and(|text| has_both(&text))) {
                let words = "was changed here and in the project, and only one can stay. Put that one in both, then take over again";
                return no(NoCode::Clash, format!("{path} {words}"));
            } else if !clash.is_empty() {
                return Ok(Some((tree, clash)));
            }
            all = turns(&self.repo, &ours.tree, &tree)?;
        }
        if all.is_empty() && cut.is_none() {
            return Ok(None);
        }
        // What is new lies here as it lay there.
        let mut blobs = BTreeMap::new();
        let mut files = self.turns(
            &all,
            |path, old, new| old.is_none().then(|| raw.get(path).unwrap_or(&new.id).clone()),
            &mut blobs,
        )?;
        let run = cut.or_else(|| thing.map(|_| RunId::new()));
        if cut.is_some() {
            let first = self.state.undo.pop().map_or(vec![], |it| it.files);
            files.extend(first.into_iter().filter(|it| all.iter().all(|now| now.0 != it.path)));
        } else if let (Some(run), Some(thing)) = (run, thing) {
            let begins = self.state.begins(thing, run, ours.clone());
            self.state.adds(begins);
        }
        self.lays(Undo { words, base: ours.tree.clone(), dropped: 0, files, kept: BTreeMap::new(), run }, blobs)?;
        // It is found in the project like what every agent changed there.
        // A clean overlay already has its tree. Re-indexing every file would only rebuild it.
        let after = if base == ours.tree && raw.is_empty() && ours.raw.is_empty() {
            Moment { tree: theirs.into(), at: crate::repo::now(), ..ours.clone() }
        } else {
            self.repo.moment()?
        };
        let after = Moment { raw: BTreeMap::new(), ..after };
        self.state.jobs.iter_mut().filter(|it| Some(it.run) == run).for_each(|it| it.after = Some(after.clone()));
        self.save().map(|()| None)
    }

    /// What came of `base` on both sides in one tree, and where they clash.
    fn merges(&self, [base, theirs]: [&str; 2], ours: &str) -> Result<(String, Vec<String>)> {
        let commit = |tree: &str, on: &[&str]| {
            let by = ["-c", "user.name=Nova", "-c", "user.email=nova@localhost", "commit-tree", "-m", "copy", tree];
            self.repo.mine.name(&[&by, on].concat(), b"")
        };
        let base = commit(base, &[])?;
        let (left, right) = (commit(ours, &["-p", &base])?, commit(theirs, &["-p", &base])?);
        let ask = ["merge-tree", "--write-tree", "--name-only", "-z", "--no-messages", &left, &right];
        let said = self.repo.mine.say(&ask, b"", LOOK)?;
        let all = String::from_utf8_lossy(&said.out);
        let mut all = all.split('\0').filter(|it| !it.is_empty()).map(str::to_owned);
        let (Some(0 | 1), Some(tree)) = (said.status.code(), all.next()) else {
            return no(NoCode::Failed, complaint(&said.err));
        };
        Ok((tree, all.collect()))
    }
}
