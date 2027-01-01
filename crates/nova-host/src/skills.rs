//! Read the headings in the two skill folders, without executing anything from them.
mod carries;
pub(crate) mod facts;
pub(crate) mod gone;
mod link;
mod own;
use crate::{Host, tools};
use granit_parser::{Event, Parser};
use nova_agents::SkillFile;
use nova_model::{
    ActId, Body, Ms, No, NoCode, Skill, SkillId, SkillNotice, SkillSource, ThingId, Who, WorkspaceId, files,
};
use nova_store::{Keep, Write, no};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

// Bound the walk and the size of the answer, including on a mounted project.
const FILES: usize = 8192;
const SKILLS: usize = 1024;
const HEADER: u64 = 32 * 1024;

pub fn valid(id: &SkillId) -> bool {
    let (SkillId::Home(path) | SkillId::Project(path)) = id;
    path.len() <= 512
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !part.is_empty() && !part.starts_with('.'))
}

/// Only the two scalar entries at the top level. No aliases, includes or user-defined tags.
pub(crate) fn heading(reader: impl Read) -> io::Result<Option<(String, String)>> {
    let mut lines = BufReader::new(reader.take(HEADER)).lines();
    let Some(first) = lines.next().transpose()? else { return Ok(None) };
    if first.trim_start_matches('\u{feff}').trim_end() != "---" {
        return Ok(None);
    }
    let mut yaml = String::new();
    for line in lines {
        let line = line?;
        if line.trim_end() == "---" {
            return Ok(fields(&yaml));
        }
        yaml.push_str(&line);
        yaml.push('\n');
    }
    Ok(None)
}

fn fields(yaml: &str) -> Option<(String, String)> {
    let (mut name, mut description) = (None, None);
    let (mut depth, mut key) = (0u32, None::<std::borrow::Cow<str>>);
    for event in Parser::new_from_str(yaml) {
        match event.ok()?.0 {
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if depth == 1 {
                    key.take()?;
                }
                depth += 1;
            }
            Event::MappingEnd | Event::SequenceEnd => depth = depth.checked_sub(1)?,
            Event::Scalar(text, ..) if depth == 1 => {
                if let Some(k) = key.take() {
                    match &*k {
                        "name" => name = Some(text.trim().to_owned()),
                        "description" => description = Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
                        _ => {}
                    }
                } else {
                    key = Some(text);
                }
            }
            Event::Alias(..) => return None,
            _ => {}
        }
    }
    let (name, description) = (name?, description?);
    let named = named(&name);
    (named && !description.is_empty() && description.len() <= 4096).then_some((name, description))
}

pub(crate) fn named(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(char::is_alphanumeric)
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A change starts a new program on the next turn. A running one need not scan either disk each time.
pub fn changed(w: &mut Write, project: WorkspaceId) -> nova_store::Result<()> {
    w.keep("skills", project.0, Some(&Uuid::new_v4()))
}

pub fn settings(w: &Write, thing: ThingId) -> nova_store::Result<(Option<Uuid>, Vec<SkillId>)> {
    let Some(thread) = w.thing(thing)? else { return Ok(Default::default()) };
    let off = w.workspace(thread.workspace)?.map(|s| s.skills_off).unwrap_or_default();
    Ok((w.kept("skills", thread.workspace.0)?, off))
}

/// For programs which hear the instructions only once. Never resume the old talk with a new list,
/// even if the computer restarts before the program is ready. The thread provides the words again.
pub fn prepare(w: &mut Write, thing: ThingId, agent: &str, skills: &[SkillFile]) -> nova_store::Result<()> {
    let key = Uuid::new_v5(&thing.0, agent.as_bytes());
    let offered: Vec<_> = skills.iter().filter(|s| s.on).map(|s| (&s.skill, &s.file)).collect();
    let stamp = (!offered.is_empty()).then(|| Uuid::new_v5(&key, &serde_json::to_vec(&offered).unwrap_or_default()));
    if w.kept::<Uuid>("skills told", key)? != stamp {
        let (resume, n) = w.talk(thing, agent)?;
        // A copy of a session begins only now, and hears the new list.
        if resume.is_some_and(|it| nova_agents::original(&it).is_none()) {
            w.set_talk(thing, agent, None, n)?;
        }
        w.keep("skills told", key, stamp.as_ref())?;
    }
    Ok(())
}

/// Those that a message names behind `/`.
pub fn named_in<'a>(skills: &'a [SkillFile], text: &str) -> Vec<&'a SkillFile> {
    let found = text.split_whitespace().filter_map(|word| {
        skills.iter().rfind(|it| {
            let plugin = matches!(&it.skill.id, SkillId::Home(id) if id.starts_with("plugins/"));
            it.on
                && (word.strip_prefix('/') == Some(&it.skill.name)
                    || plugin && word.strip_prefix('@') == Some(&it.skill.name))
        })
    });
    found.collect()
}

/// Before a message that names skills: which those are and where. So no program has to know the word, and none refuses a
/// message for it.
pub fn asked_for(found: &[&SkillFile]) -> String {
    let found: Vec<_> = found.iter().map(|it| format!("{} ({})", it.skill.name, it.file.display())).collect();
    if found.is_empty() {
        String::new()
    } else {
        format!("Read these skills and do as they say: {}\n\n", found.join(", "))
    }
}

fn missing(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

fn problem(local: bool, path: String, notice: SkillNotice) -> SkillFile {
    let name =
        if path.is_empty() { if local { "Project skills" } else { "Personal skills" } } else { &path }.to_owned();
    let id = if local { SkillId::Project(path) } else { SkillId::Home(path) };
    let skill = Skill { id, name, description: String::new(), notice: Some(notice) };
    SkillFile { skill, file: PathBuf::new(), on: false }
}

pub fn list(home: Option<&Path>, project: &Path, off: &[SkillId]) -> Vec<SkillFile> {
    let mut all = vec![];
    let mut left = FILES;
    for (base, local) in [(home.filter(|h| *h != project), false), (Some(project), true)] {
        let Some(base) = base else { continue };
        let mut pending = vec![(base.join(".agents/skills"), String::new())];
        let mut incomplete = false;
        while let Some((dir, path)) = pending.pop() {
            if all.len() >= SKILLS {
                incomplete = true;
                break;
            }
            if !path.is_empty() {
                let file = dir.join("SKILL.md");
                match file.symlink_metadata() {
                    Ok(meta) if meta.is_file() => {
                        match fs::File::open(&file).and_then(heading) {
                            Ok(Some((name, description))) => {
                                let id = if local { SkillId::Project(path) } else { SkillId::Home(path) };
                                if valid(&id) {
                                    let on = !off.contains(&id);
                                    let skill = Skill { id, name, description, notice: None };
                                    all.push(SkillFile { skill, file, on });
                                }
                            }
                            Err(_) => all.push(problem(local, path, SkillNotice::Unreadable)),
                            Ok(None) => {}
                        }
                        // Examples inside a skill never become skills of their own.
                        continue;
                    }
                    Ok(_) => continue,
                    Err(e) if missing(&e) => {}
                    Err(_) => {
                        all.push(problem(local, path, SkillNotice::Unreadable));
                        continue;
                    }
                }
            }
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if missing(&e) => continue,
                Err(_) => {
                    all.push(problem(local, path, SkillNotice::Unreadable));
                    continue;
                }
            };
            for entry in entries {
                if left == 0 {
                    incomplete = true;
                    break;
                }
                left -= 1;
                let Ok(entry) = entry else {
                    incomplete = true;
                    continue;
                };
                let Ok(part) = entry.file_name().into_string() else {
                    incomplete = true;
                    continue;
                };
                if part.starts_with('.') {
                    continue;
                }
                let child = if path.is_empty() { part } else { format!("{path}/{part}") };
                match entry.file_type() {
                    Ok(kind) if !kind.is_dir() => {}
                    Ok(_) if child.len() <= 512 => pending.push((entry.path(), child)),
                    _ => incomplete = true,
                }
            }
        }
        if incomplete {
            all.push(problem(local, String::new(), SkillNotice::Incomplete));
        }
    }
    // Claude Code already lists links in its own folders. Compare their targets, not their names.
    if !all.is_empty() {
        let mut native = std::collections::HashSet::new();
        for base in home.into_iter().chain([project]) {
            if let Ok(entries) = fs::read_dir(base.join(".claude/skills")) {
                native
                    .extend(entries.take(FILES).flatten().filter_map(|e| files::real(e.path().join("SKILL.md")).ok()));
            }
        }
        if !native.is_empty() {
            for entry in &mut all {
                if entry.skill.switchable() && files::real(&entry.file).is_ok_and(|f| native.contains(&f)) {
                    entry.skill.notice = Some(SkillNotice::Claude);
                }
            }
        }
    }
    all.sort_by(|a, b| (&a.skill.name, &a.skill.id).cmp(&(&b.skill.name, &b.skill.id)));
    all
}

impl Host {
    fn skill_project(self: &Arc<Self>, workspace: WorkspaceId) -> Result<PathBuf, No> {
        self.write(Keep::Soon, |w| {
            if w.workspace(workspace)?.is_none() {
                return Ok(None);
            }
            tools::folder_of(self, w, workspace).map(Some)
        })
        .map_err(crate::failed)?
        .ok_or_else(|| no(NoCode::Missing, "This project is no longer here."))
    }

    pub fn skills(self: &Arc<Self>, workspace: WorkspaceId) -> Result<Vec<Skill>, No> {
        let folder = self.skill_project(workspace)?;
        let mut all = list(self.home.as_deref(), &folder, &[]);
        self.plugin_skills(&mut all, &[])?;
        Ok(all.into_iter().map(|it| it.skill).collect())
    }
}

/// Paths are relative to one skill. A name has to work on both kinds of computer.
pub(crate) fn component(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|tail| tail.chars().count() == 1 && "0123456789¹²³".contains(tail))
        });
    !part.is_empty()
        && part.len() <= 200
        && !device
        && !part.starts_with('.')
        && !part.ends_with(['.', ' '])
        && !part.contains(['/', '\\', ':', '|', '*', '?', '"', '<', '>'])
        && !part.chars().any(char::is_control)
}

struct Package {
    /// Its folder, also in other ones.
    name: String,
    files: Vec<(String, Vec<u8>, bool)>,
    /// When it was changed last where it came from.
    at: Option<Ms>,
}

// The rename and the receipt are on different disks. Between them keep the identity of the
// exact request and of what it put there. A repeat need not fetch the repository again.
const ADDING: &str = "adding skill";
#[derive(serde::Serialize, serde::Deserialize)]
struct Adding {
    request: Uuid,
    name: String,
    files: Vec<(String, Uuid)>,
}

impl Adding {
    fn landed(&self, project: &Path) -> bool {
        let folder = project.join(".agents/skills").join(&self.name);
        if !component(&self.name)
            || !real_folder(&project.join(".agents"))
            || !real_folder(&project.join(".agents/skills"))
            || !real_folder(&folder)
        {
            return false;
        }
        self.files.iter().all(|(path, stamp)| {
            let mut file = folder.clone();
            for part in path.split('/') {
                if !component(part) || !real_folder(&file) {
                    return false;
                }
                file.push(part);
            }
            file.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= 8 << 20)
                && fs::read(file).is_ok_and(|bytes| Uuid::new_v5(&self.request, &bytes) == *stamp)
        })
    }
}

/// Every window looks at the list again, and the next turn begins with another one.
fn told_all(w: &mut Write) -> nova_store::Result<()> {
    for space in w.workspaces()? {
        changed(w, space.id)?;
        w.put_workspace(space)?;
    }
    Ok(())
}

pub fn received(w: &mut Write, id: ActId) -> nova_store::Result<()> {
    w.keep::<Adding>(ADDING, id.0, None)
}

impl Host {
    pub async fn add_skill(
        self: &Arc<Self>,
        id: ActId,
        workspace: WorkspaceId,
        source: &SkillSource,
    ) -> Result<(), No> {
        let project = self.skill_project(workspace)?;
        let request = Uuid::new_v5(&id.0, &serde_json::to_vec(&(workspace, source)).map_err(|_| could_not_save())?);
        if let Some(adding) = self.write(Keep::Soon, |w| w.kept::<Adding>(ADDING, id.0)).map_err(crate::failed)? {
            if adding.request != request {
                return Err(no(NoCode::Clash, "This request already belongs to another skill."));
            }
            let path = project.clone();
            if tokio::task::spawn_blocking(move || adding.landed(&path)).await.unwrap_or(false) {
                return Ok(());
            }
        }
        let package = match source {
            SkillSource::Talk { thing, items, name, description } => {
                let description = description.trim();
                if !named(name) || !component(name) || description.is_empty() || description.len() > 4096 {
                    return Err(no(NoCode::Invalid, "Give the skill a short name and a description."));
                }
                if items.is_empty() || items.len() > 64 {
                    return Err(no(NoCode::Invalid, "Choose between 1 and 64 messages."));
                }
                let words = self
                    .write(Keep::Soon, |w| {
                        let other = || no(NoCode::Forbidden, "Choose messages from this talk in this project.");
                        if w.thing(*thing)?.is_none_or(|t| t.workspace != workspace) {
                            return Err(other().into());
                        }
                        let mut words = String::new();
                        for id in items {
                            let item = w.item(*id)?.ok_or_else(|| no(NoCode::Missing, "A chosen message is gone."))?;
                            if item.thing != *thing {
                                return Err(other().into());
                            }
                            let text = match item.body {
                                Body::Words { done: true, text } => text,
                                Body::Said(s) if s.by == Who::Me => s.text,
                                _ => return Err(no(NoCode::Invalid, "Choose your message or a finished reply.").into()),
                            };
                            if text.trim().is_empty() || text.len() + words.len() > 256 * 1024 {
                                return Err(no(
                                    NoCode::Invalid,
                                    "Choose a shorter set of messages with words in them.",
                                )
                                .into());
                            }
                            if !words.is_empty() {
                                words.push_str("\n\n");
                            }
                            words.push_str(&text);
                        }
                        Ok(words)
                    })
                    .map_err(|e| match e {
                        nova_store::Error::No(reason) => reason,
                        other => crate::failed(other),
                    })?;
                let description = serde_json::json!(description);
                let text = format!("---\nname: {name}\ndescription: {description}\n---\n\n{words}\n");
                Package { name: name.clone(), files: vec![("SKILL.md".to_owned(), text.into_bytes(), false)], at: None }
            }
            SkillSource::Link(offer) => self.fetch_skill(offer).await?,
        };
        let host = self.clone();
        tokio::task::spawn_blocking(move || package.install(&host, &project, id, request))
            .await
            .unwrap_or_else(|_| Err(could_not_save()))
    }
}

fn could_not_save() -> No {
    no(NoCode::Failed, "Nova could not save the skill in this project.")
}

impl Package {
    fn install(self, host: &Arc<Host>, project: &Path, id: ActId, request: Uuid) -> Result<(), No> {
        if !self.name.split('/').all(|part| named(part) && component(part))
            || self.files.iter().any(|(name, ..)| name.len() > 512 || !name.split('/').all(component))
        {
            return Err(no(NoCode::Invalid, "This skill has a file name Nova cannot use."));
        }
        if project.starts_with(host.folder.join("work")) {
            fs::create_dir_all(project).map_err(|_| could_not_save())?;
        }
        let mut root = project.to_owned();
        let (above, last) = self.name.rsplit_once('/').map_or((None, &*self.name), |(above, it)| (Some(above), it));
        for dir in [".agents", "skills"].into_iter().chain(above.into_iter().flat_map(|it| it.split('/'))) {
            root.push(dir);
            match fs::create_dir(&root) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && real_folder(&root) => {}
                _ => return Err(could_not_save()),
            }
        }
        // What lies in a skill is a part of it, and none of its own.
        if above.is_some() && root.join("SKILL.md").symlink_metadata().is_ok() {
            return Err(could_not_save());
        }
        let destination = root.join(last);
        let exists = || no(NoCode::Clash, "This project already has a folder with that name.");
        if destination.symlink_metadata().is_ok() {
            return Err(exists());
        }
        // A window can see either the whole folder or none of it. It never reads a half-written skill.
        let stage = tempfile::Builder::new().prefix(".nova-").tempdir_in(&root).map_err(|_| could_not_save())?;
        let mut adding = Adding { request, name: self.name, files: vec![] };
        for (name, body, executable) in self.files {
            let file = stage.path().join(&name);
            adding.files.push((name, Uuid::new_v5(&request, &body)));
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).map_err(|_| could_not_save())?;
            }
            let mut options = fs::OpenOptions::new();
            if executable {
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
            }
            let mut file = options.create_new(true).write(true).open(file).map_err(|_| could_not_save())?;
            file.write_all(&body).and_then(|()| file.sync_all()).map_err(|_| could_not_save())?;
            if let Some(at) = self.at.and_then(|at| u64::try_from(at).ok()) {
                // Only what the list says of it. Without that it is as good.
                _ = file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(at));
            }
        }
        host.write(Keep::Disk, |w| w.keep(ADDING, id.0, Some(&adding))).map_err(crate::failed)?;
        put_new(stage.path(), &destination).map_err(|e| {
            let _ = host.write(Keep::Disk, |w| received(w, id));
            if e.kind() == io::ErrorKind::AlreadyExists || destination.symlink_metadata().is_ok() {
                exists()
            } else {
                could_not_save()
            }
        })
    }
}

fn real_folder(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_dir()
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn put_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
fn put_new(from: &Path, to: &Path) -> io::Result<()> {
    // Windows says the same of a file that is held for a moment and of what stands there already.
    if to.symlink_metadata().is_ok() { fs::rename(from, to) } else { nova_first::patient(|| fs::rename(from, to)) }
}
