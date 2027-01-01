//! Which repository a folder is, so that another computer finds its own folder of the same one. Two are the same when they
//! came from the same address, however it is written. One that came from nowhere is known by its first commit.

use nova_changes::Program;
use nova_model::{NoCode, afar::Repo};
use nova_store::Result;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use super::refuse;

/// A branch with all that led to it can weigh this much.
pub const MOST: u64 = 1 << 30;

fn git(folder: &Path) -> Option<Program> {
    Some(Program::new(nova_changes::find("git")?, folder))
}

/// Host and path of an address, and the address without what somebody signs in with. Nothing for a folder of this computer,
/// which is another one elsewhere.
pub fn address(it: &str) -> Option<(String, String)> {
    let it = it.trim();
    let (way, rest) = match it.split_once("://") {
        Some((way, rest)) => (way.to_lowercase(), rest),
        None => {
            // `git@host:path`. With one letter before the colon it is a disk of Windows.
            let (host, path) = it.split_once(':')?;
            if host.contains('/') || host.contains('\\') || host.len() < 2 || path.is_empty() {
                return None;
            }
            (String::new(), it)
        }
    };
    if !["", "https", "http", "ssh", "git"].contains(&&*way) {
        return None;
    }
    let (place, path) = if way.is_empty() { rest.split_once(':')? } else { rest.split_once('/')? };
    let (who, host) = place.rsplit_once('@').map_or(("", place), |(who, host)| (who, host));
    // The name before `@` belongs to the way over ssh. A password or a key never goes along.
    let who = if way.is_empty() || way == "ssh" { who.split(':').next().unwrap_or_default() } else { "" };
    let name = host.split(':').next().unwrap_or_default().to_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    let fine = |it: &str| it.bytes().all(|b| b.is_ascii_graphic()) && !it.contains(['?', '#', '\\']);
    if name.is_empty() || path.is_empty() || name.starts_with('-') || who.starts_with('-') || !fine(host) || !fine(path)
    {
        return None;
    }
    // These make no difference between large and small letters.
    let same = ["github.com", "gitlab.com", "bitbucket.org"].contains(&&*name);
    let is = format!("{name}/{}", if same { path.to_lowercase() } else { path.to_owned() });
    let at = if who.is_empty() { host.to_owned() } else { format!("{who}@{host}") };
    let whole = if way.is_empty() { format!("{at}:{path}.git") } else { format!("{way}://{at}/{path}.git") };
    Some((is, whole))
}

/// The repository in which this folder lies. Nothing when it is none, or has no commit yet and came from nowhere.
pub fn of(folder: &Path) -> Option<Repo> {
    let git = git(folder).filter(|_| folder.is_dir())?;
    let word = |args: &[&str]| git.word(args).ok().filter(|it| !it.is_empty());
    let top = PathBuf::from(word(&["rev-parse", "--show-toplevel"])?);
    let from = word(&["remote", "get-url", "origin"]).or_else(|| {
        let first = word(&["remote"])?.lines().next()?.to_owned();
        word(&["remote", "get-url", &first])
    });
    let (is, address) = match from.as_deref().and_then(address) {
        Some(it) => it,
        None => {
            let first = word(&["rev-list", "--max-parents=0", "HEAD"])?.lines().last()?.to_owned();
            (format!("commit/{first}"), String::new())
        }
    };
    let own = address.rsplit(['/', ':']).next().map(|it| it.trim_end_matches(".git").to_owned());
    let name = own.filter(|it| !it.is_empty()).or_else(|| Some(top.file_name()?.to_string_lossy().into_owned()))?;
    Some(Repo { is, address, name, branch: crate::place::branch(folder), commit: word(&["rev-parse", "HEAD"]) })
}

/// A file that is gone again whatever happens.
pub struct Bundle(pub PathBuf);

impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Bundle {
    pub fn new(folder: &Path) -> std::io::Result<Self> {
        let folder = folder.join("brought");
        std::fs::create_dir_all(&folder)?;
        Ok(Self(folder.join(format!(".{}.bundle", Uuid::now_v7().simple()))))
    }
}

/// The branch with all that led to it, in one file. True: something there is in no commit, and stays here.
pub fn packs(folder: &Path, repo: &Repo, into: &Bundle) -> Result<bool> {
    let Some(git) = git(folder) else { return refuse(NoCode::Failed, "There is no git on this computer.") };
    let Some(branch) = &repo.branch else {
        return refuse(NoCode::Invalid, "This project is on no branch now, so there is none to bring.");
    };
    let whole = git.word(&["rev-parse", "--is-shallow-repository"])?;
    if whole == "true" {
        return refuse(
            NoCode::Invalid,
            "This project has only a part of its history here, so it cannot be brought. Clone it on that computer.",
        );
    }
    git.run(&["bundle", "create", "-q", &into.0.to_string_lossy(), &format!("refs/heads/{branch}")], b"")?;
    Ok(!git.run(&["status", "--porcelain"], b"")?.is_empty())
}

/// Whether all that lies in this folder lay in it when that commit was brought, or was pushed since. What git leaves out
/// counts too: nobody else has it.
pub fn is_as_brought(folder: &Path, commit: &str) -> bool {
    let Some(git) = git(folder) else { return false };
    let none = |args: &[&str]| git.word(args).is_ok_and(|it| it.is_empty());
    let own = ["rev-list", "--max-count=1", "--all", "--reflog", "HEAD", "--not", commit, "--remotes"];
    // A copy of a helper is a second one.
    let is_alone = git
        .word(&["worktree", "list", "--porcelain"])
        .is_ok_and(|it| it.lines().filter(|it| it.starts_with("worktree ")).count() == 1);
    is_alone && none(&["status", "--porcelain", "--untracked-files=all", "--ignored"]) && none(&own)
}

/// Where one can fetch from it, when that is an address and no command.
pub fn came_from(folder: &Path, repo: &Repo) -> Result<()> {
    let Some((is, whole)) = address(&repo.address) else { return Ok(()) };
    let Some(git) = git(folder).filter(|_| (is, &whole) == (repo.is.clone(), &repo.address)) else { return Ok(()) };
    git.run(&["remote", "add", "origin", &whole], b"").map(drop).map_err(Into::into)
}

/// A folder that was brought goes, all at once for whoever looks. False: a program works in it.
pub fn takes_away(home: &Path, folder: &Path) -> bool {
    let all = home.join("brought");
    let is_one = folder.parent() == Some(&all) && std::fs::symlink_metadata(folder).is_ok_and(|it| it.is_dir());
    let away = all.join(format!(".{}{AWAY}", Uuid::now_v7().simple()));
    if !is_one || std::fs::rename(folder, &away).is_err() {
        return false;
    }
    let _ = std::fs::remove_dir_all(away);
    true
}

/// What was left of those when Nova ended in the middle.
pub fn sweeps(home: &Path) {
    clears(home, AWAY);
}

/// What `Shelf::unpacks` left when Nova was ended in the middle. Only while nobody unpacks.
pub fn sweeps_halves(home: &Path) {
    clears(home, ".half");
}

fn clears(home: &Path, end: &str) {
    let Ok(all) = std::fs::read_dir(home.join("brought")) else { return };
    for it in all.flatten().filter(|it| it.file_name().to_string_lossy().ends_with(end)) {
        let _ = std::fs::remove_dir_all(it.path());
    }
}

const AWAY: &str = ".gone";

/// The first folder in this one that is free for a project of this name: `shop`, else `shop-2`.
pub fn free(all: &Path, name: &str) -> Option<PathBuf> {
    let letters = |c: char| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' };
    let name: String = name.chars().map(letters).take(60).collect();
    let name = name.trim_matches(['.', '-']);
    let name = if name.is_empty() { "project" } else { name };
    let mut names = std::iter::once(name.to_owned()).chain((2..1_000).map(|n| format!("{name}-{n}")));
    names.find_map(|it| Some(all.join(it)).filter(|at| std::fs::symlink_metadata(at).is_err()))
}

/// This folder gets a name of its own in there, and nothing that another one put there is touched. Gives where it lies.
pub fn settles(half: &Path, all: &Path, name: &str) -> Result<PathBuf> {
    for _ in 0..100 {
        let Some(to) = free(all, name) else { break };
        // Only one can make it, so the name is taken from here on.
        match std::fs::create_dir(&to) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
        // Windows puts nothing in the place of a folder.
        if cfg!(windows) && std::fs::remove_dir(&to).is_err() {
            continue;
        }
        match nova_first::patient(|| std::fs::rename(half, &to)) {
            Ok(()) => return Ok(to),
            // Somebody put something in there in between.
            Err(_) if std::fs::read_dir(&to).is_ok_and(|mut it| it.next().is_some()) => {}
            Err(e) => {
                // On Windows it is not this one's any more.
                if !cfg!(windows) {
                    let _ = std::fs::remove_dir(&to);
                }
                return Err(e.into());
            }
        }
    }
    refuse(NoCode::Failed, "There is no free name for it.")
}

/// What came lies in a folder of its own from now on. Gives where, and its commit.
pub fn unpacks(home: &Path, repo: &Repo, from: &Bundle) -> Result<(PathBuf, String)> {
    fn no<T>() -> Result<T> {
        refuse(NoCode::Invalid, "This branch cannot be brought there.")
    }
    let Some(branch) = &repo.branch else { return no() };
    let Some(git) = git(home) else { return refuse(NoCode::Failed, "There is no git on that computer.") };
    // Nothing that another computer says is an option of git here.
    if branch.starts_with('-') || git.run(&["check-ref-format", &format!("refs/heads/{branch}")], b"").is_err() {
        return no();
    }
    let from_there = address(&repo.address);
    if !repo.address.is_empty() && from_there.as_ref().is_none_or(|it| it.0 != repo.is || it.1 != repo.address) {
        return no();
    }
    let all = home.join("brought");
    std::fs::create_dir_all(&all)?;
    let folder = loop {
        let Some(it) = free(&all, &repo.name) else { return no() };
        // Only one can make it. Whoever comes at the same moment takes the next name.
        match std::fs::create_dir(&it) {
            Ok(()) => break it,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    };
    let done = (|| {
        let there = Program::new(nova_changes::find("git").unwrap_or_default(), &folder);
        there.run(&["init", "-q"], b"")?;
        // Without a clone: Nova lets git open no address that is a file.
        let heads = there.word(&["bundle", "unbundle", &from.0.to_string_lossy()])?;
        let whole = format!("refs/heads/{branch}");
        let head = heads.lines().filter_map(|it| it.split_once(' ')).find(|it| it.1 == whole);
        let Some((commit, _)) = head else { return no() };
        there.run(&["update-ref", &whole, commit], b"")?;
        there.run(&["symbolic-ref", "HEAD", &whole], b"")?;
        there.run(&["reset", "-q", "--hard"], b"")?;
        if !repo.address.is_empty() {
            there.run(&["remote", "add", "origin", &repo.address], b"")?;
        }
        Ok(commit.to_owned())
    })();
    match done {
        Ok(commit) => Ok((folder, commit)),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Two that come at the same moment never share a folder, for who fails takes its own away again.
    #[test]
    fn each_that_is_brought_has_a_folder_of_its_own() {
        let home = tempfile::tempdir().unwrap();
        let from = home.path().join("from");
        std::fs::create_dir_all(&from).unwrap();
        let git = |args: &[&str]| git(&from).unwrap().run(args, b"").unwrap();
        git(&["init", "-q"]);
        git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(&["-c", "user.name=x", "-c", "user.email=x", "commit", "-q", "--allow-empty", "-m", "x"]);
        let bundle = Bundle(home.path().join("bundle"));
        git(&["bundle", "create", "-q", &bundle.0.to_string_lossy(), "main"]);
        let repo = of(&from).unwrap();
        for _ in 0..12 {
            let at_once = std::sync::Barrier::new(12);
            let all: Vec<_> = std::thread::scope(|s| {
                let one = || {
                    at_once.wait();
                    unpacks(home.path(), &repo, &bundle).map(|it| it.0)
                };
                let all: Vec<_> = (0..12).map(|_| s.spawn(one)).collect();
                all.into_iter().map(|it| it.join().unwrap().unwrap()).collect()
            });
            let apart: std::collections::HashSet<_> = all.iter().collect();
            assert_eq!(apart.len(), all.len(), "{all:?}");
        }
    }

    /// Only what lies nowhere else keeps a folder that was brought.
    #[test]
    fn what_was_brought_is_known_from_what_came_after() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("brought/shop");
        std::fs::create_dir_all(&folder).unwrap();
        let git = |args: &[&str]| git(&folder).unwrap().word(args).unwrap();
        git(&["init", "-q"]);
        let commits = |words: &str| {
            let who = ["-c", "user.name=x", "-c", "user.email=x", "-c", "commit.gpgsign=false"];
            git(&[&who[..], &["commit", "-q", "-am", words]].concat());
            git(&["rev-parse", "HEAD"])
        };
        std::fs::write(folder.join("till.txt"), "one").unwrap();
        std::fs::write(folder.join(".gitignore"), "*.log").unwrap();
        git(&["add", "."]);
        let commit = commits("one");
        let is = || is_as_brought(&folder, &commit);
        assert!(is());
        // Git leaves it out, and it is only here.
        std::fs::write(folder.join("own.log"), "x").unwrap();
        assert!(!is());
        std::fs::remove_file(folder.join("own.log")).unwrap();
        std::fs::write(folder.join("till.txt"), "two").unwrap();
        assert!(!is());
        let own = commits("two");
        assert!(!is());
        // On no branch any more, and still nowhere else.
        git(&["reset", "-q", "--hard", &commit]);
        assert!(!is());
        // It was pushed.
        git(&["update-ref", "refs/remotes/origin/own", &own]);
        assert!(is());
        assert!(!takes_away(home.path(), home.path()), "only what lies in there");
        assert!(takes_away(home.path(), &folder) && !folder.exists());
    }

    #[test]
    fn one_repository_has_many_addresses_and_no_password_goes_along() {
        let all = [
            "https://github.com/Acme/Shop.git",
            "https://somebody:secret@github.com/acme/shop",
            "git@github.com:acme/shop.git",
            "ssh://git@github.com:22/acme/shop.git",
            "git://GitHub.com/acme/shop/",
        ];
        for it in all {
            let (is, whole) = address(it).unwrap();
            assert_eq!(is, "github.com/acme/shop", "{it}");
            assert!(!whole.contains("secret"), "{whole}");
            assert_eq!(address(&whole).unwrap(), (is, whole.clone()), "written once, it stays");
        }
        assert_ne!(address("https://example.com/a/Shop").unwrap().0, address("https://example.com/a/shop").unwrap().0);
        for none in ["/home/me/shop", "C:\\work\\shop", "C:/work/shop", "file:///shop", "../shop", "", "ext::sh -c x"] {
            assert_eq!(address(none), None, "{none}");
        }
        assert_eq!(address("ssh://-oProxyCommand=x/shop"), None);
    }
}
