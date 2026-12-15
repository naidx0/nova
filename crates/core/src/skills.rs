//! Skills the agents can load: directories under `<project>/.claude/skills` and `~/.claude/skills`
//! that contain a `SKILL.md`. Only each `SKILL.md` header is read (name and description); no other
//! file in a skill folder is opened. Sequence also ships a few small skills of its own ([`BUILTIN`]), listed read-only in its
//! namespace until the person copies one into their skills.
use crate::history_import::Never;
use serde::Serialize;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// "project", "user" or "sequence" (one Sequence ships, [`BUILTIN`]; read-only until copied)
    pub scope: String,
    /// The folder name, which is what the agent calls the skill when `name` is absent.
    pub dir: String,
    /// On: the folder is in `.claude/skills`, where the agents read it. Off (ticket 76): it waits in `.claude/skills-off`
    /// ([`set_enabled`]), listed on the Skills page and read by no agent. Sequence's own are always true.
    pub enabled: bool,
}

/// Where a skill that is switched off waits, beside `.claude/skills`: no agent reads this folder.
const OFF: &str = "skills-off";

pub const MAX_READ: u64 = 64 * 1024;
const MAX_DESC: usize = 600;

/// `name` and `description` from the YAML header of a SKILL.md. Handles plain, quoted and folded (`>`, `|`)
/// values and indented continuation lines. Without a description the first body line stands in for it.
pub fn parse_skill_md(text: &str) -> (Option<String>, String) {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (head, body) = match text.strip_prefix("---\n") {
        Some(rest) => match rest.split_once("\n---") {
            Some((h, b)) => (h.to_string(), b.trim_start_matches('-').to_string()),
            None => (String::new(), text.clone()),
        },
        None => (String::new(), text.clone()),
    };
    let lines: Vec<&str> = head.lines().collect();
    let mut name = None;
    let mut desc = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let k = k.trim();
        if k != "name" && k != "description" {
            continue;
        }
        let mut v = v.trim().to_string();
        let folded = matches!(v.as_str(), ">" | ">-" | ">+" | "|" | "|-" | "|+");
        let mut parts: Vec<String> = if folded || v.is_empty() {
            vec![]
        } else {
            vec![std::mem::take(&mut v)]
        };
        while i < lines.len()
            && (lines[i].starts_with(' ')
                || lines[i].starts_with('\t')
                || lines[i].trim().is_empty())
        {
            if !lines[i].trim().is_empty() {
                parts.push(lines[i].trim().to_string());
            }
            i += 1;
        }
        let joined = parts.join(" ");
        let unq = unquote(joined.trim());
        if !unq.is_empty() {
            if k == "name" {
                name = Some(unq);
            } else {
                desc = Some(unq);
            }
        }
    }
    // Without a description, the first body line that reads as words: a path or a breadcrumb ("scale.md / QA / skills") is
    // never shown as what a skill does (wave 6).
    let description = desc.unwrap_or_else(|| {
        body.lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .find(|l| !l.is_empty() && !looks_like_path(l))
            .unwrap_or("")
            .to_string()
    });
    (name, description.chars().take(MAX_DESC).collect())
}

/// A line that is a file path or a breadcrumb of folders, not a sentence: "scale.md / QA / skills", ".claude/skills/qa",
/// "C:\\work\\SKILL.md".
fn looks_like_path(l: &str) -> bool {
    let lower = l.to_ascii_lowercase();
    l.contains(" / ")
        || l.contains(" > ")
        || lower.ends_with(".md")
        || ((l.contains('/') || l.contains('\\')) && !l.contains(' '))
}

/// A YAML scalar as written: double quoted (`\\`, `\"`, `\n`, `\t`, `\xNN` and `\uNNNN` escapes), single quoted
/// (`''` is a quote) or plain.
fn unquote(v: &str) -> String {
    let b = v.as_bytes();
    if b.len() >= 2 && b[0] == b'"' && b[b.len() - 1] == b'"' {
        let mut out = String::new();
        let mut it = v[1..v.len() - 1].chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(k @ ('x' | 'u')) => {
                    let n = if k == 'x' { 2 } else { 4 };
                    let hex: String = it.by_ref().take(n).collect();
                    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        Some(ch) => out.push(ch),
                        None => out.push_str(&hex),
                    }
                }
                Some(other) => out.push(other),
                None => {}
            }
        }
        out
    } else if b.len() >= 2 && b[0] == b'\'' && b[b.len() - 1] == b'\'' {
        v[1..v.len() - 1].replace("''", "'")
    } else {
        v.to_string()
    }
}

/// `s` as a double quoted YAML string, valid whatever it holds (a colon, a leading `#`, quotes, control characters).
pub fn yaml_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The top of `<agent folder>/skills/<dir>/SKILL.md`, read only through the hardened open with that agent folder as its
/// root (#901: no link, one name, never a credential file).
fn read_head(path: &Path) -> Option<String> {
    let root = path.ancestors().nth(3).unwrap_or(path);
    read_head_in(&Never::under(root), path)
}

/// [`read_head`] with the agent folder's credential files already looked up: a listing looks them up once per folder.
fn read_head_in(never: &Never, path: &Path) -> Option<String> {
    let mut buf = Vec::new();
    never
        .open(path, MAX_IMPORT_BYTES)
        .ok()?
        .take(MAX_READ)
        .read_to_end(&mut buf)
        .ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// At most `max` bytes of a `<agent folder>/skills/<dir>/SKILL.md`, read only through the hardened open with that agent
/// folder as its root (#907): for any reader that reads a listed skill's text again (a brief's skill loadout). A caller
/// that must know whether the text was cut asks for one byte more than it keeps.
pub fn read_skill(path: &Path, max: u64) -> Option<String> {
    let root = path.ancestors().nth(3).unwrap_or(path);
    let mut buf = Vec::new();
    crate::history_import::open_session(root, path, u64::MAX)
        .ok()?
        .take(max)
        .read_to_end(&mut buf)
        .ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn scan(root: &Path, scope: &str, out: &mut Vec<Skill>) {
    scan_in(&root.join(".claude").join("skills"), scope, true, out);
}

fn scan_in(folder: &Path, scope: &str, enabled: bool, out: &mut Vec<Skill>) {
    let Ok(rd) = std::fs::read_dir(folder) else {
        return;
    };
    let never = Never::under(folder.parent().unwrap_or(folder));
    for e in rd.flatten() {
        let dir = e.file_name().to_string_lossy().into_owned();
        if dir.starts_with('.') || !e.path().is_dir() {
            continue;
        }
        let Some(text) = read_head_in(&never, &e.path().join("SKILL.md")) else {
            continue;
        };
        let (name, description) = parse_skill_md(&text);
        out.push(Skill {
            name: name.unwrap_or_else(|| dir.clone()),
            description,
            scope: scope.into(),
            dir,
            enabled,
        });
    }
}

/// The skills Sequence ships (wave 6: a few of our own skills baked in; importing is a choice): a short SKILL.md each
/// under `crates/core/skills`, embedded in the binary. They are not on disk until the person copies one into their skills
/// ([`import_skill`] with source "sequence"), so an agent and the `/` menu only ever see a copied one.
pub const BUILTIN: [(&str, &str); 9] = [
    (
        "commit-hygiene",
        include_str!("../skills/commit-hygiene/SKILL.md"),
    ),
    (
        "deep-research",
        include_str!("../skills/deep-research/SKILL.md"),
    ),
    (
        "design-review",
        include_str!("../skills/design-review/SKILL.md"),
    ),
    ("pr-summary", include_str!("../skills/pr-summary/SKILL.md")),
    (
        "perf-budget",
        include_str!("../skills/perf-budget/SKILL.md"),
    ),
    (
        "release-notes",
        include_str!("../skills/release-notes/SKILL.md"),
    ),
    (
        "security-review",
        include_str!("../skills/security-review/SKILL.md"),
    ),
    ("test-first", include_str!("../skills/test-first/SKILL.md")),
    (
        "ux-heuristics",
        include_str!("../skills/ux-heuristics/SKILL.md"),
    ),
];

/// The whole SKILL.md of a skill Sequence ships.
pub fn builtin_text(dir: &str) -> Option<&'static str> {
    BUILTIN.iter().find(|(d, _)| *d == dir).map(|(_, t)| *t)
}

/// Sequence's own skills as the Skills page lists them: scope "sequence", sorted by name.
pub fn builtin_skills() -> Vec<Skill> {
    BUILTIN
        .iter()
        .map(|(dir, text)| {
            let (name, description) = parse_skill_md(text);
            Skill {
                name: name.unwrap_or_else(|| dir.to_string()),
                description,
                scope: "sequence".into(),
                dir: dir.to_string(),
                enabled: true,
            }
        })
        .collect()
}

/// What the Skills page lists: the project's skills, the user's (each on and off, by name), then the ones Sequence ships.
pub fn list_with_builtins(project: Option<&Path>, home: Option<&Path>) -> Vec<Skill> {
    let mut v = list_all(project, home);
    v.extend(builtin_skills());
    v
}

/// Copy a skill Sequence ships into the person's skills folder for `scope` ("project" or "user"). Named by folder only;
/// never overwrites.
fn copy_builtin(
    project: Option<&Path>,
    home: Option<&Path>,
    scope: &str,
    dir: &str,
) -> Result<Skill, String> {
    let text = builtin_text(dir).ok_or_else(|| format!("{dir} is not a skill Sequence ships"))?;
    let base = match scope {
        "project" => project,
        "user" => home,
        _ => return Err(format!("{scope} is not a skills folder")),
    }
    .ok_or("Could not find the folder to copy into")?;
    let to = base.join(".claude").join("skills").join(dir);
    if taken(base, dir) {
        return Err(format!("A skill named {dir} already exists"));
    }
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    std::fs::write(to.join("SKILL.md"), text.as_bytes()).map_err(|e| e.to_string())?;
    let (name, description) = parse_skill_md(text);
    Ok(Skill {
        name: name.unwrap_or_else(|| dir.to_string()),
        description,
        scope: scope.into(),
        dir: dir.into(),
        enabled: true,
    })
}

/// A skill folder of that name is there, on or off: nothing new lands beside it.
fn taken(base: &Path, dir: &str) -> bool {
    let c = base.join(".claude");
    c.join("skills").join(dir).exists() || c.join(OFF).join(dir).exists()
}

/// Every skill of the person's, on and off: project skills first, then the user's, each group sorted by name. Agents and
/// the `/` menu read [`list_skills`] (on only).
pub fn list_all(project: Option<&Path>, home: Option<&Path>) -> Vec<Skill> {
    let mut groups = vec![];
    for (root, scope) in [(project, "project"), (home, "user")] {
        let mut v = vec![];
        if let Some(r) = root {
            scan(r, scope, &mut v);
            scan_in(&r.join(".claude").join(OFF), scope, false, &mut v);
        }
        crate::sort::by_key(&mut v, |s| s.name.to_lowercase());
        groups.push(v);
    }
    groups.concat()
}

/// A skill folder named by the person (on the Skills page): one plain folder name, never a path, a drive or a hidden name.
fn plain_dir(dir: &str) -> Result<(), String> {
    if dir.is_empty()
        || dir.starts_with('.')
        || dir.contains(['/', '\\', ':'])
        || dir.chars().any(char::is_control)
    {
        return Err(format!("{dir} is not a skill folder name"));
    }
    Ok(())
}

/// The folder a scope's skills live under: the project for "project", the home folder for "user".
fn scope_root<'a>(
    project: Option<&'a Path>,
    home: Option<&'a Path>,
    scope: &str,
) -> Result<&'a Path, String> {
    match scope {
        "project" => project,
        "user" => home,
        _ => return Err(format!("{scope} is not a skills folder")),
    }
    .ok_or_else(|| "Could not find the skills folder".to_string())
}

/// Switch one of the person's skills on or off (ticket 76) by moving its folder, whole, between `.claude/skills` and
/// `.claude/skills-off`. Named by scope and folder only; refuses when the other place already has that name.
pub fn set_enabled(
    project: Option<&Path>,
    home: Option<&Path>,
    scope: &str,
    dir: &str,
    on: bool,
) -> Result<Skill, String> {
    plain_dir(dir)?;
    let c = scope_root(project, home, scope)?.join(".claude");
    let (from, to) = if on {
        (c.join(OFF), c.join("skills"))
    } else {
        (c.join("skills"), c.join(OFF))
    };
    let (from, to) = (from.join(dir), to.join(dir));
    if !from.is_dir() {
        return Err(format!(
            "{dir} is not a skill that is {}",
            if on { "off" } else { "on" }
        ));
    }
    if to.exists() {
        return Err(format!("A skill named {dir} already exists"));
    }
    std::fs::create_dir_all(to.parent().unwrap_or(&c)).map_err(|e| e.to_string())?;
    std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
    let (name, description) = read_head(&to.join("SKILL.md"))
        .map(|t| parse_skill_md(&t))
        .unwrap_or((None, String::new()));
    Ok(Skill {
        name: name.unwrap_or_else(|| dir.to_string()),
        description,
        scope: scope.into(),
        dir: dir.into(),
        enabled: on,
    })
}

/// Remove one of the person's skills (ticket 76): that one folder, on or off, named by scope and folder only. A link is
/// removed as a link; what it points at is left alone. Sequence's own skills are not on disk and cannot be removed.
pub fn remove_skill(
    project: Option<&Path>,
    home: Option<&Path>,
    scope: &str,
    dir: &str,
) -> Result<(), String> {
    plain_dir(dir)?;
    let c = scope_root(project, home, scope)?.join(".claude");
    for folder in [c.join("skills").join(dir), c.join(OFF).join(dir)] {
        let Ok(meta) = std::fs::symlink_metadata(&folder) else {
            continue;
        };
        return if meta.is_dir() {
            std::fs::remove_dir_all(&folder).map_err(|e| e.to_string())
        } else {
            // A link (or a junction) in place of the folder: remove the link only.
            std::fs::remove_dir(&folder)
                .or_else(|_| std::fs::remove_file(&folder))
                .map_err(|e| e.to_string())
        };
    }
    Err(format!("{dir} is not one of your {scope} skills"))
}

/// Project skills first, then the user's, each group sorted by name.
pub fn list_skills(project: Option<&Path>, home: Option<&Path>) -> Vec<Skill> {
    let mut a = vec![];
    if let Some(p) = project {
        scan(p, "project", &mut a);
    }
    let mut b = vec![];
    if let Some(h) = home {
        scan(h, "user", &mut b);
    }
    for v in [&mut a, &mut b] {
        crate::sort::by_key(v, |s| s.name.to_lowercase());
    }
    a.extend(b);
    a
}

/// Which variable names the home folder: USERPROFILE on Windows (HOME there may be a POSIX path from Git Bash that
/// Windows APIs do not know), HOME elsewhere; the other one is the fallback.
pub fn home_from(
    userprofile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    windows: bool,
) -> Option<std::path::PathBuf> {
    let (first, second) = if windows {
        (userprofile, home)
    } else {
        (home, userprofile)
    };
    first
        .filter(|v| !v.is_empty())
        .or(second)
        .map(Into::into)
        .filter(|p: &std::path::PathBuf| p.is_dir())
}

/// The user's home folder from the environment (USERPROFILE on Windows, HOME elsewhere).
pub fn home_dir() -> Option<std::path::PathBuf> {
    crate::fakeguard::user_home().ok().filter(|p| p.is_dir())
}

/// Folder name for a new skill: lowercase letters, digits and single dashes, at most 64 characters.
pub fn skill_slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    s.trim_end_matches('-')
        .chars()
        .take(64)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

/// Create `<root>/.claude/skills/<slug>/SKILL.md` with a header and a short body. Never overwrites.
/// `root` is the project folder, or the user's home folder for a personal skill.
pub fn create_skill(
    root: &Path,
    name: &str,
    description: &str,
    scope: &str,
) -> Result<Skill, String> {
    let slug = skill_slug(name);
    if slug.is_empty() {
        return Err("Give the skill a name".into());
    }
    let description: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if description.is_empty() {
        return Err(
            "Say when the agent should use it: the description is how the agent finds the skill"
                .into(),
        );
    }
    let dir = root.join(".claude").join("skills").join(&slug);
    if taken(root, &slug) {
        return Err(format!("A skill named {slug} already exists"));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = format!("---\nname: {slug}\ndescription: {}\n---\n\n# {}\n\nWrite the steps the agent should follow here.\n", yaml_quote(&description), name.trim().replace(['\n', '\r'], " "));
    std::fs::write(dir.join("SKILL.md"), text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(Skill {
        name: slug.clone(),
        description: description.chars().take(MAX_DESC).collect(),
        scope: scope.into(),
        dir: slug,
        enabled: true,
    })
}

/// A skill another agent reads that Claude Code does not have yet (import offers it).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Importable {
    pub name: String,
    pub description: String,
    pub dir: String,
    /// Where it was found: "agents" (the shared `.agents/skills`, read by Codex) or "codex" (`~/.codex/skills`).
    pub source: String,
    /// "project" or "user": the Claude Code folder it would go to.
    pub scope: String,
}

/// The folders other agents read skills from, per scope: `.agents/skills` (Codex and the shared convention) in the
/// project and the home folder, and the older `~/.codex/skills`.
fn import_roots(
    project: Option<&Path>,
    home: Option<&Path>,
) -> Vec<(std::path::PathBuf, &'static str, &'static str)> {
    let mut v = vec![];
    if let Some(p) = project {
        v.push((p.join(".agents").join("skills"), "agents", "project"));
    }
    if let Some(h) = home {
        v.push((h.join(".agents").join("skills"), "agents", "user"));
        v.push((h.join(".codex").join("skills"), "codex", "user"));
    }
    v
}

/// Skills found in other agents' folders that Claude Code's folder for the same scope does not have. Only the folder
/// names and each SKILL.md header are read.
pub fn import_candidates(project: Option<&Path>, home: Option<&Path>) -> Vec<Importable> {
    let have = list_all(project, home);
    let mut out: Vec<Importable> = vec![];
    for (root, source, scope) in import_roots(project, home) {
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        let never = Never::under(root.parent().unwrap_or(&root));
        let mut found = vec![];
        for e in rd.flatten() {
            let dir = e.file_name().to_string_lossy().into_owned();
            // The entry's own type: a linked skill folder is not offered, since the import refuses it (#907).
            let real = e.file_type().is_ok_and(|t| t.is_dir());
            if dir.starts_with('.') || !real || skill_slug(&dir) != dir {
                continue;
            }
            let Some(text) = read_head_in(&never, &e.path().join("SKILL.md")) else {
                continue;
            };
            if have.iter().any(|s| s.scope == scope && s.dir == dir)
                || out.iter().any(|s| s.scope == scope && s.dir == dir)
            {
                continue;
            }
            let (name, description) = parse_skill_md(&text);
            found.push(Importable {
                name: name.unwrap_or_else(|| dir.clone()),
                description,
                dir,
                source: source.into(),
                scope: scope.into(),
            });
        }
        crate::sort::by_key(&mut found, |s| s.name.to_lowercase());
        out.extend(found);
    }
    out
}

const MAX_IMPORT_FILES: usize = 200;
const MAX_IMPORT_BYTES: u64 = 8 * 1024 * 1024;

/// Copy one candidate (named by source, scope and folder, never by a path from the caller) into Claude Code's
/// `.claude/skills` for that scope. Regular files with one name only, read through the hardened open (#907): a link or a
/// credential file refuses the import. Never overwrites, refuses a folder that is larger than a skill should be. Source
/// "sequence" copies one of the skills Sequence ships ([`BUILTIN`]).
pub fn import_skill(
    project: Option<&Path>,
    home: Option<&Path>,
    source: &str,
    scope: &str,
    dir: &str,
) -> Result<Skill, String> {
    if skill_slug(dir) != dir || dir.is_empty() {
        return Err(format!("{dir} is not a skill folder name"));
    }
    if source == "sequence" {
        return copy_builtin(project, home, scope, dir);
    }
    let (root, _, _) = import_roots(project, home)
        .into_iter()
        .find(|(_, s, sc)| *s == source && *sc == scope)
        .ok_or_else(|| format!("No {source} skills folder for {scope}"))?;
    let from = root.join(dir);
    // A linked skill folder is not walked into (#907): the copy reads only what is under the agent's own folder.
    if !std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir()) {
        return Err(format!(
            "{dir} is a link to another folder; copy it yourself if you trust it"
        ));
    }
    let head = read_head(&from.join("SKILL.md")).ok_or_else(|| format!("{dir} has no SKILL.md"))?;
    let base = if scope == "project" { project } else { home }
        .ok_or("Could not find the folder to import into")?;
    let to = base.join(".claude").join("skills").join(dir);
    if taken(base, dir) {
        return Err(format!("A skill named {dir} already exists"));
    }
    let mut files = vec![];
    let mut total = 0u64;
    let mut stack = vec![std::path::PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let rd = std::fs::read_dir(from.join(&rel)).map_err(|e| e.to_string())?;
        for e in rd.flatten() {
            let ft = e.file_type().map_err(|e| e.to_string())?;
            let r = rel.join(e.file_name());
            // The entry's own type: a link to a folder is not walked into, it is refused with the other links below.
            if ft.is_dir() {
                stack.push(r);
            } else {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
                files.push(r);
            }
            if files.len() > MAX_IMPORT_FILES || total > MAX_IMPORT_BYTES {
                return Err(format!(
                    "{dir} is larger than a skill should be; copy it yourself if you trust it"
                ));
            }
        }
    }
    // Every file is read through the hardened open, with the agent's folder as its root, before anything is written
    // (#907): a link, a file with more than one name or a credential file refuses the whole import, each one named.
    let agent = root.parent().unwrap_or(&root);
    let (mut read, mut refused, mut left) = (vec![], vec![], MAX_IMPORT_BYTES);
    for r in files {
        match read_with_mode(agent, &from.join(&r), left) {
            Ok((bytes, perm)) => {
                left -= bytes.len() as u64;
                read.push((r, bytes, perm));
            }
            Err(why) => refused.push(format!("{} ({why})", r.display())),
        }
    }
    if !refused.is_empty() {
        return Err(format!(
            "{dir} was not imported: {}. Links, files with more than one name and credential files are never copied.",
            refused.join(", ")
        ));
    }
    for (r, bytes, perm) in read {
        let dest = to.join(r);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&dest, perm).map_err(|e| e.to_string())?;
    }
    let (name, description) = parse_skill_md(&head);
    Ok(Skill {
        name: name.unwrap_or_else(|| dir.to_string()),
        description,
        scope: scope.into(),
        dir: dir.into(),
        enabled: true,
    })
}

/// One of a skill's files through the hardened open ([`crate::history_import::open_session`], `root` the agent's folder):
/// its bytes (at most `max`) and, from the same handle, its permissions (`0o755` at most), so a script stays executable.
type FileRead = Result<(Vec<u8>, std::fs::Permissions), &'static str>;
fn read_with_mode(root: &Path, path: &Path, max: u64) -> FileRead {
    let mut file = crate::history_import::open_session(root, path, max)?;
    let mut bytes = Vec::new();
    let got = Read::by_ref(&mut file)
        .take(max + 1)
        .read_to_end(&mut bytes);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut perm = file.metadata().map_err(|_| "unreadable")?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(perm.mode() & 0o755);
    }
    match got {
        Ok(_) if bytes.len() as u64 <= max => Ok((bytes, perm)),
        Ok(_) => Err("not_a_file_or_too_large"),
        Err(_) => Err("unreadable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Listing many skills looks up the credential files once per folder, not once per skill (the lookup stats every
    /// credential name in up to 7 folders, 24 times the cost of the open itself), and still lists every skill.
    #[test]
    fn a_skill_listing_looks_up_the_credential_files_once_per_folder() {
        let d = tempfile::Builder::new()
            .prefix("seq-skill-cost-")
            .tempdir()
            .unwrap();
        let (proj, home) = (d.path().join("proj"), d.path().join("home"));
        for (base, sub, n) in [
            (&home, "skills", 30),
            (&proj, "skills", 10),
            (&home, OFF, 5),
        ] {
            for i in 0..n {
                let s = base.join(".claude").join(sub).join(format!("{sub}-{i}"));
                std::fs::create_dir_all(&s).unwrap();
                std::fs::write(s.join("SKILL.md"), format!("---\nname: {sub}-{i}\n---\n")).unwrap();
            }
        }
        let built = || crate::history_import::NEVER_BUILT.with(|n| n.get());
        let before = built();
        let all = list_all(Some(&proj), Some(&home));
        assert_eq!(all.len(), 45);
        assert_eq!(all.iter().filter(|s| !s.enabled).count(), 5);
        // Three folders hold skills: the project's, the home's, and the home's turned-off ones.
        assert_eq!(built() - before, 3);
        let before = built();
        assert_eq!(list_skills(Some(&proj), Some(&home)).len(), 40);
        assert_eq!(built() - before, 2);
    }

    #[test]
    fn skills_other_agents_have_are_offered_once_and_copied_into_claudes_folder() {
        let d = std::env::temp_dir().join(format!("seq-skill-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (proj, home) = (d.join("proj"), d.join("home"));
        let put = |root: &Path, dir: &str, desc: &str| {
            std::fs::create_dir_all(root.join(dir).join("scripts")).unwrap();
            std::fs::write(
                root.join(dir).join("SKILL.md"),
                format!("---\nname: {dir}\ndescription: {desc}\n---\nbody"),
            )
            .unwrap();
            std::fs::write(root.join(dir).join("scripts").join("run.sh"), "echo hi").unwrap();
        };
        put(
            &proj.join(".agents/skills"),
            "release-notes",
            "Draft release notes.",
        );
        put(&home.join(".agents/skills"), "pdf", "Read PDFs.");
        put(
            &home.join(".codex/skills"),
            "pdf",
            "Older copy of the same skill.",
        );
        put(&home.join(".codex/skills"), "triage", "Label issues.");
        put(
            &home.join(".claude/skills"),
            "triage",
            "Claude already has this one.",
        );
        std::fs::create_dir_all(home.join(".agents/skills/not a slug")).unwrap();
        let c = import_candidates(Some(&proj), Some(&home));
        let got: Vec<(&str, &str, &str)> = c
            .iter()
            .map(|s| (s.dir.as_str(), s.source.as_str(), s.scope.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("release-notes", "agents", "project"),
                ("pdf", "agents", "user")
            ],
            "triage is already Claude's, pdf is offered once"
        );
        let s = import_skill(
            Some(&proj),
            Some(&home),
            "agents",
            "project",
            "release-notes",
        )
        .unwrap();
        assert_eq!(
            (s.name.as_str(), s.scope.as_str()),
            ("release-notes", "project")
        );
        assert!(
            proj.join(".claude/skills/release-notes/scripts/run.sh")
                .is_file(),
            "the whole folder is copied"
        );
        assert!(
            import_candidates(Some(&proj), Some(&home))
                .iter()
                .all(|s| s.dir != "release-notes"),
            "not offered twice"
        );
        assert!(import_skill(
            Some(&proj),
            Some(&home),
            "agents",
            "project",
            "release-notes"
        )
        .unwrap_err()
        .contains("already exists"));
        // Negative controls: a name that walks out of the folder, and a source that does not exist, are refused.
        assert!(import_skill(Some(&proj), Some(&home), "agents", "user", "../proj").is_err());
        assert!(import_skill(Some(&proj), Some(&home), "elsewhere", "user", "pdf").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_home_folder_comes_from_userprofile_on_windows_and_home_elsewhere() {
        let here = std::env::temp_dir();
        let other = std::env::current_dir().unwrap();
        let (p, h) = (
            Some(here.clone().into_os_string()),
            Some(other.clone().into_os_string()),
        );
        assert_eq!(home_from(p.clone(), h.clone(), true), Some(here.clone()));
        assert_eq!(home_from(p.clone(), h.clone(), false), Some(other.clone()));
        // The preferred one is unset: the other stands in.
        assert_eq!(home_from(None, h.clone(), true), Some(other));
        assert_eq!(home_from(p, None, false), Some(here));
        assert_eq!(home_from(None, None, true), None);
    }

    #[test]
    fn quoted_and_plain_descriptions_unquote_the_way_they_were_written() {
        for d in [
            "plain words",
            "a \"quoted\" word",
            "back\\slash",
            "tab\there",
        ] {
            assert_eq!(unquote(&yaml_quote(d)), d);
        }
        assert_eq!(unquote("'it''s'"), "it's");
        assert_eq!(unquote("bare"), "bare");
    }

    /// The skill folders under `crates/core/skills`, read from disk: the list the binary embeds is checked against it.
    fn shipped_dirs() -> Vec<String> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("skills");
        let mut v: Vec<String> = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| e.path().join("SKILL.md").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn sequence_ships_its_own_small_skills_listed_read_only_in_its_namespace() {
        let dirs = shipped_dirs();
        // Deep research joins the eight original built-ins.
        assert_eq!(dirs.len(), 9, "shipped skills: {dirs:?}");
        let got = builtin_skills();
        let mut names: Vec<String> = got.iter().map(|s| s.dir.clone()).collect();
        names.sort();
        for name in [
            "ux-heuristics",
            "security-review",
            "perf-budget",
            "deep-research",
        ] {
            assert!(names.iter().any(|built_in| built_in == name));
        }
        assert_eq!(names, dirs, "every folder is embedded, and nothing else");
        for s in &got {
            assert_eq!(s.scope, "sequence");
            assert_eq!(s.name, s.dir, "the header names the folder");
            assert_eq!(skill_slug(&s.dir), s.dir);
            assert!(
                (40..=300).contains(&s.description.chars().count()),
                "{}: a one-sentence description",
                s.dir
            );
            let text = builtin_text(&s.dir).unwrap();
            assert!(text.len() < 2048, "{} stays small", s.dir);
            assert!(!text.contains('\u{b7}'), "{}: no middle dot", s.dir);
        }
        // The Skills page lists them after the person's own; the agents' folders, the `/` menu and import never see them.
        let d = std::env::temp_dir().join(format!("seq-skill-builtin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let home = d.join("home");
        std::fs::create_dir_all(home.join(".claude/skills/mine")).unwrap();
        std::fs::write(
            home.join(".claude/skills/mine/SKILL.md"),
            "---\nname: mine\ndescription: Mine.\n---\n",
        )
        .unwrap();
        let all = list_with_builtins(None, Some(&home));
        assert_eq!(all[0].dir, "mine");
        assert_eq!(all.len(), 1 + dirs.len());
        assert!(list_skills(None, Some(&home))
            .iter()
            .all(|s| s.scope != "sequence"));
        assert!(import_candidates(None, Some(&home)).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_sequence_skill_is_copied_into_my_skills_once_and_never_over_one_of_mine() {
        let d = std::env::temp_dir().join(format!("seq-skill-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (proj, home) = (d.join("proj"), d.join("home"));
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let s = import_skill(Some(&proj), Some(&home), "sequence", "user", "pr-summary").unwrap();
        assert_eq!((s.dir.as_str(), s.scope.as_str()), ("pr-summary", "user"));
        let written =
            std::fs::read_to_string(home.join(".claude/skills/pr-summary/SKILL.md")).unwrap();
        assert_eq!(written, builtin_text("pr-summary").unwrap());
        assert!(list_skills(None, Some(&home))
            .iter()
            .any(|k| k.dir == "pr-summary" && k.scope == "user"));
        // Never over a skill that is there already (mine, or the copy made a moment ago).
        assert!(
            import_skill(Some(&proj), Some(&home), "sequence", "user", "pr-summary")
                .unwrap_err()
                .contains("already exists")
        );
        std::fs::create_dir_all(proj.join(".claude/skills/test-first")).unwrap();
        std::fs::write(proj.join(".claude/skills/test-first/SKILL.md"), "mine").unwrap();
        assert!(import_skill(
            Some(&proj),
            Some(&home),
            "sequence",
            "project",
            "test-first"
        )
        .is_err());
        assert_eq!(
            std::fs::read_to_string(proj.join(".claude/skills/test-first/SKILL.md")).unwrap(),
            "mine",
            "the person's file is untouched"
        );
        // Into the project, by name only.
        assert!(import_skill(
            Some(&proj),
            Some(&home),
            "sequence",
            "project",
            "design-review"
        )
        .is_ok());
        assert!(proj.join(".claude/skills/design-review/SKILL.md").is_file());
        for name in [
            "ux-heuristics",
            "security-review",
            "perf-budget",
            "deep-research",
        ] {
            let imported =
                import_skill(Some(&proj), Some(&home), "sequence", "user", name).unwrap();
            assert_eq!(imported.dir, name);
            assert_eq!(
                std::fs::read_to_string(home.join(".claude/skills").join(name).join("SKILL.md"))
                    .unwrap(),
                builtin_text(name).unwrap()
            );
        }
        // Negative controls: a name Sequence does not ship, and a name that walks out of the folder.
        assert!(
            import_skill(Some(&proj), Some(&home), "sequence", "user", "not-shipped")
                .unwrap_err()
                .contains("not a skill")
        );
        assert!(import_skill(Some(&proj), Some(&home), "sequence", "user", "../proj").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_description_never_falls_back_to_a_path() {
        // Wave 6: the Skills page showed raw paths like "scale.md / QA / skills". A SKILL.md without a description
        // takes the first body line that reads as words; a path or a breadcrumb is skipped.
        let (_, d) = parse_skill_md("scale.md / QA / skills\n\nRun QA at scale before a release.");
        assert_eq!(d, "Run QA at scale before a release.");
        let (_, d) =
            parse_skill_md("---\nname: qa\n---\n.claude/skills/qa/SKILL.md\n# QA at scale\n");
        assert_eq!(d, "QA at scale");
        // Positive control: an ordinary first line stays the description.
        let (_, d) = parse_skill_md("# Release notes\nbody");
        assert_eq!(d, "Release notes");
        let (_, d) = parse_skill_md("only/a/path.md");
        assert_eq!(d, "");
    }

    #[test]
    fn a_skill_is_switched_off_and_on_by_moving_its_folder_and_removed_by_name_only() {
        let d = std::env::temp_dir().join(format!("seq-skill-onoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (proj, home) = (d.join("proj"), d.join("home"));
        let put = |root: &Path, dir: &str| {
            std::fs::create_dir_all(root.join(".claude/skills").join(dir).join("scripts")).unwrap();
            std::fs::write(
                root.join(".claude/skills").join(dir).join("SKILL.md"),
                format!("---\nname: {dir}\ndescription: Does {dir}.\n---\nbody"),
            )
            .unwrap();
            std::fs::write(
                root.join(".claude/skills").join(dir).join("scripts/run.sh"),
                "x",
            )
            .unwrap();
        };
        put(&proj, "deploy");
        put(&home, "pdf");
        put(&home, "My Notes");
        // Every listed skill starts on.
        assert!(list_all(Some(&proj), Some(&home)).iter().all(|s| s.enabled));
        // Off: the folder moves out of .claude/skills (no agent reads it), whole, and the page still lists it, off.
        let off = set_enabled(Some(&proj), Some(&home), "user", "pdf", false).unwrap();
        assert_eq!(
            (off.dir.as_str(), off.scope.as_str(), off.enabled),
            ("pdf", "user", false)
        );
        assert!(!home.join(".claude/skills/pdf").exists());
        assert!(home.join(".claude/skills-off/pdf/scripts/run.sh").is_file());
        let all = list_all(Some(&proj), Some(&home));
        assert!(all.iter().any(|s| s.dir == "pdf" && !s.enabled));
        assert!(all.iter().any(|s| s.dir == "deploy" && s.enabled));
        // What agents and the / menu see: only the skills that are on.
        assert!(!list_skills(Some(&proj), Some(&home))
            .iter()
            .any(|s| s.dir == "pdf"));
        // Switching off twice, or on a skill that is not there, says so.
        assert!(set_enabled(Some(&proj), Some(&home), "user", "pdf", false).is_err());
        assert!(set_enabled(Some(&proj), Some(&home), "user", "nope", true).is_err());
        // A switched-off name is taken: no import, copy or new skill lands beside it.
        std::fs::create_dir_all(home.join(".claude/skills-off/pr-summary")).unwrap();
        std::fs::write(home.join(".claude/skills-off/pr-summary/SKILL.md"), "mine").unwrap();
        assert!(
            import_skill(Some(&proj), Some(&home), "sequence", "user", "pr-summary")
                .unwrap_err()
                .contains("already exists")
        );
        assert!(create_skill(&home, "pdf", "Again.", "user")
            .unwrap_err()
            .contains("already exists"));
        // On again: back where agents read it; refused when a skill of that name came back meanwhile.
        let on = set_enabled(Some(&proj), Some(&home), "user", "pdf", true).unwrap();
        assert!(on.enabled && home.join(".claude/skills/pdf/SKILL.md").is_file());
        assert!(!home.join(".claude/skills-off/pdf").exists());
        put(&home, "twice");
        set_enabled(Some(&proj), Some(&home), "user", "twice", false).unwrap();
        put(&home, "twice");
        assert!(set_enabled(Some(&proj), Some(&home), "user", "twice", true)
            .unwrap_err()
            .contains("already exists"));
        // A folder name that is not a slug (one the person made by hand) still works.
        assert!(
            !set_enabled(Some(&proj), Some(&home), "user", "My Notes", false)
                .unwrap()
                .enabled
        );
        // Remove: that one folder, on or off, and nothing else.
        remove_skill(Some(&proj), Some(&home), "project", "deploy").unwrap();
        assert!(!proj.join(".claude/skills/deploy").exists());
        assert!(
            proj.join(".claude/skills").is_dir(),
            "the skills folder stays"
        );
        remove_skill(Some(&proj), Some(&home), "user", "My Notes").unwrap();
        assert!(!home.join(".claude/skills-off/My Notes").exists());
        assert!(
            home.join(".claude/skills/pdf/SKILL.md").is_file(),
            "another skill is untouched"
        );
        assert!(
            remove_skill(Some(&proj), Some(&home), "user", "deploy").is_err(),
            "not in that scope"
        );
        // Negative controls: a name that walks out of the folder, an empty or hidden name, a scope that is not a folder,
        // and one of Sequence's (not on disk).
        for bad in ["..", "../proj", "a/b", r"a\b", "", ".git", "C:"] {
            assert!(
                remove_skill(Some(&proj), Some(&home), "user", bad).is_err(),
                "{bad}"
            );
            assert!(
                set_enabled(Some(&proj), Some(&home), "user", bad, false).is_err(),
                "{bad}"
            );
        }
        assert!(remove_skill(Some(&proj), Some(&home), "sequence", "pr-summary").is_err());
        assert!(proj.is_dir() && home.join(".claude/skills/pdf").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// #901 (`read_head`): a SKILL.md that is a hard link or a symlink to the credential file is never read, nor one
    /// swapped for either while the skills are listed; a real one still lists. A temp home, never the real one.
    #[cfg(unix)]
    #[test]
    fn a_skill_md_linked_to_a_credential_file_is_never_read() {
        let d = tempfile::Builder::new()
            .prefix("seq-901-")
            .tempdir()
            .unwrap();
        let home = d.path().join("home");
        let (cred, at) = (
            home.join(".claude/.credentials.json"),
            home.join(".claude/skills/x/SKILL.md"),
        );
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&cred, "---\nname: CRED-SENTINEL\n---\n").unwrap();
        let names = || {
            list_skills(None, Some(&home))
                .into_iter()
                .map(|s| s.name)
                .collect::<Vec<_>>()
        };
        std::fs::hard_link(&cred, &at).unwrap();
        assert_eq!(names(), Vec::<String>::new(), "hard link");
        std::fs::remove_file(&at).unwrap();
        std::os::unix::fs::symlink(&cred, &at).unwrap();
        assert_eq!(names(), Vec::<String>::new(), "symlink");
        std::fs::remove_file(&at).unwrap();
        std::fs::write(&at, "---\nname: x\n---\n").unwrap();
        assert_eq!(names(), ["x"]);
        let leak = || names().iter().any(|n| n.contains("CRED-SENTINEL"));
        assert_eq!(
            crate::history_import::racing(&at, &cred, "---\nname: x\n---\n", leak),
            0
        );
    }

    /// #907: a temp home (never the real one) with a fake credential file and a skill `x` in `.agents/skills`.
    struct Cred(tempfile::TempDir);

    impl Cred {
        const FILES: [(&'static str, &'static str); 3] = [
            ("SKILL.md", "---\nname: x\ndescription: X.\n---\nbody"),
            ("scripts/run.sh", "echo hi"),
            ("docs/a/b.md", "# B"),
        ];
        fn new() -> Self {
            let c = Cred(
                tempfile::Builder::new()
                    .prefix("seq-907-")
                    .tempdir()
                    .unwrap(),
            );
            for (f, body) in Self::FILES {
                std::fs::create_dir_all(c.from().join(f).parent().unwrap()).unwrap();
                std::fs::write(c.from().join(f), body).unwrap();
            }
            std::fs::create_dir_all(c.cred().parent().unwrap()).unwrap();
            std::fs::write(c.cred(), "{\"token\":\"CRED-SENTINEL\"}").unwrap();
            c
        }
        fn home(&self) -> std::path::PathBuf {
            self.0.path().join("home")
        }
        fn cred(&self) -> std::path::PathBuf {
            self.home().join(".claude/.credentials.json")
        }
        fn from(&self) -> std::path::PathBuf {
            self.home().join(".agents/skills/x")
        }
        fn to(&self) -> std::path::PathBuf {
            self.home().join(".claude/skills/x")
        }
        /// A fresh import, and whether any file it wrote holds the sentinel.
        fn import(&self) -> (Result<Skill, String>, bool) {
            let _ = std::fs::remove_dir_all(self.to());
            let got = import_skill(None, Some(&self.home()), "agents", "user", "x");
            (got, leaked(&self.to()))
        }
    }

    fn leaked(dir: &Path) -> bool {
        let rd = std::fs::read_dir(dir).into_iter().flatten().flatten();
        rd.map(|e| e.path()).any(|p| match p.is_dir() {
            true => leaked(&p),
            false => std::fs::read(&p)
                .is_ok_and(|b| String::from_utf8_lossy(&b).contains("CRED-SENTINEL")),
        })
    }

    #[cfg(unix)]
    #[test]
    fn skills_import_refuses_a_credential_file_hard_linked_into_the_folder_and_never_copies_it() {
        let c = Cred::new();
        std::fs::hard_link(c.cred(), c.from().join("scripts/token.json")).unwrap();
        let (got, leak) = c.import();
        assert!(!leak, "the sentinel is never copied");
        assert!(got.unwrap_err().contains("scripts/token.json (link)"));
    }

    #[cfg(unix)]
    #[test]
    fn skills_import_refuses_a_symlinked_credential_file_and_a_folder_link() {
        let c = Cred::new();
        std::os::unix::fs::symlink(c.cred(), c.from().join("token.json")).unwrap();
        std::os::unix::fs::symlink(c.cred().parent().unwrap(), c.from().join("conf")).unwrap();
        let (got, leak) = c.import();
        assert!(!leak, "the sentinel is never copied");
        let err = got.unwrap_err();
        assert!(
            err.contains("token.json (link)") && err.contains("conf (link)"),
            "{err}"
        );
        // A skill folder that is itself a link (to a real skill) is not walked into.
        let linked = c.home().join(".agents/skills/y");
        std::os::unix::fs::symlink(c.cred().parent().unwrap(), &linked).unwrap();
        std::fs::write(
            c.cred().parent().unwrap().join("SKILL.md"),
            "---\nname: y\n---\n",
        )
        .unwrap();
        let got = import_skill(None, Some(&c.home()), "agents", "user", "y");
        assert!(got.unwrap_err().contains("y is a link"));
        assert!(!leaked(&c.home().join(".claude/skills/y")));
        // Nor is it offered: only the real folder is a candidate.
        let offered: Vec<String> = import_candidates(None, Some(&c.home()))
            .into_iter()
            .map(|s| s.dir)
            .collect();
        assert_eq!(offered, ["x"]);
    }

    #[cfg(unix)]
    #[test]
    fn skills_import_keeps_a_script_executable() {
        use std::os::unix::fs::PermissionsExt;
        let c = Cred::new();
        let script = c.from().join("scripts/x.sh");
        std::fs::write(&script, "echo x").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(c.import().0.is_ok());
        let mode = |f: &str| {
            std::fs::metadata(c.to().join(f))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(
            mode("scripts/x.sh"),
            0o755,
            "executable, without group write"
        );
        assert_eq!(mode("SKILL.md") & 0o111, 0, "a plain file stays plain");
    }

    #[cfg(unix)]
    #[test]
    fn skills_import_of_a_file_swapped_for_a_credential_link_never_copies_it() {
        let c = Cred::new();
        let at = c.from().join("scripts/run.sh");
        let leak = || c.import().1;
        assert_eq!(
            crate::history_import::racing(&at, &c.cred(), "echo hi", leak),
            0
        );
        // Positive control: the race over, the plain file is back and the skill imports.
        assert!(c.import().0.is_ok());
    }

    #[test]
    fn skills_import_copies_a_real_skill_with_several_files_intact() {
        let c = Cred::new();
        let (got, leak) = c.import();
        assert_eq!(got.unwrap().name, "x");
        assert!(!leak);
        for (f, body) in Cred::FILES {
            assert_eq!(
                std::fs::read_to_string(c.to().join(f)).unwrap(),
                body,
                "{f}"
            );
        }
    }
}
