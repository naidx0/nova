//! A skill of the home folder on its way to another computer of the person: whole, or not at all.
use super::{Host, Package, SkillId, component, list, missing, named, received};
use crate::{carry, memory};
use nova_model::{
    ActId, Ms, No, NoCode, SkillNotice,
    carry::{Beside, Carried, CarriedFile, Carries},
};
use nova_store::{Keep, no};
use std::{fs, path::Path, sync::Arc};
use uuid::Uuid;

const BYTES: usize = 4 << 20;
const FILES: usize = 512;
/// What a picture or a font may be called. Of any other file that is no text nobody knows what is in it.
const SEEN: [&str; 14] =
    ["png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "bmp", "ttf", "otf", "woff", "woff2", "pdf", "mp3"];

pub(super) type Files = Vec<(String, Vec<u8>, bool)>;

/// Why a file has to stay, whoever looks at it: the one that has it, and the one that gets it.
fn stays(path: &str, body: &[u8]) -> Option<String> {
    let key = || if memory::secret(path) { "A key is in it".into() } else { format!("A key is in it: {path}") };
    match std::str::from_utf8(body) {
        Ok(text) if !text.contains('\0') => (memory::secret(text) || memory::secret(path)).then(key),
        _ => {
            let kind = path.rsplit_once('.').map(|it| it.1.to_ascii_lowercase()).unwrap_or_default();
            if !SEEN.contains(&&*kind) {
                return Some(format!("Nova cannot look through {path}"));
            }
            (memory::secret_in(body) || memory::secret(path)).then(key)
        }
    }
}

/// All of it, sorted by name, and when one of them was changed last.
pub(super) fn read(root: &Path) -> Result<(Files, Option<Ms>), String> {
    let cannot = |_| "Nova cannot read all of it".to_owned();
    let (mut all, mut last, mut left) = (Files::new(), None, BYTES);
    let mut pending = vec![String::new()];
    while let Some(dir) = pending.pop() {
        for one in fs::read_dir(root.join(&dir)).map_err(cannot)? {
            let one = one.map_err(cannot)?;
            let name = one.file_name().into_string().map_err(|_| "A file in it has a name that Nova cannot use")?;
            if matches!(&*name, ".git" | ".DS_Store" | "__pycache__" | "node_modules") {
                continue;
            }
            let path = format!("{dir}{name}");
            let kind = one.file_type().map_err(cannot)?;
            if kind.is_dir() && component(&name) {
                pending.push(format!("{path}/"));
                continue;
            }
            if kind.is_symlink() {
                return Err(format!("It leads to a file outside of it: {path}"));
            }
            let about = one.metadata().map_err(cannot)?;
            if !kind.is_file() || !component(&name) || path.len() > 512 {
                let key = kind.is_file() && about.len() <= BYTES as u64;
                let key = key.then(|| fs::read(one.path()).ok()).flatten().and_then(|body| stays(&path, &body));
                return Err(key.unwrap_or_else(|| format!("Nova cannot bring {path}")));
            }
            let size = usize::try_from(about.len()).unwrap_or(usize::MAX);
            left = left.checked_sub(size).ok_or("It is larger than 4 MB")?;
            if all.len() >= FILES {
                return Err("It has more than 512 files".into());
            }
            let body = fs::read(one.path()).map_err(cannot)?;
            if let Some(why) = stays(&path, &body) {
                return Err(why);
            }
            last = last.max(about.modified().ok().and_then(carry::ms));
            #[cfg(unix)]
            let runs = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0;
            #[cfg(not(unix))]
            let runs = false;
            let runs = runs || body.starts_with(b"#!");
            all.push((path, body, runs));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((all, last))
}

/// Of the names and what is in them, so that it is the same on a computer that knows nothing of a right to start.
fn stamp(files: &Files) -> Uuid {
    let words: Vec<_> = files.iter().map(|(path, body, _)| (path, Uuid::new_v5(&Uuid::NAMESPACE_OID, body))).collect();
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &serde_json::to_vec(&words).unwrap_or_default())
}

/// Whether what is in this folder still has this stamp. What cannot be read whole any more was changed.
pub(super) fn is_still(root: &Path, is: Uuid) -> bool {
    read(root).is_ok_and(|it| stamp(&it.0) == is)
}

pub(super) fn is_key(key: &str) -> bool {
    key.len() <= 512 && key.split('/').all(|part| component(part) && named(part))
}

impl Host {
    pub(crate) fn carried_skills(self: &Arc<Self>) -> Vec<Carried> {
        let Some(home) = &self.home else { return vec![] };
        let mut all = vec![];
        for it in list(Some(home), &self.folder.join(crate::servers::PLUGINS), &[]) {
            let SkillId::Home(key) = it.skill.id else { continue };
            if key.is_empty() || it.skill.notice == Some(SkillNotice::Incomplete) {
                continue;
            }
            let root = home.join(".agents/skills").join(&key);
            let read = match it.skill.notice {
                Some(SkillNotice::Unreadable) => Err("Nova cannot read all of it".into()),
                _ if !is_key(&key) => Err("Its folder has a name that Nova cannot use".into()),
                _ => read(&root),
            };
            let (files, at, stays) = match read {
                Ok((files, at)) => (files, at, None),
                Err(why) => (vec![], None, Some(why)),
            };
            let runs = files.iter().filter(|it| it.2).map(|it| it.0.clone()).collect();
            all.push(Carried {
                kind: Carries::Skill,
                key,
                name: it.skill.name,
                about: it.skill.description,
                from: String::new(),
                does: runs,
                wants: vec![],
                signs_in: false,
                starts: vec![],
                files: files.len() as u32,
                off: false,
                value: None,
                at,
                stamp: stamp(&files),
                stays,
            });
        }
        all
    }

    /// For the other computer, which was told of it with this stamp.
    pub(crate) fn skill_files(&self, key: &str, is: Uuid) -> Option<Vec<CarriedFile>> {
        let root = self.home.as_ref().filter(|_| is_key(key))?.join(".agents/skills").join(key);
        let (files, _) = read(&root).ok().filter(|it| stamp(&it.0) == is)?;
        Some(files.into_iter().map(|(path, body, runs)| carry::packs(path, &body, runs)).collect())
    }

    /// What stands at this place: nothing, or something with its stamp. Without one it cannot be read whole, so it is none that
    /// went from one computer to another. An error: nobody can tell now.
    pub(crate) fn skill_at(&self, key: &str) -> Result<Option<Option<Uuid>>, No> {
        let cannot = || no(NoCode::Failed, "Couldn't read the skills on this computer.");
        let home = self.home.as_ref().filter(|_| is_key(key)).ok_or_else(cannot)?;
        let root = home.join(".agents/skills").join(key);
        match root.symlink_metadata() {
            Ok(_) => Ok(Some(read(&root).ok().map(|it| stamp(&it.0)))),
            Err(e) if missing(&e) => Ok(None),
            Err(_) => Err(cannot()),
        }
    }

    /// Also what is no skill there, and what one of a plugin is called, is in its way.
    pub(crate) fn skill_beside(self: &Arc<Self>, it: &Carried) -> Result<Beside, No> {
        let Some(home) = self.home.as_ref().filter(|_| is_key(&it.key)) else {
            return Ok(Beside::Stays("Its folder has a name that Nova cannot use".into()));
        };
        let path = home.join(".agents/skills").join(&it.key);
        match path.symlink_metadata() {
            Err(e) if missing(&e) => {}
            at => return Ok(Beside::Other(at.ok().and_then(|it| it.modified().ok()).and_then(carry::ms))),
        }
        let mut own = vec![];
        self.plugin_skills(&mut own, &[])?;
        let taken = own.iter().any(|own| own.skill.name == it.name);
        Ok(if taken { Beside::Stays(format!("{} is here already", it.name)) } else { Beside::Missing })
    }

    pub(crate) fn lands_skill(self: &Arc<Self>, it: &Carried, files: Files) -> Result<(), No> {
        let bad = |words: String| no(NoCode::Invalid, words);
        let home = self.home.clone().filter(|_| is_key(&it.key)).ok_or_else(|| bad(carry::ANOTHER.into()))?;
        if let Some(why) = files.iter().find_map(|(path, body, _)| stays(path, body)) {
            return Err(bad(why));
        }
        let head = files.iter().find(|it| it.0 == "SKILL.md").map(|it| super::heading(&it.1[..]));
        if stamp(&files) != it.stamp || !matches!(head, Some(Ok(Some(_)))) {
            return Err(bad(carry::ANOTHER.into()));
        }
        let (id, _one) = (ActId::new(), crate::lock(&self.skills_move));
        let package = Package { name: it.key.clone(), files, at: it.at };
        package.install(self, &home, id, id.0)?;
        self.write(Keep::Disk, |w| {
            received(w, id)?;
            super::told_all(w)
        })
        .map_err(crate::failed)
    }
}
