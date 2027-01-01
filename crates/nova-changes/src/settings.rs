//! What a folder's own settings make git start, and what counts instead while Nova only looks.
//!
//! A folder can come from anywhere with its `.git` in it, and nobody said yes to the programs that are named there. Those
//! that the person named in their own settings stay.

use crate::git::{Program, Result, no};
use nova_model::NoCode;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

/// Hooks, a program that watches the folder, and one that says who signed a commit.
const LOOKS: &str = "'log.showsignature=false' 'core.hooksPath=/dev/null' 'submodule.recurse=false'";
/// The person asked for it, so the folder is as they have it. Only its watcher and the words about signatures are not.
const PRESSED: &str = "'log.showsignature=false'";
const NO_WATCH: &str = " 'core.fsmonitor=false'";
/// The one that belongs to git itself makes a large folder fast.
const OWN_WATCH: &str = " 'core.fsmonitor=true'";

/// Programs that have one name for all: its section, its last word. For `git lfs`, which reads the same settings.
const SINGLE: [(&str, &str); 4] =
    [("core", "sshcommand"), ("core", "gitproxy"), ("core", "askpass"), ("core", "alternaterefscommand")];
/// How git puts a text together that has no driver.
const TEXT: &str = "git merge-file -q --marker-size=%L -L ours -L base -L theirs %A %O %B";

/// What git starts while it reads a file or puts two together. Nova asks it for no other program of these kinds.
#[cfg(windows)]
const STARTS: [(&str, &str); 4] =
    [("filter", "clean"), ("filter", "smudge"), ("filter", "process"), ("merge", "driver")];

/// The parts of a filter, and what each is when nobody named one.
const FILTER: [(&str, &str); 4] = [("clean", ""), ("smudge", ""), ("process", ""), ("required", "false")];
/// What `git lfs install --local` writes: the program is the one that the person has.
const LFS: [&str; 5] = [
    "git-lfs clean -- %f",
    "git-lfs smudge -- %f",
    "git-lfs smudge --skip -- %f",
    "git-lfs filter-process",
    "git-lfs filter-process --skip",
];

/// The settings of one folder.
pub struct Folder {
    /// Git, that says them.
    bare: Program,
    /// Files that can change them and are in no list: the folder's own, and the person's.
    files: Vec<PathBuf>,
    known: Mutex<Option<Arc<Known>>>,
}

pub type Stamp = Option<(u64, Option<SystemTime>)>;

#[derive(Default, PartialEq)]
pub struct Known {
    /// Every file that they came from, and how it was.
    from: Vec<(PathBuf, Stamp)>,
    watch: bool,
    closes: String,
    /// Filters that do nothing now. What git would say of their files is wrong.
    pub closed: BTreeSet<String>,
    /// What is set, each by its last word. Only named is empty.
    all: BTreeMap<String, String>,
    /// Where the settings of the whole computer lie.
    system: BTreeSet<PathBuf>,
    /// Git starts each filter through its shell. One of a single word it starts by itself.
    #[cfg(windows)]
    pub by_shell: bool,
}

impl Known {
    fn holds(&self) -> bool {
        self.from.iter().all(|(file, was)| stamp(file) == *was)
    }

    /// As `git config --get` says it. The first and the last part of the name in small letters.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.all.get(name).map(|it| it.trim_end_matches(['\n', '\r'])).filter(|it| !it.is_empty())
    }

    /// Something stands there, if only its name.
    pub fn has(&self, name: &str) -> bool {
        self.all.contains_key(name)
    }

    /// Some of what git has is fetched only when somebody asks for it.
    pub fn is_part(&self) -> bool {
        self.all
            .iter()
            .any(|(name, is)| name.starts_with("remote.") && name.ends_with(".promisor") && is.trim() != "false")
    }

    /// Every place that something is set for, as `git remote` lists them.
    pub fn remotes(&self) -> Vec<&str> {
        let all = self.all.keys().filter_map(|it| Some(it.strip_prefix("remote.")?.rsplit_once('.')?.0));
        all.filter(|it| !it.starts_with('/')).collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Files of the person and of the computer that can say how one below `root` is kept. None: only git knows where they are.
    pub fn attributes(&self, root: &Path) -> Option<Vec<PathBuf>> {
        let home = home();
        let own = match self.all.get("core.attributesfile").map(|it| (it, it.strip_prefix("~/"))) {
            Some((_, Some(below))) => home.join(below),
            Some((it, None)) if it.starts_with(['~', '%']) => return None,
            Some((it, None)) => root.join(it),
            None => {
                let set = env::var_os("XDG_CONFIG_HOME").filter(|it| !it.is_empty());
                set.map_or(home.join(".config"), PathBuf::from).join("git/attributes")
            }
        };
        if self.has("attr.tree") {
            return None;
        }
        let places = ["/etc", "/usr/local/etc", "/opt/homebrew/etc", "/opt/local/etc"].map(PathBuf::from);
        let all = self.system.iter().cloned().chain(places).map(|it| it.join("gitattributes"));
        Some(all.chain([own]).collect())
    }
}

/// Where git looks for what is the person's.
pub fn home() -> PathBuf {
    #[cfg(windows)]
    {
        let set = |name: &str| env::var_os(name).filter(|it| !it.is_empty());
        let drive = || Some([set("HOMEDRIVE")?, set("HOMEPATH")?].into_iter().collect::<std::ffi::OsString>());
        let there = drive().filter(|it| Path::new(it).is_dir());
        set("HOME").or(there).or_else(|| set("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
    }
    #[cfg(not(windows))]
    env::home_dir().unwrap_or_default()
}

/// As it is given to git, for one call.
pub fn given(known: Option<&Known>, pressed: bool) -> String {
    let watch = if known.is_some_and(|it| it.watch) { OWN_WATCH } else { NO_WATCH };
    let closes = known.filter(|_| !pressed).map_or("", |it| &it.closes);
    format!("{}{watch}{closes}", if pressed { PRESSED } else { LOOKS })
}

pub fn stamp(file: &Path) -> Stamp {
    fs::metadata(file).ok().map(|it| (it.len(), it.modified().ok()))
}

struct One<'a> {
    /// In the folder, and not from the person.
    own: bool,
    section: &'a str,
    /// Empty where there is none.
    sub: &'a str,
    last: &'a str,
    key: &'a str,
    /// Nothing: it is only named, which is a yes.
    value: Option<&'a str>,
}

fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''").replace('!', "'\\!'"))
}

impl Folder {
    /// `dir`: its git folder. `common`: the settings that all checkouts of it have.
    pub fn new(bare: Program, dir: &Path, common: PathBuf) -> Self {
        let home = home();
        // Another branch can bring other settings with it.
        let mut files = vec![
            common,
            dir.join("config.worktree"),
            dir.join("HEAD"),
            home.join(".gitconfig"),
            home.join(".config/git/config"),
        ];
        files.extend(env::var_os("GIT_CONFIG_GLOBAL").map(PathBuf::from));
        Self { bare, files, known: Mutex::default() }
    }

    /// The same as `now`, and nothing where nobody asked yet.
    #[cfg(windows)]
    pub fn known(&self) -> Option<Arc<Known>> {
        let asked = self.known.lock().unwrap_or_else(PoisonError::into_inner).is_some();
        asked.then(|| self.now().ok()).flatten()
    }

    /// Asked anew when one of the files is another. Each start of git takes time.
    pub fn now(&self) -> Result<Arc<Known>> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known.as_ref().filter(|it| it.holds()) {
            return Ok(known.clone());
        }
        let ask = ["config", "--list", "--show-scope", "--show-origin", "-z"];
        let said = self.bare.say(&ask, b"", Duration::from_secs(60))?;
        if !said.status.success() {
            return no(NoCode::Failed, format!("Git cannot read the settings of this folder: {}", said.err.trim()));
        }
        let new = Arc::new(self.read(&String::from_utf8_lossy(&said.out)));
        *known = Some(new.clone());
        Ok(new)
    }

    fn read(&self, said: &str) -> Known {
        let mut files: BTreeSet<PathBuf> = self.files.iter().cloned().collect();
        let (mut all, mut system) = (vec![], BTreeSet::new());
        let mut words = said.split('\0');
        while let (Some(scope), Some(origin), Some(entry)) = (words.next(), words.next(), words.next()) {
            let (key, value) = entry.split_once('\n').map_or((entry, None), |(key, value)| (key, Some(value)));
            let (section, rest) = key.split_once('.').unwrap_or((key, ""));
            let (sub, last) = rest.rsplit_once('.').unwrap_or(("", rest));
            let file = origin.strip_prefix("file:").map(|it| self.bare.folder.join(it));
            // One that is not there yet can still come.
            if section.starts_with("include")
                && let (Some(file), Some(value)) = (&file, value)
            {
                let below = value.strip_prefix("~/").map(|it| home().join(it));
                files.insert(below.unwrap_or_else(|| file.parent().unwrap_or(file).join(value)));
            }
            system.extend(file.as_ref().filter(|_| scope == "system").and_then(|it| it.parent()).map(Path::to_owned));
            files.extend(file);
            all.push(One { own: ["local", "worktree"].contains(&scope), section, sub, last, key, value });
        }
        let watch = all.iter().rfind(|it| it.key == "core.fsmonitor").is_some_and(|it| {
            it.value.is_none_or(|it| ["true", "yes", "on", "1"].contains(&it.to_ascii_lowercase().as_str()))
        });
        let (closes, closed) = closes(&all);
        #[cfg(windows)]
        let by_shell = all.iter().filter(|it| STARTS.contains(&(it.section, it.last))).all(|it| {
            it.value.is_none_or(|it| it.is_empty() || it.contains(|c| "|&;<>()$`\\\"' \t\n*?[#~=%".contains(c)))
        });
        let all = all.iter().map(|it| (it.key.to_owned(), it.value.unwrap_or_default().to_owned())).collect();
        Known {
            from: files.into_iter().map(|it| (it.clone(), stamp(&it))).collect(),
            watch,
            closes,
            closed,
            all,
            system,
            #[cfg(windows)]
            by_shell,
        }
    }
}

/// What is said to git so that nothing of the folder's own starts, and the filters that then do nothing.
fn closes(all: &[One]) -> (String, BTreeSet<String>) {
    let (mut said, mut closed) = (String::new(), BTreeSet::new());
    let mut say = |key: &str, value: &str| said += &format!(" {}={}", quoted(key), quoted(value));
    let persons = |key: &str| all.iter().rfind(|it| !it.own && it.key == key).and_then(|it| it.value);
    // It starts more programs, by names of its own.
    let more = |it: &One| {
        let sub = it.sub.to_ascii_lowercase();
        sub.starts_with("extension.") || sub.starts_with("customtransfer.") || it.last == "standalonetransferagent"
    };
    let bad_lfs = all.iter().any(|it| it.own && it.section == "lfs" && more(it));
    let filters: BTreeSet<&str> = all.iter().filter(|it| it.section == "filter").map(|it| it.sub).collect();
    for name in filters {
        let of = || all.iter().filter(|it| it.section == "filter" && it.sub == name);
        let lfs = bad_lfs && of().any(|it| it.value.is_some_and(|it| it.contains("git-lfs")));
        let known = |it: &One| it.last == "required" || it.value.is_some_and(|it| LFS.contains(&it.trim()));
        if !lfs && of().filter(|it| it.own).all(known) {
            continue;
        }
        let theirs = |last: &str| persons(&format!("filter.{name}.{last}"));
        let has = |last| theirs(last).is_some_and(|it| !it.is_empty());
        // With a `process` git asks no `clean`, even when it is empty, and nothing can take the word back.
        let hidden = of().any(|it| it.own && it.last == "process") && !has("process");
        let works = !lfs && !hidden && (has("clean") || has("smudge") || has("process"));
        for (last, none) in FILTER.into_iter().filter(|(last, _)| of().any(|it| it.last == *last)) {
            say(&format!("filter.{name}.{last}"), theirs(last).filter(|_| works).unwrap_or(none));
        }
        if !works {
            closed.insert(name.to_owned());
        }
    }
    for it in all.iter().filter(|it| it.own) {
        if it.section == "merge" && it.last == "driver" {
            say(it.key, persons(it.key).unwrap_or(TEXT));
        } else if it.sub.is_empty() && SINGLE.contains(&(it.section, it.last)) {
            say(it.key, persons(it.key).unwrap_or(""));
        }
    }
    let helper = |it: &&One| it.section == "credential" && it.last == "helper";
    if all.iter().filter(helper).any(|it| it.own) {
        // An empty one forgets all before it.
        say("credential.helper", "");
        all.iter().filter(helper).filter(|it| !it.own).for_each(|it| say(it.key, it.value.unwrap_or("")));
    }
    (said, closed)
}
