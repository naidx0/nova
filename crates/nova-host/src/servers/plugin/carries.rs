//! A plugin on its way to another computer of the person: what it is made of, and only the files that it came with.
use super::*;
use nova_model::{
    NoCode, Server, ServerId,
    carry::{Beside, Carried, CarriedFile, Carries},
};
use nova_store::Write;
use std::path::PathBuf;

const CHANGED: &str = "Its files were changed after it was added";

/// What lies there, without what programs leave behind and without links. Only for one that an older Nova added.
fn paths(root: &Path) -> Vec<String> {
    let (mut all, mut pending) = (vec![], vec![String::new()]);
    while let Some(dir) = pending.pop() {
        for one in fs::read_dir(root.join(&dir)).into_iter().flatten().flatten() {
            let Ok(name) = one.file_name().into_string() else { continue };
            let Ok(kind) = one.file_type() else { continue };
            if ["__pycache__", "node_modules", ".git"].contains(&&*name) || all.len() >= 512 {
                continue;
            }
            match kind.is_dir() {
                true => pending.push(format!("{dir}{name}/")),
                false if kind.is_file() => all.push(format!("{dir}{name}")),
                false => {}
            }
        }
    }
    all
}

/// The files that the person looked at when they added it, or nothing when one of them is another one now.
fn came_with(root: &Path, it: &Installed) -> Option<Files> {
    let paths = if it.files.is_empty() { paths(root) } else { it.files.clone() };
    let mut files = Files::new();
    for path in paths {
        let file = root.join(&path);
        let Ok(about) = file.symlink_metadata() else { continue };
        if !about.is_file() || about.len() > 4 << 20 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else { continue };
        if crate::memory::secret(&text) || text.contains('\0') {
            continue;
        }
        #[cfg(unix)]
        let runs = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0;
        #[cfg(not(unix))]
        let runs = false;
        files.insert(path, (text, runs));
    }
    (source(&files) == Some(it.source)).then_some(files)
}

/// Of the words in it and the parts that are used. Whether one can start a file is another thing on Windows.
fn stamp(files: &Files, parts: &[String]) -> Uuid {
    let words: Vec<_> = files.iter().map(|(path, (text, _))| (path, text)).collect();
    let mut parts = parts.to_vec();
    parts.sort_unstable();
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &serde_json::to_vec(&(words, parts)).unwrap_or_default())
}

/// The page of its maker, as they say it.
fn from(manifest: &Value) -> Option<String> {
    let page = |it: &Value| Some(it.as_str().or(it["url"].as_str())?.trim().to_owned());
    let page = ["repository", "homepage"].iter().find_map(|it| page(&manifest[*it]))?;
    let page = page.trim_start_matches("git+").trim_start_matches("https://").trim_end_matches(".git");
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./~".contains(c);
    (!page.is_empty() && page.len() <= 200 && page.chars().all(plain)).then(|| page.to_owned())
}

fn manifest(files: &Files) -> Option<Value> {
    let it = [".claude-plugin/plugin.json", ".codex-plugin/plugin.json"].iter().find_map(|it| files.get(*it))?;
    serde_json::from_str(&it.0).ok()
}

/// A name that an agent calls something by, of each part that has one.
fn called(part: &str) -> Option<&str> {
    part.strip_prefix("Skill /").or(part.strip_prefix("Command /"))
}

/// One that made room for another one of its name, with its services as they stood. Its files stay where they are.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Aside {
    plugin: Installed,
    servers: Vec<Server>,
}

impl Aside {
    pub fn folder(&self) -> &str {
        &self.plugin.folder
    }
}

fn told_all(w: &mut Write) -> nova_store::Result<()> {
    w.workspaces()?.into_iter().try_for_each(|space| skills::changed(w, space.id))
}

/// The one of this name. Each that is added has an id of its own, also when it is the same one again.
pub(crate) fn named(w: &Write, name: &str) -> nova_store::Result<Option<Uuid>> {
    Ok(w.all_kept::<Installed>(PLUGINS)?.into_iter().find(|(_, it)| it.view.name == name).map(|it| it.0))
}

/// Its services that are off. None: it is not here.
pub(crate) fn off(w: &Write, id: Uuid) -> nova_store::Result<Option<Vec<ServerId>>> {
    let Some(plugin) = w.kept::<Installed>(PLUGINS, id)? else { return Ok(None) };
    let of = w.servers()?.into_iter().filter(|it| !it.on && plugin.servers.contains(&it.id));
    Ok(Some(of.map(|it| it.id).collect()))
}

pub(crate) fn goes(w: &mut Write, id: Uuid) -> nova_store::Result<Option<Aside>> {
    let Some(plugin) = w.kept::<Installed>(PLUGINS, id)? else { return Ok(None) };
    let mut servers = vec![];
    for id in &plugin.servers {
        servers.extend(crate::servers::carries::goes(w, *id)?);
    }
    w.keep::<Installed>(PLUGINS, id, None)?;
    told_all(w)?;
    Ok(Some(Aside { plugin, servers }))
}

pub(crate) fn comes(w: &mut Write, it: Aside) -> nova_store::Result<()> {
    if named(w, &it.plugin.view.name)?.is_some() {
        return crate::tools::refuse(NoCode::Clash, "Something new has its name here, so nothing was changed.");
    }
    it.servers.into_iter().try_for_each(|it| crate::servers::carries::comes(w, it))?;
    w.keep(PLUGINS, it.plugin.view.id, Some(&it.plugin))?;
    told_all(w)
}

/// For good, all but its files.
pub(crate) fn ends(w: &mut Write, it: Aside) -> nova_store::Result<()> {
    it.servers.into_iter().try_for_each(|it| crate::servers::carries::ends(w, it))
}

impl Host {
    fn bundle(&self, it: &Installed) -> PathBuf {
        self.folder.join(PLUGINS).join(&it.folder)
    }

    pub(crate) fn carried_plugins(self: &Arc<Self>) -> Came<Vec<Carried>> {
        let mut all = vec![];
        for it in self.installed()? {
            let root = self.bundle(&it);
            let files = came_with(&root, &it);
            let made = root.metadata().and_then(|it| it.created().or(it.modified())).ok();
            let manifest = files.as_ref().and_then(manifest);
            let about = manifest.as_ref().and_then(|it| it["description"].as_str()).unwrap_or_default();
            let mut starts = vec![];
            for part in files.iter().filter_map(|it| inspect(it).ok()).flat_map(|it| it.0.parts.into_iter().zip(it.1)) {
                if let (label, Part::Server(one)) = part
                    && it.view.parts.contains(&label)
                {
                    starts.push(one.reach);
                }
            }
            all.push(Carried {
                kind: Carries::Plugin,
                key: it.view.name.clone(),
                name: it.view.name.clone(),
                about: about.trim().lines().next().unwrap_or_default().into(),
                from: manifest.as_ref().and_then(from).unwrap_or_default(),
                files: files.as_ref().map_or(0, |it| it.len() as u32),
                stamp: stamp(files.as_ref().unwrap_or(&Files::new()), &it.view.parts),
                does: it.view.parts,
                wants: vec![],
                signs_in: false,
                starts,
                off: false,
                value: None,
                at: made.and_then(crate::carry::ms),
                stays: files.is_none().then(|| CHANGED.into()),
            });
        }
        Ok(all)
    }

    /// The one of this name: its id and its stamp.
    pub(crate) fn plugin_at(self: &Arc<Self>, name: &str) -> Came<Option<(Uuid, Uuid)>> {
        let Some(it) = self.installed()?.into_iter().find(|it| it.view.name == name) else { return Ok(None) };
        let files = came_with(&self.bundle(&it), &it).unwrap_or_default();
        Ok(Some((it.view.id, stamp(&files, &it.view.parts))))
    }

    /// For the other computer, which was told of it with this stamp.
    pub(crate) fn plugin_files(self: &Arc<Self>, name: &str, is: Uuid) -> Came<Option<Vec<CarriedFile>>> {
        let Some(it) = self.installed()?.into_iter().find(|it| it.view.name == name) else { return Ok(None) };
        let files = came_with(&self.bundle(&it), &it).filter(|files| stamp(files, &it.view.parts) == is);
        let one = |(path, (text, runs)): (String, (String, bool))| crate::carry::packs(path, text.as_bytes(), runs);
        Ok(files.map(|all| all.into_iter().map(one).collect()))
    }

    /// Whether something here has one of its names already. Then nothing of it can be added.
    pub(crate) fn plugin_beside(self: &Arc<Self>, it: &Carried) -> Came<Beside> {
        let home = skills::list(self.home.as_deref(), &self.folder.join(PLUGINS), &[]);
        let own = self.installed()?;
        let taken = |name: &str| {
            home.iter().any(|s| s.skill.name == name) || own.iter().any(|p| p.skills.iter().any(|(_, n, _)| n == name))
        };
        if let Some(name) = it.does.iter().filter_map(|part| called(part)).find(|name| taken(name)) {
            return Ok(Beside::Stays(format!("{name} is here already")));
        }
        let servers = self.write(super::super::Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
        let name = |part: &String| Some(part.strip_prefix("Server ")?.split_once(':')?.0.to_owned());
        let mut names = it.does.iter().filter_map(name);
        let found = names.find(|name| name == nova_mcp::NOVA || servers.iter().any(|s| s.name == *name));
        let found = found.or(servers.iter().find(|s| it.starts.contains(&s.reach)).map(|s| s.name.clone()));
        Ok(found.map_or(Beside::Missing, |name| Beside::Stays(format!("{name} is here already"))))
    }

    /// Looked at once more, as if the person had chosen its folder here, and then all of it at once.
    pub(crate) fn lands_plugin(
        self: &Arc<Self>,
        it: &Carried,
        all: Vec<(String, Vec<u8>, bool)>,
        new: Uuid,
    ) -> Came<Uuid> {
        let mut files = Files::new();
        for (path, body, runs) in all {
            let text = String::from_utf8(body).map_err(|_| failed("It has a file that Nova cannot read"))?;
            let inside = path.split('/').enumerate().all(|(n, part)| {
                skills::component(part)
                    || n == 0 && matches!(part, ".claude-plugin" | ".codex-plugin") && path.contains('/')
                    || path == ".mcp.json"
            });
            if !inside || path.len() > 512 {
                return Err(failed("It has a file name that Nova cannot use"));
            }
            if crate::memory::secret(&text) || text.contains('\0') {
                return Err(failed("A key is in it"));
            }
            // Windows does not know which one can be started.
            let runs = cfg!(unix) && (runs || text.starts_with("#!"));
            files.insert(path, (text, runs));
        }
        let (view, parts) = inspect(&files).map_err(failed)?;
        let chosen: Vec<_> = (0..parts.len()).filter(|n| it.does.contains(&view.parts[*n])).collect();
        let used: Vec<_> = chosen.iter().map(|n| view.parts[*n].clone()).collect();
        if view.name != it.key || used.len() != it.does.len() || stamp(&files, &used) != it.stamp {
            return Err(failed(crate::carry::ANOTHER));
        }
        self.installs(files, view, parts, &chosen, new)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_store::{Keep, Store};

    fn adds(w: &mut Write, name: &str) -> nova_store::Result<Uuid> {
        let id = Uuid::now_v7();
        let view = Plugin { id, name: name.into(), parts: vec![], defaults: 0, issue: None, servers: vec![] };
        let (folder, source) = (id.to_string(), Uuid::nil());
        let it = Installed { view, source, folder, servers: vec![], skills: vec![], hooks: vec![], files: vec![] };
        w.keep(PLUGINS, id, Some(&it)).map(|()| id)
    }

    /// Another one of its name was added after one looked. That one was never to go, so it stays and nothing comes beside it.
    #[test]
    fn what_was_added_by_its_name_since_one_looked_stays() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Store::open(&dir.path().join("nova.db")).unwrap();
        book.write(Keep::Disk, |w| {
            let looked_at = adds(w, "shop")?;
            let aside = goes(w, looked_at)?.unwrap();
            let newer = adds(w, "shop")?;
            assert!(goes(w, looked_at)?.is_none());
            assert!(matches!(comes(w, aside), Err(nova_store::Error::No(no)) if no.code == NoCode::Clash));
            let all: Vec<_> = w.all_kept::<Installed>(PLUGINS)?.into_iter().map(|it| it.0).collect();
            assert_eq!(all, [newer]);
            Ok(())
        })
        .unwrap();
    }
}
