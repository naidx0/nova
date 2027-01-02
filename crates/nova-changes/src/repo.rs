//! A folder, and how it looked at one moment.
//!
//! A moment is a tree of git's, made with an index and a store of objects that are Nova's own. The person's index, stash,
//! branches and objects are only read. So a moment costs what changed since the last one, not what is in the folder.

use crate::{
    came,
    copy::is_new,
    git::{Program, Result, Talk, complaint, no},
    here::{Branches, Here, Said},
    index,
    out::{Edits, info},
    patch::{KINDS, OF_FILES},
    settings,
};
use nova_model::{Ms, NoCode, files};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime},
};
use uuid::Uuid;

/// A file larger than this is not copied. It is known by its size and time only.
pub const LARGE: u64 = 32 << 20;
/// The most that one moment copies.
const ALL: u64 = 512 << 20;
/// A folder without git is looked at only up to here: there is no index that would make a second look cheap.
const FILES: usize = 20_000;
/// Git is asked for the old names of so many new files one by one, and above that for its whole list.
const NAMED: usize = 64;
/// From so many on, the first files of a folder without git go into one pack.
const PACKS: usize = 10;
/// A tree in which nothing is, with names of 40 letters and of 64. Git knows both without having them.
const EMPTY: [&str; 2] =
    ["4b825dc642cb6eb9a060e54bf8d69288fbee4904", "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"];
/// So long the git of a turn waits for the next file. On Windows nobody can rename or take away the folder meanwhile.
const STAYS: Duration = Duration::from_secs(10);
pub const LOOK: Duration = Duration::from_secs(60);
/// A helper writes to the project's Nova store. Undo still needs those objects after the copy goes.
pub const OF: &str = "of";

/// How the folder looked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    pub tree: String,
    pub head: Option<String>,
    pub at: Ms,
    /// Files as they lay there, where git keeps them in another form (line ends, filters).
    pub raw: BTreeMap<String, String>,
    /// Files that were too large to copy: their size and time.
    pub large: BTreeMap<String, (u64, i64)>,
    /// Files that could not be read.
    pub locked: BTreeSet<String>,
    /// Files that only a program of the folder's own settings can put in git's form. Nobody said yes to it.
    #[serde(default)]
    pub closed: BTreeSet<String>,
    /// How long git's log of where the folder stood was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<u64>,
    /// The turn that ended so left all as it was, and made commits that lie in another branch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made: bool,
}

/// What tools build or get, and can again. Beside what is known by a mark (`Repo::is_left_over`).
const BUILT: &str = " target node_modules .venv venv dist build .next .turbo .gradle .cache ";

/// Nova's own index of a folder. Another name in each host: a git that the last one had started lives on for a moment, and what
/// it puts in place under its old name can be what this host is just writing.
static INDEX: LazyLock<PathBuf> = LazyLock::new(|| format!("index-{}", std::process::id()).into());

pub struct Repo {
    /// Whether this git is one of the newer ones, for all folders.
    newer: Arc<OnceLock<bool>>,
    pub root: PathBuf,
    /// Nothing when the folder is no repository.
    pub git_dir: Option<PathBuf>,
    /// Nova's own things about it.
    pub own: PathBuf,
    /// Git as the person would run it.
    pub git: Program,
    /// Git with Nova's index and objects. It also sees all objects of the repository.
    pub mine: Program,
    /// It is only asked what is set here, and in a folder without git not before something is written.
    set: Program,
    index: Option<PathBuf>,
    /// What this repository alone says of how files are kept.
    info: PathBuf,
    /// Every file is stored in another form than it has in the folder, perhaps. Asked when it matters for the first time.
    converts: Option<bool>,
    known: Known,
    /// Where turns began that still go on, by their trees: what Nova's index had there of each file that was put into it since.
    since: BTreeMap<String, BTreeMap<String, Option<String>>>,
    /// The last commit and the branch in git's words, as the last look at the folder found them.
    pub stands: Option<(Option<String>, Option<String>)>,
    pub here: Option<Arc<Here>>,
    pub branches: Option<Branches>,
    pub said: Said,
    talk: Option<Talking>,
    sound: Mutex<Option<index::Sound>>,
    /// In a copy: what lies there and git leaves out, and repositories in it. Not what tools built.
    pub apart: Option<Vec<String>>,
}

/// Git, as it writes one file after another.
struct Talking {
    git: Talk,
    /// What it was started with, and what it read since: another git is asked when one of these is another.
    set: Option<Arc<settings::Known>>,
    ways: HashMap<PathBuf, Option<Vec<u8>>>,
}

/// What belongs to Nova's index as it is now.
#[derive(Default)]
struct Known {
    /// The person's index that it was made from.
    from: Option<(SystemTime, u64)>,
    raw: BTreeMap<String, String>,
    large: BTreeMap<String, (u64, i64)>,
    /// The tree of it, as long as nothing was put into it since.
    tree: Option<String>,
}

pub fn now() -> Ms {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}

/// Size and time: a file that has both as before is taken to be the same.
fn stamp(about: &Metadata) -> (u64, i64) {
    let time = about.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
    (about.len(), time.map_or(0, |d| d.as_nanos() as i64))
}

/// Git writes paths as bytes; here they are words. A path that is not is not handled, and said to be so.
fn words(path: &[u8]) -> Option<&str> {
    std::str::from_utf8(path).ok()
}

/// Every record that ends with a zero.
fn records(out: &[u8]) -> impl Iterator<Item = &[u8]> {
    out.split(|b| *b == 0).filter(|r| !r.is_empty())
}

impl Repo {
    /// Where Nova keeps its own things about the repository with this top folder.
    pub fn own(root: &Path, home: &Path) -> PathBuf {
        home.join(Uuid::new_v5(&Uuid::NAMESPACE_URL, root.to_string_lossy().as_bytes()).to_string())
    }

    pub fn open(folder: &Path, git: &Path, home: &Path, newer: Arc<OnceLock<bool>>) -> Result<Self> {
        let finds = || {
            let plain = Program::new(git.into(), folder).reads_none();
            let ask = "rev-parse --path-format=absolute --show-toplevel --absolute-git-dir --git-path objects --git-path index";
            let ask: Vec<&str> = ask.split(' ').collect();
            let said = plain.say(&ask, b"", LOOK)?;
            let answer = String::from_utf8_lossy(&said.out).into_owned();
            let mut lines = answer.lines().map(PathBuf::from);
            match (lines.next(), lines.next(), lines.next(), lines.next()) {
                (Some(root), Some(git_dir), objects, index @ Some(_)) if said.status.success() => {
                    Ok((root, Some(git_dir), objects, index))
                }
                _ if said.err.contains("not a git repository") => Ok((folder.to_path_buf(), None, None, None)),
                _ => no(NoCode::Failed, complaint(&said.err)),
            }
        };
        let (root, git_dir, objects, index) =
            if is_in_none(folder) { (folder.to_path_buf(), None, None, None) } else { finds()? };
        let root = files::real(&root).unwrap_or(root);
        // Beside the objects, also for a second checkout.
        let settings = objects.as_ref().and_then(|it| it.parent()).map(|it| it.join("config"));
        let own = Self::own(&root, home);
        let info =
            settings.as_ref().map_or_else(|| own.join("git"), |it| it.with_file_name("")).join("info/attributes");
        let project = fs::read_to_string(own.join(OF)).ok();
        let store = project.as_ref().map_or_else(|| own.join("objects"), PathBuf::from);
        let made = fs::create_dir_all(store.join("info")).and_then(|()| {
            fs::write(own.join(KINDS), OF_FILES)?;
            #[cfg(unix)]
            fs::set_permissions(&own, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            if let Some(objects) = objects.filter(|_| project.is_none()) {
                fs::write(store.join("info/alternates"), format!("{}\n", objects.display()))?;
            }
            Ok(())
        });
        if let Err(e) = made {
            return no(NoCode::Failed, format!("Nova can't record changes in {}: {e}", own.display()));
        }
        let mut git = Program::new(git.into(), &root).with("GIT_LITERAL_PATHSPECS", "1");
        if let (Some(dir), Some(settings)) = (&git_dir, settings) {
            git = git.closes(dir, settings);
            // Here, and not in the first turn. After this only when they change.
            git.closed()?;
        }
        let mut mine = git
            .clone()
            .with("GIT_OBJECT_DIRECTORY", &store)
            .with("GIT_INDEX_FILE", own.join(INDEX.as_path()))
            .with("GIT_OPTIONAL_LOCKS", "1");
        for setting in
            ["core.longpaths=true", "core.ignorecase=false", "core.looseCompression=1", "core.quotePath=true"]
        {
            mine.first.extend(["-c".to_owned(), setting.to_owned()]);
        }
        let mut set = git.clone();
        if git_dir.is_none() {
            let dir = own.join("git");
            if !dir.join("HEAD").is_file() {
                let makes = Program::new(mine.path.clone(), &own).reads_none();
                // Nothing of a template: git's own are sixteen files, and a person's can have a list of what git leaves out.
                makes.run(&["init", "--quiet", "--bare", "--template=", "git"], b"")?;
            }
            set = mine.clone().closes(&dir, dir.join("config"));
            mine = mine.with("GIT_DIR", &dir).with("GIT_WORK_TREE", &root);
            #[cfg(windows)]
            {
                mine = mine.filters_as(&set);
            }
        }
        // What it knew died with the last host.
        for old in fs::read_dir(&own)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|it| it.file_name().to_string_lossy().starts_with("index"))
        {
            let _ = fs::remove_file(old.path());
        }
        let apart = project.map(|_| vec![]);
        Ok(Self {
            newer,
            root,
            git_dir,
            own,
            git,
            mine,
            set,
            index,
            info,
            converts: None,
            known: Known::default(),
            since: BTreeMap::new(),
            stands: None,
            here: None,
            branches: None,
            said: Said::default(),
            talk: None,
            sound: Mutex::default(),
            apart,
        })
    }

    pub fn head(&self) -> Option<String> {
        self.git_dir.as_ref()?;
        self.git.word(&["rev-parse", "--verify", "--quiet", "HEAD"]).ok().filter(|h| !h.is_empty())
    }

    /// The tree in which nothing is, by a name as long as this one.
    pub fn empty(like: &str) -> String {
        EMPTY[usize::from(like.len() == 64)].to_owned()
    }

    /// The same in the names of a git folder that Nova made.
    fn empty_of_own(&self) -> String {
        let long = fs::read_to_string(self.own.join("git/config")).is_ok_and(|it| it.contains("sha256"));
        EMPTY[usize::from(long)].to_owned()
    }

    /// What all checkouts of this repository have together.
    pub fn common(&self) -> PathBuf {
        self.info.parent().and_then(Path::parent).unwrap_or(&self.own).to_owned()
    }

    /// Where a path of git's lies.
    pub fn place(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    /// Something that a person has begun and not finished: only they can.
    pub fn unfinished(&self) -> Option<&'static str> {
        let dir = self.git_dir.as_ref()?;
        let begun = [
            ("MERGE_HEAD", "merge"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
        ];
        begun.iter().find(|(name, _)| dir.join(name).exists()).map(|(_, what)| *what)
    }

    /// The person's index as a start: git sees at once which files are as they were. The copy must be as old as the
    /// first, or a change made in the same moment would be missed.
    pub fn copy_index(&self, to: &Path) -> std::io::Result<Option<(SystemTime, u64)>> {
        let Some(index) = &self.index else { return Ok(None) };
        let mut from = match File::open(index) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let about = from.metadata()?;
        let mut all = Vec::with_capacity(about.len() as usize);
        from.read_to_end(&mut all)?;
        let mut copy = File::create(to)?;
        copy.write_all(&all)?;
        copy.set_modified(about.modified()?)?;
        Ok(Some((about.modified()?, about.len())))
    }

    /// Looks at the whole folder.
    pub fn moment(&mut self) -> Result<Moment> {
        let mine = self.own.join(INDEX.as_path());
        let seen =
            self.index.as_ref().and_then(|i| fs::metadata(i).ok()).and_then(|m| Some((m.modified().ok()?, m.len())));
        // One that was never there is as good as an empty one.
        let mut lost = !mine.is_file() && !self.known.tree.as_deref().is_some_and(|it| EMPTY.contains(&it));
        if !mine.is_file() {
            self.known.tree = None;
        }
        if self.git_dir.is_none() {
            small_enough(&self.root)?;
        } else if !mine.is_file() || seen != self.known.from {
            let _ = fs::remove_file(&mine);
            let from =
                self.copy_index(&mine).or_else(|e| no(NoCode::Failed, format!("Couldn't read Git's index: {e}")))?;
            lost |= from.is_some() || self.known.from.is_some();
            self.known = Known { from, ..Known::default() };
        }
        if lost {
            // Git knows what was there.
            self.since.clear();
        }
        let log = came::long(self);
        let (head, mut changed, apart) = self.status()?;
        let closed = self.closed(&changed)?;
        changed.retain(|it| !closed.contains(it));
        self.apart = self.apart.is_some().then_some(apart);
        // Nova's index never has them, so each look finds all of them again.
        self.known.large.clear();
        let mut locked = BTreeSet::new();
        let (mut take, mut budget) = (vec![], ALL);
        for path in changed {
            let about = match fs::symlink_metadata(self.place(&path)) {
                Ok(about) => Some(about),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    locked.insert(path);
                    continue;
                }
                // It is gone, and the index is told so.
                Err(_) => None,
            };
            self.known.raw.remove(&path);
            let size = about.as_ref().filter(|m| m.is_file()).map_or(0, Metadata::len);
            if let Some(about) = about.filter(|_| size > LARGE || size > budget) {
                self.known.large.insert(path, stamp(&about));
            } else {
                budget -= size;
                take.push(path);
            }
        }
        if !take.is_empty() {
            self.known.tree = None;
            self.goes(&take);
            self.take(&mut take, &mut locked)?;
            self.keep_raw(&take)?;
        }
        let tree = match self.known.tree.take() {
            Some(tree) => tree,
            // Nothing lies there, and git knows that without a question.
            None if self.git_dir.is_none() && !mine.is_file() => self.empty_of_own(),
            None => self.mine.word(&["write-tree", "--missing-ok"])?,
        };
        self.known.tree = Some(tree.clone());
        let Known { raw, large, .. } = &self.known;
        Ok(Moment { tree, head, at: now(), raw: raw.clone(), large: large.clone(), locked, closed, log, made: false })
    }

    /// The names of all that Nova's index of this folder has, and of what goes with it. No book names these yet.
    pub fn holds(&self) -> Result<Vec<String>> {
        let mut all: Vec<String> = self.known.raw.values().chain(&self.known.tree).cloned().collect();
        if self.own.join(INDEX.as_path()).is_file() {
            // The index remembers the trees of folders in which nothing changed. The next one takes them from there, and git does
            // not write them again.
            all.push(self.mine.word(&["write-tree", "--missing-ok"])?);
            let out = self.mine.run(&["ls-files", "--stage", "-z"], b"")?;
            // Before the path, which may be no words.
            all.extend(
                records(&out)
                    .filter_map(|it| Some(words(it.split(|b| *b == b'\t').next()?)?.split(' ').nth(1)?.into())),
            );
        }
        Ok(all)
    }

    /// Those of them that need a program of the folder's own. Without it git takes them for something else, and a commit would
    /// have in it what was to stay out: a secret as it can be read.
    fn closed(&self, paths: &[String]) -> Result<BTreeSet<String>> {
        let filters = self.git.closed()?;
        if filters.is_empty() || paths.is_empty() {
            return Ok(BTreeSet::new());
        }
        let ask: String = paths.iter().flat_map(|p| [p, "\0"]).collect();
        let out = self.mine.run(&["check-attr", "-z", "--stdin", "filter"], ask.as_bytes())?;
        let all: Vec<&str> = out.split(|b| *b == 0).filter_map(words).collect();
        let of = all.as_chunks::<3>().0.iter().filter(|it| filters.contains(it[2]));
        Ok(of.map(|it| it[0].to_owned()).collect())
    }

    /// Brings the whole folder from its last moment to this tree. The next moment begins anew.
    pub fn turns(&self, tree: &str) -> Result<()> {
        self.mine.run(&["read-tree", "--reset", "-u", tree], b"")?;
        fs::remove_file(self.own.join(INDEX.as_path()))
            .or_else(|e| no(NoCode::Failed, format!("Couldn't update Nova's index: {e}")))
    }

    /// The same from the one tree to the other. False: a part of it can be written, and `turns` to the first one brings the
    /// files back that both have.
    pub fn lays(&self, old: &str, new: &str) -> Result<bool> {
        // Git looks at all of it before it writes the first file.
        let said = self.mine.say(&["read-tree", "-m", "-u", old, new], b"", Duration::from_secs(1_800))?;
        // Else it still says how all of it was, for the way back.
        if said.status.success() {
            let _ = fs::remove_file(self.own.join(INDEX.as_path()));
        }
        Ok(said.status.success())
    }

    /// The last commit, the files that are not as Nova's index has them or that it does not have, and what is `apart`.
    fn status(&mut self) -> Result<(Option<String>, Vec<String>, Vec<String>)> {
        let ask = "status --porcelain=v2 --branch --no-ahead-behind -z --untracked-files=all --no-renames --ignore-submodules=dirty";
        let ask = ask.split(' ').chain(self.apart.is_some().then_some("--ignored=matching"));
        // It compares no file while Nova's index has none.
        let empty = !self.own.join(INDEX.as_path()).is_file();
        let mine = if empty { &self.mine.clone().reads_none() } else { &self.mine };
        let said = mine.say(&ask.collect::<Vec<_>>(), b"", LOOK)?;
        if !said.status.success() {
            return no(NoCode::Failed, complaint(&said.err));
        }
        let (mut kept, mut apart, mut fresh) = (HashMap::new(), vec![], vec![]);
        let mut path = |record: &[u8]| {
            let parts = match record.first()? {
                b'1' if record.get(3) != Some(&b'.') => 8,
                b'u' => 10,
                b'?' | b'!' => 1,
                _ => return None,
            };
            let path = words(record.splitn(parts + 1, |b| *b == b' ').nth(parts)?)?;
            // One that ends so is another repository inside of this one.
            if record[0] == b'!' || path.ends_with('/') {
                let built =
                    path.split('/').any(|it| BUILT.contains(&format!(" {it} "))) || self.is_left_over(path, &mut kept);
                apart.extend((parts == 1 && !built).then(|| path.to_owned()));
                return None;
            }
            if parts == 1 {
                if self.is_left_over(path, &mut kept) {
                    return None;
                }
                fresh.push(path.to_owned());
            }
            Some(path.to_owned())
        };
        let head = records(&said.out).find_map(|r| words(r.strip_prefix(b"# branch.oid ")?));
        let head = head.filter(|h| self.git_dir.is_some() && !h.starts_with('(')).map(str::to_owned);
        let word = records(&said.out).find_map(|r| words(r.strip_prefix(b"# branch.head ")?));
        let mut changed: Vec<_> = records(&said.out).filter_map(&mut path).collect();
        (self.here, self.stands) = (None, Some((head.clone(), word.map(str::to_owned))));
        // On a case-insensitive volume git reports the new spelling but can still open the old one.
        if !fresh.is_empty() {
            let mut names = HashMap::<_, Vec<&str>>::new();
            for new in &fresh {
                names.entry(new.to_ascii_lowercase()).or_default().push(new);
            }
            let index = self.spelled(&fresh, |old| names.contains_key(&old.to_ascii_lowercase()))?;
            let gone = |old: &&str| {
                names.get(&old.to_ascii_lowercase()).into_iter().flatten().any(|new| {
                    *new != *old
                        && !self.place(old).is_symlink()
                        && files::real(self.place(old))
                            .is_ok_and(|it| files::bare(&it) == files::bare(&self.place(new)))
                })
            };
            let gone: BTreeSet<_> = records(&index).filter_map(words).filter(gone).collect();
            if !gone.is_empty() {
                let gone: Vec<_> = gone.into_iter().map(str::to_owned).collect();
                self.goes(&gone);
                let paths: String = gone.iter().flat_map(|p| [p, "\0"]).collect();
                self.mine.run(&["update-index", "--force-remove", "-z", "--stdin"], paths.as_bytes())?;
                changed.retain(|p| !gone.contains(p));
            }
        }
        Ok((head, changed, apart))
    }

    /// The names in Nova's index that are one of these in other capitals, perhaps.
    fn spelled(&self, fresh: &[String], is: impl Fn(&str) -> bool) -> Result<Vec<u8>> {
        let mut found = vec![];
        let read = self.each(|it| {
            if words(it.path).is_some_and(&is) {
                found.extend_from_slice(it.path);
                found.push(0);
            }
        });
        if read.is_some() {
            return Ok(found);
        }
        let mut ask = ["--no-literal-pathspecs", "ls-files", "-z", "--"].map(String::from).to_vec();
        // Here git looks past capitals only in letters of ASCII. So does `is`: few and many get the same answer.
        if fresh.len() <= NAMED {
            ask.extend(fresh.iter().map(|p| format!(":(icase,literal){p}")));
        }
        self.mine.run(&ask, b"")
    }

    /// Every file of Nova's index, read without git. None: git has to say it.
    fn each(&self, one: impl FnMut(index::Entry)) -> Option<()> {
        index::each(&self.own.join(INDEX.as_path()), &self.sound, one)
    }

    /// A turn begins, and all lies there as in this tree.
    pub fn begins(&mut self, tree: &str) {
        self.since.entry(tree.to_owned()).or_default();
    }

    /// No turn goes on that began with another tree than these.
    pub fn goes_on(&mut self, any: impl Fn(&String) -> bool) {
        self.since.retain(|tree, _| any(tree));
    }

    /// Every file that Nova's index got anew since a turn began with this tree. None: nobody noted it.
    pub fn changed_since(&self, tree: &str) -> Option<impl Iterator<Item = &str>> {
        Some(self.since.get(tree)?.keys().map(String::as_str))
    }

    /// These are about to become others in Nova's index. A turn that goes on may still ask what they were.
    fn goes(&mut self, paths: &[String]) {
        if self.since.is_empty() || paths.is_empty() {
            return;
        }
        let mut was: HashMap<&[u8], Option<String>> = paths.iter().map(|it| (it.as_bytes(), None)).collect();
        if self.each(|it| was.get_mut(it.path).into_iter().for_each(|id| *id = Some(it.id()))).is_none() {
            self.since.clear();
            return;
        }
        for noted in self.since.values_mut() {
            for path in paths {
                noted.entry(path.clone()).or_insert_with(|| was[path.as_bytes()].clone());
            }
        }
    }

    /// Something that a tool made for itself, in a file that is in no commit. Many tools leave a mark in the folder where
    /// they do so. `kept` is what is known of folders already.
    fn is_left_over(&self, path: &str, kept: &mut HashMap<String, bool>) -> bool {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        if [".DS_Store", "Thumbs.db"].contains(&name) || name.ends_with(".pyc") {
            return true;
        }
        let ends = folder.match_indices('/').map(|(at, _)| at).chain((!folder.is_empty()).then_some(folder.len()));
        ends.map(|end| &folder[..end]).any(|folder| {
            let name = folder.rsplit('/').next().unwrap_or(folder);
            let tagged = || self.place(folder).join("CACHEDIR.TAG").is_file();
            *kept
                .entry(folder.to_owned())
                .or_insert_with(|| ["node_modules", "__pycache__"].contains(&name) || tagged())
        })
    }

    /// Brings Nova's index up to date for these.
    fn take(&mut self, paths: &mut Vec<String>, locked: &mut BTreeSet<String>) -> Result<()> {
        // Windows needs a millisecond to make a file, and git makes one of each that it writes. So the first ones of a folder without
        // git go into one pack. Only the first: on that way git does not make young again what it finds there, and then the clearing
        // could take away what a turn needs (`clear.rs`).
        let first = self.git_dir.is_none() && paths.len() >= PACKS && self.has_nothing();
        // Before git reads the first file, so that it is known what it starts for one. Both are asked at once: each takes a while.
        let (git, newer) = (self.mine.path.clone(), self.newer.clone());
        let (converts, packs) = thread::scope(|all| {
            let new = first.then(|| all.spawn(move || is_new(&git, &newer)));
            (self.converts(), new.is_some_and(|it| it.join().unwrap_or(false)))
        });
        let converts = converts?;
        let take = |paths: &[String], how: &[&str]| {
            let more = ["-c", "pack.compression=1", "update-index", "-z", "--add", "--remove", "--replace", "--stdin"];
            let paths: Vec<u8> = paths.iter().flat_map(|p| [p.as_bytes(), b"\0"]).flatten().copied().collect();
            self.mine.run(&[how, &more].concat(), &paths)
        };
        // Stream large files into a pack in one pass. Keep Git's normal threshold for diffs.
        let usual = ["-c", "core.bigFileThreshold=8m"];
        // What git turns into another form goes into none, and with `core.autocrlf` it says so of every text.
        let all = ["-c", "core.bigFileThreshold=1", "-c", "core.autocrlf=false"];
        let mut rest = None;
        if packs {
            // An attribute can say that a file is a text whatever is in it: one with letters of two bytes, say.
            let says = converts && self.says_how(&paths.iter().map(String::as_str).collect::<Vec<_>>())?;
            let (stay, others): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|it| self.stays(it, converts, says));
            if stay.len() >= PACKS && take(&stay, &all).is_ok() {
                rest = Some(others);
            }
        }
        let left = rest.as_ref().unwrap_or(paths);
        if left.is_empty() || take(left, &usual).is_ok() {
            return Ok(());
        }
        // One that another program holds would keep all others out.
        paths.retain(|path| {
            let place = self.place(path);
            let held = fs::symlink_metadata(&place).is_ok_and(|m| m.is_file()) && File::open(&place).is_err();
            if held {
                locked.insert(path.clone());
            }
            !held
        });
        take(paths, &usual).map(drop)
    }

    /// Nova has written nothing of this folder yet.
    fn has_nothing(&self) -> bool {
        fs::read_dir(self.own.join("objects")).is_ok_and(|all| all.flatten().all(|it| it.file_name() == "info"))
    }

    /// Git can read this file and keeps it as it lies there. With `core.autocrlf` (`converts`) that is one in which the sign is not
    /// that git looks for, and one that is no text as long as no attribute `says` more.
    fn stays(&self, path: &str, converts: bool, says: bool) -> bool {
        let place = self.place(path);
        let Ok(about) = fs::symlink_metadata(&place) else { return false };
        if !about.is_file() || !converts {
            return about.is_file() && File::open(place).is_ok();
        }
        about.len() <= 8 << 20 && fs::read(place).is_ok_and(|it| !it.contains(&b'\r') || !says && it.contains(&0))
    }

    pub fn set_to(&self, name: &str) -> Result<Option<String>> {
        Ok(self.set.settings()?.and_then(|it| it.get(name).map(|it| it.trim().to_owned())))
    }

    pub fn converts(&mut self) -> Result<bool> {
        if let Some(known) = self.converts {
            return Ok(known);
        }
        let set = self.set.settings()?;
        let word = set.as_ref().and_then(|it| it.get("core.autocrlf")).unwrap_or_default();
        Ok(*self.converts.insert(matches!(word.trim(), "true" | "input")))
    }

    /// Keeps files as they lie there, when git's own copy of them is another.
    fn keep_raw(&mut self, paths: &[String]) -> Result<()> {
        let file = |p: &&str| fs::symlink_metadata(self.place(p)).is_ok_and(|m| m.is_file());
        let mut files: Vec<&str> =
            paths.iter().map(String::as_str).filter(|p| !p.contains(['\n', '\r']) && file(p)).collect();
        if files.is_empty() {
            return Ok(());
        }
        let converts = self.converts()?;
        if !converts && !self.says_how(&files)? {
            return Ok(());
        }
        // Most lie there just as git has them, and git need not write them again.
        let mut ids: HashMap<&[u8], Option<String>> = files.iter().map(|it| (it.as_bytes(), None)).collect();
        if self.each(|it| ids.get_mut(it.path).into_iter().for_each(|id| *id = Some(it.id()))).is_some() {
            files.retain(|path| {
                let id = ids.remove(path.as_bytes()).flatten();
                let same = id.filter(|id| {
                    fs::read(self.place(path)).is_ok_and(|bytes| index::name(&bytes, id.len() == 64) == *id)
                });
                let Some(id) = same else { return true };
                self.known.raw.insert((*path).to_owned(), id);
                false
            });
        }
        if files.is_empty() {
            return Ok(());
        }
        if !converts {
            let ask =
                ["check-attr", "-z", "--stdin", "text", "eol", "crlf", "filter", "ident", "working-tree-encoding"];
            let out = self.mine.run(&ask, files.iter().flat_map(|p| [p, "\0"]).collect::<String>().as_bytes())?;
            let all: Vec<&[u8]> = out.split(|b| *b == 0).collect();
            let set: BTreeSet<&[u8]> = all
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|c| !matches!(c[2], b"unspecified" | b"unset"))
                .map(|c| c[0])
                .collect();
            files.retain(|p| set.contains(p.as_bytes()));
        }
        if files.is_empty() {
            return Ok(());
        }
        let list = files.iter().flat_map(|p| [p, "\n"]).collect::<String>();
        // A file that went away in between spoils only this second copy.
        if let Ok(out) = self.mine.run(&["hash-object", "-w", "--no-filters", "--stdin-paths"], list.as_bytes()) {
            let ids = String::from_utf8_lossy(&out).lines().map(str::to_owned).collect::<Vec<_>>();
            self.known.raw.extend(files.iter().map(|p| (*p).to_owned()).zip(ids));
        }
        Ok(())
    }

    /// Many objects at once.
    pub fn objects<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut found = BTreeMap::new();
        let ask: String = ids.collect::<BTreeSet<_>>().into_iter().flat_map(|id| [id, "\n"]).collect();
        if ask.is_empty() {
            return Ok(found);
        }
        let out = self.mine.run(&["cat-file", "--batch"], ask.as_bytes())?;
        let mut rest = &out[..];
        while let Some(end) = rest.iter().position(|b| *b == b'\n') {
            let head = String::from_utf8_lossy(&rest[..end]).into_owned();
            rest = &rest[end + 1..];
            let mut parts = head.split(' ');
            let (Some(id), Some(_), Some(size)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Some(size) = size.parse::<usize>().ok().filter(|s| *s < rest.len()) else { continue };
            found.insert(id.to_owned(), rest[..size].to_vec());
            rest = &rest[size + 1..];
        }
        Ok(found)
    }

    /// How large each of these is. One that is not there is not in it.
    pub fn sizes<'a>(&self, ids: impl Iterator<Item = &'a str>) -> HashMap<String, u64> {
        let ask: String = ids.collect::<BTreeSet<_>>().into_iter().flat_map(|id| [id, "\n"]).collect();
        if ask.is_empty() {
            return HashMap::new();
        }
        let out = self.mine.run(&["cat-file", "--batch-check"], ask.as_bytes()).unwrap_or_default();
        let one = |line: &str| {
            let mut parts = line.split(' ');
            Some((parts.next()?.to_owned(), parts.nth(1)?.parse().ok()?))
        };
        String::from_utf8_lossy(&out).lines().filter_map(one).collect()
    }

    /// What was at a path when a turn began with this tree.
    pub fn was(&self, tree: &str, path: &str) -> Option<String> {
        let Some(noted) = self.since.get(tree) else { return self.in_tree(tree, path) };
        if let Some(Some(id)) = noted.get(path) {
            return Some(id.clone());
        }
        let (mut found, mut folder) = (None, false);
        let below = format!("{path}/");
        let read = self.each(|it| {
            if it.path == path.as_bytes() {
                found = Some(it.id());
            }
            folder |= it.path.starts_with(below.as_bytes());
        });
        folder |= noted.keys().any(|it| it.starts_with(&below));
        // What a folder is called stands in no index.
        if read.is_none() || folder { self.in_tree(tree, path) } else { found.filter(|_| !noted.contains_key(path)) }
    }

    /// This tree with other files at these paths. `name`: of the index that is made for it.
    pub fn with(&self, tree: &str, changes: &Edits, name: &str) -> Result<String> {
        let index = self.own.join(name);
        let _ = fs::remove_file(&index);
        let git = self.mine.clone().with("GIT_INDEX_FILE", &index);
        let made = git
            .run(&["read-tree", tree], b"")
            .and_then(|_| git.run(&["update-index", "--add", "--replace", "-z", "--index-info"], &info(changes)))
            .and_then(|_| git.word(&["write-tree", "--missing-ok"]));
        let _ = fs::remove_file(&index);
        made
    }

    /// The object at a path of a tree.
    pub fn in_tree(&self, tree: &str, path: &str) -> Option<String> {
        let ask = ["rev-parse", "--verify", "--quiet", &format!("{tree}:{path}")];
        self.mine.word(&ask).ok().filter(|id| !id.is_empty())
    }

    pub fn object(&self, id: &str) -> Result<Vec<u8>> {
        self.mine.run(&["cat-file", "blob", id], b"")
    }

    /// An object in the form that it would have in the folder.
    pub fn as_file(&self, id: &str, path: &str) -> Result<Vec<u8>> {
        self.mine.run(&["cat-file", "--filters", &format!("--path={path}"), id], b"")
    }

    /// Keeps these bytes in Nova's own store.
    pub fn keep(&self, bytes: &[u8]) -> Result<String> {
        self.mine.name(&["hash-object", "-w", "--no-filters", "--stdin"], bytes)
    }

    /// Many of them at once, in their order.
    pub fn keeps<'a>(&self, all: impl Iterator<Item = &'a [u8]>) -> Result<Vec<String>> {
        let folder = self.own.join("keeps");
        let write = || -> std::io::Result<String> {
            fs::create_dir_all(&folder)?;
            let one = |(n, bytes)| {
                fs::write(folder.join(format!("{n}")), bytes)
                    .map(|()| format!("{}\n", folder.join(format!("{n}")).display()))
            };
            (0..).zip(all).map(one).collect()
        };
        let ask = write().or_else(|e| no(NoCode::Failed, format!("Couldn't write to Nova's folder: {e}")))?;
        let out = if ask.is_empty() {
            vec![]
        } else {
            self.mine.run(&["hash-object", "-w", "--no-filters", "--stdin-paths"], ask.as_bytes())?
        };
        let _ = fs::remove_dir_all(folder);
        Ok(String::from_utf8_lossy(&out).lines().map(str::to_owned).collect())
    }

    /// The name git would give a file with these bytes at this path.
    pub fn name(&self, path: &str, bytes: &[u8]) -> Result<String> {
        self.mine.name(&["hash-object", &format!("--path={path}"), "--stdin"], bytes)
    }

    /// Whether something here says of one of these how git keeps it.
    fn says_how(&self, paths: &[&str]) -> Result<bool> {
        let set = self.set.settings()?;
        let mut all = BTreeSet::new();
        for path in paths {
            let Some(ways) = self.ways(path, set.as_deref()) else { return Ok(true) };
            all.extend(ways);
        }
        // One that lies in no folder any more counts from Nova's index.
        let mut only = false;
        let read = self.each(|it| {
            only |= it.path.ends_with(b".gitattributes") && words(it.path).is_none_or(|it| !self.place(it).exists());
        });
        let says = |it: &PathBuf| way(&self.root, it).is_none_or(|it| it.is_some_and(|it| says_how(&it)));
        Ok(only || read.is_none() || all.iter().any(says))
    }

    /// What `version` says, from one git for all files of a turn. None: it cannot say it.
    fn talks(&mut self, path: &str) -> Option<String> {
        if !in_line(path) {
            return None;
        }
        let set = self.set.settings().ok()?;
        let ways: Option<Vec<_>> =
            self.ways(path, set.as_deref())?.into_iter().map(|it| Some((way(&self.root, &it)?, it))).collect();
        let ways = ways?;
        let same = |it: &Talking| {
            !it.git.over()
                && it.set.as_ref().map(Arc::as_ptr) == set.as_ref().map(Arc::as_ptr)
                && ways.iter().all(|(is, at)| it.ways.get(at).is_none_or(|was| was == is))
        };
        if !self.talk.as_ref().is_some_and(same) {
            self.talk = None;
            let git = Talk::begins(&self.mine, &["hash-object", "-w", "--stdin-paths"], STAYS).ok()?;
            self.talk = Some(Talking { git, set, ways: HashMap::new() });
        }
        let talk = self.talk.as_mut()?;
        talk.ways.extend(ways.into_iter().map(|(is, at)| (at, is)));
        let id = talk.git.ask(path);
        if id.is_none() {
            self.talk = None;
        }
        id
    }

    /// The git of a turn is over when this returns.
    pub fn hushes(&mut self) {
        self.talk = None;
    }

    /// Every file that can say how git keeps this one. None: only git knows them all.
    fn ways(&self, path: &str, set: Option<&settings::Known>) -> Option<Vec<PathBuf>> {
        let mut all = set?.attributes(&self.root)?;
        all.push(self.info.clone());
        let folders = path.match_indices('/').map(|(at, _)| &path[..at]).chain([""]);
        all.extend(folders.map(|it| self.place(it).join(".gitattributes")));
        Some(all)
    }

    /// One file as it is now, in git's form. Nothing when it is not there or too large.
    pub fn version(&mut self, path: &str) -> Option<String> {
        let place = self.place(path);
        let about = fs::symlink_metadata(&place).ok().filter(|m| m.is_file() && m.len() <= LARGE)?;
        // One that is just being written, or cannot be read, is looked at again below.
        let nothing = [index::name(b"", false), index::name(b"", true)];
        if File::open(&place).is_ok()
            && let Some(id) = self.talks(path).filter(|id| about.len() == 0 || !nothing.contains(id))
        {
            return Some(id);
        }
        let bytes = fs::read(&place).ok().filter(|b| b.len() as u64 >= about.len().min(1))?;
        self.mine.name(&["hash-object", "-w", &format!("--path={path}"), "--stdin"], &bytes).ok()
    }
}

/// Git finds no repository from here: it goes up from folder to folder, by the one name or by the other, and none has a `.git` or is
/// one itself. So nobody has to ask it.
fn is_in_none(folder: &Path) -> bool {
    let none = |it: &Path| it.ancestors().all(|it| !files::has_git(it) && !it.join("HEAD").exists());
    none(folder) && files::real(folder).is_ok_and(|it| none(&it))
}

/// What stands in a file of attributes, or that there is none. None: it is no plain small file. A folder can come from anywhere, and
/// what lies there, or behind a link of it, may have no end. Git has a time to be done in.
fn way(root: &Path, file: &Path) -> Option<Option<Vec<u8>>> {
    let about = if file.starts_with(root) { fs::symlink_metadata(file) } else { fs::metadata(file) };
    match about {
        Err(_) => Some(None),
        Ok(about) => (about.is_file() && about.len() <= 1 << 20).then(|| fs::read(file).ok()),
    }
}

/// Whether this file of attributes can make git keep another form of a file than the one that lies there.
fn says_how(attributes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(attributes);
    ["text", "eol", "crlf", "filter", "ident", "encoding"].iter().any(|it| text.contains(it))
}

/// Whether git takes this name as it stands in a line.
fn in_line(path: &str) -> bool {
    !path.contains(['\n', '\r']) && !path.starts_with('"')
}

fn small_enough(folder: &Path) -> Result<()> {
    let (mut left, mut count, mut size) = (vec![folder.to_path_buf()], 0, 0);
    while let Some(next) = left.pop() {
        for entry in fs::read_dir(next).into_iter().flatten().flatten() {
            let Ok(about) = entry.metadata() else { continue };
            if about.is_dir() {
                left.push(entry.path());
            }
            (count, size) = (count + 1, size + about.len());
            if count > FILES || size > ALL {
                let words = "This folder isn't a Git repository, and it's too large to track without one.";
                return no(NoCode::Invalid, words);
            }
        }
    }
    Ok(())
}
