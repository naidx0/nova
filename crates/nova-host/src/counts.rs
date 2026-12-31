//! How often agents used each skill and each service of this computer, and which one did last. Kept here alone: no row says it,
//! and no other computer hears it.
use crate::{Host, lock};
use nova_agents::{Event, SkillFile};
use nova_model::{Call, CallState, Ms, ServerId, ServerUses, ThingId, TimesUsed, Tool, files, of_account};
use nova_store::{Keep, Result, Write, now};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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

/// One skill is one by its real folder, however many others lead to it.
fn key(file: &Path) -> Uuid {
    let real = files::real(file).unwrap_or_else(|_| file.into());
    Uuid::new_v5(&Uuid::nil(), spelled(&real).as_bytes())
}

pub fn of_skill(w: &Write, file: &Path) -> Result<Option<TimesUsed>> {
    w.kept(SKILL, key(file))
}

pub fn server_goes(w: &mut Write, id: ServerId) -> Result<()> {
    w.keep::<TimesUsed>(SERVER, id.0, None)
}

pub fn servers(w: &Write) -> Result<ServerUses> {
    let uses = w.all_kept(SERVER)?.into_iter().map(|(id, uses)| (ServerId(id), uses)).collect();
    Ok(ServerUses { since: since(w)?.unwrap_or(w.now), uses })
}

/// What was used in the turns that go on now, each by the session at the top of those that work for it. Nothing: a session on
/// another computer. It is written down when that turn ends, after a minute, or when somebody looks.
#[derive(Default)]
pub struct Counts(Mutex<HashMap<Option<ThingId>, Turn>>);

#[derive(Default)]
struct Turn {
    all: HashMap<(&'static str, Uuid), Use>,
    /// Somebody writes it down within a minute.
    awaited: bool,
}

struct Use {
    /// So many are not written down yet.
    times: u32,
    last: Ms,
    agent: String,
    written: bool,
}

/// The session for whose turn this one works.
fn top(w: &Write, thing: ThingId) -> Result<ThingId> {
    let mut at = thing;
    // No more than so many: a row could be wrong.
    for _ in 0..16 {
        let Some(from) = w.thing(at)?.and_then(|it| it.from) else { break };
        if w.turn(from)?.is_none() {
            break;
        }
        at = from;
    }
    Ok(at)
}

impl Host {
    /// A skill counts once for a turn, a service with each call.
    fn notes_uses(self: &Arc<Self>, by: Option<ThingId>, kind: &'static str, ids: &[Uuid], agent: &str) {
        let at = by.map(|it| self.write(Keep::Soon, |w| top(w, it)).unwrap_or(it));
        let agent = of_account(agent).0;
        let mut all = lock(&self.counts.0);
        let turn = all.entry(at).or_default();
        for id in ids {
            let new = || Use { times: 0, last: 0, agent: String::new(), written: true };
            let first = !turn.all.contains_key(&(kind, *id));
            let one = turn.all.entry((kind, *id)).or_insert_with(new);
            one.times += u32::from(first || kind == SERVER);
            (one.last, one.agent, one.written) = (now(), agent.into(), false);
        }
        if !std::mem::replace(&mut turn.awaited, true) {
            let (host, most) = (Arc::downgrade(self), self.limits.uses);
            self.spawn(async move {
                tokio::time::sleep(most).await;
                if let Some(host) = host.upgrade() {
                    host.writes_uses();
                }
            });
        }
    }

    /// A call is on its way to this service. No session: another computer asked for it.
    pub(crate) fn uses_server(self: &Arc<Self>, by: Option<ThingId>, id: ServerId, agent: &str) {
        self.notes_uses(by, SERVER, &[id.0], agent);
    }

    pub(crate) fn uses_skills<'a>(self: &Arc<Self>, by: &Works, skills: impl IntoIterator<Item = &'a SkillFile>) {
        let mut ids: Vec<_> = skills.into_iter().map(|it| key(&it.file)).collect();
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            self.notes_uses(Some(by.thing), SKILL, &ids, by.agent);
        }
    }

    /// What this event of a program took, also when a helper within it did.
    pub(crate) fn uses_by(self: &Arc<Self>, by: &Works, mut event: &Event) {
        while let Event::Helper { event: inner, .. } = event {
            event = inner;
        }
        if let Event::Call { call, .. } = event {
            self.uses_skills(by, taken(by.skills, by.folder, self.home.as_deref(), call));
        }
    }

    /// All that is not written down yet. The turns that go on still know what counted in them.
    pub(crate) fn writes_uses(self: &Arc<Self>) {
        let mut new = vec![];
        // Held until it is written down: whoever looks in between would miss it.
        let mut all = lock(&self.counts.0);
        all.retain(|at, turn| {
            turn.awaited = false;
            new.extend(turn.news());
            // Between turns nobody would clear it.
            at.is_some_and(|it| matches!(self.write(Keep::Soon, |w| w.turn(it)), Ok(Some(_))))
        });
        self.puts_uses(new);
    }

    /// A turn is over, and the next one counts anew.
    pub(crate) fn ends_uses(self: &Arc<Self>, thing: ThingId) {
        let mut all = lock(&self.counts.0);
        let turn = all.remove(&Some(thing));
        self.puts_uses(turn.into_iter().flat_map(|mut it| it.news()).collect());
    }

    fn puts_uses(self: &Arc<Self>, new: Vec<((&'static str, Uuid), TimesUsed)>) {
        if new.is_empty() {
            return;
        }
        // A count that is lost holds no work up.
        let _ = self.write(Keep::Soon, |w| {
            for ((kind, id), uses) in &new {
                // Dropped meanwhile.
                if *kind == SERVER && w.server(ServerId(*id))?.is_none() {
                    continue;
                }
                let was = w.kept::<TimesUsed>(kind, *id)?.unwrap_or_default();
                let times = was.times.saturating_add(uses.times);
                // Of two turns that end together the one that used it last is named.
                let last = if was.last > uses.last { was } else { uses.clone() };
                w.keep(kind, *id, Some(&TimesUsed { times, ..last }))?;
            }
            Ok(())
        });
    }
}

impl Turn {
    fn news(&mut self) -> Vec<((&'static str, Uuid), TimesUsed)> {
        let new = self.all.iter_mut().filter(|it| !it.1.written);
        new.map(|(is, it)| {
            it.written = true;
            (*is, TimesUsed { times: std::mem::take(&mut it.times), last: it.last, agent: it.agent.clone() })
        })
        .collect()
    }
}

/// The program of a session, as far as it matters here.
pub struct Works<'a> {
    pub thing: ThingId,
    pub agent: &'a str,
    pub folder: &'a Path,
    pub skills: &'a [SkillFile],
}

/// The skills that this call took: its program names one, or reads the file that says how it is done.
fn taken<'a>(skills: &'a [SkillFile], folder: &Path, home: Option<&Path>, call: &Call) -> Vec<&'a SkillFile> {
    if call.state != CallState::Done {
        return vec![];
    }
    let on = || skills.iter().filter(|it| it.on);
    let named = |name: &str| on().rfind(|it| it.skill.name == name).into_iter().collect();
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
            // This stands in the way of every call, so the end of the path comes first, and the disk only for a skill.
            let target = without_lines(&call.target);
            let ends = |it: &&SkillFile| ends_as(target, &it.file);
            if !on().any(|it| ends(&it)) {
                return vec![];
            }
            let at = folder.join(target);
            let same: Vec<_> = on().filter(ends).filter(|it| spelled(&it.file) == spelled(&at)).collect();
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
            let named = |it: &&SkillFile| name_of(&it.file).is_some_and(|it| command.contains(&plain(it)));
            on().filter(named).filter(|it| ways(&it.file, folder, home).iter().any(|at| shows(&command, at))).collect()
        }
        _ => vec![],
    }
}

fn name_of(file: &Path) -> Option<&str> {
    file.file_name()?.to_str()
}

fn ends_as(path: &str, file: &Path) -> bool {
    let last = path.rsplit(if cfg!(windows) { &['/', '\\'][..] } else { &['/'][..] }).next();
    last.zip(name_of(file)).is_some_and(|(a, b)| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b })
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
