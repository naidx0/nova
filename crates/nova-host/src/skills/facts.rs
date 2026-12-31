//! What one finds out about a skill by looking into its folder. Nothing in it is run, and no link is followed.
use super::{FILES, HEADER};
use crate::lock;
use nova_agents::SkillFile;
use nova_model::{Ms, SkillFacts};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// So many names of what lies at the top.
const NAMES: usize = 12;
/// More than anybody writes for an agent.
const WORDS: u64 = 1 << 20;

/// How many words each file held when it was read, and how it looked then. One that looks so still is not read again.
#[derive(Default)]
pub(crate) struct Read(Mutex<HashMap<PathBuf, (Looks, u32)>>);

type Looks = (Option<SystemTime>, u64);

impl Read {
    fn words(&self, file: &Path) -> u32 {
        let looks = file.metadata().map(|it| (it.modified().ok(), it.len())).ok();
        let known = lock(&self.0).get(file).filter(|it| it.0.0.is_some() && Some(it.0) == looks).map(|it| it.1);
        known.unwrap_or_else(|| {
            let words = words(file).as_deref().map_or(0, |text| count(body(text)));
            let mut all = lock(&self.0);
            if all.len() >= FILES {
                all.clear();
            }
            looks.map(|looks| all.insert(file.into(), (looks, words)));
            words
        })
    }
}

fn count(text: &str) -> u32 {
    text.split_whitespace().count() as u32
}

/// All the skills of one list together look at so many files at most.
pub(super) struct Left(usize);

impl Default for Left {
    fn default() -> Self {
        Self(FILES)
    }
}

pub(super) fn of(it: &SkillFile, read: &Read, left: &mut Left) -> SkillFacts {
    let mut facts = SkillFacts {
        here: None,
        files: 1,
        adds: count(&it.skill.name) + count(&it.skill.description),
        reads: read.words(&it.file),
        ..SkillFacts::default()
    };
    // A command of a plugin is one file, and has no folder of its own.
    let folder = it.file.parent().filter(|_| it.file.file_name().is_some_and(|it| it == "SKILL.md"));
    facts.here = since(folder.unwrap_or(&it.file));
    if let Some(folder) = folder {
        facts.files = 0;
        facts.more = !looks(folder, &mut facts, left);
        facts.has.sort_unstable();
        facts.has.truncate(NAMES);
    }
    facts
}

fn since(at: &Path) -> Option<Ms> {
    let made = at.symlink_metadata().ok()?.created().ok()?;
    Some(made.duration_since(UNIX_EPOCH).ok()?.as_millis() as Ms)
}

fn words(file: &Path) -> io::Result<String> {
    let mut all = vec![];
    fs::File::open(file)?.take(WORDS).read_to_end(&mut all)?;
    Ok(String::from_utf8_lossy(&all).into_owned())
}

/// What stands under the heading.
fn body(text: &str) -> &str {
    let text = text.trim_start_matches('\u{feff}');
    let mut at = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        at += line.len();
        let edge = line.trim_end() == "---";
        if n == 0 && !edge || at as u64 > HEADER {
            return text;
        }
        if n > 0 && edge {
            return &text[at..];
        }
    }
    text
}

/// Whether that was all of it.
fn looks(folder: &Path, facts: &mut SkillFacts, left: &mut Left) -> bool {
    let (mut pending, mut all) = (vec![folder.to_owned()], true);
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            all = false;
            continue;
        };
        for entry in entries.flatten() {
            if left.0 == 0 {
                return false;
            }
            left.0 -= 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            // What git and the system keep there is nothing of the skill.
            if name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().is_ok_and(|it| it.is_dir());
            if dir == folder && name != "SKILL.md" {
                facts.has.push(if is_dir { format!("{name}/") } else { name });
            }
            if is_dir { pending.push(entry.path()) } else { facts.files += 1 }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_is_none_of_what_an_agent_reads() {
        assert_eq!(body("---\nname: a\n---\nDo it.\n---\nWell."), "Do it.\n---\nWell.");
        assert_eq!(body("\u{feff}---\r\nname: a\r\n---\r\nDo it."), "Do it.");
        assert_eq!(body("No heading."), "No heading.");
    }
}
