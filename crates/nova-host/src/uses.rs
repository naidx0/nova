//! How often agents used each skill and each service of this computer, and which one did last. Kept here alone: no row says it,
//! and no other computer hears it.
use crate::Host;
use nova_agents::{Event, SkillFile};
use nova_model::{
    Call, CallState, Ms, Pick, ServerId, ServerUses, SkillId, Tool, Uses, WorkspaceId, files, of_account,
};
use nova_store::{Keep, Result, Write};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

const SKILL: &str = "skill used";
const SERVER: &str = "service used";
const SINCE: &str = "uses counted since";

/// The first start of an engine that counts.
pub fn begins(w: &mut Write) -> Result<()> {
    if since(w)?.is_none() {
        let now = w.now;
        w.keep(SINCE, Uuid::nil(), Some(&now))?;
    }
    Ok(())
}

pub fn since(w: &Write) -> Result<Option<Ms>> {
    w.kept(SINCE, Uuid::nil())
}

fn key(project: WorkspaceId, skill: &SkillId) -> Uuid {
    match skill {
        SkillId::Home(path) => Uuid::new_v5(&Uuid::nil(), path.as_bytes()),
        SkillId::Project(path) => Uuid::new_v5(&project.0, path.as_bytes()),
    }
}

pub fn of_skill(w: &Write, project: WorkspaceId, skill: &SkillId) -> Result<Option<Uses>> {
    w.kept(SKILL, key(project, skill))
}

fn one_more(w: &mut Write, kind: &str, id: Uuid, agent: &str) -> Result<()> {
    let was = w.kept::<Uses>(kind, id)?.unwrap_or_default();
    let agent = of_account(agent).0.into();
    w.keep(kind, id, Some(&Uses { times: was.times.saturating_add(1), last: w.now, agent }))
}

/// `by` is who works there now. Nothing: another computer asked for it.
pub fn server(w: &mut Write, id: ServerId, by: Option<Pick>) -> Result<()> {
    one_more(w, SERVER, id.0, by.as_ref().map_or("", |it| &it.agent))
}

pub fn server_goes(w: &mut Write, id: ServerId) -> Result<()> {
    w.keep::<Uses>(SERVER, id.0, None)
}

pub fn servers(w: &Write) -> Result<ServerUses> {
    let uses = w.all_kept(SERVER)?.into_iter().map(|(id, uses)| (ServerId(id), uses)).collect();
    Ok(ServerUses { since: since(w)?.unwrap_or(w.now), uses })
}

/// What one program took in this turn. Each counts once, whatever it does with it.
#[derive(Default)]
pub struct Taken(HashSet<SkillId>);

/// The program of a session, as far as it matters here.
pub struct Works<'a> {
    pub project: WorkspaceId,
    pub agent: &'a str,
    pub folder: &'a Path,
    pub skills: &'a [SkillFile],
}

impl Taken {
    pub fn anew(&mut self) {
        self.0.clear();
    }

    pub fn takes<'a>(&mut self, host: &Arc<Host>, by: &Works, skills: impl IntoIterator<Item = &'a SkillFile>) {
        let new: Vec<_> = skills.into_iter().map(|it| &it.skill.id).filter(|id| self.0.insert((*id).clone())).collect();
        if new.is_empty() {
            return;
        }
        // A count that is lost holds no work up.
        let _ =
            host.write(Keep::Soon, |w| new.iter().try_for_each(|id| one_more(w, SKILL, key(by.project, id), by.agent)));
    }

    /// Also what a helper within its program does.
    pub fn hears(&mut self, host: &Arc<Host>, by: &Works, mut event: &Event) {
        while let Event::Helper { event: inner, .. } = event {
            event = inner;
        }
        if let Event::Call { call, .. } = event {
            self.takes(host, by, taken(by.skills, by.folder, host.home.as_deref(), call));
        }
    }
}

/// The skills that this call took: its program names one, or reads the file that says how it is done.
fn taken<'a>(skills: &'a [SkillFile], folder: &Path, home: Option<&Path>, call: &Call) -> Vec<&'a SkillFile> {
    if call.state != CallState::Done {
        return vec![];
    }
    let on = || skills.iter().filter(|it| it.on);
    let named = |name: &str| on().filter(|it| it.skill.name == name).last().into_iter().collect();
    if !call.skill.is_empty() {
        // Nova hands them over as a plugin of its own.
        return named(call.skill.strip_prefix("nova:").unwrap_or(&call.skill));
    }
    match call.tool {
        Tool::Read => {
            if let Some(name) = call.target.strip_prefix("skill://") {
                let name = name.split(':').next().unwrap_or_default();
                return named(name.strip_suffix("/SKILL.md").unwrap_or(name));
            }
            let at = folder.join(without_lines(&call.target));
            if at.extension().is_none_or(|it| !it.eq_ignore_ascii_case("md")) {
                return vec![];
            }
            let same: Vec<_> = on().filter(|it| spelled(&it.file) == spelled(&at)).collect();
            if !same.is_empty() {
                return same;
            }
            // Over a link, as those in `.claude/skills` are.
            let Some(at) = files::real(&at).ok().filter(|_| at.file_name().is_some_and(|it| it == "SKILL.md")) else {
                return vec![];
            };
            on().filter(|it| files::real(&it.file).is_ok_and(|it| it == at)).collect()
        }
        Tool::Run if call.target.contains(".md") => {
            let command = plain(&call.target);
            on().filter(|it| ways(&it.file, folder, home).iter().any(|at| shows(&command, at))).collect()
        }
        _ => vec![],
    }
}

/// Some programs write which lines behind the path.
fn without_lines(path: &str) -> &str {
    let lines = |it: &str| !it.is_empty() && it.chars().all(|it| it.is_ascii_digit() || "-+,".contains(it));
    path.rsplit_once(':').filter(|it| lines(it.1)).map_or(path, |it| it.0)
}

/// As one compares it. Windows has two signs between folders, and does not tell large letters from small ones.
fn plain(text: &str) -> String {
    if cfg!(windows) { text.replace('\\', "/").to_lowercase() } else { text.into() }
}

fn spelled(path: &Path) -> String {
    let path: PathBuf = files::bare(path).components().filter(|it| *it != std::path::Component::CurDir).collect();
    plain(&path.to_string_lossy())
}

/// How a command can write this file.
fn ways(file: &Path, folder: &Path, home: Option<&Path>) -> Vec<String> {
    let mut all = vec![spelled(file)];
    all.extend(file.strip_prefix(folder).ok().map(spelled));
    if let Some(below) = home.and_then(|it| file.strip_prefix(it).ok()).map(spelled) {
        all.extend(["~", "$home", "$HOME"].map(|it| format!("{it}/{below}")));
    }
    all
}

const SHOW: [&str; 11] = ["cat", "bat", "sed", "head", "tail", "less", "more", "nl", "type", "gc", "get-content"];

/// Whether a command shows the person's file `at` to its agent, and does not write, move or only name it.
fn shows(command: &str, at: &str) -> bool {
    let of = |from: usize| {
        let (before, behind) = (&command[..from], &command[from + at.len()..]);
        let ends = |it: char| it.is_whitespace() || "'\";|&)".contains(it);
        if !behind.chars().next().is_none_or(ends) {
            return false;
        }
        let part = before.rsplit(['\n', ';', '|', '&', '(']).next().unwrap_or_default();
        let whole = part.trim_end_matches(['\'', '"']).trim_end_matches("./");
        if !whole.is_empty() && !whole.ends_with(char::is_whitespace) || part.contains('>') {
            return false;
        }
        // `bash -lc "cat it"`
        let part = ["-lc ", "-c ", "-command "].iter().find_map(|it| part.rsplit_once(it)).map_or(part, |it| it.1);
        let mut words = part.split_whitespace().map(|it| it.trim_matches(['\'', '"']));
        let first = words.next().unwrap_or_default();
        let first = first.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
        SHOW.contains(&&*first) && !(first == "sed" && words.any(|it| it.starts_with("-i") || it == "--in-place"))
    };
    command.match_indices(at).any(|(from, _)| of(from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_shows_a_skill_only_when_it_reads_that_file() {
        let (folder, home) = (Path::new("/work/till"), Path::new("/people/one"));
        let ways = |at: &str| ways(Path::new(at), folder, Some(home));
        let mine = ways("/people/one/.agents/skills/notes/SKILL.md");
        let theirs = ways("/work/till/.agents/skills/notes/SKILL.md");
        let reads = |command: &str, all: &[String]| all.iter().any(|at| shows(&plain(command), at));
        for yes in [
            "cat /people/one/.agents/skills/notes/SKILL.md",
            "cat ~/.agents/skills/notes/SKILL.md | head -40",
            "/bin/cat \"$HOME/.agents/skills/notes/SKILL.md\"",
            "ls; sed -n '1,200p' '/people/one/.agents/skills/notes/SKILL.md'",
            "bash -lc \"cat /people/one/.agents/skills/notes/SKILL.md\"",
            "cat a.txt /people/one/.agents/skills/notes/SKILL.md b.txt",
        ] {
            assert!(reads(yes, &mine), "{yes}");
        }
        assert!(reads("cat .agents/skills/notes/SKILL.md", &theirs));
        assert!(reads("cat ./.agents/skills/notes/SKILL.md", &theirs));
        for no in [
            "sed -i s/a/b/ /people/one/.agents/skills/notes/SKILL.md",
            "cat new.md > /people/one/.agents/skills/notes/SKILL.md",
            "cat /people/one/.agents/skills/notes/SKILL.mdx",
            "cat /backup/people/one/.agents/skills/notes/SKILL.md",
            "wc -l /people/one/.agents/skills/notes/SKILL.md",
            "git commit -m 'cat' /people/one/.agents/skills/notes/SKILL.md",
        ] {
            assert!(!reads(no, &mine), "{no}");
        }
        assert!(!reads("cat ../.agents/skills/notes/SKILL.md", &theirs), "one of another folder");
    }

    #[test]
    fn the_lines_behind_a_path_are_none_of_its_name() {
        assert_eq!(without_lines("a/SKILL.md:1-40"), "a/SKILL.md");
        assert_eq!(without_lines("C:/a/SKILL.md"), "C:/a/SKILL.md");
    }
}
