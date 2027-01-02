//! The folders of this computer, to find one by a word of its name. Nobody walks the disk before somebody looks for one.

use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use nova_model::files::{Files, file_path, names, words};

use crate::nova::Nova;

/// The nearest to the root come first, and a person has no more than this.
const MOST: usize = 60_000;
/// What was found so far can be looked through after this, and then each time it took twice as long.
const FIRST: Duration = Duration::from_millis(60);
/// Seconds after which it is walked again when somebody looks. Until that is done the old ones stand.
const FRESH: f64 = 30.0;
/// Others make these, and nobody works in them.
const MADE: &[&str] = &["node_modules", "target", "__pycache__", "venv", "vendor"];
/// Those of the system, right below a disk and below the person's own folder.
#[cfg(windows)]
const SYSTEMS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "perflogs",
    "system volume information",
];
#[cfg(not(windows))]
const SYSTEMS: &[&str] = &[
    "applications",
    "library",
    "system",
    "volumes",
    "network",
    "cores",
    "private",
    "bin",
    "boot",
    "dev",
    "etc",
    "lib",
    "lib32",
    "lib64",
    "lost+found",
    "media",
    "mnt",
    "opt",
    "proc",
    "root",
    "run",
    "sbin",
    "snap",
    "srv",
    "sys",
    "tmp",
    "usr",
    "var",
];
const OF_PROGRAMS: &[&str] = &["appdata", "library"];
/// In the person's own folder: a Mac asks them before a program may read one of these. So nothing looks there before a project
/// of theirs lies in it, except Documents when the person opens the finder.
#[cfg(any(target_os = "macos", test))]
const ASKED_FOR: &[&str] = &["documents", "desktop", "downloads", "pictures", "music", "movies"];
#[cfg(not(any(target_os = "macos", test)))]
const ASKED_FOR: &[&str] = &[];

#[derive(Default)]
pub struct Folders {
    /// Those with a repository, and all others.
    found: [Files; 2],
    /// The projects that were known then.
    known: Vec<PathBuf>,
    /// Folders of the person where nobody looked, and all that the system refused: those are not asked for again.
    closed: Vec<String>,
    refused: HashSet<PathBuf>,
    documents: bool,
    denied: bool,
    walks: bool,
    /// When it was done, by the clock.
    done: Option<f64>,
}

impl Folders {
    /// The best for these words: by their own name before those that only lie in one of that name, and a repository first.
    pub fn find(&self, typed: &str, most: usize) -> Vec<&str> {
        let plain = words(typed).0;
        if plain.is_empty() {
            return vec![];
        }
        let mut all = vec![];
        for (other, files) in self.found.iter().enumerate() {
            // The one that is called just that is among the first of those that begin so.
            let its = files.find(&plain, 8 * most).into_iter();
            all.extend(its.map(|(far, path)| {
                ((far > 1, other, far, words(names(path).next().unwrap_or(path)).0 != plain), path)
            }));
        }
        all.sort_by_key(|it| it.0);
        all.into_iter().take(most).map(|it| it.1).collect()
    }

    pub fn recent(&self, most: usize) -> impl Iterator<Item = &str> {
        self.found[0].paths.iter().take(most).map(String::as_str)
    }

    pub fn walks(&self) -> bool {
        self.walks
    }

    /// Why there is nothing.
    pub fn says(&self) -> String {
        let those: Vec<_> = self
            .closed
            .iter()
            .filter(|it| ASKED_FOR[..3.min(ASKED_FOR.len())].contains(&&*it.to_lowercase()))
            .map(|it| &**it)
            .collect();
        match &*those {
            _ if self.walks => "Searching.".into(),
            _ if self.denied => "No access to Documents.".into(),
            [] => "No matching folders.".into(),
            [one] => format!("No match. Nova can search {one} once you have a session there."),
            [all @ .., last] => {
                format!("No match. Nova can search {} and {last} once you have a session there.", all.join(", "))
            }
        }
    }
}

/// Somebody is about to look for one.
pub fn look(nova: &mut Nova, known: Vec<PathBuf>) {
    let it = nova.see::<Folders>();
    if it.walks || it.known == known && it.done.is_some_and(|done| nova.clock - done < FRESH) {
        return;
    }
    let refused = it.refused.clone();
    nova.my::<Folders>().walks = true;
    let (post, data) = (nova.post(), nova.data.clone());
    // What stands there from the last time is more than the beginning of this one.
    let stands = nova.see::<Folders>().done.is_some();
    std::thread::spawn(move || {
        walk(roots(&data), Folders { known, refused, documents: true, ..Folders::default() }, |it, over| {
            if over || !stands {
                post.send(move |n| {
                    let done = over.then_some(n.clock);
                    *n.my::<Folders>() = Folders { walks: !over, done, ..it };
                });
            }
        });
    });
}

/// The person's own folder first, then every disk that is built in.
#[cfg(not(any(test, feature = "harness")))]
fn roots(_: &Path) -> Vec<PathBuf> {
    std::env::home_dir().into_iter().chain(disks()).collect()
}

/// A test and a picture have a disk of their own.
#[cfg(any(test, feature = "harness"))]
fn roots(data: &Path) -> Vec<PathBuf> {
    vec![data.join("disk")]
}

#[cfg(all(windows, not(any(test, feature = "harness"))))]
fn disks() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const FIXED: u32 = 3;
    // SAFETY: neither keeps anything of ours, and the name ends with a zero.
    let there = unsafe { GetLogicalDrives() };
    let all = (0..26u8).filter(|n| there >> n & 1 == 1).map(|n| format!("{}:\\", char::from(b'A' + n)));
    all.filter(|it| unsafe { GetDriveTypeW(&windows::core::HSTRING::from(&**it)) } == FIXED)
        .map(PathBuf::from)
        .collect()
}

#[cfg(all(not(windows), not(any(test, feature = "harness"))))]
fn disks() -> Vec<PathBuf> {
    vec!["/".into()]
}

/// Level by level, so what is near is there first. In a repository it goes no deeper: one works in all of it.
fn walk(roots: Vec<PathBuf>, mut it: Folders, mut tell: impl FnMut(Folders, bool)) {
    let own = roots.first().cloned().unwrap_or_default();
    let mut next: VecDeque<_> = roots.into_iter().map(|it| (it, true)).collect();
    let mut found: [Vec<String>; 2] = Default::default();
    let mut changed = std::collections::HashMap::new();
    let (began, mut tells) = (Instant::now(), FIRST);
    let so_far = |it: &Folders, found: &[Vec<String>; 2]| Folders {
        found: found.clone().map(|all| Files::of(String::new(), all)),
        known: it.known.clone(),
        closed: it.closed.clone(),
        refused: it.refused.clone(),
        denied: it.refused.contains(&own.join("Documents")),
        ..Folders::default()
    };
    while let Some((folder, root)) = next.pop_front().filter(|_| found[0].len() + found[1].len() < MOST) {
        let all = match std::fs::read_dir(&folder) {
            Ok(all) => all,
            Err(why) => {
                if why.kind() == ErrorKind::PermissionDenied {
                    it.refused.insert(folder);
                }
                continue;
            }
        };
        let (mut below, mut repository) = (vec![], false);
        for one in all.flatten() {
            let name = one.file_name();
            let name = name.to_string_lossy();
            repository |= name == ".git";
            if !one.file_type().is_ok_and(|kind| kind.is_dir())
                || is_hidden(&one, &name)
                || skips(&name, root, folder == own)
            {
                continue;
            }
            let path = one.path();
            if folder == own
                && !(it.documents && name.eq_ignore_ascii_case("Documents"))
                && ASKED_FOR.contains(&&*name.to_lowercase())
                && !it.known.iter().any(|known| known.starts_with(&path))
            {
                it.closed.push(name.into_owned());
            } else if !it.refused.contains(&path) {
                below.push(path);
            }
        }
        if !root {
            let path = folder.to_string_lossy().into_owned();
            if repository {
                changed.insert(path.clone(), worked(&folder));
            }
            found[usize::from(!repository)].push(path);
        }
        if root || !repository {
            below.sort_unstable();
            next.extend(below.into_iter().filter(|it| *it != own).map(|it| (it, false)));
        }
        if began.elapsed() > tells {
            found[0].sort_by_key(|path| std::cmp::Reverse(changed[path]));
            tell(so_far(&it, &found), false);
            tells = began.elapsed() * 2;
        }
    }
    found[0].sort_by_key(|path| std::cmp::Reverse(changed[path]));
    tell(so_far(&it, &found), true);
}

/// When somebody last did something in this repository. What is changed below its first level does not touch the folder itself,
/// and what is staged and committed there touches these two.
fn worked(folder: &Path) -> Option<SystemTime> {
    let all = ["", ".git/index", ".git/logs/HEAD"].map(|it| folder.join(it));
    all.iter().filter_map(|it| it.metadata().and_then(|it| it.modified()).ok()).max()
}

fn skips(name: &str, root: bool, own: bool) -> bool {
    let name = name.to_lowercase();
    // A program of a Mac is a folder, too.
    MADE.contains(&&*name)
        || name.ends_with(".app")
        || own && OF_PROGRAMS.contains(&&*name)
        || root && !own && SYSTEMS.contains(&&*name)
}

fn is_hidden(it: &std::fs::DirEntry, name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 2 | 4;
        if it.metadata().is_ok_and(|it| it.file_attributes() & HIDDEN_OR_SYSTEM != 0) {
            return true;
        }
    }
    let _ = it;
    name.starts_with(['.', '$'])
}

fn unquote(typed: &str) -> &str {
    let typed = typed.trim();
    for quote in ['"', '\''] {
        if let Some(path) = typed.strip_prefix(quote).and_then(|it| it.strip_suffix(quote)) {
            return path;
        }
    }
    typed
}

/// What somebody writes as a path, and `~` is their own folder. Names of others in the network are not asked for while one
/// types.
fn written(typed: &str) -> Option<PathBuf> {
    let typed = unquote(typed);
    let path = match typed.strip_prefix('~') {
        Some(rest) => std::env::home_dir()?.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(typed),
    };
    (!is_far(typed) && path.is_absolute()).then_some(path)
}

/// What was pasted, as a path: without its quotes, and out of the address of a file. An address can name the computer: this
/// one, or another one in the network.
fn meant(typed: &str) -> Cow<'_, str> {
    let typed = unquote(typed);
    let host = typed.strip_prefix("file://").and_then(|it| it.split_once('/')).map_or("", |it| it.0);
    let path = if host.eq_ignore_ascii_case("localhost") {
        file_path(&typed.replacen(host, "", 1))
    } else if host.is_empty() || host.contains([':', '~']) {
        // `C:` is no name of a computer.
        file_path(typed)
    } else {
        file_path(typed).map(|it| format!("//{it}"))
    };
    path.map_or(typed.into(), Cow::from)
}

/// A terminal puts this sign before a gap and all else that means something to it: `Tea\ shop`.
fn unmasked(typed: &str) -> String {
    let mut all = typed.chars();
    std::iter::from_fn(|| all.next().and_then(|it| if it == '\\' { all.next() } else { Some(it) })).collect()
}

/// The same in the home of a test.
fn whole<'a>(typed: &'a str, data: &Path) -> Cow<'a, str> {
    let typed = meant(typed);
    #[cfg(any(test, feature = "harness"))]
    if let Some(rest) = typed.strip_prefix('~') {
        return data.join("disk").join(rest.trim_start_matches(['/', '\\'])).to_string_lossy().into_owned().into();
    }
    let _ = data;
    typed
}

/// Where a path leads.
#[derive(Debug, Default)]
pub struct Leads {
    /// The very folder, if it is there.
    pub its: Option<PathBuf>,
    /// Nothing has this path, also no file.
    pub missing: bool,
    /// All that stands there for it.
    pub all: Vec<PathBuf>,
}

/// It is asked beside the window.
pub fn completion(typed: &str, data: &Path, most: usize) -> Leads {
    let typed = &*whole(typed, data);
    let leads = |typed: &str| {
        let its = at(typed);
        // One works in the folder of a file.
        let file = written(typed).filter(|it| its.is_none() && it.is_file());
        let holds = file.and_then(|it| it.parent().map(Path::to_path_buf));
        let missing = its.is_none() && holds.is_none() && !is_share(typed);
        let all = its.iter().cloned().chain(holds).chain(below(typed, most)).collect();
        Leads { its, missing, all }
    };
    let found = leads(typed);
    if cfg!(not(windows)) && found.all.is_empty() && typed.contains('\\') { leads(&unmasked(typed)) } else { found }
}

/// The paths that a disk is asked for and has not answered yet. They outlive the sheet: a disk that is away holds each thread
/// until it is back.
#[derive(Clone, Default)]
pub struct Asked(Arc<Mutex<Vec<Weak<Mutex<PathBuf>>>>>);

/// One of them, until this is dropped.
pub struct Question {
    path: PathBuf,
    /// The folder on the way there that has not answered.
    at: Arc<Mutex<PathBuf>>,
}

impl Asked {
    /// None while so many wait at a folder that this path lies below, or for others beside it.
    pub fn may(&self, typed: &str, data: &Path) -> Option<Question> {
        const MOST: usize = 4;
        let path = written(&whole(typed, data)).unwrap_or_default();
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|it| it.strong_count() > 0);
        let waits = |at: &Path| path.starts_with(at) || path.parent() == at.parent();
        let those = all.iter().filter_map(Weak::upgrade);
        if those.filter(|it| waits(&it.lock().unwrap_or_else(|e| e.into_inner()))).count() >= MOST {
            return None;
        }
        let at = Arc::new(Mutex::new(path.clone()));
        all.push(Arc::downgrade(&at));
        Some(Question { path, at })
    }
}

impl Question {
    /// One folder after the other, so it is known which one does not answer.
    pub fn goes_down(&self) {
        for folder in self.path.ancestors().collect::<Vec<_>>().into_iter().rev() {
            *self.at.lock().unwrap_or_else(|e| e.into_inner()) = folder.into();
            let _ = folder.is_dir();
        }
    }
}

pub fn is_path(typed: &str) -> bool {
    let typed = meant(typed);
    typed.starts_with('~') || Path::new(&*typed).is_absolute()
}

/// Another computer in the network, for Windows. To look there is to sign in there, so nobody does it for what was typed.
pub fn is_share(typed: &str) -> bool {
    cfg!(windows) && is_far(&meant(typed))
}

fn is_far(typed: &str) -> bool {
    typed.starts_with("//") || typed.starts_with("\\\\")
}

/// The folder with this path, if it is there.
pub fn at(typed: &str) -> Option<PathBuf> {
    // Without a slash at its end, so that it is the same one again.
    written(typed).filter(|it| it.is_dir()).map(|it| it.components().collect())
}

/// The folders that a path can go on with.
pub fn below(typed: &str, most: usize) -> Vec<PathBuf> {
    let Some(path) = written(typed) else { return vec![] };
    let typed = unquote(typed);
    let whole = typed == "~" || typed.ends_with(['/', '\\']);
    let begins =
        if whole { String::new() } else { path.file_name().unwrap_or_default().to_string_lossy().to_lowercase() };
    let folder = if whole { Some(&*path) } else { path.parent() };
    let Some(all) = folder.and_then(|it| std::fs::read_dir(it).ok()) else { return vec![] };
    let fits = |it: &std::fs::DirEntry| {
        let name = it.file_name().to_string_lossy().to_lowercase();
        // The list itself says what each one is. To ask for each by its path took seconds in a folder of thousands.
        let folder = || it.file_type().is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && it.path().is_dir());
        name.starts_with(&begins) && folder() && (begins.starts_with('.') || !is_hidden(it, &name))
    };
    let mut all: Vec<PathBuf> = all.flatten().filter(fits).map(|it| it.path().components().collect()).collect();
    all.sort_unstable();
    all.truncate(most);
    all
}

/// Where a folder lies, as one reads it beside its name. Of a long path the end says it.
pub fn lies(path: &str) -> String {
    const LONG: usize = 44;
    let Some(over) = Path::new(path).parent() else { return String::new() };
    let own = std::env::home_dir().and_then(|own| over.strip_prefix(own).ok().map(|rest| Path::new("~").join(rest)));
    let whole = own.as_deref().unwrap_or(over).to_string_lossy();
    let whole = whole.trim_end_matches(['/', '\\']);
    let from = whole.char_indices().rev().nth(LONG).map_or(0, |it| it.0);
    match whole[from..].find(['/', '\\']).filter(|_| from > 0) {
        Some(at) => format!("\u{2026}{}", &whole[from + at..]),
        None => whole.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walked(root: &Path) -> Folders {
        walks(vec![root.into()], Folders::default())
    }

    fn walks(roots: Vec<PathBuf>, before: Folders) -> Folders {
        let mut last = Folders::default();
        walk(roots, before, |it, _| last = it);
        last
    }

    /// A Mac asks the person for each of these, and they only wanted to choose a folder.
    #[test]
    fn nothing_looks_where_the_person_would_be_asked_before_they_work_there() {
        let home = tempfile::tempdir().unwrap();
        for it in [
            "Documents/code/shop/.git",
            "Desktop/shop",
            "Downloads/shop",
            "Pictures/shop",
            "Music/shop",
            "Movies/shop",
            "work/shop",
            "work/Documents/shop",
        ] {
            std::fs::create_dir_all(home.path().join(it)).unwrap();
        }
        let found = |it: &Folders| {
            let below =
                |it: &str| Path::new(it).strip_prefix(home.path()).unwrap().to_string_lossy().replace('\\', "/");
            it.find("shop", 9).into_iter().map(below).collect::<Vec<_>>()
        };
        let mut none = walked(home.path());
        assert_eq!(found(&none), ["work/shop", "work/Documents/shop"], "one that is only called so asks for nothing");
        none.closed.sort();
        assert_eq!(
            none.says(),
            "No match. Nova can search Desktop, Documents and Downloads once you have a session there."
        );
        let known = vec![home.path().join("Documents/code/tea")];
        let some = walks(vec![home.path().into()], Folders { known, ..Folders::default() });
        assert_eq!(
            found(&some),
            ["Documents/code/shop", "work/shop", "work/Documents/shop"],
            "where one project lies the others are"
        );
    }

    #[test]
    fn what_was_refused_is_not_asked_for_again() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("work/shop")).unwrap();
        let refused = HashSet::from([home.path().join("work")]);
        let it = walks(vec![home.path().into()], Folders { refused: refused.clone(), ..Folders::default() });
        assert_eq!((it.find("shop", 9), &it.refused), (vec![], &refused));
    }

    #[test]
    fn a_repository_is_first_and_what_others_made_is_not_there() {
        let disk = tempfile::tempdir().unwrap();
        for it in [
            "taxes/shop",
            "code/my-shop/.git",
            "code/my-shop/src",
            "code/shop/.git",
            "code/node_modules/shop",
            ".hidden/shop",
            "shop papers/old",
        ] {
            std::fs::create_dir_all(disk.path().join(it)).unwrap();
        }
        let all = walked(disk.path());
        let found = |typed: &str| {
            let below =
                |it: &str| Path::new(it).strip_prefix(disk.path()).unwrap().to_string_lossy().replace('\\', "/");
            all.find(typed, 8).into_iter().map(below).collect::<Vec<_>>()
        };
        assert_eq!(found("shop"), ["code/shop", "code/my-shop", "taxes/shop", "shop papers", "shop papers/old"]);
        assert_eq!(found("myshop"), ["code/my-shop"]);
        assert_eq!(found("Shop Pap")[0], "shop papers");
        assert_eq!(found("src"), [""; 0], "one works in all of a repository");
        assert_eq!(found(""), [""; 0]);
    }

    /// On Windows people keep their work in `C:/dev`. On a Mac that is the system's.
    #[test]
    fn right_below_a_disk_only_the_folders_of_this_system_are_left_out() {
        let disk = tempfile::tempdir().unwrap();
        for it in ["me", "disk/dev/shop", "disk/Program Files/shop"] {
            std::fs::create_dir_all(disk.path().join(it)).unwrap();
        }
        let last = walks(vec![disk.path().join("me"), disk.path().join("disk")], Folders::default());
        let found = last.find("shop", 8);
        assert_eq!((found.len(), found[0].contains("dev")), (1, cfg!(windows)), "{found:?}");
    }

    #[test]
    fn a_path_goes_on_with_what_is_there() {
        let disk = tempfile::tempdir().unwrap();
        for it in ["Shop", "shelf", ".secret", "tea"] {
            std::fs::create_dir_all(disk.path().join(it)).unwrap();
        }
        std::fs::write(disk.path().join("sheet.txt"), "").unwrap();
        let root = disk.path().to_string_lossy();
        let names = |typed: &str| {
            below(typed, 8).iter().map(|it| it.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(names(&format!("{root}/")), ["Shop", "shelf", "tea"]);
        assert_eq!(names(&format!("{root}/sh")), ["Shop", "shelf"]);
        assert_eq!(names(&format!("{root}/.s")), [".secret"]);
        assert_eq!(names("//server/share"), [""; 0]);
        assert_eq!(at(&format!("{root}/tea/")), Some(disk.path().join("tea")));
    }

    /// The folder of the system for what is thrown away held 18,866 of them. Each letter of a path through it asked for every one
    /// by its path, and the window stood still for seconds. Now it takes about as long as reading the list. Only Windows opens each
    /// file for that, 77 ms for 3,000; elsewhere it is 7 and nothing one could tell from the rest.
    #[cfg(windows)]
    #[test]
    fn a_path_through_a_folder_of_thousands_asks_for_none_of_them_alone() {
        let disk = tempfile::tempdir().unwrap();
        (0..3_000).for_each(|n| std::fs::create_dir(disk.path().join(format!("it{n}"))).unwrap());
        let typed = format!("{}/", disk.path().display());
        let least = |does: &dyn Fn()| {
            (0..5)
                .map(|_| {
                    let began = Instant::now();
                    does();
                    began.elapsed()
                })
                .min()
                .unwrap()
        };
        let list = least(&|| _ = std::fs::read_dir(disk.path()).unwrap().flatten().map(|it| it.file_name()).count());
        let each =
            least(&|| _ = std::fs::read_dir(disk.path()).unwrap().flatten().filter(|it| it.path().is_dir()).count());
        let took = least(&|| _ = below(&typed, 8));
        println!("the list {list:?}, each of them {each:?}, what a letter takes {took:?}");
        assert!(took < (list + each) / 2, "{took:?}, the list takes {list:?} and each of them {each:?}");
    }

    #[test]
    fn a_long_path_is_told_by_its_end() {
        assert_eq!(lies("/work/shop"), "/work");
        assert_eq!(
            lies("/var/a/very/long/way/down/into/some/corner/of/the/disk/shop"),
            "\u{2026}/long/way/down/into/some/corner/of/the/disk"
        );
    }

    /// As many as a full disk has, and each letter of a word.
    #[test]
    fn a_letter_looks_through_all_of_them_in_a_moment() {
        let path = |n: usize| format!("/home/me/part-{}/work {}/thing_{n}", n % 97, n % 1_009);
        let found = [(0..2_000).map(|n| path(n) + "-shop").collect(), (0..MOST).map(path).collect()];
        let all = Folders { found: found.map(|it| Files::of(String::new(), it)), ..Folders::default() };
        let mut took = vec![];
        for typed in ["t", "th", "thi", "thing", "thing 59", "work", "shop", "nothing"] {
            let began = Instant::now();
            all.find(typed, 8);
            took.push(began.elapsed().as_secs_f64() * 1e3);
        }
        println!("ms for each: {took:.1?}");
        assert!(took.iter().all(|it| *it < 50.0), "{took:.1?}");
    }
}

#[cfg(test)]
mod finder_tests {
    use super::*;
    use crate::tests::Screen;
    use stencil_ui::{InputEvent, Key, Modifiers};

    #[test]
    fn finder_quotes_a_whole_path_with_spaces() {
        let disk = tempfile::tempdir().unwrap();
        let path = disk.path().join("Tea shop");
        std::fs::create_dir(&path).unwrap();
        for quote in ['"', '\''] {
            assert_eq!(at(&format!("{quote}{}{quote}", path.display())), Some(path.clone()));
        }
    }

    #[test]
    fn finder_knows_a_path_however_it_was_pasted() {
        let disk = tempfile::tempdir().unwrap();
        let shop = disk.path().join("Tea shop (old)");
        std::fs::create_dir(&shop).unwrap();
        std::fs::write(shop.join("list.txt"), "").unwrap();
        let leads = |typed: &str| {
            assert!(is_path(typed), "{typed}");
            completion(typed, disk.path(), 8)
        };
        let whole = shop.display().to_string();
        let address = nova_model::files::file_url(&whole);
        assert!(address.contains("Tea%20shop"), "{address}");
        for typed in [&whole, &format!("\"{whole}\""), &format!("{whole}/\n"), &address] {
            assert_eq!(leads(typed).its.as_ref(), Some(&shop), "{typed}");
        }
        // As the terminal of a Mac writes it. On Windows that sign parts folders.
        #[cfg(not(windows))]
        assert_eq!(leads(&whole.replace(' ', "\\ ").replace('(', "\\(")).its.as_ref(), Some(&shop));
        // Nobody works in a file, so the folder is offered, and Enter at once does not open it.
        let file = leads(&shop.join("list.txt").display().to_string());
        assert_eq!((file.its, file.missing, file.all), (None, false, vec![shop]));
    }

    #[test]
    fn finder_knows_whose_computer_the_address_of_a_file_names() {
        let disk = tempfile::tempdir().unwrap();
        let whole = nova_model::files::file_url(&disk.path().display().to_string());
        for name in ["localhost", "LocalHost"] {
            let typed = whole.replacen("file://", &format!("file://{name}"), 1);
            assert!(is_path(&typed) && !is_share(&typed), "{typed}");
            assert_eq!(completion(&typed, disk.path(), 8).its.as_deref(), Some(disk.path()), "{typed}");
        }
        let typed = "file://nowhere.invalid/Tea%20shop";
        assert_eq!((is_path(typed), is_share(typed)), (true, cfg!(windows)));
        assert_eq!((&*meant(typed), written(&meant(typed))), ("//nowhere.invalid/Tea shop", None));
    }

    /// Each path that is asked for holds a thread until its disk is back.
    #[test]
    fn finder_asks_a_disk_that_is_away_for_no_more_than_four_paths_at_once() {
        let (disk, asked) = (tempfile::tempdir().unwrap(), Asked::default());
        let may = |path: &str| asked.may(&disk.path().join(path).display().to_string(), disk.path());
        let mut held: Vec<_> = ["away/t", "away/te", "away/tea", "away/tea-old"].map(|it| may(it).unwrap()).into();
        assert!(may("away/tea-older").is_none());
        assert!(may("work/tea").is_some(), "another disk answers");
        // One came back.
        held.pop();
        assert!(may("away/tea-older").is_some());
        // It is the folder itself that does not answer, wherever in it one goes.
        held.iter().for_each(|it| *it.at.lock().unwrap() = disk.path().join("away"));
        held.push(may("away").unwrap());
        assert!(may("away/work/deep/tea").is_none() && may("work/tea").is_some());
    }

    /// To look at one can bring the name and the password of the person to that computer.
    #[cfg(windows)]
    #[test]
    fn finder_leads_to_the_explorer_for_a_folder_in_the_network() {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.press("#new-project");
        s.does(InputEvent::Text(r"\\nowhere.invalid\shop".into()));
        s.until("where to", |s| s.says(".models-none") == "Choose this folder in Explorer.");
        assert_eq!(s.says(".folder-row.on .folder-name"), "Choose in Explorer");
    }

    #[test]
    fn a_repository_is_as_recent_as_what_was_staged_or_committed_in_it() {
        let disk = tempfile::tempdir().unwrap();
        // Each is as new as it was made, and the first two were worked in since.
        for name in ["staged", "committed", "copy", "newest"] {
            std::fs::create_dir_all(disk.path().join(name)).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        let later = |file: &str, minutes: u64| {
            let file = disk.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let it = std::fs::File::create(file).unwrap();
            it.set_modified(SystemTime::now() + Duration::from_secs(60 * minutes)).unwrap();
        };
        later("staged/.git/index", 5);
        later("committed/.git/logs/HEAD", 9);
        // In a copy of a repository it is a file.
        std::fs::write(disk.path().join("copy/.git"), "gitdir: elsewhere").unwrap();
        std::fs::create_dir(disk.path().join("newest/.git")).unwrap();
        let mut found = Folders::default();
        walk(vec![disk.path().into()], Folders::default(), |it, _| found = it);
        let all: Vec<_> = found.recent(8).map(|it| names(it).next().unwrap().to_owned()).collect();
        assert_eq!(all[..2], ["committed", "staged"]);
        assert_eq!(all.len(), 4, "{all:?}");
    }

    #[test]
    fn finder_says_when_documents_was_refused_and_finds_the_rest() {
        let disk = tempfile::tempdir().unwrap();
        for path in ["Documents/hidden", "work/visible"] {
            std::fs::create_dir_all(disk.path().join(path)).unwrap();
        }
        let refused = HashSet::from([disk.path().join("Documents")]);
        let mut found = Folders::default();
        let known = vec![disk.path().join("Documents")];
        walk(vec![disk.path().into()], Folders { refused, known, ..Default::default() }, |it, _| found = it);
        assert_eq!(found.find("visible", 1).len(), 1);
        assert!(found.find("hidden", 1).is_empty());
        assert_eq!(found.says(), "No access to Documents.");
    }

    #[test]
    fn finder_says_that_documents_is_closed_only_where_a_name_is_not_found() {
        let mut s = Screen::with(|data| std::fs::create_dir_all(data.join("disk/code/shop/.git")).unwrap());
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        crate::left::change::list(&mut s.window.nova, crate::float::Under::Point(60.0, 150.0));
        s.run(200.0);
        s.choose("Open folder");
        s.until("the disk was walked", |s| s.window.nova.see::<Folders>().done.is_some());
        s.window.nova.my::<Folders>().denied = true;
        s.run(64.0);
        assert!(s.says(".folders").contains("shop") && s.all(".models-none").is_empty(), "{}", s.says(".folders"));
        s.types("nowhere");
        assert_eq!(s.says(".models-none"), "No access to Documents.");
        s.takes_all();
        s.does(InputEvent::Text("~/nowhere".into()));
        s.until("the disk answers", |s| s.says(".models-none") == "This folder doesn't exist.");
    }

    /// The hand is on Enter while the first walk through the disk goes on.
    #[test]
    fn finder_opens_by_enter_only_what_a_picture_lit() {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.press("#new-project");
        s.until("the disk was walked", |s| s.window.nova.see::<Folders>().done.is_some());
        s.window.nova.my::<Folders>().walks = true;
        s.types("invoices");
        assert_eq!(s.says(".models-none"), "Searching.");
        assert!(s.all(".folder-row.on").is_empty(), "only the way of the system stands there, and nobody chose it");
        let enter = |s: &mut Screen| {
            let (key, mods) = (Key::Enter, Modifiers::default());
            s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
            s.does(InputEvent::KeyUp { key, mods, physical: Default::default() });
        };
        // It comes, and no picture was drawn since.
        let invoices = s.folder().join("invoices");
        std::fs::create_dir(&invoices).unwrap();
        let invoices = invoices.display().to_string();
        let found = [vec![invoices], vec![]].map(|all| Files::of(String::new(), all));
        *s.window.nova.my::<Folders>() = Folders { found, walks: true, ..Folders::default() };
        enter(&mut s);
        assert_eq!(s.says(".folder-row.on .folder-name"), "invoices", "now one sees it");
        assert!(s.window.nova.take_dialogs().is_empty());
        enter(&mut s);
        s.until("the folder", |s| {
            s.window.nova.here().is_some_and(|id| s.window.nova.desk.paper(id).project == Some("invoices"))
        });
    }

    /// The disk says only after the first picture that the folder of the session is gone, and that one was lit.
    #[test]
    fn finder_lights_the_next_one_when_a_line_goes_away_that_nobody_chose() {
        use crate::talk::projects::{begin, is_gone};
        for by_key in [false, true] {
            let mut s = Screen::new();
            s.until("the engine", |s| s.window.nova.desk.nova().is_some());
            let thing = s.window.nova.here().unwrap();
            for name in ["third", "second", "first"] {
                let folder = s.folder().join(name);
                std::fs::create_dir(&folder).unwrap();
                begin(&mut s.window.nova, thing, &folder);
                s.until("its project", |s| s.window.nova.desk.projects().iter().any(|it| it.name == name));
            }
            // Until this test says so the disk has not answered.
            is_gone(&mut s.window.nova, &[]);
            s.run(300.0);
            s.press(&format!("#project-{thing}"));
            s.run(300.0);
            let lit = |s: &Screen| s.each(".folder-row.on .folder-name");
            assert_eq!(lit(&s), ["first"]);
            let gone = if by_key {
                s.key(Key::Down, Modifiers::default());
                lit(&s).concat()
            } else {
                "first".into()
            };
            is_gone(&mut s.window.nova, &[&gone]);
            s.run(64.0);
            assert!(!s.each(".folders .folder-name").contains(&gone));
            if by_key {
                assert!(lit(&s).is_empty(), "somebody went to that one, and to no other");
                continue;
            }
            let next = lit(&s).concat();
            assert!(["second", "third"].contains(&&*next), "one sees where Enter goes: {next:?}");
            s.key(Key::Enter, Modifiers::default());
            s.until("the next folder", |s| s.window.nova.desk.paper(thing).project == Some(&*next));
        }
    }

    #[test]
    fn finder_keeps_to_its_eight_and_the_newest_is_first_until_a_key_is_at_the_list() {
        let mut s = Screen::with(|data| std::fs::create_dir_all(data.join("disk/a/.git")).unwrap());
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        crate::left::change::list(&mut s.window.nova, crate::float::Under::Point(60.0, 150.0));
        s.run(200.0);
        s.choose("Open folder");
        s.until("the disk was walked", |s| s.window.nova.see::<Folders>().done.is_some());
        let comes = |s: &mut Screen, names: &[&str]| {
            let all = names.iter().map(|it| s.folder().join("disk").join(it).display().to_string()).collect();
            let found = [all, vec![]].map(|all| Files::of(String::new(), all));
            *s.window.nova.my::<Folders>() = Folders { found, walks: true, ..Folders::default() };
            s.run(64.0);
            (s.each(".sheet:not(.bye) .folders-all .folder-name"), s.says(".folder-row.on .folder-name"))
        };
        let first = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let then = ["z", "y", "x", "w", "v", "u", "t", "s", "a", "b"];
        assert_eq!(comes(&mut s, &first), (first.map(String::from).to_vec(), "a".into()));
        // What is lit is among them, whatever came before it.
        let (all, lit) = comes(&mut s, &then);
        assert_eq!((all.concat(), &*lit), ("zyxwvuta".to_owned(), "a"));
        s.key(Key::Up, Modifiers::default());
        let (all, lit) = comes(&mut s, &["new", "z", "y", "a"]);
        assert_eq!((all.concat(), &*lit), ("zyxwvuta".to_owned(), "t"));
    }

    #[test]
    fn finder_in_the_list_shows_recent_repositories_and_opens_a_folder_by_key() {
        let mut s = Screen::with(|data| {
            let root = data.join("disk");
            for (name, seconds) in [("a-old", 10), ("z-latest", 50)] {
                let path = root.join("Documents/GitHub").join(name);
                std::fs::create_dir_all(path.join(".git")).unwrap();
                #[cfg(unix)]
                std::fs::File::open(path)
                    .unwrap()
                    .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
                    .unwrap();
                #[cfg(windows)]
                let _ = seconds;
            }
            std::fs::create_dir_all(root.join("plain")).unwrap();
        });
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.window.ui.set_viewport(860.0, 700.0, 2.0);
        s.run(100.0);
        crate::left::change::list(&mut s.window.nova, crate::float::Under::Point(60.0, 150.0));
        s.run(200.0);
        s.choose("Open folder");
        s.run(200.0);
        assert!(s.window.nova.take_dialogs().is_empty());
        // The first time they stand as they are found, and then in their order.
        s.until("Documents", |s| s.says(".folders").contains("z-latest") && s.says(".folders").contains("a-old"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        crate::left::change::list(&mut s.window.nova, crate::float::Under::Point(60.0, 150.0));
        s.run(200.0);
        s.choose("Open folder");
        s.run(200.0);
        let rows = s.each(".sheet:not(.bye) .folder-name");
        #[cfg(unix)]
        assert_eq!(rows[..2], ["z-latest", "a-old"]);
        assert_eq!(
            rows.last().unwrap(),
            if cfg!(target_os = "macos") { "Choose in Finder" } else { "Choose in Explorer" }
        );
        // The glass is as wide as what is in it, and in the middle, also in the least window.
        for wide in [860.0, 480.0] {
            s.window.ui.set_viewport(wide, 700.0, 2.0);
            s.run(300.0);
            let [glass, inside] = [".sheet:not(.bye)", ".folders"].map(|it| {
                let node = s.one(it);
                s.rect(node)
            });
            assert!((glass[0] - inside[0]).abs() < 1.0 && (glass[2] - inside[2]).abs() < 1.0, "{glass:?} {inside:?}");
            assert!(glass[0] >= 8.0 && (glass[0] * 2.0 + glass[2] - wide).abs() < 1.0, "{wide}: {glass:?}");
        }
        s.types("latest");
        assert_eq!(s.each(".folder-name")[0], "z-latest");
        s.takes_all();
        s.does(InputEvent::Text("\"~/Documents/GitHub/a-old\"".into()));
        s.until("the pasted path", |s| s.each(".folder-name")[0] == "a-old");
        s.key(Key::Enter, Modifiers::default());
        s.until("the project", |s| {
            s.window.nova.here().is_some_and(|id| s.window.nova.desk.paper(id).project == Some("a-old"))
        });
    }

    #[test]
    fn finder_keys_use_the_displayed_results_among_thousands() {
        let mut s = Screen::new();
        let root = s.folder().join("many");
        std::fs::create_dir(&root).unwrap();
        for n in 0..5000 {
            std::fs::create_dir(root.join(format!("choice{n:04}"))).unwrap();
        }
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        s.press("#new-project");
        s.does(InputEvent::Text(format!("{}/choice", root.display())));
        s.until("matches", |s| s.says(".folders").contains("choice0001"));
        assert!(s.all(".folder-one").len() <= 9);
        std::fs::rename(root.join("choice0000"), root.join("other")).unwrap();
        // None is called just that, so the first key goes to the first line.
        assert!(s.all(".folder-row.on").is_empty());
        for name in ["choice0000", "choice0001"] {
            s.key(Key::Down, Modifiers::default());
            assert_eq!(s.says(".folder-row.on .folder-name"), name);
        }
    }
}
