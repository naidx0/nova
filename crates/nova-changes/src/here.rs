//! Where a folder stands: its commit and branch, and every branch that this computer knows. Asked once for a look. And what git
//! says of commits by their own names, which stays as it is.

use crate::{
    git::Result,
    out,
    repo::Repo,
    settings::{self, stamp},
};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

/// So many answers about commits are kept, none of them larger than so many bytes.
const KEEPS: usize = 32;
const LARGE: usize = 256 << 10;
/// Where branches stand in more files than this, git is asked each time: to look at so many takes as long.
const FILES: usize = 100;
/// A file that changed only so long ago can change once more and look the same: some disks count whole seconds, and two at a time.
const SETTLED: Duration = Duration::from_secs(3);

/// What git makes a short name longer by, the first that fits.
const PLACES: [(&str, &str); 5] =
    [("refs/", ""), ("refs/tags/", ""), ("refs/heads/", ""), ("refs/remotes/", ""), ("refs/remotes/", "/HEAD")];

#[derive(Default)]
pub struct Here {
    pub head: Option<String>,
    pub branch: Option<String>,
    set: Option<Arc<settings::Known>>,
    refs: Arc<Refs>,
    /// Folders in which git finds a name as it stands.
    dirs: Vec<PathBuf>,
}

/// By their whole names: the commit, and the name behind it when it is only another one for that.
type Refs = BTreeMap<String, (String, String)>;
type Files = Vec<(PathBuf, settings::Stamp)>;

/// All branches as git said them, what it was asked, and how the files lay then in which they stand.
pub struct Branches {
    ask: Vec<String>,
    files: Files,
    all: Arc<Refs>,
}

/// What git said of commits, as long as nothing says that they are read in another way.
#[derive(Default)]
pub struct Said {
    reads: Option<(Option<Arc<settings::Known>>, String, [settings::Stamp; 2])>,
    all: VecDeque<(String, Arc<str>)>,
}

fn said_to(ask: &[&str], input: &str) -> String {
    format!("{ask:?}{input}")
}

impl Here {
    /// The branch as `status` named it. None when only git can say it.
    fn named(&self, word: &str, dir: &Path) -> Option<Option<String>> {
        // A branch can be called so too, and one that lies elsewhere is told as `(null)`.
        if word.starts_with('(') {
            let text = std::fs::read_to_string(dir.join("HEAD")).ok()?;
            return (!text.starts_with("ref:")).then_some(None);
        }
        if word.starts_with("refs/") { None } else { self.short(&format!("refs/heads/{word}")).map(Some) }
    }

    /// As git shortens a name: so that it means nothing else here. None when only git can say it.
    fn short(&self, name: &str) -> Option<String> {
        for (at, (before, after)) in PLACES.iter().enumerate().rev() {
            let Some(short) = name.strip_prefix(before).and_then(|it| it.strip_suffix(after)) else { continue };
            if short.is_empty() || self.dirs.iter().any(|it| it.join(short).exists()) {
                return None;
            }
            let mut other = false;
            for (before, after) in &PLACES[..at] {
                other |= self.has(&format!("{before}{short}{after}"))?.is_some();
            }
            if !other {
                return Some(short.to_owned());
            }
        }
        None
    }

    /// The commit of a branch by its whole name. None when only git can say it: some disks take other capitals for the same.
    fn has(&self, name: &str) -> Option<Option<&str>> {
        match self.refs.get(name) {
            Some((id, _)) => Some(Some(id)),
            None => (!self.refs.keys().any(|it| it.eq_ignore_ascii_case(name))).then_some(None),
        }
    }

    pub fn setting(&self, name: &str) -> Option<String> {
        self.set.as_ref()?.get(name).map(str::to_owned)
    }

    pub fn remotes(&self) -> Vec<&str> {
        self.set.as_ref().map(|it| it.remotes()).unwrap_or_default()
    }

    /// The commits of all branches of one of them.
    pub fn of(&self, remote: &str) -> Vec<String> {
        let below = format!("refs/remotes/{remote}/");
        self.refs.iter().filter(|(name, _)| name.starts_with(&below)).map(|(_, (id, _))| id.clone()).collect()
    }
}

impl Repo {
    /// Where it stands, as the last look at the folder found it. `anew`: nobody has just looked.
    pub fn here(&mut self, anew: bool) -> Arc<Here> {
        if anew {
            (self.here, self.stands) = (None, None);
        }
        if let Some(here) = &self.here {
            return here.clone();
        }
        let here = Arc::new(self.asks_where());
        self.here = Some(here.clone());
        here
    }

    fn asks_where(&mut self) -> Here {
        let Some(dir) = self.git_dir.clone() else { return Here::default() };
        let common = self.common();
        let (head, word) = self.stands.clone().unwrap_or_else(|| (self.head(), None));
        let set = self.git.settings().ok().flatten();
        let mut here = Here { head, set, dirs: vec![dir.clone(), common.clone()], ..Here::default() };
        // Those that can make a short name mean something else are asked for too.
        let mut ask = vec!["refs/heads".to_owned(), "refs/remotes".into(), "refs/replace".into()];
        for name in here.remotes().into_iter().chain(word.as_deref()) {
            ask.extend([format!("refs/tags/{name}"), format!("refs/{name}")]);
        }
        here.refs = self.branches(ask, &here.dirs);
        here.branch = word.and_then(|it| here.named(&it, &dir)).unwrap_or_else(|| out::branch(self));

        let replaced = here.refs.iter().filter(|it| it.0.starts_with("refs/replace/"));
        let replaced = replaced.map(|(name, (id, _))| format!("{name} {id} ")).collect();
        let files = ["shallow", "info/grafts"].map(|it| stamp(&common.join(it)));
        let reads = Some((here.set.clone(), replaced, files));
        if self.said.reads != reads {
            self.said = Said { reads, ..Said::default() };
        }
        here
    }

    /// Git is asked only when one of the files is another in which they stand.
    fn branches(&mut self, ask: Vec<String>, dirs: &[PathBuf]) -> Arc<Refs> {
        // Before git reads them: what changes meanwhile is another the next time.
        let files = files(dirs);
        if let Some(known) = self.branches.as_ref().filter(|it| it.ask == ask && Some(&it.files) == files.as_ref()) {
            return known.all.clone();
        }
        let form = "--format=%(objectname) %(refname) %(symref)";
        let words: Vec<&str> = ["for-each-ref", form].into_iter().chain(ask.iter().map(String::as_str)).collect();
        let said = self.mine.word(&words);
        let one = |line: &str| {
            let mut parts = line.splitn(3, ' ').map(str::to_owned);
            let (id, name) = (parts.next()?, parts.next()?);
            Some((name, (id, parts.next().unwrap_or_default())))
        };
        let all: Arc<Refs> = Arc::new(said.as_deref().unwrap_or_default().lines().filter_map(one).collect());
        self.branches = files.filter(|_| said.is_ok()).map(|files| Branches { ask, files, all: all.clone() });
        all
    }

    /// The commit of a branch by its whole name.
    pub fn commit_of(&self, here: &Here, name: &str) -> Option<String> {
        here.has(name).map_or_else(|| out::commit(self, name), |it| it.map(str::to_owned))
    }

    /// What the head of a remote is called, as `symbolic-ref --short` says it.
    pub fn head_of(&self, here: &Here, remote: &str) -> Option<String> {
        let name = format!("refs/remotes/{remote}/HEAD");
        let to = here.refs.get(&name).map(|it| &*it.1);
        // One that leads nowhere is in no list, and still it has a name.
        let hidden = || {
            let common = self.common();
            common.join("reftable").exists() || common.join(&name).symlink_metadata().is_ok()
        };
        let known = match to {
            Some("") => return None,
            Some(to) if to.starts_with(&format!("refs/remotes/{remote}/")) => here.short(to),
            None if !hidden() => return None,
            _ => None,
        };
        known.or_else(|| self.git.word(&["symbolic-ref", "--quiet", "--short", &name]).ok())
    }

    /// What git says to a question that names commits by their ids and nothing else. It is asked once.
    pub fn once(&mut self, ask: &[&str], input: &str) -> Result<Arc<str>> {
        let key = said_to(ask, input);
        if let Some((_, said)) = self.said.all.iter().find(|it| it.0 == key) {
            return Ok(said.clone());
        }
        let said: Arc<str> = String::from_utf8_lossy(&self.mine.run(ask, input.as_bytes())?).into();
        if said.len() <= LARGE {
            self.said.all.truncate(KEEPS - 1);
            self.said.all.push_front((key, said.clone()));
        }
        Ok(said)
    }

    /// The tree of a commit.
    pub fn tree_of(&mut self, commit: &str) -> Result<String> {
        Ok(self.once(&["rev-parse", &format!("{commit}^{{tree}}")], "")?.trim_end().to_owned())
    }

    /// The same, when git said it already.
    pub fn knows_tree(&self, commit: &str) -> Option<&str> {
        let key = said_to(&["rev-parse", &format!("{commit}^{{tree}}")], "");
        self.said.all.iter().find(|it| it.0 == key).map(|it| it.1.trim_end())
    }
}

/// Every file in which git keeps the names of branches, and how it lies there. None: it keeps them in another way, they are many, or one
/// of them is so new that it can change once more and look the same.
fn files(dirs: &[PathBuf]) -> Option<Files> {
    let common = dirs.last()?;
    if common.join("reftable").exists() {
        return None;
    }
    // A second work tree has some of its own. Most are in the one that all share.
    let mut left: Vec<_> = dirs.iter().map(|it| it.join("refs")).collect();
    left.dedup();
    let mut all = vec![common.join("packed-refs")];
    while let Some(folder) = left.pop() {
        let inside = match fs::read_dir(folder) {
            Err(why) if why.kind() == ErrorKind::NotFound => continue,
            it => it.ok()?,
        };
        for it in inside {
            let it = it.ok()?;
            let kind = it.file_type().ok()?;
            if kind.is_symlink() || all.len() + left.len() > FILES {
                return None;
            }
            if kind.is_dir() { left.push(it.path()) } else { all.push(it.path()) }
        }
    }
    let now = SystemTime::now();
    let settled = |at: SystemTime| now.duration_since(at).is_ok_and(|it| it > SETTLED);
    let one = |it: PathBuf| {
        let is = stamp(&it);
        is.is_none_or(|(_, at)| at.is_some_and(settled)).then_some((it, is))
    };
    all.into_iter().map(one).collect()
}
