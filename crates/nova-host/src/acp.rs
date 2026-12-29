//! Agent commands belong to this computer. Looking for them never starts one.
use crate::{Host, failed, health, lock, servers::paste};
use nova_agents::{Acp, AcpHold, Agent, process};
use nova_model::{AcpCommand, AskAcp, Got, No, NoCode};
use nova_store::{Keep, Store, no};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::task::spawn_blocking;
use uuid::Uuid;

const COMMANDS: &str = "acp commands";

pub(super) fn saved(store: &mut Store) -> nova_store::Result<Vec<Arc<Acp>>> {
    let (all, _) = store.write(Keep::Soon, |w| w.kept::<Vec<Acp>>(COMMANDS, Uuid::nil()))?;
    let own =
        |a: &Acp| a.name.starts_with("acp-") && a.program.is_absolute() && matches!(a.held, None | Some(AcpHold::Ask));
    Ok(all.unwrap_or_default().into_iter().filter(own).map(Arc::new).collect())
}

fn title(file: &Path) -> String {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    name.strip_prefix("acp-").or_else(|| name.strip_suffix("-acp")).unwrap_or(&name).to_owned()
}

fn executable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(file).is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        let end = file.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        matches!(end.as_str(), "exe" | "cmd") && file.is_file()
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn offers(folders: Vec<PathBuf>, saved: &[Arc<Acp>], builtins: &[Arc<dyn Agent>]) -> Vec<AcpCommand> {
    let mut all = BTreeMap::new();
    for dir in folders.iter().filter(|dir| dir.is_absolute()) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = entry.path();
            let Some(path) = file.to_str() else { continue };
            let name = if cfg!(windows) { file.file_stem() } else { file.file_name() };
            let Some(name) = name.and_then(|it| it.to_str()) else { continue };
            let key = name.to_ascii_lowercase();
            let known = Acp::switches(if cfg!(windows) { &key } else { name });
            if !(known.is_some() || key.starts_with("acp-") || key.ends_with("-acp"))
                || path.len() > 4096
                || path.contains('"')
                || path.chars().any(char::is_control)
                || !executable(&file)
            {
                continue;
            }
            #[cfg(windows)]
            if file.extension().is_some_and(|it| it.eq_ignore_ascii_case("cmd")) && file.with_extension("exe").is_file()
            {
                continue;
            }
            // A saved command in an earlier folder still hides later programs with the same name.
            all.entry(key).or_insert_with(|| {
                let (label, args) =
                    known.map_or_else(|| (title(&file), &[][..]), |(label, args)| (label.to_owned(), args));
                if saved.iter().any(|it| same_file(&it.program, &file) && it.args == args) {
                    return None;
                }
                let mut command = format!(r#""{path}""#);
                for arg in args {
                    command.push(' ');
                    command.push_str(arg);
                }
                Some(AcpCommand { label, command })
            });
        }
    }
    // A built-in owns its label even when it is not shown in the picker.
    let mut used: BTreeSet<_> = builtins
        .iter()
        .map(|it| it.label().to_ascii_lowercase())
        .chain(saved.iter().map(|it| it.label.to_ascii_lowercase()))
        .collect();
    all.into_values()
        .flatten()
        .filter(|it| !it.label.trim().is_empty() && it.label.len() <= 80)
        .take(100)
        .map(|mut it| {
            if !used.insert(it.label.to_ascii_lowercase()) {
                let base = it.label.clone();
                for i in 1.. {
                    let end = if i == 1 { " (ACP)".into() } else { format!(" (ACP {i})") };
                    it.label = format!("{}{end}", &base[..base.floor_char_boundary(80 - end.len())]);
                    if used.insert(it.label.to_ascii_lowercase()) {
                        break;
                    }
                }
            }
            it
        })
        .collect()
}

fn command(from: AcpCommand, folders: &[PathBuf]) -> Result<Acp, No> {
    let invalid = |words| no(NoCode::Invalid, words);
    let (text, label) = (from.command.trim(), from.label.trim());
    if text.len() > 8192 || label.len() > 80 || text.chars().chain(label.chars()).any(char::is_control) {
        return Err(invalid("Use a short name and one line for the command."));
    }
    let (parts, closed) = paste::split(text);
    if !closed {
        return Err(invalid("Close the quotes in the command."));
    }
    let Some((first, args)) = parts.split_first().filter(|(s, _)| !s.is_empty()) else {
        return Err(invalid("Enter the command that starts the agent."));
    };
    if parts.iter().any(|arg| matches!(arg.as_str(), "|" | "||" | "&&" | ";" | ">" | "<" | "&")) {
        return Err(invalid("Enter one program and its arguments."));
    }
    if paste::private("", label)
        || parts.iter().any(|arg| {
            let option =
                arg.split_once('=').map(|(name, _)| name).or_else(|| arg.starts_with('-').then_some(arg.as_str()));
            paste::private(option.unwrap_or_default(), arg)
        })
    {
        return Err(invalid("Leave keys and passwords out of the command and name."));
    }
    let path = Path::new(first);
    let program = if path.is_absolute() {
        executable(path).then(|| path.to_owned())
    } else if path.components().count() == 1 {
        folders.iter().filter(|dir| dir.is_absolute()).find_map(|dir| {
            let file = dir.join(path);
            if cfg!(windows) && file.extension().is_none() {
                ["exe", "cmd"].map(|end| file.with_extension(end)).into_iter().find(|it| executable(it))
            } else {
                executable(&file).then_some(file)
            }
        })
    } else {
        None
    }
    .ok_or_else(|| no(NoCode::Missing, "Nova could not find this program. Enter its full path."))?;
    let label = if label.is_empty() { title(&program) } else { label.to_owned() };
    if label.is_empty() || label.len() > 80 {
        return Err(invalid("Give the agent a short name."));
    }
    let name = format!("acp-{}", Uuid::now_v7().simple());
    Ok(Acp { name, label, program, args: args.to_vec(), held: None })
}

impl Host {
    pub(super) fn named_agent(&self, name: &str) -> Option<Arc<dyn Agent>> {
        self.agents
            .iter()
            .find(|it| it.name() == name)
            .cloned()
            .or_else(|| lock(&self.acp).iter().find(|it| it.name == name).map(|it| it.clone() as Arc<dyn Agent>))
    }

    pub(super) fn all_agents(&self) -> Vec<Arc<dyn Agent>> {
        let mut all = self.agents.clone();
        all.extend(lock(&self.acp).iter().map(|it| it.clone() as Arc<dyn Agent>));
        all
    }

    fn acp_folders(&self) -> Vec<PathBuf> {
        if self.home.as_ref() == Some(&self.folder) { vec![self.folder.join("bin")] } else { process::folders() }
    }

    pub(super) async fn asked_acp(self: &Arc<Self>, ask: AskAcp) -> Result<Got, No> {
        let host = self.clone();
        let failed = |_| no(NoCode::Failed, "Nova could not look for agents.");
        match ask {
            AskAcp::List => {
                let saved = lock(&self.acp).clone();
                spawn_blocking(move || Got::AcpList(offers(host.acp_folders(), &saved, &host.agents)))
                    .await
                    .map_err(failed)
            }
            AskAcp::Add(from) => {
                let mut agent = spawn_blocking(move || command(from, &host.acp_folders())).await.map_err(failed)??;
                self.check_new(&lock(&self.acp), &agent)?;
                let _starts = self.starts.acquire().await;
                let (opened, version) = agent.check().await.ok_or_else(|| {
                    no(NoCode::Invalid, "The program did not open an ACP session. Check the command and its arguments.")
                })?;
                if opened.signed_in != Some(true) {
                    return Err(no(NoCode::Invalid, "Sign in with this program first, then add it again."));
                }
                let name = agent.name.clone();
                self.change_acp(&name, Some(agent))?;
                lock(&self.versions).insert(name.clone(), version);
                self.hears_who(&name, true, opened.models);
                Ok(Got::AcpChanged(name))
            }
            AskAcp::Remove(name) => {
                self.change_acp(&name, None)?;
                Ok(Got::AcpChanged(name))
            }
        }
    }

    /// A changed command must still open a session and may offer different permission modes now.
    pub(super) async fn recheck_acp(&self, name: &str, version: &str) -> Option<nova_agents::Opened> {
        let old = lock(&self.acp).iter().find(|a| a.name == name)?.clone();
        let mut agent = (*old).clone();
        let (opened, checked) = agent.check().await?;
        if version != checked {
            return None;
        }
        if opened.signed_in == Some(true) && agent.held != old.held {
            let mut core = self.core();
            let mut saved = lock(&self.acp);
            // An answer from before a removal cannot put the program back.
            let index = saved.iter().position(|a| Arc::ptr_eq(a, &old))?;
            let mut next: Vec<_> = saved.iter().map(Arc::as_ref).collect();
            next[index] = &agent;
            core.store.write(Keep::Disk, |w| w.keep(COMMANDS, Uuid::nil(), Some(&next))).ok()?;
            saved[index] = Arc::new(agent);
            core.windows.values_mut().for_each(|w| w.look = None);
        }
        Some(opened)
    }

    fn check_new(&self, all: &[Arc<Acp>], it: &Acp) -> Result<(), No> {
        if all.iter().any(|a| same_file(&a.program, &it.program) && a.args == it.args) {
            return Err(no(NoCode::Clash, "This command is already in Nova."));
        }
        let same = |label: &str| label.eq_ignore_ascii_case(&it.label);
        if self.agents.iter().any(|a| same(&a.label())) || all.iter().any(|a| same(&a.label)) {
            return Err(no(NoCode::Clash, "An agent already has this name. Choose another."));
        }
        Ok(())
    }

    fn change_acp(self: &Arc<Self>, name: &str, add: Option<Acp>) -> Result<(), No> {
        let mut core = self.core();
        let mut saved = lock(&self.acp);
        let mut next = saved.clone();
        let remove = add.is_none();
        if let Some(it) = add {
            self.check_new(&next, &it)?;
            next.push(Arc::new(it));
        } else {
            next.retain(|it| it.name != name);
            if next.len() == saved.len() {
                return Err(no(NoCode::Missing, "This command is no longer in Nova."));
            }
        }
        let (_, news) = core
            .store
            .write(Keep::Disk, |w| {
                if remove {
                    health::let_agent(w, self.nova, name, None)?;
                }
                let all: Vec<_> = next.iter().map(Arc::as_ref).collect();
                w.keep(COMMANDS, Uuid::nil(), Some(&all))
            })
            .map_err(failed)?;
        *saved = next;
        drop(saved);
        core.programs += 1;
        core.windows.values_mut().for_each(|w| w.look = None);
        if remove {
            core.here.remove(name);
            core.can.remove(name);
            lock(&self.lately).remove(name);
            lock(&self.models).remove(name);
            lock(&self.versions).remove(name);
            lock(&self.mute).remove(name);
        }
        self.after(&mut core, news);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
