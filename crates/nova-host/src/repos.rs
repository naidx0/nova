//! A repository that the person asked for by its link. It is the project that is there, or git gets it. What is on its way
//! lies hidden beside where it goes, and has its name only once it is whole.

use crate::{Host, changes::blocking, failed, lock, tools::repo};
use nova_changes::{Program, complaint};
use nova_model::{
    No, NoCode, Workspace, WorkspaceId,
    repos::{RepoLink, RepoPlace},
};
use nova_store::{Keep, no};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use uuid::Uuid;

/// Where a half one lies, by the project that it is to be. Written before the folder is made.
const PARTS: &str = "repo on its way";
const PART: &str = ".nova-part";
/// A large one takes long. Who does not want to wait stops it.
const LONGEST: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub struct Repos {
    going: Mutex<HashMap<WorkspaceId, Arc<AtomicBool>>>,
    /// One after the other for each repository, or two links to the same one made two of it.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Repos {
    /// Before anything else that this window says, so that a stop which follows finds it.
    pub fn begins(&self, id: WorkspaceId) {
        lock(&self.going).entry(id).or_default();
    }

    pub fn ends(&self, id: WorkspaceId) {
        lock(&self.going).remove(&id);
    }

    pub fn stops(&self, id: WorkspaceId) {
        if let Some(it) = lock(&self.going).get(&id) {
            it.store(true, SeqCst);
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
fn names(into: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    std::iter::once(into.join(name)).chain((2..1000).map(move |n| into.join(format!("{name}-{n}"))))
}

/// Not even an empty folder or a link that leads nowhere.
fn is_free(at: &Path) -> bool {
    fs::symlink_metadata(at).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// The project that is it, else a folder in `into` that is, else the first name there that is free.
fn lies(projects: &[Workspace], own: &Path, link: &RepoLink, into: Option<&Path>) -> Result<RepoPlace, No> {
    let folder = |it: &Workspace| it.folder.as_ref().map(PathBuf::from).filter(|it| !it.starts_with(own));
    let mut all: Vec<_> = projects.iter().filter_map(|it| Some((it, folder(it)?))).collect();
    // One that was put away only when there is no other.
    all.sort_by_key(|(it, _)| (it.closed, it.made));
    if let Some((it, _)) = all.iter().find(|(_, folder)| is_it(folder, link)) {
        return Ok(RepoPlace { project: Some(it.id), folder: it.folder.clone(), there: true, goes: None });
    }
    let Some(into) = into else { return Ok(RepoPlace { project: None, folder: None, there: false, goes: None }) };
    if !into.is_absolute() || !into.is_dir() {
        return Err(no(NoCode::Invalid, "This folder is not there. Choose another one."));
    }
    for at in names(into, &link.name) {
        let (free, there) = (is_free(&at), is_it(&at, link));
        if free || there {
            return Ok(RepoPlace { project: None, folder: Some(at.display().to_string()), there, goes: None });
        }
    }
    Err(no(NoCode::Failed, "There is no name left for it in this folder. Choose another one."))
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
        let words = format!("There is no such repository, or git on this computer is not signed in at {site}.");
        return no(NoCode::Failed, words);
    }
    // Where it lay for a while is no place that anybody knows.
    no(NoCode::Failed, complaint(said).replace(&*part.to_string_lossy(), &link.name))
}

fn could_not(e: &io::Error) -> No {
    no(NoCode::Failed, format!("The folder could not be made: {e}"))
}

/// Gets it whole, and only then under its name. Nothing of it stays when that fails.
fn gets(link: &RepoLink, into: &Path, part: &Path, stops: &Arc<AtomicBool>, own: &Path) -> Result<PathBuf, No> {
    let git = nova_changes::find("git").ok_or_else(|| no(NoCode::Missing, "There is no git on this computer."))?;
    // The person pressed for it, so it is git as they have it, with their own ways to a server.
    let mut git = Program::new(git, into).pressed();
    git.stops = Some(stops.clone());
    let to = part.to_string_lossy();
    let said = git.say(&["clone", "-q", "--no-recurse-submodules", "--", &*link.address, &*to], b"", LONGEST)?;
    if !said.status.success() {
        return Err(why(&said.err, link, part));
    }
    #[cfg(feature = "pretend")]
    nova_changes::holds(&own.join("changes"), "half a repo");
    let _ = own;
    if stops.load(SeqCst) {
        return Err(no(NoCode::Late, "It was stopped."));
    }
    for at in names(into, &link.name).filter(|it| is_free(it)) {
        match fs::rename(part, &at) {
            Ok(()) => return Ok(at),
            // Somebody took the name just now.
            Err(_) if !is_free(&at) => {}
            Err(e) => return Err(could_not(&e)),
        }
    }
    Err(no(NoCode::Failed, "There is no name left for it in this folder. Choose another one."))
}

/// A half one goes. False: something still holds it.
fn clears(part: &Path) -> bool {
    let is_one = part.file_name().is_some_and(|it| it.to_string_lossy().ends_with(PART));
    if is_one && fs::symlink_metadata(part).is_ok_and(|it| it.is_dir()) {
        let _ = fs::remove_dir_all(part);
    }
    !is_one || is_free(part)
}

impl Host {
    pub async fn repo_lies(self: &Arc<Self>, text: &str, into: Option<String>) -> Result<RepoPlace, No> {
        let (link, own) = (link(text)?, self.folder.clone());
        let projects = self.write(Keep::Soon, |w| w.workspaces()).map_err(failed)?;
        blocking(move || lies(&projects, &own, &link, into.as_deref().map(Path::new))).await
    }

    pub async fn bring_repo(self: &Arc<Self>, id: WorkspaceId, text: &str, into: &str) -> Result<(), No> {
        let (link, into) = (link(text)?, PathBuf::from(into));
        let turn = lock(&self.repos.turns).entry(link.is.clone()).or_default().clone();
        let _alone = turn.lock().await;
        let stops = lock(&self.repos.going).entry(id).or_default().clone();
        let place = self.repo_lies(text, Some(into.display().to_string())).await?;
        if let Some(project) = place.project {
            let opens = self.write(Keep::Disk, |w| match w.workspace(project)?.filter(|it| it.closed) {
                Some(it) => w.put_workspace(Workspace { closed: false, ..it }),
                None => Ok(()),
            });
            return opens.map_err(failed);
        }
        let folder = match place.folder.filter(|_| place.there) {
            Some(folder) => folder,
            None => self.gets_repo(id, link.clone(), into, stops).await?.display().to_string(),
        };
        let made = self.write(Keep::Disk, |w| {
            if w.row(id.0)?.is_some() {
                return Err(no(NoCode::Clash, "This id is taken.").into());
            }
            w.put_workspace(Workspace::new(id, link.name.clone(), Some(folder), w.now))
        });
        made.map_err(failed)
    }

    async fn gets_repo(
        self: &Arc<Self>,
        id: WorkspaceId,
        link: RepoLink,
        into: PathBuf,
        stops: Arc<AtomicBool>,
    ) -> Result<PathBuf, No> {
        let part = into.join(format!(".{}.{}{PART}", link.name, Uuid::now_v7().simple()));
        // An engine that ended in the middle left one.
        let before = self.write(Keep::Disk, |w| {
            let before = w.kept::<PathBuf>(PARTS, id.0)?;
            w.keep(PARTS, id.0, Some(&part))?;
            Ok(before)
        });
        let (before, own) = (before.map_err(failed)?, self.folder.clone());
        let (got, clean) = blocking(move || {
            before.iter().for_each(|it| _ = clears(it));
            let got = gets(&link, &into, &part, &stops, &own);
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
