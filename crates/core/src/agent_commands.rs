//! An agent's own slash commands and mode as it reported them (ACP `commands` and `mode` events, docs/CORE-API.md "The
//! agent's own commands"), kept for the composer's `/` list and its tail, and read by a turn so a message that starts
//! with one of them reaches the agent bare, the way the agent runs its commands.
//!
//! What an agent reports is untrusted text drawn in Nova's menu: a command is kept only with a plain name, its words are
//! one line without control or direction characters and cut short, and the list is bounded; a stored value that does not
//! read is no list. Kept in the key-value table under [`PREFIX`]: the last list an agent reported in a folder (an
//! agent's commands differ by project), the thread's own list once its agent reported, and the thread's mode.
use crate::store::Store;
use crate::AgentCommand;
use serde_json::Value;

/// Every key kept here starts with it; it never meets the agent levels' `agent.mode.<kind>`.
pub const PREFIX: &str = "agentmenu.";
/// The most commands kept of one report.
pub const MAX_COMMANDS: usize = 200;
/// The longest command name kept.
pub const NAME_MAX: usize = 64;
/// The longest description or hint kept.
pub const TEXT_MAX: usize = 160;
/// The longest mode kept.
pub const MODE_MAX: usize = 64;

/// The key of the last list `kind` reported in `folder` (none: the threads with no folder).
pub fn folder_key(kind: &str, folder: Option<&str>) -> String {
    format!("{PREFIX}commands.{kind}.{}", folder_of(folder))
}

/// The key of thread `id`'s own list.
pub fn thread_commands_key(id: i64) -> String {
    format!("{PREFIX}thread.{id}.commands")
}

/// The key of thread `id`'s mode.
pub fn thread_mode_key(id: i64) -> String {
    format!("{PREFIX}thread.{id}.mode")
}

/// A folder as one spelling: resolved when it exists (a turn's folder is canonical, a thread's as picked), then as
/// [`crate::store::project_key`] compares projects.
fn folder_of(folder: Option<&str>) -> String {
    folder
        .map(|f| {
            let f = f.trim();
            let real = std::fs::canonicalize(f)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| f.to_string());
            crate::store::project_key(&real)
        })
        .unwrap_or_default()
}

/// Direction and invisible format characters: they turn or hide text drawn after them.
fn hidden(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Untrusted words as one drawn line: the first line with words, no control or direction characters, at most `max`
/// characters (cut with an ellipsis).
pub fn clean_text(s: &str, max: usize) -> String {
    let line = s
        .split(['\n', '\r', '\u{2028}', '\u{2029}', '\u{85}'])
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let kept: String = line
        .chars()
        .filter(|c| !c.is_control() && !hidden(*c))
        .collect();
    let kept = kept.trim();
    if kept.chars().count() <= max {
        return kept.to_string();
    }
    let cut: String = kept.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// A command's name when it is a plain one (letters, digits, `-`, `_`, `:`; at most [`NAME_MAX`]), without its `/`.
pub fn clean_name(s: &str) -> Option<String> {
    let n = s.trim().trim_start_matches('/');
    let plain = !n.is_empty()
        && n.len() <= NAME_MAX
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
    plain.then(|| n.to_string())
}

/// What is kept of a reported list: plain names once each, their words cleaned, at most [`MAX_COMMANDS`].
pub fn clean(list: &[AgentCommand]) -> Vec<AgentCommand> {
    let mut out: Vec<AgentCommand> = Vec::new();
    for c in list {
        let Some(name) = clean_name(&c.name) else {
            continue;
        };
        if out.iter().any(|k| k.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let hint = c
            .hint
            .as_deref()
            .map(|h| clean_text(h, TEXT_MAX))
            .filter(|h| !h.is_empty());
        out.push(AgentCommand {
            name,
            description: clean_text(&c.description, TEXT_MAX),
            hint,
        });
        if out.len() == MAX_COMMANDS {
            break;
        }
    }
    out
}

/// A stored list, cleaned again; anything that does not read as one is none.
pub fn parse(stored: &str) -> Vec<AgentCommand> {
    serde_json::from_str::<Vec<AgentCommand>>(stored)
        .map(|l| clean(&l))
        .unwrap_or_default()
}

/// A thread's stored value as `{ agent, ... }`: only when its agent is `kind` (a reused thread id or a switched agent
/// never reads another agent's).
fn own(stored: Option<String>, kind: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(&stored?).ok()?;
    (v.get("agent").and_then(Value::as_str) == Some(kind)).then_some(v)
}

impl Store {
    /// Keeps the list `kind` reported in `folder`, and as thread `thread`'s own list when there is one; cleaned.
    pub fn agent_commands_note(
        &self,
        thread: Option<i64>,
        kind: &str,
        folder: Option<&str>,
        list: &[AgentCommand],
    ) -> rusqlite::Result<()> {
        let list = clean(list);
        let json = serde_json::to_string(&list).unwrap_or_default();
        self.set_kv(&folder_key(kind, folder), &json)?;
        if let Some(id) = thread {
            let own = serde_json::json!({ "agent": kind, "commands": list });
            self.set_kv(&thread_commands_key(id), &own.to_string())?;
        }
        Ok(())
    }

    /// The commands `kind` offers in thread `thread`: its own list once its agent reported there, else the last list
    /// the agent reported in `folder`.
    pub fn agent_commands(
        &self,
        thread: Option<i64>,
        kind: &str,
        folder: Option<&str>,
    ) -> Vec<AgentCommand> {
        let mine =
            thread.and_then(|id| own(self.kv(&thread_commands_key(id)).ok().flatten(), kind));
        if let Some(v) = mine {
            return v
                .get("commands")
                .map(|c| parse(&c.to_string()))
                .unwrap_or_default();
        }
        self.kv(&folder_key(kind, folder))
            .ok()
            .flatten()
            .map(|v| parse(&v))
            .unwrap_or_default()
    }

    /// Whether `text` starts with one of the commands `kind` offers in thread `thread` (`/<name>`, then nothing or a
    /// space): such a message is the agent's own command and goes to it bare.
    pub fn agent_command_in(
        &self,
        thread: Option<i64>,
        kind: &str,
        folder: Option<&str>,
        text: &str,
    ) -> bool {
        let t = text.trim_start();
        let Some(rest) = t.strip_prefix('/') else {
            return false;
        };
        let word = rest.split(char::is_whitespace).next().unwrap_or("");
        // One `/`: the word after it is the name itself (`//review` is not `/review`).
        if word.starts_with('/') {
            return false;
        }
        let Some(name) = clean_name(word) else {
            return false;
        };
        self.agent_commands(thread, kind, folder)
            .iter()
            .any(|c| c.name == name)
    }

    /// Keeps the mode `kind` said it is in in thread `thread`, by its id and, when it listed one, its name; cleaned.
    pub fn agent_mode_note(
        &self,
        thread: i64,
        kind: &str,
        mode: &str,
        name: Option<&str>,
    ) -> rusqlite::Result<()> {
        let mode = clean_text(mode, MODE_MAX);
        let name = name
            .map(|n| clean_text(n, MODE_MAX))
            .filter(|n| !n.is_empty());
        let v = serde_json::json!({ "agent": kind, "mode": mode, "name": name });
        self.set_kv(&thread_mode_key(thread), &v.to_string())
    }

    /// The words of the mode `kind` last said in thread `thread`: its name, else its id; cleaned. None when it said
    /// none, or the value kept is not this agent's or does not read.
    pub fn agent_mode_words(&self, thread: i64, kind: &str) -> Option<String> {
        let v = own(self.kv(&thread_mode_key(thread)).ok().flatten(), kind)?;
        mode_words(
            v.get("mode").and_then(Value::as_str)?,
            v.get("name").and_then(Value::as_str),
        )
    }
}

/// A mode's words: its name, else its id, cleaned; none when nothing is left.
pub fn mode_words(id: &str, name: Option<&str>) -> Option<String> {
    let words = name
        .map(|n| clean_text(n, MODE_MAX))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| clean_text(id, MODE_MAX));
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(name: &str) -> AgentCommand {
        AgentCommand {
            name: name.into(),
            description: String::new(),
            hint: None,
        }
    }

    /// A message that starts with a command the agent reported in the thread's folder is its command; anything else
    /// (another word, a path, a command of another agent or folder, a lookalike name) is not.
    #[test]
    fn a_message_is_the_agents_command_only_when_it_reported_that_name() {
        let s = Store::memory_db().unwrap();
        s.agent_commands_note(
            None,
            "gemini",
            Some("/work/a"),
            &[cmd("review"), cmd("ns:x")],
        )
        .unwrap();
        let is = |kind: &str, folder: &str, text: &str| {
            s.agent_command_in(None, kind, Some(folder), text)
        };
        assert!(is("gemini", "/work/a", "/review the branch"));
        assert!(
            is("gemini", "/work/a/", "  /review"),
            "one spelling of the folder"
        );
        assert!(is("gemini", "/work/a", "/ns:x"));
        for (kind, folder, text) in [
            ("gemini", "/work/a", "/reviewer"),
            ("gemini", "/work/a", "review the branch"),
            ("gemini", "/work/a", "/usr/bin is missing"),
            ("gemini", "/work/a", "/ review"),
            ("gemini", "/work/a", "//review this"),
            ("gemini", "/work/b", "/review"),
            ("opencode", "/work/a", "/review"),
        ] {
            assert!(!is(kind, folder, text), "{kind} {folder} {text:?}");
        }
    }

    /// A folder is one folder however it is spelled: kept under a link's path, read under the real one (a turn resolves
    /// its folder; the thread keeps it as picked).
    #[cfg(unix)]
    #[test]
    fn a_folder_reads_the_same_by_its_link_and_its_real_path() {
        let base = std::env::temp_dir().join(format!("agentmenu-link-{}", std::process::id()));
        let real = base.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = base.join("link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let s = Store::memory_db().unwrap();
        s.agent_commands_note(None, "gemini", link.to_str(), &[cmd("review")])
            .unwrap();
        let real = std::fs::canonicalize(&real).unwrap();
        assert!(s.agent_command_in(None, "gemini", real.to_str(), "/review"));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A thread's own list and its mode go with the thread (`Store::discard_thread`); the folder's list stays until the
    /// agent reports there again.
    #[test]
    fn a_discarded_thread_takes_its_list_and_mode_and_the_folder_keeps_its_own() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "gemini", None).unwrap();
        s.agent_commands_note(Some(t), "gemini", Some("/w"), &[cmd("review")])
            .unwrap();
        s.agent_mode_note(t, "gemini", "architect", Some("Architect"))
            .unwrap();
        assert!(s.discard_thread(t).unwrap());
        assert_eq!(s.kv(&thread_commands_key(t)).unwrap(), None);
        assert_eq!(s.kv(&thread_mode_key(t)).unwrap(), None);
        assert!(
            s.kv(&folder_key("gemini", Some("/w"))).unwrap().is_some(),
            "the folder's"
        );
    }

    /// A thread's own report wins over the folder's latest, and only for the agent that made it.
    #[test]
    fn a_threads_own_list_wins_and_is_only_its_agents() {
        let s = Store::memory_db().unwrap();
        s.agent_commands_note(Some(7), "gemini", Some("/w"), &[cmd("review")])
            .unwrap();
        s.agent_commands_note(None, "gemini", Some("/w"), &[cmd("deploy")])
            .unwrap();
        let names = |thread, kind: &str| -> Vec<String> {
            s.agent_commands(thread, kind, Some("/w"))
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        assert_eq!(names(Some(7), "gemini"), ["review"]);
        assert_eq!(
            names(Some(8), "gemini"),
            ["deploy"],
            "control: the folder's"
        );
        assert_eq!(names(Some(7), "opencode"), Vec::<String>::new());
    }
}
