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
    path::{Path, PathBuf},
    sync::Arc,
};

/// So many answers about commits are kept, none of them larger than so many bytes.
const KEEPS: usize = 32;
const LARGE: usize = 256 << 10;

/// What git makes a short name longer by, the first that fits.
const PLACES: [(&str, &str); 5] =
    [("refs/", ""), ("refs/tags/", ""), ("refs/heads/", ""), ("refs/remotes/", ""), ("refs/remotes/", "/HEAD")];

#[derive(Default)]
pub struct Here {
    pub head: Option<String>,
    pub branch: Option<String>,
    set: Option<Arc<settings::Known>>,
    /// By their whole names: the commit, and the name behind it when it is only another one for that.
    refs: BTreeMap<String, (String, String)>,
    /// Folders in which git finds a name as it stands.
    dirs: Vec<PathBuf>,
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

    /// All that is known of other places, one after another.
    pub fn there(&self) -> String {
        let all = self.refs.iter().filter(|(name, _)| name.starts_with("refs/remotes/"));
        all.map(|(name, (id, _))| format!("{id} {name}")).collect::<Vec<_>>().join("\n")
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
        let form = "--format=%(objectname) %(refname) %(symref)";
        let ask: Vec<&str> = ["for-each-ref", form].into_iter().chain(ask.iter().map(String::as_str)).collect();
        let said = self.mine.word(&ask).unwrap_or_default();
        let one = |line: &str| {
            let mut parts = line.splitn(3, ' ').map(str::to_owned);
            let (id, name) = (parts.next()?, parts.next()?);
            Some((name, (id, parts.next().unwrap_or_default())))
        };
        here.refs = said.lines().filter_map(one).collect();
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
