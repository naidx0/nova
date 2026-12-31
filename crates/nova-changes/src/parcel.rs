//! A folder in one file, for another computer of the person: its branch with all that led to it, and what is in no commit. Git
//! makes and reads that file. Here nothing is written in the folder or its repository, and there it lies whole or not at all.
//!
//! What git leaves out stays, and so does a key that nobody told git to leave out. Each is named.

use crate::{
    Shelf,
    git::{Program, Result, no},
    repo::{Moment, Repo},
};
use nova_model::{NO_GIT, NoCode, afar::Packed, files};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

/// What a folder weighs that is to go, before anything is made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weighs {
    pub bytes: u64,
    pub stays: Vec<String>,
}

/// The name of the last commit in the file. Nobody has it as a branch: what it holds over the one below it is unsaved.
const UNSAVED: &str = "refs/nova/unsaved";
/// How the folders begin in which one is packed.
pub const BESIDE: &str = "parcel-";
/// A gigabyte takes a while on a slow disk.
const LONG: Duration = Duration::from_secs(1_800);
/// So long a folder without git is looked through, and so many files of it go.
const LOOK: Duration = Duration::from_secs(30);
const FILES: usize = 20_000;
const ALL: u64 = 512 << 20;
/// Before all others: nothing that a folder says about its files changes them.
const AS_THEY_LIE: &str = "* -text -filter -ident -working-tree-encoding\n";
/// Quick, for it goes over a line once.
const QUICK: [&str; 6] = ["-c", "core.compression=1", "-c", "pack.compression=1", "-c", "core.bigFileThreshold=8m"];
const FILE: &str = "100644";
const LINK: &str = "120000";
const OTHER: &str = "160000";
const NONE: &str = "000000";
/// Folders that tools fill, and fill again. Not `dist` and `build`: without git nobody says that these are no work of a person.
const BUILT: [&str; 7] = ["node_modules", "__pycache__", ".venv", ".next", ".turbo", ".gradle", ".cache"];

/// A git repository beside the folder, for the time of one parcel.
struct Bare {
    at: PathBuf,
    git: Program,
}

impl Drop for Bare {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.at);
    }
}

/// One file in a tree of git's.
struct Entry {
    mode: String,
    id: String,
    path: String,
}

/// A file that is another one in the second of two trees. Its mode and its name there, which are zeros where it is not.
struct Change {
    path: String,
    old: (String, String),
    new: (String, String),
}

/// A repository, as it is to go.
struct Goes {
    branch: String,
    head: Option<String>,
    /// The commit that lies there already.
    on: Option<String>,
    now: Moment,
    changes: Vec<Change>,
}

/// What of it stays.
struct Stays {
    /// Of these the unsaved state does not go.
    gone: BTreeSet<String>,
    names: Vec<String>,
}

impl Shelf {
    /// How large the file would be, at most about so, and what would stay. `has`: the commit that lies there. An error says
    /// in a few words what stands in the way.
    pub fn weighs(&self, folder: &Path, has: Option<&str>, most: u64) -> Result<Weighs> {
        let tools = self.asks_for_git()?;
        let book = self.book(folder)?;
        let mut it = book.inner();
        let Some(goes) = Goes::looks(&mut it.repo, has)? else {
            let bare = self.bare(&tools, false)?;
            let (paths, stays) = plain(&bare, folder)?;
            let sizes = paths.iter().filter_map(|it| fs::symlink_metadata(folder.join(it)).ok()).map(|it| it.len());
            return fits(sizes.sum(), stays, most.min(ALL));
        };
        let past = goes.past(&it.repo.git)?;
        let Stays { gone, names } = goes.stays(&it.repo)?;
        let news = goes.changes.iter().map(|it| &it.path).chain(goes.now.large.keys());
        let news = news.filter(|it| !gone.contains(*it)).collect::<BTreeSet<_>>().into_iter();
        let sizes = news.filter_map(|path| fs::symlink_metadata(it.repo.place(path)).ok()).map(|it| it.len());
        fits(past + sizes.sum::<u64>(), names, most)
    }

    /// Makes the file. What it cannot be made of is said as `weighs` says it.
    pub fn packs(&self, folder: &Path, has: Option<&str>, most: u64, into: &Path) -> Result<Packed> {
        self.weighs(folder, has, most)?;
        let done = self.fills(folder, has, into);
        let size = fs::metadata(into).map_or(0, |it| it.len());
        done.and_then(|it| if size > most { too_large(size) } else { Ok(it) })
            .inspect_err(|_| _ = fs::remove_file(into))
    }

    fn fills(&self, folder: &Path, has: Option<&str>, into: &Path) -> Result<Packed> {
        let tools = self.asks_for_git()?;
        let book = self.book(folder)?;
        let mut it = book.inner();
        let repo = &mut it.repo;
        let Some(goes) = Goes::looks(repo, has)? else {
            let bare = self.bare(&tools, false)?;
            let (paths, stays) = plain(&bare, folder)?;
            let git = bare.over(folder);
            let list: Vec<u8> = paths.iter().flat_map(|it| [it.as_bytes(), b"\0"]).flatten().copied().collect();
            let mut ask = QUICK.to_vec();
            ask.extend(["update-index", "--add", "-z", "--stdin"]);
            runs(&git, &ask, &list)?;
            let tree = git.word(&["write-tree"])?;
            bare.binds(&tree, None, None, into)?;
            return Ok(Packed { stays, empty: empty(folder), ..Packed::default() });
        };
        let long = goes.now.tree.len() == 64;
        let bare = self.bare(&tools, long)?;
        let objects = |it: &Program| it.env.iter().find(|it| it.0 == "GIT_OBJECT_DIRECTORY").map(|it| it.1.clone());
        let store = objects(&repo.mine).unwrap_or_default();
        written(&bare.at.join("objects/info/alternates"), format!("{}\n", PathBuf::from(store).display()).as_bytes())?;
        let mine = repo
            .mine
            .clone()
            .with("GIT_OBJECT_DIRECTORY", bare.at.join("objects"))
            .with("GIT_INDEX_FILE", bare.at.join("index"));
        mine.run(&["read-tree", &goes.now.tree], b"")?;
        let Stays { gone, names } = goes.stays(repo)?;
        let mut lines = vec![];
        let mut line = |mode: &str, id: &str, path: &str| {
            lines.extend_from_slice(format!("{mode} {id}\t{path}\0").as_bytes());
        };
        // As their commit has them, or not at all.
        for it in goes.changes.iter().filter(|it| gone.contains(&it.path)) {
            line(&it.old.0, &it.old.1, &it.path);
        }
        for path in goes.now.large.keys().filter(|it| !gone.contains(*it)) {
            let mut ask = QUICK.to_vec();
            ask.extend(["hash-object", "-w", "--", path]);
            let id = String::from_utf8_lossy(&runs(&mine, &ask, b"")?).trim().to_owned();
            line(mode(&repo.place(path)), &id, path);
        }
        mine.run(&["update-index", "-z", "--index-info"], &lines)?;
        let tree = mine.word(&["write-tree", "--missing-ok"])?;
        bare.binds(&tree, goes.head.as_deref(), goes.on.as_deref(), into)?;
        let below = files::real(folder).ok().and_then(|it| it.strip_prefix(&repo.root).ok().map(PathBuf::from));
        let below = below.unwrap_or_default().to_string_lossy().replace('\\', "/");
        Ok(Packed { branch: Some(goes.branch), on: goes.on, long, below, empty: vec![], stays: names })
    }

    /// Makes the folder `to` of it, which is not there yet. `known`: a folder there of the same repository, with the commit
    /// that the file builds on. It is only read. Gives the links that lead out of the folder, which are left out.
    pub fn unpacks(
        &self,
        from: &Path,
        it: &Packed,
        known: Option<&Path>,
        to: &Path,
        _most: u64,
    ) -> Result<Vec<String>> {
        let tools = self.asks_for_git()?;
        is_sound(it)?;
        if fs::symlink_metadata(to).is_ok() {
            return no(NoCode::Clash, "There is a folder of this name already.");
        }
        let half = to.with_file_name(format!(".{}.half", Uuid::now_v7().simple()));
        let done = lays(&tools, from, it, known, &half).and_then(|out| {
            fs::rename(&half, to)
                .map(|()| out)
                .or_else(|e| no(NoCode::Failed, format!("It could not be put there: {e}")))
        });
        if done.is_err() {
            let _ = fs::remove_dir_all(&half);
        }
        done
    }

    /// Lays what is unsaved into this project of the same repository, when it is on the same branch and commit and all in it
    /// is saved, or it lies there just so already. False: it is not so, and nothing was written in it.
    pub fn lays_in(&self, from: &Path, it: &Packed, project: &Path, _most: u64) -> Result<bool> {
        is_sound(it)?;
        let book = self.book(project)?;
        let mut its = book.inner();
        let repo = &mut its.repo;
        if repo.git_dir.is_none() || repo.unfinished().is_some() {
            return Ok(false);
        }
        let now = repo.moment()?;
        let branch = repo.stands.as_ref().and_then(|it| it.1.clone());
        let Some(head) = now.head.clone().filter(|_| branch.is_some() && branch == it.branch) else { return Ok(false) };
        let saved = repo.mine.word(&["rev-parse", &format!("{head}^{{tree}}")])?;
        let lies = now.tree != saved;
        let open = !now.large.is_empty() || !now.locked.is_empty() || !now.closed.is_empty();
        if open || repo.head().is_none_or(|it| it != head) {
            return Ok(false);
        }
        // Into Nova's own store beside it.
        let (unsaved, on) = reads(&repo.mine, from)?;
        if on.as_deref() != Some(&*head) {
            return Ok(false);
        }
        // It lies there just so already.
        if now.tree == repo.mine.word(&["rev-parse", &format!("{unsaved}^{{tree}}")])? {
            return Ok(true);
        }
        let all = entries(&repo.mine, &unsaved)?;
        sound_names(&all)?;
        if lies || !leads_out(&repo.mine, &all)?.is_empty() {
            return Ok(false);
        }
        let news = differs(&repo.mine, &saved, &unsaved)?;
        if news.iter().any(|it| it.old.0 == NONE && fs::symlink_metadata(repo.place(&it.path)).is_ok()) {
            return Ok(false);
        }
        repo.lays(&saved, &unsaved)
    }

    fn asks_for_git(&self) -> Result<PathBuf> {
        (self.tools)().map_or_else(|| no(NoCode::Failed, NO_GIT), |it| Ok(it.git))
    }

    fn bare(&self, git: &Path, long: bool) -> Result<Bare> {
        let at = self.home.join(format!("{BESIDE}{}", Uuid::now_v7().simple()));
        fs::create_dir_all(&at).or_else(|e| no(NoCode::Failed, format!("There is no place for it: {e}")))?;
        let bare = Bare { git: Program::new(git.into(), &at).with("GIT_DIR", &at), at };
        bare.git.run(&begins(long, &["--bare"]), b"")?;
        written(&bare.at.join("info/attributes"), AS_THEY_LIE.as_bytes())?;
        Ok(bare)
    }
}

impl Bare {
    /// Git for the files of this folder, which is no repository and does not become one.
    fn over(&self, folder: &Path) -> Program {
        Program::new(self.git.path.clone(), folder)
            .with("GIT_DIR", &self.at)
            .with("GIT_WORK_TREE", folder)
            .with("GIT_INDEX_FILE", self.at.join("index"))
    }

    /// The file with this tree over that commit, without what is known by `on`.
    fn binds(&self, tree: &str, head: Option<&str>, on: Option<&str>, into: &Path) -> Result<()> {
        let mut git = self.git.clone();
        for name in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
            git = git.with(name, "Nova");
        }
        for name in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
            git = git.with(name, "nova@localhost");
        }
        let mut ask = vec!["commit-tree", tree, "-m", "What is in no commit"];
        ask.extend(head.iter().flat_map(|it| ["-p", it]));
        let unsaved = git.word(&ask)?;
        git.run(&["update-ref", UNSAVED, &unsaved], b"")?;
        let (into, not) = (into.to_string_lossy(), on.map(|it| format!("^{it}")));
        let mut ask = QUICK.to_vec();
        ask.extend(["bundle", "create", "-q", &into, UNSAVED]);
        ask.extend(not.as_deref());
        runs(&git, &ask, b"").map(drop)
    }
}

impl Goes {
    /// Nothing: this folder is no repository.
    fn looks(repo: &mut Repo, has: Option<&str>) -> Result<Option<Self>> {
        if repo.git_dir.is_none() {
            return Ok(None);
        }
        if let Some(it) = repo.unfinished() {
            return in_the_way(format!("a {it} is half done"));
        }
        let git = &repo.git;
        let part = git.settings()?.is_some_and(|it| it.has("extensions.partialclone"));
        if part || git.word(&["rev-parse", "--is-shallow-repository"])? == "true" {
            return in_the_way("only a part of its history is here");
        }
        let said = git.say(&["symbolic-ref", "--short", "-q", "HEAD"], b"", LOOK)?;
        let branch = String::from_utf8_lossy(&said.out).trim().to_owned();
        if !said.status.success() || branch.is_empty() {
            return in_the_way("its project is on no branch");
        }
        let has = has.filter(|it| is_id(it));
        let knows = |it: &&str| git.run(&["cat-file", "-e", &format!("{it}^{{commit}}")], b"").is_ok();
        let on = has.filter(knows).map(str::to_owned);
        let now = repo.moment()?;
        let old = now.head.clone().unwrap_or_else(|| Repo::empty(&now.tree));
        let changes = differs(&repo.mine, &old, &now.tree)?;
        Ok(Some(Self { branch, head: now.head.clone(), on, now, changes }))
    }

    /// So many bytes the commits are that do not lie there.
    fn past(&self, git: &Program) -> Result<u64> {
        let Some(head) = &self.head else { return Ok(0) };
        let not = self.on.as_ref().map(|it| format!("^{it}"));
        let mut ask = vec!["rev-list", "--objects", "--disk-usage", head];
        ask.extend(not.as_deref());
        let size = runs(git, &ask, b"")?;
        String::from_utf8_lossy(&size)
            .trim()
            .parse()
            .or_else(|_| no(NoCode::Failed, "Git did not say how large it is."))
    }

    fn stays(&self, repo: &Repo) -> Result<Stays> {
        let all = entries(&repo.mine, &self.now.tree)?;
        let mut out = leads_out(&repo.mine, &all)?;
        let root = &repo.root;
        out.extend(all.iter().filter(|it| it.mode == LINK && is_out(root, &it.path)).map(|it| it.path.clone()));
        let news = self.changes.iter().filter(|it| it.new.0 != NONE).map(|it| &it.path).chain(self.now.large.keys());
        let gone: BTreeSet<_> = news.filter(|it| is_key(root, it) || out.contains(*it)).cloned().collect();

        let mut names: BTreeSet<String> = gone.iter().chain(&out).cloned().collect();
        names.extend(self.now.locked.iter().chain(&self.now.closed).cloned());
        names.extend(all.iter().filter(|it| it.mode == OTHER).map(|it| it.path.clone()));
        names.extend(self.pointers(repo, &all)?);
        names.extend(ignored(&repo.git)?);
        let goes: HashSet<&str> =
            all.iter().map(|it| &*it.path).chain(self.now.large.keys().map(String::as_str)).collect();
        for path in listed(&repo.git, &["ls-files", "-o", "--exclude-standard", "-z"])? {
            if !goes.contains(&*path) && !names.contains(&path) {
                names.insert(whole(root, &path));
            }
        }
        Ok(Stays { gone, names: in_order(root, names) })
    }

    /// Files of `git lfs`: only what stands for them lies in the repository.
    fn pointers(&self, repo: &Repo, all: &[Entry]) -> Result<Vec<String>> {
        let says = |it: &Entry| it.path.rsplit('/').next() == Some(".gitattributes");
        if !all.iter().any(says) && !repo.common().join("info/attributes").exists() {
            return Ok(vec![]);
        }
        let ask: Vec<u8> = all.iter().flat_map(|it| [it.path.as_bytes(), b"\0"]).flatten().copied().collect();
        let out = repo.mine.run(&["check-attr", "-z", "--stdin", "filter"], &ask)?;
        let all: Vec<_> = out.split(|b| *b == 0).map(String::from_utf8_lossy).collect();
        Ok(all.as_chunks::<3>().0.iter().filter(|it| it[2] == "lfs").map(|it| it[0].clone().into_owned()).collect())
    }
}

/// The files of a folder without git that go, and what stays of it.
fn plain(bare: &Bare, folder: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let git = bare.over(folder);
    let said = git.say(&["ls-files", "-o", "--exclude-standard", "-z"], b"", LOOK);
    let Ok(said) = said else { return in_the_way("too many files") };
    if !said.status.success() {
        return no(NoCode::Failed, crate::git::complaint(&said.err));
    }
    let (mut goes, mut stays) = (vec![], BTreeSet::from_iter(ignored(&git)?));
    for path in records(&said.out) {
        let named = whole(folder, &path);
        let about = fs::symlink_metadata(folder.join(&path)).ok();
        let link = about.as_ref().is_some_and(|it| it.is_symlink());
        let shut = !link && fs::File::open(folder.join(&path)).is_err();
        if named != path || is_key(folder, &path) || shut || link && is_out(folder, &path) {
            stays.insert(named);
        } else {
            goes.push(path);
        }
    }
    if goes.len() > FILES { in_the_way("too many files") } else { Ok((goes, in_order(folder, stays))) }
}

/// Folders in which nothing lies, but not in one that a tool made.
fn empty(folder: &Path) -> Vec<String> {
    let (mut all, mut left) = (vec![], vec![folder.to_path_buf()]);
    while let Some(at) = left.pop() {
        let Ok(inside) = fs::read_dir(&at) else { continue };
        let inside: Vec<_> = inside.flatten().collect();
        let name = at.strip_prefix(folder).unwrap_or(&at).to_string_lossy().replace('\\', "/");
        if inside.is_empty() && !name.is_empty() && all.len() < FILES {
            all.push(name);
        }
        let made = |it: &fs::DirEntry| BUILT.iter().any(|made| it.file_name() == *made) || it.file_name() == ".git";
        let goes_in = inside.iter().filter(|it| it.file_type().is_ok_and(|it| it.is_dir()) && !made(it));
        left.extend(goes_in.map(fs::DirEntry::path));
    }
    all
}

/// Makes the folder in this place, which nobody sees yet.
fn lays(git: &Path, from: &Path, it: &Packed, known: Option<&Path>, to: &Path) -> Result<Vec<String>> {
    fs::create_dir_all(to).or_else(|e| no(NoCode::Failed, format!("There is no place for it: {e}")))?;
    let dir = to.join(".git");
    // What `git lfs` would get now stays what stands for it.
    let git = Program::new(git.into(), to).with("GIT_LFS_SKIP_SMUDGE", "1");
    git.run(&begins(it.long, &[]), b"")?;
    if it.branch.is_none() {
        written(&dir.join("info/attributes"), AS_THEY_LIE.as_bytes())?;
    }
    if let Some(on) = &it.on {
        let Some(known) = known else { return no(NoCode::Missing, "What it builds on is not here.") };
        let pack = dir.join("objects/pack/pack");
        let ask = ["pack-objects", "--revs", "-q", &pack.to_string_lossy()];
        runs(&Program::new(git.path.clone(), known), &ask, format!("{on}\n").as_bytes())?;
    }
    let (unsaved, head) = reads(&git, from)?;
    let all = entries(&git, &unsaved)?;
    sound_names(&all)?;
    let old = head.as_ref().map(|it| entries(&git, it)).transpose()?.unwrap_or_default();
    sound_names(&old)?;
    let mine = git.clone().with("GIT_INDEX_FILE", dir.join("nova-index"));
    if let Some(branch) = &it.branch {
        let whole = format!("refs/heads/{branch}");
        git.run(&["check-ref-format", &whole], b"").or_else(|_| odd())?;
        git.run(&["symbolic-ref", "HEAD", &whole], b"")?;
        if let Some(head) = &head {
            git.run(&["update-ref", &whole, head], b"")?;
        }
    }
    if let Some(head) = head.as_ref().filter(|_| it.branch.is_some()) {
        runs(&git, &["read-tree", "--reset", "-u", head], b"")?;
        fs::copy(dir.join("index"), dir.join("nova-index")).or_else(|e| no(NoCode::Failed, e.to_string()))?;
        runs(&mine, &["read-tree", "-m", "-u", head, &unsaved], b"")?;
    } else {
        runs(&mine, &["read-tree", "--reset", "-u", &unsaved], b"")?;
    }
    let mut out = leads_out(&git, &all)?;
    let gone = |path: &String| _ = fs::remove_file(to.join(path));
    out.iter().for_each(gone);
    // One can lead out through another.
    let more: Vec<_> = all.iter().filter(|it| it.mode == LINK && is_out(to, &it.path)).collect();
    more.iter().for_each(|it| gone(&it.path));
    out.extend(more.into_iter().map(|it| it.path.clone()));
    if it.branch.is_none() {
        fs::remove_dir_all(&dir).or_else(|e| no(NoCode::Failed, e.to_string()))?;
        for path in &it.empty {
            fs::create_dir_all(to.join(path)).or_else(|e| no(NoCode::Failed, e.to_string()))?;
        }
        return Ok(out.into_iter().collect());
    }
    let _ = fs::remove_file(dir.join("nova-index"));
    // Nobody took these away, so git does not say so.
    let known: Vec<u8> = old
        .iter()
        .filter(|it| out.contains(&it.path))
        .flat_map(|it| [it.path.as_bytes(), b"\0"])
        .flatten()
        .copied()
        .collect();
    if !known.is_empty() {
        git.run(&["update-index", "--skip-worktree", "-z", "--stdin"], &known)?;
    }
    Ok(out.into_iter().collect())
}

/// Takes the file in. Gives its last commit, and the one below that.
fn reads(git: &Program, from: &Path) -> Result<(String, Option<String>)> {
    let out = runs(git, &["bundle", "unbundle", &from.to_string_lossy()], b"")?;
    let out = String::from_utf8_lossy(&out);
    let unsaved = out.lines().filter_map(|it| it.split_once(' ')).find(|it| it.1 == UNSAVED).map(|it| it.0);
    let Some(unsaved) = unsaved.filter(|it| is_id(it)) else { return odd() };
    let all = git.word(&["rev-list", "--parents", "-n", "1", unsaved])?;
    match all.split(' ').collect::<Vec<_>>()[..] {
        [_] => Ok((unsaved.into(), None)),
        [_, head] => Ok((unsaved.into(), Some(head.into()))),
        _ => odd(),
    }
}

fn odd<T>() -> Result<T> {
    no(NoCode::Invalid, "This is no folder that Nova packed.")
}

fn in_the_way<T>(why: impl Into<String>) -> Result<T> {
    no(NoCode::Invalid, why)
}

fn fits(bytes: u64, stays: Vec<String>, most: u64) -> Result<Weighs> {
    if bytes > most { too_large(bytes) } else { Ok(Weighs { bytes, stays }) }
}

fn too_large<T>(bytes: u64) -> Result<T> {
    let mb = bytes as f64 / 1e6;
    in_the_way(if mb < 1e3 { format!("too large, {mb:.0} MB") } else { format!("too large, {:.1} GB", mb / 1e3) })
}

/// As `Program::run`, for what takes long.
fn runs(git: &Program, ask: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let said = git.say(ask, input, LONG)?;
    if said.status.success() { Ok(said.out) } else { no(NoCode::Failed, crate::git::complaint(&said.err)) }
}

fn written(at: &Path, bytes: &[u8]) -> Result<()> {
    let made = at.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(at, bytes));
    made.or_else(|e| no(NoCode::Failed, format!("There is no place for it: {e}")))
}

fn begins(long: bool, more: &[&str]) -> Vec<String> {
    let mut all = ["init", "-q", "--template="].map(String::from).to_vec();
    all.extend(long.then(|| "--object-format=sha256".into()));
    all.extend(more.iter().map(|it| (*it).to_owned()));
    all
}

fn records(all: &[u8]) -> impl Iterator<Item = String> {
    // One that is no words is named all the same.
    all.split(|b| *b == 0).filter(|it| !it.is_empty()).map(|it| String::from_utf8_lossy(it).into_owned())
}

fn listed(git: &Program, ask: &[&str]) -> Result<Vec<String>> {
    Ok(records(&runs(git, ask, b"")?).collect())
}

/// What git leaves out here, a whole folder by its name.
fn ignored(git: &Program) -> Result<Vec<String>> {
    let all = listed(git, &["ls-files", "-o", "-i", "--exclude-standard", "--directory", "-z"])?;
    Ok(all.into_iter().map(|it| it.trim_end_matches('/').to_owned()).collect())
}

/// The files of a commit or a tree.
fn entries(git: &Program, tree: &str) -> Result<Vec<Entry>> {
    let mut all = vec![];
    for it in records(&runs(git, &["ls-tree", "-r", "-z", "--full-tree", tree], b"")?) {
        let one = it.split_once('\t').and_then(|(about, path)| {
            let mut about = about.split(' ');
            let (mode, id) = (about.next()?, about.nth(1)?);
            Some(Entry { mode: mode.into(), id: id.into(), path: path.into() })
        });
        let Some(one) = one else { return odd() };
        all.push(one);
    }
    Ok(all)
}

fn differs(git: &Program, old: &str, new: &str) -> Result<Vec<Change>> {
    let out = runs(git, &["diff-tree", "-r", "-z", "--raw", "--no-abbrev", "--no-renames", old, new], b"")?;
    let all: Vec<_> = records(&out).collect();
    let one = |it: &[String; 2]| {
        let mut about = it[0].trim_start_matches(':').split(' ').map(str::to_owned);
        let (a, b, c, d) = (about.next()?, about.next()?, about.next()?, about.next()?);
        Some(Change { path: it[1].clone(), old: (a, c), new: (b, d) })
    };
    all.as_chunks::<2>().0.iter().map(|it| one(it).map_or_else(odd, Ok)).collect()
}

fn mode(at: &Path) -> &'static str {
    #[cfg(unix)]
    if fs::metadata(at).is_ok_and(|it| std::os::unix::fs::PermissionsExt::mode(&it.permissions()) & 0o100 != 0) {
        return "100755";
    }
    let _ = at;
    FILE
}

/// The links of these that lead out of their folder or into git's own, by what stands in them.
fn leads_out(git: &Program, all: &[Entry]) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for it in all.iter().filter(|it| it.mode == LINK) {
        let to = git.run(&["cat-file", "blob", &it.id], b"")?;
        let to = String::from_utf8_lossy(&to).replace('\\', "/");
        let mut deep = it.path.matches('/').count();
        let whole = to.starts_with('/') || to.as_bytes().get(1) == Some(&b':');
        let leads = to.split('/').any(|name| match name {
            "" | "." => false,
            ".." => deep.checked_sub(1).map(|it| deep = it).is_none(),
            name => {
                deep += 1;
                is_gits(name)
            }
        });
        if whole || leads {
            out.insert(it.path.clone());
        }
    }
    Ok(out)
}

/// Where this link really ends lies outside of that folder. One that ends nowhere does not.
fn is_out(root: &Path, path: &str) -> bool {
    let real = files::real(root).and_then(|root| Ok((files::real(&root.join(path))?, root)));
    real.is_ok_and(|(end, root)| !end.starts_with(&root) || end.starts_with(root.join(".git")))
}

/// Some systems take these for `.git`.
fn is_gits(name: &str) -> bool {
    let unseen =
        |c: char| matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}');
    let name = name.chars().filter(|c| !unseen(*c)).collect::<String>().to_ascii_lowercase();
    let name = name.trim_end_matches([' ', '.']);
    name == ".git" || name == "git~1" || name.starts_with(".git:")
}

/// It stays in the folder, wherever that is.
fn is_sound_name(path: &str) -> bool {
    let drives = cfg!(windows) && path.contains(['\\', ':']);
    !drives && !path.split('/').any(|it| matches!(it, "" | "." | "..") || is_gits(it))
}

fn sound_names(all: &[Entry]) -> Result<()> {
    if !all.iter().all(|it| is_sound_name(&it.path)) {
        return no(NoCode::Forbidden, "It has names that lead out of its folder.");
    }
    // Here one of the two would be lost.
    let mut seen = HashSet::new();
    let twice = cfg!(any(windows, target_os = "macos")) && !all.iter().all(|it| seen.insert(it.path.to_lowercase()));
    if twice { no(NoCode::Invalid, "It has two names that this computer takes for one.") } else { Ok(()) }
}

fn is_sound(it: &Packed) -> Result<()> {
    let paths = it.empty.iter().chain((!it.below.is_empty()).then_some(&it.below));
    let named = it.branch.as_ref().is_none_or(|it| !it.is_empty() && !it.starts_with('-'));
    let on = it.on.as_ref().is_none_or(|it| is_id(it));
    if named && on && paths.into_iter().all(|it| is_sound_name(it)) { Ok(()) } else { odd() }
}

fn is_id(it: &str) -> bool {
    matches!(it.len(), 40 | 64) && it.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The folder that a tool made, in place of a file in it. Another repository ends with a stroke.
fn whole(root: &Path, path: &str) -> String {
    let ends = path.match_indices('/').map(|it| it.0);
    let made = |end: &usize| {
        let folder = &path[..*end];
        BUILT.contains(&folder.rsplit('/').next().unwrap_or(folder)) || root.join(folder).join("CACHEDIR.TAG").is_file()
    };
    ends.into_iter().find(made).map_or(path.trim_end_matches('/'), |end| &path[..end]).into()
}

/// By its name it is a key or has one in it.
fn is_key(root: &Path, path: &str) -> bool {
    let small = path.to_lowercase();
    let (folders, name) = small.rsplit_once('/').unwrap_or(("", &small));
    if folders.split('/').any(|it| [".ssh", ".aws", ".gnupg", ".azure", ".kube"].contains(&it)) {
        return true;
    }
    let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
    let shown = ["example", "sample", "template", "dist", "defaults"].contains(&end);
    let of_text = ["", "json", "yml", "yaml", "toml", "ini", "txt", "env"].contains(&end);
    match end {
        "pem" | "p12" | "pfx" | "jks" | "keystore" | "kdbx" | "ppk" => true,
        // A talk of Keynote ends so, too, and is packed.
        "key" => {
            let mut begins = [0; 2];
            let read = fs::File::open(root.join(path)).and_then(|mut it| it.read_exact(&mut begins));
            read.is_err() || begins != *b"PK"
        }
        _ if name == ".env" || name == ".envrc" || name.starts_with(".env.") => !shown,
        _ if ["secret", "secrets", "credentials"].contains(&stem.trim_start_matches('.')) => of_text,
        _ => [
            "id_rsa",
            "id_dsa",
            "id_ecdsa",
            "id_ed25519",
            ".netrc",
            "_netrc",
            ".npmrc",
            ".pypirc",
            ".pgpass",
            ".htpasswd",
            ".git-credentials",
        ]
        .contains(&name),
    }
}

/// Keys first, then what lies on top. What the system writes for itself nobody misses.
fn in_order(root: &Path, names: BTreeSet<String>) -> Vec<String> {
    let odd =
        |it: &String| [".DS_Store", "Thumbs.db"].contains(&it.rsplit('/').next().unwrap_or(it)) || it.ends_with(".pyc");
    let mut all: Vec<_> = names.into_iter().filter(|it| !odd(it)).collect();
    all.sort_by_key(|it| (!is_key(root, it), it.matches('/').count()));
    all
}
