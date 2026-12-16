//! Pilots (the redesign's name for AI teammates, docs/redesign/GAPS.md 2.2): the profile fields the new screens edit,
//! pausing, and the defaults a new pilot starts with. Stored inside the teammate profile ([`Teammate::pilot`]), so an
//! older row reads with none of them and an older build keeps them.
use crate::approval::Mode;
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::{Store, Thread, ThreadStatus};
use crate::teammates::{validate, Draft, Teammate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MARK_FAMILIES: [&str; 8] = [
    "lines", "circle", "square", "hexagon", "triangle", "diamond", "pentagon", "octagon",
];
/// The words a Pilot may name in its own `ask_before`.
pub const ASK_BEFORE: [&str; 5] = ["email", "merge", "spend", "delete", "publish"];
/// The guardrails (Home, Control): the few actions that ask once the person turns them on, outside full autonomy, which
/// has none. All off by default (B15: Pilots are not limited by anything).
pub const GUARDRAIL_WORDS: [&str; 5] = ["email", "spend", "delete", "publish", "install"];
/// What every Pilot asks before outside full autonomy, beside its own [`ASK_BEFORE`] words: nothing (B15; the person
/// turns the guardrails on).
pub const ALWAYS_ASK_BEFORE: [&str; 0] = [];
/// The most bytes [`profile_block`] takes, without the memory and roster sections a turn adds
/// ([`pilot_brief`]): 4000-character instructions fit, cut first when they do not.
pub const PROFILE_BLOCK_MAX: usize = 4096;
/// The most characters a Pilot's `instructions` take (pilot-system-v2 3.1).
pub const MAX_INSTRUCTIONS_CHARS: usize = crate::pilot_prompt::MAX_PROMPT_INSTRUCTIONS_CHARS;

/// The line that tells a Pilot where it runs, so it answers about the work and not about itself.
pub(crate) const WHERE_YOU_ARE: &str = "You work in the chat's project folder: answer about the work, not yourself, then say what you did and what is left.";
pub const PERMISSIONS: [&str; 4] = ["act_then_tell", "ask_first", "read_only", "full_autonomy"];
const FIELDS: [&str; 13] = [
    "mark",
    "permission",
    "ask_before",
    "sandbox",
    "spend_cap_month_usd",
    "skills",
    "paused",
    "voice",
    "instructions",
    "done_when",
    "rules",
    "memory",
    "review",
];
const ASKS: [&str; 2] = ["decide_and_note", "ask_when_unclear"];
const MEMORY_READ: [&str; 3] = ["own", "workspace", "person_by_grant"];
const MEMORY_WRITE: [&str; 2] = ["unreviewed", "off"];
const DEFAULTS_KEY: &str = "pilots.defaults";
/// The key before the rename (Captain -> Pilot, Nov 16 2026): read when the new key is absent, never written, never deleted here.
pub(crate) const LEGACY_DEFAULTS_KEY: &str = "captains.defaults";

/// A pilot's drawn mark. Read as stored (a newer build's values never drop the row); checked when set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub family: String,
    pub lines: u32,
    pub angle: i32,
    #[serde(default)]
    pub seed: u32,
    /// The colour picked for it (a palette index), when the seed's own pair does not name it; absent on older rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<u32>,
    /// An OXYN geometric/ASCII preset the mark is drawn as (pilot-system-v2 4.1): a lowercase id of letters, digits and
    /// `-`, at most [`ASCII_PRESET_MAX`] characters; absent on older rows, which draw as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascii_preset: Option<String>,
    /// An `open-bot-avatar` body (addendum 1): a kit preset or a custom silhouette; absent on older rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<BotBody>,
}

/// The `open-bot-avatar` presets the GPUI kit offers (`nova_kit::marks::bot_avatar::BOT_AVATARS` ids, in order).
pub const BOT_PRESETS: [&str; 10] = [
    "orb", "block", "diamond", "hexagon", "octagon", "capsule", "pentagon", "prism", "chevron",
    "lozenge",
];
/// Presets no longer offered that a stored row may still hold; the kit still draws them (`burst` as the cog).
pub const BOT_PRESETS_RETIRED: [&str; 1] = ["burst"];
/// The moods a bot mark shows (`nova_kit::marks::bot_avatar::BotMood`, snake_case).
pub const BOT_MOODS: [&str; 4] = ["idle", "working", "needs_you", "offline"];
/// The most characters an [`Mark::ascii_preset`] id takes.
pub const ASCII_PRESET_MAX: usize = 32;
/// The most bytes a custom bot `body_path` takes.
pub const BOT_PATH_MAX: usize = 2048;

/// A Pilot's `open-bot-avatar` body on the 100x100 grid: either `preset` (one of [`BOT_PRESETS`]) or a custom
/// `body_path` (SVG path commands M, L, C, Q, Z in absolute coordinates, what the kit draws) with exactly two `eyes` `[x, y, r]`. The
/// stored `mood` is the resting one ([`BOT_MOODS`]); the app draws the live one from the Pilot's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eyes: Vec<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mood: Option<String>,
}

/// Why a bot body cannot be stored, or `None`: a known preset alone, or a custom path whose every coordinate and both
/// eyes stay on the 100x100 grid. Fail closed: a path command this check does not know refuses.
fn bot_problem(b: &BotBody) -> Option<&'static str> {
    if b.mood.as_deref().is_some_and(|m| !BOT_MOODS.contains(&m)) {
        return Some("A bot's mood is idle, working, needs_you or offline.");
    }
    match (&b.preset, &b.body_path) {
        (Some(p), None)
            if (BOT_PRESETS.contains(&p.as_str()) || BOT_PRESETS_RETIRED.contains(&p.as_str()))
                && b.eyes.is_empty() =>
        {
            None
        }
        (Some(_), None) => Some("A bot preset is one of the kit's ten, with no eyes of its own."),
        (None, Some(d)) => {
            let on_grid = |v: f32| v.is_finite() && (0.0..=100.0).contains(&v);
            let eyes_ok = b.eyes.len() == 2
                && b.eyes.iter().all(|[x, y, r]| {
                    on_grid(*x)
                        && on_grid(*y)
                        && r.is_finite()
                        && *r > 0.0
                        && on_grid(x - r)
                        && on_grid(x + r)
                        && on_grid(y - r)
                        && on_grid(y + r)
                });
            let mut numbers = 0;
            let path_ok = d.len() <= BOT_PATH_MAX
                && d.split(|c: char| c.is_ascii_whitespace() || c == ',')
                    .filter(|t| !t.is_empty())
                    .all(|t| {
                        let t = t.trim_start_matches(['M', 'L', 'C', 'Q', 'Z']);
                        t.is_empty() || {
                            numbers += 1;
                            t.parse::<f32>().is_ok_and(on_grid)
                        }
                    })
                && d.starts_with('M');
            match path_ok && numbers >= 6 && eyes_ok {
                true => None,
                false => {
                    Some("A bot body is an SVG path on the 100x100 grid with two eyes inside it.")
                }
            }
        }
        _ => Some("A bot is a preset or a body path, not both."),
    }
}

/// What a pilot may do on its own. It sets the profile's `approval` (act_then_tell: Auto; ask_first and read_only: Ask;
/// full_autonomy: Skip, which never asks: its ask-before words and the guardrails do not apply).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ActThenTell,
    AskFirst,
    ReadOnly,
    FullAutonomy,
}

impl<'de> Deserialize<'de> for Permission {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "act_then_tell" => Permission::ActThenTell,
            "ask_first" => Permission::AskFirst,
            "full_autonomy" => Permission::FullAutonomy,
            // Fail closed: a value this build does not know reads as the narrowest.
            _ => Permission::ReadOnly,
        })
    }
}

impl Permission {
    pub fn mode(self) -> Mode {
        match self {
            Permission::ActThenTell => Mode::Auto,
            Permission::AskFirst | Permission::ReadOnly => Mode::Ask,
            Permission::FullAutonomy => Mode::Skip,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pilot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<Permission>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask_before: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_cap_month_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
    /// At most [`MAX_INSTRUCTIONS_CHARS`] characters, in section 3 of the profile block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// What done means for its work; unset: its role's ([`crate::group::role_defaults`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
    /// At most 10 lines beside the workspace AGENTS.md.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
}

/// How a Pilot replies; an unset part takes its role's default. `asks`: decide_and_note or ask_when_unclear.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_words: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tone: Vec<String>,
}

/// The memory a Pilot reads (own, workspace, person_by_grant) and whether it writes (unreviewed or off).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write: Option<String>,
}

/// Who reviews a writing Pilot's change (a Pilot id or "auto"), with which lenses, from how many changed lines.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lenses: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_lines: Option<u32>,
}

/// What a new pilot starts with (Settings, Pilots, "Defaults for new pilots"). Its default offers the [`presets`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PilotDefaults {
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub permission: Option<Permission>,
    #[serde(default)]
    pub sandbox: Option<String>,
    #[serde(default)]
    pub spend_cap_month_usd: Option<f64>,
    /// The named Pilots a person can start from ([`presets`]); built in, never stored.
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<Teammate>,
}

impl Default for PilotDefaults {
    fn default() -> Self {
        Self {
            agent: None,
            model: None,
            // B15: a new Pilot acts on its own; a stored `null` (an older Defaults card) stays as it was.
            permission: Some(Permission::FullAutonomy),
            sandbox: None,
            spend_cap_month_usd: None,
            presets: presets(),
        }
    }
}

/// Lead's built-in job. The Nov 25 preset named demo topics and Pilots whether or not they existed.
pub const LEAD_JOB: &str = "Lead the chat's work: plan it, hand parts to the teammates in the chat, and give the person one answer.";
pub(crate) const LEGACY_LEAD_JOB: &str =
    "Research pricing, competitors and launch plans; hand builds to Shipper and checks to Reviewer.";

/// The named Pilots (AGENT-SYSTEM 2.5): Lead, Scout, Shipper and Reviewer. Reviewer reviews on the other family from Shipper.
pub fn presets() -> Vec<Teammate> {
    serde_json::from_value(serde_json::json!([
        { "id": "lead", "name": "Lead", "role": "research", "agent": "claude", "model": "sonnet",
          "effort": "high", "permission": "act_then_tell", "approval": "auto", "ask_before": ["email", "spend"],
          "job": LEAD_JOB,
          "memory": { "read": ["own", "workspace", "person_by_grant"] } },
        { "id": "scout", "name": "Scout", "role": "watch", "agent": "claude", "model": "haiku",
          "permission": "read_only", "approval": "ask", "ask_before": ["email", "merge", "spend"],
          "job": "Watch named pages and feeds; post changes over a threshold to the chat that asked.",
          "memory": { "read": ["own"] } },
        { "id": "shipper", "name": "Shipper", "role": "coding", "agent": "claude", "model": "sonnet", "effort": "high",
          "permission": "act_then_tell", "approval": "auto", "ask_before": ["email", "merge", "spend"],
          "job": "Build what is handed over, in its own worktree, and prove it works.",
          "memory": { "read": ["own", "workspace"] }, "review": { "reviewer": "reviewer" } },
        { "id": "reviewer", "name": "Reviewer", "role": "review", "agent": "codex", "model": "gpt-6.1-sol", "effort": "high",
          "permission": "read_only", "approval": "ask",
          "job": "Read a finished change cold, try to break it, and report each finding with a failing case.",
          "memory": { "read": ["own"] } }
    ]))
    .unwrap_or_default()
}

/// A pause: the pilots it touched and their threads still at work, which the shell holds or stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Paused {
    pub paused: bool,
    pub pilots: Vec<String>,
    pub running: Vec<i64>,
}

/// Holds a run to its Pilot's profile in the approval hub: read only (a permission this build does not know reads as
/// read only), and what it asks before ([`ask_before`]). The shell calls it beside the setup's mode and tools.
pub fn apply(hub: &crate::approval::ApprovalHub, run_id: &str, t: &Teammate) {
    let read_only = t.pilot.permission == Some(Permission::ReadOnly);
    hub.set_run_pilot(run_id, read_only, &ask_before(t));
    hub.set_run_pilot_id(run_id, &t.id, &t.name);
    // Full autonomy approves on its own (T55): the chat's Ask mode never raises a card for its runs.
    // Its own permission decides, whoever started it: a Full access lead's ask to an Ask first Pilot still asks.
    if t.pilot.permission == Some(Permission::FullAutonomy) {
        hub.set_run_on_its_own(run_id);
    } else {
        hub.clear_run_on_its_own(run_id);
    }
}

/// What a Pilot asks before: its own words, then [`ALWAYS_ASK_BEFORE`]. Nothing on full autonomy, which never asks; its
/// saved words stay on the profile and apply again once its permission changes.
pub fn ask_before(t: &Teammate) -> Vec<String> {
    if t.pilot.permission == Some(Permission::FullAutonomy) {
        return vec![];
    }
    let mut v = t.pilot.ask_before.clone();
    v.extend(ALWAYS_ASK_BEFORE.map(String::from));
    dedupe(&mut v);
    v
}

/// The mode a Pilot's own profile allows (its permission, else its approval, else Auto), as its profile names it.
fn own_mode(t: &Teammate) -> Mode {
    t.pilot
        .permission
        .map(Permission::mode)
        .or(t.approval)
        .unwrap_or(Mode::Auto)
}

/// The canonical prompt input of a Pilot's profile alone (no memory, roster, connectors or folder), fitted to
/// [`PROFILE_BLOCK_MAX`] ([`crate::pilot_prompt::fit_within`]).
fn profile_input(
    t: &Teammate,
    skills: &[crate::skills::Skill],
) -> crate::pilot_prompt::PilotPromptInput {
    let bare = crate::pilot_prompt::PilotPromptInput::from_local(
        t,
        skills,
        &[],
        &[],
        vec![],
        vec![],
        None,
        None,
        own_mode(t),
        None,
    );
    crate::pilot_prompt::fit_within(&bare, PROFILE_BLOCK_MAX)
}

/// The block a Pilot's every run starts with (inside `<sequence>`): the canonical 8-section template
/// (`pilot_prompt::assemble_body`, pilot-system-v2 3.2) of its profile alone: who it is, its role and job, voice, what
/// done means, its instructions and rules, the skills it can open (names and descriptions from `skills`, never bodies),
/// how it keeps memory and what it asks before. The same profile gives the same bytes, at most [`PROFILE_BLOCK_MAX`]:
/// the instructions are cut first, then the skill descriptions, then the rules; section 8 never is.
pub fn profile_block(t: &Teammate, skills: &[crate::skills::Skill]) -> String {
    crate::pilot_prompt::assemble_body(&profile_input(t, skills))
}

/// What a local Pilot turn carries inside `<sequence>`: [`profile_block`]'s fitted profile with the turn's context
/// added: its own memory (none for a peer's prompt, a guest run), the other Pilots it may hand work to, the
/// connectors its run gets and those it still needs (a Setup Card), the turn's folder, and the computer it runs on (none
/// on a guest run).
#[allow(clippy::too_many_arguments)]
pub fn pilot_brief(
    t: &Teammate,
    skills: &[crate::skills::Skill],
    memories: &[crate::matememory::MateMemory],
    roster: &[Teammate],
    connected: Vec<String>,
    missing: Vec<crate::pilot_prompt::PromptMissingConnector>,
    work_folder: Option<String>,
    guest: bool,
    host: Option<crate::pilot_prompt::PromptHost>,
) -> String {
    let fitted = profile_input(t, skills);
    let mut full = crate::pilot_prompt::PilotPromptInput::from_local(
        t,
        skills,
        if guest { &[] } else { memories },
        roster,
        connected,
        missing,
        None,
        work_folder,
        own_mode(t),
        guest.then(|| GUEST.to_string()),
    );
    full.instructions = fitted.instructions;
    full.skills = fitted.skills;
    full.rules = fitted.rules;
    full.host = host.filter(|_| !guest);
    crate::pilot_prompt::assemble_body(&full)
}

/// Who a peer's prompt came from, as a local Pilot turn's guest rules name them (the turn does not carry a name).
const GUEST: &str = "a person in a peer chat";

/// A Pilot as a Claude Code sub-agent file (`.claude/agents/<id>.md`): `name`, `description`, `tools` and `model` for
/// Claude Code, `seq-*` keys for the rest, and its profile block as the body. With no tool list it names the read tools,
/// and the edit tools and Bash unless it is read only. Checked by [`crate::profiles::parse`], whose reason is the error.
pub fn export(t: &Teammate) -> Result<String, String> {
    use crate::profiles::{EFFORTS, MODELS};
    let mut tools = t.tools.clone().unwrap_or_else(|| {
        ["Read", "Grep", "Glob", "WebFetch", "WebSearch"]
            .map(String::from)
            .to_vec()
    });
    if t.tools.is_none() && t.pilot.permission != Some(Permission::ReadOnly) {
        tools.extend(["Edit", "Write", "Bash"].map(String::from));
    }
    let one = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let description = match (t.job.trim(), crate::group::role_brief(&t.role)) {
        ("", Some(brief)) => brief.to_string(),
        ("", None) => format!("{}, a Pilot in {}.", t.name, crate::brand::PRODUCT),
        (job, _) => one(job),
    };
    let model = t.model.as_deref().filter(|m| MODELS.contains(m));
    let word = |v: Value| v.as_str().map(String::from);
    let mut keys = vec![
        format!("name: {}", t.id),
        format!("description: {description}"),
        format!("tools: {}", tools.join(", ")),
        format!("model: {}", model.unwrap_or("sonnet")),
    ];
    for (k, v) in [
        ("seq-agent", Some(t.agent.clone())),
        ("seq-model", t.model.clone()),
        (
            "seq-effort",
            t.effort.clone().filter(|e| EFFORTS.contains(&e.as_str())),
        ),
        (
            "seq-approval",
            t.approval.and_then(|m| word(serde_json::json!(m))),
        ),
        ("seq-role", Some(one(&t.role))),
        (
            "seq-permission",
            t.pilot.permission.and_then(|p| word(serde_json::json!(p))),
        ),
        ("seq-ask-before", Some(t.pilot.ask_before.join(", "))),
        ("seq-skills", Some(t.pilot.skills.join(", "))),
        ("seq-done-when", t.pilot.done_when.as_deref().map(one)),
    ] {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            keys.push(format!("{k}: {v}"));
        }
    }
    let text = format!("---\n{}\n---\n{}\n", keys.join("\n"), profile_block(t, &[]));
    crate::profiles::parse(&text, crate::profiles::Source::Repo)?;
    Ok(text)
}

/// Why a pilot may not start work now, or `Ok`.
pub fn may_start(t: &Teammate) -> Result<(), String> {
    if t.pilot.paused {
        return Err(format!("{} is paused.", t.name));
    }
    Ok(())
}

/// A permission sent by a caller: only the three known words (reading stored ones is lenient, setting is not).
pub fn strict_permission(v: Option<&Value>) -> Result<(), ApiError> {
    match v {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(p)) if PERMISSIONS.contains(&p.as_str()) => Ok(()),
        _ => Err(ApiError::invalid(
            "Permission is act_then_tell, ask_first, read_only or full_autonomy.",
        )),
    }
}

fn check_sandbox_and_cap(sandbox: &Option<String>, cap: Option<f64>) -> Result<(), ApiError> {
    if sandbox
        .as_deref()
        .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 64)
    {
        return Err(ApiError::invalid("Name the sandbox in 1 to 64 characters."));
    }
    if cap.is_some_and(|c| !c.is_finite() || c <= 0.0 || c > 1_000_000.0) {
        return Err(ApiError::invalid(
            "A spend cap is a positive number of dollars a month.",
        ));
    }
    Ok(())
}

pub fn check(c: &Pilot) -> Result<(), ApiError> {
    if let Some(m) = &c.mark {
        if !MARK_FAMILIES.contains(&m.family.as_str()) {
            return Err(ApiError::invalid(format!(
                "A mark's shape is one of {}.",
                MARK_FAMILIES.join(", ")
            )));
        }
        if !(2..=8).contains(&m.lines) || !(-90..=90).contains(&m.angle) {
            return Err(ApiError::invalid(
                "A mark has 2 to 8 lines at -90 to 90 degrees.",
            ));
        }
        if m.ascii_preset.as_deref().is_some_and(|a| {
            a.is_empty()
                || a.chars().count() > ASCII_PRESET_MAX
                || !a
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        }) {
            return Err(ApiError::invalid(
                "An ASCII preset is a lowercase id of 1 to 32 letters, digits or dashes.",
            ));
        }
        if let Some(why) = m.bot.as_ref().and_then(bot_problem) {
            return Err(ApiError::invalid(why));
        }
    }
    if c.ask_before
        .iter()
        .any(|a| !ASK_BEFORE.contains(&a.as_str()))
    {
        return Err(ApiError::invalid(
            "Ask before takes email, merge, spend, delete or publish.",
        ));
    }
    if c.skills.len() > 32
        || c.skills
            .iter()
            .any(|s| s.trim().is_empty() || s.chars().count() > 64)
    {
        return Err(ApiError::invalid(
            "Keep skills to 32, each named in 1 to 64 characters.",
        ));
    }
    let bad = |s: &str, max: usize| s.trim().is_empty() || s.chars().count() > max;
    if c.instructions
        .as_deref()
        .is_some_and(|s| bad(s, MAX_INSTRUCTIONS_CHARS))
    {
        return Err(ApiError::invalid(
            "Keep instructions to 1 to 4000 characters.",
        ));
    }
    if c.done_when.as_deref().is_some_and(|s| bad(s, 280)) {
        return Err(ApiError::invalid(
            "Say what done means in 1 to 280 characters.",
        ));
    }
    if c.rules.len() > 10 || c.rules.iter().any(|r| bad(r, 200)) {
        return Err(ApiError::invalid(
            "Keep rules to 10 lines of 1 to 200 characters.",
        ));
    }
    if c.voice.as_ref().is_some_and(|v| {
        v.reply_words.is_some_and(|w| !(20..=300).contains(&w))
            || v.asks.as_deref().is_some_and(|a| !ASKS.contains(&a))
            || v.tone.len() > 4
            || v.tone.iter().any(|t| bad(t, 24))
    }) {
        return Err(ApiError::invalid(
            "A voice replies in 20 to 300 words, asks decide_and_note or ask_when_unclear, with at most 4 tone words.",
        ));
    }
    if c.memory.as_ref().is_some_and(|m| {
        m.read.iter().any(|r| !MEMORY_READ.contains(&r.as_str()))
            || m.write
                .as_deref()
                .is_some_and(|w| !MEMORY_WRITE.contains(&w))
    }) {
        return Err(ApiError::invalid(
            "Memory reads own, workspace or person_by_grant, and writes unreviewed or off.",
        ));
    }
    if c.review.as_ref().is_some_and(|r| {
        r.reviewer.as_deref().is_some_and(|x| bad(x, 64))
            || r.lenses.len() > 5
            || r.lenses.iter().any(|l| bad(l, 40))
    }) {
        return Err(ApiError::invalid(
            "A review names its reviewer in 1 to 64 characters and at most 5 lenses.",
        ));
    }
    check_sandbox_and_cap(&c.sandbox, c.spend_cap_month_usd)
}

fn dedupe(v: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.clone()));
}

impl Store {
    fn pilot_or_refuse(&self, id: &str) -> Result<Teammate, ApiError> {
        self.teammate(id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no pilot @{id}.")))
    }

    /// Change some of a pilot's fields: `patch` is an object of [`Pilot`] keys; a key sent as null clears it. A
    /// permission also sets the profile's `approval`, so it is enforced by the approval hub as it is.
    pub fn pilot_set(&self, id: &str, patch: &Value) -> Result<Teammate, ApiError> {
        let obj = patch
            .as_object()
            .ok_or_else(|| ApiError::invalid("Send the pilot fields as an object."))?;
        if let Some(k) = obj.keys().find(|k| !FIELDS.contains(&k.as_str())) {
            return Err(ApiError::invalid(format!("{k} is not a pilot field.")));
        }
        strict_permission(obj.get("permission"))?;
        let mut t = self.pilot_or_refuse(id)?;
        let mut merged = match serde_json::to_value(&t.pilot) {
            Ok(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        };
        for (k, v) in obj {
            if v.is_null() {
                merged.remove(k);
            } else {
                merged.insert(k.clone(), v.clone());
            }
        }
        let mut c: Pilot = serde_json::from_value(Value::Object(merged))
            .map_err(|e| ApiError::invalid(e.to_string()))?;
        dedupe(&mut c.ask_before);
        dedupe(&mut c.skills);
        check(&c)?;
        if let Some(p) = c.permission {
            t.approval = Some(p.mode());
        }
        // Full access is full access: choosing it lifts any tool limit, such as the one a role
        // preset carried in. A limit set after it is the person's own and stays.
        if obj.contains_key("permission") && c.permission == Some(Permission::FullAutonomy) {
            t.tools = None;
        }
        t.pilot = c;
        self.put_teammate(&t)?;
        self.changed(Change::Pilots);
        Ok(t)
    }

    /// Activity of the current Pilots in their own DMs and marked threads. Usage can arrive
    /// several times per run, or never. Keep the two sources separate until the final count.
    pub fn pilot_usage(
        &self,
        since: i64,
        now: i64,
    ) -> rusqlite::Result<std::collections::HashMap<String, PilotUsage>> {
        let mut stmt = self.conn.prepare_cached(
            "WITH owners AS MATERIALIZED (
                SELECT t.id AS thread, p.id AS pilot FROM threads t
                LEFT JOIN app_kv dm ON dm.key='dm.thread.' || t.id
                LEFT JOIN messages m ON m.id=(SELECT MIN(id) FROM messages
                    WHERE thread_id=t.id AND kind='teammate')
                JOIN teammates p ON p.id=COALESCE(dm.value,
                    CASE WHEN json_valid(m.body) THEN json_extract(m.body,'$.id') END)
                    AND t.created_at >= p.created_at
                WHERE dm.value IS NOT NULL OR CASE WHEN json_valid(m.body) THEN
                    (json_extract(m.body,'$.pilot_uid') IS NULL OR
                     json_extract(m.body,'$.pilot_uid')=json_extract(p.profile,'$.pilot_uid')) END
            ), activity AS (
                SELECT o.pilot, e.run_id AS run, e.ts AS at, e.prompt_tokens+e.output_tokens AS tokens
                FROM owners o JOIN usage_events e ON e.thread_id=o.thread WHERE e.ts<=?2
                UNION ALL
                SELECT r.pilot, r.run_id, m.created_at, 0 FROM (
                    SELECT o.pilot, rm.run_id, MAX(rm.msg_id) AS last_msg FROM owners o
                    CROSS JOIN run_messages rm ON rm.thread_id=o.thread
                    GROUP BY o.thread, rm.run_id
                ) r JOIN messages m ON m.id=r.last_msg WHERE m.created_at<=?2
            )
            SELECT pilot, COUNT(DISTINCT CASE WHEN at>=?1 THEN run END),
                   SUM(CASE WHEN at>=?1 THEN tokens ELSE 0 END), MAX(at)
            FROM activity GROUP BY pilot",
        )?;
        let rows = stmt.query_map([since, now], |row| {
            Ok((
                row.get(0)?,
                PilotUsage {
                    runs: row.get(1)?,
                    tokens: row.get(2)?,
                    last_active: row.get(3)?,
                },
            ))
        })?;
        rows.collect()
    }

    /// Each pilot's side threads that are running, waiting on a question or queued for a slot, newest first.
    pub fn pilot_threads(&self) -> rusqlite::Result<Vec<(String, Thread)>> {
        let rows: Vec<(i64, String)> = self
            .conn
            .prepare(
                "SELECT t.id, m.body FROM threads t JOIN messages m ON m.id=(SELECT MIN(id) FROM messages
                 WHERE thread_id=t.id AND kind='teammate')
                 WHERE t.status IN ('running','waiting','queued') ORDER BY t.updated_at DESC, t.id DESC",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = vec![];
        for (tid, body) in rows {
            let who = crate::json_from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["id"].as_str().map(String::from));
            if let (Some(who), Some(t)) = (who, self.thread(tid)?) {
                out.push((who, t));
            }
        }
        Ok(out)
    }

    fn pause_these(&self, ids: &[String], paused: bool) -> Result<Paused, ApiError> {
        let tx = self.conn.unchecked_transaction()?;
        for id in ids {
            let mut t = self.pilot_or_refuse(id)?;
            t.pilot.paused = paused;
            self.put_teammate(&t)?;
        }
        tx.commit()?;
        let running = self
            .pilot_threads()?
            .into_iter()
            .filter(|(who, _)| ids.contains(who))
            .map(|(_, t)| t.id)
            .collect();
        self.changed(Change::Pilots);
        Ok(Paused {
            paused,
            pilots: ids.to_vec(),
            running,
        })
    }

    /// Pause or resume one pilot: a paused one starts no new work (routines, asks, group replies: [`may_start`]).
    pub fn pilot_pause(&self, id: &str, paused: bool) -> Result<Paused, ApiError> {
        self.pause_these(&[id.to_string()], paused)
    }

    /// Pause or resume every pilot at once (Control, "Pause all pilots").
    pub fn pilots_pause_all(&self, paused: bool) -> Result<Paused, ApiError> {
        let ids: Vec<String> = self.teammates()?.into_iter().map(|t| t.id).collect();
        self.pause_these(&ids, paused)
    }

    pub fn pilot_defaults(&self) -> Result<PilotDefaults, ApiError> {
        let mut d: PilotDefaults = self
            .kv(DEFAULTS_KEY)?
            .or(self.kv(LEGACY_DEFAULTS_KEY)?)
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default();
        d.presets = presets();
        Ok(d)
    }

    pub fn set_pilot_defaults(&self, d: &PilotDefaults) -> Result<PilotDefaults, ApiError> {
        if let Some(agent) = &d.agent {
            if crate::providers::registry().provider(agent).is_none() {
                return Err(ApiError::invalid(format!(
                    "{} cannot run {agent} yet.",
                    crate::brand::PRODUCT
                )));
            }
            crate::providers::delegate_args(agent, d.model.as_deref(), None)
                .map_err(ApiError::invalid)?;
        } else if d.model.is_some() {
            return Err(ApiError::invalid(
                "Pick the agent the default model runs on.",
            ));
        }
        check_sandbox_and_cap(&d.sandbox, d.spend_cap_month_usd)?;
        let kept = PilotDefaults {
            presets: vec![],
            ..d.clone()
        };
        self.set_kv(
            DEFAULTS_KEY,
            &crate::json_to_string(&kept).unwrap_or_default(),
        )?;
        self.pilot_defaults()
    }

    /// Make a new pilot from the form, filled from the defaults where the form leaves a field empty.
    pub fn pilot_create(&self, draft: &Draft) -> Result<Teammate, ApiError> {
        self.pilot_create_configured(draft, None, None)
    }

    /// Validate the wizard's complete selection before publishing the Pilot or notifying readers.
    pub fn pilot_create_configured(
        &self,
        draft: &Draft,
        mark: Option<Mark>,
        routine: Option<&crate::teammates::Routine>,
    ) -> Result<Teammate, ApiError> {
        let def = self.pilot_defaults()?;
        let mut d = draft.clone();
        if d.agent.trim().is_empty() {
            d.agent = def.agent.clone().unwrap_or_default();
            if d.model.is_none() {
                d.model = def.model.clone();
            }
        }
        let mut t = validate(&d, None, &self.teammates()?)
            .map_err(|e| ApiError::invalid(e.replace("teammate", "pilot")))?;
        t.pilot.permission = def.permission;
        t.pilot.sandbox = def.sandbox;
        t.pilot.spend_cap_month_usd = def.spend_cap_month_usd;
        t.approval = def.permission.map(Permission::mode);
        t.pilot.mark = mark;
        check(&t.pilot)?;
        t.routine = routine
            .map(crate::teammates::check_routine)
            .transpose()
            .map_err(ApiError::invalid)?;
        self.put_teammate(&t)?;
        self.changed(Change::Pilots);
        Ok(t)
    }
}

/// Distinct active runs and reported tokens in a window, plus the latest activity even before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PilotUsage {
    pub runs: u64,
    pub tokens: u64,
    pub last_active: Option<i64>,
}

/// What a pilot is doing now, as the sidebar and Settings show it ("Working", "Watching 2", "Idle").
/// The names are the mark modes of #388 (`marks::states::State::from_status` reads them back).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PilotState {
    Idle,
    Thinking,
    Searching,
    Reading,
    Writing,
    Working,
    /// Held for the person's answer (a waiting thread or a pending ask).
    Waiting,
    /// Its newest side thread failed.
    Error,
    /// Its newest side thread finished.
    Done,
    Watching,
    Paused,
    /// It handed work on to another Pilot in a channel in the last [`HANDOFF_SHOWN_MS`] and has nothing live.
    HandingOff,
}

/// How long a Pilot reads as handing off after its handoff row (the sidebar's arrow, docs/pilot-states-plan.md).
pub const HANDOFF_SHOWN_MS: i64 = 60_000;

/// One pilot's live status, derived from its side threads (running, waiting or queued), its routines and its held
/// questions; nothing of it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PilotStatus {
    pub id: String,
    pub state: PilotState,
    /// Routines switched on.
    pub watching: usize,
    /// Routine questions waiting for the person.
    pub asks: usize,
    /// The title of the thread it works in now.
    pub task: Option<String>,
    /// The chat that thread belongs to (`n<root thread id>`).
    #[serde(rename = "where")]
    pub place: Option<String>,
    pub thread_id: Option<i64>,
}

/// The shell's change detector for `pilots://status`: feed it every read (after a run event, a `Change::Pilots`, or
/// on a tick); it returns the list only when it differs from the last one.
#[derive(Debug, Default)]
pub struct PilotsWatch {
    last: Option<Vec<PilotStatus>>,
}

impl PilotsWatch {
    pub fn step(&mut self, now: Vec<PilotStatus>) -> Option<Vec<PilotStatus>> {
        if self.last.as_ref() == Some(&now) {
            return None;
        }
        self.last = Some(now.clone());
        Some(now)
    }
}

fn watching(t: &Teammate) -> usize {
    usize::from(t.routine.as_ref().is_some_and(|r| r.enabled))
        + t.routines.iter().filter(|r| r.enabled).count()
}

impl Store {
    /// The newest row of a working thread says what it does (#388, the nine mark modes): a thread held on a question
    /// is waiting; the prompt with nothing after it yet is thinking; a running step maps by kind — search and web are
    /// searching, read is reading, edit is writing, think is thinking — and anything else is working.
    fn work_state(&self, t: &Thread) -> rusqlite::Result<PilotState> {
        use rusqlite::OptionalExtension;
        if ThreadStatus::Waiting.is(&t.status) {
            return Ok(PilotState::Waiting);
        }
        let last: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT role, kind, body FROM messages WHERE thread_id=?1 AND kind NOT IN ('teammate','model')
                 ORDER BY id DESC LIMIT 1",
                [t.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(match last {
            Some((role, kind, _)) if role == "user" && kind == "text" => PilotState::Thinking,
            Some((_, kind, body)) if kind == "step" => {
                let v: Value = crate::json_from_str(&body).unwrap_or_default();
                if v["status"] != "running" {
                    PilotState::Working
                } else {
                    match v["kind"].as_str() {
                        Some("search" | "web") => PilotState::Searching,
                        Some("read") => PilotState::Reading,
                        Some("edit") => PilotState::Writing,
                        Some("think") => PilotState::Thinking,
                        _ => PilotState::Working,
                    }
                }
            }
            _ => PilotState::Working,
        })
    }

    /// Each pilot's newest side thread whatever its status: what it last did, for the `done`/`error` states once no
    /// work is live.
    fn last_threads(&self) -> rusqlite::Result<std::collections::HashMap<String, Thread>> {
        let rows: Vec<(i64, String)> = self
            .conn
            .prepare(
                "SELECT t.id, m.body FROM threads t JOIN messages m ON m.id=(SELECT MIN(id) FROM messages
                 WHERE thread_id=t.id AND kind='teammate') ORDER BY t.updated_at DESC, t.id DESC",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = std::collections::HashMap::new();
        for (tid, body) in rows {
            let who = crate::json_from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["id"].as_str().map(String::from));
            match who {
                Some(who) if !out.contains_key(&who) => {
                    if let Some(t) = self.thread(tid)? {
                        out.insert(who, t);
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// Each Pilot's newest channel handoff since `since` (ms): the task it handed on and the channel's thread. A
    /// handoff row's `from` is a chat member id (`mate:<id>` or `tm:<id>`); an inbox delivery shares the kind but not
    /// that shape, so it is skipped.
    fn recent_handoffs(
        &self,
        since: i64,
    ) -> rusqlite::Result<std::collections::HashMap<String, (String, i64)>> {
        let rows: Vec<(i64, String)> = self
            .conn
            .prepare_cached("SELECT thread_id, body FROM messages WHERE kind='handoff' AND created_at>=?1 ORDER BY id DESC")?
            .query_map([since], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = std::collections::HashMap::new();
        for (tid, body) in rows {
            let v = crate::json_from_str::<Value>(&body).unwrap_or_default();
            if let Some(mate) = v["from"]
                .as_str()
                .and_then(crate::groupchat::member_teammate)
            {
                out.entry(mate.to_string())
                    .or_insert_with(|| (v["task"].as_str().unwrap_or_default().to_string(), tid));
            }
        }
        Ok(out)
    }

    fn root_of(&self, mut t: Thread) -> rusqlite::Result<i64> {
        for _ in 0..32 {
            match t.parent_id.map(|p| self.thread(p)).transpose()?.flatten() {
                Some(p) => t = p,
                None => break,
            }
        }
        Ok(t.id)
    }

    /// Every pilot's live status, in roster order.
    pub fn pilots_status(&self) -> rusqlite::Result<Vec<PilotStatus>> {
        self.pilots_status_for(&self.pilot_threads()?)
    }

    /// Use the same active threads for the roster's status and its expanded Details list.
    pub fn pilots_status_for(
        &self,
        working: &[(String, Thread)],
    ) -> rusqlite::Result<Vec<PilotStatus>> {
        let last = self.last_threads()?;
        let asks = self.held_pending()?;
        let handed = self.recent_handoffs(crate::store::now() - HANDOFF_SHOWN_MS)?;
        let mut out = vec![];
        for t in self.teammates()? {
            let mut s = PilotStatus {
                id: t.id.clone(),
                state: PilotState::Idle,
                watching: watching(&t),
                asks: asks.iter().filter(|a| a.teammate == t.id).count(),
                task: None,
                place: None,
                thread_id: None,
            };
            if t.pilot.paused {
                s.state = PilotState::Paused;
            } else if let Some((_, th)) = working.iter().find(|(who, _)| *who == t.id) {
                s.state = self.work_state(th)?;
                s.task = Some(th.title.clone());
                s.thread_id = Some(th.id);
                s.place = Some(crate::groupchat::chat_id_of(self.root_of(th.clone())?));
            } else if s.asks > 0 {
                // A held ask with no live thread is still waiting on the person.
                s.state = PilotState::Waiting;
            } else if let Some((task, channel)) = handed.get(&t.id) {
                // It just handed work on in a channel: the arrow, for a minute, over its done or idle.
                s.state = PilotState::HandingOff;
                s.task = (!task.is_empty()).then(|| task.clone());
                s.thread_id = Some(*channel);
                s.place = Some(crate::groupchat::chat_id_of(*channel));
            } else {
                // Nothing live: the newest side thread's end says done or error; a failure outranks a
                // passive watch, a finished task does not.
                match last.get(&t.id).map(|th| (th, th.status.as_str())) {
                    Some((th, "failed")) => {
                        s.state = PilotState::Error;
                        s.task = Some(th.title.clone());
                        s.thread_id = Some(th.id);
                        s.place = Some(crate::groupchat::chat_id_of(self.root_of(th.clone())?));
                    }
                    Some((th, "done")) if s.watching == 0 => {
                        s.state = PilotState::Done;
                        s.task = Some(th.title.clone());
                        s.thread_id = Some(th.id);
                        s.place = Some(crate::groupchat::chat_id_of(self.root_of(th.clone())?));
                    }
                    _ if s.watching > 0 => s.state = PilotState::Watching,
                    _ => {}
                }
            }
            out.push(s);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {

    /// A mark stored before Pilot colours (Nov 28) reads with no colour and writes back unchanged; one with a colour keeps it.
    #[test]
    fn a_marks_colour_is_optional_and_kept() {
        let old = r#"{"family":"lines","lines":3,"angle":-45,"seed":7}"#;
        let m: Mark = serde_json::from_str(old).unwrap();
        assert_eq!(m.colour, None);
        assert_eq!(
            serde_json::to_string(&m).unwrap(),
            old,
            "an old mark writes back as it was"
        );
        let m: Mark = serde_json::from_str(
            r#"{"family":"lines","lines":3,"angle":-45,"seed":7,"colour":14}"#,
        )
        .unwrap();
        assert_eq!(m.colour, Some(14));
    }
    use super::*;
    use crate::sync::Mutex;
    use crate::teammates::marker;
    use serde_json::json;
    use std::sync::Arc;

    pub(crate) fn mate(s: &Store, id: &str, name: &str) -> Teammate {
        let t: Teammate =
            serde_json::from_value(json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
        s.put_teammate(&t).unwrap();
        t
    }

    /// A side thread of `parent` that `t` works in, with `status`.
    pub(crate) fn side(s: &Store, t: &Teammate, parent: Option<i64>, status: &str) -> i64 {
        let tid = s.create_thread("Build editor", "claude", parent).unwrap();
        s.add_message(tid, "user", "text", "Build the pricing editor")
            .unwrap();
        s.add_message(tid, "agent", "teammate", &marker(t)).unwrap();
        s.set_status(tid, status).unwrap();
        tid
    }

    #[test]
    fn pilot_usage_windows_events_and_counts_a_run_only_once() {
        let s = Store::memory_db().unwrap();
        let a = mate(&s, "a", "A");
        let b = mate(&s, "b", "B");
        let dm = s.create_thread("Inbox", "claude", None).unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(dm), &a.id)
            .unwrap();
        let task = side(&s, &a, Some(dm), "done");
        let other = side(&s, &b, None, "done");
        let silent = side(&s, &a, None, "done");
        s.add_run_message("no-usage", silent, "agent", "text", "Done")
            .unwrap();
        // The message is inside a one-millisecond window even on a slow builder.
        let now = s.thread(silent).unwrap().unwrap().updated_at;
        for (thread, run, time) in [
            (dm, "first", now - 1),
            (dm, "first", now),
            (task, "second", now),
            (other, "third", now),
            (task, "outside", now - 2),
            (task, "future", now + 1),
        ] {
            s.conn.execute(
                "INSERT INTO usage_events(thread_id,run_id,ts,prompt_tokens,output_tokens) VALUES(?1,?2,?3,7,3)",
                rusqlite::params![thread,run,time],
            ).unwrap();
        }
        let stats = s.pilot_usage(now - 1, now).unwrap();
        assert_eq!((stats["a"].runs, stats["a"].tokens), (3, 30));
        assert_eq!(stats["a"].last_active, Some(now));
        assert_eq!((stats["b"].runs, stats["b"].tokens), (1, 10));
        let later = s.pilot_usage(now + 2, now + 3).unwrap();
        assert_eq!((later["a"].runs, later["a"].tokens), (0, 0));
        assert_eq!(later["a"].last_active, Some(now + 1));
    }

    fn hooked(s: &mut Store) -> Arc<Mutex<Vec<Change>>> {
        let seen = Arc::new(Mutex::new(vec![]));
        let to = seen.clone();
        s.set_change_hook(move |c| to.lock().unwrap().push(c.clone()));
        seen
    }

    /// Full access lifts a tool limit the Pilot had (a role preset's), so its runs are held to nothing but what it
    /// always asks before; the other modes keep the limit.
    #[test]
    fn full_access_lifts_a_tool_limit_and_the_other_modes_keep_it() {
        let s = Store::memory_db().unwrap();
        let mut t = mate(&s, "ada", "Ada");
        t.tools = Some(vec!["connector".into(), "Bash".into()]);
        s.put_teammate(&t).unwrap();
        let asked = s
            .pilot_set("ada", &json!({ "permission": "ask_first" }))
            .unwrap();
        assert_eq!(
            asked.tools.as_deref(),
            Some(&["connector".to_string(), "Bash".to_string()][..]),
            "Ask first keeps it"
        );
        let full = s
            .pilot_set("ada", &json!({ "permission": "full_autonomy" }))
            .unwrap();
        assert_eq!(full.tools, None, "Full access: no limit");
        assert_eq!(full.approval, Some(Mode::Skip));
        assert_eq!(s.teammate("ada").unwrap().unwrap().tools, None, "as stored");
    }

    #[test]
    fn pilot_fields_round_trip_beside_unknown_fields_and_an_older_row_reads_without_them() {
        let t: Teammate = serde_json::from_value(json!({
            "id": "ada", "name": "Ada", "agent": "claude", "future": 1,
            "mark": { "family": "lines", "lines": 3, "angle": -45, "seed": 7 },
            "permission": "act_then_tell", "ask_before": ["email"], "sandbox": "mac-mini-2",
            "spend_cap_month_usd": 150.0, "skills": ["web-research"], "paused": true
        }))
        .unwrap();
        assert_eq!(t.pilot.mark.as_ref().unwrap().lines, 3);
        assert_eq!(t.pilot.permission, Some(Permission::ActThenTell));
        assert!(t.pilot.paused);
        assert_eq!(t.extra.keys().collect::<Vec<_>>(), ["future"]);
        let text = crate::json_to_string(&t).unwrap();
        assert_eq!(text.matches("\"paused\"").count(), 1, "{text}");
        assert_eq!(text.matches("\"mark\"").count(), 1, "{text}");
        let old: Teammate =
            serde_json::from_value(json!({ "id": "bo", "name": "Bo", "agent": "claude" })).unwrap();
        assert_eq!(old.pilot, Pilot::default());
        assert!(!crate::json_to_string(&old).unwrap().contains("paused"));
        // A permission a newer build wrote reads as the narrowest, and the row still loads.
        let newer: Teammate = serde_json::from_value(
            json!({ "id": "cy", "name": "Cy", "agent": "claude", "permission": "ask_twice" }),
        )
        .unwrap();
        assert_eq!(newer.pilot.permission, Some(Permission::ReadOnly));
    }

    #[test]
    fn the_profile_fields_read_and_write_and_a_row_written_before_them_stays_intact() {
        let s = Store::memory_db().unwrap();
        let before = json!({ "id": "ada", "name": "Ada", "agent": "claude", "role": "coding", "future": [1, 2],
            "permission": "ask_first", "ask_before": ["merge"], "skills": ["summaries"], "created_at": 5 });
        s.conn
            .execute(
                "INSERT INTO teammates(id, profile, created_at, updated_at) VALUES(?1, ?2, 5, 5)",
                rusqlite::params!["ada", before.to_string()],
            )
            .unwrap();
        let old = s.teammate("ada").unwrap().unwrap();
        assert_eq!(
            (old.pilot.voice.clone(), old.pilot.instructions.clone()),
            (None, None)
        );
        assert_eq!(serde_json::to_value(&old).unwrap()["future"], json!([1, 2]));
        assert!(!crate::json_to_string(&old).unwrap().contains("voice"));
        let fields = json!({
            "voice": { "reply_words": 80, "cite": true, "asks": "ask_when_unclear", "tone": ["plain"] },
            "instructions": "Prefer small diffs.", "done_when": "the tests ran green after the last change.",
            "rules": ["Never push."], "memory": { "read": ["own", "workspace"], "write": "unreviewed" },
            "review": { "reviewer": "iris", "lenses": ["correctness"], "min_lines": 20 } });
        let t = s.pilot_set("ada", &fields).unwrap();
        assert_eq!(t.pilot.voice.as_ref().unwrap().reply_words, Some(80));
        assert_eq!(
            t.pilot.review.as_ref().unwrap().reviewer.as_deref(),
            Some("iris")
        );
        let stored = serde_json::to_value(s.teammate("ada").unwrap().unwrap()).unwrap();
        for (k, v) in fields.as_object().unwrap() {
            assert_eq!(&stored[k], v, "{k}");
        }
        for (k, v) in before.as_object().unwrap() {
            assert_eq!(&stored[k], v, "{k} is kept");
        }
        for bad in [
            json!({ "instructions": "x".repeat(4001) }),
            json!({ "done_when": " " }),
            json!({ "rules": vec!["r"; 11] }),
            json!({ "voice": { "reply_words": 10 } }),
            json!({ "voice": { "asks": "never" } }),
            json!({ "memory": { "read": ["everyone"] } }),
            json!({ "memory": { "write": "always" } }),
            json!({ "review": { "lenses": vec!["a"; 6] } }),
        ] {
            assert_eq!(
                s.pilot_set("ada", &bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
        assert!(s
            .pilot_set("ada", &json!({ "instructions": "\u{e9}".repeat(4000) }))
            .is_ok());
    }

    /// Items 7 and 8: a mark keeps an ASCII preset and an `open-bot-avatar` body (a kit preset, or a custom path with
    /// two eyes on the 100x100 grid); an older row reads with neither and writes neither back; anything off the grid,
    /// an unknown preset or mood, or a path command the check does not know is refused.
    #[test]
    fn a_mark_keeps_an_ascii_preset_and_a_bot_body_and_older_rows_read_unchanged() {
        let s = Store::memory_db().unwrap();
        s.put_teammate(
            &serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap(),
        )
        .unwrap();
        let older = json!({ "family": "lines", "lines": 3, "angle": 0, "seed": 1 });
        let m: Mark = serde_json::from_value(older.clone()).unwrap();
        assert_eq!((m.ascii_preset.as_deref(), m.bot.as_ref()), (None, None));
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            older,
            "an older row writes back unchanged"
        );
        let t = s
            .pilot_set(
                "ada",
                &json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "ascii_preset": "hex-grid",
                    "bot": { "preset": "hexagon", "mood": "idle" } } }),
            )
            .unwrap();
        let m = t.pilot.mark.unwrap();
        assert_eq!(m.ascii_preset.as_deref(), Some("hex-grid"));
        assert_eq!(m.bot.as_ref().unwrap().preset.as_deref(), Some("hexagon"));
        let custom = json!({ "family": "lines", "lines": 3, "angle": 0, "bot": {
            "body_path": "M50 10 C72.1 10 90 27.9 90 50 C90 72.1 72.1 90 50 90 C27.9 90 10 72.1 10 50 Z",
            "eyes": [[36.5, 50, 5.5], [63.5, 50, 5.5]] } });
        let t = s.pilot_set("ada", &json!({ "mark": custom })).unwrap();
        assert_eq!(t.pilot.mark.unwrap().bot.unwrap().eyes.len(), 2);
        for p in BOT_PRESETS {
            let ok = json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "bot": { "preset": p } } });
            assert!(s.pilot_set("ada", &ok).is_ok(), "{p}");
        }
        let bot = |b: serde_json::Value| json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "bot": b } });
        for bad in [
            json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "ascii_preset": "Hex Grid" } }),
            json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "ascii_preset": "x".repeat(33) } }),
            bot(json!({ "preset": "blob" })),
            bot(json!({ "preset": "orb", "mood": "angry" })),
            bot(json!({ "preset": "orb", "body_path": "M10 10 L90 10 L50 90 Z" })),
            bot(
                json!({ "body_path": "M10 10 L190 10 L50 90 Z", "eyes": [[40, 40, 4], [60, 40, 4]] }),
            ),
            bot(json!({ "body_path": "M10 10 L90 10 L50 90 Z", "eyes": [[40, 40, 4]] })),
            bot(
                json!({ "body_path": "M10 10 L90 10 L50 90 Z", "eyes": [[1, 40, 4], [60, 40, 4]] }),
            ),
            bot(
                json!({ "body_path": "M10 10 A5 5 0 0 1 90 10 Z", "eyes": [[40, 40, 4], [60, 40, 4]] }),
            ),
            bot(json!({})),
        ] {
            assert_eq!(
                s.pilot_set("ada", &bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
    }

    /// docs/design/v2/PILOT-MARKS.md sections 3 and 9: `pentagon` is a preset, and `burst`, no longer offered, still
    /// saves for the rows that hold it (the kit draws it as the cog). Control: a name that was never a preset is refused.
    #[test]
    fn a_pentagon_is_a_preset_and_a_stored_burst_still_saves() {
        let s = Store::memory_db().unwrap();
        s.put_teammate(
            &serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap(),
        )
        .unwrap();
        let bot = |p: &str| json!({ "mark": { "family": "lines", "lines": 3, "angle": 0, "bot": { "preset": p } } });
        assert!(BOT_PRESETS.contains(&"pentagon"));
        assert!(
            !BOT_PRESETS.contains(&"burst"),
            "burst is no longer offered"
        );
        for p in ["pentagon", "burst"] {
            let t = s
                .pilot_set("ada", &bot(p))
                .unwrap_or_else(|e| panic!("{p}: {e:?}"));
            assert_eq!(
                t.pilot.mark.unwrap().bot.unwrap().preset.as_deref(),
                Some(p)
            );
        }
        assert_eq!(
            s.pilot_set("ada", &bot("star")).unwrap_err().code,
            "invalid"
        );
    }

    /// The bot preset and mood names are stored in Pilot rows, so they never change. They used to be read from the GPUI
    /// kit's source (`native/kit/src/marks/bot_avatar.rs`); that kit went with `native/` (337380e5) and the desktop app
    /// draws a Pilot's face from its id, reading no preset. The names the kit last drew are pinned here instead.
    #[test]
    fn the_bot_presets_and_moods_are_the_kits() {
        assert_eq!(
            BOT_PRESETS,
            [
                "orb", "block", "diamond", "hexagon", "octagon", "capsule", "pentagon", "prism",
                "chevron", "lozenge",
            ]
        );
        assert_eq!(BOT_MOODS, ["idle", "working", "needs_you", "offline"]);
        // A retired preset is still read from stored rows, never offered again.
        assert!(BOT_PRESETS_RETIRED.iter().all(|r| !BOT_PRESETS.contains(r)));
    }

    fn skill(name: &str, description: &str) -> crate::skills::Skill {
        crate::skills::Skill {
            name: name.into(),
            description: description.into(),
            scope: "project".into(),
            dir: name.into(),
            enabled: true,
        }
    }

    fn atlas() -> Teammate {
        serde_json::from_value(
            json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "role": "coding",
            "job": "Build what is handed over, in its own worktree, and prove it works.",
            "permission": "act_then_tell", "ask_before": ["merge", "spend", "email"],
            "skills": ["page-watch", "summaries"] }),
        )
        .unwrap()
    }

    #[test]
    fn the_profile_block_tells_a_pilot_where_it_is_and_stays_inside_the_cap() {
        let b = profile_block(&atlas(), &[]);
        assert!(b.contains(WHERE_YOU_ARE), "{b}");
        assert!(b.len() <= PROFILE_BLOCK_MAX);
    }

    /// Golden (item 6, pilot-system-v2 3.2): a local Pilot's profile is the canonical 8-section template, the same
    /// bytes for the same profile. Changed contract: it was one paragraph of loose lines ("Your job:", "Skills you
    /// can open: a (b); c", "Ask before: ..."); every field keeps its meaning under its section.
    #[test]
    fn the_profile_block_is_the_8_section_template_the_same_bytes_for_the_same_profile() {
        let skills = [
            skill("page-watch", "watch pages for\n price changes"),
            skill("summaries", "short summaries of long sources"),
        ];
        let t = atlas();
        let b = profile_block(&t, &skills);
        let again: Teammate = crate::json_from_str(&crate::json_to_string(&t).unwrap()).unwrap();
        assert_eq!(b.as_bytes(), profile_block(&again, &skills).as_bytes());
        let coding = crate::group::role_defaults("coding").unwrap().0;
        let golden = format!(
            "## 1. Identity & Role\n\
             You are Atlas, a Pilot in Sequence Nova. People and other Pilots call you @atlas.\n\
             Role: coding\n\
             Job: Build what is handed over, in its own worktree, and prove it works.\n\
             \n\
             ## 2. Voice & Definition of Done\n\
             Voice: at most 80 words in a channel reply; decide and note your assumptions when nobody can answer.\n\
             Done means: {coding}\n\
             \n\
             ## 3. Instructions & Workspace Rules\n\
             {where_}\n\
             \n\
             ## 4. Capabilities, Tools & Skills\n\
             Allowed tools: All tools allowed by active permission mode\n\
             Connected MCP servers: none\n\
             Skills you can open (read on demand; do not guess their contents):\n\
             - page-watch: watch pages for price changes\n\
             - summaries: short summaries of long sources\n\
             \n\
             ## 5. Bounded Memory Slice (Scope: own)\n\
             When you learn something durable (a preference, decision, or recurring fact), store it via seq.teammate_memory (action: add, scope: global | project). Remove stale notes with action: remove. Never store secrets, keys, or passwords.\n\
             \n\
             ## 8. Fail-Closed Approval & Guest Security Rules\n\
             Effective permission ceiling: auto (computed as Min(host_ceiling, pilot_mode, asked_mode)).\n\
             Ask the owner before: email, merging, spending.\n",
            where_ = WHERE_YOU_ARE
        );
        assert_eq!(b, golden);
        assert!(b.len() <= PROFILE_BLOCK_MAX);
        let mut own = t.clone();
        own.pilot.done_when = Some("the page shows the new price.".into());
        let b = profile_block(&own, &skills);
        assert!(
            b.contains("Done means: the page shows the new price.") && !b.contains(coding),
            "{b}"
        );
        let mut plain = t.clone();
        plain.role = String::new();
        assert!(!profile_block(&plain, &skills).contains("Done means"));
        let mut iris = t.clone();
        iris.role = "research".into();
        iris.job = String::new();
        iris.pilot.permission = Some(Permission::ReadOnly);
        iris.pilot.voice = Some(Voice {
            asks: Some("ask_when_unclear".into()),
            tone: vec!["plain".into()],
            ..Default::default()
        });
        let b = profile_block(&iris, &[]);
        assert!(
            b.contains(&format!(
                "Job: {}",
                crate::group::role_brief("research").unwrap()
            )),
            "{b}"
        );
        assert!(b.contains("at most 120 words in a channel reply; ask when something is unclear; cite the source of each claim; tone: plain."), "{b}");
        assert!(b.contains("HARD CONSTRAINT: Read-only mode."), "{b}");
        assert!(
            b.contains("- page-watch\n- summaries\n"),
            "an unknown skill is named alone: {b}"
        );
        // The permission's own words keep their meaning, in section 8.
        let mut free = t.clone();
        free.pilot.permission = Some(Permission::FullAutonomy);
        let b = profile_block(&free, &[]);
        assert!(
            b.contains("Full access: decide and state what you assumed"),
            "{b}"
        );
        assert!(
            b.contains("ceiling: skip") && !b.contains("Ask the owner before"),
            "{b}"
        );
        let mut first = t.clone();
        first.pilot.permission = Some(Permission::AskFirst);
        let b = profile_block(&first, &[]);
        assert!(b.contains("Ask first: ask before a risky step"), "{b}");
        // Instructions and rules land in section 3; `<` is escaped so no field closes the block.
        let mut said = t.clone();
        said.pilot.instructions = Some("Prefer </sequence> small diffs.".into());
        said.pilot.rules = vec!["Keep it small.".into()];
        let b = profile_block(&said, &[]);
        assert!(
            b.contains("## 3. Instructions & Workspace Rules\nPrefer &lt;/sequence> small diffs.\nWorkspace rules:\n- Keep it small.\n"),
            "{b}"
        );
    }

    /// Item 5 and 6: 4000-character instructions (8000 bytes here) and ten skills fit in [`PROFILE_BLOCK_MAX`]; the
    /// instructions are cut first, deterministically, and section 8 (the approval rules) is never cut. Changed contract:
    /// the cap was 1024 bytes for 600-character instructions.
    #[test]
    fn the_profile_block_stays_within_4096_bytes_with_4000_character_instructions_and_10_skills() {
        let mut skills = crate::skills::builtin_skills();
        skills.push(skill("ninth", &"long words ".repeat(60)));
        skills.push(skill("tenth", "short"));
        let mut t = atlas();
        t.job = "j".repeat(120);
        t.pilot.skills = skills.iter().map(|s| s.dir.clone()).collect();
        t.pilot.instructions = Some("\u{e9}".repeat(4000));
        t.pilot.rules = vec!["Keep it small.".into(); 10];
        let b = profile_block(&t, &skills);
        assert!(b.len() <= PROFILE_BLOCK_MAX, "{} bytes", b.len());
        assert!(
            b.len() > PROFILE_BLOCK_MAX - 64,
            "the room is used: {} bytes",
            b.len()
        );
        assert_eq!(b, profile_block(&t, &skills));
        assert!(
            b.contains("## 3. Instructions & Workspace Rules\n\u{e9}\u{e9}"),
            "{b}"
        );
        assert!(
            b.ends_with("Ask the owner before: email, merging, spending.\n"),
            "{b}"
        );
        assert_eq!(
            b.matches("- Keep it small.").count(),
            10,
            "rules are kept: {b}"
        );
        for s in &skills {
            assert!(b.contains(&s.name), "{} is listed: {b}", s.name);
            let Some(text) = crate::skills::builtin_text(&s.dir) else {
                continue;
            };
            let body = text.replace('\r', "");
            let body = body.splitn(3, "---").nth(2).unwrap();
            for l in body.lines().filter(|l| l.trim().len() > 24) {
                assert!(!b.contains(l.trim()), "no skill body: {l}");
            }
        }
        t.pilot.instructions = Some("Prefer small diffs.".into());
        t.pilot.rules.clear();
        let b = profile_block(&t, &skills);
        assert!(b.len() <= PROFILE_BLOCK_MAX, "{} bytes", b.len());
        assert!(b.contains("- tenth: short\n"), "descriptions are kept: {b}");
    }

    #[test]
    fn a_pilot_exports_to_an_agent_file_that_round_trips_through_profiles_parse() {
        use crate::profiles::{load, parse, Source, REPO_DIR};
        let mut t = atlas();
        t.model = Some("sonnet".into());
        t.effort = Some("high".into());
        t.approval = Some(Mode::Auto);
        t.pilot.permission = Some(Permission::ActThenTell);
        t.pilot.skills = vec!["test-first".into(), "pr-summary".into()];
        t.pilot.done_when = Some("the tests ran\n green.".into());
        let text = export(&t).unwrap();
        let p = parse(&text, Source::Repo).unwrap();
        assert_eq!(p.render(), text, "parse and render give the same bytes");
        assert_eq!(
            (p.name.as_str(), p.description.as_str(), p.model.as_str()),
            ("atlas", t.job.as_str(), "sonnet")
        );
        assert_eq!(
            p.tools,
            [
                "Read",
                "Grep",
                "Glob",
                "WebFetch",
                "WebSearch",
                "Edit",
                "Write",
                "Bash"
            ]
        );
        assert_eq!(
            (p.effort.as_deref(), p.approval),
            (Some("high"), Some(Mode::Auto))
        );
        assert_eq!(p.skills, t.pilot.skills);
        // The 8-section block ends its last line with a newline, which the file's body trims.
        assert_eq!(p.body().trim_end(), profile_block(&t, &[]).trim_end());
        for (k, v) in [
            ("seq-agent", "claude"),
            ("seq-model", "sonnet"),
            ("seq-role", "coding"),
            ("seq-permission", "act_then_tell"),
            ("seq-ask-before", "merge, spend, email"),
            ("seq-done-when", "the tests ran green."),
        ] {
            assert_eq!(p.value(k), Some(v), "{k}");
        }
        assert!(
            p.extra().is_empty(),
            "every key is read by Claude Code or Sequence"
        );
        let repo = std::env::temp_dir().join(format!("seq-pilot-export-{}", std::process::id()));
        std::fs::create_dir_all(repo.join(REPO_DIR)).unwrap();
        std::fs::write(repo.join(REPO_DIR).join("atlas.md"), &text).unwrap();
        let loaded = load(Some(&repo));
        let _ = std::fs::remove_dir_all(&repo);
        assert_eq!(loaded.problems, []);
        assert_eq!(loaded.profiles.iter().find(|x| x.name == "atlas"), Some(&p));
        let iris = presets().into_iter().find(|x| x.id == "reviewer").unwrap();
        let p = parse(&export(&iris).unwrap(), Source::Repo).unwrap();
        assert_eq!(
            p.tools,
            ["Read", "Grep", "Glob", "WebFetch", "WebSearch"],
            "read only"
        );
        assert_eq!((p.model.as_str(), p.approval), ("sonnet", Some(Mode::Ask)));
        assert_eq!(
            (p.value("seq-agent"), p.value("seq-model")),
            (Some("codex"), Some("gpt-6.1-sol"))
        );
        let mut odd = atlas();
        odd.id = "o'neil".into();
        assert!(export(&odd).unwrap_err().contains("name"));
    }

    /// Full autonomy (the DM Pilot panel) approves on its own, and its saved ask-before words do not apply (changed
    /// contract: they used to still ask). They stay saved, and apply again once the Pilot is set to Ask first.
    #[test]
    fn full_autonomy_skips_approvals_and_keeps_its_words_for_later() {
        let s = Store::memory_db().unwrap();
        mate(&s, "ada", "Ada");
        let t = s
            .pilot_set(
                "ada",
                &json!({ "permission": "full_autonomy", "ask_before": ["email"] }),
            )
            .unwrap();
        assert_eq!(
            (t.pilot.permission, t.approval),
            (Some(Permission::FullAutonomy), Some(Mode::Skip))
        );
        assert!(
            ask_before(&t).is_empty(),
            "full autonomy asks before nothing"
        );
        assert_eq!(t.pilot.ask_before, ["email"], "the words stay saved");
        let back = s.teammate("ada").unwrap().unwrap();
        assert_eq!(
            back.pilot.permission,
            Some(Permission::FullAutonomy),
            "it reads back as stored"
        );
        let asked = s
            .pilot_set("ada", &json!({ "permission": "ask_first" }))
            .unwrap();
        assert_eq!(
            ask_before(&asked),
            ["email"],
            "Ask first: the saved words apply again"
        );
    }

    #[test]
    fn pilot_set_merges_checks_and_sets_the_approval_mode() {
        let mut s = Store::memory_db().unwrap();
        let seen = hooked(&mut s);
        mate(&s, "ada", "Ada");
        let t = s
            .pilot_set(
                "ada",
                &json!({ "mark": { "family": "hexagon", "lines": 4, "angle": 30, "seed": 2 },
                         "permission": "ask_first", "ask_before": ["merge", "merge", "spend"], "sandbox": "This Mac" }),
            )
            .unwrap();
        assert_eq!(t.approval, Some(Mode::Ask));
        assert_eq!(t.pilot.ask_before, ["merge", "spend"]);
        let t = s
            .pilot_set(
                "ada",
                &json!({ "sandbox": null, "permission": "act_then_tell" }),
            )
            .unwrap();
        assert_eq!(t.pilot.sandbox, None);
        assert_eq!(t.pilot.mark.as_ref().unwrap().family, "hexagon", "kept");
        assert_eq!(
            s.teammate("ada").unwrap().unwrap().approval,
            Some(Mode::Auto)
        );
        for bad in [
            json!({ "mark": { "family": "lines", "lines": 9, "angle": 0 } }),
            json!({ "mark": { "family": "blob", "lines": 3, "angle": 0 } }),
            json!({ "ask_before": ["email", "launch"] }),
            json!({ "permission": "yolo" }),
            json!({ "spend_cap_month_usd": -5 }),
            json!({ "colour": "#fff" }),
            json!([]),
        ] {
            assert_eq!(
                s.pilot_set("ada", &bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
        assert_eq!(
            s.pilot_set("ghost", &json!({})).unwrap_err().code,
            "not_found"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [Change::Pilots, Change::Pilots]
        );
    }

    #[test]
    fn pausing_marks_the_profiles_and_names_the_threads_still_at_work() {
        let s = Store::memory_db().unwrap();
        let ada = mate(&s, "ada", "Ada");
        mate(&s, "bo", "Bo");
        let chat = s.create_thread("nova-pricing", "claude", None).unwrap();
        let busy = side(&s, &ada, Some(chat), "running");
        side(&s, &ada, Some(chat), "done");
        let p = s.pilot_pause("ada", true).unwrap();
        assert_eq!((p.paused, p.running.as_slice()), (true, [busy].as_slice()));
        assert!(s.teammate("ada").unwrap().unwrap().pilot.paused);
        assert!(!s.teammate("bo").unwrap().unwrap().pilot.paused);
        assert_eq!(
            may_start(&s.teammate("ada").unwrap().unwrap()).unwrap_err(),
            "Ada is paused."
        );
        let all = s.pilots_pause_all(true).unwrap();
        assert_eq!(all.pilots, ["ada", "bo"]);
        assert!(s.teammates().unwrap().iter().all(|t| t.pilot.paused));
        s.pilots_pause_all(false).unwrap();
        assert!(s.teammates().unwrap().iter().all(|t| may_start(t).is_ok()));
        assert_eq!(s.pilot_pause("ghost", true).unwrap_err().code, "not_found");
    }

    /// B15 (Pilots have the most autonomy): a new Pilot and the Defaults card start at full autonomy (Act on
    /// its own), and a Pilot stored with Ask first stays Ask first.
    #[test]
    fn a_new_pilot_acts_on_its_own_and_an_existing_ask_first_pilot_stays() {
        let s = Store::memory_db().unwrap();
        assert_eq!(
            s.pilot_defaults().unwrap().permission,
            Some(Permission::FullAutonomy)
        );
        let old: Teammate =
            serde_json::from_value(json!({ "id": "old", "name": "Old", "agent": "claude",
            "permission": "ask_first", "approval": "ask" }))
            .unwrap();
        s.put_teammate(&old).unwrap();
        let t = s
            .pilot_create(&Draft {
                name: "Fresh".into(),
                agent: "claude".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            (t.pilot.permission, t.approval),
            (Some(Permission::FullAutonomy), Some(Mode::Skip))
        );
        let old = s.teammate("old").unwrap().unwrap();
        assert_eq!(old.pilot.permission, Some(Permission::AskFirst));
        assert_eq!(old.approval, Some(Mode::Ask));
    }

    #[test]
    fn a_new_pilot_starts_from_the_defaults() {
        let s = Store::memory_db().unwrap();
        // The defaults carry the named presets (AGENT-SYSTEM 2.5), which are built in, never stored.
        let none = PilotDefaults {
            presets: presets(),
            ..Default::default()
        };
        assert_eq!(s.pilot_defaults().unwrap(), none);
        let d = PilotDefaults {
            agent: Some("claude".into()),
            permission: Some(Permission::AskFirst),
            sandbox: Some("This Mac".into()),
            spend_cap_month_usd: Some(150.0),
            presets: presets(),
            ..Default::default()
        };
        assert_eq!(s.set_pilot_defaults(&d).unwrap(), d);
        assert_eq!(s.pilot_defaults().unwrap(), d);
        assert!(!s.kv(DEFAULTS_KEY).unwrap().unwrap().contains("presets"));
        let t = s
            .pilot_create(&Draft {
                name: "Scout".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(t.agent, "claude");
        assert_eq!(t.pilot.permission, Some(Permission::AskFirst));
        assert_eq!(t.approval, Some(Mode::Ask));
        assert_eq!(t.pilot.sandbox.as_deref(), Some("This Mac"));
        assert_eq!(s.teammate("scout").unwrap().unwrap(), t);
        let again = s
            .pilot_create(&Draft {
                name: "Scout".into(),
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(again.message, "A pilot is already called @scout.");
        let no_agent = PilotDefaults {
            model: Some("x".into()),
            ..Default::default()
        };
        assert_eq!(s.set_pilot_defaults(&no_agent).unwrap_err().code, "invalid");
        let unknown = PilotDefaults {
            agent: Some("nonsense".into()),
            ..Default::default()
        };
        assert_eq!(s.set_pilot_defaults(&unknown).unwrap_err().code, "invalid");
        assert_eq!(
            s.pilot_defaults().unwrap(),
            d,
            "a refused set keeps the old"
        );
    }

    #[test]
    fn the_defaults_offer_lead_scout_shipper_and_reviewer() {
        let s = Store::memory_db().unwrap();
        let p = s.pilot_defaults().unwrap().presets;
        let names: Vec<&str> = p.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Lead", "Scout", "Shipper", "Reviewer"]);
        let role = |id: &str| p.iter().find(|t| t.id == id).unwrap();
        assert_eq!(role("scout").role, "watch");
        assert_eq!(role("scout").pilot.permission, Some(Permission::ReadOnly));
        assert_eq!(
            role("reviewer").pilot.permission,
            Some(Permission::ReadOnly)
        );
        assert_eq!(
            role("shipper").pilot.permission,
            Some(Permission::ActThenTell)
        );
        assert_ne!(
            role("reviewer").agent,
            role("shipper").agent,
            "Reviewer reviews on the other family"
        );
        for t in &p {
            assert_eq!(t.id, crate::teammates::handle_of(&t.name));
            assert!(crate::group::role_id(&t.role).is_some(), "{}", t.role);
            crate::providers::delegate_args(&t.agent, t.model.as_deref(), t.effort.as_deref())
                .unwrap();
            check(&t.pilot).unwrap();
            assert_eq!(t.approval, t.pilot.permission.map(Permission::mode));
            assert!(
                !t.job.is_empty() && t.job.chars().count() <= 120,
                "{}",
                t.job
            );
        }
        let json = serde_json::to_value(s.pilot_defaults().unwrap()).unwrap();
        assert_eq!(json["presets"][3]["id"], "reviewer");
    }

    #[tokio::test]
    async fn a_paused_pilot_does_not_reply_in_a_group_chat() {
        let s = Store::memory_db().unwrap();
        mate(&s, "ada", "Ada");
        let chat = s.create_thread("Launch", "claude", None).unwrap();
        s.add_thread_person(chat, "ana", "Ana").unwrap();
        s.add_thread_teammate(chat, "ada", "ana").unwrap().unwrap();
        // A run would fail to start: the program does not exist. A paused pilot is never started.
        let spec = |_: &Teammate, _: &str| crate::AgentSpec::new("no-such-agent-binary");
        // Control: called on while not paused, Ada is started, and her failed start is her reply.
        let replies = crate::groupchat::group_turn(&s, chat, "ana", "@ada hello", spec)
            .await
            .unwrap();
        let who: Vec<&str> = replies.iter().map(|r| r.member_id.as_str()).collect();
        assert_eq!(who, ["mate:ada"], "control: an Ada not paused is started");
        s.pilot_pause("ada", true).unwrap();
        // Models answer only when called on: the message names Ada, who is paused.
        let replies = crate::groupchat::group_turn(&s, chat, "ana", "@ada hello", spec)
            .await
            .unwrap();
        assert!(replies.is_empty());
        // Pinned to the pause, not to any other reason for silence: the stored line says why nobody answered.
        let last = s
            .messages(chat, 0, 100)
            .unwrap()
            .into_iter()
            .last()
            .map(|m| (m.role, m.kind, m.body));
        assert_eq!(
            last,
            Some(("system".into(), "system".into(), "Ada is paused.".into())),
            "the paused call says why"
        );
    }

    fn step(s: &Store, tid: i64, kind: &str, status: &str) {
        let ev: crate::AgentEvent = serde_json::from_value(
            json!({ "type": "step", "kind": kind, "label": "Opened", "target": "linear.app/pricing", "status": status }),
        )
        .unwrap();
        s.record_event(tid, "claude", "d1", &ev).unwrap();
    }

    fn state_of(s: &Store, id: &str) -> PilotStatus {
        s.pilots_status()
            .unwrap()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap()
    }

    #[test]
    fn status_follows_fake_runs_routines_pauses_and_held_questions() {
        let s = Store::memory_db().unwrap();
        let ada = mate(&s, "ada", "Ada");
        let bo = mate(&s, "bo", "Bo");
        let scout: Teammate = serde_json::from_value(json!({ "id": "scout", "name": "Scout", "agent": "claude",
            "routine": { "every_minutes": 60, "prompt": "Check pricing pages", "enabled": true },
            "routines": [{ "watch": ["web:notion.com/pricing"] }, { "watch": [], "enabled": false }] }))
        .unwrap();
        s.put_teammate(&scout).unwrap();
        let dee = mate(&s, "dee", "Dee");
        mate(&s, "eve", "Eve");
        let chat = s.create_thread("nova-pricing", "claude", None).unwrap();
        let lead = s.create_thread("lead side", "claude", Some(chat)).unwrap();

        let a = side(&s, &ada, Some(lead), "running");
        step(&s, a, "search", "running");
        let st = state_of(&s, "ada");
        assert_eq!(st.state, PilotState::Searching);
        assert_eq!(
            (st.task.as_deref(), st.place.clone(), st.thread_id),
            (Some("Build editor"), Some(format!("n{chat}")), Some(a))
        );
        // #388: a running read is reading, a running edit is writing; a done step is working.
        step(&s, a, "read", "running");
        assert_eq!(state_of(&s, "ada").state, PilotState::Reading);
        step(&s, a, "edit", "running");
        assert_eq!(state_of(&s, "ada").state, PilotState::Writing);
        step(&s, a, "edit", "done");
        assert_eq!(state_of(&s, "ada").state, PilotState::Working);

        let b = side(&s, &bo, Some(chat), "queued");
        assert_eq!(state_of(&s, "bo").state, PilotState::Thinking);
        // #388: a thread held on a question is waiting.
        s.set_status(b, "waiting").unwrap();
        assert_eq!(state_of(&s, "bo").state, PilotState::Waiting);
        s.set_status(b, "running").unwrap();

        let sc = state_of(&s, "scout");
        assert_eq!(
            (sc.state, sc.watching, sc.task),
            (PilotState::Watching, 2, None)
        );

        side(&s, &dee, Some(chat), "running");
        s.pilot_pause("dee", true).unwrap();
        assert_eq!(state_of(&s, "dee").state, PilotState::Paused);
        assert_eq!(state_of(&s, "eve").state, PilotState::Idle);

        s.put_held(
            "ask-1",
            "run-1",
            Some(a),
            "ada",
            "Bash",
            "git push",
            &json!(null),
            i64::MAX,
        )
        .unwrap();
        assert_eq!(state_of(&s, "ada").asks, 1);

        s.set_status(a, "done").unwrap();
        // #388: a pending ask keeps a finished turn waiting on the person; answered, the done
        // thread shows the gathered pose. A failed newest thread is the error mode.
        let st = state_of(&s, "ada");
        assert_eq!(st.state, PilotState::Waiting);
        s.orphan_held().unwrap();
        let held_id = s.held_pending().unwrap()[0].id;
        s.answer_held_with(
            held_id,
            crate::teammates::HeldState::Allowed,
            crate::store::now(),
            |_, _| Ok(()),
        )
        .unwrap();
        let st = state_of(&s, "ada");
        assert_eq!(
            (st.state, st.task.as_deref(), st.place),
            (
                PilotState::Done,
                Some("Build editor"),
                Some(format!("n{chat}"))
            )
        );
        s.set_status(b, "failed").unwrap();
        assert_eq!(state_of(&s, "bo").state, PilotState::Error);
        let ids: Vec<String> = s
            .pilots_status()
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        // Roster order: oldest first, then by id (these profiles carry no created_at).
        assert_eq!(ids, ["ada", "bo", "dee", "eve", "scout"]);
    }

    /// The sidebar's arrow (docs/pilot-states-plan.md): a Pilot that handed work on in a channel reads as handing off
    /// for a minute, naming the task and the channel, then as before. An inbox delivery (the same kind, another shape)
    /// is no hand-off, and the Pilot it went to is not the one handing off.
    #[test]
    fn a_pilot_that_just_handed_work_on_is_handing_off_for_a_minute() {
        let s = Store::memory_db().unwrap();
        mate(&s, "ada", "Ada");
        mate(&s, "bo", "Bo");
        let chan = s.create_thread("#site", "claude", None).unwrap();
        assert_eq!(
            state_of(&s, "ada").state,
            PilotState::Idle,
            "control: idle before"
        );
        s.add_message_by(
            chan,
            "assistant",
            "handoff",
            r#"{"from":1,"to":2,"body":"x"}"#,
            None,
        )
        .unwrap();
        assert_eq!(
            state_of(&s, "ada").state,
            PilotState::Idle,
            "an inbox delivery is no hand-off"
        );
        let row = json!({ "type": "handoff", "from": "mate:ada", "to": "mate:bo", "task": "Write the launch post", "thread": 99 });
        let id = s
            .add_message_by(
                chan,
                "assistant",
                "handoff",
                &row.to_string(),
                Some("mate:ada"),
            )
            .unwrap();
        let st = state_of(&s, "ada");
        assert_eq!(
            (st.state, st.task.as_deref(), st.place, st.thread_id),
            (
                PilotState::HandingOff,
                Some("Write the launch post"),
                Some(format!("n{chan}")),
                Some(chan)
            )
        );
        assert_eq!(
            serde_json::to_value(st.state).unwrap(),
            json!("handing_off")
        );
        assert_eq!(
            state_of(&s, "bo").state,
            PilotState::Idle,
            "the Pilot it went to is not handing off"
        );
        s.conn
            .execute(
                "UPDATE messages SET created_at=created_at-?1 WHERE id=?2",
                rusqlite::params![HANDOFF_SHOWN_MS + 1, id],
            )
            .unwrap();
        assert_eq!(
            state_of(&s, "ada").state,
            PilotState::Idle,
            "a minute on, the arrow is gone"
        );
    }

    #[test]
    fn the_watch_reports_a_change_once() {
        let s = Store::memory_db().unwrap();
        let ada = mate(&s, "ada", "Ada");
        let mut w = PilotsWatch::default();
        assert!(
            w.step(s.pilots_status().unwrap()).is_some(),
            "the first read is news"
        );
        assert!(w.step(s.pilots_status().unwrap()).is_none());
        side(&s, &ada, None, "running");
        let changed = w.step(s.pilots_status().unwrap()).unwrap();
        assert_eq!(changed[0].state, PilotState::Thinking);
        assert!(w.step(s.pilots_status().unwrap()).is_none());
        let json = serde_json::to_value(&changed[0]).unwrap();
        assert_eq!(
            json["where"],
            json!(format!("n{}", changed[0].thread_id.unwrap()))
        );
        assert_eq!(json["state"], "thinking");
    }
}
