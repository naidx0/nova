//! A local plugin is read into a bounded snapshot. No vendor program runs to inspect it.
pub(crate) mod carries;
use super::{Came, failed, paste};
use crate::{Host, skills};
use nova_model::servers::{Plugin, Reach};
use serde_json::Value;
use std::{collections::BTreeMap, fs, io::Read, path::Path, sync::Arc};
use uuid::Uuid;

type Files = BTreeMap<String, (String, bool)>;
const ROOT: &str = "${CLAUDE_PLUGIN_ROOT}";

fn snapshot(root: &Path) -> Result<Files, &'static str> {
    let mut files = Files::new();
    let mut entries = 0;
    let mut pending = vec![String::new()];
    let mut left = 4u64 * 1024 * 1024;
    let bad = "Choose a plugin folder with readable text files and no links.";
    if !root.is_absolute() || !root.symlink_metadata().map_err(|_| bad)?.is_dir() {
        return Err(bad);
    }
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(root.join(&dir)).map_err(|_| bad)? {
            let entry = entry.map_err(|_| bad)?;
            let name = entry.file_name().into_string().map_err(|_| bad)?;
            if matches!(name.as_str(), ".git" | ".DS_Store") {
                continue;
            }
            let path = format!("{dir}{name}");
            if !skills::component(&name) && !matches!(path.as_str(), ".claude-plugin" | ".codex-plugin" | ".mcp.json") {
                return Err(bad);
            }
            entries += 1;
            if entries > 512 || path.len() > 512 {
                return Err("The plugin has too many files or long paths.");
            }
            let kind = entry.file_type().map_err(|_| bad)?;
            if kind.is_dir() {
                pending.push(format!("{path}/"));
                continue;
            }
            if !kind.is_file() {
                return Err(bad);
            }
            let mut text = String::new();
            fs::File::open(entry.path()).map_err(|_| bad)?.take(left + 1).read_to_string(&mut text).map_err(|_| bad)?;
            left = left.checked_sub(text.len() as u64).ok_or("Choose a plugin smaller than 4 MB.")?;
            if crate::memory::secret(&text) || text.contains('\0') {
                return Err("Remove private values and binary files first.");
            }
            #[cfg(unix)]
            let executable =
                std::os::unix::fs::PermissionsExt::mode(&entry.metadata().map_err(|_| bad)?.permissions()) & 0o111 != 0;
            #[cfg(not(unix))]
            let executable = false;
            files.insert(path, (text, executable));
        }
    }
    Ok(files)
}

/// Of these very files.
fn source(files: &Files) -> Option<Uuid> {
    Some(Uuid::new_v5(&Uuid::NAMESPACE_OID, &serde_json::to_vec(files).ok()?))
}

enum Part {
    Skill(String, String, String),
    Server(paste::Pasted),
    Hook(String),
}

fn inspect(files: &Files) -> Result<(Plugin, Vec<Part>), &'static str> {
    let bad = "Check the plugin manifest, skills, commands, servers and hooks.";
    let read = |key: &str| serde_json::from_str::<Value>(&files.get(key).ok_or(bad)?.0).map_err(|_| bad);
    let mut manifests =
        [".claude-plugin/plugin.json", ".codex-plugin/plugin.json"].into_iter().filter(|p| files.contains_key(*p));
    let manifest = read(manifests.next().ok_or("No Claude Code or Codex plugin manifest here.")?)?;
    if manifests.next().is_some() {
        return Err("Choose a folder with one plugin manifest.");
    }
    let name = manifest["name"].as_str().filter(|s| skills::named(s)).ok_or(bad)?;
    if ["agents", "lspServers", "outputStyles"].iter().any(|key| manifest.get(key).is_some())
        || [("skills", "skills"), ("commands", "commands")].iter().any(|(key, dir)| {
            manifest.get(key).is_some_and(|v| {
                v.as_str().is_none_or(|s| s.strip_prefix("./").unwrap_or(s).trim_end_matches('/') != *dir)
            })
        })
    {
        return Err(
            "Choose a plugin with standard skills and commands folders and no extra agents or language servers.",
        );
    }
    let id = source(files).ok_or(bad)?;
    let mut parts = vec![];
    let mut items = vec![];
    let mut add = |label: String, item| {
        if label.len() > 512 || label.chars().any(char::is_control) || parts.contains(&label) || parts.len() >= 64 {
            return Err(bad);
        }
        parts.push(label);
        items.push(item);
        Ok(())
    };
    for (path, (text, _)) in files {
        if path.starts_with("skills/") && path.ends_with("/SKILL.md") {
            let (title, description) = skills::heading(text.as_bytes()).map_err(|_| bad)?.ok_or(bad)?;
            add(format!("Skill /{title}"), Part::Skill(path.clone(), title, description))?;
        } else if path.starts_with("commands/") && path.ends_with(".md") {
            let title = path[9..path.len() - 3].split('/').next_back().filter(|s| skills::named(s)).ok_or(bad)?;
            add(format!("Command /{title}"), Part::Skill(path.clone(), title.into(), "Plugin command".into()))?;
        }
    }
    let section = |key: &str, default: &str| match &manifest[key] {
        Value::Null if !files.contains_key(default) => Ok(None),
        Value::Null => read(default).map(Some),
        Value::String(path) => read(path.strip_prefix("./").unwrap_or(path)).map(Some),
        value => Ok(Some(value.clone())),
    };
    if let Some(config) = section("mcpServers", ".mcp.json")? {
        let token = format!("plugin-root-{id}");
        for mut server in paste::read(&config.to_string().replace(ROOT, &token)).map_err(|_| bad)? {
            if let Reach::Program { command, args } = &mut server.reach {
                for word in std::iter::once(command).chain(args) {
                    *word = word.replace(&token, ROOT);
                }
            }
            if !server.keys.is_empty() {
                return Err("Add a server with private values separately.");
            }
            let what = match &server.reach {
                Reach::Program { command, args } => {
                    std::iter::once(command).chain(args).cloned().collect::<Vec<_>>().join(" ")
                }
                Reach::Address(url) => url.clone(),
            };
            add(format!("Server {}: {what}", server.name), Part::Server(server))?;
        }
    }
    if let Some(config) = section("hooks", "hooks/hooks.json")? {
        let hooks = config.get("hooks").unwrap_or(&config).as_object().ok_or(bad)?;
        if hooks.len() != 1 {
            return Err(bad);
        }
        for group in
            hooks.get("SessionStart").and_then(Value::as_array).ok_or("Only SessionStart hooks are supported.")?
        {
            for hook in group["hooks"].as_array().ok_or(bad)? {
                if hook["type"] != "command" || group.get("matcher").is_some() {
                    return Err(bad);
                }
                let command = hook["command"].as_str().ok_or(bad)?;
                add(format!("SessionStart: {command}"), Part::Hook(command.into()))?;
            }
        }
    }
    if parts.is_empty() {
        return Err("No skills, commands, servers or hooks found.");
    }
    let defaults = items.iter().take_while(|item| !matches!(item, Part::Hook(_))).count();
    Ok((Plugin { id, name: name.into(), parts, defaults, issue: None, servers: vec![] }, items))
}

pub(crate) const PLUGINS: &str = "plugins";

fn skill_id(plugin: Uuid, name: &str) -> nova_model::SkillId {
    nova_model::SkillId::Home(format!("{PLUGINS}/{plugin}/{name}"))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Installed {
    view: Plugin,
    source: Uuid,
    folder: String,
    servers: Vec<super::ServerId>,
    skills: Vec<(String, String, String)>,
    hooks: Vec<String>,
    /// All that came with it, by path. What its programs wrote there later is not in it. Empty: an older Nova added it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
}

impl Host {
    pub(super) async fn preview(self: &Arc<Self>, folder: String) -> Came<Plugin> {
        let host = self.clone();
        super::spawn_blocking(move || {
            let (mut view, parts) = inspect(&snapshot(Path::new(&folder)).map_err(failed)?).map_err(failed)?;
            let servers = host.write(super::Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
            let home = skills::list(host.home.as_deref(), &host.folder.join(PLUGINS), &[]);
            let installed = host.installed()?;
            for (part, label) in parts.iter().zip(&mut view.parts) {
                let taken = match part {
                    Part::Skill(_, name, _) => {
                        home.iter().any(|s| s.skill.name == *name)
                            || installed.iter().any(|p| p.skills.iter().any(|(_, n, _)| n == name))
                    }
                    Part::Server(one) => {
                        one.name == nova_mcp::NOVA || servers.iter().any(|s| s.name == one.name || s.reach == one.reach)
                    }
                    Part::Hook(_) => false,
                };
                if taken {
                    label.push_str(" (already in use)")
                }
            }
            Ok(view)
        })
        .await
        .map_err(|_| failed("Could not read the folder."))?
    }

    pub(crate) fn clean_plugins(self: &Arc<Self>) {
        let Ok(dirs) = fs::read_dir(self.folder.join(PLUGINS)) else { return };
        let Ok(saved) = self.installed() else { return };
        let Some(aside) = self.plugins_aside() else { return };
        for dir in dirs.flatten() {
            let name = dir.file_name();
            let known = saved.iter().map(|p| &p.folder).chain(&aside).any(|it| name == it.as_str());
            if name.to_string_lossy().starts_with("bundle-") && !known {
                let _ = fs::remove_dir_all(dir.path());
            }
        }
    }

    fn installed(self: &Arc<Self>) -> Came<Vec<Installed>> {
        self.write(super::Keep::Soon, |w| Ok(w.all_kept::<Installed>(PLUGINS)?.into_iter().map(|(_, p)| p).collect()))
            .map_err(crate::failed)
    }

    pub(super) fn plugins(self: &Arc<Self>) -> Came<super::Got> {
        Ok(super::Got::Plugins(
            self.installed()?.into_iter().map(|p| Plugin { servers: p.servers, ..p.view }).collect(),
        ))
    }

    /// For another computer of the person: their names and which services came with them, and nothing of what they run.
    pub(crate) fn plugins_there(self: &Arc<Self>) -> Came<super::Got> {
        let told = |p: Installed| Plugin { parts: vec![], defaults: 0, issue: None, servers: p.servers, ..p.view };
        Ok(super::Got::Plugins(self.installed()?.into_iter().map(told).collect()))
    }

    pub(super) async fn install(self: &Arc<Self>, folder: String, id: Uuid, selected: Vec<usize>) -> Came<super::Got> {
        let host = self.clone();
        super::spawn_blocking(move || {
            let files = snapshot(Path::new(&folder)).map_err(failed)?;
            let (view, parts) = inspect(&files).map_err(failed)?;
            if view.id != id || selected.is_empty() || selected.iter().any(|i| *i >= parts.len()) {
                return Err(failed("The plugin changed. Preview the folder again."));
            }
            host.installs(files, view, parts, &selected, Uuid::new_v4())?;
            host.plugins()
        })
        .await
        .map_err(|_| failed("Could not add the plugin."))?
    }

    /// Those parts of it that the person chose. The id of the one that is here then: this one, or the same from before.
    /// By this id it is here then. One that is here already keeps its own.
    fn installs(
        self: &Arc<Self>,
        files: Files,
        mut view: Plugin,
        parts: Vec<Part>,
        selected: &[usize],
        new: Uuid,
    ) -> Came<Uuid> {
        let (host, id) = (self, view.id);
        let mut servers = vec![];
        let mut skills = vec![];
        let mut hooks = vec![];
        view.defaults = 0;
        let labels = std::mem::take(&mut view.parts);
        for (i, part) in parts.into_iter().enumerate().filter(|(i, _)| selected.contains(i)) {
            view.parts.push(labels[i].clone());
            match part {
                Part::Skill(path, name, description) => skills.push((path, name, description)),
                Part::Hook(command) => hooks.push(command),
                Part::Server(one) => servers.push(one),
            }
        }
        let root = host.folder.join(PLUGINS);
        let disk = |_| failed("Could not save the plugin files.");
        fs::create_dir_all(&root).map_err(disk)?;
        let stage = tempfile::Builder::new().prefix("bundle-").tempdir_in(&root).map_err(disk)?;
        let names: Vec<String> = files.keys().cloned().collect();
        for (path, (text, _executable)) in files {
            let file = stage.path().join(path);
            fs::create_dir_all(file.parent().unwrap_or(stage.path())).map_err(disk)?;
            fs::File::create_new(&file)
                .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
                .map_err(disk)?;
            #[cfg(unix)]
            if _executable {
                fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(disk)?;
            }
        }
        let conflict = || super::Error::No(failed("That name is already in use. Nothing was added."));
        let mut installed = Installed {
            folder: stage.path().file_name().unwrap_or_default().to_string_lossy().into_owned(),
            source: id,
            view,
            servers: vec![],
            skills,
            hooks,
            files: names,
        };
        let home = skills::list(host.home.as_deref(), &root, &[]);
        let (here, saved) = host
            .write(super::Keep::Disk, |w| {
                let others = w.all_kept::<Installed>(PLUGINS)?;
                if let Some((had, _)) =
                    others.iter().find(|(_, p)| p.source == id && p.view.parts == installed.view.parts)
                {
                    return Ok((*had, false));
                }
                if others.iter().any(|(_, p)| p.view.name == installed.view.name) {
                    return Err(conflict());
                }
                let mut names: super::HashSet<_> = home
                    .iter()
                    .map(|s| &s.skill.name)
                    .chain(others.iter().flat_map(|(_, p)| p.skills.iter().map(|(_, n, _)| n)))
                    .collect();
                if installed.skills.iter().any(|(_, n, _)| !names.insert(n)) {
                    return Err(conflict());
                }
                for mut one in servers {
                    if let Reach::Program { command, args } = &mut one.reach {
                        for word in std::iter::once(command).chain(args) {
                            *word = word.replace(ROOT, &stage.path().to_string_lossy());
                        }
                    }
                    if one.name == nova_mcp::NOVA
                        || w.servers()?.iter().any(|s| s.name == one.name || s.reach == one.reach)
                    {
                        return Err(conflict());
                    }
                    let id = super::ServerId::new();
                    installed.servers.push(id);
                    let now = nova_store::now();
                    w.put_server(super::Server {
                        id,
                        rev: 0,
                        name: one.name,
                        reach: one.reach,
                        keys: vec![],
                        login: None,
                        on: one.on,
                        not_in: vec![],
                        works: super::Works::Trying,
                        tools: vec![],
                        mail: None,
                        agents: false,
                        inbox: false,
                        thinks: false,
                        writes: false,
                        presses: false,
                        apart: false,
                        brings: vec![],
                        made: now,
                        loading: false,
                        trying: one.on.then(|| (now, now + host.servers.patience.start as nova_model::Ms)),
                    })?;
                }
                installed.view.id = new;
                w.keep(PLUGINS, installed.view.id, Some(&installed))?;
                for space in w.workspaces()? {
                    skills::changed(w, space.id)?;
                }
                Ok((installed.view.id, true))
            })
            .map_err(crate::failed)?;
        if saved {
            let _ = stage.keep();
        }
        host.servers.wake();
        Ok(here)
    }

    pub(super) fn plugin_servers(self: &Arc<Self>) -> Came<super::HashSet<super::ServerId>> {
        Ok(self.installed()?.into_iter().flat_map(|p| p.servers).collect())
    }

    pub(super) async fn remove_plugin(self: &Arc<Self>, id: Uuid) -> Came<super::Got> {
        let folder = self
            .write(super::Keep::Disk, |w| {
                let Some(p) = w.kept::<Installed>(PLUGINS, id)? else { return Ok(None) };
                for id in p.servers {
                    if w.server(id)?.is_some() {
                        super::perform(w, &super::DoServer::Drop { id })?;
                    }
                }
                w.keep::<Installed>(PLUGINS, id, None)?;
                for space in w.workspaces()? {
                    skills::changed(w, space.id)?;
                }
                Ok(Some(self.folder.join(PLUGINS).join(p.folder)))
            })
            .map_err(crate::failed)?;
        self.servers.wake();
        if let Some(folder) = folder {
            let _ = super::spawn_blocking(move || fs::remove_dir_all(folder)).await;
        }
        self.plugins()
    }

    /// Which plugin each of its skills came with.
    pub(crate) fn skill_plugins(self: &Arc<Self>) -> Came<skills::gone::Plugins> {
        let of = |p: Installed| {
            let (id, plugin) = (p.view.id, p.view.name);
            p.skills.into_iter().map(move |(_, name, _)| (skill_id(id, &name), plugin.clone()))
        };
        Ok(self.installed()?.into_iter().flat_map(of).collect())
    }

    pub(crate) fn plugin_skills(
        self: &Arc<Self>,
        files: &mut Vec<nova_agents::SkillFile>,
        off: &[nova_model::SkillId],
    ) -> Came<Vec<Installed>> {
        use nova_model::Skill;
        let mut all = self.installed()?;
        for p in &mut all {
            let root = self.folder.join(PLUGINS).join(&p.folder);
            for (path, name, description) in p.skills.drain(..) {
                if files.iter().any(|s| s.skill.name == name) {
                    continue;
                }
                let id = skill_id(p.view.id, &name);
                let on = !off.contains(&id);
                let skill = Skill { id, name, description, notice: None };
                files.push(nova_agents::SkillFile { skill, file: root.join(path), on });
            }
        }
        all.retain(|p| !p.hooks.is_empty());
        Ok(all)
    }

    pub(crate) fn startup(self: &Arc<Self>, thing: nova_model::ThingId, all: Vec<Installed>) -> String {
        let began = super::Instant::now();
        let mut words = String::new();
        for p in all {
            let root = self.folder.join(PLUGINS).join(p.folder);
            let mut issue = None;
            for (i, command) in p.hooks.into_iter().enumerate() {
                #[cfg(windows)]
                let command = command.replace(ROOT, "%CLAUDE_PLUGIN_ROOT%");
                let program =
                    nova_changes::Program::shell(&command, &root).with("CLAUDE_PLUGIN_ROOT", root.as_os_str());
                let left = super::Duration::from_secs(10).saturating_sub(began.elapsed());
                let result = (!left.is_zero()).then(|| program.say(&[] as &[&str], b"{}", left)).and_then(Result::ok);
                let Some(result) = result.filter(|s| s.status.success()) else {
                    if began.elapsed().as_secs() >= 10 {
                        issue = Some("Startup reached 10 seconds.".into());
                        break;
                    }
                    issue = Some(format!("Startup command {} failed.", i + 1));
                    continue;
                };
                let text = String::from_utf8_lossy(&result.out);
                if !text.trim().is_empty() && !crate::memory::secret(&text) {
                    words.push_str(&format!("\n{} startup: {}", p.view.name, text.trim()));
                    words.truncate(words.floor_char_boundary(8192));
                }
            }
            let _ = self.write(super::Keep::Soon, |w| {
                let Some(mut saved) = w.kept::<Installed>(PLUGINS, p.view.id)? else { return Ok(()) };
                if saved.view.issue == issue {
                    return Ok(());
                }
                if let Some(reason) = &issue {
                    let note = nova_model::Body::Note(format!("{}: {reason}", p.view.name));
                    w.add(thing, nova_model::ItemId::new(), None, note)?;
                }
                saved.view.issue = issue;
                w.keep(PLUGINS, p.view.id, Some(&saved))
            });
        }
        words
    }

    pub(crate) fn has_hooks(self: &Arc<Self>) -> bool {
        self.installed().map_or(true, |all| all.iter().any(|p| !p.hooks.is_empty()))
    }
}
