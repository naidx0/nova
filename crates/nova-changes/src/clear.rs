//! What no turn, no step back and no copy of a project needs any more goes from Nova's own store.
//!
//! Each state of each file that changed is an object there, and nobody took one away. What is still needed is all that a book
//! names, whatever for, with all that lies below it. The person's own repository is only read.

use crate::{
    BROKEN, Book, Shelf, State,
    git::{Program, Result, no},
    repo::OF,
};
use nova_model::{NO_GIT, NoCode};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, TryLockError},
    time::{Duration, SystemTime},
};

/// What was written or found again since then stays. Git makes an object as young as now when it would write it once more, so what
/// somebody begins to need while this goes on is never old.
const YOUNG: Duration = Duration::from_secs(14 * 24 * 3_600);

/// Of a pack its list says when it was written, and the list has to be as old as a single object. The pack itself is made young with
/// the first of its objects that git finds again, and that is at each start of Nova. So it is asked only whether that was just now.
const FOUND: Duration = Duration::from_secs(3_600);

/// From so much on git writes a file straight into a pack, as `Repo::take` tells it. What it finds on that way it leaves as old as it is.
const STRAIGHT: u64 = 8 << 20;

/// One object, or a pack with many.
struct Old {
    file: PathBuf,
    names: Vec<String>,
    /// It stays when somebody found it again since then.
    until: SystemTime,
}

impl Shelf {
    /// Gives how many bytes went. It stops as soon as somebody works: `rests` is asked before each step. A project of which
    /// anything cannot be read, or that somebody looks into at this moment, keeps all that it has.
    pub fn sweeps(&self, rests: &dyn Fn() -> bool) -> Result<u64> {
        let Some(tools) = (self.tools)() else { return no(NoCode::Failed, NO_GIT) };
        let Some(until) = SystemTime::now().checked_sub(YOUNG) else { return Ok(0) };
        // A copy has what it needs in the store of its project.
        let own = |it: &&PathBuf| it.join("objects").is_dir() && !it.join(OF).exists();
        let one = |it: &PathBuf| self.sweeps_one(&tools.git, it, until, rests).unwrap_or(0);
        let homes = self.homes().or_else(|e| no(NoCode::Failed, e.to_string()))?;
        // Nova ended while it packed one.
        let left = |it: &&PathBuf| {
            let named = it.file_name().is_some_and(|it| it.to_string_lossy().starts_with(crate::parcel::BESIDE));
            named && it.metadata().and_then(|it| it.modified()).is_ok_and(|it| it < until)
        };
        homes.iter().filter(left).for_each(|it| _ = fs::remove_dir_all(it));
        Ok(homes.iter().filter(own).take_while(|_| rests()).map(one).sum())
    }

    /// What Nova has of each project and of each copy. All of them or none.
    fn homes(&self) -> io::Result<Vec<PathBuf>> {
        fs::read_dir(&self.home)?.map(|it| Ok(it?.path())).collect()
    }

    fn sweeps_one(&self, git: &Path, own: &Path, until: SystemTime, rests: &dyn Fn() -> bool) -> Result<u64> {
        let store = own.join("objects");
        // The repository can lie on a disk that is not there now. Then nobody knows what the trees have in them.
        let more = match fs::read_to_string(store.join("info/alternates")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Ok(0),
            more => more.unwrap_or_default(),
        };
        if !more.lines().all(|it| Path::new(it).is_dir()) {
            return Ok(0);
        }
        let git = Program::new(git.into(), own).with("GIT_OBJECT_DIRECTORY", &store).with("GIT_DIR", own.join("git"));
        let old = old(&git, &store, until)?;
        let Some(name) = old.iter().find_map(|it| it.names.first()) else { return Ok(0) };
        if !own.join("git/HEAD").is_file() {
            let kind = if name.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" };
            // Whole or not at all.
            let part = own.join("git.part");
            let _ = fs::remove_dir_all(&part);
            Program::new(git.path.clone(), own).run(&["init", "--quiet", "--bare", kind, "git.part"], b"")?;
            fs::rename(part, own.join("git")).or_else(|e| no(NoCode::Failed, e.to_string()))?;
        }
        let open = each(&self.books.lock().unwrap_or_else(PoisonError::into_inner));
        let Some(named) = self.named(&open, own, |it| it)?.filter(|_| rests()) else { return Ok(0) };
        let needed = below(&git, named)?;
        let large = large(&git, old.iter().flat_map(|it| &it.names).filter(|name| !needed.contains(*name)))?;
        let (mut went, mut last) = (0, vec![]);
        for it in &old {
            let stays: Vec<&String> = it.names.iter().filter(|name| needed.contains(*name)).collect();
            if !stays.is_empty() && stays.len() == it.names.len() {
                continue;
            }
            if !rests() {
                break;
            }
            // The first files of a folder lie in one pack. What is needed of it has to be in another one before it goes.
            let again = if stays.is_empty() { 0 } else { packs(&git, &store, &stays)? };
            if it.names.iter().any(|name| large.contains(name)) {
                last.push((it, again));
            } else {
                went += takes(it).saturating_sub(again);
            }
        }
        if last.is_empty() || !rests() {
            return Ok(went);
        }
        // Git leaves these as old as they are when a turn finds them. So they go while nobody can begin one or open a book, and only
        // when nothing is named that was not before.
        let open = each(&self.books.lock().unwrap_or_else(PoisonError::into_inner));
        let goes = |now: HashSet<String>| {
            let books = match self.books.try_lock() {
                Ok(it) => it,
                Err(TryLockError::Poisoned(it)) => it.into_inner(),
                Err(TryLockError::WouldBlock) => return 0,
            };
            if !now.is_subset(&needed) || !books.values().all(|it| open.iter().any(|held| Arc::ptr_eq(held, it))) {
                return 0;
            }
            last.iter().map(|(it, again)| takes(it).saturating_sub(*again)).sum()
        };
        Ok(went + self.named(&open, own, goes)?.unwrap_or(0))
    }

    /// Everything that the books of this project and of its copies name, and more: whatever may be a name. None: one of them is in
    /// use or damaged. What is done with it is done while all of them are held.
    fn named<T>(&self, open: &[Arc<Book>], own: &Path, with: impl FnOnce(HashSet<String>) -> T) -> Result<Option<T>> {
        // All at once, or a change could go from one to the other in between. Never waiting: two of them may wait for each other.
        let mut held = vec![];
        for book in open {
            let inner = match book.inner.try_lock() {
                Ok(it) => it,
                Err(TryLockError::Poisoned(it)) => it.into_inner(),
                Err(TryLockError::WouldBlock) => return Ok(None),
            };
            held.push(inner);
        }
        // Only now: while the book of a project is held nobody makes a copy of it.
        let store = own.join("objects").display().to_string();
        let mut its = HashSet::new();
        let Ok(homes) = self.homes() else { return Ok(None) };
        for it in homes {
            match fs::read_to_string(it.join(OF)) {
                Ok(of) if of == store => _ = its.insert(it),
                Err(e) if e.kind() == io::ErrorKind::NotFound && *it == *own => _ = its.insert(it),
                Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                    return Ok(None);
                }
                _ => {}
            }
        }
        // It lay there a moment ago.
        if !its.contains(own) {
            return Ok(None);
        }
        held.retain(|inner| its.contains(&inner.repo.own));
        let mut names = HashSet::new();
        // The index of one that is closed is nobody's any more: `Repo::open` makes another one.
        for inner in &held {
            names.extend(inner.repo.holds()?);
            // Where it could not be written down, the file knows less.
            let Ok(state) = serde_json::to_string(&inner.state) else { return Ok(None) };
            names.extend(ids(&state));
        }
        names.extend(self.looks.names());
        for it in &its {
            // What was decided in it is lost, and nobody knows which states that were.
            if !is_gone(&it.join(BROKEN)) {
                return Ok(None);
            }
            match fs::read(it.join("state.json")) {
                Ok(text) if serde_json::from_slice::<State>(&text).is_ok() => {}
                // One of a copy is there when the copy is whole. What half of one needs nobody knows.
                Err(e) if e.kind() == io::ErrorKind::NotFound && *it == *own => {}
                _ => return Ok(None),
            }
            // Whatever lies there: what turns added since may have a file of its own, and another Nova may have more of them.
            let Ok(all) = fs::read_dir(it).and_then(Iterator::collect::<io::Result<Vec<_>>>) else { return Ok(None) };
            for file in all {
                match file.file_type().and_then(|kind| if kind.is_dir() { Ok(vec![]) } else { fs::read(file.path()) }) {
                    Ok(text) => names.extend(ids(&String::from_utf8_lossy(&text))),
                    Err(_) => return Ok(None),
                }
            }
        }
        Ok(Some(with(names)))
    }
}

/// Two folders of one repository have the same book.
fn each(books: &HashMap<PathBuf, Arc<Book>>) -> Vec<Arc<Book>> {
    let mut all: Vec<Arc<Book>> = vec![];
    for book in books.values() {
        if !all.iter().any(|it| Arc::ptr_eq(it, book)) {
            all.push(book.clone());
        }
    }
    all
}

/// Words that may be the name of an object. Which part of the book names it does not matter, so none can be forgotten here.
fn ids(text: &str) -> impl Iterator<Item = String> {
    let words = text.split(|c: char| !c.is_ascii_hexdigit());
    words.filter(|it| matches!(it.len(), 40 | 64)).map(str::to_owned)
}

/// These and all that lies in those of them that are trees. The commits among them are the person's own.
fn below(git: &Program, names: HashSet<String>) -> Result<HashSet<String>> {
    let ask: String = names.iter().flat_map(|it| [it, "\n"]).collect();
    let said = git.run(&["cat-file", "--batch-check=%(objectname) %(objecttype)"], ask.as_bytes())?;
    let trees: String = String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|it| it.strip_suffix(" tree"))
        .flat_map(|it| [it, "\n"])
        .collect();
    let mut all = names;
    if !trees.is_empty() {
        let said = git.run(&["rev-list", "--objects", "--no-object-names", "--stdin"], trees.as_bytes())?;
        all.extend(String::from_utf8_lossy(&said).lines().map(str::to_owned));
    }
    Ok(all)
}

/// Those of them that git does not make young again when it finds them.
fn large<'a>(git: &Program, names: impl Iterator<Item = &'a String>) -> Result<HashSet<String>> {
    let ask: String = names.flat_map(|it| [it, "\n"]).collect();
    if ask.is_empty() {
        return Ok(HashSet::new());
    }
    let said = git.run(&["cat-file", "--batch-check=%(objectsize) %(objectname)"], ask.as_bytes())?;
    let one = |it: &str| {
        it.split_once(' ').filter(|it| it.0.parse().is_ok_and(|size: u64| size >= STRAIGHT)).map(|it| it.1.into())
    };
    Ok(String::from_utf8_lossy(&said).lines().filter_map(one).collect())
}

/// Puts these into a pack of their own. Gives how many bytes that are.
fn packs(git: &Program, store: &Path, names: &[&String]) -> Result<u64> {
    let list: String = names.iter().flat_map(|it| [it.as_str(), "\n"]).collect();
    // From the folder in which this git runs. Nothing is pressed anew.
    let said = git.run(&["pack-objects", "--quiet", "--window=0", "objects/pack/pack"], list.as_bytes())?;
    let said = String::from_utf8_lossy(&said);
    let files = said.lines().flat_map(|it| ["pack", "idx", "rev"].map(|kind| format!("pack/pack-{it}.{kind}")));
    Ok(files.filter_map(|it| fs::metadata(store.join(it)).ok()).map(|it| it.len()).sum())
}

/// All in this store that nobody has written since then.
fn old(git: &Program, store: &Path, until: SystemTime) -> Result<Vec<Old>> {
    let list = |it: &Path| fs::read_dir(it).into_iter().flatten().flatten().map(|it| it.path()).collect::<Vec<_>>();
    let mut all = vec![];
    for folder in list(store) {
        let Some(first) = folder.file_name().and_then(|it| it.to_str()).filter(|it| it.len() == 2) else { continue };
        for file in list(&folder) {
            let name = file.file_name().and_then(|it| it.to_str()).filter(|it| matches!(it.len(), 38 | 62));
            if let Some(name) = name.filter(|_| is_old(&file, until)) {
                all.push(Old { names: vec![format!("{first}{name}")], file, until });
            }
        }
    }
    for file in list(&store.join("pack")) {
        let is = |what: &str| file.extension().is_some_and(|it| it == what);
        if !is_old(&if is("pack") { file.with_extension("idx") } else { file.clone() }, until) {
            continue;
        }
        // What was left when Nova ended right after it took the pack away, and when a git was ended that wrote one.
        let half = file.file_name().is_some_and(|it| it.to_string_lossy().starts_with("tmp_"));
        if half || (is("idx") || is("rev")) && is_gone(&file.with_extension("pack")) {
            all.push(Old { names: vec![], file, until });
            continue;
        }
        let Some(until) = SystemTime::now().checked_sub(FOUND).filter(|it| is("pack") && is_old(&file, *it)) else {
            continue;
        };
        // Outside of a repository git takes the names of any list for short ones and says no word. A pack is called by a name as
        // long as those in it.
        let long = file.file_stem().and_then(|it| it.to_str()?.strip_prefix("pack-")).map(str::len);
        let kind = match long {
            Some(40) => "--object-format=sha1",
            Some(64) => "--object-format=sha256",
            _ => continue,
        };
        let Ok(index) = fs::read(file.with_extension("idx")) else { continue };
        let said = git.run(&["show-index", kind], &index)?;
        let names =
            String::from_utf8_lossy(&said).lines().filter_map(|it| Some(it.split(' ').nth(1)?.into())).collect();
        all.push(Old { file, names, until });
    }
    Ok(all)
}

/// Not when nobody can say it.
fn is_gone(file: &Path) -> bool {
    file.try_exists().is_ok_and(|it| !it)
}

fn is_old(file: &Path, until: SystemTime) -> bool {
    fs::metadata(file).and_then(|it| it.modified()).is_ok_and(|it| it < until)
}

/// Its age is looked at once more right before, and that has to stay: between `named`, which lets go of all books at its end, and
/// this a turn can begin or a copy be made that needs it. Git finds it there, writes nothing, and makes it as young as now. What
/// is `large` it does not.
fn takes(Old { file, until, .. }: &Old) -> u64 {
    if !is_old(file, *until) {
        return 0;
    }
    let mut files = vec![file.clone()];
    if file.extension().is_some_and(|it| it == "pack") {
        // After it: a list without its pack is nothing to git, and a pack without its list would lie there for ever.
        files.extend(["idx", "rev"].map(|it| file.with_extension(it)));
    }
    let one = |file: PathBuf| {
        let about = fs::metadata(&file).ok()?;
        fs::remove_file(&file).or_else(|_| writable(&file).and_then(|()| fs::remove_file(&file))).ok()?;
        Some(about.len())
    };
    // Where the pack stays, so does what belongs to it.
    files.into_iter().map_while(one).sum()
}

/// Git writes objects so that nobody changes them, and Windows then lets nobody take them away.
fn writable(file: &Path) -> io::Result<()> {
    let mut may = fs::metadata(file)?.permissions();
    #[expect(clippy::permissions_set_readonly_false, reason = "it goes right after")]
    may.set_readonly(false);
    fs::set_permissions(file, may)
}
