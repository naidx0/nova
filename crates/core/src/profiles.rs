//! Agent profiles for the factory: Claude Code subagent files (`.claude/agents/<name>.md`) with flat front matter. Claude
//! Code reads `name`, `description`, `tools` and `model`; Sequence adds flat `seq-*` keys it ignores. Sequence ships twelve
//! ([`BUILTIN`], compiled from the same files) and a repo's own files override them by name. Lists are comma-separated, there
//! are no nested maps and no `{{placeholders}}` (per-ticket facts go in the dispatch prompt), so the parser is as flat as
//! [`crate::skills::parse_skill_md`] and no YAML crate is needed. A bad file is one problem; it never hides the others.
use crate::approval::Mode;
use crate::fsx::{read_capped, Capped};
use serde::Serialize;
use std::path::Path;

/// The model values a profile may name: the providers table's aliases, which track the generation without edits.
pub const MODELS: [&str; 4] = ["sonnet", "opus", "haiku", "fable"];
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// Tools a `*-reviewer` persona may not list.
const WRITE_TOOLS: [&str; 7] = [
    "Edit",
    "Write",
    "MultiEdit",
    "NotebookEdit",
    "Bash",
    "PowerShell",
    "pwsh",
];
const MAX_READS: usize = 5;
const MAX_FILE: usize = 64 * 1024;
const MAX_FILES: usize = 200;
/// Where a repo keeps its profiles.
pub const REPO_DIR: &str = ".claude/agents";

/// The built-in profiles in the order the line uses them, as compiled from `.claude/agents/`.
pub const BUILTIN: [(&str, &str); 12] = [
    (
        "proposer",
        include_str!("../../../.claude/agents/proposer.md"),
    ),
    ("lane", include_str!("../../../.claude/agents/lane.md")),
    (
        "council",
        include_str!("../../../.claude/agents/council.md"),
    ),
    (
        "builder",
        include_str!("../../../.claude/agents/builder.md"),
    ),
    (
        "builder-small",
        include_str!("../../../.claude/agents/builder-small.md"),
    ),
    (
        "builder-hard",
        include_str!("../../../.claude/agents/builder-hard.md"),
    ),
    (
        "checker",
        include_str!("../../../.claude/agents/checker.md"),
    ),
    (
        "reviewer",
        include_str!("../../../.claude/agents/reviewer.md"),
    ),
    (
        "screenshot-checker",
        include_str!("../../../.claude/agents/screenshot-checker.md"),
    ),
    (
        "ux-reviewer",
        include_str!("../../../.claude/agents/ux-reviewer.md"),
    ),
    (
        "security-reviewer",
        include_str!("../../../.claude/agents/security-reviewer.md"),
    ),
    (
        "perf-reviewer",
        include_str!("../../../.claude/agents/perf-reviewer.md"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Source {
    #[serde(rename = "built-in")]
    BuiltIn,
    #[serde(rename = "repo")]
    Repo,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub model: String,
    pub effort: Option<String>,
    pub tools: Vec<String>,
    pub budget_min: Option<u32>,
    pub budget_usd: Option<f64>,
    pub reads: Vec<String>,
    /// `seq-approval`: parsed for factory profiles; T-191b will wire it into factory/delegate dispatch.
    pub approval: Option<Mode>,
    pub max_agents: Option<u32>,
    pub max_depth: Option<u32>,
    pub skills: Vec<String>,
    pub source: Source,
    /// The front-matter lines exactly as written (comments and unknown keys included), so [`Profile::render`] is byte-equal.
    #[serde(skip)]
    lines: Vec<String>,
    #[serde(skip)]
    close: String,
    #[serde(skip)]
    body: String,
    #[serde(skip)]
    crlf: bool,
}

impl Profile {
    /// The instructions: the subagent's system prompt.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// A front-matter value as written (unquoted), such as a Pilot's `seq-role` ([`crate::pilots::export`]).
    pub fn value(&self, key: &str) -> Option<&str> {
        self.lines
            .iter()
            .filter_map(|l| pair(l))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| unquote(v))
    }

    /// The keys neither Claude Code nor Sequence reads, in file order; kept so a save never drops them.
    pub fn extra(&self) -> Vec<(&str, &str)> {
        const KNOWN: [&str; 4] = ["name", "description", "tools", "model"];
        self.lines
            .iter()
            .filter_map(|l| pair(l))
            .filter(|(k, _)| !KNOWN.contains(k) && !SEQ_KEYS.contains(k))
            .collect()
    }

    /// The file's text, rebuilt from what was read.
    pub fn render(&self) -> String {
        let mut s = String::from("---\n");
        for l in &self.lines {
            s.push_str(l);
            s.push('\n');
        }
        s.push_str("---\n");
        s.push_str(&self.body);
        if self.crlf {
            s.replace('\n', "\r\n")
        } else {
            s
        }
    }
}

/// Validate and create one repo-local Claude agent profile without replacing an existing file.
pub fn create(
    repo: &Path,
    name: &str,
    description: &str,
    model: &str,
    tools: &[&str],
    instructions: &str,
) -> Result<Profile, String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || name.starts_with('-')
    {
        return Err(
            "profile name must be a safe lowercase letters, digits and hyphens filename stem"
                .into(),
        );
    }
    if description.trim().is_empty() || description.contains(['\n', '\r']) {
        return Err("profile description must be nonempty and on one line".into());
    }
    if model.trim().is_empty() {
        return Err("profile model must be nonempty".into());
    }
    if tools.is_empty()
        || tools
            .iter()
            .any(|t| t.trim().is_empty() || t.contains([',', '\n', '\r']))
    {
        return Err("profile tools must contain nonempty comma-free tool names".into());
    }
    if instructions.trim().is_empty() {
        return Err("profile instructions must be nonempty".into());
    }
    let text = format!(
        "---\nname: {name}\ndescription: {description}\ntools: {}\nmodel: {model}\n---\n{instructions}\n",
        tools.join(", ")
    );
    let profile = parse(&text, Source::Repo)?;
    let dir = repo.join(REPO_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.md"));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("could not create {}: {e}", path.display()))?;
    file.write_all(profile.render().as_bytes())
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    Ok(profile)
}

/// The most concurrent child agents a setup may ask for.
pub const MAX_AGENTS: u32 = 20;
const MAX_DEPTH_KEY: u32 = 4;

const SEQ_KEYS: [&str; 15] = [
    "seq-max-agents",
    "seq-max-depth",
    "seq-effort",
    "seq-budget-min",
    "seq-budget-usd",
    "seq-reads",
    "seq-alt-model",
    "seq-approval",
    "seq-skills",
    "seq-agent",
    "seq-model",
    "seq-role",
    "seq-permission",
    "seq-ask-before",
    "seq-done-when",
];

/// What a run is judged in: the chat's mode, lowered to the setup's (a profile's `seq-approval`, a teammate's `approval`)
/// when that is stricter. Ask < Auto < Skip; a setup can never loosen a chat.
pub fn effective_mode(chat: Mode, setup: Option<Mode>) -> Mode {
    let rank = Mode::rank;
    match setup {
        Some(s) if rank(s) < rank(chat) => s,
        _ => chat,
    }
}

/// One file that could not be used and the one reason why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub file: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profiles {
    pub profiles: Vec<Profile>,
    pub problems: Vec<Problem>,
}

fn pair(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || line.starts_with([' ', '\t']) {
        return None;
    }
    let (k, v) = line.split_once(':')?;
    Some((k.trim(), v.trim()))
}

fn unquote(v: &str) -> &str {
    let b = v.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        &v[1..v.len() - 1]
    } else {
        v
    }
}

fn list(v: &str) -> Vec<String> {
    unquote(v)
        .split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

fn alias(model: &str) -> Result<(), String> {
    if MODELS.contains(&model) {
        Ok(())
    } else {
        Err(format!(
            "unknown model `{model}`; use one of {}",
            MODELS.join(", ")
        ))
    }
}

/// Parse one profile file. The first thing wrong with it is the one reason returned.
pub fn parse(text: &str, source: Source) -> Result<Profile, String> {
    let crlf = text.contains("\r\n");
    let norm = text.replace("\r\n", "\n");
    if norm.contains("{{") {
        return Err("it has a {{placeholder}}; put per-ticket facts in the dispatch prompt".into());
    }
    let Some(rest) = norm.strip_prefix("---\n") else {
        return Err("no front matter: the file must start with a --- line".into());
    };
    let mut lines: Vec<String> = Vec::new();
    let mut body = None;
    let mut close = String::new();
    let mut off = 0;
    for l in rest.split_inclusive('\n') {
        off += l.len();
        if l.trim_end() == "---" {
            body = Some(rest[off..].to_string());
            close = l.to_string();
            break;
        }
        lines.push(l.trim_end_matches('\n').to_string());
    }
    let Some(body) = body else {
        return Err("no front matter: the closing --- line is missing".into());
    };

    let mut seen: Vec<&str> = Vec::new();
    for l in &lines {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if l.starts_with([' ', '\t']) {
            return Err(format!("nested front matter at `{t}`; keep every key flat"));
        }
        let Some((k, v)) = pair(l) else {
            return Err(format!("`{t}` is not a `key: value` line"));
        };
        if k.is_empty() || k.contains(' ') {
            return Err(format!("`{t}` is not a `key: value` line"));
        }
        if v.starts_with(['{', '[']) {
            return Err(format!(
                "nested value for `{k}`; use a plain value or a comma-separated list"
            ));
        }
        if seen.contains(&k) {
            return Err(format!("`{k}` is set twice"));
        }
        seen.push(k);
    }
    let get = |key: &str| -> Option<String> {
        lines
            .iter()
            .filter_map(|l| pair(l))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| unquote(v).to_string())
    };
    // An empty value (`key:` and nothing after) is the same as missing.
    let get = |key: &str| get(key).filter(|v| !v.is_empty());

    let name = get("name").ok_or("it has no name")?;
    if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || name.starts_with('-')
    {
        return Err(format!(
            "name `{name}` must be lowercase letters, digits and hyphens"
        ));
    }
    let description = get("description").ok_or("it has no description")?;
    let model = get("model").ok_or("it has no model")?;
    alias(&model)?;
    let tools_present = lines
        .iter()
        .filter_map(|l| pair(l))
        .any(|(k, _)| k == "tools");
    if !tools_present {
        return Err("it has no tools list".into());
    }
    let tools_value = get("tools").unwrap_or_default();
    let tools = list(&tools_value);
    if tools.is_empty() {
        return Err(
            "tools: an empty list is ambiguous: omit the key for no limit, or name a tool".into(),
        );
    }
    if let Some(m) = get("seq-alt-model") {
        alias(&m).map_err(|e| format!("seq-alt-model: {e}"))?;
    }
    let effort = get("seq-effort");
    if let Some(e) = &effort {
        if !EFFORTS.contains(&e.as_str()) {
            return Err(format!(
                "unknown effort `{e}`; use one of {}",
                EFFORTS.join(", ")
            ));
        }
    }
    let budget_min = match get("seq-budget-min") {
        None => None,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if n > 0 => Some(n),
            _ => {
                return Err(format!(
                    "seq-budget-min `{v}` must be a whole number of minutes above 0"
                ))
            }
        },
    };
    let budget_usd = match get("seq-budget-usd") {
        None => None,
        Some(v) => match v.parse::<f64>() {
            Ok(n) if n > 0.0 && n.is_finite() => Some(n),
            _ => {
                return Err(format!(
                    "seq-budget-usd `{v}` must be a number of dollars above 0"
                ))
            }
        },
    };
    let approval = match get("seq-approval") {
        None => None,
        Some(v) => match v.as_str() {
            "ask" => Some(Mode::Ask),
            "edits" => Some(Mode::Edits),
            "auto" => Some(Mode::Auto),
            "skip" => Some(Mode::Skip),
            _ => {
                return Err(format!(
                    "seq-approval `{v}` must be ask, edits, auto or skip"
                ))
            }
        },
    };
    let max_agents = match get("seq-max-agents") {
        None => None,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if (1..=MAX_AGENTS).contains(&n) => Some(n),
            _ => {
                return Err(format!(
                    "seq-max-agents `{v}` must be a whole number from 1 to {MAX_AGENTS}"
                ))
            }
        },
    };
    let max_depth = match get("seq-max-depth") {
        None => None,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if (1..=MAX_DEPTH_KEY).contains(&n) => Some(n),
            _ => {
                return Err(format!(
                    "seq-max-depth `{v}` must be a whole number from 1 to {MAX_DEPTH_KEY}"
                ))
            }
        },
    };
    let reads = get("seq-reads").map(|v| list(&v)).unwrap_or_default();
    if reads.len() > MAX_READS {
        return Err(format!(
            "seq-reads lists {} files; at most {MAX_READS}, the rest belong in the dispatch prompt",
            reads.len()
        ));
    }
    if name.ends_with("-reviewer") {
        if let Some(t) = tools
            .iter()
            .find(|t| WRITE_TOOLS.iter().any(|w| w.eq_ignore_ascii_case(t)))
        {
            return Err(format!(
                "a persona reviewer is read-only; remove the {t} tool"
            ));
        }
    }
    let skills = get("seq-skills").map(|v| list(&v)).unwrap_or_default();
    if body.trim().is_empty() {
        return Err("it has no instructions after the front matter".into());
    }
    Ok(Profile {
        name,
        description,
        model,
        effort,
        tools,
        budget_min,
        budget_usd,
        reads,
        approval,
        max_agents,
        max_depth,
        skills,
        source,
        lines,
        close,
        body,
        crlf,
    })
}

fn same_text(a: &Profile, b: &Profile) -> bool {
    let lf = |p: &Profile| p.render().replace("\r\n", "\n");
    a.source == Source::BuiltIn && lf(a) == lf(b)
}

/// The twelve profiles Sequence ships, with no repo.
pub fn builtin() -> Profiles {
    let mut out = Profiles {
        profiles: vec![],
        problems: vec![],
    };
    for (name, text) in BUILTIN {
        match parse(text, Source::BuiltIn) {
            Ok(p) if p.name == name => out.profiles.push(p),
            Ok(p) => out.problems.push(Problem {
                file: format!("built-in/{name}.md"),
                message: format!("its name is `{}`, not `{name}`", p.name),
            }),
            Err(message) => out.problems.push(Problem {
                file: format!("built-in/{name}.md"),
                message,
            }),
        }
    }
    out
}

/// The effective profiles: the built-ins, with each `.md` file of `<repo>/.claude/agents` replacing the built-in of its name
/// (or added after them). A file that cannot be used is a problem and leaves the built-in in place.
pub fn load(repo: Option<&Path>) -> Profiles {
    let mut out = builtin();
    let Some(repo) = repo else {
        return out;
    };
    let dir = repo.join(REPO_DIR);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return out;
    };
    let mut files: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    let mut from_repo: Vec<String> = Vec::new();
    let mut known: Option<Vec<String>> = None;
    for f in files {
        let file = format!("{REPO_DIR}/{f}");
        let problem = |message: String| Problem {
            file: file.clone(),
            message,
        };
        let text = match read_capped(&dir.join(&f), MAX_FILE) {
            Capped::Bytes(b) => match String::from_utf8(b) {
                Ok(t) => t,
                Err(_) => {
                    out.problems.push(problem("it is not UTF-8 text".into()));
                    continue;
                }
            },
            Capped::TooLarge => {
                out.problems.push(problem(format!(
                    "it is not a regular file under {} KiB",
                    MAX_FILE / 1024
                )));
                continue;
            }
            Capped::Missing => {
                out.problems.push(problem("it could not be read".into()));
                continue;
            }
        };
        let parsed = parse(&text, Source::Repo).and_then(|p| {
            if p.skills.is_empty() || out.profiles.iter().any(|built| same_text(built, &p)) {
                return Ok(p);
            }
            let known = known.get_or_insert_with(|| {
                crate::skills::list_with_builtins(Some(repo), crate::skills::home_dir().as_deref())
                    .into_iter()
                    .flat_map(|s| [s.name, s.dir])
                    .collect()
            });
            match p.skills.iter().find(|n| !known.contains(n)) {
                Some(n) => Err(format!("seq-skills: unknown skill {n}")),
                None => Ok(p),
            }
        });
        match parsed {
            Err(m) => out.problems.push(problem(m)),
            Ok(p) if from_repo.contains(&p.name) => out.problems.push(problem(format!(
                "name `{}` is already used by another file",
                p.name
            ))),
            Ok(p) => {
                from_repo.push(p.name.clone());
                match out.profiles.iter().position(|x| x.name == p.name) {
                    // A copy of the shipped file (this repo carries them) is not an override.
                    Some(i) if same_text(&out.profiles[i], &p) => {}
                    Some(i) => out.profiles[i] = p,
                    None => out.profiles.push(p),
                }
            }
        }
    }
    out
}

pub fn resolve_profile(project: &Path, name: &str) -> Result<Profile, String> {
    if name.is_empty() {
        return Err("profile name is empty".into());
    }
    let dir = project.join(REPO_DIR);
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            let mut count = 0;
            for entry in entries {
                let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
                if entry.file_name().to_string_lossy().ends_with(".md") {
                    count += 1;
                    if count > MAX_FILES {
                        return Err(format!(
                            "{}: more than {MAX_FILES} .md entries",
                            dir.display()
                        ));
                    }
                }
            }
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && matches!(std::fs::symlink_metadata(&dir), Err(ref missing) if missing.kind() == std::io::ErrorKind::NotFound) =>
            {}
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    }
    let loaded = load(Some(project));
    if let Some(problem) = loaded.problems.first() {
        return Err(format!("{}: {}", problem.file, problem.message));
    }
    loaded
        .profiles
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("unknown profile `{name}`"))
}
