//! A skill that is taken away is put aside whole and comes back, for thirty days. What a link leads to is never touched.
use super::{changed, component, could_not_save, facts, list, put_new, valid};
use crate::{Host, counts, lock, tools};
use nova_agents::SkillFile;
use nova_changes::Program;
use nova_model::{
    Ms, No, NoCode, SkillGoes, SkillGone, SkillGoneId, SkillId, SkillNotice, SkillWays, WorkspaceId, files,
};
use nova_store::{Keep, Write, no, now};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
    time::Duration,
};

const GONE: &str = "skills gone";
/// In Nova's own folder. Each has one in it, by its id.
const ASIDE: &str = "removed";
const DAY: Ms = 24 * 3_600_000;
const KEPT: Ms = 30 * DAY;
/// Whoever pressed in the last moment still finds it.
const LATER: Ms = 3_600_000;
const GIT: Duration = Duration::from_secs(5);

/// Written down before the first step, so that a start after a kill knows what was meant.
#[derive(Serialize, Deserialize)]
struct Gone {
    /// The home folder, or that of the project.
    base: PathBuf,
    skill: SkillId,
    name: String,
    at: Ms,
    moving: bool,
    /// Those that lead into it. Only what led nowhere without it goes with it.
    links: Vec<Link>,
    /// Another one of its name took its place, so it is not in the list of those that went.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    swapped: bool,
}

#[derive(Serialize, Deserialize)]
struct Link {
    at: PathBuf,
    to: PathBuf,
}

fn stays(words: &str) -> No {
    no(NoCode::Invalid, words)
}

fn missing() -> No {
    no(NoCode::Missing, "This skill no longer exists.")
}

fn behind() -> No {
    stays("This skill is a linked folder, so Nova can't delete it.")
}

fn too_late() -> No {
    no(NoCode::Missing, "This skill can't be restored anymore.")
}

fn refused(e: &io::Error) -> No {
    let words = match e.kind() {
        // Windows says the same of an open file and of a folder of somebody else, or that it is shared: 32.
        kind if cfg!(windows) && (kind == ErrorKind::PermissionDenied || e.raw_os_error() == Some(32)) => {
            "A file in this skill is open in another app or is protected. Nothing was changed."
        }
        ErrorKind::PermissionDenied => {
            "Nova doesn't have permission to change this folder, so the skill wasn't deleted."
        }
        _ => "Couldn't delete this skill.",
    };
    no(NoCode::Failed, words)
}

/// On Windows a folder stays while one of its files is open, and what looks for viruses opens each for a moment.
fn moves(from: &Path, to: &Path) -> io::Result<()> {
    if cfg!(windows) { nova_first::patient(|| fs::rename(from, to)) } else { fs::rename(from, to) }
}

fn there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// One itself, and no link to one.
fn folder(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|it| it.is_dir())
}

fn path_of(id: &SkillId) -> &str {
    let (SkillId::Home(path) | SkillId::Project(path)) = id;
    path
}

/// The folder in which it lies, and how it is called there. Each on the way is looked at, so no link leads elsewhere.
fn place(base: &Path, id: &SkillId) -> Result<(PathBuf, PathBuf), No> {
    let path = path_of(id);
    if !valid(id) || cfg!(windows) && !path.split('/').all(component) {
        return Err(stays("Choose a skill from the list."));
    }
    let (above, name) = path.rsplit_once('/').map_or((None, path), |(above, name)| (Some(above), name));
    let mut at = base.to_owned();
    for (n, dir) in [".agents", "skills"].into_iter().chain(above.into_iter().flat_map(|it| it.split('/'))).enumerate()
    {
        at.push(dir);
        if !folder(&at) {
            return Err(if there(&at) { behind() } else { missing() });
        }
        // What lies in a skill is a part of it, and none of its own.
        if n > 1 && there(&at.join("SKILL.md")) {
            return Err(missing());
        }
    }
    let whole = at.join(name);
    Ok((at, whole))
}

/// The same for one that is there and can go.
fn found(base: &Path, id: &SkillId) -> Result<(PathBuf, PathBuf), No> {
    let (parent, whole) = place(base, id)?;
    let about = whole.symlink_metadata().map_err(|_| missing())?;
    if !about.is_symlink() {
        let file = whole.join("SKILL.md");
        match file.symlink_metadata() {
            Ok(it) if it.is_file() => _ = fs::File::open(&file).map_err(|_| stays("Nova can't read it"))?,
            Err(e) if !super::missing(&e) => return Err(stays("Nova can't read it")),
            _ => return Err(missing()),
        }
    }
    if !may_move(&parent, &whole, about.is_symlink()) {
        return Err(refused(&ErrorKind::PermissionDenied.into()));
    }
    Ok((parent, whole))
}

#[cfg(unix)]
fn may_move(parent: &Path, whole: &Path, link: bool) -> bool {
    use rustix::fs::{Access, access};
    let may = |it: &Path| access(it, Access::WRITE_OK | Access::EXEC_OK).is_ok();
    may(parent) && (link || may(whole))
}

/// Asks for the right alone. An open file in it shows only when it is moved.
#[cfg(windows)]
fn may_move(_: &Path, whole: &Path, _: bool) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let asked = fs::OpenOptions::new().access_mode(DELETE).custom_flags(flags).open(whole);
    !asked.is_err_and(|e| e.kind() == ErrorKind::PermissionDenied)
}

/// Of these folders the links in `.claude/skills` that lead into this one, also through each other.
fn links_into(bases: &[PathBuf], whole: &Path) -> Vec<Link> {
    let Ok(real) = files::real(whole) else { return vec![] };
    let leads = |it: &Path| files::real(it).is_ok_and(|to| to.starts_with(&real));
    let mut all = vec![];
    for base in bases {
        let native = base.join(".claude/skills");
        if !folder(&base.join(".claude")) || !folder(&native) {
            continue;
        }
        let read = |it: &Path| fs::read_dir(it).into_iter().flatten().flatten().take(super::FILES);
        let mut look = |one: fs::DirEntry| {
            let at = one.path();
            if one.file_type().is_ok_and(|it| it.is_symlink()) {
                if let Some(to) = fs::read_link(&at).ok().filter(|_| leads(&at)) {
                    all.push(Link { at, to });
                }
                None
            } else {
                Some(at)
            }
        };
        let own: Vec<_> = read(&native).filter_map(&mut look).collect();
        // One can also be a folder of its own, with only the file in it a link.
        own.iter().filter(|it| folder(it)).flat_map(|it| read(it)).for_each(|it| _ = look(it));
    }
    all
}

/// Whatever it is, and nothing that a link leads to.
fn clear(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(it) if it.is_dir() => fs::remove_dir_all(path),
        // A link to a folder is one to Windows, too.
        Ok(_) => fs::remove_file(path).or_else(|e| if cfg!(windows) { fs::remove_dir(path) } else { Err(e) }),
    }
}

fn link(to: &Path, at: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let whole = at.parent().unwrap_or(at).join(to);
        let is_file = whole.is_file();
        let made = if is_file { symlink_file(to, at) } else { symlink_dir(to, at) };
        // Not every account may make one. A junction to a folder everybody can.
        made.or_else(|e| if is_file || !whole.is_absolute() { Err(e) } else { junction(&whole, at) })
    }
}

#[cfg(windows)]
fn junction(to: &Path, at: &Path) -> io::Result<()> {
    // It takes a `/` for the beginning of an option.
    let [to, at] = [to, at].map(|it| it.components().collect::<PathBuf>());
    // `cmd` reads these in a name as orders of its own.
    let plain = |it: &Path| !it.to_string_lossy().contains(['"', '%', '&', '^', '|', '<', '>', '!']);
    if !plain(&to) || !plain(&at) {
        return Err(ErrorKind::Unsupported.into());
    }
    let folder = std::env::temp_dir();
    let said = Program::shell(&format!("mklink /J \"{}\" \"{}\"", at.display(), to.display()), &folder)
        .say(&[] as &[&str], b"", GIT)
        .map_err(|_| ErrorKind::Unsupported)?;
    if said.status.success() { Ok(()) } else { Err(ErrorKind::Unsupported.into()) }
}

/// All of it, as it is: rights, times and links too. What is none of these three cannot be copied.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let about = from.symlink_metadata()?;
    if about.is_symlink() {
        return link(&fs::read_link(from)?, to);
    }
    if about.is_dir() {
        fs::create_dir(to)?;
        for one in fs::read_dir(from)? {
            let one = one?;
            copy(&one.path(), &to.join(one.file_name()))?;
        }
        #[cfg(unix)]
        {
            fs::File::open(to)?.set_modified(about.modified()?)?;
            fs::set_permissions(to, about.permissions())?;
        }
        return Ok(());
    }
    if !about.is_file() {
        return Err(ErrorKind::Unsupported.into());
    }
    fs::copy(from, to)?;
    let mut rights = about.permissions();
    if rights.readonly() {
        // For the time alone it is written to once more.
        #[cfg(unix)]
        std::os::unix::fs::PermissionsExt::set_mode(&mut rights, 0o600);
        #[cfg(windows)]
        #[expect(clippy::permissions_set_readonly_false, reason = "on Windows this is one mark of the file")]
        rights.set_readonly(false);
        fs::set_permissions(to, rights)?;
    }
    let file = fs::File::options().write(true).open(to)?;
    file.set_modified(about.modified()?)?;
    file.sync_all()?;
    fs::set_permissions(to, about.permissions())
}

/// Whether one is the other, to the last byte.
fn same(a: &Path, b: &Path) -> io::Result<bool> {
    let (one, two) = (a.symlink_metadata()?, b.symlink_metadata()?);
    if one.file_type() != two.file_type() || cfg!(unix) && !one.is_symlink() && one.permissions() != two.permissions() {
        return Ok(false);
    }
    if one.is_symlink() {
        return Ok(fs::read_link(a)? == fs::read_link(b)?);
    }
    if one.is_dir() {
        let names = |it: &Path| fs::read_dir(it)?.map(|it| Ok(it?.file_name())).collect::<io::Result<HashSet<_>>>();
        let all = names(a)?;
        if all != names(b)? {
            return Ok(false);
        }
        for name in all {
            if !same(&a.join(&name), &b.join(&name))? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    Ok(one.len() == two.len() && fs::read(a)? == fs::read(b)?)
}

/// Over to another disk: first whole beside its new place, and then there at once.
fn carry(from: &Path, beside: &Path, to: &Path) -> io::Result<()> {
    let done = copy(from, beside).and_then(|()| {
        if !same(from, beside)? {
            return Err(ErrorKind::InvalidData.into());
        }
        put_new(beside, to)
    });
    done.inspect_err(|_| _ = clear(beside))
}

/// Where the parts of one are while it is away.
struct Away {
    room: PathBuf,
    /// Its folder.
    skill: PathBuf,
    parent: PathBuf,
    whole: PathBuf,
    /// Hidden beside its place, for a moment, on the way to another disk or back.
    beside: PathBuf,
}

impl Away {
    fn of(host: &Host, id: SkillGoneId, gone: &Gone) -> Self {
        let room = host.folder.join(ASIDE).join(id.to_string());
        // Only names that were looked at come here.
        let whole = gone.base.join(".agents/skills").join(path_of(&gone.skill));
        let parent = whole.parent().map(Path::to_owned).unwrap_or_default();
        Self { skill: room.join("skill"), beside: parent.join(format!(".nova-{id}")), room, parent, whole }
    }

    fn goes(&self) -> io::Result<()> {
        fs::create_dir_all(&self.room)?;
        match moves(&self.whole, &self.skill) {
            Err(e) if e.kind() == ErrorKind::CrossesDevices => {
                // First out of sight, so nobody writes into it while it is copied.
                moves(&self.whole, &self.beside)?;
                let over = carry(&self.beside, &self.room.join("part"), &self.skill);
                match over {
                    Ok(()) => _ = clear(&self.beside),
                    Err(e) => {
                        put_new(&self.beside, &self.whole)?;
                        return Err(e);
                    }
                }
                Ok(())
            }
            done => done,
        }
    }

    fn comes(&self) -> io::Result<()> {
        match put_new(&self.skill, &self.whole) {
            Err(e) if e.kind() == ErrorKind::CrossesDevices => {
                clear(&self.beside)?;
                carry(&self.skill, &self.beside, &self.whole)?;
                let _ = clear(&self.skill);
                Ok(())
            }
            done => done,
        }
    }

    fn link(&self, n: usize) -> PathBuf {
        self.room.join(format!("link-{n}"))
    }

    /// Those that lead nowhere now, each as a link.
    fn links_go(&self, links: &[Link]) -> io::Result<()> {
        for (n, it) in links.iter().enumerate() {
            let is = it.at.symlink_metadata().is_ok_and(|it| it.is_symlink());
            if !is || !fs::metadata(&it.at).is_err_and(|e| super::missing(&e)) {
                continue;
            }
            match fs::rename(&it.at, self.link(n)) {
                // How it reads is written down.
                Err(e) if e.kind() == ErrorKind::CrossesDevices => clear(&it.at)?,
                done => done?,
            }
        }
        Ok(())
    }

    /// Back to where they were. Where something else stands by now, that stays.
    fn links_come(&self, links: &[Link]) {
        for (n, it) in links.iter().enumerate() {
            if !there(&it.at) && it.at.parent().is_some_and(folder) && put_new(&self.link(n), &it.at).is_err() {
                let _ = link(&it.to, &it.at);
            }
        }
    }
}

/// Which projects have it in their list.
fn has_it(host: &Host, w: &Write, gone: &Gone) -> nova_store::Result<Vec<WorkspaceId>> {
    let mut all = vec![];
    for space in w.workspaces()? {
        if matches!(gone.skill, SkillId::Home(_)) || tools::folder_of(host, w, space.id)? == gone.base {
            all.push(space.id);
        }
    }
    Ok(all)
}

/// Every window looks at the list again, and the next turn begins with another one.
fn tells(host: &Host, w: &mut Write, gone: &Gone) -> nova_store::Result<()> {
    for id in has_it(host, w, gone)? {
        changed(w, id)?;
        if let Some(space) = w.workspace(id)? {
            w.put_workspace(space)?;
        }
    }
    Ok(())
}

/// Together with the receipt.
pub fn went(host: &Host, w: &mut Write, id: SkillGoneId) -> nova_store::Result<()> {
    let Some(mut gone) = w.kept::<Gone>(GONE, id.0)? else { return Ok(()) };
    gone.moving = false;
    w.keep(GONE, id.0, Some(&gone))?;
    tells(host, w, &gone)
}

pub fn came(host: &Host, w: &mut Write, id: SkillGoneId) -> nova_store::Result<()> {
    let Some(gone) = w.kept::<Gone>(GONE, id.0)? else { return Ok(()) };
    w.keep::<Gone>(GONE, id.0, None)?;
    tells(host, w, &gone)
}

/// Another computer that a path names is asked nothing by itself: Windows would sign the person in there.
fn far(path: &Path) -> bool {
    let Some(Component::Prefix(it)) = path.components().next() else { return false };
    matches!(it.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
}

impl Host {
    fn gone(self: &Arc<Self>, id: SkillGoneId) -> Result<Option<Gone>, No> {
        self.write(Keep::Soon, |w| w.kept::<Gone>(GONE, id.0)).map_err(crate::failed)
    }

    fn notes(self: &Arc<Self>, id: SkillGoneId, gone: Option<&Gone>) -> Result<(), No> {
        self.write(Keep::Disk, |w| w.keep(GONE, id.0, gone)).map_err(crate::failed)
    }

    pub(crate) fn remove_skill(
        self: &Arc<Self>,
        id: SkillGoneId,
        workspace: WorkspaceId,
        skill: &SkillId,
        is: Option<uuid::Uuid>,
    ) -> Result<(), No> {
        self.goes_aside(id, workspace, skill, is, false)
    }

    fn goes_aside(
        self: &Arc<Self>,
        id: SkillGoneId,
        workspace: WorkspaceId,
        skill: &SkillId,
        is: Option<uuid::Uuid>,
        swapped: bool,
    ) -> Result<(), No> {
        let project = self.skill_project(workspace);
        let _one = lock(&self.skills_move);
        if let Some(before) = self.gone(id)? {
            if before.skill != *skill {
                return Err(no(NoCode::Clash, "This request already belongs to another skill."));
            }
            // Its receipt was lost. What was not done to the end is taken back, and begins anew.
            if !before.moving || !self.puts_back(id, &before) {
                return Ok(());
            }
        }
        if let Some(plugin) = self.skill_plugins()?.remove(skill) {
            return Err(stays(&comes_with(&plugin)));
        }
        let base = match skill {
            // It is there for all projects, and goes where there is none as well.
            SkillId::Home(_) => self.home.clone().ok_or_else(missing)?,
            SkillId::Project(_) => project.clone()?,
        };
        let (_, whole) = found(&base, skill)?;
        let mut bases = self
            .write(Keep::Soon, |w| {
                let all = w.workspaces()?;
                all.iter().map(|it| tools::folder_of(self, w, it.id)).collect::<nova_store::Result<Vec<_>>>()
            })
            .map_err(crate::failed)?;
        bases.retain(|it| project.as_ref().is_ok_and(|own| own == it) || !far(it));
        bases.extend(self.home.clone());
        bases.sort();
        bases.dedup();
        let heading = fs::File::open(whole.join("SKILL.md")).and_then(super::heading);
        let last = path_of(skill).rsplit('/').next().unwrap_or_default();
        let name = heading.ok().flatten().map_or_else(|| last.to_owned(), |it| it.0);
        if is.is_some_and(|is| !super::carries::is_still(&whole, is)) {
            return Err(stays(&format!("{name} wasn't deleted because you changed it here.")));
        }
        let links = links_into(&bases, &whole);
        let gone = Gone { base, skill: skill.clone(), name, at: now(), moving: true, links, swapped };
        self.notes(id, Some(&gone))?;
        let away = Away::of(self, id, &gone);
        away.goes().and_then(|()| away.links_go(&gone.links)).map_err(|e| {
            self.puts_back(id, &gone);
            refused(&e)
        })
    }

    /// All is as it was before. When something new stands there by now it stays away, and can come back later.
    pub(crate) fn takes_skill_back(self: &Arc<Self>, id: SkillGoneId) {
        let _one = lock(&self.skills_move);
        if let Ok(Some(gone)) = self.gone(id) {
            self.puts_back(id, &gone);
        }
    }

    fn puts_back(self: &Arc<Self>, id: SkillGoneId, gone: &Gone) -> bool {
        let away = Away::of(self, id, gone);
        let back = if there(&away.skill) {
            away.comes().and_then(|()| clear(&away.beside))
        } else if there(&away.beside) {
            // The copy was not whole yet, and this one is.
            put_new(&away.beside, &away.whole)
        } else {
            Ok(())
        };
        if back.is_err() {
            if there(&away.skill) {
                let _ = self.write(Keep::Disk, |w| went(self, w, id));
            }
            return false;
        }
        away.links_come(&gone.links);
        self.ends_gone(id, &away);
        true
    }

    fn ends_gone(self: &Arc<Self>, id: SkillGoneId, away: &Away) {
        if clear(&away.room).is_ok() {
            let _ = self.notes(id, None);
        }
    }

    pub(crate) fn bring_skill(self: &Arc<Self>, id: SkillGoneId, workspace: WorkspaceId) -> Result<(), No> {
        let project = self.skill_project(workspace);
        let _one = lock(&self.skills_move);
        let gone = self.gone(id)?.filter(|it| !it.moving).ok_or_else(too_late)?;
        // One of the home folder is there for all projects, and comes back where there is none as well.
        if matches!(gone.skill, SkillId::Project(_)) && gone.base != project? {
            return Err(too_late());
        }
        let away = Away::of(self, id, &gone);
        let clash = || no(NoCode::Clash, "There's a new folder with the same name, so nothing was changed.");
        if !there(&away.skill) {
            // It came back already, and the answer was lost.
            if !there(&away.whole) {
                return Err(too_late());
            }
        } else if there(&away.whole) {
            if !same(&away.skill, &away.whole).unwrap_or(false) {
                return Err(clash());
            }
        } else {
            // How long another one's place can be taken back is known where that is written down.
            if !gone.swapped && gone.at + KEPT <= now() {
                return Err(too_late());
            }
            if !gone.base.is_dir() {
                return Err(no(NoCode::Missing, "Can't find this project's folder."));
            }
            let inside = away.parent.strip_prefix(&gone.base).map_err(|_| too_late())?;
            let mut at = gone.base.clone();
            for (n, dir) in inside.iter().enumerate() {
                at.push(dir);
                match fs::create_dir(&at) {
                    Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(could_not_save()),
                    _ if !folder(&at) => return Err(behind()),
                    _ if n > 1 && there(&at.join("SKILL.md")) => return Err(clash()),
                    _ => {}
                }
            }
            away.comes().map_err(|e| if there(&away.whole) { clash() } else { refused_back(&e) })?;
        }
        away.links_come(&gone.links);
        Ok(())
    }

    /// It makes room for another one of its name, as long as it is still what the person saw.
    pub(crate) fn puts_skill_aside(self: &Arc<Self>, id: SkillGoneId, key: &str, is: uuid::Uuid) -> Result<(), No> {
        self.goes_aside(id, WorkspaceId(uuid::Uuid::nil()), &SkillId::Home(key.into()), Some(is), true)?;
        self.write(Keep::Disk, |w| went(self, w, id)).map_err(crate::failed)
    }

    /// An error: nobody can tell now.
    pub(crate) fn skill_is_aside(&self, id: SkillGoneId) -> Result<bool, No> {
        match self.folder.join(ASIDE).join(id.to_string()).join("skill").symlink_metadata() {
            Ok(_) => Ok(true),
            Err(e) if super::missing(&e) => Ok(false),
            Err(e) => Err(refused_back(&e)),
        }
    }

    /// What led to the one that went leads to the one in its place.
    pub(crate) fn links_skill(self: &Arc<Self>, id: SkillGoneId) {
        let _one = lock(&self.skills_move);
        if let Ok(Some(gone)) = self.gone(id) {
            Away::of(self, id, &gone).links_come(&gone.links);
        }
    }

    /// Also when it was cut off on its way out, and as often as one likes.
    pub(crate) fn brings_skill_again(self: &Arc<Self>, id: SkillGoneId) -> Result<(), No> {
        if let Some(gone) = self.gone(id)?.filter(|it| it.moving) {
            let _one = lock(&self.skills_move);
            return match self.puts_back(id, &gone) {
                true if there(&Away::of(self, id, &gone).whole) => Ok(()),
                true => Err(too_late()),
                false => Err(refused_back(&ErrorKind::Other.into())),
            };
        }
        self.bring_skill(id, WorkspaceId(uuid::Uuid::nil()))?;
        self.write(Keep::Disk, |w| came(self, w, id)).map_err(crate::failed)?;
        self.clear_skill(id);
        Ok(())
    }

    /// The answer is written down, so nothing of it is needed any more.
    pub(crate) fn clear_skill(&self, id: SkillGoneId) {
        let _ = clear(&self.folder.join(ASIDE).join(id.to_string()));
    }

    /// What a kill cut off is done to the end when the folder was away already, else taken back.
    pub(crate) fn settle_skills(self: &Arc<Self>) {
        let _one = lock(&self.skills_move);
        let Ok(all) = self.write(Keep::Soon, |w| w.all_kept::<Gone>(GONE)) else { return };
        for (id, gone) in all {
            let (id, away) = (SkillGoneId(id), Away::of(self, SkillGoneId(id), &gone));
            if there(&away.skill) {
                let _ = clear(&away.beside);
                if gone.moving {
                    let _ = away.links_go(&gone.links);
                    let _ = self.write(Keep::Disk, |w| went(self, w, id));
                }
            } else if gone.moving {
                self.puts_back(id, &gone);
            } else if there(&away.whole) {
                away.links_come(&gone.links);
            }
        }
    }

    fn clear_skills(self: &Arc<Self>) {
        let _one = lock(&self.skills_move);
        let Ok(all) = self.write(Keep::Soon, |w| w.all_kept::<Gone>(GONE)) else { return };
        for (id, gone) in all.into_iter().filter(|(_, it)| !it.moving && it.at + KEPT + LATER <= now()) {
            if gone.swapped && self.swap_moves(id) {
                continue;
            }
            let id = SkillGoneId(id);
            self.ends_gone(id, &Away::of(self, id, &gone));
        }
    }

    pub(crate) fn skill_ways(self: &Arc<Self>, workspace: WorkspaceId) -> Result<SkillWays, No> {
        let project = self.skill_project(workspace)?;
        let mut all = list(self.home.as_deref(), &project, &[]);
        self.plugin_skills(&mut all, &[])?;
        let plugins = self.skill_plugins()?;
        let local = all.iter().any(|it| matches!(it.skill.id, SkillId::Project(_)));
        let tracked = if local { tracked(&project) } else { HashSet::new() };
        self.writes_uses();
        let mut left = facts::Left::default();
        let known = |it: &&SkillFile| it.skill.switchable() && !it.file.as_os_str().is_empty();
        let mut facts: Vec<_> = all
            .iter()
            .filter(known)
            .map(|it| (it.file.clone(), it.skill.id.clone(), facts::of(it, &self.skill_words, &mut left)))
            .collect();
        let goes = |it: SkillFile| {
            let id = it.skill.id;
            let way = match (&id, it.skill.notice) {
                (_, Some(SkillNotice::Incomplete)) => return None,
                (id, _) if plugins.contains_key(id) => SkillGoes::Stays(comes_with(&plugins[id])),
                (_, Some(SkillNotice::Unreadable)) => SkillGoes::Stays("Nova can't read it".into()),
                (SkillId::Home(_), _) => way_of(self.home.as_deref()?, &id, false),
                (SkillId::Project(path), _) => way_of(&project, &id, tracked.contains(path)),
            };
            Some((id, way))
        };
        let goes = all.into_iter().filter_map(goes).collect();
        let read = |w: &mut Write| {
            for (file, _, it) in &mut facts {
                it.uses = counts::of_skill(w, file)?;
            }
            Ok((w.all_kept::<Gone>(GONE)?, counts::since(w)?))
        };
        let (kept, counts) = self.write(Keep::Soon, read).map_err(crate::failed)?;
        let mine = |(id, it): (uuid::Uuid, Gone)| {
            let (id, until) = (SkillGoneId(id), it.at + KEPT);
            let of = matches!(it.skill, SkillId::Home(_)) || it.base == project;
            let can = of && !it.moving && !it.swapped && until > now() && there(&Away::of(self, id, &it).skill);
            can.then_some((it.at, SkillGone { id, skill: it.skill, name: it.name, until }))
        };
        let mut gone: Vec<_> = kept.into_iter().filter_map(mine).collect();
        gone.sort_by_key(|it| std::cmp::Reverse((it.0, it.1.id)));
        Ok(SkillWays {
            goes,
            gone: gone.into_iter().map(|it| it.1).collect(),
            facts: facts.into_iter().map(|it| (it.1, it.2)).collect(),
            counts,
        })
    }
}

fn refused_back(e: &io::Error) -> No {
    match e.kind() {
        ErrorKind::PermissionDenied => {
            no(NoCode::Failed, "Nova doesn't have permission to change this folder, so the skill wasn't restored.")
        }
        _ => no(NoCode::Failed, "Couldn't restore this skill. It's still saved."),
    }
}

fn comes_with(plugin: &str) -> String {
    format!("Part of the plugin {plugin}")
}

fn way_of(base: &Path, id: &SkillId, shared: bool) -> SkillGoes {
    match found(base, id) {
        Err(no) => SkillGoes::Stays(no.words),
        Ok(_) if shared => SkillGoes::Shared,
        Ok(_) => SkillGoes::Alone,
    }
}

/// The folders of skills in this project of which git has a file, and those around them.
fn tracked(project: &Path) -> HashSet<String> {
    const SKILLS: &str = ".agents/skills/";
    let git = nova_changes::find("git").filter(|_| project.ancestors().any(files::has_git));
    let said = git.map(|git| Program::new(git, project).say(&["ls-files", "-z", "--", SKILLS], b"", GIT));
    let Some(Ok(said)) = said.filter(|it| it.as_ref().is_ok_and(|it| it.status.success())) else {
        return HashSet::new();
    };
    let mut all = HashSet::new();
    for file in said.out.split(|it| *it == 0).filter_map(|it| std::str::from_utf8(it).ok()) {
        let Some(path) = file.strip_prefix(SKILLS) else { continue };
        all.insert(path.to_owned());
        all.extend(path.match_indices('/').map(|(at, _)| path[..at].to_owned()));
    }
    all
}

/// Once a day, and at the start.
pub async fn keep(host: Arc<Host>) {
    loop {
        let clears = host.clone();
        let clear = move || {
            clears.clear_skills();
            clears.clear_swaps();
        };
        let _ = tokio::task::spawn_blocking(clear).await;
        tokio::time::sleep(Duration::from_millis(DAY as u64)).await;
    }
}

pub(crate) type Plugins = HashMap<SkillId, String>;

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Whoever may make no link gets one that everybody can make. The paths come as Nova joins them.
    #[test]
    fn a_junction_is_made_also_for_a_path_with_the_other_slash() {
        let data = tempfile::tempdir().unwrap();
        let (to, at) = (data.path().join("a b/.agents/skills/notes"), data.path().join("a b/.claude/skills/notes"));
        for folder in [&to, &at.parent().unwrap().to_owned()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(to.join("SKILL.md"), "here").unwrap();
        junction(&to, &at).unwrap();
        assert!(at.symlink_metadata().unwrap().is_symlink());
        assert_eq!(fs::read_to_string(at.join("SKILL.md")).unwrap(), "here");
        clear(&at).unwrap();
        assert!(!there(&at) && to.join("SKILL.md").is_file(), "the link alone went");
    }
}
