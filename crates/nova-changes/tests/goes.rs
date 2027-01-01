//! Where a branch goes, asked as it was asked until now: one git for each question. Nova's answer has to be the same word for word.
#![allow(clippy::unwrap_used)]

#[path = "../examples/starts.rs"]
#[allow(dead_code)]
mod starts;

use crate::world;

use nova_changes::find;
use nova_model::changes::*;
use std::{collections::BTreeMap, fs, process::Command};
use world::*;

/// One question, one git. Nothing when it says no.
struct Asks<'a>(&'a World);

impl Asks<'_> {
    fn word(&self, args: &[&str]) -> Option<String> {
        let said = Command::new(find("git").unwrap()).args(args).current_dir(&self.0.root).output().unwrap();
        let word = String::from_utf8_lossy(&said.stdout).trim_end_matches(['\n', '\r']).to_owned();
        said.status.success().then_some(word)
    }

    fn some(&self, args: &[&str]) -> Option<String> {
        self.word(args).filter(|it| !it.is_empty())
    }

    fn head(&self) -> Option<String> {
        self.some(&["rev-parse", "--verify", "--quiet", "HEAD"])
    }

    fn branch(&self) -> Option<String> {
        self.some(&["symbolic-ref", "--quiet", "--short", "HEAD"])
    }

    fn commit(&self, name: &str) -> bool {
        self.some(&["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).is_some()
    }

    fn remote(&self, branch: &str) -> Option<String> {
        let setting = |name: &str| self.some(&["config", "--get", name]);
        let set = setting(&format!("branch.{branch}.pushRemote"))
            .or_else(|| setting("remote.pushDefault"))
            .or_else(|| setting(&format!("branch.{branch}.remote")).filter(|r| r != "."));
        let all = self.word(&["remote"])?;
        let has = |name: &str| all.lines().any(|r| r == name);
        set.filter(|r| has(r))
            .or_else(|| has("origin").then(|| "origin".into()))
            .or_else(|| all.lines().next().map(str::to_owned))
    }

    fn main_of(&self, remote: &str) -> Option<String> {
        let head = self.word(&["symbolic-ref", "--quiet", "--short", &format!("refs/remotes/{remote}/HEAD")]);
        let named = head.and_then(|h| Some(h.strip_prefix(remote)?.strip_prefix('/')?.to_owned()));
        let known = |b: &&&str| self.commit(&format!("refs/remotes/{remote}/{b}"));
        named.or_else(|| ["main", "master"].iter().find(known).map(|b| (*b).to_owned()))
    }

    fn log(&self, which: &[&str]) -> Vec<String> {
        let log = self.word(&[&["log", "--format=%s", "-n", "50"], which].concat()).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn goes_out(&self) -> Option<GoesOut> {
        let head = self.head()?;
        let mut it = GoesOut { head: head.clone(), ..GoesOut::default() };
        let not = |mut it: GoesOut, why: &str| {
            it.no = Some(why.into());
            Some(it)
        };
        let Some(here) = self.branch() else {
            return not(it, "No branch is chosen in this folder, so there is nothing to send.");
        };
        let Some(remote) = self.remote(&here) else {
            return not(it, "This repository has no other place to send to. Add a remote first.");
        };
        it.remote.clone_from(&remote);
        let there = format!("refs/remotes/{remote}/{here}");
        let without = if self.commit(&there) { there } else { format!("--remotes={remote}") };
        it.push = Some(self.log(&["HEAD", "--not", &without]));
        let Some(into) = self.main_of(&remote) else {
            return not(
                it,
                "Nova does not know yet which branch a pull request would go into. Fetch once, then look again.",
            );
        };
        it.into.clone_from(&into);
        let new = format!("refs/remotes/{remote}/{into}..{head}");
        let all = self.log(&[&new]);
        it.to = if here == into { format!("{}-{}", slug(all.first()), &head[..7]) } else { here };
        it.title = all.last().cloned().unwrap_or_default();
        it.text = match all.len() {
            1 => self.word(&["log", "-1", "--format=%b", &head]).unwrap_or_default().trim().to_owned(),
            _ => all.iter().rev().map(|c| format!("- {c}\n")).collect(),
        };
        if all.is_empty() {
            return not(it, "Everything here is already there. Commit something first.");
        }
        let sent = format!("refs/remotes/{remote}/{}", it.to);
        it.commits = if self.commit(&sent) { self.log(&[&new, "--not", &sent]) } else { all };
        Some(it)
    }

    /// The commit where this branch left the one it came from.
    fn left_from(&self) -> Option<String> {
        let (head, here) = (self.head()?, self.branch()?);
        let far = self.remote(&here).and_then(|r| Some(format!("refs/remotes/{r}/{}", self.main_of(&r)?)));
        let near = ["main", "master"].iter().filter(|b| **b != here).map(|b| format!("refs/heads/{b}"));
        let from = far.into_iter().chain(near).find(|b| self.commit(b))?;
        self.some(&["merge-base", &head, &from])
    }
}

fn slug(words: Option<&String>) -> String {
    let words = words.map_or("change", String::as_str).chars().take(60).collect::<String>().to_ascii_lowercase();
    let words: Vec<&str> = words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|it| !it.is_empty()).collect();
    if words.is_empty() { "change".into() } else { words.join("-") }
}

/// Both ways, and what a person reads.
fn same(w: &World, what: &str) {
    let (asks, look) = (Asks(w), w.look(Span::Folder));
    assert_eq!(look.branch, asks.branch(), "{what}");
    assert_eq!(look.out, asks.goes_out(), "{what}");
    let (left, branch) = (asks.left_from(), w.book.look(w.thing, Span::Branch, ""));
    assert_eq!(branch.is_ok(), left.is_some(), "{what}");
    if let (Ok(look), Some(left)) = (branch, left) {
        let theirs = asks.word(&["diff", "--name-only", "--no-renames", "-z", &left]).unwrap();
        let mut theirs: Vec<_> = theirs.split_terminator('\0').collect();
        let mut mine: Vec<_> = look.files.iter().map(|it| &*it.path).collect();
        theirs.sort_unstable();
        mine.sort_unstable();
        assert_eq!(mine, theirs, "{what}");
    }
}

/// Each line is one git. After each of them both ways are asked, in the same book: what it remembers from before has to go.
fn after_each(w: &World, lines: &[&[&str]]) {
    same(w, "at the beginning");
    for (n, line) in lines.iter().enumerate() {
        // It was so for a while, and Nova has seen it: then it does not ask for the branches again.
        starts::settles(&w.root);
        _ = w.book.look(w.thing, Span::Folder, "");
        let _ = Asks(w).word(line);
        // A question in the old way is about 40 starts of git, and one takes long there. `rows.rs` compares all of it.
        if !cfg!(windows) || n % 6 == 0 || n + 1 == lines.len() {
            same(w, &format!("{line:?}"));
        }
    }
}

fn far(w: &World, name: &str) {
    let at = w.room.path().join(format!("far-{}", name.replace('/', "-")));
    run(w.room.path(), &["init", "-q", "--bare", "-b", "main", &at.to_string_lossy()]);
    w.git(&["remote", "add", name, &at.to_string_lossy()]);
}

const EMPTY: [&str; 4] = ["commit", "-q", "--allow-empty", "-m"];

fn commit(words: &str) -> Vec<&str> {
    EMPTY.into_iter().chain([words]).collect()
}

/// A second work tree of a repository has names of its own.
#[test]
fn a_name_that_only_this_work_tree_has() {
    let w = World::new();
    far(&w, "origin");
    w.git(&["push", "-q", "origin", "main"]);
    let second = w.room.path().join("second");
    w.git(&["worktree", "add", "-q", "-b", "worktree/a", &second.to_string_lossy()]);
    let shelf = shelf(w.room.path(), None);
    let second = World { book: shelf.book(&second).unwrap(), root: second, thing: w.thing, room: w.room };
    after_each(&second, &[&["update-ref", "refs/worktree/a", "HEAD"], &["update-ref", "-d", "refs/worktree/a"]]);
}

/// Some disks count only whole seconds. What changed just now can change again, and its file looks as before.
#[test]
fn a_branch_that_changes_twice_in_one_moment() {
    let w = World::new();
    far(&w, "origin");
    w.git(&["push", "-q", "origin", "main"]);
    w.git(&commit("One"));
    w.git(&commit("Two"));
    let file = w.root.join(".git/refs/remotes/origin/main");
    w.git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    let time = fs::metadata(&file).unwrap().modified().unwrap();
    same(&w, "the first time");
    w.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
    same(&w, "the second time");
}

#[test]
fn a_branch_from_its_first_commit_to_its_last() {
    let w = World::new();
    same(&w, "without a remote");
    far(&w, "origin");
    let many: Vec<String> = (0..55).map(|n| format!("Commit {n}")).collect();
    let mut lines: Vec<Vec<&str>> = vec![
        vec!["push", "-q", "origin", "main"],
        commit("On main"),
        vec!["switch", "-qc", "feature/pay"],
        commit("One\n\nwith a body\n\nof two parts"),
        commit("  Spaces  \nand a second line\n\nbody"),
        vec!["push", "-q", "origin", "feature/pay"],
        commit("Not sent: f\u{fc}r \u{65e5}\u{672c}"),
        vec!["pack-refs", "--all"],
        vec!["gc", "-q"],
        // The same name in other places: git makes the short one longer then.
        vec!["tag", "feature/pay"],
        vec!["tag", "-d", "feature/pay"],
        vec!["branch", "origin/main"],
        vec!["remote", "set-head", "origin", "main"],
        vec!["tag", "origin/main"],
        vec!["branch", "-D", "origin/main"],
        vec!["tag", "-d", "origin/main"],
        vec!["update-ref", "refs/feature/pay", "HEAD"],
        vec!["update-ref", "-d", "refs/feature/pay"],
        vec!["commit", "-q", "--amend", "--allow-empty", "--allow-empty-message", "-m", ""],
        vec!["reset", "-q", "--hard", "HEAD~1"],
        vec!["switch", "-q", "main"],
        commit("Beside it"),
        vec!["push", "-q", "origin", "main"],
        // One that is made while another branch is chosen here.
        vec!["tag", "feature/pay"],
        vec!["switch", "-q", "feature/pay"],
        vec!["tag", "-d", "feature/pay"],
        vec!["merge", "-q", "--no-ff", "-m", "Both", "main"],
        vec!["checkout", "-q", "--detach"],
        vec!["switch", "-q", "feature/pay"],
        vec!["switch", "-qc", "config"],
        vec!["switch", "-qc", "(detached)"],
        vec!["switch", "-qc", "refs/heads/x"],
        vec!["symbolic-ref", "HEAD", "refs/heads/nowhere"],
        vec!["update-ref", "refs/other/x", "main"],
        vec!["symbolic-ref", "HEAD", "refs/other/x"],
        vec!["switch", "-q", "feature/pay"],
        // What git reads in the place of a commit.
        vec!["replace", "--graft", "HEAD"],
        vec!["replace", "-d", "HEAD"],
    ];
    lines.extend(many.iter().map(|it| commit(it)).take(if cfg!(windows) { 2 } else { 55 }));
    after_each(&w, &lines.iter().map(|it| &it[..]).collect::<Vec<_>>());
}

#[test]
fn the_place_that_the_settings_name() {
    let w = World::new();
    for name in ["upstream", "b/slash", "Fork"] {
        far(&w, name);
        w.git(&["push", "-q", name, "main"]);
    }
    w.git(&["switch", "-qc", "work"]);
    w.git(&commit("One"));
    after_each(
        &w,
        &[
            &["config", "remote.pushDefault", "Fork"],
            &["config", "remote.pushDefault", "not there"],
            &["config", "branch.work.remote", "b/slash"],
            &["config", "--unset", "remote.pushDefault"],
            &["config", "branch.work.pushRemote", "upstream"],
            &["config", "--add", "branch.work.pushRemote", "Fork"],
            &["config", "branch.work.remote", "."],
            &["config", "--unset-all", "branch.work.pushRemote"],
            &["config", "branch.work.remote", "b/slash"],
            &["push", "-q", "b/slash", "work:trunk"],
            // Where the others begin there, also when that is not there any more, or is none of its branches.
            &["remote", "set-head", "b/slash", "trunk"],
            &["symbolic-ref", "refs/remotes/b/slash/HEAD", "refs/remotes/b/slash/gone"],
            &["symbolic-ref", "refs/remotes/b/slash/HEAD", "refs/heads/main"],
            // It is then where this folder stands, and that changes without any branch.
            &["symbolic-ref", "refs/remotes/b/slash/HEAD", "HEAD"],
            &["switch", "-q", "--detach", "HEAD~1"],
            &["switch", "-q", "--detach", "work"],
            &["switch", "-q", "work"],
            &["update-ref", "--no-deref", "refs/remotes/b/slash/HEAD", "HEAD"],
            &["update-ref", "-d", "refs/remotes/b/slash/main"],
            &["remote", "remove", "b/slash"],
            &["config", "remote.aaa.prune", "true"],
            &["config", "--unset", "branch.work.remote"],
            &["remote", "rename", "upstream", "origin"],
        ],
    );
    fs::write(w.root.join(".git/config"), [&w.read(".git/config")[..], b"[remote \"x\"]\n\turl\n"].concat()).unwrap();
    w.write("n.txt", "");
    let look = w.book.look(w.thing, Span::Folder, "");
    assert!(look.is_err() || look.unwrap().out == Asks(&w).goes_out(), "a setting without a value");
}

#[test]
fn a_branch_that_has_no_commit_and_a_history_that_was_cut_off() {
    let w = World::empty(&[]);
    same(&w, "no commit yet");
    let w = World::new();
    for n in 0..5 {
        w.write("a.txt", format!("{n}\n"));
        w.git(&["commit", "-qam", &format!("Commit {n}")]);
    }
    far(&w, "origin");
    w.git(&["push", "-q", "origin", "HEAD~2:refs/heads/main", "HEAD:refs/heads/work"]);
    let short = w.room.path().join("short");
    let from = format!("file://{}", w.room.path().join("far-origin").to_string_lossy().replace('\\', "/"));
    run(
        w.room.path(),
        &["clone", "-q", "--depth=2", "--no-single-branch", "-b", "work", &from, &short.to_string_lossy()],
    );
    let shelf = shelf(w.room.path(), Some(env!("CARGO_BIN_EXE_pretend-gh").into()));
    let short = World { book: shelf.book(&short).unwrap(), root: short, thing: w.thing, room: w.room };
    after_each(&short, &[&["fetch", "-q", "--depth=3"], &["fetch", "-q", "--unshallow"]]);
}

/// Git says who commits only when it is asked, and nobody is asked who has a name in the settings.
#[test]
fn whoever_commits_is_known_as_git_knows_them() {
    let w = World::new();
    let names: BTreeMap<&str, &str> = [("Kim", "kim@example.com"), (" ; ", "x@example.com"), ("Kim", "")].into();
    for (name, email) in names {
        w.git(&["config", "user.name", name]);
        w.git(&["config", "user.email", email]);
        // Each in a book that knows nothing yet.
        let book = shelf(&w.room.path().join(format!("other {}", email.len())), None).book(&w.root).unwrap();
        let look = book.look(w.thing, Span::Folder, "").unwrap();
        let known = Asks(&w).word(&["var", "GIT_COMMITTER_IDENT"]).is_some();
        assert_eq!(look.commit.needs == Needs::Nothing, known, "{name:?} {email:?}");
    }
}
