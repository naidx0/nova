//! AI teammates: a profile the person makes (name, role, colour, the snake's head shape, model) that a chat
//! treats like a person: named with "@", given tasks in a message, handed work by a lead through `delegate`, and woken by a
//! routine. A teammate runs as a side thread of the chat that asked it (the existing delegate harness), on its own agent and
//! model, with its name and role at the top of its prompt.
//!
//! Stored in the store's `teammates` table, one JSON profile per row: a field a newer build adds is kept by an older one
//! (`extra`), and a field an older row lacks reads as its default, so neither direction loses data.
use crate::approval::Mode;
use crate::store::{now, Store, ThreadStatus};
use rusqlite::{params, OptionalExtension, Result, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The snake's head. The body is always squares. Wave 41 adds four shapes (the UI draws each as one SVG path,
/// `app/ui/src/avatarmath.ts`). A head this build does not know (a newer build's) reads as a square instead of failing the row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Head {
    #[default]
    Square,
    Rounded,
    Circle,
    Hexagon,
    Octagon,
    Diamond,
    Triangle,
}

impl<'de> Deserialize<'de> for Head {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "rounded" => Head::Rounded,
            "circle" => Head::Circle,
            "hexagon" => Head::Hexagon,
            "octagon" => Head::Octagon,
            "diamond" => Head::Diamond,
            "triangle" => Head::Triangle,
            _ => Head::Square,
        })
    }
}

/// What wakes a teammate on its own: every `every_minutes`, and/or an event (`on`, one of [`ROUTINE_EVENTS`]): "app_start"
/// (the app opened), "thread_done" (a side thread in this app finished, other than a routine's own), "pr_opened" (a
/// thread's Ship opened a pull request), "ci_failed" (a thread's pull request's checks went from none failing to some),
/// "error_spike" or "new_email" (told by a connector or the app through `Api::routine_trigger`). The prompt is what it
/// is asked each time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routine {
    #[serde(default)]
    pub every_minutes: Option<u32>,
    #[serde(default)]
    pub on: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub enabled: bool,
    /// The folder it works in (the project that was open when the routine was saved).
    #[serde(default)]
    pub project: Option<String>,
    /// A time of day (local), as the other way to run on a clock: "weekdays 09:00". Exclusive with `every_minutes`. A row
    /// written before this field reads as `None` and runs exactly as it did, and a routine without it writes no `at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
    /// Epoch ms the interval was set (or last changed or switched on), as `at.since` is for a time of day: a first run
    /// before one full interval after it is not owed, so saving a routine does not run it at once. Stamped by
    /// [`check_routine_at`] with `every_minutes`; a value sent by a caller is ignored, and a row written before this
    /// field reads as `None` and runs exactly as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// What the Routines list calls it; absent reads as the start of the prompt ([`routine_title`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What a run may do with nobody watching ([`Access`]); absent reads as [`Access::Read`]. A Read only Pilot's routine
    /// only looks whatever this says ([`only_looks`]). A routine
    /// stored before this field ran with its Pilot's own access; schema 58 makes it only look, with [`ACCESS_NOTICE`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    /// A note the store left when it changed the routine on its own (schema 58: [`ACCESS_NOTICE`]), shown in its row
    /// until the person next saves it: [`check_routine_at`] drops it, and a value sent is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// What a slot missed while this computer slept or the app was closed owes ([`Missed`]); absent is one run on wake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed: Option<Missed>,
}

/// What a routine's run may do with nobody watching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Look and report: the run only reads, as a Read only Pilot's does.
    Read,
    /// The Pilot's own access: a run of the person's own (a Read only Pilot stays read only).
    Work,
}

impl<'de> Deserialize<'de> for Access {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        // Fail closed: a value this build does not know reads as the narrowest.
        Ok(match String::deserialize(d)?.as_str() {
            "work" => Access::Work,
            _ => Access::Read,
        })
    }
}

/// Fingerprint the work, trigger and Pilot restrictions at launch. A synced edit can predate the run that asked
/// for approval, so a timestamp cannot tell whether an answer still applies.
pub fn routine_rev(t: &Teammate) -> Option<String> {
    // New Pilot settings, including fields from a newer build, must invalidate an old answer by default.
    let mut what = serde_json::to_value(t).ok()?;
    let pilot = what.as_object_mut()?;
    for key in ["name", "color", "head", "mark", "created_at"] {
        pilot.remove(key);
    }
    let routine = pilot.get_mut("routine")?.as_object_mut()?;
    for key in ["enabled", "name", "missed", "since", "notice"] {
        routine.remove(key);
    }
    if let Some(at) = routine.get_mut("at").and_then(Value::as_object_mut) {
        at.remove("since");
    }
    what.sort_all_objects();
    let mut rev = crate::proof::sha256_hex(what.to_string().as_bytes());
    rev.truncate(32);
    Some(rev)
}

/// Whether an answer to a question a run of `t`'s routine asked may start the routine again: it is on, and what a run
/// does is what it was when that run started (`asked`, the [`routine_rev`] the run recorded). A run with no recorded
/// version (one an older build started) never may.
pub fn may_resume(t: &Teammate, asked: Option<&str>) -> bool {
    t.routine.as_ref().is_some_and(|r| r.enabled)
        && asked.is_some()
        && routine_rev(t).as_deref() == asked
}

/// What the row of a routine stored before [`Routine::access`] existed says once schema 58 made it only look.
pub const ACCESS_NOTICE: &str =
    "Now only looks. Choose Can make changes to give it its Pilot's access again.";

pub const ALLOW_OFF: &str = "This routine is off. Decline this request to close it.";
pub const ALLOW_CHANGED: &str =
    "This routine changed after it asked. Start a new run to review the current request.";
pub const ALLOW_LINKING: &str = "This routine is still starting. Try again in a moment.";
pub const ALLOW_UNVERSIONED: &str =
    "This run has no saved version, so Nova cannot verify what you would approve.";

/// Why a question that asks the person to pick or type an answer offers no Allow: a yes carries no answer.
pub const ANSWER_IN_THREAD: &str = "It asks for an answer: give it in its thread.";

/// Whether a run of `t`'s routine `r` only looks: the narrower of the routine's access and its Pilot's. Everything but
/// an explicit [`Access::Work`] only looks (fail closed), and so does every routine of a Read only Pilot. Each start,
/// the routing to another computer, the save check and the Routines row read this one answer.
pub fn only_looks(t: &Teammate, r: &Routine) -> bool {
    r.access != Some(Access::Work)
        || t.pilot.permission == Some(crate::pilots::Permission::ReadOnly)
}

/// What a slot owes when it passed while this computer slept or the app was closed ([`owed_late`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Missed {
    /// One run when the app is back, however many slots passed (the run's trigger is "late").
    Run,
    /// No run: one "missed" record says so, and the next slot runs as usual.
    Skip,
}

impl<'de> Deserialize<'de> for Missed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        // Fail closed: a value this build does not know runs nothing it was not asked to.
        Ok(match String::deserialize(d)?.as_str() {
            "run" => Missed::Run,
            _ => Missed::Skip,
        })
    }
}

/// A routine in the shared bot shape: trigger, sources, unattended capability, run budget and folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineProfile {
    #[serde(default)]
    pub trigger: Option<crate::scheduler::Trigger>,
    #[serde(default)]
    pub watch: Vec<String>,
    #[serde(default)]
    pub may: Option<Capability>,
    #[serde(default)]
    pub budget: Option<crate::scheduler::Budget>,
    #[serde(default)]
    pub project: Option<String>,
    /// Missing reads as on and is not written, so only a switched-off routine carries the key; dropping it would turn one on.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// What a routine may do unattended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capability {
    Read,
    Suggest,
    Work,
}

/// A local time of day, on some weekdays or every day. The clock is its own zone (`tz`) when it names one this computer
/// knows, else the machine's own timezone at the time it is read, so a DST change moves nothing the person set: "09:00"
/// stays 09:00 on the wall.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    /// "HH:MM", 24 hours.
    pub time: String,
    /// The days it runs, 0 = Sunday to 6 = Saturday (as `scheduler`'s weekly day); empty is every day.
    #[serde(default)]
    pub weekdays: Vec<u8>,
    /// Epoch ms the schedule was set (or last changed or switched on): a slot before it is not owed, so saving at 10:00 a
    /// routine for 09:00 does not run at once. Stamped by [`check_routine_at`]; a value sent by a caller is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The IANA zone the time is in ("America/New_York"); absent follows this computer's zone ([`zone_of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
}

/// The events a routine can wake on (the blueprint's triggers): a closed set, so a word outside it is refused when set
/// and never fires when a newer build stored it.
pub const ROUTINE_EVENTS: [&str; 6] = [
    "app_start",
    "thread_done",
    "pr_opened",
    "ci_failed",
    "error_spike",
    "new_email",
];
/// Shortest interval, and the least time between two event wakes of one teammate (so a burst of finished threads is one run).
pub const MIN_EVERY_MINUTES: u32 = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Teammate {
    /// The "@" word: the first word of the name, lower case. Kept when the name changes later.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub head: Head,
    /// The agent it runs on (claude, codex, ...).
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// When a lead should hand it work, in a sentence. Not in the create form; an agent or a later screen may set it. The
    /// lead's prompt uses it, else the role.
    #[serde(default)]
    pub routing: Option<String>,
    #[serde(default)]
    pub routine: Option<Routine>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<RoutineProfile>,
    /// Another computer of the same person this teammate runs on (docs/PEER-CHATS-PLAN.md 17d); absent: it runs here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
    /// The most this teammate's runs may do on their own; never more than the chat allows
    /// ([`crate::profiles::effective_mode`]). Absent: the chat's mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<Mode>,
    /// The tools its runs may call (`Read`, `Bash`, ..), enforced by the approval hub for every agent
    /// ([`crate::approval::ApprovalHub::set_run_setup_tools`]). Absent: no limit.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tools_or_none"
    )]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub created_at: i64,
    /// Portable UUIDv7 identity preserved across linked machines so pilot memory and attribution never split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot_uid: Option<String>,
    /// The Pilots redesign's fields (mark, permission, ask_before, sandbox, spend cap, skills, paused, voice,
    /// instructions, done_when, rules, memory, review), all optional.
    /// Declared before `extra` so serde hands them their keys first.
    #[serde(flatten)]
    #[serde(alias = "captain")]
    pub pilot: crate::pilots::Pilot,
    /// Fields a newer build wrote: kept as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Ensures `t.pilot_uid` holds a valid UUIDv7 identifier, minting one if missing or malformed.
pub fn ensure_pilot_uid(t: &mut Teammate) -> &str {
    if t.pilot_uid
        .as_deref()
        .is_some_and(crate::ids::is_valid_uuid_v7)
    {
        return t.pilot_uid.as_deref().unwrap_or("");
    }
    t.pilot_uid.insert(crate::ids::PilotId::new().0).as_str()
}

/// A linked computer: its machine key (64 lowercase hex characters, the peer network's only spelling) and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub key: String,
    #[serde(default)]
    pub name: String,
}

/// Why a device link cannot be stored, or `None`.
pub fn device_problem(d: &Device) -> Option<&'static str> {
    let ok = d.key.len() == 64
        && d.key
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    if !ok {
        return Some("A computer's key is 64 lowercase hex characters.");
    }
    (d.name.chars().count() > 80).then_some("Keep the computer's name to 80 characters.")
}

fn default_color() -> String {
    "#0A84FF".into()
}

/// What the create and edit form sends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub head: Head,
    /// Empty: `pilot_create` takes the default pilot's agent; `validate` refuses it.
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub routing: Option<String>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
}

fn tools_or_none<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<String>>, D::Error> {
    let tools = Option::<Vec<String>>::deserialize(d)?;
    Ok(tools.filter(|v| !v.is_empty()))
}

const EMPTY_TOOLS_PROBLEM: &str =
    "tools: an empty list is ambiguous: omit the key for no limit, or name a tool";

fn validate_tools(t: &Teammate) -> std::result::Result<(), String> {
    if t.tools.as_ref().is_some_and(Vec::is_empty) {
        Err(EMPTY_TOOLS_PROBLEM.into())
    } else {
        Ok(())
    }
}

/// Words a teammate cannot be called by: the agents' own "@" words and the viewer.
pub(crate) const TAKEN: [&str; 10] = [
    "me", "claude", "codex", "gemini", "opencode", "cursor", "grok", "auto", "everyone", "sequence",
];

/// The "@" word of a name: its first word, lower case.
pub fn handle_of(name: &str) -> String {
    name.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// The longest a Pilot's name may be.
pub const NAME_MAX: usize = 32;
/// The multiline identity and scope a Pilot carries into its own turns.
pub const ROLE_MAX: usize = 2000;

/// What a name may hold besides letters and digits: `-`, `_` and `'` anywhere; the rest only after its first word,
/// since the first word is the Pilot's "@" handle and its id (a route, a connector scope, a file stem).
const NAME_EXTRA: &str = "-_'";
const NAME_AFTER_FIRST: &str = "#.,&+()!";

/// A name made fit to store (spaces collapsed), or the one plain sentence that says why not. `taken` holds the
/// handles other Pilots already have. The Pilot's name step asks this on submit, and [`validate`] asks it again.
pub fn check_name(raw: &str, taken: &[String]) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("Give it a name.".into());
    }
    if name.chars().count() > NAME_MAX {
        return Err(format!("Keep the name to {NAME_MAX} characters."));
    }
    let first = name.split(' ').next().unwrap_or_default();
    if !first
        .chars()
        .all(|c| c.is_alphanumeric() || NAME_EXTRA.contains(c))
    {
        return Err("The first word of a name can use letters, digits, - _ and ' only.".into());
    }
    if !name.chars().all(|c| {
        c.is_alphanumeric() || c == ' ' || NAME_EXTRA.contains(c) || NAME_AFTER_FIRST.contains(c)
    }) {
        return Err(
            "A name can use letters, digits, spaces and - _ ' # . , & + ( ) ! only.".into(),
        );
    }
    let handle = handle_of(&name);
    if TAKEN.contains(&handle.as_str()) {
        return Err(format!(
            "@{handle} is taken by an agent. Pick another first name."
        ));
    }
    if taken.contains(&handle) {
        return Err(format!("A teammate is already called @{handle}."));
    }
    Ok(name)
}

/// A draft made into a profile, or the sentence that says why not. `editing` is the id of the profile being changed (its id
/// stays), `others` the rest.
pub fn validate(
    d: &Draft,
    editing: Option<&Teammate>,
    others: &[Teammate],
) -> Result<Teammate, String> {
    let taken: Vec<String> = others
        .iter()
        .filter(|t| editing.is_none_or(|e| e.id != t.id))
        .flat_map(|t| [t.id.clone(), handle_of(&t.name)])
        .collect();
    let name = check_name(&d.name, &taken)?;
    let handle = handle_of(&name);
    let id = editing
        .map(|t| t.id.clone())
        .unwrap_or_else(|| handle.clone());
    let role = d.role.trim().to_owned();
    if role.chars().count() > ROLE_MAX {
        return Err(format!(
            "Keep the identity and scope to {ROLE_MAX} characters."
        ));
    }
    let color = if d.color.trim().is_empty() {
        default_color()
    } else {
        d.color.trim().to_uppercase()
    };
    if !valid_color(&color) {
        return Err("The colour is not a #RRGGBB colour.".into());
    }
    let agent = d.agent.trim().to_lowercase();
    if crate::providers::registry().provider(&agent).is_none() {
        return Err(format!("{} cannot run {agent} yet.", crate::brand::PRODUCT));
    }
    // The model and effort the profile names must start its agent; the reason is the delegate tool's own.
    crate::providers::delegate_args(&agent, d.model.as_deref(), d.effort.as_deref())?;
    let routing = d
        .routing
        .as_deref()
        .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|r| !r.is_empty());
    if routing.as_ref().is_some_and(|r| r.chars().count() > 280) {
        return Err("Keep the routing description to 280 characters.".into());
    }
    if d.tools.as_ref().is_some_and(Vec::is_empty) {
        return Err(EMPTY_TOOLS_PROBLEM.into());
    }
    let trim = |o: &Option<String>| {
        o.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    Ok(Teammate {
        id,
        name,
        role,
        job: editing.map(|t| t.job.clone()).unwrap_or_default(),
        color,
        head: d.head,
        agent,
        model: trim(&d.model),
        effort: trim(&d.effort).map(|e| e.to_lowercase()),
        routing,
        routine: editing.and_then(|t| t.routine.clone()),
        routines: editing.map(|t| t.routines.clone()).unwrap_or_default(),
        device: editing.and_then(|t| t.device.clone()),
        approval: editing.and_then(|t| t.approval),
        tools: d
            .tools
            .clone()
            .or_else(|| editing.and_then(|t| t.tools.clone())),
        created_at: editing.map_or_else(now, |t| t.created_at),
        pilot_uid: editing
            .and_then(|t| t.pilot_uid.clone())
            .or_else(|| Some(crate::ids::PilotId::new().0)),
        pilot: editing.map(|t| t.pilot.clone()).unwrap_or_default(),
        extra: editing.map(|t| t.extra.clone()).unwrap_or_default(),
    })
}

/// A routine made safe to store, or why not.
pub fn check_routine(r: &Routine) -> Result<Routine, String> {
    check_routine_at(None, r, now())
}

/// [`check_routine`] for an edit of `prev` at `now_ms`: a schedule (a time of day or an interval) that is new, changed,
/// or switched on from off starts owing from now; an unchanged one keeps its `since`.
pub fn check_routine_at(
    prev: Option<&Routine>,
    r: &Routine,
    now_ms: i64,
) -> Result<Routine, String> {
    let prompt = r.prompt.trim().to_string();
    if r.enabled && prompt.is_empty() {
        return Err("Say what it should do each time.".into());
    }
    if prompt.chars().count() > 4000 {
        return Err("Keep the routine's prompt to 4000 characters.".into());
    }
    let name = r
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(String::from);
    if name.as_ref().is_some_and(|n| n.chars().count() > 60) {
        return Err("Keep the name to 60 characters.".into());
    }
    let on =
        r.on.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    if let Some(e) = &on {
        if !ROUTINE_EVENTS.contains(&e.as_str()) {
            return Err(format!("A routine cannot wake on {e}."));
        }
    }
    let every = r.every_minutes.filter(|m| *m > 0);
    if every.is_some_and(|m| m < MIN_EVERY_MINUTES) {
        return Err(format!("Run it at most every {MIN_EVERY_MINUTES} minutes."));
    }
    // An interval is owed from when it was set, like `at.since`: unchanged and on keeps its stamp.
    let since = every.map(|m| {
        prev.filter(|p| p.enabled)
            .filter(|p| p.every_minutes == Some(m))
            .and_then(|p| p.since)
            .unwrap_or(now_ms)
    });
    let at = match &r.at {
        None => None,
        Some(a) => {
            if every.is_some() {
                return Err("Pick an interval or a time of day, not both.".into());
            }
            parse_hm(&a.time).ok_or("Give the time as HH:MM, 24 hours.")?;
            if a.weekdays.iter().any(|d| *d > 6) {
                return Err("Days run 0 (Sunday) to 6 (Saturday).".into());
            }
            let mut weekdays = a.weekdays.clone();
            weekdays.sort_unstable();
            weekdays.dedup();
            if weekdays.len() == 7 {
                weekdays.clear();
            }
            let tz =
                a.tz.as_deref()
                    .map(str::trim)
                    .filter(|z| !z.is_empty())
                    .map(String::from);
            let same = prev
                .and_then(|p| p.at.as_ref())
                .filter(|p| p.time == a.time.trim() && p.weekdays == weekdays && p.tz == tz);
            // Only a schedule that changes is checked: a zone this computer stopped knowing never blocks switching
            // the routine off or renaming it (it then runs on this computer's zone, `zone_of`).
            if same.is_none()
                && tz
                    .as_deref()
                    .is_some_and(|z| jiff::tz::TimeZone::get(z).is_err())
            {
                return Err("Pick a time zone this computer knows.".into());
            }
            let kept = same
                .filter(|_| prev.is_some_and(|p| p.enabled))
                .and_then(|p| p.since);
            Some(At {
                time: a.time.trim().to_string(),
                weekdays,
                since: Some(kept.unwrap_or(now_ms)),
                tz,
            })
        }
    };
    if r.enabled && every.is_none() && on.is_none() && at.is_none() {
        return Err("Pick when it runs.".into());
    }
    let access = Some(r.access.unwrap_or(Access::Read));
    let project = r
        .project
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(Routine {
        at,
        since,
        every_minutes: every,
        on,
        prompt,
        name,
        access,
        missed: r.missed,
        enabled: r.enabled,
        project,
        notice: None,
    })
}

/// The block a teammate's own turn starts with (inside `<sequence>`): who it is, its role, and the role preset's brief when the
/// role names one.
pub fn persona(t: &Teammate) -> String {
    let mut s = format!(
        "You are {}, an AI teammate in {}. The person and other agents call you @{}.",
        t.name,
        crate::brand::PRODUCT,
        handle_of(&t.name)
    );
    if !t.role.is_empty() {
        s.push_str(&format!(" Your role: {}.", t.role.trim_end_matches('.')));
    }
    if let Some(b) = crate::group::role_brief(&t.role) {
        s.push(' ');
        s.push_str(b);
    }
    s
}

/// The block a Pilot's own turn starts with ([`crate::pilots::profile_block`]), with the skills it names found among
/// the project's, the person's and Sequence's own (listed only when it names some).
pub fn profile(t: &Teammate, project: Option<&std::path::Path>) -> String {
    let skills = match t.pilot.skills.is_empty() {
        true => vec![],
        false => crate::skills::list_with_builtins(project, crate::skills::home_dir().as_deref()),
    };
    crate::pilots::profile_block(t, &skills)
}

/// A roster entry describes a handoff without copying a multiline prompt into other agents' turns.
pub(crate) fn routing_summary(t: &Teammate) -> String {
    t.routing
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&t.role)
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(280)
        .collect()
}

/// The lines a lead's turn is told about the workspace's teammates (inside `<sequence>`): whom to hand what, and how. `None`
/// when there are none.
pub fn lead_note(all: &[Teammate]) -> Option<String> {
    // A linked computer's teammate is that computer, not a Pilot to hand work to (its runs leave this computer).
    let all: Vec<&Teammate> = all.iter().filter(|t| t.device.is_none()).collect();
    if all.is_empty() {
        return None;
    }
    let mut s = String::from(
        "AI teammates in this workspace. Hand one work with the delegate tool of the seq server and teammate set to its id (no agent or model needed: it runs on its own); the person can also name them with @:",
    );
    for t in all {
        let summary = routing_summary(t);
        let why = if summary.is_empty() {
            "general help"
        } else {
            &summary
        };
        s.push_str(&format!(
            "\n- {} (teammate \"{}\", @{}): {}",
            t.name,
            t.id,
            handle_of(&t.name),
            why
        ));
    }
    Some(s)
}

/// Whether an interval routine is due: its interval has passed since the later of its last start and when the interval
/// was set or switched on (`since`; a row with neither is owed at once, as before) (ms clock).
pub fn due(r: &Routine, last_started: Option<i64>, now_ms: i64) -> bool {
    let Some(every) = r.every_minutes.filter(|_| r.enabled) else {
        return false;
    };
    last_started
        .max(r.since)
        .is_none_or(|t| now_ms - t >= i64::from(every) * 60_000)
}

/// "HH:MM" as (hour, minute), or `None`.
fn parse_hm(v: &str) -> Option<(i8, i8)> {
    let (h, m) = v.trim().split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m) = (h.parse::<i8>().ok()?, m.parse::<i8>().ok()?);
    ((0..=23).contains(&h) && (0..=59).contains(&m)).then_some((h, m))
}

/// The instant of `date` at `hour:minute` in `tz`. A wall time the clock skips (spring forward) moves forward by the gap; one
/// it repeats (fall back) is the earlier instant.
fn slot_ms(date: jiff::civil::Date, h: i8, m: i8, tz: &jiff::tz::TimeZone) -> Option<i64> {
    let z = tz.to_zoned(date.at(h, m, 0, 0)).ok()?;
    Some(z.timestamp().as_millisecond())
}

fn runs_on(at: &At, date: jiff::civil::Date) -> bool {
    at.weekdays.is_empty()
        || at
            .weekdays
            .contains(&(date.weekday().to_sunday_zero_offset() as u8))
}

/// The first slot of `at` strictly after `after_ms`, or `None` for a time that does not parse.
pub fn next_at(at: &At, after_ms: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
    let (h, m) = parse_hm(&at.time)?;
    let mut date = jiff::Timestamp::from_millisecond(after_ms)
        .ok()?
        .to_zoned(tz.clone())
        .date();
    // A slot can land a day off the date it was found from (a DST gap), and the days it runs repeat weekly: 9 days is enough.
    for _ in 0..9 {
        if runs_on(at, date) {
            if let Some(ms) = slot_ms(date, h, m, tz).filter(|ms| *ms > after_ms) {
                return Some(ms);
            }
        }
        date = date.tomorrow().ok()?;
    }
    None
}

/// The newest slot of `at` at or before `now_ms`, or `None`.
pub fn latest_at(at: &At, now_ms: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
    let (h, m) = parse_hm(&at.time)?;
    let mut date = jiff::Timestamp::from_millisecond(now_ms)
        .ok()?
        .to_zoned(tz.clone())
        .date();
    for _ in 0..9 {
        if runs_on(at, date) {
            if let Some(ms) = slot_ms(date, h, m, tz).filter(|ms| *ms <= now_ms) {
                return Some(ms);
            }
        }
        date = date.yesterday().ok()?;
    }
    None
}

/// How late a run for a slot may start when nothing says when the schedule was set (a row written by hand).
const AT_GRACE_MS: i64 = 10 * 60_000;

/// Whether a time-of-day routine owes a run: its newest slot has passed and no run has started since that slot (or since the
/// schedule was set). However many slots a sleep or an outage skipped, that is one run, not one per slot. Never true for
/// a routine without `at`.
pub fn due_at(
    r: &Routine,
    last_started: Option<i64>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> bool {
    owed_slot(r, last_started, now_ms, tz).is_some()
}

fn owed_slot(
    r: &Routine,
    last_started: Option<i64>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> Option<i64> {
    let at = r.at.as_ref().filter(|_| r.enabled)?;
    let slot = latest_at(at, now_ms, &zone_of(at, tz))?;
    match last_started.max(at.since) {
        Some(base) => (slot > base).then_some(slot),
        None => (now_ms - slot < AT_GRACE_MS).then_some(slot),
    }
}

/// The zone `at` is read in: its own when this computer knows it, else `machine` (a zone a newer build stored that this
/// one does not know follows the machine, as an automation's schedule does).
pub fn zone_of(at: &At, machine: &jiff::tz::TimeZone) -> jiff::tz::TimeZone {
    at.tz
        .as_deref()
        .and_then(|z| jiff::tz::TimeZone::get(z).ok())
        .unwrap_or_else(|| machine.clone())
}

/// How long after its slot a run is late: the slot passed while this computer slept or the app was closed, not within the
/// minute tick that starts it ([`owed_late`]).
pub const MISSED_AFTER_MS: i64 = 10 * 60_000;

/// When the run `r` owes now was owed: its time-of-day slot, or the end of its interval. `None` when nothing is owed, or
/// when an interval has no stamp to count from (owed at once, never late).
fn owed_since(
    r: &Routine,
    last_started: Option<i64>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> Option<i64> {
    if let Some(slot) = owed_slot(r, last_started, now_ms, tz) {
        return Some(slot);
    }
    let every = r.every_minutes.filter(|_| due(r, last_started, now_ms))?;
    last_started
        .max(r.since)
        .map(|base| base + i64::from(every) * 60_000)
}

/// Whether the run `r` owes now is for a slot that passed [`MISSED_AFTER_MS`] or more ago: this computer slept or the app
/// was closed through it, and the routine's [`Missed`] policy decides whether it runs late or is skipped.
pub fn owed_late(
    r: &Routine,
    last_started: Option<i64>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> bool {
    owed_since(r, last_started, now_ms, tz).is_some_and(|at| now_ms - at >= MISSED_AFTER_MS)
}

/// When `r` next runs on its own: now when a run is owed, else its next time-of-day slot or the end of its interval.
/// `None` for a routine that is off or only wakes on an event.
pub fn next_run(
    r: &Routine,
    last_started: Option<i64>,
    now_ms: i64,
    tz: &jiff::tz::TimeZone,
) -> Option<i64> {
    if !r.enabled {
        return None;
    }
    if due_at(r, last_started, now_ms, tz) || due(r, last_started, now_ms) {
        return Some(now_ms);
    }
    if let Some(at) = &r.at {
        return next_at(at, now_ms, &zone_of(at, tz));
    }
    let every = r.every_minutes?;
    last_started
        .max(r.since)
        .map(|base| base + i64::from(every) * 60_000)
}

/// What the Routines list calls `r`: its name, else its prompt's first line cut at a word near 48 characters.
pub fn routine_title(r: &Routine) -> String {
    if let Some(name) = r.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let line = r
        .prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.is_empty() {
        return "Routine".into();
    }
    if line.chars().count() <= 48 {
        return line.to_string();
    }
    let mut out = String::new();
    for word in line.split_whitespace() {
        if !out.is_empty() && out.chars().count() + 1 + word.chars().count() > 48 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    let cut: String = out.chars().take(48).collect();
    format!("{cut}\u{2026}")
}

/// Whether an event wakes this routine now (`last_started` keeps two wakes at least [`MIN_EVERY_MINUTES`] apart).
pub fn fires_on(r: &Routine, event: &str, last_started: Option<i64>, now_ms: i64) -> bool {
    r.enabled
        && r.on.as_deref() == Some(event)
        && last_started.is_none_or(|t| now_ms - t >= i64::from(MIN_EVERY_MINUTES) * 60_000)
}

/// The inactivity brake: routines pause once nobody has looked at the app for `hours` (0 turns the brake off). Never seen
/// counts as just seen, so a first start does not pause everything.
pub fn braked(last_seen: Option<i64>, now_ms: i64, hours: u32) -> bool {
    hours > 0 && last_seen.is_some_and(|s| now_ms - s > i64::from(hours) * 3_600_000)
}

/// Default brake, in hours.
pub const DEFAULT_BRAKE_HOURS: u32 = 12;
const BRAKE_KEY: &str = "routines.brake_hours";
const SEEN_KEY: &str = "routines.seen_at";

/// The `app_kv` key naming the teammate whose direct message `thread` is, set when that DM is first opened.
pub fn dm_thread_key(thread: i64) -> String {
    format!("dm.thread.{thread}")
}

/// A Pilot's row, written here or taken from another computer's log.
pub(crate) fn write_teammate(c: &rusqlite::Connection, t: &Teammate) -> Result<()> {
    let json = crate::json_to_string(t).unwrap_or_default();
    let new = c
        .query_row("SELECT 1 FROM teammates WHERE id=?1", [&t.id], |_| Ok(()))
        .optional()?
        .is_none();
    if new {
        // A new Pilot is a fresh bot: ids come from presets and first names, so one can take
        // the id a removed Pilot had. That Pilot's DM is let go; it stays as a plain thread no Pilot owns.
        let key = format!("teammate.{}.dm", t.id);
        let dm: Option<String> = c
            .query_row("SELECT value FROM app_kv WHERE key=?1", [&key], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(thread) = dm.and_then(|v| v.parse::<i64>().ok()) {
            c.execute("DELETE FROM app_kv WHERE key=?1", [dm_thread_key(thread)])?;
        }
        c.execute("DELETE FROM app_kv WHERE key=?1", [key])?;
    }
    c.execute(
        "INSERT INTO teammates(id, profile, created_at, updated_at) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET profile=excluded.profile, updated_at=excluded.updated_at",
        params![t.id, json, t.created_at, now()],
    )?;
    Ok(())
}

/// One routine run: when it started, why, how it ended, and the thread it ran in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineRun {
    pub id: i64,
    pub teammate: String,
    /// "every" (the interval), or the event's name.
    pub trigger: String,
    /// running | done | failed | skipped
    pub status: String,
    pub thread_id: Option<i64>,
    pub note: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

/// The ended runs of one routine its history keeps, never counting one still open: the store's `routine_runs_kept`
/// triggers drop older ones whenever a run ends, whoever ends it.
pub const ROUTINE_RUNS_KEPT: usize = 50;

/// How long a routine's question waits for the owner before it is denied (wave 35; a setting, 1 to 168 hours).
pub const DEFAULT_HOLD_HOURS: u32 = 4;
const HOLD_KEY: &str = "routines.hold_hours";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldState {
    Pending,
    Allowed,
    Denied,
    Expired,
    Abandoned,
}

impl HeldState {
    pub fn can_transition_to(self, target: Self) -> bool {
        self == Self::Pending && target != Self::Pending
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Abandoned => "abandoned",
        }
    }
}

/// A routine's question waiting for the owner ("Waiting on you"), kept across a restart. `live` is false once the app that
/// asked it has closed: its CLI is gone, so a yes re-runs the routine with that one call allowed, and a no ends the run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldAsk {
    pub id: i64,
    /// The approval hub's id while it is live (what `respond_approval` takes).
    pub ask_id: String,
    pub run_id: String,
    pub thread_id: Option<i64>,
    pub teammate: String,
    pub tool: String,
    pub label: String,
    pub input: Value,
    pub asked_at: i64,
    pub deadline: i64,
    pub live: bool,
    /// pending | allowed | denied | expired
    pub state: String,
}

/// A bounded, safe-to-render summary of a routine approval. It deliberately contains no tool arguments or run identifiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAskSummary {
    pub id: i64,
    pub thread_id: Option<i64>,
    pub teammate: String,
    pub tool: String,
    pub label: String,
    pub asked_at: i64,
    pub deadline: i64,
    pub live: bool,
    pub can_allow: bool,
    pub answer_in_thread: bool,
    pub allow_unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAskPage {
    pub items: Vec<HeldAskSummary>,
    pub total: usize,
    pub next_after_id: Option<i64>,
}

pub const HELD_ASK_PAGE_MAX: usize = 50;

/// One legal move of the held-question machine. The machine's state is the row's `state`, `live`
/// and `deadline` columns: a question is asked pending and live, detaches when the app that asked
/// it closes, and is decided exactly once — by the live hub, by the owner inside the deadline, or
/// by the sweep past it. Every move's from-set is stated once here; call sites never restate one.
#[derive(Debug, Clone, Copy)]
enum HeldMove {
    /// pending+live -> pending, detached: the app that asked is gone.
    Detach,
    /// pending+live -> decided: the hub settled its own question.
    LiveSettle(HeldState),
    /// pending+detached, deadline ahead -> decided: the owner answered.
    OwnerAnswer(HeldState),
    /// pending+detached, deadline past -> expired: the hold ran out.
    Sweep,
}

/// Which rows a move writes: all matching rows (the orphan sweep), one row by id, or one run's.
enum HeldKey<'a> {
    All,
    Id(i64),
    Run(&'a str),
}

/// The machine's only writer. `?1` is the row key, `?2` the written state, `?3` the decision time.
/// A row outside the move's from-set writes nothing and counts 0: the move is refused, not forced.
fn held_move(
    conn: &rusqlite::Connection,
    key: HeldKey<'_>,
    mv: HeldMove,
    now_ms: i64,
) -> Result<usize> {
    let (set, guard) = match mv {
        HeldMove::Detach => ("live=0", "state='pending' AND live=1"),
        HeldMove::LiveSettle(_) => ("state=?2, decided_at=?3", "state='pending' AND live=1"),
        HeldMove::OwnerAnswer(_) => (
            "state=?2, decided_at=?3",
            "state='pending' AND live=0 AND deadline>?3",
        ),
        HeldMove::Sweep => (
            "state=?2, decided_at=?3",
            "state='pending' AND live=0 AND deadline<=?3",
        ),
    };
    let to = match mv {
        HeldMove::LiveSettle(s) | HeldMove::OwnerAnswer(s) => s,
        HeldMove::Sweep => HeldState::Expired,
        HeldMove::Detach => HeldState::Pending,
    };
    let cond = match &key {
        HeldKey::All => guard.to_string(),
        HeldKey::Id(_) => format!("id=?1 AND {guard}"),
        HeldKey::Run(_) => format!("run_id=?1 AND {guard}"),
    };
    let sql = format!("UPDATE held_approvals SET {set} WHERE {cond}");
    let n = match (key, mv) {
        (HeldKey::All, _) => conn.execute(&sql, [])?,
        (HeldKey::Id(id), HeldMove::Detach) => conn.execute(&sql, params![id])?,
        (HeldKey::Id(id), _) => conn.execute(&sql, params![id, to.as_str(), now_ms])?,
        (HeldKey::Run(run), HeldMove::Detach) => conn.execute(&sql, params![run])?,
        (HeldKey::Run(run), _) => conn.execute(&sql, params![run, to.as_str(), now_ms])?,
    };
    Ok(n)
}

/// The `teammate` marker stored first in a teammate's side thread (`messages` kind "teammate"; not text, so no prompt
/// carries it): a reopened thread draws the teammate's snake and keeps its persona on later turns.
pub fn marker(t: &Teammate) -> String {
    serde_json::json!({ "type": "teammate", "id": t.id, "name": t.name, "color": t.color, "head": t.head }).to_string()
}

// A local integer is meaningful only beside its original binding. A copied task can
// show a terminal receipt, never an inferred success or a locally stoppable run.
pub(crate) const PILOT_TASKS: &str = "
    SELECT c.id AS card,c.thread_id AS dm,t.id,t.title,t.updated_at,
        CASE WHEN k.value=CAST(t.id AS TEXT) AND owner.id IS NULL THEN t.status
             ELSE COALESCE((SELECT body FROM messages WHERE thread_id=t.id
                 AND kind='pilot_task_status' AND body IN ('done','failed','stopped')
                 ORDER BY id LIMIT 1),'linked') END AS status
    FROM (SELECT id,thread_id,CASE WHEN json_valid(body) THEN json_extract(body,'$.thread_uid') END AS task_uid
          FROM messages WHERE kind='pilot_task') c
    LEFT JOIN app_kv k ON k.key='pilot_task.card.' || c.id
    LEFT JOIN sync_uids u ON u.kind='thread' AND u.uid=c.task_uid
    JOIN threads t ON t.id=CASE WHEN c.task_uid IS NULL THEN k.value ELSE u.local END
    LEFT JOIN sync_thread_owner owner ON owner.id=t.id";

impl Store {
    /// Stored profiles with an empty, legacy tools list load as unlimited; expose the ambiguity as a repairable problem.
    pub fn teammate_problems(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT id, profile FROM teammates ORDER BY created_at, id")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(id, json)| {
                let value: Value = crate::json_from_str(&json).ok()?;
                (value
                    .get("tools")
                    .is_some_and(|v| v.as_array().is_some_and(Vec::is_empty)))
                .then(|| format!("{id}: {EMPTY_TOOLS_PROBLEM}"))
            })
            .collect())
    }

    pub fn teammates_in_workspace(
        &self,
        workspace: Option<&str>,
    ) -> std::result::Result<Vec<Teammate>, String> {
        let all = self.teammates().map_err(|e| e.to_string())?;
        let Some(home) = workspace else {
            return Ok(all);
        };
        let mut scoped = Vec::new();
        for t in all {
            if self
                .mem_home(&crate::memlayers::Who::Teammate(t.id.clone()))?
                .as_deref()
                == Some(home)
            {
                scoped.push(t);
            }
        }
        Ok(scoped)
    }

    pub fn teammates(&self) -> Result<Vec<Teammate>> {
        let mut st = self
            .conn
            .prepare("SELECT profile FROM teammates ORDER BY created_at, id")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        // A row this build cannot read is skipped, never deleted: a later build may read it.
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|j| crate::json_from_str(&j).ok())
            .collect())
    }

    pub fn teammate(&self, id: &str) -> Result<Option<Teammate>> {
        Ok(self
            .conn
            .query_row("SELECT profile FROM teammates WHERE id=?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .and_then(|j| crate::json_from_str(&j).ok()))
    }

    /// True when the thread carries a `teammate` marker, whether or not that teammate can still be loaded.
    pub fn thread_has_teammate_marker(&self, thread_id: i64) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM messages WHERE thread_id=?1 AND kind='teammate' LIMIT 1",
                [thread_id],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// The teammate whose side thread this is (its `teammate` marker), while it still exists.
    pub fn thread_teammate(&self, thread_id: i64) -> Option<Teammate> {
        let body: String = self
            .conn
            .query_row(
                "SELECT body FROM messages WHERE thread_id=?1 AND kind='teammate' ORDER BY id LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()?;
        let id = crate::json_from_str::<Value>(&body).ok()?["id"]
            .as_str()?
            .to_string();
        self.teammate(&id).ok().flatten()
    }

    /// The card travels with a portable thread id. Only the creator keeps the local Stop binding.
    pub fn create_pilot_task(
        &self,
        dm: i64,
        (pilot, pick): (&Teammate, &crate::providers::DelegateRun),
        title: &str,
        draft: &str,
        folder: &str,
        runs: &crate::runs::RunRegistry,
    ) -> Result<(i64, String), crate::chatapi::ApiError> {
        let tx = self.conn.unchecked_transaction()?;
        let task = self.create_thread_as(title, &pilot.agent, None, "chat", Some(folder))?;
        crate::store::set_thread_status_tx(&tx, task, ThreadStatus::Queued, now())?;
        self.add_message(task, "agent", "teammate", &marker(pilot))?;
        if let Some(model) = pick.model.as_deref() {
            self.turn_switch_model(task, &pilot.agent, model, pick.effort.as_deref())?;
        }
        let mode = pilot
            .pilot
            .permission
            .map(|p| p.mode())
            .or(pilot.approval)
            .unwrap_or(Mode::Ask);
        self.set_next_mode(task, mode)?;
        if !draft.is_empty() {
            self.add_message(dm, "user", "text", draft)?;
        }
        let uid = self
            .sync_uid("thread", &task.to_string())
            .map_err(crate::chatapi::ApiError::invalid)?;
        let card = self.add_message_by(
            dm,
            "agent",
            "pilot_task",
            &serde_json::json!({"title": title, "thread_uid": uid}).to_string(),
            Some(&crate::groupchat::mate_member_id(&pilot.id)),
        )?;
        self.set_kv(&format!("pilot_task.card.{card}"), &task.to_string())?;
        let run = runs.run_id(task, &pilot.agent);
        self.set_kv(
            &format!("pilot_task.pending.{task}"),
            &format!("{dm}:{run}"),
        )?;
        tx.commit()?;
        Ok((task, run))
    }

    /// Consume the local return and write its message together. After a crash only the
    /// settlement of this exact run is evidence of completion, never the thread's last text.
    pub fn finish_pilot_task(&self, task: i64) -> Result<Option<i64>> {
        use crate::settle::RunStatus;
        let tx = self.conn.unchecked_transaction()?;
        let key = format!("pilot_task.pending.{task}");
        let Some(binding) = self.kv(&key)? else {
            return Ok(None);
        };
        let (dm, run) = binding
            .split_once(':')
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let dm = dm
            .parse::<i64>()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let Some(thread) = self.thread(task)? else {
            self.delete_kv(&key)?;
            tx.commit()?;
            return Ok(None);
        };
        let Some(pilot) = self
            .dm_teammate(dm)?
            .filter(|who| self.thread_teammate(task).is_some_and(|t| t.id == *who))
        else {
            self.delete_kv(&key)?;
            tx.commit()?;
            return Ok(None);
        };
        let summary = self
            .settle_summary(task, run)
            .ok()
            .flatten()
            .map(|s| s.summary);
        let (state, report) = match summary.as_ref().map(|s| s.run_status) {
            Some(RunStatus::Finished) => {
                let text = summary
                    .as_ref()
                    .and_then(|s| s.run_output.as_ref())
                    .map(|o| o.text.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("No written answer. Open the thread for details.");
                (ThreadStatus::Done, crate::team::task_excerpt(text, 600))
            }
            Some(RunStatus::Stopped) => (ThreadStatus::Stopped, "I stopped this task.".into()),
            Some(RunStatus::Failed) => (
                ThreadStatus::Failed,
                "This task failed. Open the thread for details.".into(),
            ),
            _ => (
                ThreadStatus::Failed,
                "This task failed before I could confirm a result.".into(),
            ),
        };
        let line = format!("{}\n{report}", thread.title);
        crate::store::set_thread_status_tx(&tx, task, state, now())?;
        self.add_message(task, "agent", "pilot_task_status", state.as_str())?;
        self.delete_kv(&key)?;
        self.add_message_by(
            dm,
            "agent",
            "text",
            &line,
            Some(&crate::groupchat::mate_member_id(&pilot)),
        )?;
        tx.commit()?;
        Ok(Some(dm))
    }

    pub fn recover_pilot_tasks(&self) -> Result<()> {
        let tasks = self.conn.prepare("SELECT CAST(substr(key,length('pilot_task.pending.')+1) AS INTEGER) FROM app_kv WHERE key GLOB 'pilot_task.pending.*'")?
            .query_map([], |r| r.get::<_,i64>(0))?.collect::<Result<Vec<_>>>()?;
        for task in tasks {
            self.finish_pilot_task(task)?;
        }
        Ok(())
    }

    /// Store a Pilot and log it for the person's other computers ([`crate::memlayers::oplog::pilot_logged`]).
    pub fn put_teammate(&self, t: &Teammate) -> Result<()> {
        validate_tools(t).map_err(|_| rusqlite::Error::InvalidQuery)?;
        write_teammate(&self.conn, t)?;
        crate::memlayers::oplog::pilot_logged(&self.conn, &t.id, Some(t))
    }

    /// Save the profile and its local DM together. A failed greeting must leave the handle free to retry.
    pub fn save_teammate_profile(
        &self,
        t: &Teammate,
        workspace: Option<&str>,
        update_dm: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        self.put_teammate(t).map_err(|e| e.to_string())?;
        if let Some(home) = workspace {
            self.mem_set_home(&crate::memlayers::Who::Teammate(t.id.clone()), Some(home))?;
        }
        update_dm()?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn remove_teammate(&self, id: &str) -> Result<bool> {
        let stand_in = self.teammate(id)?.is_some_and(|t| t.device.is_some());
        let gone = self
            .conn
            .execute("DELETE FROM teammates WHERE id=?1", [id])?
            > 0;
        if gone && !stand_in {
            crate::memlayers::oplog::pilot_logged(&self.conn, id, None)?;
        }
        Ok(gone)
    }

    /// The teammate whose direct message `thread` is, if it is one ([`dm_thread_key`]).
    pub fn dm_teammate(&self, thread: i64) -> Result<Option<String>> {
        Ok(self.kv(&dm_thread_key(thread))?.filter(|v| !v.is_empty()))
    }

    pub fn kv(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM app_kv WHERE key=?1", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_kv(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_kv(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM app_kv WHERE key=?1", [key])?;
        Ok(())
    }

    pub fn brake_hours(&self) -> u32 {
        self.kv(BRAKE_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_BRAKE_HOURS)
    }

    pub fn set_brake_hours(&self, h: u32) -> Result<()> {
        self.set_kv(BRAKE_KEY, &h.min(24 * 30).to_string())
    }

    pub fn seen_at(&self) -> Option<i64> {
        self.kv(SEEN_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
    }

    /// The person looked at the app (the inactivity brake's clock).
    pub fn mark_seen(&self, at: i64) -> Result<()> {
        self.set_kv(SEEN_KEY, &at.to_string())
    }

    pub fn begin_routine_run(
        &self,
        teammate: &str,
        trigger: &str,
        status: &str,
        note: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO routine_runs(teammate, trigger, status, note, started_at, ended_at) VALUES(?1, ?2, ?3, ?4, ?5, CASE WHEN ?3='running' THEN NULL ELSE ?5 END)",
            params![teammate, trigger, status, note, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Record a run of `teammate`'s routine starting, with the [`routine_rev`] it starts at.
    pub fn start_routine_run(
        &self,
        teammate: &str,
        trigger: &str,
        rev: Option<&str>,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO routine_runs(teammate, trigger, status, note, started_at, ended_at, rev) VALUES(?1, ?2, 'running', '', ?3, NULL, ?4)",
            params![teammate, trigger, now(), rev],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every approved relaunch not started yet (an app that stopped between saving a prior-session Allow and starting the
    /// teammate's replacement run), oldest first.
    pub fn resume_intents(&self) -> Result<Vec<ResumeIntent>> {
        let mut st = self.conn.prepare(
            "SELECT key, value FROM app_kv WHERE substr(key, 1, length(?1))=?1 ORDER BY key",
        )?;
        let rows = st.query_map([RESUME_INTENT_PREFIX], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (key, value) = row?;
            let v: Value = crate::json_from_str(&value).unwrap_or(Value::Null);
            out.push(ResumeIntent {
                key,
                // An intent an older build saved also names a one-time `grant`; full auto needs none, so it is not read.
                teammate: v["teammate"].as_str().unwrap_or_default().to_string(),
                rev: v["rev"].as_str().map(String::from),
            });
        }
        Ok(out)
    }

    /// Start the routine run an approved relaunch asked for and consume the relaunch in one transaction, so one approval
    /// starts at most one run. `None` when it was already consumed.
    pub fn begin_routine_run_for_intent(
        &self,
        key: &str,
        teammate: &str,
        trigger: &str,
        rev: Option<&str>,
    ) -> Result<Option<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        if tx.execute("DELETE FROM app_kv WHERE key=?1", [key])? == 0 {
            return Ok(None);
        }
        let id = self.start_routine_run(teammate, trigger, rev)?;
        tx.commit()?;
        Ok(Some(id))
    }

    /// Forget an approved relaunch that can no longer run (its teammate or routine is gone).
    pub fn drop_resume_intent(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM app_kv WHERE key=?1", [key])?;
        Ok(())
    }

    /// Called under the thread creation lock, before the agent or its delegates can ask.
    pub fn mark_routine_linking(&self, thread_id: i64) {
        self.linking_routines.borrow_mut().insert(thread_id);
    }

    pub fn set_routine_thread(&self, run: i64, thread_id: i64) -> Result<()> {
        let linked = self.conn.execute(
            "UPDATE routine_runs SET thread_id=?2 WHERE id=?1",
            params![run, thread_id],
        )?;
        if linked == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        self.linking_routines.borrow_mut().remove(&thread_id);
        Ok(())
    }

    /// End the open run of a routine by its id.
    pub fn end_routine_run(&self, run: i64, status: &str, note: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE routine_runs SET status=?2, note=?3, ended_at=?4 WHERE id=?1 AND ended_at IS NULL",
            params![run, status, note, now()],
        )?;
        Ok(())
    }

    /// End the open run whose thread just finished, if any (a no-op for every other thread). Returns whether one ended.
    pub fn end_routine_run_of_thread(
        &self,
        thread_id: i64,
        status: &str,
        note: &str,
    ) -> Result<bool> {
        let note: String = note.chars().take(400).collect();
        Ok(self.conn.execute(
            "UPDATE routine_runs SET status=?2, note=?3, ended_at=?4 WHERE thread_id=?1 AND ended_at IS NULL",
            params![thread_id, status, note, now()],
        )? > 0)
    }

    pub fn is_routine_thread(&self, thread_id: i64) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM routine_runs WHERE thread_id=?1",
                [thread_id],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// The [`routine_rev`] the routine run that thread `thread_id` belongs to started at, if it is one and recorded it.
    pub fn routine_run_rev_of_thread(&self, thread_id: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT rev FROM routine_runs WHERE thread_id=?1 ORDER BY id DESC LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
    }

    /// When a teammate's routine last started a run (skipped runs do not count).
    pub fn last_routine_start(&self, teammate: &str) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT MAX(started_at) FROM routine_runs WHERE teammate=?1 AND status!='skipped'",
                [teammate],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
    }

    pub fn hold_hours(&self) -> u32 {
        self.kv(HOLD_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_HOLD_HOURS)
    }

    pub fn set_hold_hours(&self, h: u32) -> Result<()> {
        self.set_kv(HOLD_KEY, &h.clamp(1, 168).to_string())
    }

    /// Keep a routine's question (asked now by the live app). Returns its row id.
    #[allow(clippy::too_many_arguments)]
    pub fn put_held(
        &self,
        ask_id: &str,
        run_id: &str,
        thread_id: Option<i64>,
        teammate: &str,
        tool: &str,
        label: &str,
        input: &Value,
        deadline: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO held_approvals(ask_id, run_id, thread_id, teammate, tool, label, input, asked_at, deadline) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![ask_id, run_id, thread_id, teammate, tool, label, input.to_string(), now(), deadline],
        )?;
        let id = self.conn.last_insert_rowid();
        self.notify_held(ask_id, thread_id, teammate, label);
        Ok(id)
    }

    fn held_where(&self, cond: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<HeldAsk>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT id, ask_id, run_id, thread_id, teammate, tool, label, input, asked_at, deadline, live, state FROM held_approvals WHERE {cond} ORDER BY id"
        ))?;
        let rows = st.query_map(p, |r| {
            Ok(HeldAsk {
                id: r.get(0)?,
                ask_id: r.get(1)?,
                run_id: r.get(2)?,
                thread_id: r.get(3)?,
                teammate: r.get(4)?,
                tool: r.get(5)?,
                label: r.get(6)?,
                input: crate::json_from_str(&r.get::<_, String>(7)?).unwrap_or(Value::Null),
                asked_at: r.get(8)?,
                deadline: r.get(9)?,
                live: r.get::<_, i64>(10)? != 0,
                state: r.get(11)?,
            })
        })?;
        rows.collect()
    }

    /// Every question still waiting for the owner, oldest first.
    pub fn held_pending(&self) -> Result<Vec<HeldAsk>> {
        self.held_where("state='pending'", &[])
    }

    /// Count pending questions without loading or deserializing their tool arguments.
    pub fn held_pending_count(&self) -> Result<usize> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM held_approvals WHERE state='pending'",
            [],
            |r| r.get(0),
        )
    }

    /// Live holds also include ordinary automations and linked turns, which have no routine run to resume.
    pub fn routine_allow_problem(
        &self,
        teammate: &str,
        thread: Option<i64>,
        live: bool,
    ) -> Result<Option<&'static str>> {
        // A delegate can have its own Pilot or none. Its nearest routine ancestor owns the approval.
        let mut current = thread;
        let mut seen = std::collections::HashSet::new();
        let run = loop {
            let Some(id) = current else { break None };
            if !seen.insert(id) {
                return Err(rusqlite::Error::InvalidQuery);
            }
            if live && self.linking_routines.borrow().contains(&id) {
                return Ok(Some(ALLOW_LINKING));
            }
            let found = self.conn.query_row(
                "SELECT teammate,rev FROM routine_runs WHERE thread_id=?1 ORDER BY id DESC LIMIT 1",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            ).optional()?;
            if found.is_some() || !live {
                break found;
            }
            current = self
                .conn
                .query_row("SELECT parent_id FROM threads WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .optional()?
                .flatten();
        };
        let teammate = if live {
            let Some((owner, _)) = &run else {
                return Ok(None);
            };
            owner.as_str()
        } else {
            teammate
        };
        let Some(t) = self.teammate(teammate)? else {
            return Ok(Some("This Pilot is no longer available."));
        };
        let asked = run
            .as_ref()
            .filter(|(id, _)| id == teammate)
            .and_then(|(_, rev)| rev.as_deref());
        Ok(if t.device.is_some() {
            Some("This Pilot runs on another device. Nova cannot approve this request here.")
        } else if t.routine.is_none() {
            Some("This routine is no longer available.")
        } else if may_resume(&t, asked) {
            None
        } else if !t.routine.as_ref().is_some_and(|r| r.enabled) {
            Some(ALLOW_OFF)
        } else if asked.is_none() {
            Some(ALLOW_UNVERSIONED)
        } else {
            Some(ALLOW_CHANGED)
        })
    }

    /// A thread's approval card answers the same live question as the Routines list.
    pub fn may_answer_live_held(&self, ask_id: &str, run_id: &str) -> Result<bool> {
        let held = self.held_where(
            "ask_id=?1 AND run_id=?2 AND live=1 AND state='pending'",
            &[&ask_id, &run_id],
        )?;
        let Some(h) = held.first() else {
            return Ok(false);
        };
        Ok(self
            .routine_allow_problem(&h.teammate, h.thread_id, true)?
            .is_none())
    }

    /// Return a bounded oldest-first page. The cursor is exclusive so newly inserted rows never shift earlier pages.
    pub fn held_pending_page(&self, after_id: Option<i64>, limit: usize) -> Result<HeldAskPage> {
        let limit = limit.clamp(1, HELD_ASK_PAGE_MAX);
        let total = self.held_pending_count()?;
        let mut st = self.conn.prepare(
            "SELECT id,thread_id,teammate,tool,label,asked_at,deadline,live,input FROM held_approvals
             WHERE state='pending' AND (?1 IS NULL OR id>?1) ORDER BY id ASC LIMIT ?2",
        )?;
        let rows = st.query_map(params![after_id, limit as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
            ))
        })?;
        let raw = rows.collect::<Result<Vec<_>>>()?;
        drop(st);
        let items = raw
            .into_iter()
            .map(
                |(id, thread_id, teammate, tool, label, asked_at, deadline, live, input)| {
                    let input: Value = crate::json_from_str(&input).unwrap_or(Value::Null);
                    let problem = self.routine_allow_problem(&teammate, thread_id, live)?;
                    let form = crate::asks::vendor_fields(&tool, &input).is_some();
                    let answer_in_thread = live && form && problem.is_none();
                    let form_reason = if live {
                        ANSWER_IN_THREAD
                    } else {
                        "The run that needed an answer has ended. Start a new run to answer it."
                    };
                    let reason = problem.or(form.then_some(form_reason));
                    let scrub = |value: &str, cap: usize| {
                        crate::proof::redact(value)
                            .chars()
                            .take(cap)
                            .collect::<String>()
                    };
                    Ok(HeldAskSummary {
                        id,
                        thread_id,
                        teammate: scrub(&teammate, 160),
                        tool: scrub(&tool, 120),
                        label: scrub(&label, 500),
                        asked_at,
                        deadline,
                        live,
                        answer_in_thread,
                        can_allow: reason.is_none(),
                        allow_unavailable_reason: reason.map(String::from),
                    })
                },
            )
            .collect::<Result<Vec<_>>>()?;
        let next_after_id = (items.len() == limit)
            .then(|| items.last().map(|item| item.id))
            .flatten();
        Ok(HeldAskPage {
            items,
            total,
            next_after_id,
        })
    }

    pub fn held(&self, id: i64) -> Result<Option<HeldAsk>> {
        Ok(self.held_where("id=?1", &[&id])?.into_iter().next())
    }

    /// The app started: every question an earlier run of it asked is no longer live (its CLI is gone). Returns how many.
    pub fn orphan_held(&self) -> Result<usize> {
        held_move(&self.conn, HeldKey::All, HeldMove::Detach, now())
    }

    /// The run `run_id` ended: its still-pending questions detach now (live=0, still pending), so the
    /// owner can answer them instead of the row pinning live=1 until the next app start. Rows it
    /// already settled, and every other run's, are untouched. Returns how many detached.
    pub fn detach_held_for_run(&self, run_id: &str) -> Result<usize> {
        held_move(&self.conn, HeldKey::Run(run_id), HeldMove::Detach, now())
    }

    /// The live hub answered (or timed out) its question `ask_id`. Returns the row it settled.
    pub fn settle_live_held(&self, ask_id: &str, state: HeldState) -> Result<Option<HeldAsk>> {
        if !HeldState::Pending.can_transition_to(state) {
            return Err(rusqlite::Error::InvalidParameterName(state.as_str().into()));
        }
        let now = now();
        let rows = self.held_where("ask_id=?1 AND live=1 AND state='pending'", &[&ask_id])?;
        for h in &rows {
            held_move(
                &self.conn,
                HeldKey::Id(h.id),
                HeldMove::LiveSettle(state),
                now,
            )?;
        }
        Ok(rows.into_iter().next().map(|h| HeldAsk {
            state: state.as_str().into(),
            ..h
        }))
    }

    /// The owner answered a question from an earlier run of the app (`allowed` or `denied`). `None` when it is not waiting
    /// any more (answered, expired, or still live: the hub answers that one).
    pub fn answer_held(&self, id: i64, state: HeldState) -> Result<Option<HeldAsk>> {
        self.answer_held_with(id, state, now(), |_, _| Ok(()))
    }

    /// Settle a prior-session approval and its dependent thread/run writes atomically, only before its deadline.
    pub fn answer_held_with(
        &self,
        id: i64,
        state: HeldState,
        now_ms: i64,
        settle: impl FnOnce(&Transaction<'_>, &HeldAsk) -> Result<()>,
    ) -> Result<Option<HeldAsk>> {
        if !HeldState::Pending.can_transition_to(state)
            || !matches!(state, HeldState::Allowed | HeldState::Denied)
        {
            return Err(rusqlite::Error::InvalidParameterName(state.as_str().into()));
        }
        let tx = self.conn.unchecked_transaction()?;
        let n = held_move(&tx, HeldKey::Id(id), HeldMove::OwnerAnswer(state), now_ms)?;
        if n == 0 {
            return Ok(None);
        }
        let h = tx.query_row(
            "SELECT id,ask_id,run_id,thread_id,teammate,tool,label,input,asked_at,deadline,live,state FROM held_approvals WHERE id=?1",
            [id], |r| Ok(HeldAsk { id:r.get(0)?, ask_id:r.get(1)?, run_id:r.get(2)?, thread_id:r.get(3)?, teammate:r.get(4)?, tool:r.get(5)?, label:r.get(6)?, input:crate::json_from_str(&r.get::<_,String>(7)?).unwrap_or(Value::Null), asked_at:r.get(8)?, deadline:r.get(9)?, live:r.get::<_,i64>(10)? != 0, state:r.get(11)? }),
        )?;
        settle(&tx, &h)?;
        tx.commit()?;
        Ok(Some(h))
    }

    /// Questions from an earlier run of the app whose hold ran out by `now_ms`: denied as `expired`, and returned.
    pub fn expire_held(&self, now_ms: i64) -> Result<Vec<HeldAsk>> {
        self.expire_held_with(now_ms, |_, _| Ok(()))
    }

    /// Expire held questions and apply their dependent writes in the same transaction. A failed dependent write leaves
    /// every question pending so the next expiry tick can retry the whole batch.
    pub fn expire_held_with(
        &self,
        now_ms: i64,
        mut settle: impl FnMut(&Transaction<'_>, &HeldAsk) -> Result<()>,
    ) -> Result<Vec<HeldAsk>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut st = tx.prepare(
            "SELECT id, ask_id, run_id, thread_id, teammate, tool, label, input, asked_at, deadline, live, state FROM held_approvals WHERE state='pending' AND live=0 AND deadline<=?1 ORDER BY id"
        )?;
        let due = st
            .query_map([now_ms], |r| {
                Ok(HeldAsk {
                    id: r.get(0)?,
                    ask_id: r.get(1)?,
                    run_id: r.get(2)?,
                    thread_id: r.get(3)?,
                    teammate: r.get(4)?,
                    tool: r.get(5)?,
                    label: r.get(6)?,
                    input: crate::json_from_str(&r.get::<_, String>(7)?).unwrap_or(Value::Null),
                    asked_at: r.get(8)?,
                    deadline: r.get(9)?,
                    live: r.get::<_, i64>(10)? != 0,
                    state: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        drop(st);
        for h in &due {
            let changed = held_move(&tx, HeldKey::Id(h.id), HeldMove::Sweep, now_ms)?;
            if changed == 0 {
                continue;
            }
            settle(&tx, h)?;
        }
        tx.commit()?;
        Ok(due
            .into_iter()
            .map(|h| HeldAsk {
                state: HeldState::Expired.as_str().into(),
                ..h
            })
            .collect())
    }

    /// Any of the teammate's routine runs has not ended, whatever was recorded after it: one claimed whose thread is not
    /// made yet, or one whose thread is queued, running or waiting on a question. A record left open by a crash does not
    /// count (its thread is no longer running; [`Store::end_interrupted_routine_runs`] ends it at start). A failed read
    /// counts as running, so nothing starts twice.
    pub fn routine_running(&self, teammate: &str) -> bool {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM routine_runs r LEFT JOIN threads t ON t.id=r.thread_id
                   WHERE r.teammate=?1 AND r.ended_at IS NULL AND r.status='running'
                     AND (r.thread_id IS NULL OR t.status IN (?2, ?3, ?4)))",
                params![
                    teammate,
                    ThreadStatus::Queued.as_str(),
                    ThreadStatus::Running.as_str(),
                    ThreadStatus::Waiting.as_str()
                ],
                |r| r.get(0),
            )
            .unwrap_or(true)
    }

    /// End every open run a stop cut short, at startup after [`Store::settle_orphans`]: one that never got a thread (none
    /// is being started yet), and one whose thread is no longer queued, running or waiting. Exactly what
    /// [`Store::routine_running`] does not count, so the Routines list and the scheduler agree on what still runs. A run
    /// whose question still waits for the person keeps its thread waiting, and stays open for the answer.
    pub fn end_interrupted_routine_runs(&self) -> Result<usize> {
        self.conn.execute(
            "UPDATE routine_runs SET status='failed', ended_at=?1, note=CASE WHEN thread_id IS NULL
               THEN 'The app stopped before this run started.' ELSE 'This run ended when the app closed.' END
             WHERE ended_at IS NULL AND status='running' AND (thread_id IS NULL
               OR thread_id NOT IN (SELECT id FROM threads WHERE status IN (?2, ?3, ?4)))",
            params![
                now(),
                ThreadStatus::Queued.as_str(),
                ThreadStatus::Running.as_str(),
                ThreadStatus::Waiting.as_str()
            ],
        )
    }

    /// Newest first; `teammate` None is every teammate's.
    pub fn routine_runs(&self, teammate: Option<&str>, limit: usize) -> Result<Vec<RoutineRun>> {
        let mut st = self.conn.prepare(
            "SELECT id, teammate, trigger, status, thread_id, note, started_at, ended_at FROM routine_runs
             WHERE ?1 IS NULL OR teammate=?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![teammate, limit as i64], |r| {
            Ok(RoutineRun {
                id: r.get(0)?,
                teammate: r.get(1)?,
                trigger: r.get(2)?,
                status: r.get(3)?,
                thread_id: r.get(4)?,
                note: r.get(5)?,
                started_at: r.get(6)?,
                ended_at: r.get(7)?,
            })
        })?;
        rows.collect()
    }
}

/// The app_kv key prefix of an approved relaunch (`routine_resume:<held approval id>`).
pub const RESUME_INTENT_PREFIX: &str = "routine_resume:";

/// A prior-session approval that was allowed and whose replacement run has not started yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeIntent {
    pub key: String,
    pub teammate: String,
    /// The [`routine_rev`] of the run whose question was allowed; a relaunch of a changed routine is refused.
    pub rev: Option<String>,
}

/// Record, inside the transaction that saves the Allow, that `h`'s teammate must be started again. Startup replays what a
/// stopped app left behind ([`Store::resume_intents`]).
pub fn record_resume_intent(tx: &Transaction<'_>, h: &HeldAsk, rev: Option<&str>) -> Result<()> {
    let value = serde_json::json!({ "teammate": h.teammate, "rev": rev }).to_string();
    tx.execute(
        "INSERT INTO app_kv(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![format!("{RESUME_INTENT_PREFIX}{:020}", h.id), value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 826: the DM key's format is pinned; the shell writes it, core and the Docs list read it back through this function.
    #[test]
    fn the_dm_thread_key_is_dm_thread_and_the_thread_id() {
        assert_eq!(dm_thread_key(7), "dm.thread.7");
    }

    fn draft(name: &str) -> Draft {
        Draft {
            name: name.into(),
            role: "Release manager".into(),
            color: "#30a46c".into(),
            head: Head::Hexagon,
            agent: "claude".into(),
            model: Some("haiku".into()),
            ..Default::default()
        }
    }

    #[test]
    fn teammate_rosters_are_isolated_by_workspace() {
        use crate::memlayers::Who;
        let s = Store::memory_db().unwrap();
        let a = validate(&draft("Juniper"), None, &[]).unwrap();
        let b = validate(&draft("Marlow"), None, &[]).unwrap();
        s.put_teammate(&a).unwrap();
        s.mem_set_home(&Who::Teammate(a.id.clone()), Some("alpha"))
            .unwrap();
        s.put_teammate(&b).unwrap();
        s.mem_set_home(&Who::Teammate(b.id.clone()), Some("beta"))
            .unwrap();
        assert_eq!(
            s.teammates_in_workspace(Some("alpha"))
                .unwrap()
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["juniper"]
        );
        assert_eq!(
            s.teammates_in_workspace(Some("beta"))
                .unwrap()
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["marlow"]
        );
        assert_eq!(s.teammates_in_workspace(None).unwrap().len(), 2);
        assert_eq!(
            s.teammates_in_workspace(Some("alpha")).unwrap()[0].id,
            "juniper"
        );
    }

    #[test]
    fn new_workspace_has_no_teammates_until_one_is_assigned() {
        use crate::memlayers::Who;
        let s = Store::memory_db().unwrap();
        let t = validate(&draft("Juniper"), None, &[]).unwrap();
        s.put_teammate(&t).unwrap();
        s.mem_set_home(&Who::Teammate(t.id.clone()), Some("alpha"))
            .unwrap();
        assert!(s.teammates_in_workspace(Some("beta")).unwrap().is_empty());
        assert_eq!(
            s.teammates_in_workspace(Some("alpha")).unwrap()[0].id,
            "juniper"
        );
    }

    #[test]
    fn a_draft_becomes_a_profile_named_by_its_first_word() {
        let t = validate(&draft("  Juniper   Lee "), None, &[]).unwrap();
        assert_eq!((t.id.as_str(), t.name.as_str()), ("juniper", "Juniper Lee"));
        assert_eq!(t.color, "#30A46C");
        assert_eq!(t.head, Head::Hexagon);
        assert_eq!(t.model.as_deref(), Some("haiku"));
    }

    #[test]
    fn stored_empty_tools_are_loaded_as_absent_and_reported_as_a_problem() {
        let s = Store::memory_db().unwrap();
        s.conn.execute(
            "INSERT INTO teammates(id, profile, created_at, updated_at) VALUES('juniper', ?1, 5, 5)",
            [r#"{"id":"juniper","name":"Juniper","agent":"claude","tools":[]}"#],
        ).unwrap();
        let t = s.teammate("juniper").unwrap().unwrap();
        assert_eq!(t.tools, None);
        assert_eq!(s.teammate_problems().unwrap(), vec!["juniper: tools: an empty list is ambiguous: omit the key for no limit, or name a tool"]);
    }

    #[test]
    fn empty_tools_are_rejected_when_a_teammate_is_saved() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.tools = Some(vec![]);
        assert_eq!(
            validate_tools(&t),
            Err(
                "tools: an empty list is ambiguous: omit the key for no limit, or name a tool"
                    .into()
            )
        );
    }

    #[test]
    fn every_head_the_form_offers_round_trips_and_an_unknown_one_reads_as_a_square() {
        for (word, head) in [
            ("square", Head::Square),
            ("rounded", Head::Rounded),
            ("circle", Head::Circle),
            ("hexagon", Head::Hexagon),
            ("octagon", Head::Octagon),
            ("diamond", Head::Diamond),
            ("triangle", Head::Triangle),
        ] {
            let h: Head = serde_json::from_value(Value::String(word.into())).unwrap();
            assert_eq!(h, head);
            assert_eq!(serde_json::to_value(h).unwrap(), Value::String(word.into()));
        }
        let row =
            serde_json::json!({ "id": "miso", "name": "Miso", "head": "star", "agent": "claude" });
        let t: Teammate = serde_json::from_value(row).unwrap();
        assert_eq!(t.head, Head::Square);
        let d = Draft {
            head: Head::Diamond,
            role: String::new(),
            ..draft("Miso")
        };
        let t = validate(&d, None, &[]).unwrap();
        assert_eq!(
            (t.head, t.role.as_str()),
            (Head::Diamond, ""),
            "the role is optional"
        );
    }

    #[test]
    fn typed_routine_profile_round_trips_trigger_watch_capability_budget_and_project() {
        let profile = serde_json::json!({
            "id": "juniper", "name": "Juniper", "agent": "claude", "job": "Watch releases",
            "routines": [
                { "trigger": { "kind": "schedule", "freq": "weekdays", "time": "09:00" },
                  "watch": ["github:acme/app", "nova:threads"], "may": "read",
                  "budget": { "runs_per_day": 12, "facts_per_run": 20 }, "project": "C:/src/app" },
                { "trigger": { "kind": "manual" }, "watch": [], "may": "suggest",
                  "budget": { "runs_per_day": 3, "facts_per_run": 8 }, "project": "C:/src/tools" },
                { "trigger": { "kind": "once", "at": 1792854916987_i64 }, "watch": ["nova:threads"], "may": "work",
                  "budget": { "runs_per_day": 1, "facts_per_run": 2 }, "project": null }
            ]
        });
        let teammate: Teammate = serde_json::from_value(profile.clone()).unwrap();
        let round_trip = serde_json::to_value(teammate).unwrap();
        assert_eq!(round_trip["routines"], profile["routines"]);
    }

    #[test]
    fn teammate_profile_keeps_job_role_unknown_fields_and_both_routine_shapes() {
        let profile = serde_json::json!({
            "id": "juniper", "name": "Juniper", "agent": "claude", "job": "Standing job",
            "role": "Release manager", "routine": { "every_minutes": 30, "prompt": "Old routine", "enabled": true, "project": "old-project" },
            "routines": [{ "trigger": { "kind": "manual" }, "watch": ["nova:threads"], "may": "suggest",
                           "budget": { "runs_per_day": 4, "facts_per_run": 7 }, "project": "new-project" }],
            "future_profile": { "nested": { "value": 42 } }
        });
        let teammate: Teammate = serde_json::from_value(profile.clone()).unwrap();
        let serialized = serde_json::to_value(&teammate).unwrap();
        let reopened: Teammate = serde_json::from_value(serialized.clone()).unwrap();
        assert_eq!(serialized["job"], "Standing job");
        assert_eq!(serialized["role"], "Release manager");
        for key in ["every_minutes", "prompt", "enabled", "project"] {
            assert_eq!(serialized["routine"][key], profile["routine"][key]);
        }
        assert_eq!(serialized["routines"], profile["routines"]);
        assert_eq!(reopened.extra["future_profile"]["nested"]["value"], 42);
    }

    #[test]
    fn old_teammate_profile_without_typed_routines_still_round_trips() {
        let old = serde_json::json!({
            "id": "juniper", "name": "Juniper", "agent": "claude", "role": "Release manager",
            "routine": { "every_minutes": 30, "on": "thread_done", "prompt": "Check CI",
                         "enabled": true, "project": "C:/src/app" }
        });
        let teammate: Teammate = serde_json::from_value(old.clone()).unwrap();
        let round_trip = serde_json::to_value(teammate).unwrap();
        for key in ["every_minutes", "on", "prompt", "enabled", "project"] {
            assert_eq!(round_trip["routine"][key], old["routine"][key]);
        }
        assert!(round_trip.get("routines").is_none());
    }

    #[test]
    fn names_an_agent_owns_and_names_taken_twice_are_refused() {
        assert!(validate(&draft("Claude"), None, &[])
            .unwrap_err()
            .contains("@claude"));
        assert!(validate(&draft("me"), None, &[]).is_err());
        let j = validate(&draft("Juniper"), None, &[]).unwrap();
        assert!(
            validate(&draft("juniper two"), None, std::slice::from_ref(&j))
                .unwrap_err()
                .contains("already")
        );
        // Renaming itself keeps its id and is not a clash with itself.
        let renamed = validate(&draft("Juniper Lee"), Some(&j), std::slice::from_ref(&j)).unwrap();
        assert_eq!(renamed.id, "juniper");
        // Negative control: another first name is fine.
        assert!(validate(&draft("Miso"), None, &[j]).is_ok());
    }

    /// "Assistant #1" must not be refused at Create, long after it was typed: a "#" after the first word is
    /// fine, the first word (the "@" handle and the id) stays plain, and the one sentence names what is allowed.
    #[test]
    fn a_name_may_carry_a_number_sign_after_its_first_word() {
        let ok = |n: &str| check_name(n, &[]).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(ok("Assistant #1"), "Assistant #1");
        assert_eq!(ok("  Assistant   1 "), "Assistant 1");
        assert_eq!(ok("Review bot (PRs) & docs."), "Review bot (PRs) & docs.");
        let id = |n: &str| validate(&draft(n), None, &[]).unwrap().id;
        assert_eq!(
            id("Assistant #1"),
            "assistant",
            "the handle is the first word alone"
        );
        for bad in [
            "#1 Assistant",
            "Ass@stant",
            "Assistant @1",
            "Assistant /1",
            "Assistant 1\u{200b}",
        ] {
            assert!(check_name(bad, &[]).is_err(), "{bad} is refused");
        }
        let first = check_name("#1 Assistant", &[]).unwrap_err();
        assert!(first.starts_with("The first word"), "{first}");
        let rest = check_name("Assistant /1", &[]).unwrap_err();
        assert!(
            rest.contains('#') && rest.ends_with("only."),
            "the sentence lists what is allowed: {rest}"
        );
        assert_eq!(
            check_name("x".repeat(NAME_MAX + 1).as_str(), &[]).unwrap_err(),
            format!("Keep the name to {NAME_MAX} characters.")
        );
        assert!(check_name("Juniper", &["juniper".into()])
            .unwrap_err()
            .contains("already called @juniper"));
        assert!(check_name("Claude", &[]).unwrap_err().contains("@claude"));
        assert_eq!(check_name("  ", &[]).unwrap_err(), "Give it a name.");
    }

    #[test]
    fn failed_pilot_greeting_leaves_the_handle_available() {
        let s = Store::memory_db().unwrap();
        let t = validate(&draft("Delta"), None, &[]).unwrap();
        let failed = s.save_teammate_profile(&t, None, || Err("greeting failed".into()));
        assert_eq!(failed.unwrap_err(), "greeting failed");
        assert!(s.teammate(&t.id).unwrap().is_none());
        s.save_teammate_profile(&t, None, || Ok(())).unwrap();
        assert_eq!(s.teammate(&t.id).unwrap(), Some(t));
    }

    #[test]
    fn pilot_identity_preserves_paragraphs_and_counts_characters() {
        let mut d = draft("Delta");
        d.role = format!("Review\n\n{}", "\u{e9}".repeat(1992));
        let t = validate(&d, None, &[]).unwrap();
        assert_eq!(t.role, d.role);
        assert_eq!(routing_summary(&t), "Review");
        assert!(crate::pilots::profile_block(&t, &[]).contains(&d.role));
        d.role.push('!');
        assert!(validate(&d, Some(&t), &[]).unwrap_err().contains("2000"));
    }

    #[test]
    fn colour_agent_and_model_are_checked() {
        let mut d = draft("Miso");
        d.color = "blue".into();
        assert!(validate(&d, None, &[]).is_err());
        let mut d = draft("Miso");
        d.agent = "nonesuch".into();
        assert!(validate(&d, None, &[]).is_err());
        let mut d = draft("Miso");
        d.model = Some("--danger".into());
        assert!(validate(&d, None, &[]).is_err());
        let mut d = draft("Miso");
        d.name = String::new();
        assert!(validate(&d, None, &[]).is_err());
    }

    #[test]
    fn a_profile_round_trips_fields_a_newer_build_added_and_reads_an_older_row() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Pixel"), None, &[]).unwrap();
        t.extra
            .insert("future".into(), serde_json::json!({ "key": "abc" }));
        s.put_teammate(&t).unwrap();
        assert_eq!(
            s.teammate("pixel").unwrap().unwrap().extra["future"]["key"],
            "abc"
        );
        // An older row: only the fields wave 28 started with, no head or colour.
        s.conn
            .execute(
                "INSERT INTO teammates(id, profile, created_at, updated_at) VALUES('old', '{\"id\":\"old\",\"name\":\"Old\",\"agent\":\"codex\"}', 1, 1)",
                [],
            )
            .unwrap();
        let old = s.teammate("old").unwrap().unwrap();
        assert_eq!((old.head, old.color.as_str()), (Head::Square, "#0A84FF"));
        // A row this build cannot read is skipped, not lost.
        s.conn
            .execute("INSERT INTO teammates(id, profile, created_at, updated_at) VALUES('bad', 'not json', 2, 2)", [])
            .unwrap();
        assert_eq!(s.teammates().unwrap().len(), 2);
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM teammates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn the_lead_note_names_each_teammate_its_id_and_its_routing_or_role() {
        assert_eq!(lead_note(&[]), None);
        let mut a = validate(&draft("Juniper"), None, &[]).unwrap();
        a.routing = Some("Anything about releases, tags and changelogs".into());
        let b = validate(
            &Draft {
                role: String::new(),
                ..draft("Miso")
            },
            None,
            &[],
        )
        .unwrap();
        let c = validate(&draft("Pixel"), None, &[]).unwrap();
        let n = lead_note(&[a, b, c]).unwrap();
        assert!(n.contains("teammate set to its id"), "{n}");
        assert!(n.contains("Juniper (teammate \"juniper\", @juniper): Anything about releases, tags and changelogs"), "{n}");
        assert!(
            n.contains("Miso (teammate \"miso\", @miso): general help"),
            "{n}"
        );
        assert!(
            n.contains("Pixel (teammate \"pixel\", @pixel): Release manager"),
            "{n}"
        );
    }

    /// A Pilot handed "build a page" to "Naid MacBook Pro", the teammate a linked computer gets: its thread started on
    /// Claude Code and ran on the other computer. A linked computer is no Pilot to hand work to, so a lead is never told
    /// of it; with only it, there is no note. Control: the person's own Pilot is named.
    #[test]
    fn a_linked_computer_is_not_offered_as_a_teammate() {
        let mut mac = validate(&draft("Naid MacBook Pro"), None, &[]).unwrap();
        mac.device = Some(Device {
            key: "a".repeat(64),
            name: "Naid MacBook Pro".into(),
        });
        let donny = validate(&draft("Donny"), None, &[]).unwrap();
        let n = lead_note(&[mac.clone(), donny]).unwrap();
        assert!(n.contains("Donny (teammate \"donny\""), "{n}");
        assert!(!n.contains("Naid MacBook Pro"), "{n}");
        assert_eq!(lead_note(&[mac]), None, "a computer alone: no teammates");
    }

    /// A Pilot renamed "CTO" is called @cto, not by its old id (@reviewer): a
    /// renamed Pilot keeps its id, but every prompt calls it by its name's handle.
    #[test]
    fn a_renamed_pilot_is_called_by_its_names_handle_not_its_id() {
        let first = validate(&draft("Reviewer"), None, &[]).unwrap();
        let t = validate(&draft("CTO"), Some(&first), &[]).unwrap();
        assert_eq!(t.id, "reviewer", "the id stays");
        for (what, p) in [
            ("persona", persona(&t)),
            ("profile", crate::pilots::profile_block(&t, &[])),
            ("lead note", lead_note(std::slice::from_ref(&t)).unwrap()),
        ] {
            assert!(p.contains("@cto"), "{what}: {p}");
            assert!(!p.contains("@reviewer"), "{what}: {p}");
        }
        assert!(
            lead_note(&[t]).unwrap().contains("teammate \"reviewer\""),
            "delegation still names the id"
        );
    }

    #[test]
    fn a_persona_says_who_it_is_and_carries_a_preset_brief() {
        let t = validate(
            &Draft {
                role: "Review".into(),
                ..draft("Juniper")
            },
            None,
            &[],
        )
        .unwrap();
        let p = persona(&t);
        assert!(p.starts_with("You are Juniper, an AI teammate"), "{p}");
        assert!(p.contains("Your role: Review."), "{p}");
        assert!(
            p.contains(crate::group::role_brief("review").unwrap()),
            "{p}"
        );
    }

    /// Slice B wired: a Pilot's group chat reply and its control task start with its profile block (what done means,
    /// its instructions, what it asks before), not the bare persona.
    #[test]
    fn a_pilots_group_turn_and_task_prompts_start_with_its_profile_block() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.role = "review".into();
        t.pilot.instructions = Some("Read the diff cold.".into());
        let block = profile(&t, None);
        assert_eq!(block, crate::pilots::profile_block(&t, &[]));
        // Changed contract (item 6): the instructions are section 3 of the 8-section template, no "Instructions:" label.
        assert!(
            block.contains("## 3. Instructions & Workspace Rules\nRead the diff cold.\n"),
            "{block}"
        );
        let group = crate::groupchat::turn_prompt(&t, &[], &[], None);
        assert!(
            group.starts_with(&format!("{block}\nThis is a group chat.")),
            "{group}"
        );
        let item: crate::control::ControlItem = serde_json::from_value(serde_json::json!({
            "id": "a1", "kind": "automation", "name": "Nightly review", "detail": "Review the day's merges."
        }))
        .unwrap();
        let task = crate::mate_tasks::task_prompt(&t, &item, None);
        assert_eq!(
            task,
            format!("{block}\nTask (automation): Nightly review\nReview the day's merges.")
        );
    }

    #[test]
    fn routines_are_due_on_their_interval_and_wake_on_their_event() {
        let r = Routine {
            every_minutes: Some(30),
            enabled: true,
            prompt: "Check CI".into(),
            ..Default::default()
        };
        assert!(due(&r, None, 0));
        assert!(!due(&r, Some(0), 29 * 60_000));
        assert!(due(&r, Some(0), 30 * 60_000));
        assert!(!due(
            &Routine {
                enabled: false,
                ..r.clone()
            },
            None,
            0
        ));
        let e = Routine {
            on: Some("app_start".into()),
            enabled: true,
            prompt: "Hi".into(),
            ..Default::default()
        };
        assert!(fires_on(&e, "app_start", None, 0));
        assert!(!fires_on(&e, "thread_done", None, 0));
        assert!(!fires_on(&e, "app_start", Some(0), 60_000));
        assert!(!due(&e, None, 0));
    }

    /// Item 11 (blueprint 1): a routine wakes on a PR opened, CI failed, an error spike or a new email besides the app
    /// starting and a thread finishing; any other word is refused when it is set, and a stored one this build does not
    /// know never fires (fail closed).
    #[test]
    fn a_routine_wakes_on_the_spec_triggers_and_nothing_else() {
        for ev in [
            "app_start",
            "thread_done",
            "pr_opened",
            "ci_failed",
            "error_spike",
            "new_email",
        ] {
            let r = check_routine(&Routine {
                on: Some(ev.into()),
                prompt: "Look.".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap_or_else(|e| panic!("{ev}: {e}"));
            assert!(fires_on(&r, ev, None, 0), "{ev}");
            assert!(ROUTINE_EVENTS.contains(&ev));
        }
        for bad in ["pr_merged", "webhook", "PR_OPENED", "cron"] {
            let e = check_routine(&Routine {
                on: Some(bad.into()),
                prompt: "Look.".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap_err();
            assert_eq!(e, format!("A routine cannot wake on {bad}."));
        }
        // A row a newer build wrote with a word this build does not know: never fires.
        let stored: Routine = serde_json::from_value(
            serde_json::json!({ "on": "deploy_done", "prompt": "x", "enabled": true }),
        )
        .unwrap();
        for ev in ROUTINE_EVENTS {
            assert!(!fires_on(&stored, ev, None, 0), "{ev}");
        }
    }

    /// A never-run interval is owed from when the schedule was saved, not before it existed (a new Pilot had
    /// answered before anything was sent to it).
    #[test]
    fn a_new_interval_routine_waits_one_interval_before_its_first_run() {
        let saved = check_routine_at(
            None,
            &Routine {
                every_minutes: Some(30),
                enabled: true,
                prompt: "Check CI".into(),
                ..Default::default()
            },
            1_000_000,
        )
        .unwrap();
        assert!(!due(&saved, None, 1_000_000));
        assert!(!due(&saved, None, 1_000_000 + 29 * 60_000));
        assert!(due(&saved, None, 1_000_000 + 30 * 60_000));
        assert_eq!(serde_json::to_value(&saved).unwrap()["since"], 1_000_000);
        // Once it has run the interval is measured from the run, as before.
        let ran = 1_000_000 + 30 * 60_000;
        assert!(!due(&saved, Some(ran), ran + 29 * 60_000));
        assert!(due(&saved, Some(ran), ran + 30 * 60_000));
    }

    /// A row written before `since` reads as `None`, runs exactly as it did (a never-run interval is owed at once), and
    /// writes no `since` back.
    #[test]
    fn an_old_interval_row_without_since_loads_and_runs_as_it_did() {
        let r: Routine = crate::json_from_str(
            r#"{"every_minutes":30,"on":null,"prompt":"Check CI","enabled":true,"project":null}"#,
        )
        .unwrap();
        assert!(due(&r, None, 0));
        assert!(!crate::json_to_string(&r).unwrap().contains("\"since\""));
    }

    /// Stamped like `at.since`: kept while the interval is unchanged and on, restarted when it changes or is switched
    /// back on; a value a caller sends is ignored; an event-only routine carries none.
    #[test]
    fn an_intervals_since_is_stamped_kept_and_restarted_like_ats() {
        let interval = |m: u32, enabled: bool| Routine {
            every_minutes: Some(m),
            enabled,
            prompt: "Check CI".into(),
            ..Default::default()
        };
        let since_of = |r: &Routine| serde_json::to_value(r).unwrap()["since"].clone();
        let saved = check_routine_at(None, &interval(30, true), 100).unwrap();
        assert_eq!(since_of(&saved), 100);
        let sent = check_routine_at(
            None,
            &crate::json_from_str::<Routine>(
                r#"{"every_minutes":30,"prompt":"x","enabled":true,"since":5}"#,
            )
            .unwrap(),
            200,
        )
        .unwrap();
        assert_eq!(since_of(&sent), 200, "a since the caller sends is ignored");
        let kept = check_routine_at(Some(&saved), &interval(30, true), 900).unwrap();
        assert_eq!(since_of(&kept), 100);
        let changed = check_routine_at(Some(&saved), &interval(60, true), 900).unwrap();
        assert_eq!(since_of(&changed), 900);
        let was_off = check_routine_at(Some(&saved), &interval(30, false), 500).unwrap();
        let on_again = check_routine_at(Some(&was_off), &interval(30, true), 900).unwrap();
        assert_eq!(
            since_of(&on_again),
            900,
            "switching a routine back on does not owe the interval it was off for"
        );
        let event = check_routine_at(
            None,
            &Routine {
                on: Some("app_start".into()),
                enabled: true,
                prompt: "Hi".into(),
                ..Default::default()
            },
            700,
        )
        .unwrap();
        assert!(!crate::json_to_string(&event).unwrap().contains("\"since\""));
    }

    // Time-of-day routines (ticket 92). 2026-10-30 is a Friday; New York springs forward on 2026-03-08 and falls back on
    // 2026-11-01.
    fn ms(t: &str) -> i64 {
        t.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }
    fn ny() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get("America/New_York").unwrap()
    }
    fn at(time: &str, weekdays: &[u8]) -> At {
        At {
            time: time.into(),
            weekdays: weekdays.to_vec(),
            since: None,
            tz: None,
        }
    }
    fn timed(a: At) -> Routine {
        Routine {
            at: Some(a),
            enabled: true,
            prompt: "Morning brief".into(),
            ..Default::default()
        }
    }
    fn since(time: &str, weekdays: &[u8], when: &str) -> Routine {
        timed(At {
            since: Some(ms(when)),
            ..at(time, weekdays)
        })
    }

    #[test]
    fn a_daily_time_runs_at_the_next_slot_after_now_and_never_at_now_twice() {
        let utc = jiff::tz::TimeZone::UTC;
        let a = at("09:00", &[]);
        assert_eq!(
            next_at(&a, ms("2026-10-30T08:00:00Z"), &utc),
            Some(ms("2026-10-30T09:00:00Z"))
        );
        // A slot that is exactly now is not "after": it is the one just run.
        assert_eq!(
            next_at(&a, ms("2026-10-30T09:00:00Z"), &utc),
            Some(ms("2026-10-31T09:00:00Z"))
        );
        assert_eq!(
            latest_at(&a, ms("2026-10-30T09:00:00Z"), &utc),
            Some(ms("2026-10-30T09:00:00Z"))
        );
        assert_eq!(
            latest_at(&a, ms("2026-10-30T08:59:59Z"), &utc),
            Some(ms("2026-10-29T09:00:00Z"))
        );
        // Local time: 09:00 in New York in October is 13:00 UTC.
        assert_eq!(
            next_at(&a, ms("2026-10-30T12:00:00Z"), &ny()),
            Some(ms("2026-10-30T13:00:00Z"))
        );
    }

    #[test]
    fn weekdays_skip_the_weekend_and_a_time_may_cross_midnight() {
        let utc = jiff::tz::TimeZone::UTC;
        let weekdays = at("09:00", &[1, 2, 3, 4, 5]);
        // Friday after 09:00: the next slot is Monday.
        assert_eq!(
            next_at(&weekdays, ms("2026-10-30T10:00:00Z"), &utc),
            Some(ms("2026-11-02T09:00:00Z"))
        );
        // Sunday: the newest slot owed is Friday's.
        assert_eq!(
            latest_at(&weekdays, ms("2026-11-01T12:00:00Z"), &utc),
            Some(ms("2026-10-30T09:00:00Z"))
        );
        // Across midnight, forward: 00:30 after 23:50 is the next calendar day.
        assert_eq!(
            next_at(&at("00:30", &[]), ms("2026-10-30T23:50:00Z"), &utc),
            Some(ms("2026-10-31T00:30:00Z"))
        );
        // Across midnight, backward: Monday 00:10 still owes Friday 23:30 (Saturday and Sunday do not run).
        let late = at("23:30", &[1, 2, 3, 4, 5]);
        assert_eq!(
            latest_at(&late, ms("2026-11-02T00:10:00Z"), &utc),
            Some(ms("2026-10-30T23:30:00Z"))
        );
        // The day is the local day: 22:00 in New York on Friday is Saturday 02:00 UTC but still Friday's slot.
        assert_eq!(
            next_at(&at("22:00", &[5]), ms("2026-10-30T12:00:00Z"), &ny()),
            Some(ms("2026-10-31T02:00:00Z"))
        );
    }

    #[test]
    fn a_dst_change_keeps_the_wall_time_and_runs_a_repeated_hour_once() {
        // Wall time holds across fall back: 09:00 is 13:00 UTC before 2026-11-01 and 14:00 UTC after, 25 hours apart.
        let nine = at("09:00", &[]);
        assert_eq!(
            next_at(&nine, ms("2026-10-31T13:00:00Z"), &ny()),
            Some(ms("2026-11-01T14:00:00Z"))
        );
        // Spring forward: 02:30 does not exist on 2026-03-08 and runs at 03:30 instead of being lost.
        let skipped = at("02:30", &[]);
        assert_eq!(
            next_at(&skipped, ms("2026-03-07T20:00:00-05:00"), &ny()),
            Some(ms("2026-03-08T03:30:00-04:00"))
        );
        // The slot is not owed before its shifted instant (03:15 EDT is before 03:30 EDT)...
        assert_eq!(
            latest_at(&skipped, ms("2026-03-08T03:15:00-04:00"), &ny()),
            Some(ms("2026-03-07T02:30:00-05:00"))
        );
        // ...and the day after it is back to 02:30.
        assert_eq!(
            next_at(&skipped, ms("2026-03-08T03:30:00-04:00"), &ny()),
            Some(ms("2026-03-09T02:30:00-04:00"))
        );
        // Fall back: 01:30 happens twice on 2026-11-01. The earlier one is the slot, and a run started in it is not
        // owed again when the clock repeats the hour.
        let first = ms("2026-11-01T01:30:00-04:00");
        assert_eq!(first, ms("2026-11-01T05:30:00Z"));
        assert_eq!(
            next_at(&at("01:30", &[]), ms("2026-10-31T12:00:00Z"), &ny()),
            Some(first)
        );
        let r = since("01:30", &[], "2026-10-31T12:00:00Z");
        assert!(due_at(&r, None, first + 60_000, &ny()));
        let repeated = ms("2026-11-01T01:40:00-05:00");
        assert!(!due_at(&r, Some(first + 60_000), repeated, &ny()));
    }

    #[test]
    fn a_missed_run_is_owed_once_on_wake_not_once_per_missed_slot() {
        let utc = jiff::tz::TimeZone::UTC;
        let r = since("09:00", &[], "2026-10-26T08:00:00Z");
        // Monday's run happened. The machine slept through Tuesday to Thursday and wakes Friday at 14:00.
        let last = ms("2026-10-26T09:00:30Z");
        assert!(!due_at(&r, Some(last), ms("2026-10-26T12:00:00Z"), &utc));
        assert!(due_at(&r, Some(last), ms("2026-10-30T14:00:00Z"), &utc));
        // The one run starts; the next ticks owe nothing, so the four missed slots were one run.
        let woke = ms("2026-10-30T14:00:05Z");
        assert!(!due_at(&r, Some(woke), ms("2026-10-30T14:01:00Z"), &utc));
        assert!(!due_at(&r, Some(woke), ms("2026-10-30T23:59:00Z"), &utc));
        // Tomorrow's slot is owed again.
        assert!(due_at(&r, Some(woke), ms("2026-10-31T09:00:00Z"), &utc));
        // A run that started a few minutes late counts for its slot.
        assert!(!due_at(
            &r,
            Some(ms("2026-10-30T09:03:00Z")),
            ms("2026-10-30T09:04:00Z"),
            &utc
        ));
        // Saved at 10:00 for 09:00: today's slot was before the schedule existed, so nothing runs at once.
        let fresh = since("09:00", &[], "2026-10-30T10:00:00Z");
        assert!(!due_at(&fresh, None, ms("2026-10-30T10:01:00Z"), &utc));
        assert!(due_at(&fresh, None, ms("2026-10-31T09:00:00Z"), &utc));
        // Off, it is never owed.
        let off = Routine {
            enabled: false,
            ..r.clone()
        };
        assert!(!due_at(&off, None, ms("2026-10-30T14:00:00Z"), &utc));
        // A hand-written row with no `since` runs only within the grace of its slot, never as a burst of old ones.
        let bare = timed(at("09:00", &[]));
        assert!(due_at(&bare, None, ms("2026-10-30T09:05:00Z"), &utc));
        assert!(!due_at(&bare, None, ms("2026-10-30T14:00:00Z"), &utc));
    }

    #[test]
    fn a_routine_profile_keeps_enabled_false_and_defaults_to_true() {
        let off: RoutineProfile = crate::json_from_str(r#"{"enabled":false}"#).unwrap();
        assert!(!off.enabled);
        assert_eq!(serde_json::to_value(&off).unwrap()["enabled"], false);
        let old: RoutineProfile = crate::json_from_str(r#"{"watch":["a"]}"#).unwrap();
        assert!(old.enabled);
        assert!(serde_json::to_value(&old).unwrap().get("enabled").is_none());
    }

    #[test]
    fn an_old_row_without_at_reads_and_writes_as_it_did() {
        let old = r##"{"id":"juniper","name":"Juniper","role":"","color":"#0A84FF","head":"square","agent":"claude","model":null,"effort":null,"routing":null,"routine":{"every_minutes":30,"on":null,"prompt":"Check CI","enabled":true,"project":null},"created_at":5}"##;
        let t: Teammate = crate::json_from_str(old).unwrap();
        let r = t.routine.as_ref().unwrap();
        assert_eq!(r.at, None);
        assert!(!due_at(r, None, 0, &jiff::tz::TimeZone::UTC));
        assert!(due(r, None, 0));
        assert!(!crate::json_to_string(&t).unwrap().contains("\"at\""));
        // Through the store: a raw old row reads, and saving it back changes nothing.
        let s = Store::memory_db().unwrap();
        s.conn
            .execute(
                "INSERT INTO teammates(id, profile, created_at, updated_at) VALUES('juniper', ?1, 5, 5)",
                params![old],
            )
            .unwrap();
        let read = s.teammate("juniper").unwrap().unwrap();
        assert_eq!(read, t);
        s.put_teammate(&read).unwrap();
        let back: String = s
            .conn
            .query_row(
                "SELECT profile FROM teammates WHERE id='juniper'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            crate::json_from_str::<Value>(&back).unwrap(),
            crate::json_from_str::<Value>(old).unwrap()
        );
        // A time-of-day routine survives the store, with the interval one next to it untouched.
        let mut timed_one = t.clone();
        timed_one.id = "miso".into();
        timed_one.routine = Some(check_routine_at(None, &timed(at("09:00", &[1, 2])), 7).unwrap());
        s.put_teammate(&timed_one).unwrap();
        assert_eq!(s.teammate("miso").unwrap().unwrap(), timed_one);
        assert_eq!(s.teammate("juniper").unwrap().unwrap(), t);
    }

    #[test]
    fn a_time_of_day_is_checked_and_its_since_is_ours_to_set() {
        let ok = check_routine_at(None, &timed(at(" 09:00", &[5, 1, 1, 3])), 100).unwrap();
        let a = ok.at.as_ref().unwrap();
        assert_eq!(a.time, "09:00");
        assert_eq!(a.weekdays, vec![1, 3, 5]);
        assert_eq!(a.since, Some(100));
        // All seven days is every day.
        let all = check_routine_at(None, &timed(at("09:00", &[0, 1, 2, 3, 4, 5, 6])), 1).unwrap();
        assert!(all.at.unwrap().weekdays.is_empty());
        for bad in ["9:00", "24:00", "09:60", "0900", "", "09:00pm"] {
            assert!(
                check_routine_at(None, &timed(at(bad, &[])), 1).is_err(),
                "{bad}"
            );
        }
        assert!(check_routine_at(None, &timed(at("09:00", &[7])), 1).is_err());
        // An interval and a time of day are two ways to say the same thing: one at a time.
        let both = Routine {
            every_minutes: Some(30),
            ..timed(at("09:00", &[]))
        };
        assert!(check_routine_at(None, &both, 1).is_err());
        // Unchanged keeps its since; a value the caller sends is ignored; changed or switched on from off restarts it.
        let again = Routine {
            at: Some(At {
                since: Some(1),
                ..at("09:00", &[1, 3, 5])
            }),
            ..timed(at("09:00", &[]))
        };
        let kept = check_routine_at(Some(&ok), &again, 900).unwrap();
        assert_eq!(kept.at.unwrap().since, Some(100));
        let moved = Routine {
            at: Some(at("10:00", &[1, 3, 5])),
            ..again.clone()
        };
        let moved = check_routine_at(Some(&ok), &moved, 900).unwrap();
        assert_eq!(moved.at.unwrap().since, Some(900));
        let was_off = Routine {
            enabled: false,
            ..ok.clone()
        };
        let on_again = check_routine_at(Some(&was_off), &again, 900).unwrap();
        assert_eq!(
            on_again.at.unwrap().since,
            Some(900),
            "switching a routine back on does not owe the slots it was off for"
        );
    }

    #[test]
    fn the_brake_pauses_after_the_hours_unseen_and_zero_turns_it_off() {
        let h = 3_600_000;
        assert!(!braked(None, 100 * h, 12));
        assert!(!braked(Some(0), 12 * h, 12));
        assert!(braked(Some(0), 12 * h + 1, 12));
        assert!(!braked(Some(0), 1000 * h, 0));
    }

    #[test]
    fn a_routine_is_checked_before_it_is_stored() {
        assert!(check_routine(&Routine {
            enabled: true,
            every_minutes: Some(30),
            ..Default::default()
        })
        .is_err());
        assert!(check_routine(&Routine {
            enabled: true,
            prompt: "x".into(),
            ..Default::default()
        })
        .is_err());
        assert!(check_routine(&Routine {
            enabled: true,
            prompt: "x".into(),
            every_minutes: Some(1),
            ..Default::default()
        })
        .is_err());
        assert!(check_routine(&Routine {
            enabled: true,
            prompt: "x".into(),
            on: Some("reboot".into()),
            ..Default::default()
        })
        .is_err());
        let ok = check_routine(&Routine {
            enabled: true,
            prompt: " Check CI ".into(),
            on: Some("app_start".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(ok.prompt, "Check CI");
        // Off and empty is a cleared routine, not an error.
        assert!(check_routine(&Routine::default()).is_ok());
    }

    #[test]
    fn run_records_open_end_by_thread_and_count_for_the_interval() {
        let s = Store::memory_db().unwrap();
        let skipped = s
            .begin_routine_run("juniper", "every", "skipped", "Paused")
            .unwrap();
        assert!(skipped > 0);
        assert_eq!(s.last_routine_start("juniper"), None);
        let run = s
            .begin_routine_run("juniper", "every", "running", "")
            .unwrap();
        s.set_routine_thread(run, 42).unwrap();
        assert!(s.is_routine_thread(42));
        assert!(!s.is_routine_thread(43));
        assert!(s.last_routine_start("juniper").is_some());
        assert!(!s.end_routine_run_of_thread(43, "done", "").unwrap());
        assert!(s
            .end_routine_run_of_thread(42, "done", "All green")
            .unwrap());
        let runs = s.routine_runs(Some("juniper"), 10).unwrap();
        assert_eq!(runs[0].status, "done");
        assert_eq!(runs[0].note, "All green");
        assert!(runs[0].ended_at.is_some());
        assert_eq!(runs[1].status, "skipped");
        assert!(s.routine_runs(Some("miso"), 10).unwrap().is_empty());
    }

    #[test]
    fn a_threads_marker_names_its_teammate_until_it_is_removed() {
        let s = Store::memory_db().unwrap();
        let t = validate(&draft("Juniper"), None, &[]).unwrap();
        s.put_teammate(&t).unwrap();
        let tid = s.create_thread("Tag it", "claude", None).unwrap();
        let other = s.create_thread("Plain", "claude", None).unwrap();
        s.add_message(tid, "user", "text", "Tag it").unwrap();
        s.add_message(tid, "agent", "teammate", &marker(&t))
            .unwrap();
        assert_eq!(s.thread_teammate(tid).map(|m| m.id), Some("juniper".into()));
        assert_eq!(s.thread_teammate(other), None);
        s.remove_teammate("juniper").unwrap();
        assert_eq!(s.thread_teammate(tid), None);
    }

    #[test]
    fn a_device_teammate_keeps_its_link_through_an_edit_and_bad_keys_are_named() {
        let key = "ab".repeat(32);
        let mut t = validate(&draft("Home"), None, &[]).unwrap();
        t.device = Some(Device {
            key: key.clone(),
            name: "Home PC".into(),
        });
        let edited = validate(&draft("Home Box"), Some(&t), std::slice::from_ref(&t)).unwrap();
        assert_eq!(
            edited.device.as_ref().map(|d| d.key.as_str()),
            Some(key.as_str())
        );
        assert_eq!(device_problem(edited.device.as_ref().unwrap()), None);
        assert!(device_problem(&Device {
            key: "AB".repeat(32),
            name: String::new()
        })
        .is_some());
        assert!(device_problem(&Device {
            key: "ab".repeat(31),
            name: String::new()
        })
        .is_some());
        // An ordinary teammate writes no device field, so an older build reads it unchanged.
        let plain = validate(&draft("Miso"), None, &[]).unwrap();
        assert!(!crate::json_to_string(&plain).unwrap().contains("device"));
    }

    #[test]
    fn pilot_uid_is_minted_by_validate_and_preserved_on_edit() {
        let mut t = validate(&draft("NovaScout"), None, &[]).unwrap();
        let uid = t
            .pilot_uid
            .clone()
            .expect("validate mints pilot_uid for new pilot");
        assert!(crate::ids::is_valid_uuid_v7(&uid));

        let edited = validate(&draft("NovaScout v2"), Some(&t), std::slice::from_ref(&t)).unwrap();
        assert_eq!(edited.pilot_uid.as_deref(), Some(uid.as_str()));

        t.pilot_uid = Some("not-a-uuid".into());
        let repaired = ensure_pilot_uid(&mut t).to_string();
        assert!(crate::ids::is_valid_uuid_v7(&repaired));
        assert_ne!(repaired, "not-a-uuid");
    }

    #[test]
    fn held_state_transition_table() {
        use HeldState::*;
        let states = [Pending, Allowed, Denied, Expired, Abandoned];
        for from in states {
            for to in states {
                assert_eq!(from.can_transition_to(to), from == Pending && to != Pending);
            }
        }
    }

    #[test]
    fn held_store_rejects_invalid_targets() {
        use HeldState::*;
        let s = Store::memory_db().unwrap();
        let id = s
            .put_held(
                "invalid",
                "run",
                None,
                "mate",
                "tool",
                "label",
                &Value::Null,
                100,
            )
            .unwrap();
        assert!(s.settle_live_held("invalid", Pending).is_err());
        assert_eq!(s.held(id).unwrap().unwrap().state, "pending");
        s.orphan_held().unwrap();
        for target in [Pending, Expired, Abandoned] {
            assert!(s.answer_held(id, target).is_err());
            assert!(s.answer_held_with(id, target, 1, |_, _| Ok(())).is_err());
            assert_eq!(s.held(id).unwrap().unwrap().state, "pending");
        }
        for (i, target) in [Allowed, Denied, Expired, Abandoned]
            .into_iter()
            .enumerate()
        {
            let ask = format!("live{i}");
            let row = s
                .put_held(
                    &ask,
                    "run",
                    None,
                    "mate",
                    "tool",
                    "label",
                    &Value::Null,
                    100,
                )
                .unwrap();
            let settled = s.settle_live_held(&ask, target).unwrap().unwrap();
            assert_eq!(settled.state, target.as_str());
            for next in [Allowed, Denied, Expired, Abandoned] {
                assert!(s.settle_live_held(&ask, next).unwrap().is_none());
            }
            s.orphan_held().unwrap();
            let settled = s.held(row).unwrap().unwrap();
            for next in [Allowed, Denied, Expired, Abandoned] {
                assert!(match s.answer_held(row, next) {
                    Ok(value) => value.is_none(),
                    Err(_) => matches!(next, Expired | Abandoned),
                });
                assert!(match s.answer_held_with(row, next, 1, |_, _| Ok(())) {
                    Ok(value) => value.is_none(),
                    Err(_) => matches!(next, Expired | Abandoned),
                });
                assert_eq!(s.held(row).unwrap().unwrap(), settled);
            }
        }
        for (i, target) in [Allowed, Denied].into_iter().enumerate() {
            for with in [false, true] {
                let row = s
                    .put_held(
                        &format!("answer{i}{with}"),
                        "run",
                        None,
                        "mate",
                        "tool",
                        "label",
                        &Value::Null,
                        i64::MAX,
                    )
                    .unwrap();
                s.orphan_held().unwrap();
                let settled = if with {
                    s.answer_held_with(row, target, 1, |_, _| Ok(()))
                } else {
                    s.answer_held(row, target)
                }
                .unwrap()
                .unwrap();
                assert_eq!(
                    settled.state,
                    if target == Allowed {
                        "allowed"
                    } else {
                        "denied"
                    }
                );
            }
        }
    }

    /// Every decision on a held question goes through the machine's one guarded move: the owner's
    /// answer writes nothing before the row detaches or after its deadline, the sweep settles only
    /// what its deadline passed, and a decided row never moves again.
    #[test]
    fn held_decisions_obey_one_guard() {
        let s = Store::memory_db().unwrap();
        // Before detach the hub owns the question: the owner's answer writes nothing.
        let live = s
            .put_held("a", "r", None, "m", "Bash", "x", &Value::Null, i64::MAX)
            .unwrap();
        assert!(s.answer_held(live, HeldState::Allowed).unwrap().is_none());
        assert!(s
            .answer_held_with(live, HeldState::Denied, 1, |_, _| Ok(()))
            .unwrap()
            .is_none());
        // After the deadline the owner's answer writes nothing either: only the sweep settles it.
        let late = s
            .put_held("b", "r", None, "m", "Bash", "x", &Value::Null, 100)
            .unwrap();
        s.orphan_held().unwrap();
        assert!(s.answer_held(late, HeldState::Allowed).unwrap().is_none());
        assert!(s
            .answer_held_with(late, HeldState::Allowed, 100, |_, _| Ok(()))
            .unwrap()
            .is_none());
        assert_eq!(s.held(late).unwrap().unwrap().state, "pending");
        // The sweep settles it once, to denied-by-expiry; no move ever writes it again.
        let gone = s.expire_held(100).unwrap();
        assert_eq!(
            (gone.len(), gone[0].id, gone[0].state.as_str()),
            (1, late, "expired")
        );
        assert!(s.answer_held(late, HeldState::Allowed).unwrap().is_none());
        assert!(s
            .answer_held_with(late, HeldState::Denied, 1, |_, _| Ok(()))
            .unwrap()
            .is_none());
        assert!(s.expire_held(200).unwrap().is_empty());
        assert_eq!(s.held(late).unwrap().unwrap().state, "expired");
        // A denied row never re-decides: not by the owner, not by the sweep.
        let denied = s
            .put_held("c", "r", None, "m", "Bash", "x", &Value::Null, i64::MAX)
            .unwrap();
        s.orphan_held().unwrap();
        assert_eq!(
            s.answer_held(denied, HeldState::Denied)
                .unwrap()
                .unwrap()
                .state,
            "denied"
        );
        assert!(s.answer_held(denied, HeldState::Allowed).unwrap().is_none());
        assert!(s
            .answer_held_with(denied, HeldState::Allowed, 1, |_, _| Ok(()))
            .unwrap()
            .is_none());
        assert_eq!(s.held(denied).unwrap().unwrap().state, "denied");
        // The table's whole vocabulary round-trips through the public API: every stored state is
        // one the enum knows, and exactly the decided rows carry decided_at.
        for (i, target) in [
            HeldState::Allowed,
            HeldState::Denied,
            HeldState::Expired,
            HeldState::Abandoned,
        ]
        .into_iter()
        .enumerate()
        {
            let ask = format!("s{i}");
            s.put_held(&ask, "r", None, "m", "Bash", "x", &Value::Null, 1)
                .unwrap();
            s.settle_live_held(&ask, target).unwrap();
        }
        let mut st = s
            .conn
            .prepare("SELECT state, decided_at IS NOT NULL FROM held_approvals")
            .unwrap();
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>>>()
            .unwrap();
        for (state, decided) in rows {
            assert!(
                ["pending", "allowed", "denied", "expired", "abandoned"].contains(&state.as_str()),
                "{state} is not a state the table knows"
            );
            assert_eq!(decided, state != "pending", "{state} decided_at mismatch");
        }
    }

    /// A run that ends without settling its question must not pin it pending+live until the next
    /// app start: `detach_held_for_run` detaches that run's rows at once (still pending, so the
    /// owner answers and `waiting` counts them) and never another run's or a settled row.
    #[test]
    fn a_dead_runs_live_question_detaches_and_is_then_answerable() {
        let s = Store::memory_db().unwrap();
        let a = s
            .put_held(
                "a1",
                "run-a",
                None,
                "m",
                "Bash",
                "x",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let a2 = s
            .put_held(
                "a3",
                "run-a",
                None,
                "m",
                "Bash",
                "z",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let b = s
            .put_held(
                "b1",
                "run-b",
                None,
                "m",
                "Bash",
                "y",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let done = s
            .put_held(
                "a2",
                "run-a",
                None,
                "m",
                "Bash",
                "w",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        s.settle_live_held("a2", HeldState::Denied).unwrap();
        assert_eq!(s.detach_held_for_run("run-a").unwrap(), 2);
        for id in [a, a2] {
            let h = s.held(id).unwrap().unwrap();
            assert!(
                !h.live && h.state == "pending",
                "row {id} must detach pending"
            );
        }
        // Still pending, so waiting counts them and the owner answers each once.
        assert_eq!(s.held_pending_count().unwrap(), 3);
        assert_eq!(
            s.answer_held(a, HeldState::Allowed).unwrap().unwrap().state,
            "allowed"
        );
        assert_eq!(
            s.answer_held(a2, HeldState::Denied).unwrap().unwrap().state,
            "denied"
        );
        assert_eq!(s.held_pending_count().unwrap(), 1);
        // Run B's question still belongs to its live hub: not detached, not owner-answerable.
        let b_row = s.held(b).unwrap().unwrap();
        assert!(b_row.live && b_row.state == "pending");
        assert!(s.answer_held(b, HeldState::Denied).unwrap().is_none());
        // The settled row of the same run never moved, and unknown runs write nothing.
        assert_eq!(s.held(done).unwrap().unwrap().state, "denied");
        assert_eq!(s.detach_held_for_run("ghost").unwrap(), 0);
        assert_eq!(s.detach_held_for_run("run-a").unwrap(), 0);
    }

    /// Wave 35: a routine's question survives a restart. Before it, the live hub settles it; after it, the row is no longer
    /// live, the owner's answer settles it once, and an unanswered one expires at its deadline, not before.
    #[test]
    fn a_held_question_survives_a_restart_and_is_answered_or_expired_once() {
        let dir = std::env::temp_dir().join(format!("seq-held-{}-{}", std::process::id(), now()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.db");
        {
            let s = Store::open(&path).unwrap();
            assert_eq!(s.hold_hours(), DEFAULT_HOLD_HOURS);
            s.set_hold_hours(0).unwrap();
            assert_eq!(s.hold_hours(), 1);
            s.set_hold_hours(4).unwrap();
            let push = serde_json::json!({ "command": "git push" });
            let a = s
                .put_held(
                    "ap1",
                    "t5",
                    Some(5),
                    "juniper",
                    "Bash",
                    "Bash: git push",
                    &push,
                    1_000,
                )
                .unwrap();
            s.put_held(
                "ap2",
                "t6",
                Some(6),
                "juniper",
                "Bash",
                "Bash: rm",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
            s.put_held(
                "ap3",
                "t7",
                Some(7),
                "miso",
                "Bash",
                "Bash: ls",
                &Value::Null,
                9_000,
            )
            .unwrap();
            // Live: the owner's answer through the hub settles it; the store does not answer a live one itself.
            assert_eq!(s.answer_held(a, HeldState::Allowed).unwrap(), None);
            assert_eq!(
                s.settle_live_held("ap1", HeldState::Allowed)
                    .unwrap()
                    .unwrap()
                    .state,
                "allowed"
            );
            assert_eq!(s.settle_live_held("ap1", HeldState::Denied).unwrap(), None);
        }
        // Restart: the same file, a new app.
        let s = Store::open(&path).unwrap();
        assert_eq!(s.hold_hours(), 4);
        assert_eq!(s.orphan_held().unwrap(), 2);
        let p = s.held_pending().unwrap();
        let ids: Vec<&str> = p.iter().map(|h| h.ask_id.as_str()).collect();
        assert_eq!(ids, ["ap2", "ap3"]);
        assert!(p.iter().all(|h| !h.live));
        // A new run of the hub numbers from ap1 again: an old row is never settled by a new question's id.
        assert_eq!(s.settle_live_held("ap2", HeldState::Allowed).unwrap(), None);
        assert!(s.expire_held(8_999).unwrap().is_empty());
        let yes = s.answer_held(p[0].id, HeldState::Allowed).unwrap().unwrap();
        assert_eq!((yes.state.as_str(), yes.thread_id), ("allowed", Some(6)));
        assert_eq!(
            s.answer_held(p[0].id, HeldState::Denied).unwrap(),
            None,
            "answered once"
        );
        let gone = s.expire_held(9_000).unwrap();
        assert_eq!(gone.len(), 1);
        assert_eq!(
            (gone[0].ask_id.as_str(), gone[0].state.as_str()),
            ("ap3", "expired")
        );
        assert!(s.held_pending().unwrap().is_empty());
        assert_eq!(
            s.answer_held(gone[0].id, HeldState::Allowed).unwrap(),
            None,
            "an expired one stays denied"
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn held_inbox_pages_are_bounded_counted_and_exclude_arguments() {
        let s = Store::memory_db().unwrap();
        let secret = serde_json::json!({"command":"PRIVATE-ARGUMENT"});
        let planted_label = format!(
            "token ghp_ABCDEFGHIJKLMNOPQRSTUVWX1234 contact private@example.com {}",
            "x".repeat(2_000)
        );
        for i in 0..(HELD_ASK_PAGE_MAX + 3) {
            s.put_held(
                &format!("a{i}"),
                &format!("run{i}"),
                None,
                "juniper",
                "password=hunter2",
                &planted_label,
                &secret,
                i as i64 + 10,
            )
            .unwrap();
        }
        // Model rows left by the preceding app process before testing the prior-session inbox projection.
        s.orphan_held().unwrap();
        assert_eq!(s.held_pending_count().unwrap(), HELD_ASK_PAGE_MAX + 3);
        let first = s.held_pending_page(None, usize::MAX).unwrap();
        assert_eq!(first.items.len(), HELD_ASK_PAGE_MAX);
        assert_eq!(first.total, HELD_ASK_PAGE_MAX + 3);
        assert!(first.next_after_id.is_some());
        let encoded = crate::json_to_string(&first).unwrap();
        assert!(!encoded.contains("PRIVATE-ARGUMENT"));
        assert!(!encoded.contains("hunter2"));
        assert!(!encoded.contains("ghp_ABCDEFGHIJKLMNOP"));
        assert!(!encoded.contains("private@example.com"));
        assert!(encoded.contains("[redacted]"));
        assert!(first.items[0].label.chars().count() <= 500);
        assert!(!encoded.contains("run0"));
        let rest = s.held_pending_page(first.next_after_id, 50).unwrap();
        assert_eq!(rest.items.len(), 3);
        assert!(rest.items[0].id > first.items.last().unwrap().id);
        assert_eq!(rest.next_after_id, None);
    }

    // Changed fixture: Allow is offered only when it would start the routine again, so the local row's routine is on,
    // and its question comes from a run that recorded the routine's version.
    #[test]
    fn held_inbox_marks_prior_rows_without_a_local_routine_as_not_allowable() {
        let s = Store::memory_db().unwrap();
        let mut local = validate(&draft("Juniper"), None, &[]).unwrap();
        local.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&local).unwrap();
        let run = s
            .start_routine_run("juniper", "every", routine_rev(&local).as_deref())
            .unwrap();
        let local_thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, local_thread).unwrap();
        let mut remote = validate(&draft("Miso"), None, &[]).unwrap();
        remote.routine = Some(Routine::default());
        remote.device = Some(Device {
            key: "ab".repeat(32),
            name: "Other device".into(),
        });
        s.put_teammate(&remote).unwrap();
        let missing = s
            .put_held(
                "a",
                "r1",
                None,
                "gone",
                "Bash",
                "label",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let remote_id = s
            .put_held(
                "b",
                "r2",
                None,
                "miso",
                "Bash",
                "label",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let local_id = s
            .put_held(
                "c",
                "r3",
                Some(local_thread),
                "juniper",
                "Bash",
                "label",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        // `put_held` creates live questions; this page validates the restart/replay policy.
        s.orphan_held().unwrap();
        let page = s.held_pending_page(None, 50).unwrap();
        assert!(
            !page
                .items
                .iter()
                .find(|x| x.id == missing)
                .unwrap()
                .can_allow
        );
        let remote = page.items.iter().find(|x| x.id == remote_id).unwrap();
        assert!(!remote.can_allow);
        assert!(remote
            .allow_unavailable_reason
            .as_deref()
            .unwrap()
            .contains("another device"));
        assert!(
            page.items
                .iter()
                .find(|x| x.id == local_id)
                .unwrap()
                .can_allow
        );
    }

    #[test]
    fn prior_session_answer_obeys_deadline_and_rolls_back_dependent_failure() {
        let s = Store::memory_db().unwrap();
        let id = s
            .put_held(
                "a",
                "r",
                None,
                "juniper",
                "Bash",
                "label",
                &Value::Null,
                100,
            )
            .unwrap();
        // The owner can answer locally only after the old hub and CLI have gone away.
        s.orphan_held().unwrap();
        assert!(s
            .answer_held_with(id, HeldState::Allowed, 100, |_, _| Ok(()))
            .unwrap()
            .is_none());
        assert_eq!(s.held(id).unwrap().unwrap().state, "pending");
        assert!(s
            .answer_held_with(id, HeldState::Allowed, 99, |_, _| Err(
                rusqlite::Error::QueryReturnedNoRows
            ))
            .is_err());
        assert_eq!(
            s.held(id).unwrap().unwrap().state,
            "pending",
            "dependent failure rolls back claim"
        );
        assert!(s
            .answer_held_with(id, HeldState::Denied, 99, |_, _| Ok(()))
            .unwrap()
            .is_some());
        assert_eq!(s.held_pending_count().unwrap(), 0);
    }

    #[test]
    fn held_expiry_rolls_back_dependent_writes_and_retries_as_a_batch() {
        let s = Store::memory_db().unwrap();
        s.conn.execute_batch("CREATE TABLE expiry_side_effects(id INTEGER); CREATE TRIGGER fail_expiry_side_effect BEFORE INSERT ON expiry_side_effects WHEN NEW.id=2 BEGIN SELECT RAISE(ABORT, 'injected downstream failure'); END;").unwrap();
        let first = s
            .put_held(
                "a",
                "r1",
                None,
                "juniper",
                "Bash",
                "first",
                &Value::Null,
                10,
            )
            .unwrap();
        let second = s
            .put_held(
                "b",
                "r2",
                None,
                "juniper",
                "Bash",
                "second",
                &Value::Null,
                10,
            )
            .unwrap();
        s.orphan_held().unwrap();
        assert!(s
            .expire_held_with(10, |tx, h| {
                tx.execute("INSERT INTO expiry_side_effects VALUES(?1)", [h.id])?;
                Ok(())
            })
            .is_err());
        assert_eq!(s.held(first).unwrap().unwrap().state, "pending");
        assert_eq!(s.held(second).unwrap().unwrap().state, "pending");

        s.conn
            .execute_batch("DROP TRIGGER fail_expiry_side_effect;")
            .unwrap();
        let expired = s
            .expire_held_with(10, |tx, h| {
                tx.execute("INSERT INTO expiry_side_effects VALUES(?1)", [h.id])?;
                Ok(())
            })
            .unwrap();
        assert_eq!(expired.len(), 2);
        assert_eq!(
            s.conn
                .query_row("SELECT count(*) FROM expiry_side_effects", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert!(s.held_pending().unwrap().is_empty());
    }

    #[test]
    fn brake_hours_and_seen_at_persist() {
        let s = Store::memory_db().unwrap();
        assert_eq!(s.brake_hours(), DEFAULT_BRAKE_HOURS);
        s.set_brake_hours(4).unwrap();
        assert_eq!(s.brake_hours(), 4);
        assert_eq!(s.seen_at(), None);
        s.mark_seen(77).unwrap();
        assert_eq!(s.seen_at(), Some(77));
    }

    #[test]
    fn an_allowed_prior_session_question_leaves_a_relaunch_that_survives_a_restart_and_runs_once() {
        let dir = std::env::temp_dir().join(format!(
            "seq-resume-intent-{}-{}",
            std::process::id(),
            now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("sequence.db");
        {
            let s = Store::open(&db).unwrap();
            let id = s
                .put_held(
                    "a1",
                    "run1",
                    None,
                    "juniper",
                    "Bash",
                    "git push",
                    &Value::Null,
                    i64::MAX,
                )
                .unwrap();
            s.orphan_held().unwrap();
            let answered = s
                .answer_held_with(id, HeldState::Allowed, 5, |tx, h| {
                    record_resume_intent(tx, h, Some("version"))
                })
                .unwrap();
            assert!(answered.is_some());
            // The app is killed here, before the replacement run starts.
        }
        let s = Store::open(&db).unwrap();
        let intents = s.resume_intents().unwrap();
        assert_eq!(intents.len(), 1, "{intents:?}");
        assert_eq!(intents[0].teammate, "juniper");
        assert_eq!(intents[0].rev.as_deref(), Some("version"));
        let run = s
            .begin_routine_run_for_intent(
                &intents[0].key,
                "juniper",
                "resume",
                intents[0].rev.as_deref(),
            )
            .unwrap();
        assert!(
            run.is_some(),
            "the first launch consumes the intent with its run record"
        );
        assert!(s.resume_intents().unwrap().is_empty());
        assert_eq!(
            s.begin_routine_run_for_intent(
                &intents[0].key,
                "juniper",
                "resume",
                intents[0].rev.as_deref()
            )
            .unwrap(),
            None,
            "a second launch of the same approval does nothing"
        );
        assert_eq!(s.routine_runs(Some("juniper"), 10).unwrap().len(), 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_approval_write_leaves_no_relaunch() {
        let s = Store::memory_db().unwrap();
        let id = s
            .put_held(
                "a1",
                "run1",
                None,
                "juniper",
                "Bash",
                "git push",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        s.orphan_held().unwrap();
        let failed = s.answer_held_with(id, HeldState::Allowed, 5, |tx, h| {
            record_resume_intent(tx, h, None)?;
            Err(rusqlite::Error::QueryReturnedNoRows)
        });
        assert!(failed.is_err());
        assert!(s.resume_intents().unwrap().is_empty());
        assert_eq!(s.held_pending_count().unwrap(), 1, "still waiting");
    }

    #[test]
    fn a_time_of_day_in_its_own_zone_runs_on_that_zones_wall_clock() {
        let utc = jiff::tz::TimeZone::UTC;
        let nine_ny = At {
            tz: Some("America/New_York".into()),
            ..at("09:00", &[])
        };
        // This computer is on UTC; 09:00 in New York in October is 13:00 UTC, after fall back it is 14:00 UTC.
        assert_eq!(
            next_run(
                &since_at(nine_ny.clone(), "2026-10-30T00:00:00Z"),
                None,
                ms("2026-10-30T12:00:00Z"),
                &utc
            ),
            Some(ms("2026-10-30T13:00:00Z"))
        );
        assert_eq!(
            next_run(
                &since_at(nine_ny.clone(), "2026-10-30T00:00:00Z"),
                Some(ms("2026-10-31T13:00:05Z")),
                ms("2026-10-31T13:01:00Z"),
                &utc
            ),
            Some(ms("2026-11-01T14:00:00Z"))
        );
        let r = since_at(nine_ny.clone(), "2026-10-30T00:00:00Z");
        assert!(
            !due_at(&r, None, ms("2026-10-30T09:30:00Z"), &utc),
            "09:00 UTC is not 09:00 in New York"
        );
        assert!(due_at(&r, None, ms("2026-10-30T13:00:00Z"), &utc));
        let saved = check_routine_at(
            None,
            &timed(At {
                tz: Some(" America/New_York ".into()),
                ..at("09:00", &[])
            }),
            5,
        )
        .unwrap();
        assert_eq!(saved.at.unwrap().tz.as_deref(), Some("America/New_York"));
        assert_eq!(
            check_routine_at(
                None,
                &timed(At {
                    tz: Some("Mars/Olympus_Mons".into()),
                    ..at("09:00", &[])
                }),
                5
            )
            .unwrap_err(),
            "Pick a time zone this computer knows."
        );
        let moved = check_routine_at(
            Some(&since_at(at("09:00", &[]), "2026-10-01T00:00:00Z")),
            &timed(nine_ny.clone()),
            ms("2026-10-30T00:00:00Z"),
        )
        .unwrap();
        assert_eq!(moved.at.unwrap().since, Some(ms("2026-10-30T00:00:00Z")));
        // Stored by a newer build with a zone this one does not know: this computer's zone.
        let unknown = since_at(
            At {
                tz: Some("Mars/Olympus_Mons".into()),
                ..at("09:00", &[])
            },
            "2026-10-30T00:00:00Z",
        );
        assert!(due_at(&unknown, None, ms("2026-10-30T09:00:00Z"), &utc));
        assert!(!crate::json_to_string(&timed(at("09:00", &[])))
            .unwrap()
            .contains("\"tz\""));
    }

    fn since_at(a: At, when: &str) -> Routine {
        timed(At {
            since: Some(ms(when)),
            ..a
        })
    }

    #[test]
    fn next_run_is_the_next_slot_or_the_end_of_the_interval() {
        let utc = jiff::tz::TimeZone::UTC;
        let weekdays = since("09:00", &[1, 2, 3, 4, 5], "2026-10-26T00:00:00Z");
        // Friday 10:00 after Friday's run: Monday 09:00.
        assert_eq!(
            next_run(
                &weekdays,
                Some(ms("2026-10-30T09:00:05Z")),
                ms("2026-10-30T10:00:00Z"),
                &utc
            ),
            Some(ms("2026-11-02T09:00:00Z"))
        );
        // Owed and not run yet (asleep through it): it runs now.
        assert_eq!(
            next_run(
                &weekdays,
                Some(ms("2026-10-29T09:00:05Z")),
                ms("2026-10-30T10:00:00Z"),
                &utc
            ),
            Some(ms("2026-10-30T10:00:00Z"))
        );
        // DST: the next 09:00 in New York after fall back is 25 hours after the one before.
        let daily = since("09:00", &[], "2026-10-26T00:00:00Z");
        assert_eq!(
            next_run(
                &daily,
                Some(ms("2026-10-31T13:00:05Z")),
                ms("2026-10-31T13:05:00Z"),
                &ny()
            ),
            Some(ms("2026-11-01T14:00:00Z"))
        );
        let every = |since: Option<i64>| Routine {
            every_minutes: Some(30),
            since,
            enabled: true,
            prompt: "Check CI".into(),
            ..Default::default()
        };
        assert_eq!(
            next_run(&every(Some(0)), Some(60_000), 120_000, &utc),
            Some(60_000 + 1_800_000)
        );
        assert_eq!(
            next_run(&every(Some(0)), None, 120_000, &utc),
            Some(1_800_000)
        );
        // A hand-written row with no stamp is owed at once.
        assert_eq!(
            next_run(&every(Some(0)), Some(0), 9_000_000, &utc),
            Some(9_000_000)
        );
        assert_eq!(next_run(&every(None), None, 7, &utc), Some(7));
        let event = Routine {
            on: Some("ci_failed".into()),
            enabled: true,
            prompt: "Fix it".into(),
            ..Default::default()
        };
        assert_eq!(next_run(&event, None, 0, &utc), None);
        let off = Routine {
            enabled: false,
            ..every(Some(0))
        };
        assert_eq!(next_run(&off, None, 0, &utc), None);
    }

    #[test]
    fn a_run_owed_long_after_its_slot_was_missed() {
        let utc = jiff::tz::TimeZone::UTC;
        let daily = since("09:00", &[], "2026-10-26T00:00:00Z");
        let last = Some(ms("2026-10-29T09:00:05Z"));
        assert!(!owed_late(&daily, last, ms("2026-10-30T09:00:30Z"), &utc));
        assert!(!owed_late(&daily, last, ms("2026-10-30T09:09:59Z"), &utc));
        assert!(owed_late(&daily, last, ms("2026-10-30T09:10:00Z"), &utc));
        assert!(owed_late(&daily, last, ms("2026-10-30T14:00:00Z"), &utc));
        assert!(!owed_late(
            &daily,
            Some(ms("2026-10-30T09:00:05Z")),
            ms("2026-10-30T14:00:00Z"),
            &utc
        ));
        let every = Routine {
            every_minutes: Some(60),
            since: Some(0),
            enabled: true,
            prompt: "Check CI".into(),
            ..Default::default()
        };
        // Last started at 0: owed at 60 min, late from 70 min.
        assert!(!owed_late(&every, Some(0), 3_600_000 + 60_000, &utc));
        assert!(owed_late(&every, Some(0), 3_600_000 + 600_000, &utc));
        let bare = Routine {
            since: None,
            ..every.clone()
        };
        assert!(!owed_late(&bare, None, 99_000_000, &utc));
    }

    /// Each field is written only when set, so an older row reads and writes as it did.
    #[test]
    fn a_routines_name_access_and_missed_policy_round_trip_and_fail_closed() {
        let saved = check_routine_at(
            None,
            &Routine {
                name: Some("  Morning triage ".into()),
                access: Some(Access::Read),
                missed: Some(Missed::Skip),
                ..timed(at("08:00", &[]))
            },
            5,
        )
        .unwrap();
        assert_eq!(saved.name.as_deref(), Some("Morning triage"));
        let json = serde_json::to_value(&saved).unwrap();
        assert_eq!(json["access"], "read");
        assert_eq!(json["missed"], "skip");
        let back: Routine = serde_json::from_value(json).unwrap();
        assert_eq!(back, saved);
        let blank = check_routine_at(
            None,
            &Routine {
                name: Some("   ".into()),
                ..timed(at("08:00", &[]))
            },
            5,
        )
        .unwrap();
        assert_eq!(blank.name, None);
        assert_eq!(
            check_routine_at(
                None,
                &Routine {
                    name: Some("x".repeat(61)),
                    ..timed(at("08:00", &[]))
                },
                5
            )
            .unwrap_err(),
            "Keep the name to 60 characters."
        );
        let older = crate::json_to_string(&timed(at("08:00", &[]))).unwrap();
        for key in ["\"name\"", "\"access\"", "\"missed\""] {
            assert!(!older.contains(key), "{key} in {older}");
        }
        let newer: Routine = crate::json_from_str(
            r#"{"prompt":"x","enabled":true,"every_minutes":30,"access":"sudo","missed":"queue"}"#,
        )
        .unwrap();
        assert_eq!(newer.access, Some(Access::Read));
        assert_eq!(newer.missed, Some(Missed::Skip));
    }

    #[test]
    fn a_routines_title_is_its_name_else_the_start_of_its_prompt() {
        let named = Routine {
            name: Some("Inbox".into()),
            prompt: "Go through my inbox".into(),
            ..Default::default()
        };
        assert_eq!(routine_title(&named), "Inbox");
        let short = Routine {
            prompt: "Check CI\nthen report".into(),
            ..Default::default()
        };
        assert_eq!(routine_title(&short), "Check CI");
        let long = Routine {
            prompt:
                "Go through the pull requests opened yesterday and summarise what changed in each"
                    .into(),
            ..Default::default()
        };
        assert_eq!(
            routine_title(&long),
            "Go through the pull requests opened yesterday…"
        );
        assert_eq!(routine_title(&Routine::default()), "Routine");
    }

    #[test]
    fn run_history_keeps_the_newest_runs_of_each_routine() {
        let s = Store::memory_db().unwrap();
        let open = s
            .begin_routine_run("juniper", "every", "running", "")
            .unwrap();
        for i in 0..ROUTINE_RUNS_KEPT + 5 {
            let id = s
                .begin_routine_run("juniper", "every", "running", "")
                .unwrap();
            s.end_routine_run(id, "done", &format!("run {i}")).unwrap();
        }
        s.begin_routine_run("miso", "every", "skipped", "Paused")
            .unwrap();
        let runs = s.routine_runs(Some("juniper"), 500).unwrap();
        let ended: Vec<&RoutineRun> = runs.iter().filter(|r| r.ended_at.is_some()).collect();
        assert_eq!(ended.len(), ROUTINE_RUNS_KEPT);
        assert_eq!(ended[0].note, format!("run {}", ROUTINE_RUNS_KEPT + 4));
        assert_eq!(ended.last().unwrap().note, "run 5");
        assert!(runs.iter().any(|r| r.id == open), "the open run stays");
        assert_eq!(
            s.routine_runs(Some("miso"), 10).unwrap().len(),
            1,
            "another routine's history is its own"
        );
        // A missed slot recorded under the skip policy counts as the slot's run, so the next slot is owed normally.
        s.begin_routine_run("tide", "every", "missed", "Missed")
            .unwrap();
        assert!(s.last_routine_start("tide").is_some());
    }

    #[test]
    fn every_template_expands_to_a_routine_the_store_accepts() {
        let all = crate::routine_templates::all();
        let ids: std::collections::BTreeSet<&str> = all.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), all.len(), "ids are unique");
        assert_eq!(
            ids.into_iter().collect::<Vec<_>>(),
            ["ci", "deps", "inbox", "prs", "standup"]
        );
        for t in &all {
            let r = crate::routine_templates::expand(t.id, Some("C:/src/app"), 1_000).unwrap();
            assert!(r.enabled, "{}", t.id);
            assert_eq!(r.project.as_deref(), Some("C:/src/app"));
            assert_eq!(r.name.as_deref(), Some(t.name));
            assert!(
                t.name.chars().count() <= 60 && !t.blurb.is_empty(),
                "{}",
                t.id
            );
            assert_eq!(check_routine_at(None, &r, 1_000).unwrap(), r, "{}", t.id);
        }
        let get = |id| crate::routine_templates::expand(id, None, 1_000).unwrap();
        let inbox = get("inbox");
        assert_eq!(
            inbox
                .at
                .as_ref()
                .map(|a| (a.time.as_str(), a.weekdays.len())),
            Some(("08:00", 0))
        );
        assert_eq!(inbox.access, Some(Access::Read));
        let ci = get("ci");
        assert_eq!(ci.on.as_deref(), Some("ci_failed"));
        assert_eq!(ci.access, Some(Access::Work));
        let deps = get("deps");
        assert_eq!(deps.at.as_ref().map(|a| a.weekdays.clone()), Some(vec![1]));
        assert_eq!(deps.access, Some(Access::Work));
        assert_eq!(get("standup").missed, Some(Missed::Skip));
        assert_eq!(get("prs").access, Some(Access::Read));
        assert_eq!(get("prs").project, None);
        assert!(crate::routine_templates::expand("nope", None, 0).is_err());
    }

    #[test]
    fn a_routine_saved_without_access_only_looks() {
        let missing = check_routine_at(None, &timed(at("08:00", &[])), 5).unwrap();
        assert_eq!(missing.access, Some(Access::Read));
        let null: Routine = crate::json_from_str(
            r#"{"prompt":"x","enabled":true,"every_minutes":30,"access":null}"#,
        )
        .unwrap();
        assert_eq!(
            check_routine_at(None, &null, 5).unwrap().access,
            Some(Access::Read)
        );
        let work = Routine {
            access: Some(Access::Work),
            ..timed(at("08:00", &[]))
        };
        assert_eq!(
            check_routine_at(None, &work, 5).unwrap().access,
            Some(Access::Work)
        );
    }

    #[test]
    fn a_store_from_before_run_versions_keeps_its_history_without_granting_a_version() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = dir.path().join("sequence.db");
        let conn = Store::open(&db).unwrap().conn;
        conn.execute_batch(
            "PRAGMA user_version=57;
             DROP TABLE routine_runs;
             CREATE TABLE routine_runs(id INTEGER PRIMARY KEY, teammate TEXT NOT NULL, trigger TEXT NOT NULL,
                 status TEXT NOT NULL, thread_id INTEGER, note TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL,
                 ended_at INTEGER);
             INSERT INTO routine_runs VALUES(1,'juniper','every','done',3,'',1,2);",
        ).unwrap();
        drop(conn);
        let s = Store::open(&db).unwrap();
        let old: Option<String> = s
            .conn
            .query_row("SELECT rev FROM routine_runs WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(old, None);
    }

    // Changed contract: schema 58 no longer grants such a routine its Pilot's access (no one chose it). It only looks
    // from now on, and its row says so until the person saves it.
    #[test]
    fn a_routine_stored_before_access_existed_only_looks_and_says_so() {
        let dir = tempfile::TempDir::new().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        for (id, access) in [("legacy", None), ("looks", Some(Access::Read))] {
            let mut t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": id, "agent": "claude" }),
            )
            .unwrap();
            t.routine = Some(Routine {
                access,
                ..timed(at("08:00", &[]))
            });
            s.put_teammate(&t).unwrap();
        }
        s.conn.execute_batch("PRAGMA user_version=57;").unwrap();
        drop(s);
        let s = Store::open(&db).unwrap();
        let access = |id: &str| s.teammate(id).unwrap().unwrap().routine.unwrap().access;
        let notice = |id: &str| -> Option<String> {
            s.conn
                .query_row(
                    "SELECT json_extract(profile,'$.routine.notice') FROM teammates WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(access("legacy"), Some(Access::Read));
        assert_eq!(notice("legacy").as_deref(), Some(ACCESS_NOTICE));
        assert_eq!(access("looks"), Some(Access::Read));
        assert_eq!(notice("looks"), None, "it chose to look");
        let legacy = s.teammate("legacy").unwrap().unwrap().routine.unwrap();
        let saved = check_routine_at(Some(&legacy), &legacy, 9).unwrap();
        assert_eq!(saved.notice, None, "the next save drops it");
    }

    #[test]
    fn an_unknown_stored_time_zone_blocks_no_switch_off_or_rename() {
        let stored = timed(At {
            tz: Some("Mars/Olympus".into()),
            since: Some(5),
            ..at("08:00", &[])
        });
        let off = Routine {
            enabled: false,
            ..stored.clone()
        };
        assert!(check_routine_at(Some(&stored), &off, 10).is_ok());
        let renamed = Routine {
            name: Some("Brief".into()),
            ..stored.clone()
        };
        assert!(check_routine_at(Some(&stored), &renamed, 10).is_ok());
        assert!(check_routine_at(Some(&off), &stored, 10).is_ok(), "back on");
        let moved = Routine {
            at: Some(At {
                time: "09:00".into(),
                ..stored.at.clone().unwrap()
            }),
            ..stored.clone()
        };
        assert_eq!(
            check_routine_at(Some(&stored), &moved, 10).unwrap_err(),
            "Pick a time zone this computer knows.",
            "a schedule that changes is checked"
        );
        assert!(check_routine_at(None, &stored, 10).is_err());
    }

    #[test]
    fn a_run_the_app_stopped_ends_at_start_unless_a_question_waits_on_it() {
        use crate::threadstatus::ThreadStatus;
        let s = Store::memory_db().unwrap();
        let attached = |mate: &str, status: ThreadStatus| {
            let run = s.begin_routine_run(mate, "every", "running", "").unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            s.set_thread_status(thread, status, 1).unwrap();
            thread
        };
        attached("juniper", ThreadStatus::Running);
        let asked = attached("tide", ThreadStatus::Waiting);
        s.put_held(
            "a1",
            "r1",
            Some(asked),
            "tide",
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        s.begin_routine_run("miso", "every", "running", "").unwrap();
        // What the app does at start: settle the runs the last close cut short, then their routines' records.
        s.settle_orphans("This run ended when the app closed.")
            .unwrap();
        s.end_interrupted_routine_runs().unwrap();
        let newest = |mate: &str| s.routine_runs(Some(mate), 1).unwrap().remove(0);
        for mate in ["juniper", "miso"] {
            let run = newest(mate);
            assert_eq!(
                (run.status.as_str(), run.ended_at.is_some()),
                ("failed", true),
                "{mate}"
            );
            assert!(!s.routine_running(mate));
        }
        let waits = newest("tide");
        assert_eq!((waits.status.as_str(), waits.ended_at), ("running", None));
        assert!(
            s.routine_running("tide"),
            "its question can still be answered"
        );
    }

    #[test]
    fn a_read_only_pilots_routine_only_looks_whatever_it_was_saved_with() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        let work = Routine {
            access: Some(Access::Work),
            ..timed(at("08:00", &[]))
        };
        assert!(!only_looks(&t, &work));
        assert!(only_looks(&t, &Routine::default()), "no access only looks");
        t.pilot.permission = Some(crate::pilots::Permission::ReadOnly);
        assert!(only_looks(&t, &work), "its Pilot is Read only");
    }

    #[test]
    fn a_run_waiting_on_a_question_keeps_its_routine_busy_after_a_skip() {
        let s = Store::memory_db().unwrap();
        let waiting = s
            .begin_routine_run("juniper", "every", "running", "")
            .unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(waiting, thread).unwrap();
        s.set_thread_status(thread, crate::threadstatus::ThreadStatus::Waiting, 1)
            .unwrap();
        s.begin_routine_run(
            "juniper",
            "every",
            "skipped",
            "Skipped: the last run is still going",
        )
        .unwrap();
        assert!(s.routine_running("juniper"));
        s.begin_routine_run("tide", "every", "running", "").unwrap();
        assert!(
            s.routine_running("tide"),
            "claimed, its thread not made yet"
        );
    }

    #[test]
    fn an_interval_switched_back_on_owes_its_first_run_one_interval_after() {
        let r = Routine {
            every_minutes: Some(30),
            enabled: true,
            prompt: "x".into(),
            since: Some(100 * 60_000),
            ..Default::default()
        };
        let utc = jiff::tz::TimeZone::UTC;
        let now = 101 * 60_000;
        assert!(!due(&r, Some(0), now));
        assert!(!owed_late(&r, Some(0), now, &utc));
        assert_eq!(next_run(&r, Some(0), now, &utc), Some(130 * 60_000));
        assert!(due(&r, Some(0), 130 * 60_000));
    }

    #[test]
    fn history_stays_within_its_limit_when_two_open_runs_end() {
        let s = Store::memory_db().unwrap();
        for _ in 0..ROUTINE_RUNS_KEPT {
            let id = s
                .begin_routine_run("juniper", "every", "running", "")
                .unwrap();
            s.end_routine_run(id, "done", "").unwrap();
        }
        let a = s
            .begin_routine_run("juniper", "every", "running", "")
            .unwrap();
        let b = s
            .begin_routine_run("juniper", "manual", "running", "")
            .unwrap();
        s.end_routine_run(a, "done", "").unwrap();
        s.end_routine_run(b, "failed", "").unwrap();
        let ended = s
            .routine_runs(Some("juniper"), 500)
            .unwrap()
            .into_iter()
            .filter(|r| r.ended_at.is_some())
            .count();
        assert_eq!(ended, ROUTINE_RUNS_KEPT);
    }

    // Changed contract: a routine's version is a hash of what a run does, not the time it last changed, so an edit made
    // earlier on another computer and synced in later still moves it; a run with no recorded version never resumes.
    #[test]
    fn a_routines_version_moves_when_what_a_run_does_changes() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(check_routine_at(None, &timed(at("08:00", &[])), 100).unwrap());
        let first = routine_rev(&t).unwrap();
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|b| b.is_ascii_hexdigit()));
        let saved = check_routine_at(t.routine.as_ref(), t.routine.as_ref().unwrap(), 200).unwrap();
        assert_eq!(
            routine_rev(&Teammate {
                routine: Some(saved),
                ..t.clone()
            })
            .unwrap(),
            first
        );
        let with = |change: &dyn Fn(&mut Teammate)| {
            let mut u = t.clone();
            change(&mut u);
            routine_rev(&u).unwrap()
        };
        fn r(u: &mut Teammate) -> &mut Routine {
            u.routine.as_mut().unwrap()
        }
        assert_eq!(with(&|_| {}), first, "the same content, the same version");
        for same in [
            with(&|u| r(u).enabled = false),
            with(&|u| r(u).name = Some("Brief".into())),
            with(&|u| r(u).missed = Some(Missed::Skip)),
            with(&|u| r(u).since = Some(999)),
            with(&|u| r(u).at.as_mut().unwrap().since = Some(999)),
            with(&|u| r(u).notice = Some(ACCESS_NOTICE.into())),
            with(&|u| u.name = "Juniper Two".into()),
        ] {
            assert_eq!(same, first);
        }
        for changed in [
            with(&|u| r(u).prompt = "Evening brief".into()),
            with(&|u| r(u).access = Some(Access::Work)),
            with(&|u| r(u).project = Some("C:/src/other".into())),
            with(&|u| r(u).at.as_mut().unwrap().time = "09:00".into()),
            with(&|u| r(u).at.as_mut().unwrap().tz = Some("Asia/Tokyo".into())),
            with(&|u| {
                r(u).at = None;
                r(u).on = Some("app_start".into());
            }),
            with(&|u| u.pilot.permission = Some(crate::pilots::Permission::ReadOnly)),
            with(&|u| u.agent = "codex".into()),
            with(&|u| u.id = "another".into()),
            with(&|u| {
                u.device = Some(Device {
                    key: "a".repeat(64),
                    name: "Desk".into(),
                })
            }),
            with(&|u| u.approval = Some(Mode::Ask)),
            with(&|u| u.tools = Some(vec!["Read".into()])),
            with(&|u| u.pilot.ask_before.push("publish".into())),
            with(&|u| u.pilot.sandbox = Some("local".into())),
            with(&|u| r(u).at.as_mut().unwrap().weekdays = vec![1]),
            with(&|u| r(u).every_minutes = Some(60)),
            with(&|u| r(u).on = Some("ci_failed".into())),
        ] {
            assert_ne!(changed, first);
        }
        // Exercise every serialized field, including optional Pilot settings and an unknown future field.
        let mut full = serde_json::to_value(&t).unwrap();
        full.as_object_mut().unwrap().extend(serde_json::json!({
            "role":"research", "job":"report", "model":"small", "effort":"high", "routing":"news",
            "pilot_uid":"stable", "routines":[{}], "sandbox":"local", "spend_cap_month_usd":12,
            "skills":["search"], "paused":true, "voice":{"cite":true}, "instructions":"read",
            "done_when":"tested", "rules":["test"], "memory":{"read":["own"],"write":"off"},
            "review":{"reviewer":"auto"}, "future_setting":true,
            "mark":{"family":"arc","lines":3,"angle":0}
        }).as_object().unwrap().clone());
        let profile: Teammate = serde_json::from_value(full).unwrap();
        let full = serde_json::to_value(&profile).unwrap();
        let rev = routine_rev(&profile).unwrap();
        for key in full.as_object().unwrap().keys() {
            let mut change = full.clone();
            match key.as_str() {
                "id" | "agent" | "name" | "color" => change[key] = "different".into(),
                "head" => change[key] = "triangle".into(),
                "created_at" => change[key] = 999.into(),
                _ => {
                    change.as_object_mut().unwrap().remove(key);
                }
            }
            let edited: Teammate = serde_json::from_value(change).unwrap();
            let cosmetic = matches!(
                key.as_str(),
                "name" | "color" | "head" | "mark" | "created_at"
            );
            assert_eq!(
                routine_rev(&edited).as_ref() == Some(&rev),
                cosmetic,
                "{key}"
            );
        }
        let mut writing = profile.clone();
        writing.pilot.memory.as_mut().unwrap().write = Some("unreviewed".into());
        assert_ne!(routine_rev(&writing).unwrap(), rev);
        assert!(may_resume(&t, Some(&first)));
        assert!(!may_resume(&t, Some("an earlier version")), "changed");
        assert!(!may_resume(&t, None), "no version recorded");
        let mut off = t.clone();
        r(&mut off).enabled = false;
        assert!(!may_resume(&off, Some(&first)), "switched off");
        assert_eq!(
            routine_rev(&Teammate {
                routine: None,
                ..t.clone()
            }),
            None
        );
        let s = Store::memory_db().unwrap();
        let run = s
            .start_routine_run("juniper", "every", Some(&first))
            .unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, thread).unwrap();
        assert_eq!(
            s.routine_run_rev_of_thread(thread).as_deref(),
            Some(first.as_str())
        );
    }

    #[test]
    fn a_delegated_live_question_checks_its_routine_ancestor() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(timed(at("08:00", &[])));
        t.routine.as_mut().unwrap().access = Some(Access::Work);
        s.put_teammate(&t).unwrap();
        let run = s
            .start_routine_run(&t.id, "every", routine_rev(&t).as_deref())
            .unwrap();
        let root = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, root).unwrap();
        let child = s.create_thread("Delegate", "claude", Some(root)).unwrap();
        let leaf = s.create_thread("Helper", "claude", Some(child)).unwrap();
        s.put_held(
            "a1",
            "r",
            Some(child),
            "scout",
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        s.put_held(
            "a2",
            "r",
            Some(leaf),
            "",
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        let check = |reason: Option<&str>| {
            let page = s.held_pending_page(None, 10).unwrap();
            assert_eq!(page.items.len(), 2);
            for item in page.items {
                assert_eq!(item.allow_unavailable_reason.as_deref(), reason);
                assert_eq!(item.can_allow, reason.is_none());
            }
            for ask in ["a1", "a2"] {
                assert_eq!(s.may_answer_live_held(ask, "r").unwrap(), reason.is_none());
            }
        };
        check(None);
        t.routine.as_mut().unwrap().enabled = false;
        s.put_teammate(&t).unwrap();
        check(Some(ALLOW_OFF));
        t.routine.as_mut().unwrap().enabled = true;
        t.routine.as_mut().unwrap().access = Some(Access::Read);
        s.put_teammate(&t).unwrap();
        check(Some(ALLOW_CHANGED));
    }

    #[test]
    fn an_unlinked_run_does_not_block_an_unrelated_chat_with_the_same_pilot() {
        let s = Store::memory_db().unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        s.start_routine_run("juniper", "every", Some("version"))
            .unwrap();
        assert_eq!(
            s.routine_allow_problem("juniper", Some(chat), true)
                .unwrap(),
            None
        );
    }

    #[test]
    fn a_live_question_before_the_routine_thread_is_linked_has_no_allow() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&t).unwrap();
        let run = s
            .start_routine_run(&t.id, "every", routine_rev(&t).as_deref())
            .unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.mark_routine_linking(thread);
        let child = s.create_thread("Delegate", "claude", Some(thread)).unwrap();
        assert_eq!(
            s.routine_allow_problem("", Some(child), true).unwrap(),
            Some(ALLOW_LINKING)
        );
        s.put_held(
            "a1",
            "r",
            Some(thread),
            &t.id,
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        let offer = || s.held_pending_page(None, 10).unwrap().items.remove(0);
        assert!(!offer().can_allow);
        assert_eq!(
            offer().allow_unavailable_reason.as_deref(),
            // This run has a version. The thread link is still being recorded.
            Some("This routine is still starting. Try again in a moment.")
        );
        assert!(!s.may_answer_live_held("a1", "r").unwrap());
        s.set_routine_thread(run, thread).unwrap();
        assert!(offer().can_allow);
        assert!(s.may_answer_live_held("a1", "r").unwrap());
    }

    #[test]
    fn live_and_unversioned_questions_require_the_profile_that_asked() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&t).unwrap();
        let ask = |id, rev| {
            let run = s.start_routine_run("juniper", "every", rev).unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            s.put_held(
                id,
                "r",
                Some(thread),
                "juniper",
                "Bash",
                "npm test",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        };
        let first = routine_rev(&t);
        ask("a1", first.as_deref());
        let offer = || s.held_pending_page(None, 10).unwrap().items.pop().unwrap();
        assert!(offer().can_allow);
        t.routine.as_mut().unwrap().enabled = false;
        s.put_teammate(&t).unwrap();
        assert!(!offer().can_allow);
        assert_eq!(offer().allow_unavailable_reason.as_deref(), Some(ALLOW_OFF));
        t.routine.as_mut().unwrap().enabled = true;
        t.pilot.instructions = Some("Read only".into());
        s.put_teammate(&t).unwrap();
        assert!(!offer().can_allow);
        assert_eq!(
            offer().allow_unavailable_reason.as_deref(),
            Some(ALLOW_CHANGED)
        );
        ask("a2", None);
        s.orphan_held().unwrap();
        assert!(!offer().can_allow);
        assert!(offer()
            .allow_unavailable_reason
            .unwrap()
            .contains("no saved version"));
    }

    #[test]
    fn an_old_question_offers_no_allow_once_its_routine_is_off_or_changed() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&t).unwrap();
        let run = s
            .start_routine_run("juniper", "every", routine_rev(&t).as_deref())
            .unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, thread).unwrap();
        s.put_held(
            "a1",
            "r1",
            Some(thread),
            "juniper",
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        s.orphan_held().unwrap();
        let offer = || {
            let item = s.held_pending_page(None, 10).unwrap().items.remove(0);
            (item.can_allow, item.allow_unavailable_reason)
        };
        assert_eq!(offer(), (true, None), "on and unchanged");
        let mut off = t.clone();
        off.routine.as_mut().unwrap().enabled = false;
        s.put_teammate(&off).unwrap();
        assert_eq!(offer(), (false, Some(ALLOW_OFF.into())));
        let mut changed = t.clone();
        changed.routine.as_mut().unwrap().prompt = "Evening brief".into();
        s.put_teammate(&changed).unwrap();
        assert_eq!(offer(), (false, Some(ALLOW_CHANGED.into())));
    }

    #[test]
    fn a_question_that_asks_for_a_choice_cannot_be_allowed_with_a_yes() {
        let s = Store::memory_db().unwrap();
        let choice = serde_json::json!({ "questions": [{
            "question": "Which runtime should the brief assume?",
            "options": [{ "label": "Node" }, { "label": "Bun" }]
        }] });
        s.put_held(
            "a1",
            "r1",
            None,
            "juniper",
            "AskUserQuestion",
            "Which runtime?",
            &choice,
            i64::MAX,
        )
        .unwrap();
        s.put_held(
            "a2",
            "r1",
            None,
            "juniper",
            "Bash",
            "npm test",
            &Value::Null,
            i64::MAX,
        )
        .unwrap();
        let page = s.held_pending_page(None, 10).unwrap();
        let by = |ask: &str| {
            page.items
                .iter()
                .find(|i| i.label.contains(ask))
                .cloned()
                .unwrap()
        };
        let choice = by("runtime");
        assert!(!choice.can_allow);
        assert!(choice.answer_in_thread);
        assert_eq!(
            choice.allow_unavailable_reason.as_deref(),
            Some(ANSWER_IN_THREAD)
        );
        assert!(by("npm").can_allow);
    }

    #[test]
    fn a_template_that_only_looks_needs_no_shell() {
        for t in crate::routine_templates::all() {
            if t.routine.access != Some(Access::Read) {
                continue;
            }
            for shell in [" gh ", "CLI", " git ", "terminal", "shell"] {
                assert!(
                    !t.routine.prompt.contains(shell),
                    "{} asks for {shell:?}: {}",
                    t.id,
                    t.routine.prompt
                );
            }
        }
    }
}
