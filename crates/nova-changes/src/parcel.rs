//! A folder in one file, for another computer of the person: its branch with all that led to it, and what is in no commit. Git
//! makes and reads that file. Here nothing is written in the folder or its repository, and there it lies whole or not at all.
//!
//! What git leaves out stays, and so does a key that nobody told git to leave out. Each is named.

use crate::{
    Shelf,
    git::{Program, Result, no},
    repo::{Moment, Repo},
};
use nova_model::{NO_GIT, No, NoCode, afar::Packed, files};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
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
    /// Keys that a commit has, so they go with it. Not those that lie there already.
    pub along: Vec<String>,
}

/// The name of the last commit in the file. Nobody has it as a branch: what it holds over the one below it is unsaved.
const UNSAVED: &str = "refs/nova/unsaved";
/// The same for files whose bytes git would not give back as they lay: with other line ends than it writes there.
const EXACT: &str = "refs/nova/exact";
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
const PACKS: &str = "Git couldn't package the files.";
const UNPACKS: &str = "Git couldn't unpack the files.";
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
    size: u64,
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
    /// Folders in which nothing lies. They go, and git does not know them.
    empty: Vec<String>,
}

impl Shelf {
    /// How large the file would be, at most about so, and what would stay. `has`: the commit that lies there. An error says
    /// in a few words what stands in the way.
    pub fn weighs(&self, folder: &Path, has: Option<&str>, most: u64) -> Result<Weighs> {
        self.looks(folder, has, most).map_err(|no| in_words(no, "Git couldn't read the files."))
    }

    fn looks(&self, folder: &Path, has: Option<&str>, most: u64) -> Result<Weighs> {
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
        let Stays { gone, names, .. } = goes.stays(&it.repo)?;
        let along = goes.along(&it.repo)?;
        let news = goes.changes.iter().map(|it| &it.path).chain(goes.now.large.keys());
        let news = news.filter(|it| !gone.contains(*it)).collect::<BTreeSet<_>>().into_iter();
        let sizes = news.filter_map(|path| fs::symlink_metadata(it.repo.place(path)).ok()).map(|it| it.len());
        fits(past + sizes.sum::<u64>(), names, most).map(|it| Weighs { along, ..it })
    }

    /// Makes the file. What it cannot be made of is said as `weighs` says it.
    pub fn packs(&self, folder: &Path, has: Option<&str>, most: u64, into: &Path) -> Result<Packed> {
        self.weighs(folder, has, most)?;
        let done = self.fills(folder, has, into);
        let size = fs::metadata(into).map_or(0, |it| it.len());
        done.and_then(|it| if size > most { too_large(size) } else { Ok(it) })
            .inspect_err(|_| _ = fs::remove_file(into))
            .map_err(|no| in_words(no, PACKS))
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
            bare.binds(&tree, None, (None, None), into)?;
            let empty = hollow(folder, &stays).empty;
            return Ok(Packed { stays, empty, ..Packed::default() });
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
        let Stays { gone, names, empty } = goes.stays(repo)?;
        let mut lines = vec![];
        let mut line = |mode: &str, id: &str, path: &str| {
            lines.extend_from_slice(format!("{mode} {id}\t{path}\0").as_bytes());
        };
        // As their commit has them, or not at all.
        for it in goes.changes.iter().filter(|it| gone.contains(&it.path)) {
            line(&it.old.0, &it.old.1, &it.path);
        }
        // Where git writes long line ends a file that has only those is a usual one there, and each computer has its own.
        let turns = repo.set_to("core.autocrlf")?.is_some_and(|it| it == "true");
        let converts = repo.converts()?;
        let usual = |path: &str| turns && fs::read(repo.place(path)).is_ok_and(|it| only_long(&it));
        let mut exact = vec![];
        let mut keeps = |id: &str, path: &str| {
            exact.extend_from_slice(format!("{FILE} {id}\t{path}\0").as_bytes());
        };
        for path in goes.changes.iter().filter(|it| it.new.0 != NONE).map(|it| &it.path) {
            if let Some(id) = goes.now.raw.get(path).filter(|_| !gone.contains(path) && !usual(path)) {
                keeps(id, path);
            }
        }
        for path in goes.now.large.keys().filter(|it| !gone.contains(*it)) {
            let mut ask = QUICK.to_vec();
            ask.extend(["hash-object", "-w", "--", path]);
            let id = String::from_utf8_lossy(&runs(&mine, &ask, b"")?).trim().to_owned();
            line(mode(&repo.place(path)), &id, path);
            if converts && !usual(path) {
                ask.insert(ask.len() - 2, "--no-filters");
                keeps(String::from_utf8_lossy(&runs(&mine, &ask, b"")?).trim(), path);
            }
        }
        mine.run(&["update-index", "-z", "--index-info"], &lines)?;
        let tree = mine.word(&["write-tree", "--missing-ok"])?;
        let exact = (!exact.is_empty()).then_some(exact).map(|lines| {
            let own = mine.clone().with("GIT_INDEX_FILE", bare.at.join("exact"));
            own.run(&["update-index", "--add", "-z", "--index-info"], &lines)?;
            own.word(&["write-tree", "--missing-ok"])
        });
        let exact = exact.transpose()?;
        let below = files::real(folder).ok().and_then(|it| it.strip_prefix(&repo.root).ok().map(PathBuf::from));
        let below = below.unwrap_or_default().to_string_lossy().replace('\\', "/");
        // All that is needed lies in the stores, and what follows takes long: turns may begin here again.
        drop(it);
        bare.binds(&tree, exact.as_deref(), (goes.head.as_deref(), goes.on.as_deref()), into)?;
        Ok(Packed { branch: Some(goes.branch), on: goes.on, long, below, empty, stays: names })
    }

    /// Makes the folder `to` of it, which is not there yet. `known`: a folder there of the same repository, with the commit
    /// that the file builds on. It is only read. `most`: how large it may be when it lies there. Gives the links that lead
    /// out of the folder, which are left out.
    pub fn unpacks(&self, from: &Path, it: &Packed, known: Option<&Path>, to: &Path, most: u64) -> Result<Vec<String>> {
        let tools = self.asks_for_git()?;
        is_sound(it)?;
        if fs::symlink_metadata(to).is_ok() {
            return no(NoCode::Clash, "There is a folder of this name already.");
        }
        let half = to.with_file_name(format!(".{}.half", Uuid::now_v7().simple()));
        let done = lays(&tools, (from, it, known), &half, most).and_then(|out| {
            nova_first::patient(|| fs::rename(&half, to))
                .map(|()| out)
                .or_else(|e| no(NoCode::Failed, format!("Couldn't save it there: {e}")))
        });
        if done.is_err() {
            let _ = fs::remove_dir_all(&half);
        }
        done.map_err(|no| in_words(no, UNPACKS))
    }

    /// Lays what is unsaved into this project of the same repository, when it is on the same branch and commit and all in it
    /// is saved, or it lies there just so already. False: it is not so, and all in it is as it was.
    pub fn lays_in(&self, from: &Path, it: &Packed, project: &Path, most: u64) -> Result<bool> {
        self.lies_in(from, it, project, most).map_err(|no| in_words(no, UNPACKS))
    }

    fn lies_in(&self, from: &Path, it: &Packed, project: &Path, most: u64) -> Result<bool> {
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
        // Of what git was told not to look at, neither it nor the way back would say that it is another one there.
        if open || repo.head().is_none_or(|it| it != head) || !unseen(repo)?.is_empty() {
            return Ok(false);
        }
        // Into Nova's own store beside it.
        let Bound { unsaved, head: on, exact } = reads(&repo.mine, from)?;
        if on.as_deref() != Some(&*head) {
            return Ok(false);
        }
        // It lies there just so already.
        if now.tree == repo.mine.word(&["rev-parse", &format!("{unsaved}^{{tree}}")])? {
            return Ok(true);
        }
        let all = entries(&repo.mine, &unsaved)?;
        sound_names(&all)?;
        is_no_repository(&all, it)?;
        let news = differs(&repo.mine, &saved, &unsaved)?;
        let comes: HashSet<&str> = news.iter().filter(|it| it.new.0 != NONE).map(|it| &*it.path).collect();
        let exact = exact.map(|it| entries(&repo.mine, &it)).transpose()?.unwrap_or_default();
        let sizes = all.iter().filter(|it| comes.contains(&*it.path)).chain(&exact).map(|it| it.size);
        fits(sizes.sum(), vec![], most)?;
        let out = leads_out(&repo.mine, &all)?;
        let root = repo.root.clone();
        let leads = all.iter().filter(|it| it.mode == LINK && comes.contains(&*it.path));
        let through = leads.map(|it| links(&repo.mine, it)).collect::<Result<Vec<_>>>()?;
        if lies || !out.is_empty() || through.iter().any(|(path, to)| is_out(&root, &format!("{path}{to}"))) {
            return Ok(false);
        }
        let theirs: HashSet<&str> = news.iter().filter(|it| it.old.0 != NONE).map(|it| &*it.path).collect();
        let fresh = news.iter().filter(|it| it.old.0 == NONE).map(|it| &*it.path);
        let fresh: Vec<&str> = fresh.chain(it.empty.iter().map(String::as_str)).collect();
        // Something that git leaves out lies there, or stands where a folder of it would.
        let stands = |path: &str| fs::symlink_metadata(root.join(path)).ok();
        let folders = |path: &str| path.match_indices('/').map(|it| path[..it.0].to_owned()).collect::<Vec<_>>();
        let taken = |path: &&str| {
            let over = |it: &String| !theirs.contains(&**it) && stands(it).is_some_and(|it| !it.is_dir());
            stands(path).is_some() && !it.empty.iter().any(|it| it == path) || folders(path).iter().any(over)
        };
        if fresh.iter().any(taken) {
            return Ok(false);
        }
        let mut made: Vec<String> = fresh.iter().flat_map(|it| [folders(it), vec![(*it).into()]].concat()).collect();
        made.retain(|it| stands(it).is_none());
        made.sort_unstable();
        made.dedup();
        let done = repo.lays(&saved, &unsaved).and_then(|done| {
            if done {
                lays_exact(&repo.mine, &exact, &all, &root)?;
                hollows(&it.empty, &root)?;
            }
            Ok(done)
        });
        if matches!(done, Ok(true)) {
            return done;
        }
        let begun =
            |repo: &mut Repo| Ok::<_, No>(repo.moment()?.tree != saved || made.iter().any(|it| stands(it).is_some()));
        // Git said no before it wrote anything, so there is nothing to bring back.
        if matches!(done, Ok(false)) && !begun(repo)? {
            return Ok(false);
        }
        // Back, the deepest first. What is not of this stays, for a folder with something in it does not go.
        let back = repo.turns(&saved);
        for path in made.iter().rev().map(|it| root.join(it)) {
            let _ = clear(&path);
        }
        let same = back.is_ok() && !begun(repo)?;
        if same { Ok(false) } else { no(NoCode::Failed, "A part of it lies in the project there now.") }
    }

    /// All of its history is there, so a file can build on it.
    pub fn is_whole(&self, folder: &Path) -> bool {
        let looks = || Ok::<_, No>(!is_part(&self.book(folder)?.inner().repo.git)?);
        looks().unwrap_or(false)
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

    /// The file with this tree over that commit, without what is known by `on`. `exact`: a tree with bytes as they lie.
    fn binds(
        &self,
        tree: &str,
        exact: Option<&str>,
        (head, on): (Option<&str>, Option<&str>),
        into: &Path,
    ) -> Result<()> {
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
        if let Some(exact) = exact {
            let exact = git.word(&["commit-tree", exact, "-m", "As it lies"])?;
            git.run(&["update-ref", EXACT, &exact], b"")?;
        }
        let (into, not) = (into.to_string_lossy(), on.map(|it| format!("^{it}")));
        let mut ask = QUICK.to_vec();
        ask.extend(["bundle", "create", "-q", &into, UNSAVED]);
        ask.extend(exact.map(|_| EXACT));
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
        if is_part(git)? {
            return in_the_way("only a part of its history is here");
        }
        let said = git.say(&["symbolic-ref", "-q", "HEAD"], b"", LOOK)?;
        let branch = String::from_utf8_lossy(&said.out);
        let Some(branch) = branch.trim().strip_prefix("refs/heads/").map(str::to_owned) else {
            return in_the_way("its project is on no branch");
        };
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
        let shut = |it: &String| self.now.large.contains_key(it) && fs::File::open(root.join(it)).is_err();
        let kept = self.pointers(repo, &all)?;
        let stands = |it: &String| self.now.large.contains_key(it) && kept.contains(it);
        let stays = |it: &&String| is_key(root, it) || out.contains(*it) || shut(it) || stands(it);
        let gone: BTreeSet<_> = news.filter(stays).cloned().collect();

        let mut names: BTreeSet<String> = gone.iter().chain(&out).cloned().collect();
        names.extend(self.now.locked.iter().chain(&self.now.closed).cloned());
        names.extend(all.iter().filter(|it| it.mode == OTHER).map(|it| it.path.clone()));
        names.extend(kept.iter().cloned());
        names.extend(ignored(&repo.git)?);
        names.extend(unseen(repo)?);
        let goes: HashSet<&str> =
            all.iter().map(|it| &*it.path).chain(self.now.large.keys().map(String::as_str)).collect();
        for path in listed(&repo.git, &["ls-files", "-o", "--exclude-standard", "-z"])? {
            if !goes.contains(&*path) && !names.contains(&path) {
                names.insert(whole(root, &path));
            }
        }
        let known: Vec<_> = names.iter().cloned().collect();
        let Hollow { empty, shut } = hollow(root, &known);
        names.extend(shut);
        Ok(Stays { gone, names: in_order(root, names), empty })
    }

    /// Keys in its last commit that the other computer does not have yet.
    fn along(&self, repo: &Repo) -> Result<Vec<String>> {
        let Some(head) = &self.head else { return Ok(vec![]) };
        let all = |commit: &str| listed(&repo.git, &["ls-tree", "-r", "-z", "--name-only", "--full-tree", commit]);
        let has: HashSet<_> = self.on.as_deref().map_or(Ok(vec![]), &all)?.into_iter().collect();
        let news = all(head)?.into_iter().filter(|it| !has.contains(it) && is_key_in_commit(&repo.root, it));
        Ok(news.collect())
    }

    /// Files of `git lfs`: only what stands for them lies in the repository.
    fn pointers(&self, repo: &Repo, all: &[Entry]) -> Result<Vec<String>> {
        let says = |it: &str| it.rsplit('/').next() == Some(".gitattributes");
        let all: Vec<&str> = all.iter().map(|it| &*it.path).chain(self.now.large.keys().map(String::as_str)).collect();
        if !all.iter().any(|it| says(it)) && !repo.common().join("info/attributes").exists() {
            return Ok(vec![]);
        }
        let ask: Vec<u8> = all.iter().flat_map(|it| [it.as_bytes(), b"\0"]).flatten().copied().collect();
        let out = repo.mine.run(&["check-attr", "-z", "--stdin", "filter"], &ask)?;
        let all: Vec<_> = out.split(|b| *b == 0).map(String::from_utf8_lossy).collect();
        Ok(all.as_chunks::<3>().0.iter().filter(|it| it[2] == "lfs").map(|it| it[0].clone().into_owned()).collect())
    }
}

/// Not all of its history is there, so nothing whole can be made of it, and nothing can build on it.
fn is_part(git: &Program) -> Result<bool> {
    let part = git.settings()?.is_some_and(|it| it.has("extensions.partialclone") || it.is_part());
    Ok(part || git.word(&["rev-parse", "--is-shallow-repository"])? == "true")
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
    let known: Vec<_> = stays.iter().cloned().collect();
    stays.extend(hollow(folder, &known).shut);
    if goes.len() > FILES { in_the_way("too many files") } else { Ok((goes, in_order(folder, stays))) }
}

/// Files of which the person said that git is not to look at them, and that are not as it has them.
fn unseen(repo: &Repo) -> Result<Vec<String>> {
    let flagged = |line: &String| {
        let (flag, path) = line.split_once(' ')?;
        let is = flag == "S" || flag.chars().all(char::is_lowercase);
        (is && fs::symlink_metadata(repo.place(path)).is_ok_and(|it| it.is_file())).then(|| path.to_owned())
    };
    let all: Vec<_> = listed(&repo.git, &["ls-files", "-v", "-z"])?.iter().filter_map(flagged).collect();
    if all.is_empty() {
        return Ok(all);
    }
    let was = listed(&repo.git, &["ls-files", "-s", "-z"])?;
    let was = was.iter().filter_map(|it| it.split_once('\t').and_then(|it| Some((it.1, it.0.split(' ').nth(1)?))));
    let was: HashMap<&str, &str> = was.collect();
    let is_other = |path: &String| {
        let is = repo.mine.word(&["hash-object", "--", path]);
        is.map_or(true, |is| was.get(&**path).is_none_or(|was| **was != is))
    };
    Ok(all.into_iter().filter(is_other).collect())
}

/// Folders of which git says nothing.
#[derive(Default)]
struct Hollow {
    /// Nothing lies in them.
    empty: Vec<String>,
    /// Nobody can look into them.
    shut: Vec<String>,
}

/// Not in one that stays or that a tool made, and not in another repository.
fn hollow(folder: &Path, stays: &[String]) -> Hollow {
    let stays: HashSet<&str> = stays.iter().map(String::as_str).collect();
    let (mut all, mut left) = (Hollow::default(), vec![folder.to_path_buf()]);
    while let Some(at) = left.pop() {
        let name = at.strip_prefix(folder).unwrap_or(&at).to_string_lossy().replace('\\', "/");
        let inside = fs::read_dir(&at).map(|it| it.flatten().collect::<Vec<_>>());
        if stays.contains(&*name) || !name.is_empty() && at.join(".git").exists() {
            continue;
        }
        let Ok(inside) = inside else {
            all.shut.push(name);
            continue;
        };
        if inside.is_empty() && !name.is_empty() && all.empty.len() < FILES {
            all.empty.push(name);
        }
        let made = |it: &fs::DirEntry| BUILT.iter().any(|made| it.file_name() == *made) || it.file_name() == ".git";
        let goes_in = inside.iter().filter(|it| it.file_type().is_ok_and(|it| it.is_dir()) && !made(it));
        left.extend(goes_in.map(fs::DirEntry::path));
    }
    all
}

fn hollows(all: &[String], to: &Path) -> Result<()> {
    all.iter().try_for_each(|it| fs::create_dir_all(to.join(it))).or_else(|e| no(NoCode::Failed, e.to_string()))
}

/// Whatever it is, but no folder in which something lies.
fn clear(at: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(it) if it.is_dir() => fs::remove_dir(at),
        // A link to a folder is one to Windows, too.
        Ok(_) => fs::remove_file(at).or_else(|e| if cfg!(windows) { fs::remove_dir(at) } else { Err(e) }),
    }
}

/// These files with the bytes that they had. Git has just written each of them.
fn lays_exact(git: &Program, exact: &[Entry], all: &[Entry], to: &Path) -> Result<()> {
    let files: HashSet<&str> =
        all.iter().filter(|it| ![LINK, OTHER].contains(&&*it.mode)).map(|it| &*it.path).collect();
    for it in exact {
        let at = to.join(&it.path);
        if !files.contains(&*it.path) || !fs::symlink_metadata(&at).is_ok_and(|it| it.is_file()) {
            return odd();
        }
        let bytes = runs(git, &["cat-file", "blob", &it.id], b"")?;
        fs::write(at, bytes).or_else(|e| no(NoCode::Failed, e.to_string()))?;
    }
    Ok(())
}

/// Makes the folder in this place, which nobody sees yet.
fn lays(git: &Path, (from, it, known): (&Path, &Packed, Option<&Path>), to: &Path, most: u64) -> Result<Vec<String>> {
    fs::create_dir_all(to).or_else(|e| no(NoCode::Failed, format!("There is no place for it: {e}")))?;
    let dir = to.join(".git");
    // What `git lfs` would get now stays what stands for it.
    let mut git = Program::new(git.into(), to).with("GIT_LFS_SKIP_SMUDGE", "1");
    git.first.extend(["-c", "core.longpaths=true"].map(String::from));
    match (&it.on, known) {
        (None, _) => _ = git.run(&begins(it.long, &[]), b"")?,
        (Some(_), None) => return no(NoCode::Missing, "What it builds on is not here."),
        (Some(_), Some(known)) => begins_like(&git, known)?,
    }
    if it.branch.is_none() {
        written(&dir.join("info/attributes"), AS_THEY_LIE.as_bytes())?;
    }
    let Bound { unsaved, head, exact } = reads(&git, from)?;
    let all = entries(&git, &unsaved)?;
    sound_names(&all)?;
    is_no_repository(&all, it)?;
    let exact = exact.map(|it| entries(&git, &it)).transpose()?.unwrap_or_default();
    let old = head.as_ref().map(|it| entries(&git, it)).transpose()?.unwrap_or_default();
    sound_names(&old)?;
    // At one time it is as its commit has it, and at another one as it is to be.
    let size = |all: &[Entry]| all.iter().map(|it| it.size).sum::<u64>();
    fits(size(&all).max(size(&old)) + size(&exact), vec![], most)?;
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
    let gone = |path: &String| clear(&to.join(path)).or_else(|e| no(NoCode::Failed, e.to_string()));
    out.iter().try_for_each(gone)?;
    // One can lead out through another.
    let more: Vec<_> = all.iter().filter(|it| it.mode == LINK && is_out(to, &it.path)).collect();
    more.iter().try_for_each(|it| gone(&it.path))?;
    out.extend(more.into_iter().map(|it| it.path.clone()));
    lays_exact(&git, &exact, &all, to)?;
    hollows(&it.empty, to)?;
    if it.branch.is_none() {
        fs::remove_dir_all(&dir).or_else(|e| no(NoCode::Failed, e.to_string()))?;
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

/// A repository with the history of that one, which is only read: on the same disk git takes the same files for both, and else
/// it copies them. Nothing leads there from now on, and none of its branches and tags is here.
fn begins_like(git: &Program, known: &Path) -> Result<()> {
    let git = git.clone().with("GIT_ALLOW_PROTOCOL", "file");
    let (from, to) = (known.to_string_lossy(), git.folder.to_string_lossy().into_owned());
    let ask = ["clone", "-q", "--dissociate", "--no-checkout", "--no-tags", "--template=", "--", &from, &to];
    runs(&git, &ask, b"")?;
    git.run(&["remote", "remove", "origin"], b"")?;
    // It stands on none of them, so all can go.
    git.run(&["symbolic-ref", "HEAD", "refs/heads/nova-begins"], b"")?;
    let all = listed(&git, &["for-each-ref", "--format=delete %(refname)%00"])?;
    let all: String = all.iter().map(|it| it.trim()).filter(|it| !it.is_empty()).flat_map(|it| [it, "\n"]).collect();
    git.run(&["update-ref", "--no-deref", "--stdin"], all.as_bytes())?;
    let _ = fs::remove_dir_all(git.folder.join(".git/logs"));
    Ok(())
}

/// What the file has: its last commit, the one below that, and the one with the bytes of some files as they lay.
struct Bound {
    unsaved: String,
    head: Option<String>,
    exact: Option<String>,
}

/// Takes the file in.
fn reads(git: &Program, from: &Path) -> Result<Bound> {
    let out = runs(git, &["bundle", "unbundle", &from.to_string_lossy()], b"")?;
    let out = String::from_utf8_lossy(&out);
    let named = |name: &str| {
        let it = out.lines().filter_map(|it| it.split_once(' ')).find(|it| it.1 == name).map(|it| it.0);
        it.filter(|it| is_id(it)).map(str::to_owned)
    };
    let Some(unsaved) = named(UNSAVED) else { return odd() };
    let all = git.word(&["rev-list", "--parents", "-n", "1", &unsaved])?;
    let head = match all.split(' ').collect::<Vec<_>>()[..] {
        [_] => None,
        [_, head] => Some(head.into()),
        _ => return odd(),
    };
    Ok(Bound { unsaved, head, exact: named(EXACT) })
}

/// What git says of it has whole paths in it, and nobody can do anything with that.
fn in_words(no: No, says: &str) -> No {
    let of_git =
        no.words.contains(['/', '\\', '\n']) || ["fatal", "error", "warning"].iter().any(|it| no.words.starts_with(it));
    if of_git { No { words: says.into(), ..no } } else { no }
}

fn odd<T>() -> Result<T> {
    no(NoCode::Invalid, "This is no folder that Nova packed.")
}

fn in_the_way<T>(why: impl Into<String>) -> Result<T> {
    no(NoCode::Invalid, why)
}

fn fits(bytes: u64, stays: Vec<String>, most: u64) -> Result<Weighs> {
    if bytes > most { too_large(bytes) } else { Ok(Weighs { bytes, stays, along: vec![] }) }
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
    // Whatever is usual on this computer.
    all.push(format!("--object-format={}", if long { "sha256" } else { "sha1" }));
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
    for it in records(&runs(git, &["ls-tree", "-r", "-l", "-z", "--full-tree", tree], b"")?) {
        let one = it.split_once('\t').and_then(|(about, path)| {
            let mut about = about.split_ascii_whitespace();
            let (mode, id) = (about.next()?, about.nth(1)?);
            // Another repository has none.
            let size = about.next()?.parse().unwrap_or(0);
            Some(Entry { mode: mode.into(), id: id.into(), path: path.into(), size })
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

/// The folder of this link with a stroke, and where it leads from there.
fn links(git: &Program, it: &Entry) -> Result<(String, String)> {
    let to = git.run(&["cat-file", "blob", &it.id], b"")?;
    let folder = it.path.rfind('/').map_or("", |at| &it.path[..=at]);
    Ok((folder.into(), String::from_utf8_lossy(&to).replace('\\', "/")))
}

/// The links of these that lead out of their folder or into git's own, by what stands in them. One that goes up again after
/// a name is one of them: that name can be another link, and then nobody knows from where it goes up.
fn leads_out(git: &Program, all: &[Entry]) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for it in all.iter().filter(|it| it.mode == LINK) {
        let to = links(git, it)?.1;
        let mut deep = it.path.matches('/').count();
        let mut named = false;
        let whole = to.starts_with('/') || to.as_bytes().get(1) == Some(&b':');
        let leads = to.split('/').any(|name| match name {
            "" | "." => false,
            ".." => named || deep.checked_sub(1).map(|it| deep = it).is_none(),
            name => {
                named = true;
                is_gits(name)
            }
        });
        if whole || leads {
            out.insert(it.path.clone());
        }
    }
    Ok(out)
}

/// Git takes a folder for a repository by what lies in it, and then does what its settings say. The one that comes is none,
/// and neither is one on the way to where the work is.
fn is_no_repository(all: &[Entry], it: &Packed) -> Result<()> {
    let names: Vec<String> = all.iter().map(|it| &it.path).chain(&it.empty).map(|it| it.to_lowercase()).collect();
    let below = it.below.to_lowercase();
    let folders = below.match_indices('/').map(|it| &below[..it.0]).chain(["", &below]);
    let is = |folder: &str| {
        let has = |name: &str| {
            let whole = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
            names.iter().any(|it| it.strip_prefix(&*whole).is_some_and(|it| it.is_empty() || it.starts_with('/')))
        };
        has("head") && (has("commondir") || has("objects") && has("refs"))
    };
    let mut folders = folders;
    if folders.any(is) { no(NoCode::Forbidden, "It is a repository by its own files.") } else { Ok(()) }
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

/// Folders in which only keys lie.
const OF_KEYS: [&str; 6] = [".ssh", ".aws", ".gnupg", ".azure", ".kube", ".auth"];
/// Where programs keep who is signed in, by the name alone.
const SIGN_INS: [&str; 25] = [
    ".claude.json",
    ".dockercfg",
    ".envrc",
    ".git-credentials",
    ".htpasswd",
    ".my.cnf",
    ".netrc",
    ".npmrc",
    ".pgpass",
    ".pypirc",
    ".s3cfg",
    ".terraformrc",
    ".vault-token",
    ".yarnrc.yml",
    "_netrc",
    "application_default_credentials.json",
    "cookies",
    "cookies.json",
    "cookies.sqlite",
    "cookies.txt",
    "google_accounts.json",
    "kubeconfig",
    "oauth_creds.json",
    "token.json",
    "token.pickle",
];
/// The same where they lie in a folder of a program, which begins with a point. Elsewhere such a file is something else.
const HIDDEN_SIGN_INS: [&str; 7] =
    ["auth.json", "hosts.json", "hosts.yml", "apps.json", "token", "tokens.json", "user-settings.json"];
/// Of these many hold settings and no key.
const OF_BOTH: [&str; 3] = [".envrc", ".npmrc", ".yarnrc.yml"];

/// By its name or its first lines it is a key, has one in it, or says who is signed in to a program.
pub fn is_key(root: &Path, path: &str) -> bool {
    let at = root.join(path);
    if path.to_lowercase().ends_with(".key") {
        // A talk of Keynote ends so, too, and is packed.
        let mut begins = [0; 2];
        let read = fs::File::open(&at).and_then(|mut it| it.read_exact(&mut begins));
        return read.is_err() || begins != *b"PK";
    }
    is_named_as_key(path) || says(&at, |it| it.contains("PRIVATE KEY-----") || it.contains("PRIVATE KEY BLOCK-----"))
}

fn is_named_as_key(path: &str) -> bool {
    let small = path.to_lowercase();
    let (folders, name) = small.rsplit_once('/').unwrap_or(("", &small));
    let has = |folder: &str| format!("/{folders}/").contains(&format!("/{folder}/"));
    if OF_KEYS.iter().any(|it| has(it)) || has(".config/gcloud") || has(".docker") && name == "config.json" {
        return true;
    }
    let hidden = folders.split('/').any(|it| it.starts_with('.'));
    // `auth.json` directly in a project is that of Composer.
    if SIGN_INS.contains(&name)
        || hidden && HIDDEN_SIGN_INS.contains(&name)
        || folders.is_empty() && name == "auth.json"
        || [".env.", ".env-", ".env_", ".dev.vars"].iter().any(|it| name.starts_with(it)) && !is_shown(name)
    {
        return true;
    }
    let (stem, end) = name.rsplit_once('.').unwrap_or((name, ""));
    let of_text = ["", "json", "yml", "yaml", "toml", "ini", "txt", "env", "csv", "properties"].contains(&end);
    // `secrets.prod.yaml` too.
    let first = stem.trim_start_matches('.').split('.').next().unwrap_or_default();
    match end {
        "pem" | "p8" | "p12" | "pfx" | "jks" | "keystore" | "kdbx" | "ppk" | "ovpn" | "tfstate" => true,
        _ if name.contains(".tfstate.") => true,
        "env" => !is_shown(name),
        _ if ["secret", "secrets", "credentials"].contains(&first) => of_text && !is_shown(name),
        "json" => ["service-account", "service_account", "serviceaccount", "client_secret"]
            .iter()
            .any(|it| name.starts_with(it)),
        "" | "txt" if ["_key", "-key"].iter().any(|it| stem.ends_with(it)) => !stem.contains("pub"),
        _ => ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|it| name.starts_with(it)) && end != "pub",
    }
}

/// It only shows what such a file looks like.
fn is_shown(name: &str) -> bool {
    name.split(['.', '-', '_']).any(|it| ["example", "sample", "template", "dist", "defaults"].contains(&it))
}

/// One in a commit: only what says that it holds no key is left out.
fn is_key_in_commit(root: &Path, path: &str) -> bool {
    let (small, at) = (path.to_lowercase(), root.join(path));
    let name = small.rsplit('/').next().unwrap_or(&small);
    if OF_BOTH.contains(&name) {
        let line = |it: &str| {
            let it = it.to_lowercase();
            !it.contains("${") && ["token", "password", "secret", "_auth", "key="].iter().any(|word| it.contains(word))
        };
        return says(&at, |it| it.lines().any(line));
    }
    let public = ["BEGIN CERTIFICATE", "BEGIN PUBLIC KEY", "BEGIN RSA PUBLIC KEY"];
    let is = is_named_as_key(path) || small.ends_with(".key");
    is && !says(&at, |it| public.iter().any(|word| it.contains(word)) && !it.contains("PRIVATE KEY"))
}

/// Whether its first lines are so, whatever it is called.
fn says(at: &Path, so: impl Fn(&str) -> bool) -> bool {
    let mut begins = vec![];
    let read = fs::symlink_metadata(at).is_ok_and(|it| it.is_file())
        && fs::File::open(at).and_then(|it| it.take(4_096).read_to_end(&mut begins)).is_ok();
    read && so(&String::from_utf8_lossy(&begins))
}

/// Each of its lines ends as Windows ends them.
fn only_long(bytes: &[u8]) -> bool {
    let mut before = 0;
    let mut ends = bytes.iter().filter(|it| {
        let short = **it == b'\n' && before != b'\r';
        before = **it;
        short
    });
    ends.next().is_none()
}

/// Keys first, then what lies on top. What the system writes for itself nobody misses.
fn in_order(root: &Path, names: BTreeSet<String>) -> Vec<String> {
    let odd =
        |it: &String| [".DS_Store", "Thumbs.db"].contains(&it.rsplit('/').next().unwrap_or(it)) || it.ends_with(".pyc");
    let mut all: Vec<_> = names.into_iter().filter(|it| !odd(it)).collect();
    all.sort_by_key(|it| (!is_key(root, it), it.matches('/').count()));
    all
}
