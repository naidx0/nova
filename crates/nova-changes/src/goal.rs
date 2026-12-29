//! What a goal needs of the copy that it works in: how that looks, and the way back. Never of a folder that is no copy.

use crate::{
    Shelf,
    git::{Result, no},
    repo::Repo,
    see::names,
};
use nova_model::{NoCode, files};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

const UNMEASURABLE: &str = "The files cannot all be measured as they will be offered.";

fn failed<T>(e: io::Error) -> Result<T> {
    no(NoCode::Failed, format!("The copy for the check could not be read or written: {e}"))
}

// Git can report an empty diff between two files on which the same command gives different scores.
fn equal(a: &Path, b: &Path) -> io::Result<bool> {
    let (left, right) = (fs::symlink_metadata(a)?, fs::symlink_metadata(b)?);
    if left.is_symlink() || right.is_symlink() {
        return Ok(left.is_symlink() && right.is_symlink() && fs::read_link(a)? == fs::read_link(b)?);
    }
    if !left.is_file() || !right.is_file() || left.len() != right.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut one, mut two) = ([0; 16384], [0; 16384]);
    loop {
        let n = a.read(&mut one)?;
        if n == 0 {
            return Ok(b.read(&mut two)? == 0);
        }
        b.read_exact(&mut two[..n])?;
        if one[..n] != two[..n] {
            return Ok(false);
        }
    }
}

// Restoration only replaces changed files. Untouched mixed line endings, for example, stay as in the parent's copy.
fn same_files(repo: &Repo, into: &Path, original: Option<(&Path, &str, &str)>) -> Result<bool> {
    let mut changed = HashSet::new();
    if let Some((_, base, tree)) = original.filter(|(_, base, tree)| base != tree) {
        changed.extend(names(repo, base, tree)?.into_iter().map(|(path, _)| path));
    }
    let listed = repo.mine.run(&["ls-files", "-z"], b"")?;
    let Ok(listed) = std::str::from_utf8(&listed) else { return Ok(false) };
    for file in listed.split_terminator('\0') {
        let (source, check) = (repo.place(file), into.join(file));
        let keep = original.filter(|_| !changed.contains(file));
        if let Some((parent, ..)) = keep
            && parent != repo.root
            && !equal(&source, &parent.join(file)).or_else(failed)?
        {
            return Ok(false);
        }
        if !equal(&source, &check).or_else(failed)? {
            if keep.is_none() || source.is_symlink() || check.is_symlink() {
                return Ok(false);
            }
            fs::copy(source, check).or_else(failed)?;
        }
    }
    Ok(true)
}

impl Shelf {
    /// How this copy looks now, under a name to come back to, and what of these files and folders is not as it was under
    /// that older name. Without one: as when the copy was made.
    pub fn since(&self, folder: &Path, old: Option<&str>, files: &[String]) -> Result<(String, Vec<String>)> {
        let book = self.book(folder)?;
        let mut copy = book.inner();
        let (mut origin, now) = (copy.origin()?, copy.repo.moment()?);
        // The first look of a goal is one without an older name, and nobody goes back behind that.
        if old.is_none() {
            origin.lay.clear()
        }
        let lay = now.raw.iter().filter(|(path, id)| origin.began.raw.get(*path) != Some(id));
        origin.lay.insert(now.tree.clone(), lay.map(|(path, id)| (path.clone(), id.clone())).collect());
        let (began, now) = (origin.began.tree.clone(), now.tree);
        copy.state.origin = Some(origin);
        copy.save()?;
        if files.is_empty() {
            return Ok((now, vec![]));
        }
        let whole = files::real(folder).unwrap_or_default();
        let whole = files::bare(&whole);
        let at = whole.strip_prefix(files::bare(&book.root)).unwrap_or(Path::new(""));
        // At proposal time, refuse files whose changes git would never see.
        if old.is_none() {
            let all = copy.repo.mine.name(&["ls-tree", "-r", "--name-only", "-z", &now], b"")?;
            let has = |file: &String| all.split('\0').any(|it| Path::new(it).starts_with(at.join(file)));
            if let Some(file) = files.iter().find(|file| !has(file)) {
                let why = "so nobody would see a change of it. Name a file of the project that git does not leave out.";
                return no(NoCode::Invalid, format!("Git sees no {file} here, {why}"));
            }
        }
        let changed = names(&copy.repo, old.unwrap_or(&began), &now)?;
        let named = |it: &&Path| files.iter().any(|file| it.starts_with(file));
        let those = changed.iter().filter_map(|it| Path::new(&it.0).strip_prefix(at).ok()).filter(named);
        Ok((now, those.map(|it| it.to_string_lossy().replace('\\', "/")).collect()))
    }

    /// Every check gets its own files. Neither an agent's ignored output nor a previous check's cache can affect it.
    pub fn clean_check(&self, folder: &Path, tree: &str, parent: &Path, scratch: &Path) -> Result<PathBuf> {
        let offered = self.book(parent)?;
        let (base, head, common) = {
            let parent = offered.inner();
            let Some(origin) = &parent.state.origin else { return no(NoCode::Invalid, UNMEASURABLE) };
            let common = parent.repo.git.word(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
            (origin.began.tree.clone(), origin.began.head.clone(), common)
        };
        let book = self.book(folder)?;
        let mut copy = book.inner();
        let now = copy.repo.moment()?;
        if copy.state.origin.is_none()
            || now.tree != tree
            || !now.locked.is_empty()
            || !now.closed.is_empty()
            || !now.large.is_empty()
        {
            return no(NoCode::Invalid, UNMEASURABLE);
        }
        let whole = files::real(folder).unwrap_or_default();
        let whole = files::bare(&whole);
        let Ok(at) = whole.strip_prefix(files::bare(&book.root)) else {
            return no(NoCode::Invalid, "The check must run in the copy.");
        };
        // A detached HEAD and index beside the files. A kill cannot leave a worktree registered in the project.
        let Some(head) = head else { return no(NoCode::Invalid, UNMEASURABLE) };
        let (into, meta) = (scratch.join("work"), scratch.join("git"));
        fs::create_dir(&into).or_else(failed)?;
        fs::create_dir(&meta).or_else(failed)?;
        fs::write(into.join(".git"), "gitdir: ../git\n").or_else(failed)?;
        fs::write(meta.join("commondir"), format!("{common}\n")).or_else(failed)?;
        fs::write(meta.join("HEAD"), format!("{head}\n")).or_else(failed)?;
        let place = files::bare(&into).to_string_lossy().replace('\\', "/");
        copy.repo.git.run(&["-C", &place, "read-tree", "HEAD"], b"")?;
        let prefix = format!("--prefix={place}/");
        copy.repo.mine.run(&["-c", "core.autocrlf=false", "checkout-index", "--all", &prefix], b"")?;
        if !same_files(&copy.repo, &into, Some((&offered.root, &base, tree)))? {
            return no(NoCode::Invalid, UNMEASURABLE);
        }
        Ok(into.join(at))
    }

    /// Read the exported files against the same private index, leaving the person's index alone.
    pub fn checked_tree(&self, folder: &Path, tree: &str, scratch: &Path) -> Result<bool> {
        let book = self.book(folder)?;
        let copy = book.inner();
        let exported = scratch.join("work");
        let work = format!("--work-tree={}", files::bare(&exported).display());
        let git = &copy.repo.mine;
        let diff =
            ["--no-optional-locks", &work, "diff", "--name-only", "-z", "--no-ext-diff", "--no-textconv", tree, "--"];
        let new = [work.as_str(), "ls-files", "--others", "--exclude-standard", "--directory", "-z"];
        Ok(git.run(&diff, b"")?.is_empty()
            && git.run(&new, b"")?.is_empty()
            && same_files(&copy.repo, &exported, None)?)
    }

    /// Use the same checkout settings as the check, without applying another worker's local line endings.
    pub fn restore_check(&self, folder: &Path, tree: &str) -> Result<()> {
        let book = self.book(folder)?;
        let mut copy = book.inner();
        if copy.state.origin.is_none() {
            return no(NoCode::Invalid, UNMEASURABLE);
        }
        // Two trees leave untouched mixed files alone. A merge can refuse a changed CRLF file with a stale index.
        let from = copy.repo.moment()?.tree;
        copy.repo.mine.run(&["-c", "core.autocrlf=false", "read-tree", "--reset", "-u", &from, tree], b"")?;
        copy.repo.forget_index()
    }

    /// Everything in this copy is as it was under that name.
    pub fn back(&self, folder: &Path, to: &str) -> Result<()> {
        let book = self.book(folder)?;
        let mut copy = book.inner();
        let origin = copy.origin()?;
        let now = copy.repo.moment()?.tree;
        let changed = names(&copy.repo, &now, to)?;
        copy.repo.turns(to)?;
        // Git gives every line the end that its settings name. A file has those that it had.
        for (path, ..) in changed {
            let id = origin.lay.get(to).and_then(|it| it.get(&path)).or(origin.began.raw.get(&path));
            let place = copy.repo.place(&path);
            let (Some(id), Ok(there)) = (id, fs::read(&place)) else { continue };
            let lay = copy.repo.object(id)?;
            let words = |text: &[u8]| text.iter().copied().filter(|it| *it != b'\r').collect::<Vec<_>>();
            if lay != there && words(&lay) == words(&there) {
                fs::write(&place, lay).or_else(|e| no(NoCode::Failed, format!("{path} could not be written: {e}")))?;
            }
        }
        Ok(())
    }
}
