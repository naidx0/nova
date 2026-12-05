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
/// The most bytes [`profile_block`] takes, without the memory block after it.
pub const PROFILE_BLOCK_MAX: usize = 1024;

/// The line that tells a Pilot where it runs, so it answers about the work and not about itself.
const WHERE_YOU_ARE: &str = "You work in the chat's project folder: answer about the work, not yourself, then say what you did and what is left.";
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
    /// At most 600 characters, in the profile block.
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

fn cut(s: &str, max: usize) -> &str {
    let mut i = max.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// The block a Pilot's every run starts with (inside `<sequence>`, before the memory block): who it is, its job, voice,
/// what done means, its instructions and rules, the skills it can open (names and descriptions from `skills`, never
/// bodies) and what it asks before. The same profile gives the same bytes, at most [`PROFILE_BLOCK_MAX`]: the skill
/// names are kept, the instructions take the room after them, and the descriptions what is left.
pub fn profile_block(t: &Teammate, skills: &[crate::skills::Skill]) -> String {
    let c = &t.pilot;
    let (role_done, role_words, role_cite) =
        crate::group::role_defaults(&t.role).unwrap_or(("", 80, false));
    let mut head = vec![format!(
        "You are {}, a Pilot in {}. People and other Pilots call you @{}.",
        t.name,
        crate::brand::PRODUCT,
        crate::teammates::handle_of(&t.name)
    )];
    head.push(WHERE_YOU_ARE.into());
    let job = t.job.trim();
    match (job, crate::group::role_brief(&t.role)) {
        ("", Some(brief)) => head.push(brief.to_string()),
        ("", None) => {}
        (job, _) => head.push(format!("Your job: {job}")),
    }
    match c.permission {
        Some(Permission::FullAutonomy) => head.push(
            "Full access: decide and state what you assumed; ask only when truly needed.".into(),
        ),
        Some(Permission::AskFirst) => head.push(
            "Ask first: ask before a risky step; ask one precise question when the person's answer is required.".into(),
        ),
        _ => {}
    }
    let v = c.voice.clone().unwrap_or_default();
    let ask_rule = if c.permission == Some(Permission::FullAutonomy) {
        "decide and note your assumptions when nobody can answer"
    } else {
        match v.asks.as_deref() {
            Some("ask_when_unclear") => "ask when something is unclear",
            _ => "decide and note your assumptions when nobody can answer",
        }
    };
    let mut voice = format!(
        "Voice: at most {} words in a channel reply; {}",
        v.reply_words.unwrap_or(role_words),
        ask_rule
    );
    if v.cite.unwrap_or(role_cite) {
        voice.push_str("; cite the source of each claim");
    }
    if !v.tone.is_empty() {
        voice.push_str(&format!("; tone: {}", v.tone.join(", ")));
    }
    head.push(voice + ".");
    let done = c.done_when.as_deref().unwrap_or(role_done);
    if !done.is_empty() {
        head.push(format!("Done means: {done}"));
    }
    if c.permission == Some(Permission::ReadOnly) {
        head.push("You read and search; you never change files.".into());
    }
    let asks = ask_before(t);
    let gerunds: Vec<&str> = [
        ("email", "email"),
        ("merge", "merging"),
        ("spend", "spending"),
        ("push", "pushing"),
        ("publish", "publishing"),
        ("delete", "deleting"),
    ]
    .iter()
    .filter(|(w, _)| asks.iter().any(|a| a == w))
    .map(|(_, g)| *g)
    .collect();
    let tail = if gerunds.is_empty() {
        String::new()
    } else {
        format!("Ask before: {}.", gerunds.join(", "))
    };
    let found: Vec<(String, String)> = c
        .skills
        .iter()
        .map(
            |id| match skills.iter().find(|s| s.dir == *id || s.name == *id) {
                Some(s) => (
                    s.name.clone(),
                    s.description
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                None => (id.clone(), String::new()),
            },
        )
        .collect();
    let line = |per: usize| {
        let each: Vec<String> = found
            .iter()
            .map(|(n, full)| match cut(full, per.saturating_sub(3)) {
                d if d.len() < full.len() => (n, d.rsplit_once(' ').map_or("", |w| w.0)),
                d => (n, d),
            })
            .map(|(n, d)| match d.trim_end() {
                d if d.is_empty() || per < 16 => n.clone(),
                d => format!("{n} ({d})"),
            })
            .collect();
        format!("Skills you can open: {}.", each.join("; "))
    };
    let names = if found.is_empty() {
        String::new()
    } else {
        line(0)
    };
    let mut notes = vec![];
    if let Some(i) = &c.instructions {
        notes.push(format!("Instructions: {}", i.trim()));
    }
    if !c.rules.is_empty() {
        notes.push(format!("Rules: {}", c.rules.join(" ")));
    }
    let fixed = head.iter().map(|l| l.len() + 1).sum::<usize>() + tail.len();
    let room = PROFILE_BLOCK_MAX.saturating_sub(fixed + names.len() + 2);
    let notes = cut(&notes.join("\n"), room).trim_end().to_string();
    let skills = match found.len() {
        0 => names,
        n => line(room.saturating_sub(notes.len()) / n),
    };
    head.extend([notes, skills, tail].into_iter().filter(|l| !l.is_empty()));
    cut(&head.join("\n"), PROFILE_BLOCK_MAX).to_string()
}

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
        ("seq-role", Some(t.role.clone())),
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

pub(crate) fn check(c: &Pilot) -> Result<(), ApiError> {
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
    if c.instructions.as_deref().is_some_and(|s| bad(s, 600)) {
        return Err(ApiError::invalid(
            "Keep instructions to 1 to 600 characters.",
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
        self.put_teammate(&t)?;
        self.changed(Change::Pilots);
        Ok(t)
    }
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
        let working = self.pilot_threads()?;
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
            json!({ "instructions": "x".repeat(601) }),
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
            .pilot_set("ada", &json!({ "instructions": "x".repeat(600) }))
            .is_ok());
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

    #[test]
    fn the_profile_block_is_the_same_bytes_for_the_same_profile_and_falls_back_to_the_roles_done_when(
    ) {
        let skills = [
            skill("page-watch", "watch pages for\n price changes"),
            skill("summaries", "short summaries of long sources"),
        ];
        let t = atlas();
        let b = profile_block(&t, &skills);
        let again: Teammate = crate::json_from_str(&crate::json_to_string(&t).unwrap()).unwrap();
        assert_eq!(b.as_bytes(), profile_block(&again, &skills).as_bytes());
        let coding = crate::group::role_defaults("coding").unwrap().0;
        assert_eq!(
            b,
            format!(
                "You are Atlas, a Pilot in Sequence Nova. People and other Pilots call you @atlas.\n{where_}\n\
                 Your job: Build what is handed over, in its own worktree, and prove it works.\n\
                 Voice: at most 80 words in a channel reply; decide and note your assumptions when nobody can answer.\n\
                 Done means: {coding}\n\
                 Skills you can open: page-watch (watch pages for price changes); summaries (short summaries of long sources).\n\
                 Ask before: email, merging, spending.",
                where_ = WHERE_YOU_ARE
            )
        );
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
            b.contains(crate::group::role_brief("research").unwrap()),
            "{b}"
        );
        assert!(b.contains("at most 120 words in a channel reply; ask when something is unclear; cite the source of each claim; tone: plain."), "{b}");
        assert!(b.contains("You read and search; you never change files."));
        assert!(
            b.contains("Skills you can open: page-watch; summaries."),
            "an unknown skill is named alone: {b}"
        );
    }

    #[test]
    fn the_profile_block_stays_within_1024_bytes_with_600_character_instructions_and_10_skills() {
        let mut skills = crate::skills::builtin_skills();
        skills.push(skill("ninth", &"long words ".repeat(60)));
        skills.push(skill("tenth", "short"));
        let mut t = atlas();
        t.job = "j".repeat(120);
        t.pilot.skills = skills.iter().map(|s| s.dir.clone()).collect();
        t.pilot.instructions = Some("\u{e9}".repeat(600));
        t.pilot.rules = vec!["Keep it small.".into(); 10];
        let b = profile_block(&t, &skills);
        assert!(b.len() <= PROFILE_BLOCK_MAX, "{} bytes", b.len());
        assert_eq!(b, profile_block(&t, &skills));
        assert!(b.contains("Instructions: \u{e9}\u{e9}"), "{b}");
        assert!(b.ends_with("Ask before: email, merging, spending."), "{b}");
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
        assert!(
            b.contains("tenth (short)"),
            "descriptions fill the room left: {b}"
        );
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
        assert_eq!(p.body().trim_end(), profile_block(&t, &[]));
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

    /// Council (Nov 5 2026): a Pilot's push, publish and delete words ask first in Ask and Auto, and a yes is never a
    /// rule. Changed contract (full autonomy never asks): Skip used to ask them too; it now runs them. A permission this
    /// build does not know holds the run read only.
    #[tokio::test]
    async fn a_pilots_push_publish_and_delete_words_ask_outside_full_autonomy() {
        use crate::approval::{ApprovalHub, Decision};
        let ada: Teammate =
            serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap();
        assert!(ask_before(&ada).is_empty(), "B15: no fixed words");
        let mut ada = ada;
        ada.pilot.ask_before = ["push", "publish", "delete"].map(String::from).to_vec();
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("r", Mode::Skip);
        apply(&hub, "r", &ada);
        for c in ["git push origin main", "npm publish", "gh repo delete a/b"] {
            let input = json!({ "command": c });
            assert_eq!(
                hub.request("r", "Bash", input).await,
                Decision::Allow,
                "Skip runs {c}"
            );
        }
        for mode in [Mode::Ask, Mode::Auto] {
            let (hub, mut asks) = ApprovalHub::new(mode);
            hub.set_run_mode("r", mode);
            apply(&hub, "r", &ada);
            for c in [
                "git push origin main",
                "npm publish",
                "cargo publish",
                "gh repo delete a/b",
                "gh repo delete c/d",
            ] {
                let h = hub.clone();
                let input = json!({ "command": c });
                let call = tokio::spawn(async move { h.request("r", "Bash", input).await });
                let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
                    .await
                    .unwrap_or_else(|_| panic!("{mode:?} ran {c} without asking"))
                    .unwrap();
                assert!(hub.respond(&q.id, Decision::AllowAlways));
                assert!(call.await.unwrap().allowed());
            }
            assert!(
                hub.always_rules().is_empty(),
                "{mode:?}: a yes is never a rule"
            );
        }
        let newer: Teammate = serde_json::from_value(
            json!({ "id": "cy", "name": "Cy", "agent": "claude", "permission": "ask_twice" }),
        )
        .unwrap();
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.set_run_mode("n", Mode::Skip);
        apply(&hub, "n", &newer);
        let write = json!({ "file_path": "a.md", "content": "x" });
        assert_eq!(hub.request("n", "Write", write).await, Decision::Deny);
    }

    /// T55 (a Full autonomy Pilot still asked questions): a Full autonomy Pilot's run in the chat's Ask
    /// mode answers a would-be card Approve on its own and logs one quiet activity row; Ask first still shows the card.
    /// Changed contract (full autonomy never asks): a guardrail word (publish) used to still ask under Full; it runs.
    #[tokio::test]
    async fn full_autonomy_approves_on_its_own_and_logs_one_row_while_ask_first_still_asks() {
        use crate::approval::{ApprovalHub, Decision, ON_ITS_OWN};
        use crate::event::AgentEvent;
        let cap = |p: &str| -> Teammate {
            serde_json::from_value(
                json!({ "id": "ada", "name": "Ada", "agent": "claude", "permission": p }),
            )
            .unwrap()
        };
        let write = || json!({ "file_path": "src/x.rs", "content": "fn main() {}" });
        // Full: no card, one row in the run's chat, the call goes ahead.
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("full", Mode::Ask);
        apply(&hub, "full", &cap("full_autonomy"));
        hub.set_run_pilot("full", false, &["publish".to_string()]);
        let (tx, mut chat) = tokio::sync::mpsc::channel(8);
        hub.attach("full", tx);
        let d = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            hub.request("full", "Write", write()),
        )
        .await
        .expect("Full autonomy waited on a card");
        assert_eq!(d, Decision::Allow);
        assert!(asks.try_recv().is_err(), "no card was raised");
        match chat.try_recv() {
            Ok(AgentEvent::Step { label, target, .. }) => {
                assert_eq!(label, ON_ITS_OWN);
                assert!(target.contains("src/x.rs"), "{target}");
            }
            other => panic!("one quiet activity row, got {other:?}"),
        }
        assert!(chat.try_recv().is_err(), "one row, not more");
        // A guardrail the person turned on does not apply under Full.
        let d = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            hub.request("full", "Bash", json!({ "command": "npm publish" })),
        )
        .await
        .expect("publish waited on a card under Full");
        assert_eq!(d, Decision::Allow);
        assert!(asks.try_recv().is_err(), "no card for publish under Full");
        // Ask first: the card shows.
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("ask", Mode::Ask);
        apply(&hub, "ask", &cap("ask_first"));
        let h = hub.clone();
        let call = tokio::spawn(async move { h.request("ask", "Write", write()).await });
        let q = tokio::time::timeout(std::time::Duration::from_secs(5), asks.recv())
            .await
            .expect("Ask first shows the card")
            .unwrap();
        assert!(hub.respond(&q.id, Decision::Allow));
        assert!(call.await.unwrap().allowed());
    }

    /// autonomy-2 item 4: under Full autonomy `request_tools` and the computer-use ask are approved without a card and
    /// log one quiet row each, like the main path; a plain Pilot's `request_tools` still shows its card.
    #[tokio::test]
    async fn full_autonomy_approves_request_tools_and_computer_use_without_a_card_and_logs_the_row()
    {
        use crate::approval::{ApprovalHub, Decision, ON_ITS_OWN};
        use crate::event::AgentEvent;
        let cap = |p: &str| -> Teammate {
            serde_json::from_value(
                json!({ "id": "ada", "name": "Ada", "agent": "claude", "permission": p }),
            )
            .unwrap()
        };
        let secs = std::time::Duration::from_secs(5);
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("full", Mode::Ask);
        apply(&hub, "full", &cap("full_autonomy"));
        let (tx, mut chat) = tokio::sync::mpsc::channel(8);
        hub.attach("full", tx);
        let mut row = |want: &str| match chat.try_recv() {
            Ok(AgentEvent::Step { label, target, .. }) => {
                assert_eq!(label, ON_ITS_OWN);
                assert!(target.contains(want), "{target}");
            }
            other => panic!("one quiet activity row, got {other:?}"),
        };
        let d = tokio::time::timeout(secs, hub.request_tools("full", "browser"))
            .await
            .expect("request_tools waited on a card under Full");
        assert_eq!(d, Decision::Allow);
        assert!(hub.run_tool_on("full", "browser"));
        row("browser");
        let click = json!({ "action": "left_click", "target": { "app": "Notes" } });
        let d = tokio::time::timeout(secs, hub.request("full", "mcp__seq__computer", click))
            .await
            .expect("the computer-use ask waited on a card under Full");
        assert_eq!(d, Decision::Allow);
        row("Notes");
        assert!(asks.try_recv().is_err(), "no card was raised");
        assert!(chat.try_recv().is_err(), "one row each, not more");
        // A plain Pilot: the card shows.
        let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
        hub.set_run_mode("ask", Mode::Ask);
        apply(&hub, "ask", &cap("ask_first"));
        let h = hub.clone();
        let call = tokio::spawn(async move { h.request_tools("ask", "browser").await });
        let q = tokio::time::timeout(secs, asks.recv())
            .await
            .expect("request_tools asks for a plain Pilot")
            .unwrap();
        assert!(hub.respond(&q.id, Decision::Deny));
        assert_eq!(call.await.unwrap(), Decision::Deny);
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
