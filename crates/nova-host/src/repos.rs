//! A repository that the person asked for by its link. It is the project that is there, or git gets it. What is on its way
//! lies hidden beside where it goes, and has its name only once it is whole.

use crate::{Host, acts, changes::blocking, failed, lock, tools, tools::repo, words};
use nova_changes::{Program, Tools, complaint, pull};
use nova_model::{
    Act, Draft, DraftId, Kind, No, NoCode, Pick, ThingId, Who, Workspace, WorkspaceId, files, inert,
    repos::{RepoGoes, RepoLink, RepoPart, RepoPlace},
};
use nova_store::{Keep, no};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
    },
    time::Duration,
};
use uuid::Uuid;

/// Where a half one lies, by the project that it is to be. Written before the folder is made.
const PARTS: &str = "repo on its way";
const PART: &str = ".nova-part";
/// A large one takes long. Who does not want to wait stops it.
const LONGEST: Duration = Duration::from_secs(6 * 3600);

/// Nova got it and nobody has sent anything in it yet, so no program starts in there. By its project.
const NEW: &str = "folder of a stranger";
/// In git's settings, beside a branch: the number of the pull request that it is.
const NUMBER: &str = "novapull";
/// Nobody reads more of an issue in a box. The rest stands on its page.
const WORDS: usize = 20_000;

/// One on its way.
#[derive(Clone, Default)]
struct Going {
    /// Which repository.
    is: String,
    stops: Arc<AtomicBool>,
    /// Of a hundred.
    far: Arc<AtomicU8>,
}

#[derive(Default)]
pub struct Repos {
    going: Mutex<HashMap<WorkspaceId, Going>>,
    /// One after the other for each repository, or two links to the same one made two of it.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Repos {
    /// Before anything else that this window says, so that a stop which follows finds it.
    pub fn begins(&self, id: WorkspaceId, link: &str) {
        let is = RepoLink::of(link).map(|it| it.is).unwrap_or_default();
        lock(&self.going).entry(id).or_insert_with(|| Going { is, ..Going::default() });
    }

    pub fn ends(&self, id: WorkspaceId) {
        lock(&self.going).remove(&id);
    }

    pub fn stops(&self, id: WorkspaceId) {
        if let Some(it) = lock(&self.going).get(&id) {
            it.stops.store(true, SeqCst);
        }
    }
}

fn link(text: &str) -> Result<RepoLink, No> {
    RepoLink::of(text).ok_or_else(|| no(NoCode::Invalid, "This is no link to a repository."))
}

fn is_it(folder: &Path, link: &RepoLink) -> bool {
    // A folder in a repository is not that one.
    folder.join(".git").exists() && repo::came_from(folder).is_some_and(|it| it.0 == link.is)
}

/// Names for its folder, the plain one first.
pub fn names(into: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    std::iter::once(into.join(name)).chain((2..1000).map(move |n| into.join(format!("{name}-{n}"))))
}

/// Not even an empty folder or a link that leads nowhere.
pub fn is_free(at: &Path) -> bool {
    fs::symlink_metadata(at).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn no_name() -> No {
    no(NoCode::Failed, "There is no name left for it in this folder. Choose another one.")
}

/// Gives what lies here the first of its names that is free.
fn moves(link: &str, into: &Path, to: impl Fn(&Path) -> Result<(), No>) -> Result<PathBuf, No> {
    for at in names(into, link).filter(|it| is_free(it)) {
        match to(&at) {
            Ok(()) => return Ok(at),
            // Somebody took the name just now.
            Err(_) if !is_free(&at) => {}
            Err(no) => return Err(no),
        }
    }
    Err(no_name())
}

/// The folder of a second checkout, for a pull request.
fn beside(link: &RepoLink, number: u64) -> String {
    format!("{}-{number}", link.name)
}

/// Where each branch lies that is checked out somewhere.
fn checkouts(git: &Program) -> Vec<(PathBuf, String)> {
    let all = git.word(&["worktree", "list", "--porcelain"]).unwrap_or_default();
    let one = |it: &str| {
        let (at, rest) = it.strip_prefix("worktree ")?.split_once('\n')?;
        let branch = rest.lines().find_map(|it| it.strip_prefix("branch refs/heads/"))?;
        // A folder that somebody deleted stands there for a while.
        Some((files::real(at).ok()?, branch.to_owned()))
    };
    all.split("\n\n").filter_map(one).collect()
}

/// The folder in which this pull request lies already.
fn lies_as(folder: &Path, number: u64) -> Option<PathBuf> {
    let git = Program::new(nova_changes::find("git")?, folder);
    let said = git.word(&["config", "--get-regexp", &format!("^branch\\..*\\.{NUMBER}$")]).ok()?;
    let number = format!(" {number}");
    let own: Vec<_> = said.lines().filter_map(|it| it.strip_suffix(&number)).collect();
    let is = |branch: &str| own.contains(&&*format!("branch.{branch}.{NUMBER}"));
    checkouts(&git).into_iter().find(|it| is(&it.1)).map(|it| it.0)
}

/// The repository here: the project that is it, else a folder in `into` that is, else the first name there that is free.
fn whole(projects: &[Workspace], own: &Path, link: &RepoLink, into: Option<&Path>) -> Result<RepoPlace, No> {
    let folder = |it: &Workspace| it.folder.as_ref().map(PathBuf::from).filter(|it| !it.starts_with(own));
    let mut all: Vec<_> = projects.iter().filter_map(|it| Some((it, folder(it)?))).collect();
    // One that was put away only when there is no other.
    all.sort_by_key(|(it, _)| (it.closed, it.made));
    if let Some((it, _)) = all.iter().find(|(_, folder)| is_it(folder, link)) {
        return Ok(RepoPlace { project: Some(it.id), folder: it.folder.clone(), there: true, goes: None });
    }
    let Some(into) = into else { return Ok(RepoPlace::default()) };
    if !into.is_absolute() || !into.is_dir() {
        return Err(no(NoCode::Invalid, "This folder is not there. Choose another one."));
    }
    for at in names(into, &link.name) {
        let (free, there) = (is_free(&at), is_it(&at, link));
        if free || there {
            return Ok(RepoPlace { folder: Some(at.display().to_string()), there, ..RepoPlace::default() });
        }
    }
    Err(no_name())
}

/// The same for what the link means in it. A pull request of a repository that is here lies in a second checkout, unless it
/// is there already.
fn lies(projects: &[Workspace], own: &Path, link: &RepoLink, into: Option<&Path>) -> Result<RepoPlace, No> {
    let it = whole(projects, own, link, into)?;
    let (RepoPart::Pull(number), true, Some(folder)) = (link.part, it.there, &it.folder) else { return Ok(it) };
    if let Some(at) = lies_as(Path::new(folder), number) {
        // By the name that the person knows it by.
        let same = files::real(folder).is_ok_and(|it| it == at);
        let folder = if same { folder.clone() } else { files::bare(&at).display().to_string() };
        return Ok(RepoPlace { folder: Some(folder), ..it });
    }
    let free = into.map(|into| names(into, &beside(link, number)).find(|it| is_free(it)).ok_or_else(no_name));
    Ok(RepoPlace { folder: free.transpose()?.map(|it| it.display().to_string()), there: false, ..it })
}

/// What git says when it may not, or when nothing is there: the sites do not tell which.
fn why(said: &str, link: &RepoLink, part: &Path) -> No {
    let site = link.is.split('/').next().unwrap_or_default();
    let shut = [
        "could not read Username",
        "could not read Password",
        "Authentication failed",
        "Permission denied",
        "not found",
        "does not exist",
        "does not appear to be a git repository",
    ];
    if shut.iter().any(|it| said.contains(it)) {
        // Who signed in with gh alone has a git that knows nothing of it.
        let gh = if site == "github.com" { " If gh is, run `gh auth setup-git` once in a terminal." } else { "" };
        let words = format!("There is no such repository, or git on this computer is not signed in at {site}.{gh}");
        return no(NoCode::Failed, words);
    }
    // How far it was is no reason.
    let said: Vec<_> = said.split(['\r', '\n']).filter(|it| percent(it).is_none()).collect();
    // Where it lay for a while is no place that anybody knows.
    no(NoCode::Failed, complaint(&said.join("\n")).replace(&*part.to_string_lossy(), &link.name))
}

fn could_not(e: &io::Error) -> No {
    no(NoCode::Failed, format!("The folder could not be made: {e}"))
}

/// "Receiving objects:  45% (450/1000), 3.20 MiB | 1.10 MiB/s"
fn percent(line: &str) -> Option<(&str, u8)> {
    let (what, rest) = line.split_once(": ")?;
    let many = rest.trim_start().split_once('%')?.0.parse().ok().filter(|it| *it <= 100)?;
    Some((what, many))
}

/// How much is here after this piece of what git says. What comes over the line takes nearly all of the time.
fn far(said: &str) -> Option<u8> {
    let one = |line| match percent(line)? {
        ("Receiving objects", many) => Some(many / 10 * 9 + many % 10 * 9 / 10),
        ("Resolving deltas", many) => Some(90 + many / 10),
        _ => None,
    };
    said.split(['\r', '\n']).filter_map(one).next_back()
}

/// A branch to be made here from what lies there.
#[derive(Debug, PartialEq, Eq)]
struct Head {
    number: u64,
    url: String,
    /// Its name here, when nothing else has that.
    name: String,
    /// Its place there: by its number when it lies in a repository of somebody else or is gone, else the branch.
    from: String,
    /// The one that it goes into.
    base: Option<String>,
}

/// What GitHub says of a pull request or an issue.
#[derive(Default)]
struct Page {
    title: String,
    words: Option<String>,
    head: Option<Head>,
}

/// A name of a branch that somebody chose there. Git's own rules are asked later.
fn is_branch(it: &str) -> bool {
    let odd = |c: char| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c);
    !it.is_empty() && !it.starts_with(['-', '+', '/', '.']) && !it.contains("..") && !it.contains(odd)
}

/// As a quote: somebody else wrote it, and no program loads what it names.
fn quoted(title: &str, body: &str, url: &str) -> String {
    let lines = [title, ""].into_iter().chain(body.trim().lines());
    let lines: Vec<_> = lines.map(|it| format!("> {}", it.trim_end()).trim_end().to_owned()).collect();
    let mut words = lines.join("\n");
    if body.trim().is_empty() {
        words = format!("> {title}");
    }
    if words.len() > WORDS {
        words.truncate(words.floor_char_boundary(WORDS));
        words += "\u{2026}";
    }
    inert(&format!("{words}\n\nFrom GitHub: {url}\n"))
}

/// Asked before anything is fetched: nobody waits for a large repository and hears then that it was for nothing.
fn page(tools: &Tools, link: &RepoLink, own: &Path) -> Result<Page, No> {
    let (kind, number, what) = match link.part {
        RepoPart::Whole => return Ok(Page::default()),
        RepoPart::Pull(it) => ("pr", it, "number,title,url,state,headRefName,baseRefName,isCrossRepository"),
        RepoPart::Issue(it) => ("issue", it, "number,title,url,body"),
    };
    let Some(gh) = &tools.gh else {
        let words = "The program gh is not on this computer. Install it from cli.github.com, sign in, and try again.";
        return Err(no(NoCode::Missing, words));
    };
    let address = link.address.strip_suffix(".git").unwrap_or(&link.address);
    let url = format!("{address}/{}/{number}", if kind == "pr" { "pull" } else { "issues" });
    let it = pull::json(&**gh, own, &[kind, "view", &url, "--json", what], "")?;
    let text = |name: &str| it[name].as_str().unwrap_or_default();
    let title = words::clip(&text("title").split_whitespace().collect::<Vec<_>>().join(" "), 200);
    if kind == "issue" {
        return Ok(Page { words: Some(quoted(&title, text("body"), &url)), title, head: None });
    }
    let (name, open) = (text("headRefName"), text("state") == "OPEN");
    let is_own = it["isCrossRepository"] == false && open && is_branch(name);
    let (name, from) = match is_own {
        true => (name.to_owned(), format!("refs/heads/{name}")),
        false => (format!("pr-{number}"), format!("refs/pull/{number}/head")),
    };
    let base = Some(text("baseRefName").to_owned()).filter(|it| open && is_branch(it));
    // As it says it itself: Nova finds it again by that.
    let url = Some(text("url")).filter(|it| it.starts_with("https://")).map_or(url, str::to_owned);
    Ok(Page { title, words: None, head: Some(Head { number, url, name, from, base }) })
}

/// Git as the person has it, for one thing that they pressed. Only no hook runs: some people have theirs in each project,
/// and here they would be those of a stranger.
struct Gets<'a> {
    link: &'a RepoLink,
    git: PathBuf,
    going: Going,
    own: &'a Path,
}

impl Gets<'_> {
    fn git(&self, folder: &Path) -> Program {
        let mut git = Program::new(self.git.clone(), folder).pressed();
        git.first = ["-c", "core.hooksPath=/dev/null"].map(String::from).into();
        git.stops = Some(self.going.stops.clone());
        git
    }

    fn holds(&self) -> Result<(), No> {
        #[cfg(feature = "pretend")]
        nova_changes::holds(&self.own.join("changes"), "half a repo");
        let _ = self.own;
        if self.going.stops.load(SeqCst) { Err(no(NoCode::Late, "It was stopped.")) } else { Ok(()) }
    }

    /// All of it, and only then under its name.
    fn whole(&self, head: Option<&Head>, into: &Path, part: &Path) -> Result<PathBuf, No> {
        let mut git = self.git(into);
        let (now, last) = (self.going.far.clone(), Mutex::new(Vec::new()));
        git.hears = Some(Arc::new(move |some| {
            // A piece can end in the middle of a line.
            let mut last = lock(&last);
            last.extend_from_slice(some);
            if let Some(far) = far(&String::from_utf8_lossy(&last)) {
                now.fetch_max(far, SeqCst);
            }
            let from = last.iter().rposition(|it| b"\r\n".contains(it)).map_or(0, |at| at + 1);
            last.drain(..from);
        }));
        let to = part.to_string_lossy();
        let args = ["clone", "--progress", "--no-recurse-submodules", "--", &*self.link.address, &*to];
        let said = git.say(&args, b"", LONGEST)?;
        if !said.status.success() {
            return Err(why(&said.err, self.link, part));
        }
        self.going.far.store(100, SeqCst);
        if let Some(head) = head {
            let branch = self.branch(head, part, part)?;
            self.git(part).run(&["checkout", "-q", &branch, "--"], b"")?;
        }
        self.holds()?;
        moves(&self.link.name, into, |at| fs::rename(part, at).map_err(|e| could_not(&e)))
    }

    /// Beside the project that is there, whose branch and files stay as they are.
    fn second(&self, head: &Head, project: &Path, into: &Path, part: &Path) -> Result<PathBuf, No> {
        let git = self.git(project);
        let branch = self.branch(head, project, part)?;
        // Those whose folders are gone hold their branches still.
        git.run(&["worktree", "prune"], b"")?;
        if let Some((at, _)) = checkouts(&git).into_iter().find(|it| it.1 == branch) {
            return Ok(at);
        }
        let place = part.to_string_lossy();
        git.run(&["worktree", "add", "-q", &*place, &branch], b"")?;
        self.holds()?;
        moves(&beside(self.link, head.number), into, |at| {
            git.run(&["worktree", "move", &*place, &*at.to_string_lossy()], b"").map(drop)
        })
    }

    /// Brings the branch into this repository, and gives its name here. One of the person that is called so stays as it is.
    fn branch(&self, head: &Head, folder: &Path, part: &Path) -> Result<String, No> {
        let git = self.git(folder);
        let remotes = git.word(&["remote"])?;
        let remote = remotes.lines().find(|it| *it == "origin").or_else(|| remotes.lines().next());
        let remote = remote.ok_or_else(|| no(NoCode::Failed, "This project came from nowhere."))?;
        let short = head.from.strip_prefix("refs/heads/").map_or_else(|| format!("pr/{}", head.number), str::to_owned);
        let there = format!("refs/remotes/{remote}/{short}");
        let base = head.base.as_ref().map(|it| format!("+refs/heads/{it}:refs/remotes/{remote}/{it}"));
        let mut args = vec!["fetch", "-q", "--no-tags", "--no-recurse-submodules", "--", remote];
        let one = format!("+{}:{there}", head.from);
        args.push(&one);
        args.extend(base.as_deref().filter(|it| **it != one));
        let stands = |name: &str| git.word(&["rev-parse", "-q", "--verify", name]).ok();
        let before = stands(&there);
        let said = git.say(&args, b"", LONGEST)?;
        if !said.status.success() {
            return Err(why(&said.err, self.link, part));
        }
        let set = |branch: &str, name: &str| git.word(&["config", "--get", &format!("branch.{branch}.{name}")]).ok();
        let mut names = std::iter::once(head.name.clone()).chain(
            (1..100).map(|n| format!("pr-{}{}", head.number, if n > 1 { format!("-{n}") } else { String::new() })),
        );
        let is = |name: &String| {
            stands(&format!("refs/heads/{name}")).is_none()
                || set(name, "merge").as_ref() == Some(&head.from) && set(name, "remote").as_deref() == Some(remote)
        };
        let name = names.find(is).ok_or_else(no_name)?;
        let at = format!("refs/heads/{name}");
        if let Some(here) = stands(&at) {
            // It goes on with what is new there, also when that was written anew and nobody did anything here. Git refuses
            // when somebody works on it.
            let anew = if before == Some(here) { "+" } else { "" };
            let _ = git.say(&["fetch", "-q", ".", &format!("{anew}{there}:{at}")], b"", LONGEST)?;
        } else {
            git.run(&["branch", "-q", "--no-track", "--", &name, &there], b"")?;
        }
        let number = head.number.to_string();
        for (what, is) in [("remote", remote), ("merge", &*head.from), (NUMBER, &*number)] {
            git.run(&["config", &format!("branch.{name}.{what}"), is], b"")?;
        }
        Ok(name)
    }
}

/// A half one goes. False: something still holds it.
fn clears(part: &Path) -> bool {
    let is_one = part.file_name().is_some_and(|it| it.to_string_lossy().ends_with(PART));
    if is_one && fs::symlink_metadata(part).is_ok_and(|it| it.is_dir()) {
        let _ = fs::remove_dir_all(part);
    }
    !is_one || is_free(part)
}

/// What is to be made of a link.
pub struct Brings<'a> {
    pub id: WorkspaceId,
    pub thing: ThingId,
    pub pick: Option<&'a Pick>,
    pub link: &'a str,
    pub into: &'a str,
}

impl Host {
    pub async fn repo_lies(self: &Arc<Self>, text: &str, into: Option<String>) -> Result<RepoPlace, No> {
        let (link, own) = (link(text)?, self.folder.clone());
        let goes = lock(&self.repos.going)
            .iter()
            .find(|(_, it)| it.is == link.is)
            .map(|(id, it)| RepoGoes { id: *id, far: it.far.load(SeqCst) });
        let projects = self.write(Keep::Soon, |w| w.workspaces()).map_err(failed)?;
        let place = blocking(move || lies(&projects, &own, &link, into.as_deref().map(Path::new))).await?;
        Ok(RepoPlace { goes, ..place })
    }

    pub async fn bring_repo(self: &Arc<Self>, it: Brings<'_>) -> Result<(), No> {
        let (link, into) = (link(it.link)?, PathBuf::from(it.into));
        let turn = lock(&self.repos.turns).entry(link.is.clone()).or_default().clone();
        let _alone = turn.lock().await;
        let going = lock(&self.repos.going).entry(it.id).or_default().clone();
        let place = self.repo_lies(it.link, Some(into.display().to_string())).await?;
        let (page, project, folder, new) = self.gets_repo(it.id, link.clone(), into, going, place).await?;
        self.write(Keep::Disk, |w| {
            // An engine that ended before it could say so has made it already.
            if w.row(it.thing.0)?.is_some() {
                return Ok(());
            }
            let space = match w.workspaces()?.into_iter().find(|w| w.folder.as_deref().map(Path::new) == Some(&project))
            {
                Some(space) => space,
                None if w.row(it.id.0)?.is_some() => return Err(no(NoCode::Clash, "This id is taken.").into()),
                None => Workspace::new(it.id, link.name.clone(), Some(project.display().to_string()), w.now),
            };
            let space = Workspace { closed: false, ..space };
            w.put_workspace(space.clone())?;
            if new {
                w.keep(NEW, space.id.0, Some(&true))?;
            }
            let name = Some(page.title.clone()).filter(|it| !it.is_empty());
            let make =
                Act::Make { id: it.thing, workspace: space.id, kind: Kind::Thread { pick: it.pick.cloned() }, name };
            acts::perform(w, &make, Who::Me, self.nova, true, |name| self.has(name))?;
            if folder != project {
                tools::stands_in(self, w, it.thing, &folder)?;
            }
            if let Some(text) = page.words.clone() {
                let id = DraftId::of(it.thing, Uuid::nil());
                w.put_draft(Draft {
                    id,
                    rev: Default::default(),
                    thing: it.thing,
                    on: "GitHub".into(),
                    text,
                    at: w.now,
                })?;
            }
            Ok(())
        })
        .map_err(failed)
    }

    /// The page of the link, the folder of its project, the one in which its session works, and whether that project is new.
    async fn gets_repo(
        self: &Arc<Self>,
        id: WorkspaceId,
        link: RepoLink,
        into: PathBuf,
        going: Going,
        place: RepoPlace,
    ) -> Result<(Page, PathBuf, PathBuf, bool), No> {
        let part = into.join(format!(".{}.{}{PART}", link.name, Uuid::now_v7().simple()));
        let projects = self.write(Keep::Soon, |w| w.workspaces()).map_err(failed)?;
        // An engine that ended in the middle left one.
        let before = self.write(Keep::Disk, |w| {
            let before = w.kept::<PathBuf>(PARTS, id.0)?;
            w.keep(PARTS, id.0, Some(&part))?;
            Ok(before)
        });
        let (before, own, host) = (before.map_err(failed)?, self.folder.clone(), self.clone());
        let (got, clean) = blocking(move || {
            before.iter().for_each(|it| _ = clears(it));
            let gets = || {
                let none = || no(NoCode::Missing, "There is no git on this computer.");
                let tools = host.changes.shelf.tools().ok_or_else(none)?;
                let page = page(&tools, &link, &own)?;
                let gets = Gets { link: &link, git: tools.git.clone(), going, own: &own };
                let there = whole(&projects, &own, &link, Some(&into))?;
                let (project, folder, new) = match (there.folder.filter(|_| there.there), &page.head) {
                    (None, head) => {
                        let at = gets.whole(head.as_ref(), &into, &part)?;
                        (at.clone(), at, true)
                    }
                    (Some(at), None) => (PathBuf::from(&at), at.into(), false),
                    (Some(at), Some(head)) => {
                        let project = PathBuf::from(at);
                        let second = match place.folder.filter(|_| place.there) {
                            Some(at) => at.into(),
                            None => gets.second(head, &project, &into, &part)?,
                        };
                        let same = files::real(&project).ok() == files::real(&second).ok();
                        (project.clone(), if same { project } else { second }, false)
                    }
                };
                if let Some(head) = &page.head {
                    let branch = crate::place::branch(&folder).unwrap_or_else(|| head.name.clone());
                    host.changes.shelf.book(&folder)?.is_pull(&branch, &head.url)?;
                }
                Ok((page, project, folder, new))
            };
            let got = gets();
            Ok((got, clears(&part)))
        })
        .await?;
        if clean {
            self.write(Keep::Soon, |w| w.keep::<PathBuf>(PARTS, id.0, None)).map_err(failed)?;
        }
        got
    }

    /// What was on its way when an engine ended. Whoever wants it asks again.
    pub fn sweeps_repos(self: &Arc<Self>) {
        let host = self.clone();
        tokio::task::spawn_blocking(move || {
            let all = host.write(Keep::Soon, |w| w.all_kept::<PathBuf>(PARTS)).unwrap_or_default();
            for (id, part) in all {
                // A new one of this engine is not swept: it has another name.
                if clears(&part) {
                    let _ = host.write(Keep::Soon, |w| {
                        let same = w.kept::<PathBuf>(PARTS, id)?.is_some_and(|it| it == part);
                        if same { w.keep::<PathBuf>(PARTS, id, None) } else { Ok(()) }
                    });
                }
            }
        });
    }
}

/// Somebody sent something there, so from now on it is as a folder that the person opened.
pub fn is_used(w: &mut nova_store::Write, project: WorkspaceId) -> nova_store::Result<()> {
    if is_new(w, project)? { w.keep::<bool>(NEW, project.0, None) } else { Ok(()) }
}

/// It lies there as a stranger wrote it, and nobody has sent anything in it.
pub fn is_new(w: &nova_store::Write, project: WorkspaceId) -> nova_store::Result<bool> {
    Ok(w.kept::<bool>(NEW, project.0)?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_it_is_only_grows_to_a_hundred() {
        let says = [
            ("remote: Counting objects:  50% (5/10)\r", None),
            ("Receiving objects:   0% (0/10)\rReceiving objects:  45% (450/1000), 3.20 MiB | 1.10 MiB/s\r", Some(40)),
            ("Receiving objects: 100% (10/10), done.\n", Some(90)),
            ("Resolving deltas:  50% (1/2)\r", Some(95)),
            ("Resolving deltas: 100% (2/2), done.\n", Some(100)),
            ("fatal: early EOF", None),
        ];
        assert_eq!(says.map(|it| far(it.0)), says.map(|it| it.1));
    }

    #[test]
    fn a_name_that_somebody_chose_there_is_no_word_for_git() {
        assert!(["round", "feat/a-b", "kim/till"].iter().all(|it| is_branch(it)));
        assert!(["", "-f", "+main", "a:b", "a b", "../x", "a..b", "x*", "/x"].iter().all(|it| !is_branch(it)));
    }

    #[test]
    fn a_long_issue_is_cut_and_says_where_the_rest_is() {
        let it = quoted("Till", &"\u{fc}ber ".repeat(9000), "https://github.com/acme/shop/issues/7");
        assert!(
            it.len() < WORDS + 200 && it.ends_with("\u{2026}\n\nFrom GitHub: https://github.com/acme/shop/issues/7\n")
        );
        assert_eq!(quoted("Till", " ", "u"), "> Till\n\nFrom GitHub: u\n");
    }
}
