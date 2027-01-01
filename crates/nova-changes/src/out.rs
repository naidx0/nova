//! What was kept becomes a commit, commits become a pull request. The person's hooks, signing and settings count, their
//! index gets to know the commit and keeps everything else they put in it.

use crate::{
    Book, Inner, edit,
    git::{Program, Result, complaint, no},
    here::Here,
    patch::{File, Side},
    pull,
    repo::Repo,
    see::{self, Shown, turns},
};
use nova_model::{
    NoCode, ThingId,
    changes::{Became, GoesOut, Is, Span},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    thread::sleep,
    time::Duration,
};

/// Hooks may run all checks of a project.
const HOOKS: Duration = Duration::from_secs(15 * 60);
const AWAY: Duration = Duration::from_secs(3 * 60);
pub const NOTHING: &str = "0000000000000000000000000000000000000000";

const NO_BRANCH: &str = "No branch is chosen in this folder, so there is nothing to send.";
const NO_REMOTE: &str = "This repository has no other place to send to. Add a remote first.";
const NEWER: &str = "There are other commits now than you saw, so nothing was sent. Look again.";

type Entries = BTreeMap<String, Side>;
/// What a path gets in a commit. Nothing: it goes.
pub type Edits = BTreeMap<String, Option<Side>>;

/// `<mode> [<type>] <id>[ <stage>]\t<path>`, as `ls-tree` and `ls-files -s` say it. Files that are not merged are left out.
fn entries(out: &[u8]) -> Entries {
    let one = |record: &[u8]| {
        let record = String::from_utf8_lossy(record);
        let (about, path) = record.split_once('\t')?;
        let fields: Vec<&str> = about.split(' ').collect();
        let id = match fields[..] {
            [_, _, id] if id.len() >= 40 => id,
            [_, id, "0"] => id,
            _ => return None,
        };
        Some((path.to_owned(), Side { mode: fields[0].into(), id: id.into() }))
    };
    out.split(|b| *b == 0).filter_map(one).collect()
}

/// Lines for `update-index --index-info`.
pub fn info(changes: &Edits) -> Vec<u8> {
    let mut out = vec![];
    // What goes comes first: a file may take the name of a folder.
    for gone in [true, false] {
        for (path, side) in changes.iter().filter(|(_, s)| s.is_none() == gone) {
            let (mode, id) = side.as_ref().map_or(("0", NOTHING), |s| (&s.mode, &s.id));
            out.extend(format!("{mode} {id}\t{path}\0").into_bytes());
        }
    }
    out
}

pub fn branch(repo: &Repo) -> Option<String> {
    repo.git_dir.as_ref()?;
    repo.git.word(&["symbolic-ref", "--quiet", "--short", "HEAD"]).ok().filter(|b| !b.is_empty())
}

/// Where the branch would be sent.
fn remote(here: &Here, branch: &str) -> Option<String> {
    let set = here
        .setting(&format!("branch.{branch}.pushremote"))
        .or_else(|| here.setting("remote.pushdefault"))
        .or_else(|| here.setting(&format!("branch.{branch}.remote")).filter(|r| r != "."));
    let all = here.remotes();
    set.filter(|r| all.contains(&&**r))
        .or_else(|| all.contains(&"origin").then(|| "origin".into()))
        .or_else(|| all.first().map(|it| (*it).to_owned()))
}

/// The branch that others start from, as far as this computer knows.
fn main_of(repo: &Repo, here: &Here, remote: &str) -> Option<String> {
    let named = repo.head_of(here, remote).and_then(|h| Some(h.strip_prefix(remote)?.strip_prefix('/')?.to_owned()));
    named.or_else(|| {
        let known = |b: &&&str| repo.commit_of(here, &format!("refs/remotes/{remote}/{b}")).is_some();
        ["main", "master"].iter().find(known).map(|b| (*b).to_owned())
    })
}

pub fn commit(repo: &Repo, name: &str) -> Option<String> {
    repo.git.word(&["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).ok().filter(|c| !c.is_empty())
}

/// The commit where this branch left the one it came from.
pub fn left_from(repo: &mut Repo) -> Result<Option<String>> {
    let nowhere = || no(NoCode::Missing, "This branch did not leave another one that Nova knows of.");
    let here = repo.here(false);
    let (Some(head), Some(branch)) = (&here.head, &here.branch) else { return nowhere() };
    let far = remote(&here, branch).and_then(|r| Some(format!("refs/remotes/{r}/{}", main_of(repo, &here, &r)?)));
    let near = ["main", "master"].iter().filter(|b| **b != branch).map(|b| format!("refs/heads/{b}"));
    let Some(from) = far.into_iter().chain(near).find_map(|b| repo.commit_of(&here, &b)) else { return nowhere() };
    match repo.once(&["merge-base", head, &from], "") {
        Ok(base) if !base.trim_end().is_empty() => Ok(Some(base.trim_end().to_owned())),
        _ => nowhere(),
    }
}

/// Words as the name of a branch.
fn slug(words: &str) -> String {
    let words = words.chars().take(60).collect::<String>().to_ascii_lowercase();
    let words: Vec<&str> = words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|it| !it.is_empty()).collect();
    if words.is_empty() { "change".into() } else { words.join("-") }
}

/// First lines of the commits that lead to this one and to none of the others, newest first, and the rest of the first.
fn log(repo: &mut Repo, head: &str, mut not: Vec<String>) -> (Vec<String>, String) {
    not.sort_unstable();
    not.dedup();
    if not.iter().any(|it| it == head) {
        return Default::default();
    }
    let which: String = [format!("{head}\n")].into_iter().chain(not.iter().map(|it| format!("^{it}\n"))).collect();
    // No message has a zero in it.
    let ask = ["log", "--format=%s%x00%b%x00", "-n", "50", "--stdin"];
    let Ok(said) = repo.once(&ask, &which) else { return Default::default() };
    let mut words = said.split('\0');
    let (mut firsts, mut rest) = (String::new(), None);
    while let (Some(first), Some(body)) = (words.next(), words.next()) {
        firsts += first.strip_prefix('\n').unwrap_or(first);
        firsts.push('\n');
        rest.get_or_insert(body);
    }
    let firsts = firsts.trim_end_matches(['\n', '\r']).lines().map(str::to_owned).collect();
    (firsts, rest.unwrap_or_default().trim().to_owned())
}

/// First lines of the commits here that the branch of the same name does not have there, newest first. When there is none
/// yet, those that no branch has there.
fn unsent(repo: &mut Repo, here: &Here, head: &str, remote: &str, branch: &str) -> Vec<String> {
    let there = repo.commit_of(here, &format!("refs/remotes/{remote}/{branch}"));
    log(repo, head, there.map_or_else(|| here.of(remote), |it| vec![it])).0
}

/// What a press would send. Only from what this computer knows: nobody is asked.
pub fn goes_out(repo: &mut Repo, gh: bool, urls: &BTreeMap<String, String>) -> Option<GoesOut> {
    let stands = repo.here(false);
    let head = stands.head.clone()?;
    let mut it = GoesOut { head: head.clone(), ..GoesOut::default() };
    let not = |mut it: GoesOut, why: &str| {
        it.no = Some(why.into());
        Some(it)
    };
    let Some(here) = stands.branch.clone() else {
        return not(it, NO_BRANCH);
    };
    let Some(remote) = remote(&stands, &here) else {
        return not(it, NO_REMOTE);
    };
    it.remote.clone_from(&remote);
    it.push = Some(unsent(repo, &stands, &head, &remote, &here));
    let Some(into) = main_of(repo, &stands, &remote) else {
        return not(
            it,
            "Nova does not know yet which branch a pull request would go into. Fetch once, then look again.",
        );
    };
    it.into.clone_from(&into);
    // One that leads nowhere has no commits to compare with.
    let from = repo.commit_of(&stands, &format!("refs/remotes/{remote}/{into}"));
    let (all, rest) = from.clone().map(|from| log(repo, &head, vec![from])).unwrap_or_default();
    it.to = if here == into {
        format!("{}-{}", slug(all.first().map_or("change", String::as_str)), &head[..7])
    } else {
        here
    };
    it.url = urls.get(&it.to).cloned();
    // One commit says it itself. More of them are named one by one.
    it.title = all.last().cloned().unwrap_or_default();
    it.text = match all.len() {
        1 => rest,
        _ => all.iter().rev().map(|c| format!("- {c}\n")).collect(),
    };
    if all.is_empty() {
        return not(it, "Everything here is already there. Commit something first.");
    }
    let sent = repo.commit_of(&stands, &format!("refs/remotes/{remote}/{}", it.to));
    it.commits = if let Some(sent) = sent { log(repo, &head, from.into_iter().chain([sent]).collect()).0 } else { all };
    if !gh {
        return not(
            it,
            "The program gh is not on this computer. Install it from cli.github.com, sign in, and look again.",
        );
    }
    Some(it)
}

/// Three versions of a file made one, or nothing when they touch the same lines.
fn merge(own: &Path, ours: &[u8], base: &[u8], theirs: &[u8], git: &Program) -> Result<Option<Vec<u8>>> {
    let names = ["merge-ours", "merge-base", "merge-theirs"].map(|n| own.join(n));
    for (name, bytes) in names.iter().zip([ours, base, theirs]) {
        if let Err(e) = fs::write(name, bytes) {
            return no(NoCode::Failed, format!("Nova could not write in its folder: {e}"));
        }
    }
    let ask =
        [&["merge-file".into(), "-p".into(), "-q".into()][..], &names.each_ref().map(|n| n.clone().into_os_string())]
            .concat();
    let said = git.say(&ask, b"", AWAY)?;
    names.iter().for_each(|n| _ = fs::remove_file(n));
    Ok(said.status.success().then_some(said.out))
}

/// Never over commits of others. `mine`: it is the branch of this folder, and git shall know from now on where it goes.
fn send(git: &Program, remote: &str, head: &str, to: &str, mine: bool) -> Result<()> {
    let said = git.pressed().say(&["push", "--quiet", remote, &format!("{head}:refs/heads/{to}")], b"", HOOKS)?;
    if !said.status.success() {
        let newer = said.err.contains("non-fast-forward") || said.err.contains("fetch first");
        let words = if newer {
            format!("{remote} has commits on {to} that are not here. Take them in first. Nothing was sent.")
        } else {
            format!("Git could not send this. It says:\n{}", complaint(&said.err))
        };
        return no(NoCode::Failed, words);
    }
    if mine && git.word(&["config", "--get", &format!("branch.{to}.merge")]).is_err() {
        let _ = git.word(&["branch", "--quiet", "--set-upstream-to", &format!("{remote}/{to}")]);
    }
    Ok(())
}

impl Book {
    /// Commits what was kept, and nothing else. `parts` is how many the person saw that to be.
    pub fn commit(&self, thing: ThingId, span: Span, message: &str, parts: u32) -> Result<()> {
        let shown = self.shown(thing, span)?;
        if let Some(why) = &shown.look.commit.no {
            return no(NoCode::Invalid, why);
        }
        if shown.look.kept != parts {
            return no(
                NoCode::Late,
                "Something you kept has changed since, so nothing was committed. Look at it again.",
            );
        }
        self.inner().commit(&shown, message)
    }

    /// Commits everything that is shown, as long as that is what the person saw in this look.
    pub fn commit_all(&self, thing: ThingId, span: Span, message: &str, look: &str) -> Result<()> {
        let Some(seen) = self.looks.became(self.of(), look) else { return no(NoCode::Late, see::OLD) };
        let shown = self.shown(thing, span)?;
        // Files are named by what they were and are. The look itself is another one whenever anything else was written.
        if seen != see::became(&shown.files) {
            return no(NoCode::Late, "Something changed since you looked, so nothing was committed. Look at it again.");
        }
        let mut it = self.inner();
        if let Some(why) = it.no_commit() {
            return no(NoCode::Invalid, why);
        }
        let was = it.state.kept.clone();
        for (file, _) in shown.files.iter().zip(&shown.from).filter(|(it, from)| from.is_some() && it.away.is_none()) {
            let ids = file.parts.iter().map(|p| &p.id).chain(file.parts.is_empty().then_some(&file.id));
            it.state.kept.extend(ids.map(|id| (id.clone(), None)));
        }
        let done = it.commit(&shown, message);
        if done.is_err() {
            it.state.kept = was;
        }
        done
    }

    /// Brings what a first commit needs: a history, and with `who` a name and an email that count in this folder alone.
    pub fn ready(&self, who: &str) -> Result<()> {
        let mut it = self.inner();
        let git = it.repo.git.clone();
        if it.repo.git_dir.is_none() {
            git.run(&["init", "--quiet"], b"")?;
        }
        if !who.trim().is_empty() {
            let (name, email) = who.trim().rsplit_once(char::is_whitespace).unwrap_or_default();
            let email = email.trim_matches(['<', '>']);
            if name.trim().is_empty() || !email.contains('@') {
                return no(NoCode::Invalid, "Write both, like this: Ada Lovelace ada@example.com");
            }
            git.run(&["config", "user.name", name.trim()], b"")?;
            git.run(&["config", "user.email", email], b"")?;
        }
        it.decided()
    }

    /// Goes on in a new branch, with everything as it lies.
    pub fn branch(&self, name: &str) -> Result<()> {
        let mut it = self.inner();
        let git = &it.repo.git;
        let fits = git.say(&["check-ref-format", "--branch", name], b"", AWAY)?.status.success();
        if !fits {
            return no(NoCode::Invalid, format!("A branch cannot be called \"{name}\"."));
        }
        if commit(&it.repo, &format!("refs/heads/{name}")).is_some() {
            return no(NoCode::Invalid, format!("There is a branch {name} already."));
        }
        let said = git.pressed().say(&["switch", "--quiet", "--no-track", "--create", name], b"", HOOKS)?;
        if branch(&it.repo).as_deref() != Some(name) {
            return no(NoCode::Failed, format!("Git did not make this branch. It says:\n{}", complaint(&said.err)));
        }
        it.decided()
    }

    /// Every branch here, the one that was worked on last first.
    pub fn names(&self) -> Result<Vec<String>> {
        let all = ["for-each-ref", "--sort=-committerdate", "--count=60", "--format=%(refname:short)", "refs/heads"];
        Ok(self.inner().repo.git.word(&all)?.lines().map(str::to_owned).collect())
    }

    /// Goes on in this branch. Git takes along what is not committed, or says which files stand in the way.
    pub fn switch(&self, name: &str) -> Result<()> {
        let mut it = self.inner();
        if commit(&it.repo, &format!("refs/heads/{name}")).is_none() {
            return no(NoCode::Missing, format!("There is no branch {name} here any more."));
        }
        let said = it.repo.git.pressed().say(&["switch", "--quiet", "--no-guess", name], b"", HOOKS)?;
        if branch(&it.repo).as_deref() != Some(name) {
            return no(NoCode::Failed, format!("It stays on its branch. Git says:\n{}", complaint(&said.err)));
        }
        it.decided()
    }

    /// Sends the branch to the one of the same name.
    pub fn push(&self, head: &str) -> Result<()> {
        let (git, now, here, remote) = {
            let mut it = self.inner();
            let here = it.repo.here(true);
            let remote = here.branch.as_ref().and_then(|branch| remote(&here, branch));
            (it.repo.git.clone(), here.head.clone(), here.branch.clone(), remote)
        };
        let Some(here) = here else { return no(NoCode::Invalid, NO_BRANCH) };
        let Some(remote) = remote else { return no(NoCode::Invalid, NO_REMOTE) };
        if now.as_deref() != Some(head) {
            return no(NoCode::Late, NEWER);
        }
        send(&git, &remote, head, &here, true)?;
        let mut it = self.inner();
        it.decided()
    }

    /// Sends the branch and opens a pull request.
    pub fn publish(&self, head: &str, to: &str, title: &str, text: &str) -> Result<()> {
        let (goes, git, gh, here) = {
            let mut it = self.inner();
            let it = &mut *it;
            let here = it.repo.here(true);
            let Some(goes) = goes_out(&mut it.repo, it.gh.is_some(), &it.state.urls) else {
                return no(NoCode::Invalid, "There is no commit yet to send.");
            };
            let Some(gh) = &it.gh else { return no(NoCode::Invalid, goes.no.unwrap_or_default()) };
            (goes, it.repo.git.clone(), gh.clone(), here.branch.clone())
        };
        if let Some(why) = goes.no {
            return no(NoCode::Invalid, why);
        }
        if goes.head != head || goes.to != to {
            return no(NoCode::Late, NEWER);
        }
        if title.trim().is_empty() {
            return no(NoCode::Invalid, "A pull request needs a title.");
        }
        if !gh.say(&self.root, &["auth", "status"], "")?.well() {
            let words = "The program gh is not signed in, so nothing was sent. Run `gh auth login` in a terminal, then try again.";
            return no(NoCode::Invalid, words);
        }
        send(&git, &goes.remote, head, to, here.as_deref() == Some(to))?;
        let ask = ["pr", "create", "--head", to, "--base", &goes.into, "--title", title.trim(), "--body-file", "-"];
        let said = gh.say(&self.root, &ask, text)?;
        let new = said.out.split_whitespace().rev().find_map(pull::link).filter(|_| said.well());
        // There was one already, and it has the new commits now.
        let Some(url) = new.or_else(|| pull::address(&*gh, &self.root, Some(to)).ok()?) else {
            let why = complaint(&said.err);
            return no(
                NoCode::Failed,
                format!("The branch {to} was sent, but there is no pull request. gh says:\n{why}"),
            );
        };
        let mut it = self.inner();
        it.state.urls.insert(to.into(), url);
        it.decided()
    }
}

impl Inner {
    fn commit(&mut self, shown: &Shown, message: &str) -> Result<()> {
        if message.trim().is_empty() {
            return no(NoCode::Invalid, "A commit needs a message.");
        }
        let old = self.repo.head();
        if old != shown.now.head {
            return no(NoCode::Late, "Somebody else has just committed here. Look again, then commit.");
        }
        let was =
            old.as_ref().map(|old| self.repo.git.run(&["ls-tree", "-r", "-z", "--full-tree", old], b"")).transpose()?;
        let was = entries(&was.unwrap_or_default());
        let (changes, ids) = self.kept(shown, &was)?;
        if changes.is_empty() {
            return no(NoCode::Late, "What you kept is in the last commit already.");
        }
        let index = self.repo.own.join("commit-index");
        let _ = fs::remove_file(&index);
        let git = self.repo.git.clone().with("GIT_INDEX_FILE", &index);
        // The person's index only for what it knows of the files, so that git need not read all of them again.
        let copied = old.as_ref().filter(|_| self.repo.copy_index(&index).is_ok_and(|it| it.is_some()));
        if copied.is_none_or(|old| git.run(&["read-tree", "--reset", old], b"").is_err()) {
            let _ = fs::remove_file(&index);
            git.run(&["read-tree", old.as_deref().unwrap_or("--empty")], b"")?;
        }
        git.run(&["update-index", "-z", "--index-info"], &info(&changes))?;
        let said = git.pressed().say(&["commit", "--quiet", "-F", "-"], message.trim().as_bytes(), HOOKS)?;
        let _ = fs::remove_file(&index);
        let new = self.repo.head();
        if !said.status.success() && new == old {
            let all = format!("{}\n{}", String::from_utf8_lossy(&said.out), said.err);
            let last: Vec<&str> = all.lines().filter(|l| !l.trim().is_empty()).collect();
            let last = last[last.len().saturating_sub(12)..].join("\n");
            return no(NoCode::Failed, format!("Git did not commit this. It says:\n{last}"));
        }
        let Some(new) = new.filter(|n| Some(n) != old.as_ref()) else {
            return no(NoCode::Failed, "Git said that it committed, but there is no new commit.");
        };
        for id in ids {
            let now = self.state.kept.get(&id).cloned().flatten();
            let both = match (self.state.done.remove(&id), now) {
                (None, now) => now,
                (Some(Some(was)), Some(now)) => {
                    Some(was.into_iter().chain(now).collect::<BTreeSet<_>>().into_iter().collect())
                }
                _ => None,
            };
            self.state.done.insert(id, both);
        }
        self.state.sync = Some((old, new));
        // A commit is not taken back by an undo here, nor what was kept for it. What was dropped can still come back.
        self.state.undo.retain(|u| !u.files.is_empty());
        self.state.undo.iter_mut().for_each(|u| u.kept.clear());
        self.decided()?;
        self.finish_commit();
        Ok(())
    }

    /// What a commit of everything that was kept changes, and the ids of it.
    fn kept(&self, shown: &Shown, head: &Entries) -> Result<(Edits, BTreeSet<String>)> {
        let (mut changes, mut ids) = (BTreeMap::new(), BTreeSet::new());
        // What this folder does not have is of another branch, and stays there.
        for (_, at) in shown.files.iter().zip(&shown.from).filter(|(it, _)| it.away.is_none()) {
            let Some(at) = at else { continue };
            let file = &shown.patch.files[*at];
            let mine: Vec<&String> = file
                .parts
                .iter()
                .map(|p| &p.id)
                .chain([&file.id])
                .filter(|id| self.state.kept.contains_key(*id))
                .collect();
            if !mine.iter().any(|id| self.state.waits(id)) {
                continue;
            }
            ids.extend(mine.into_iter().cloned());
            self.kept_file(shown, file, head, &mut changes)?;
        }
        changes.retain(|path, side| head.get(path) != side.as_ref());
        Ok((changes, ids))
    }

    fn kept_file(&self, shown: &Shown, file: &File, head: &Entries, changes: &mut Edits) -> Result<()> {
        let is_in = |all: &BTreeMap<String, Option<Vec<u32>>>, at: usize| {
            let part = file.parts.iter().find(|p| p.rows.contains(&at));
            part.and_then(|p| all.get(&p.id).map(|k| (p, k)))
                .is_some_and(|(p, k)| k.as_ref().is_none_or(|some| some.contains(&((at - p.rows.start) as u32))))
        };
        let done = |at: usize| is_in(&self.state.done, at);
        let chosen = |at: usize| is_in(&self.state.kept, at) || done(at);
        let changed = |at: &usize| shown.patch.rows[*at].is != Is::Same;
        let all = file.rows().filter(changed).all(chosen);
        let (from, path) = (file.from(), file.path.as_str());
        // Where the file is in the last commit: it may have moved there already.
        let there = head.get(from).or_else(|| head.get(path));
        let clash = || {
            let words = format!(
                "What you kept in {path} stands on lines that are not committed yet and are not part of this. \
                 Look at everything that is not committed, and keep both there."
            );
            no(NoCode::Invalid, words)
        };
        if file.became == Became::Gone && all {
            return match (there, &file.old) {
                (None, _) => Ok(()),
                (Some(there), Some(old)) if there.id == old.id => {
                    changes.insert(path.into(), None);
                    Ok(())
                }
                _ => clash(),
            };
        }
        if from != path && !file.parts.is_empty() && !self.has_all(file, head.get(from))? {
            let words = format!(
                "{from} has lines in the last commit that {path} does not have here. \
                 Look at everything that is not committed, and commit it there."
            );
            return no(NoCode::Invalid, words);
        }
        let mode = file.new.as_ref().or(file.old.as_ref()).map_or("100644", |s| &s.mode).to_owned();
        let id = match (&file.new, there, &file.old) {
            (Some(new), Some(there), Some(old)) if all && (there.id == old.id || there.id == new.id) => {
                Some(self.hand_over(new)?)
            }
            (Some(new), None, _) if all => Some(self.hand_over(new)?),
            (Some(new), Some(there), None) if all && there.id == new.id => Some(new.id.clone()),
            _ if file.parts.is_empty() => None,
            _ => self.merged(shown, file, there, done, chosen)?,
        };
        let Some(id) = id else { return clash() };
        if from != path && head.contains_key(from) {
            changes.insert(from.into(), None);
        }
        changes.insert(path.into(), Some(Side { mode, id }));
        Ok(())
    }

    /// Whether a file that moved has here what was committed at its old place meanwhile: `there` is how it is in the last commit.
    fn has_all(&self, file: &File, there: Option<&Side>) -> Result<bool> {
        let (Some(there), Some(old), Some(new)) = (there, &file.old, &file.new) else { return Ok(true) };
        if there.id == old.id || there.id == new.id {
            return Ok(true);
        }
        let [there, old, new] = [there, old, new].map(|it| self.repo.object(&it.id));
        let new = new?;
        Ok(merge(&self.repo.own, &there?, &old?, &new, &self.repo.git)?.is_some_and(|it| it == new))
    }

    /// The object, also in the person's own repository. Another repository has its commit itself.
    fn hand_over(&self, side: &Side) -> Result<String> {
        if !side.is_repository() {
            self.write(&self.repo.object(&side.id)?)?;
        }
        Ok(side.id.clone())
    }

    fn write(&self, bytes: &[u8]) -> Result<String> {
        self.repo.git.name(&["hash-object", "-w", "--no-filters", "--stdin"], bytes)
    }

    /// The file of the last commit with the chosen lines in it. Some of them may be `done`: in there already.
    fn merged(
        &self,
        shown: &Shown,
        file: &File,
        there: Option<&Side>,
        done: impl Fn(usize) -> bool,
        chosen: impl Fn(usize) -> bool,
    ) -> Result<Option<String>> {
        let old = file.old.as_ref().map(|s| self.repo.object(&s.id)).transpose()?.unwrap_or_default();
        let (base, kept) = (edit::with(&shown.patch, file, &old, done), edit::with(&shown.patch, file, &old, chosen));
        let (Some(base), Some(kept)) = (base, kept) else { return Ok(None) };
        let ours = there.map(|s| self.repo.object(&s.id)).transpose()?.unwrap_or_default();
        let bytes = if ours == base || there.is_none() && file.old.is_none() {
            Some(kept)
        } else {
            merge(&self.repo.own, &ours, &base, &kept, &self.repo.git)?
        };
        bytes.map(|b| self.write(&b)).transpose()
    }

    /// Lets the person's index know of a commit that Nova made. What they had put in it themselves stays in it. Tried
    /// again with the next look when another program holds the index.
    pub(crate) fn finish_commit(&mut self) {
        let Some((old, new)) = self.state.sync.clone() else { return };
        for _ in 0..20 {
            if self.sync(old.as_deref(), &new).is_ok() {
                self.state.sync = None;
                let _ = self.save();
                return;
            }
            sleep(Duration::from_millis(100));
        }
    }

    fn sync(&self, old: Option<&str>, new: &str) -> Result<()> {
        let git = &self.repo.git;
        let old = old.map_or_else(|| Repo::empty(new), str::to_owned);
        let index = entries(&git.run(&["ls-files", "-s", "-z"], b"")?);
        let mut changes = BTreeMap::new();
        for (path, [was, is]) in turns(&self.repo, &old, new)? {
            let (was, is, own) = (was.as_ref(), is.as_ref(), index.get(&path));
            if own == is {
                continue;
            }
            if own == was {
                changes.insert(path, is.cloned());
            } else if let (Some(was), Some(is), Some(own)) = (was, is, own) {
                let [ours, base, theirs] = [own, was, is].map(|s| git.run(&["cat-file", "blob", &s.id], b""));
                if let Some(both) = merge(&self.repo.own, &ours?, &base?, &theirs?, git)? {
                    changes.insert(path, Some(Side { mode: own.mode.clone(), id: self.write(&both)? }));
                }
            }
        }
        if !changes.is_empty() {
            git.run(&["update-index", "-z", "--index-info"], &info(&changes))?;
        }
        Ok(())
    }
}
