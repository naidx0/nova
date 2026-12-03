//! Auto: which agent, model and effort answer a turn when the person picked Auto.
//!
//! Two modes. **Saves usage** (the recommended default) sends small jobs to a small model and steps up only for bigger
//! ones, and never names an Opus or an Astra model; **Smart** treats everything as complex and picks the
//! strongest model that fits the job (Opus 5.5 high and extra, GPT-6 Astra for images and 3D). A turn is first sorted
//! into a task class ([`classify`]: the agent's role, then words in the request), then the class's row of the table is
//! read for the mode ([`route`]): the first candidate whose agent is connected answers. The person can change any cell
//! (Settings, Agents); [`AgentSettings`] keeps only what they changed, over [`default_table`].
//!
//! Pure functions, no I/O except [`load`] and [`save`]. The browser build has a twin (`app/ui/src/router.ts`); both
//! test suites run the cases in `tests/fixtures/router-cases.json`, so the two cannot drift.

use crate::approval::Mode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum AutoMode {
    /// Small jobs go to fast models; big ones step up only when needed.
    #[default]
    Saves,
    /// Always the strongest model that fits the job.
    Smart,
}

impl AutoMode {
    pub fn label(self) -> &'static str {
        match self {
            AutoMode::Saves => "Saves usage",
            AutoMode::Smart => "Smart",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskClass {
    /// A small written task: a rename, a typo, a summary.
    Basic,
    /// A small inventive task: names, ideas, a tagline.
    Inventive,
    Coding,
    Complex,
    Architecture,
    Design,
    Review,
    Research,
    Image,
    #[serde(rename = "3d")]
    ThreeD,
}

/// Every class, in the order Settings lists them.
pub const CLASSES: [TaskClass; 10] = [
    TaskClass::Basic,
    TaskClass::Inventive,
    TaskClass::Coding,
    TaskClass::Complex,
    TaskClass::Architecture,
    TaskClass::Design,
    TaskClass::Review,
    TaskClass::Research,
    TaskClass::Image,
    TaskClass::ThreeD,
];

impl TaskClass {
    /// How the thread header says why ("Saves usage: small task").
    pub fn label(self) -> &'static str {
        match self {
            TaskClass::Basic => "small task",
            TaskClass::Inventive => "small inventive task",
            TaskClass::Coding => "coding",
            TaskClass::Complex => "complex task",
            TaskClass::Architecture => "architecture",
            TaskClass::Design => "design",
            TaskClass::Review => "review",
            TaskClass::Research => "research",
            TaskClass::Image => "image",
            TaskClass::ThreeD => "3D",
        }
    }
}

/// One candidate: an agent, the model passed to its CLI, and the effort (none for agents without effort levels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub effort: Option<String>,
}

fn t(provider: &str, model: &str, effort: Option<&str>) -> Target {
    Target {
        provider: provider.into(),
        model: model.into(),
        effort: effort.map(Into::into),
    }
}

/// Mode, then class, then the candidates in order.
pub type Table = BTreeMap<AutoMode, BTreeMap<TaskClass, Vec<Target>>>;

/// The shipped table. Claude's aliases (`haiku`, `sonnet`, `opus`) follow the CLI's newest model of each family, so the
/// table does not go stale when a model ships. Saves usage names no Opus and no Astra model: small written
/// tasks Haiku, small inventive tasks Luna, design and review Sonnet, research Luna (fast search, token efficient), coding
/// Sonnet or Luna; the bigger kinds of work step up to Sonnet high or GPT-6.1 Sol, never further.
pub fn default_table() -> Table {
    use TaskClass::*;
    let opus = |e: &str| t("claude", "opus", Some(e));
    let sonnet = |e: &str| t("claude", "sonnet", Some(e));
    let luna = |e: &str| t("codex", "gpt-6-luna", Some(e));
    let sol = |e: &str| t("codex", "gpt-6.1-sol", Some(e));
    let pro = || t("gemini", "gemini-3-pro", None);
    let flash = || t("gemini", "gemini-3-flash", None);
    let saves: BTreeMap<TaskClass, Vec<Target>> = [
        (
            Basic,
            vec![t("claude", "haiku", Some("low")), luna("low"), flash()],
        ),
        (
            Inventive,
            vec![
                luna("medium"),
                t("claude", "haiku", Some("medium")),
                flash(),
            ],
        ),
        (Coding, vec![sonnet("medium"), luna("medium"), pro()]),
        (Complex, vec![sonnet("high"), sol("medium"), pro()]),
        (Architecture, vec![sonnet("high"), sol("high")]),
        (Design, vec![sonnet("medium"), sol("medium"), pro()]),
        (
            Review,
            vec![sonnet("medium"), t("codex", "gpt-6-sol", Some("medium"))],
        ),
        (Research, vec![luna("medium"), sonnet("medium"), flash()]),
        (Image, vec![pro(), sol("low")]),
        (ThreeD, vec![sonnet("high"), sol("medium")]),
    ]
    .into_iter()
    .collect();
    let strongest = || vec![opus("high"), sol("high"), pro()];
    let smart: BTreeMap<TaskClass, Vec<Target>> = [
        (Basic, strongest()),
        (Inventive, strongest()),
        (Coding, strongest()),
        (Complex, strongest()),
        (Architecture, vec![opus("xhigh"), sol("xhigh")]),
        (Design, vec![opus("xhigh"), sol("xhigh")]),
        (Review, strongest()),
        (Research, strongest()),
        (Image, vec![t("codex", "gpt-6-astra", Some("high")), pro()]),
        (
            ThreeD,
            vec![t("codex", "gpt-6-astra", Some("high")), opus("xhigh")],
        ),
    ]
    .into_iter()
    .collect();
    [(AutoMode::Saves, saves), (AutoMode::Smart, smart)]
        .into_iter()
        .collect()
}

/// Lowercase words: runs of ASCII letters and digits ("three.js" is "three", "js").
fn words(s: &str) -> Vec<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// Any phrase (space separated words) appears as consecutive words.
fn has(ws: &[String], phrases: &[&str]) -> bool {
    phrases.iter().any(|p| {
        let need: Vec<&str> = p.split(' ').collect();
        ws.windows(need.len())
            .any(|w| w.iter().zip(&need).all(|(a, b)| a == b))
    })
}

const THREE_D: &[&str] = &[
    "3d", "three js", "threejs", "webgl", "webgpu", "blender", "glsl", "shader", "shaders", "mesh",
    "unity", "unreal", "gltf",
];
const IMAGE: &[&str] = &[
    "generate an image",
    "make an image",
    "create an image",
    "image of",
    "draw",
    "illustration",
    "illustrate",
    "picture",
    "photo",
    "logo",
    "icon set",
    "hero image",
];
const ARCHITECTURE: &[&str] = &[
    "architecture",
    "architect",
    "system design",
    "design doc",
    "data model",
    "schema design",
    "rfc",
    "migration plan",
    "technical plan",
    "high level design",
];
const DESIGN: &[&str] = &[
    "ui",
    "ux",
    "mockup",
    "mock up",
    "wireframe",
    "figma",
    "redesign",
    "visual design",
    "design system",
    "landing page",
    "typography",
    "color palette",
    "colour palette",
];
const REVIEW: &[&str] = &["review", "audit", "critique", "proofread"];
const RESEARCH: &[&str] = &[
    "research",
    "investigate",
    "compare",
    "comparison",
    "find out",
    "survey",
    "look up",
    "what are the options",
    "pros and cons",
    "sources",
];
const COMPLEX: &[&str] = &[
    "refactor",
    "debug",
    "race condition",
    "performance",
    "optimize",
    "optimise",
    "migrate",
    "migration",
    "rewrite",
    "security",
    "concurrency",
    "deadlock",
    "memory leak",
    "end to end",
    "from scratch",
    "across the codebase",
];
/// Asking for ideas: a small one is its own kind of work (Luna in Saves usage), a long one is complex. A request with a small
/// edit's words ("fix the typo in the name") stays a written task: those are read first.
const INVENTIVE: &[&str] = &[
    "brainstorm",
    "idea",
    "ideas",
    "names",
    "naming",
    "suggest",
    "suggestions",
    "tagline",
    "slogan",
    "come up with",
    "invent",
    "creative",
    "short story",
    "poem",
    "joke",
    "headline",
];
const BASIC: &[&str] = &[
    "rename",
    "typo",
    "format",
    "reformat",
    "lint",
    "comment",
    "explain",
    "what is",
    "what does",
    "summarize",
    "summarise",
    "translate",
    "bump",
    "spelling",
    "wording",
];
const CODE: &[&str] = &[
    "function",
    "test",
    "tests",
    "bug",
    "error",
    "component",
    "api",
    "endpoint",
    "class",
    "method",
    "parse",
    "parser",
    "parses",
    "script",
    "build",
    "compile",
    "feature",
    "config",
];
/// A request longer than this is complex whatever it says; a small task is at most `SHORT` characters.
const LONG: usize = 600;
const SHORT: usize = 160;

/// The task class of a request. A role that names a kind of work (review, research, design, image) decides; otherwise
/// the request's words do, strongest first, and a long request is complex; a short request for ideas is inventive.
pub fn classify(prompt: &str, role: Option<&str>) -> TaskClass {
    let role = role.and_then(crate::group::role_id);
    match role {
        Some("image") => return TaskClass::Image,
        Some("design") => return TaskClass::Design,
        Some("review") => return TaskClass::Review,
        Some("research") => return TaskClass::Research,
        _ => {}
    }
    let ws = words(prompt);
    let len = prompt.trim().chars().count();
    if has(&ws, THREE_D) {
        TaskClass::ThreeD
    } else if has(&ws, IMAGE) {
        TaskClass::Image
    } else if has(&ws, ARCHITECTURE) {
        TaskClass::Architecture
    } else if has(&ws, DESIGN) {
        TaskClass::Design
    } else if has(&ws, REVIEW) {
        TaskClass::Review
    } else if has(&ws, RESEARCH) {
        TaskClass::Research
    } else if has(&ws, COMPLEX) || len > LONG {
        TaskClass::Complex
    } else if has(&ws, BASIC) && len <= SHORT {
        TaskClass::Basic
    } else if has(&ws, INVENTIVE) && len <= SHORT {
        TaskClass::Inventive
    } else if role == Some("coding") || has(&ws, CODE) {
        TaskClass::Coding
    } else if len <= SHORT {
        TaskClass::Basic
    } else {
        TaskClass::Complex
    }
}

/// What Auto picked, and why. `model` and `effort` are none when no candidate's agent is connected and Auto falls back to
/// the first connected agent with its CLI's own default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub mode: AutoMode,
    pub class: TaskClass,
    pub provider: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// "Saves usage: small task".
    pub why: String,
    /// The pick is not the row's first choice (its agent is not connected).
    pub fallback: bool,
}

/// The first candidate of `class`'s row whose agent is in `available` (connected agents, in the app's order). None when
/// nothing is connected.
pub fn route(mode: AutoMode, table: &Table, class: TaskClass, available: &[&str]) -> Option<Route> {
    let first = *available.first()?;
    let why = format!("{}: {}", mode.label(), class.label());
    let row = table.get(&mode).and_then(|m| m.get(&class));
    let hit = row
        .into_iter()
        .flatten()
        .enumerate()
        .find(|(_, c)| available.contains(&c.provider.as_str()));
    Some(match hit {
        Some((i, c)) => Route {
            mode,
            class,
            provider: c.provider.clone(),
            model: Some(c.model.clone()),
            effort: c.effort.clone(),
            why,
            fallback: i > 0,
        },
        None => Route {
            mode,
            class,
            provider: first.to_string(),
            model: None,
            effort: None,
            why,
            fallback: true,
        },
    })
}

/// The agents a cell may name.
pub const PROVIDERS: [&str; 7] = [
    "claude", "codex", "gemini", "grok", "cursor", "opencode", "pi",
];

/// The person's agent settings (Settings, Agents and onboarding): the permission mode new chats start with, how Auto
/// chooses, and the cells of the table they changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// Full access until the person saves another mode, the same mode Settings and new Pilots start on; a saved mode,
    /// Auto included, is kept. Ask is not offered in the app any more but stays valid (an older file, or a stricter
    /// setting written by hand).
    #[serde(default = "starting_mode")]
    pub permission: Mode,
    #[serde(default)]
    pub auto_mode: AutoMode,
    /// Changed cells only: a cell names the candidate tried first; the default row's others follow it.
    #[serde(default)]
    pub table: BTreeMap<AutoMode, BTreeMap<TaskClass, Target>>,
    /// Minutes a finished sub-agent thread may sit idle before it archives itself; 0 turns it off.
    #[serde(default = "default_archive_idle")]
    pub archive_idle_minutes: u32,
    /// Interface settings kept per user with these (`ui.rail_width`). Absent in a `set`: the saved ones stay
    /// ([`AgentSettings::keep_ui`]), so a client that does not know them never wipes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<UiSettings>,
    /// Continue a thread in the vendor's own session when its agent, account and folder are unchanged and no warm
    /// session is kept (on unless `false`; an internal escape hatch, not a setting the app shows).
    /// Absent in a `set`: the saved choice stays, like `ui`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_resume: Option<bool>,
    /// The `CLAUDE_CODE_ENTRYPOINT` name for Claude runs: absent means the product name, an empty string means off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_entrypoint_label: Option<String>,
}

/// The rail (sidebar) width bounds in px, the same as `app/ui/src/rail.ts`.
pub const RAIL_MIN: u32 = 200;
pub const RAIL_MAX: u32 = 420;
pub const RAIL_DEFAULT: u32 = 268;

/// Per-user interface settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSettings {
    /// The rail width in px, clamped to [`RAIL_MIN`]..=[`RAIL_MAX`] and rounded; `None` (or a value that is not a number):
    /// the default width.
    #[serde(default, deserialize_with = "rail_width_de")]
    pub rail_width: Option<u32>,
}

/// Clamp a wanted rail width to the bounds; `None` for a value that is not a finite number.
pub fn clamp_rail_width(want: f64) -> Option<u32> {
    want.is_finite()
        .then(|| want.round().clamp(RAIL_MIN as f64, RAIL_MAX as f64) as u32)
}

/// Lenient on purpose: a bad width must not reset every other setting (an unreadable file is the defaults).
fn rail_width_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::Number(n) => n.as_f64().and_then(clamp_rail_width),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok().and_then(clamp_rail_width),
        _ => None,
    })
}

/// The default of [`AgentSettings::archive_idle_minutes`].
/// Changed contract (wave 16: finished sub-agents stay about half a day, some 12 hours): 720, was 20.
pub const DEFAULT_ARCHIVE_IDLE_MINUTES: u32 = 720;

fn default_archive_idle() -> u32 {
    DEFAULT_ARCHIVE_IDLE_MINUTES
}

fn starting_mode() -> Mode {
    AgentSettings::default().permission
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            permission: Mode::Skip,
            auto_mode: AutoMode::Saves,
            table: BTreeMap::new(),
            archive_idle_minutes: DEFAULT_ARCHIVE_IDLE_MINUTES,
            ui: None,
            native_resume: None,
            claude_entrypoint_label: None,
        }
    }
}

fn valid_effort(e: &str) -> bool {
    (1..=16).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_lowercase())
}

impl AgentSettings {
    /// A cell that names an unknown agent, an unsafe model id or an odd effort is refused with a sentence.
    pub fn validate(&self) -> Result<(), String> {
        if self
            .claude_entrypoint_label
            .as_deref()
            .is_some_and(|label| {
                [
                    "claude-vscode",
                    "claude-desktop",
                    "cli",
                    "sdk-cli",
                    "sdk-ts",
                ]
                .iter()
                .any(|blocked| label.trim().eq_ignore_ascii_case(blocked))
            })
        {
            return Err("That label names another Claude client".into());
        }
        for (mode, cells) in &self.table {
            for (class, c) in cells {
                let at = format!("{} {}", mode.label(), class.label());
                if !PROVIDERS.contains(&c.provider.as_str()) {
                    return Err(format!(
                        "{at}: {} is not an agent {} knows",
                        c.provider,
                        crate::brand::PRODUCT
                    ));
                }
                if !crate::providers::safe_model_id(&c.model) {
                    return Err(format!("{at}: {:?} is not a model name", c.model));
                }
                if let Some(e) = &c.effort {
                    if !valid_effort(e) {
                        return Err(format!("{at}: {e:?} is not an effort level"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Keep the saved interface settings when these carry none (a `set` from a client that does not send `ui`).
    pub fn keep_ui(mut self, saved: &AgentSettings) -> Self {
        if self.ui.is_none() {
            self.ui = saved.ui.clone();
        }
        if self.native_resume.is_none() {
            self.native_resume = saved.native_resume;
        }
        if self.claude_entrypoint_label.is_none() {
            self.claude_entrypoint_label = saved.claude_entrypoint_label.clone();
        }
        self
    }

    /// The entrypoint name a Claude run is given: the product name unless switched off (an empty label) or customised.
    pub fn claude_entrypoint(&self) -> Option<&str> {
        match self.claude_entrypoint_label.as_deref() {
            None => Some(crate::brand::PRODUCT),
            Some(label) if label.trim().is_empty() => None,
            Some(label) => Some(label),
        }
    }

    /// Whether a thread continues in the vendor's own session (on unless turned off).
    pub fn native_resume_on(&self) -> bool {
        self.native_resume != Some(false)
    }

    /// The rail width to draw: the saved one, else [`RAIL_DEFAULT`].
    pub fn rail_width(&self) -> u32 {
        self.ui
            .as_ref()
            .and_then(|u| u.rail_width)
            .unwrap_or(RAIL_DEFAULT)
    }

    /// The default table with the person's cells first in their rows.
    pub fn effective_table(&self) -> Table {
        let mut table = default_table();
        for (mode, cells) in &self.table {
            let rows = table.entry(*mode).or_default();
            for (class, c) in cells {
                let row = rows.entry(*class).or_default();
                row.retain(|x| x.provider != c.provider);
                row.insert(0, c.clone());
            }
        }
        table
    }

    /// Classify and route a turn with these settings.
    pub fn decide(&self, prompt: &str, role: Option<&str>, available: &[&str]) -> Option<Route> {
        route(
            self.auto_mode,
            &self.effective_table(),
            classify(prompt, role),
            available,
        )
    }
}

/// The settings file in the app's data folder. No file is the defaults: the person never chose, so Full access. A file
/// that is there but unreadable or invalid resets its settings, never a crash, and never widens access: it keeps the
/// mode it saved when that still reads, else Ask. This is the one place "never chose" and "could not read" part.
pub fn load(path: &Path) -> AgentSettings {
    if never_chose(path) {
        return AgentSettings::default();
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return unreadable(None);
    };
    // Straight from the text, never through a map that keeps the last of a key given twice.
    match serde_json::from_str::<AgentSettings>(&text) {
        Ok(s) if s.validate().is_ok() => s,
        _ => unreadable(Some(&text)),
    }
}

/// Whether the person never chose: nothing at all is at `path` (not even a link that leads nowhere). The one place
/// that says so; anything there that cannot be read is a choice nobody can read, and asks.
fn never_chose(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The mode the person saved, as [`load`] reads it; none only when they never chose.
pub fn saved_mode(path: &Path) -> Option<Mode> {
    (!never_chose(path)).then(|| load(path).permission)
}

/// The defaults for a file that could not be read back, on the mode it saved when that field still reads, else Ask.
fn unreadable(text: Option<&str>) -> AgentSettings {
    // A derived struct refuses a field given twice: a file that says two modes has not readably said one.
    #[derive(Deserialize)]
    struct Saved {
        permission: Mode,
    }
    let saved = text
        .and_then(|t| serde_json::from_str::<Saved>(t).ok())
        .map(|s| s.permission);
    AgentSettings {
        permission: saved.unwrap_or(Mode::Ask),
        ..Default::default()
    }
}

/// Write the settings next to the file and rename over it, so a crash never leaves half a file.
pub fn save(path: &Path, s: &AgentSettings) -> Result<(), String> {
    s.validate()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = crate::json_to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    /// Changed contract (one starting mode): a profile with no agent settings file, or one that never saved a mode, starts
    /// on Full access, the mode Settings and new Pilots start on; a mode a person saved earlier, Auto included, is kept.
    #[test]
    fn a_profile_that_never_chose_starts_on_full_access_and_a_saved_mode_is_kept() {
        let _dir = tempfile::Builder::new()
            .prefix("seq-router-start-")
            .tempdir()
            .unwrap();
        let path = _dir.path().join("agent-settings.json");
        assert_eq!(load(&path).permission, Mode::Skip, "no file");
        assert_eq!(AgentSettings::default().permission, Mode::Skip);
        std::fs::write(&path, r#"{"auto_mode":"saves"}"#).unwrap();
        assert_eq!(
            load(&path).permission,
            Mode::Skip,
            "a file that never saved a mode"
        );
        for (word, kept) in [
            ("auto", Mode::Auto),
            ("edits", Mode::Edits),
            ("ask", Mode::Ask),
            ("skip", Mode::Skip),
        ] {
            std::fs::write(&path, format!(r#"{{"permission":"{word}"}}"#)).unwrap();
            assert_eq!(load(&path).permission, kept, "{word} is kept");
            let s = load(&path);
            save(&path, &s).unwrap();
            assert_eq!(
                load(&path).permission,
                kept,
                "{word} is kept through a save"
            );
        }
    }

    use super::*;
    use serde_json::Value;

    fn cases() -> Vec<Value> {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/router-cases.json");
        let v: Value = crate::json_from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        v["cases"].as_array().unwrap().clone()
    }

    #[test]
    fn the_shared_cases_route_as_written() {
        let table = default_table();
        let all = cases();
        assert!(all.len() >= 20, "the case file is read");
        for c in &all {
            let prompt = c["prompt"].as_str().unwrap();
            let role = c["role"].as_str();
            let mode: AutoMode = serde_json::from_value(c["mode"].clone()).unwrap();
            let avail: Vec<&str> = c["available"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap())
                .collect();
            let got = route(mode, &table, classify(prompt, role), &avail);
            let want = &c["expect"];
            if want.is_null() {
                assert_eq!(got, None, "{prompt}");
                continue;
            }
            let got = got.unwrap_or_else(|| panic!("no route for {prompt}"));
            assert_eq!(
                serde_json::to_value(got.class).unwrap(),
                want["class"],
                "class of {prompt:?}"
            );
            assert_eq!(
                got.provider,
                want["provider"].as_str().unwrap(),
                "{prompt:?}"
            );
            assert_eq!(got.model.as_deref(), want["model"].as_str(), "{prompt:?}");
            assert_eq!(got.effort.as_deref(), want["effort"].as_str(), "{prompt:?}");
            assert_eq!(
                got.fallback,
                want["fallback"].as_bool().unwrap(),
                "{prompt:?}"
            );
        }
    }

    #[test]
    fn every_class_has_a_row_in_both_modes_and_every_cell_is_valid() {
        let table = default_table();
        for mode in [AutoMode::Saves, AutoMode::Smart] {
            for class in CLASSES {
                let row = &table[&mode][&class];
                assert!(!row.is_empty(), "{mode:?} {class:?}");
                for c in row {
                    assert!(PROVIDERS.contains(&c.provider.as_str()));
                    assert!(crate::providers::safe_model_id(&c.model));
                }
            }
        }
        // Saves usage is cheaper than Smart for a small task: a different first pick.
        assert_ne!(
            table[&AutoMode::Saves][&TaskClass::Basic][0],
            table[&AutoMode::Smart][&TaskClass::Basic][0]
        );
    }

    /// Opus (by alias or full id, and the Opus-backed `default` and `opusplan` aliases) or an Astra model.
    fn heavy(t: &Target) -> bool {
        let m = t.model.to_ascii_lowercase();
        m.contains("opus") || m.contains("astra") || (t.provider == "claude" && m == "default")
    }

    #[test]
    fn saves_usage_names_no_opus_and_no_astra_and_smart_keeps_them() {
        // Saves usage contains no Opus and no Astra model; Smart keeps Opus 5.5 high and extra and
        // GPT-6 Astra as designed.
        let table = default_table();
        let saves = &table[&AutoMode::Saves];
        // Positive control: the check finds the heavy models Smart is made of.
        let smart: Vec<&Target> = table[&AutoMode::Smart].values().flatten().collect();
        assert!(
            smart.iter().any(|t| heavy(t)),
            "the check sees Opus and Astra"
        );
        for (class, row) in saves {
            for t in row {
                assert!(!heavy(t), "Saves usage {class:?} names {}", t.model);
            }
        }
        let has = |model: &str, effort: &str| {
            smart
                .iter()
                .any(|t| t.model == model && t.effort.as_deref() == Some(effort))
        };
        assert!(
            has("opus", "high") && has("opus", "xhigh"),
            "Smart keeps Opus 5.5 high and extra"
        );
        assert!(
            smart.iter().any(|t| t.model == "gpt-6-astra"),
            "Smart keeps GPT-6 Astra"
        );
    }

    #[test]
    fn saves_usage_starts_each_kind_of_work_on_the_owners_model() {
        use TaskClass::*;
        let table = default_table();
        let first = |c: TaskClass| table[&AutoMode::Saves][&c][0].model.clone();
        assert_eq!(first(Basic), "haiku", "small written tasks");
        assert_eq!(first(Inventive), "gpt-6-luna", "small inventive tasks");
        assert_eq!(first(Design), "sonnet");
        assert_eq!(first(Review), "sonnet");
        assert_eq!(
            first(Research),
            "gpt-6-luna",
            "fast search, token efficient"
        );
        let coding: Vec<&str> = table[&AutoMode::Saves][&Coding]
            .iter()
            .map(|t| t.model.as_str())
            .collect();
        assert_eq!(
            &coding[..2],
            ["sonnet", "gpt-6-luna"],
            "coding: Sonnet or Luna"
        );
        // Every class has a row in Settings' order, the new one included.
        assert_eq!(CLASSES.len(), 10);
        assert!(CLASSES.contains(&Inventive));
        assert_eq!(
            serde_json::to_value(Inventive).unwrap(),
            "inventive",
            "the wire name the twin and the settings file use"
        );
    }

    #[test]
    fn small_requests_for_ideas_are_inventive_and_small_edits_stay_written() {
        assert_eq!(
            classify("Suggest three names for the new sync feature", None),
            TaskClass::Inventive
        );
        assert_eq!(classify("brainstorm a tagline", None), TaskClass::Inventive);
        // Negative controls: a rename is a written task ("rename" is not "name"), a long request for ideas is complex.
        assert_eq!(classify("Rename the Button prop", None), TaskClass::Basic);
        assert_eq!(
            classify("fix the typo in the function names", None),
            TaskClass::Basic
        );
        assert_eq!(
            classify(&"come up with ideas for this. ".repeat(30), None),
            TaskClass::Complex
        );
    }

    #[test]
    fn a_changed_cell_is_tried_first_and_the_defaults_follow_it() {
        let mut s = AgentSettings::default();
        s.table
            .entry(AutoMode::Saves)
            .or_default()
            .insert(TaskClass::Basic, t("codex", "gpt-6-luna", Some("medium")));
        let row = &s.effective_table()[&AutoMode::Saves][&TaskClass::Basic];
        assert_eq!(row[0], t("codex", "gpt-6-luna", Some("medium")));
        assert_eq!(
            row.iter().filter(|x| x.provider == "codex").count(),
            1,
            "the default codex cell is replaced"
        );
        assert_eq!(row[1].provider, "claude", "the other defaults follow");
        let r = s
            .decide("rename the prop", None, &["claude", "codex"])
            .unwrap();
        assert_eq!(
            (r.provider.as_str(), r.model.as_deref(), r.fallback),
            ("codex", Some("gpt-6-luna"), false)
        );
        assert_eq!(r.why, "Saves usage: small task");
        // Smart is untouched.
        assert_eq!(
            s.effective_table()[&AutoMode::Smart],
            default_table()[&AutoMode::Smart]
        );
    }

    #[test]
    /// Changed contract (one starting mode): the settings start on Full access (was Auto), the mode Settings and new
    /// Pilots start on; `a_profile_that_never_chose_starts_on_full_access_and_a_saved_mode_is_kept` has the rest.
    fn settings_default_to_full_access_and_saves_usage_and_refuse_bad_cells() {
        let s = AgentSettings::default();
        assert_eq!((s.permission, s.auto_mode), (Mode::Skip, AutoMode::Saves));
        // An empty file body still reads as the defaults (every field has one).
        assert_eq!(crate::json_from_str::<AgentSettings>("{}").unwrap(), s);
        let wire = serde_json::to_value(&s).unwrap();
        assert_eq!(wire["permission"], "skip");
        assert_eq!(wire["auto_mode"], "saves");
        for (provider, model, effort) in [
            ("nope", "opus", None),
            ("claude", "-rf", None),
            ("claude", "opus", Some("High")),
        ] {
            let mut bad = AgentSettings::default();
            bad.table
                .entry(AutoMode::Smart)
                .or_default()
                .insert(TaskClass::Coding, t(provider, model, effort));
            assert!(bad.validate().is_err(), "{provider} {model} {effort:?}");
        }
        let mut good = AgentSettings::default();
        good.table
            .entry(AutoMode::Smart)
            .or_default()
            .insert(TaskClass::ThreeD, t("codex", "gpt-6-astra", Some("max")));
        assert!(good.validate().is_ok());
    }

    #[test]
    fn claude_entrypoint_label_defaults_off_and_round_trips() {
        let s: AgentSettings = crate::json_from_str("{}").unwrap();
        assert_eq!(s.claude_entrypoint_label, None);
        assert_eq!(
            serde_json::to_value(&s)
                .unwrap()
                .get("claude_entrypoint_label"),
            None
        );
        let _dir = tempfile::Builder::new()
            .prefix("seq-router-label-")
            .tempdir()
            .unwrap();
        let dir = _dir.path().to_path_buf();
        let path = dir.join("agent-settings.json");
        save(&path, &s).unwrap();
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("claude_entrypoint_label"));
        let value = "Sequence Nova";
        let s = AgentSettings {
            claude_entrypoint_label: Some(value.into()),
            ..Default::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path).claude_entrypoint_label.as_deref(), Some(value));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claude_runs_as_sequence_nova_unless_switched_off() {
        let legacy: AgentSettings = crate::json_from_str(r#"{"permission":"auto"}"#).unwrap();
        assert_eq!(legacy.claude_entrypoint(), Some("Sequence Nova"));
        assert_eq!(
            AgentSettings::default().claude_entrypoint(),
            Some("Sequence Nova")
        );
        assert!(AgentSettings::default().validate().is_ok());
        let off = AgentSettings {
            claude_entrypoint_label: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(off.claude_entrypoint(), None);
        assert!(off.validate().is_ok());
        let _dir = tempfile::Builder::new()
            .prefix("seq-router-nova-")
            .tempdir()
            .unwrap();
        let dir = _dir.path().to_path_buf();
        let path = dir.join("agent-settings.json");
        save(&path, &off).unwrap();
        assert_eq!(load(&path).claude_entrypoint(), None);
        let kept = AgentSettings::default().keep_ui(&off);
        assert_eq!(kept.claude_entrypoint(), None);
        let custom = AgentSettings {
            claude_entrypoint_label: Some("My Tool".into()),
            ..Default::default()
        };
        assert_eq!(custom.claude_entrypoint(), Some("My Tool"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_round_trips_and_a_broken_file_never_widens_access() {
        let _dir = tempfile::Builder::new()
            .prefix(&format!("seq-router-{}-", line!()))
            .tempdir()
            .unwrap();
        let dir = _dir.path().to_path_buf();
        let path = dir.join("agent-settings.json");
        assert_eq!(load(&path), AgentSettings::default(), "missing file");
        let mut s = AgentSettings {
            permission: Mode::Skip,
            auto_mode: AutoMode::Smart,
            ..Default::default()
        };
        s.table
            .entry(AutoMode::Smart)
            .or_default()
            .insert(TaskClass::Design, t("claude", "opus", Some("max")));
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        // Wave 61: a file from before the idle-archive setting reads as the default, and a set value survives a save.
        assert_eq!(s.archive_idle_minutes, 720);
        std::fs::write(&path, r#"{"permission":"skip"}"#).unwrap();
        assert_eq!(load(&path).archive_idle_minutes, 720);
        let off = AgentSettings {
            archive_idle_minutes: 0,
            ..Default::default()
        };
        save(&path, &off).unwrap();
        assert_eq!(load(&path).archive_idle_minutes, 0);
        // Changed contract (one default, Full access): a file that is there but cannot be read back is not "never
        // chose". Its settings reset, and its access is never wider than the mode it saved, or Ask when that is gone too.
        std::fs::write(&path, "{ not json").unwrap();
        let broken = load(&path);
        assert_eq!(broken.permission, Mode::Ask, "a broken file asks");
        assert_eq!(
            broken,
            AgentSettings {
                permission: Mode::Ask,
                ..Default::default()
            },
            "a broken file resets the rest"
        );
        let bad_cell = r#""table":{"smart":{"design":{"provider":"x","model":"m"}}}"#;
        for (saved, kept) in [
            ("ask", Mode::Ask),
            ("auto", Mode::Auto),
            ("skip", Mode::Skip),
        ] {
            std::fs::write(&path, format!(r#"{{"permission":"{saved}",{bad_cell}}}"#)).unwrap();
            let read = load(&path);
            assert_eq!(
                read.permission, kept,
                "an invalid cell beside {saved} keeps it"
            );
            assert_eq!(
                read.table,
                AgentSettings::default().table,
                "the invalid cell resets"
            );
        }
        std::fs::write(&path, format!(r#"{{"permission":"wide",{bad_cell}}}"#)).unwrap();
        assert_eq!(
            load(&path).permission,
            Mode::Ask,
            "a saved mode that cannot be read asks"
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(
            load(&path).permission,
            Mode::Ask,
            "a file that cannot be opened asks"
        );
        std::fs::remove_dir(&path).unwrap();
        // A file that says two things has not readably said one, whatever the order.
        for (first, then) in [("ask", "skip"), ("skip", "ask")] {
            std::fs::write(
                &path,
                format!(r#"{{"permission":"{first}","permission":"{then}",{bad_cell}}}"#),
            )
            .unwrap();
            assert_eq!(load(&path).permission, Mode::Ask, "{first} then {then}");
            std::fs::write(
                &path,
                format!(r#"{{"permission":"{first}","permission":"{then}"}}"#),
            )
            .unwrap();
            assert_eq!(
                load(&path).permission,
                Mode::Ask,
                "{first} then {then}, valid"
            );
        }
        // An entry that is there but cannot be read (a dangling symlink) is not "never chose".
        #[cfg(unix)]
        {
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(dir.join("gone.json"), &path).unwrap();
            assert_eq!(load(&path).permission, Mode::Ask, "a dangling symlink asks");
            assert_eq!(saved_mode(&path), Some(Mode::Ask));
            std::fs::remove_file(&path).unwrap();
            assert_eq!(saved_mode(&path), None, "control: no entry, never chose");
            std::fs::write(&path, r#"{"permission":"auto"}"#).unwrap();
            assert_eq!(saved_mode(&path), Some(Mode::Auto), "control: a saved Auto");
        }
        // Controls: no file, and a valid file that saved Full access.
        std::fs::write(&path, r#"{"permission":"skip"}"#).unwrap();
        assert_eq!(load(&path).permission, Mode::Skip, "a valid skip");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(load(&path), AgentSettings::default(), "no file");
        assert_eq!(load(&path).permission, Mode::Skip, "no file is Full access");
        let mut bad = s.clone();
        bad.table
            .entry(AutoMode::Saves)
            .or_default()
            .insert(TaskClass::Basic, t("claude", "a b", None));
        assert!(
            save(&path, &bad).is_err(),
            "save refuses what load would reset"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn roles_by_id_or_name_decide_the_kind_of_work() {
        assert_eq!(
            classify("anything", Some("image generation")),
            TaskClass::Image
        );
        assert_eq!(classify("anything", Some("Design")), TaskClass::Design);
        assert_eq!(
            classify("rename x", Some("auto")),
            TaskClass::Basic,
            "Auto is no role"
        );
        assert_eq!(
            classify("rename x", Some("lead")),
            TaskClass::Basic,
            "a lead is sorted by its request"
        );
        // Words, not substrings: "guide" is not "ui", "drawer" is not "draw".
        assert_eq!(classify("open the guide drawer", None), TaskClass::Basic);
        assert_eq!(classify("draw a fox", None), TaskClass::Image);
    }

    /// A thread past its warm session continues in the vendor's own session by default. The setting
    /// stays as an escape hatch: only an explicit `false` turns it off, and a `set` without it keeps the saved choice.
    #[test]
    fn native_resume_is_on_unless_turned_off() {
        assert!(AgentSettings::default().native_resume_on());
        let parsed: AgentSettings = crate::json_from_str("{}").unwrap();
        assert!(parsed.native_resume_on(), "a settings file without it");
        let off = AgentSettings {
            native_resume: Some(false),
            ..Default::default()
        };
        assert!(!off.native_resume_on());
        let on = AgentSettings {
            native_resume: Some(true),
            ..Default::default()
        };
        assert!(on.native_resume_on());
        assert!(!AgentSettings::default().keep_ui(&off).native_resume_on());
    }
}
