//! A team in one file: the person's Pilots, the channels they are in and their routines, written to
//! `<team name>.nova-team.json` and read back on another profile after a review and a yes (docs/TEAM-FILE.md).
//!
//! The file is a stranger's input. It is parsed straight into the typed structs below, which refuse a field they do not
//! know and a field given twice, so nothing the types do not name can come in. What a Pilot carries is decided once, in
//! [`FIELDS`]; [`file_pilot`] destructures a [`Teammate`] whole, so a field added later does not build until it is
//! placed. Nothing that can run comes in switched on, nothing carries access, and import is one transaction.
use crate::groupchat::{chat_id_of, member_teammate};
use crate::pilots::Voice;
use crate::store::{now, Store};
use crate::teammates::{handle_of, At, Draft, Head, Routine, Teammate, NAME_MAX};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

/// The format this build writes and the newest it reads.
pub const VERSION: u32 = 1;
/// A team file's name ends with this.
pub const EXTENSION: &str = ".nova-team.json";
/// The largest file read.
pub const MAX_BYTES: usize = 1 << 20;
/// The most Pilots, channels, and Pilots in one channel.
pub const MAX_ITEMS: usize = 64;

/// The file. `nova_team` is written first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamFile {
    pub nova_team: u32,
    pub name: String,
    #[serde(default)]
    pub pilots: Vec<FilePilot>,
    #[serde(default)]
    pub channels: Vec<FileChannel>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilePilot {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<FileVoice>,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, deserialize_with = "strict_head")]
    pub head: Head,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<FileRoutine>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileVoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_words: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tone: Vec<String>,
}

/// A head shape this build draws, by its exact name: the store reads an unknown one as a square, a file refuses it.
fn strict_head<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Head, D::Error> {
    let word = String::deserialize(d)?;
    [
        Head::Square,
        Head::Rounded,
        Head::Circle,
        Head::Hexagon,
        Head::Octagon,
        Head::Diamond,
        Head::Triangle,
    ]
    .into_iter()
    .find(|h| serde_json::to_value(h).is_ok_and(|v| v == word.as_str()))
    .ok_or_else(|| serde::de::Error::custom("unknown head"))
}

/// What a routine does and when. `paused` is always true: a file that says otherwise is refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRoutine {
    #[serde(default)]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<Wake>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<FileAt>,
    pub paused: bool,
}

/// The events a routine wakes on ([`crate::teammates::ROUTINE_EVENTS`]): a closed set, so nothing else parses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wake {
    AppStart,
    ThreadDone,
    PrOpened,
    CiFailed,
    ErrorSpike,
    NewEmail,
}

impl Wake {
    /// Every event, in [`crate::teammates::ROUTINE_EVENTS`] order.
    const ALL: [Wake; 6] = [
        Wake::AppStart,
        Wake::ThreadDone,
        Wake::PrOpened,
        Wake::CiFailed,
        Wake::ErrorSpike,
        Wake::NewEmail,
    ];

    fn word(self) -> &'static str {
        crate::teammates::ROUTINE_EVENTS[self as usize]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileAt {
    pub time: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weekdays: Vec<u8>,
}

/// A channel and the Pilots in it, by their names in this file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileChannel {
    pub name: String,
    #[serde(default)]
    pub pilots: Vec<String>,
}

/// Whether a stored Pilot's field goes in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carry {
    In,
    Out,
}

/// Every key a stored Pilot has (a dotted path inside a carried object), whether it goes in the file, and why.
/// docs/TEAM-FILE.md is written from this table, and a test fails on a key it does not name.
pub const FIELDS: [(&str, Carry, &str); 44] = [
    ("id", Carry::Out, "made again from the name where it lands"),
    ("name", Carry::In, "a taken name comes in as Name-2"),
    ("role", Carry::In, ""),
    ("job", Carry::In, ""),
    ("color", Carry::In, ""),
    ("head", Carry::In, ""),
    (
        "agent",
        Carry::In,
        "by name; the profile's default when this computer cannot run it",
    ),
    (
        "model",
        Carry::In,
        "by name; the agent's default when this computer cannot run it",
    ),
    ("effort", Carry::In, "by name, with the model"),
    ("routing", Carry::In, ""),
    (
        "routine",
        Carry::In,
        "always paused in the file and where it lands",
    ),
    ("routine.prompt", Carry::In, ""),
    ("routine.every_minutes", Carry::In, ""),
    (
        "routine.on",
        Carry::In,
        "app_start, thread_done, pr_opened, ci_failed, error_spike or new_email, nothing else",
    ),
    ("routine.at", Carry::In, ""),
    ("routine.at.time", Carry::In, ""),
    ("routine.at.weekdays", Carry::In, ""),
    (
        "routine.at.since",
        Carry::Out,
        "when it was set on this computer",
    ),
    ("routine.enabled", Carry::Out, "written as paused"),
    ("routine.project", Carry::Out, "a folder on this computer"),
    (
        "routine.since",
        Carry::Out,
        "when it was set on this computer",
    ),
    (
        "routines",
        Carry::Out,
        "older routines that watch sources by path or address",
    ),
    ("device", Carry::Out, "a computer"),
    (
        "approval",
        Carry::Out,
        "access: the importing profile's own choice applies",
    ),
    (
        "tools",
        Carry::In,
        "by name; a connector's tool only when the importing profile has that connector",
    ),
    ("created_at", Carry::Out, "set where it lands"),
    (
        "pilot_uid",
        Carry::Out,
        "portable identity across your computers",
    ),
    (
        "mark",
        Carry::Out,
        "its drawn look, picked again where it lands",
    ),
    (
        "permission",
        Carry::Out,
        "access: the importing profile's own choice applies",
    ),
    (
        "ask_before",
        Carry::Out,
        "access: the importing profile's own choice applies",
    ),
    ("sandbox", Carry::Out, "a sandbox on this computer"),
    (
        "spend_cap_month_usd",
        Carry::Out,
        "money is set by the person who pays",
    ),
    (
        "skills",
        Carry::In,
        "by name; a skill the importing profile does not have is left out",
    ),
    (
        "paused",
        Carry::Out,
        "a Pilot arrives ready; its routine arrives paused",
    ),
    ("voice", Carry::In, ""),
    ("voice.reply_words", Carry::In, ""),
    ("voice.cite", Carry::In, ""),
    ("voice.asks", Carry::In, ""),
    ("voice.tone", Carry::In, ""),
    (
        "instructions",
        Carry::In,
        "at most 4000 characters (600 before; an older file reads unchanged); shown in full before the import is confirmed",
    ),
    ("done_when", Carry::In, ""),
    ("rules", Carry::In, ""),
    ("memory", Carry::Out, "what it may remember"),
    (
        "review",
        Carry::Out,
        "names another Pilot by its id on this computer",
    ),
];

/// Fields a newer build wrote, which this build keeps on the Pilot but cannot place.
const NEWER_FIELDS: (&str, &str) = (
    "(fields a newer build wrote)",
    "this build cannot say what they do",
);

/// The table docs/TEAM-FILE.md holds between its markers.
pub fn fields_doc() -> String {
    let mut s = String::from("| Field | In the file | Why |\n|---|---|---|\n");
    let mut rows: Vec<(&str, &str, &str)> = FIELDS
        .iter()
        .map(|(k, c, why)| (*k, if *c == Carry::In { "yes" } else { "no" }, *why))
        .collect();
    rows.push((NEWER_FIELDS.0, "no", NEWER_FIELDS.1));
    for (k, c, why) in rows {
        s.push_str(&format!("| `{k}` | {c} | {why} |\n"));
    }
    s
}

/// Every sentence a person reads about a team file, from one place.
pub mod say {
    use super::{MAX_ITEMS, VERSION};

    pub const LEFT_OUT: &str =
        "Memory, chats, runs, keys, sign-ins, devices, people and access stay out of a team file.";
    pub const PAUSED: &str = "Routines arrive paused until you switch each one on.";
    pub const TOO_BIG: &str = "This file is larger than a team file can be (1 MiB).";
    pub const NOT_A_TEAM: &str = "This is not a team file Nova can read.";
    pub const TOO_DEEP: &str = "This file is nested deeper than a team file can be.";
    pub const SWITCHED_ON: &str =
        "A routine in this file is switched on, and a team file's routines must be paused.";
    pub const SAME_NAME: &str = "Two Pilots in this file have the same name.";
    pub const CHANGED: &str =
        "Your Pilots or channels changed while this was open, so open the file again.";
    pub const NOTHING: &str = "This profile has no Pilots to export.";
    /// The profile's store could not be read or written; the database's own words never reach the person.
    pub const UNREACHABLE: &str =
        "Nova could not reach your Pilots just now, so nothing was written.";
    pub const UNKNOWN: &str = "This team file has a field Nova does not know.";
    pub const NO_PILOTS: &str = "This team file has no Pilots.";
    pub const NO_NAME: &str = "This team file has no name.";
    pub const NAMELESS_CHANNEL: &str = "A channel in this file has no name.";
    pub const TEAM_TOO_BIG: &str = "This team is larger than a team file can be (1 MiB).";

    pub fn newer(v: u32) -> String {
        format!("This team file is format {v} and this Nova reads up to format {VERSION}, so update Nova to import it.")
    }
    pub fn unknown(field: &str) -> String {
        format!("This team file has a field Nova does not know: {field}.")
    }
    pub fn runnable(field: &str) -> String {
        format!("This team file asks a Pilot to run a command or reach a server ({field}), and Nova does not import that.")
    }
    pub fn twice(field: &str) -> String {
        format!("This team file gives {field} twice.")
    }
    pub fn missing(field: &str) -> String {
        format!("This team file has no {field}.")
    }
    pub fn too_many(what: &str) -> String {
        format!("This team file has more than {MAX_ITEMS} {what}.")
    }
    pub fn key(label: &str) -> String {
        format!("There is something shaped like a key in {label}.")
    }
    pub fn home(label: &str) -> String {
        format!("There is a home folder in {label}, and a home folder holds a person's name.")
    }
    pub fn hidden(label: &str) -> String {
        format!("There is an invisible or direction-changing character in {label}.")
    }
    pub fn long(label: &str, max: usize) -> String {
        format!("Keep {label} to {max} characters.")
    }
    pub fn count(label: &str, max: usize) -> String {
        format!("Keep {label} to {max}.")
    }
    pub fn empty_channel(channel: &str) -> String {
        format!("The {channel} channel in this file has no Pilots.")
    }
    pub fn stranger(channel: &str) -> String {
        format!("The {channel} channel names a Pilot this file does not have.")
    }
    pub fn refused(name: &str, why: &str) -> String {
        format!("{name} cannot come in: {}", lower_first(why))
    }
    pub fn defaulted(names: &[String]) -> String {
        format!(
            "{} {} on a default model, as this computer cannot run the one the file names.",
            join(names),
            if names.len() == 1 { "runs" } else { "run" }
        )
    }
    pub fn dropped(n: usize) -> String {
        match n {
            1 => "1 tool or skill this profile does not have is left out.".into(),
            n => format!("{n} tools or skills this profile does not have are left out."),
        }
    }

    fn lower_first(s: &str) -> String {
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    }

    fn join(names: &[String]) -> String {
        match names {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }
}

/// The deepest a team file nests: file, pilots, a Pilot, its routine, its time, its days.
const MAX_DEPTH: usize = 6;

/// How deep `text`'s objects and arrays nest, outside strings: read before any parse, so no parser walks a file built to
/// be deep.
fn depth(text: &str) -> usize {
    let (mut now, mut most, mut in_str, mut escaped) = (0usize, 0usize, false, false);
    for b in text.bytes() {
        match (in_str, escaped, b) {
            (true, true, _) => escaped = false,
            (true, false, b'\\') => escaped = true,
            (true, false, b'"') => in_str = false,
            (true, false, _) => {}
            (false, _, b'"') => in_str = true,
            (false, _, b'[' | b'{') => {
                now += 1;
                most = most.max(now);
            }
            (false, _, b']' | b'}') => now = now.saturating_sub(1),
            _ => {}
        }
    }
    most
}

/// Keys a stranger's file may use to make a Pilot run something or reach somewhere: refused with their own sentence.
const RUNNABLE: [&str; 10] = [
    "command",
    "args",
    "url",
    "server",
    "mcp",
    "mcp_servers",
    "env",
    "endpoint",
    "script",
    "exec",
];

/// Read a team file's text, or the one sentence that says why not. Nothing is written.
pub fn read(text: &str) -> Result<TeamFile, String> {
    if text.len() > MAX_BYTES {
        return Err(say::TOO_BIG.into());
    }
    if depth(text) > MAX_DEPTH {
        return Err(say::TOO_DEEP.into());
    }
    #[derive(Deserialize)]
    struct Probe {
        nova_team: Option<u32>,
    }
    // The version first, without the typed fields, so a newer file is told so before any field it adds is refused.
    let probe: Probe = serde_json::from_str(text).map_err(|e| parse_error(&e))?;
    match probe.nova_team {
        None => return Err(say::NOT_A_TEAM.into()),
        Some(v) if v > VERSION => return Err(say::newer(v)),
        Some(VERSION) => {}
        Some(_) => return Err(say::NOT_A_TEAM.into()),
    }
    let file: TeamFile = serde_json::from_str(text).map_err(|e| parse_error(&e))?;
    check(&file, None)?;
    Ok(file)
}

fn parse_error(e: &serde_json::Error) -> String {
    let m = e.to_string();
    let quoted = m.split('`').nth(1).unwrap_or_default();
    // A key comes from the file: it is named only when it is a plain short word with no key shape in it.
    let plain = (!quoted.is_empty()
        && quoted.len() <= 32
        && quoted
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && crate::proof::scan_secrets(quoted).count == 0)
        .then_some(quoted);
    if m.starts_with("unknown field") {
        let lower = quoted.to_lowercase();
        match (RUNNABLE.iter().find(|r| **r == lower), plain) {
            (Some(r), _) => say::runnable(r),
            (None, Some(f)) => say::unknown(f),
            (None, None) => say::UNKNOWN.into(),
        }
    } else if let (true, Some(f)) = (m.starts_with("duplicate field"), plain) {
        say::twice(f)
    } else if let (true, Some(f)) = (m.starts_with("missing field"), plain) {
        say::missing(f)
    } else {
        say::NOT_A_TEAM.into()
    }
}

/// A text field of the file: what to call it in a sentence, its value, its longest, and whether it may hold lines.
struct Text<'a> {
    label: String,
    value: &'a str,
    max: usize,
    lines: bool,
}

fn text(label: impl Into<String>, value: &str, max: usize, lines: bool) -> Text<'_> {
    Text {
        label: label.into(),
        value,
        max,
        lines,
    }
}

/// Every text field of the file in the order it is checked: the names first (so a later sentence may name an item by
/// a name already found clean), then each item's other fields. Destructured whole: a new field must be listed.
fn texts(f: &TeamFile) -> Vec<Text<'_>> {
    let TeamFile {
        nova_team: _,
        name,
        pilots,
        channels,
    } = f;
    let mut v = vec![text("the team's name", name, 80, false)];
    v.extend(
        pilots
            .iter()
            .map(|p| text("a Pilot's name", &p.name, NAME_MAX, false)),
    );
    v.extend(
        channels
            .iter()
            .map(|c| text("a channel's name", &c.name, CHANNEL_MAX, false)),
    );
    for p in pilots {
        let FilePilot {
            name,
            role,
            job,
            instructions,
            done_when,
            rules,
            routing,
            voice,
            agent,
            model,
            effort,
            color,
            head: _,
            skills,
            tools,
            routine,
        } = p;
        let of = |what: &str| format!("{name}'s {what}");
        v.push(text(of("role"), role, crate::teammates::ROLE_MAX, true));
        v.push(text(of("job"), job, 600, true));
        v.extend(instructions.as_deref().map(|s| {
            text(
                of("instructions"),
                s,
                crate::pilots::MAX_INSTRUCTIONS_CHARS,
                true,
            )
        }));
        v.extend(
            done_when
                .as_deref()
                .map(|s| text(format!("what done means for {name}"), s, 280, true)),
        );
        v.extend(rules.iter().map(|s| text(of("rules"), s, 200, false)));
        v.extend(
            routing
                .as_deref()
                .map(|s| text(of("routing"), s, 280, false)),
        );
        if let Some(FileVoice {
            reply_words: _,
            cite: _,
            asks,
            tone,
        }) = voice
        {
            v.extend(asks.as_deref().map(|s| text(of("voice"), s, 24, false)));
            v.extend(tone.iter().map(|s| text(of("voice"), s, 24, false)));
        }
        v.push(text(of("agent"), agent, 32, false));
        v.extend(model.as_deref().map(|s| text(of("model"), s, 64, false)));
        v.extend(effort.as_deref().map(|s| text(of("effort"), s, 16, false)));
        v.push(text(of("colour"), color, 7, false));
        v.extend(skills.iter().map(|s| text(of("skills"), s, 64, false)));
        v.extend(
            tools
                .iter()
                .flatten()
                .map(|s| text(of("tools"), s, 128, false)),
        );
        if let Some(FileRoutine {
            prompt,
            every_minutes: _,
            on: _,
            at,
            paused: _,
        }) = routine
        {
            v.push(text(of("routine"), prompt, 4000, true));
            if let Some(FileAt { time, weekdays: _ }) = at {
                v.push(text(of("routine's time"), time, 5, false));
            }
        }
    }
    for c in channels {
        let label = format!("the {} channel's Pilots", c.name);
        v.extend(
            c.pilots
                .iter()
                .map(|p| text(label.clone(), p, NAME_MAX, false)),
        );
    }
    v
}

/// Whether `c` hides what a text says or how it reads: a control character (a line break or tab only where the field
/// holds lines), a direction override or isolate, or an invisible character. A zero-width joiner is fine between two
/// emoji, where it builds one picture.
fn hidden(s: &str, lines: bool) -> bool {
    let cs: Vec<char> = s.chars().collect();
    let emoji = |c: Option<&char>| {
        c.is_some_and(|c| {
            *c as u32 >= 0x1F000 || ('\u{2600}'..='\u{27BF}').contains(c) || *c == '\u{FE0F}'
        })
    };
    cs.iter().enumerate().any(|(i, c)| match c {
        '\n' | '\t' => !lines,
        '\r' => !(lines && cs.get(i + 1) == Some(&'\n')),
        '\u{200D}' => !(i > 0 && emoji(cs.get(i - 1)) && emoji(cs.get(i + 1))),
        '\u{061C}' | '\u{00AD}' | '\u{180E}' | '\u{200B}' | '\u{200C}' | '\u{200E}'
        | '\u{200F}' | '\u{FEFF}' => true,
        '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' => true,
        c => c.is_control(),
    })
}

/// Whether `s` holds a home folder: the exporting profile's own `home`, or the shape of one (`/Users/<x>/`, `/home/<x>/`,
/// `<drive>:\Users\<x>\`, either separator) where a path starts. `/review`, a web address and `~/notes` are not one.
fn holds_home(s: &str, home: Option<&Path>) -> bool {
    let flat = s.replace('\\', "/").to_lowercase();
    let own = home
        .map(|h| h.to_string_lossy().replace('\\', "/").to_lowercase())
        .map(|h| h.trim_end_matches('/').to_string())
        .filter(|h| h.len() > 1);
    if own.is_some_and(|h| flat.contains(&h)) {
        return true;
    }
    let b = flat.as_bytes();
    ["/users/", "/home/"].iter().any(|root| {
        flat.match_indices(root).any(|(at, _)| {
            let start = match at {
                0 => true,
                _ => matches!(
                    b[at - 1],
                    b' ' | b'\n'
                        | b'\t'
                        | b'"'
                        | b'\''
                        | b'`'
                        | b'('
                        | b'['
                        | b'='
                        | b','
                        | b'<'
                        | b'{'
                        | b':'
                        | b'/'
                ),
            };
            let rest = &flat[at + root.len()..];
            let user = rest
                .split(['/', ' ', '\n', '\t', '"', '\'', '`', ')'])
                .next()
                .unwrap_or_default();
            start && !user.is_empty()
        })
    })
}

/// The checks every text field passes, on export (`home`: the exporting profile's home folder) and on import, and the
/// counts. One sentence for the first thing wrong.
fn check(f: &TeamFile, home: Option<&Path>) -> Result<(), String> {
    if f.pilots.len() > MAX_ITEMS {
        return Err(say::too_many("Pilots"));
    }
    if f.channels.len() > MAX_ITEMS {
        return Err(say::too_many("channels"));
    }
    if f.channels.iter().any(|c| c.pilots.len() > MAX_ITEMS) {
        return Err(say::too_many("Pilots in one channel"));
    }
    for t in texts(f) {
        if hidden(t.value, t.lines) {
            return Err(say::hidden(&t.label));
        }
        if crate::proof::scan_secrets(t.value).count > 0 {
            return Err(say::key(&t.label));
        }
        if holds_home(t.value, home) {
            return Err(say::home(&t.label));
        }
        if t.value.chars().count() > t.max {
            return Err(say::long(&t.label, t.max));
        }
    }
    for p in &f.pilots {
        let of = |what: &str| format!("{}'s {what}", p.name);
        if p.rules.len() > 10 {
            return Err(say::count(&of("rules"), 10));
        }
        if p.skills.len() > 32 {
            return Err(say::count(&of("skills"), 32));
        }
        if p.tools.as_ref().is_some_and(|t| t.len() > MAX_ITEMS) {
            return Err(say::count(&of("tools"), MAX_ITEMS));
        }
        if p.voice.as_ref().is_some_and(|v| v.tone.len() > 4) {
            return Err(say::count(&of("voice"), 4));
        }
        if let Some(r) = &p.routine {
            if !r.paused {
                return Err(say::SWITCHED_ON.into());
            }
            if r.at.as_ref().is_some_and(|a| a.weekdays.len() > 7) {
                return Err(say::count(&of("routine's days"), 7));
            }
        }
    }
    if f.name.trim().is_empty() {
        return Err(say::NO_NAME.into());
    }
    if f.pilots.is_empty() {
        return Err(say::NO_PILOTS.into());
    }
    if f.channels.iter().any(|c| c.name.trim().is_empty()) {
        return Err(say::NAMELESS_CHANNEL.into());
    }
    if let Some(c) = f.channels.iter().find(|c| c.pilots.is_empty()) {
        return Err(say::empty_channel(&c.name));
    }
    let names: BTreeSet<&str> = f.pilots.iter().map(|p| p.name.as_str()).collect();
    if names.len() != f.pilots.len() {
        return Err(say::SAME_NAME.into());
    }
    if let Some(c) = f
        .channels
        .iter()
        .find(|c| c.pilots.iter().any(|p| !names.contains(p.as_str())))
    {
        return Err(say::stranger(&c.name));
    }
    Ok(())
}

/// A store error, said for a person: the database's own words never reach the sheet.
fn unreachable(_: impl std::fmt::Display) -> String {
    say::UNREACHABLE.into()
}

/// A stored Pilot as the file carries it ([`FIELDS`]). Destructured whole, so a field added to [`Teammate`] or
/// [`crate::pilots::Pilot`] does not build until it is placed here and in [`FIELDS`].
pub fn file_pilot(t: &Teammate) -> FilePilot {
    let Teammate {
        id: _,
        name,
        role,
        job,
        color,
        head,
        agent,
        model,
        effort,
        routing,
        routine,
        routines: _,
        device: _,
        approval: _,
        tools,
        created_at: _,
        pilot_uid: _,
        pilot,
        extra: _,
    } = t;
    let crate::pilots::Pilot {
        mark: _,
        permission: _,
        ask_before: _,
        sandbox: _,
        spend_cap_month_usd: _,
        skills,
        paused: _,
        voice,
        instructions,
        done_when,
        rules,
        memory: _,
        review: _,
    } = pilot;
    FilePilot {
        name: name.clone(),
        role: role.clone(),
        job: job.clone(),
        instructions: instructions.clone(),
        done_when: done_when.clone(),
        rules: rules.clone(),
        routing: routing.clone(),
        voice: voice.as_ref().map(|v| {
            let Voice {
                reply_words,
                cite,
                asks,
                tone,
            } = v.clone();
            FileVoice {
                reply_words,
                cite,
                asks,
                tone,
            }
        }),
        agent: agent.clone(),
        model: model.clone(),
        effort: effort.clone(),
        color: color.clone(),
        head: *head,
        skills: skills.clone(),
        tools: tools.clone(),
        routine: routine.as_ref().and_then(file_routine),
    }
}

/// A routine as the file carries it: what and when, paused. One that wakes on nothing this build knows is left out.
fn file_routine(r: &Routine) -> Option<FileRoutine> {
    let Routine {
        every_minutes,
        on,
        prompt,
        enabled: _,
        project: _,
        at,
        since: _,
        // Not in the file's schema: a routine brought in starts paused, and only looks until the person says otherwise.
        name: _,
        access: _,
        missed: _,
        rev: _,
        notice: _,
    } = r;
    let on = match on.as_deref() {
        None => None,
        Some(w) => Some(Wake::ALL.into_iter().find(|k| k.word() == w)?),
    };
    Some(FileRoutine {
        prompt: prompt.clone(),
        every_minutes: *every_minutes,
        on,
        at: at.as_ref().map(|a| {
            let At {
                time,
                weekdays,
                since: _,
                tz: _,
            } = a;
            FileAt {
                time: time.clone(),
                weekdays: weekdays.clone(),
            }
        }),
        paused: true,
    })
}

/// A Pilot's name made free: its first word (its "@" handle and id) takes `-2`, `-3`.. until no taken handle has it,
/// cut so the whole name fits [`NAME_MAX`].
fn free_pilot_name(name: &str, taken: &BTreeSet<String>) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.as_str();
    if !taken.contains(&handle_of(name)) {
        return name.to_string();
    }
    let (first, rest) = name.split_once(' ').map_or((name, ""), |(f, r)| (f, r));
    let rest = if rest.is_empty() {
        String::new()
    } else {
        format!(" {rest}")
    };
    (2..)
        .map(|n| {
            let tail = format!("-{n}");
            let room = NAME_MAX
                .saturating_sub(tail.len() + rest.chars().count())
                .max(1);
            let first: String = first.chars().take(room).collect();
            let full: String = format!("{first}{tail}{rest}")
                .chars()
                .take(NAME_MAX)
                .collect();
            full
        })
        .find(|n| !taken.contains(&handle_of(n)))
        .expect("the counter always reaches a free handle")
}

/// The longest a channel's name may be in a file.
const CHANNEL_MAX: usize = 80;

/// A channel's name made free: `Name (2)`, `Name (3)`.., cut so it stays within [`CHANNEL_MAX`].
fn free_channel_name(name: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| {
            let tail = format!(" ({n})");
            let base: String = name.chars().take(CHANNEL_MAX - tail.len()).collect();
            format!("{}{tail}", base.trim_end())
        })
        .find(|n| !taken.contains(n))
        .expect("the counter always reaches a free name")
}

/// What an import will do, shown before the yes: each Pilot and channel with the name it gets, which Pilots run on the
/// default model, and how many tools or skills are left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub file: TeamFile,
    pub pilots: Vec<Teammate>,
    pub channels: Vec<(String, Vec<String>)>,
    /// The names (as they will be) of Pilots that run on the default agent or model.
    pub defaulted: Vec<String>,
    /// Each tool or skill left out, with the name (as it will be) of the Pilot it was for.
    pub dropped: Vec<(String, String)>,
}

impl Plan {
    /// The sentences the sheet shows under the items, in order.
    pub fn notes(&self) -> Vec<String> {
        let mut v = vec![say::LEFT_OUT.to_string()];
        if !self.dropped.is_empty() {
            v.push(say::dropped(self.dropped.len()));
        }
        if self.file.pilots.iter().any(|p| p.routine.is_some()) {
            v.push(say::PAUSED.into());
        }
        if !self.defaulted.is_empty() {
            v.push(say::defaulted(&self.defaulted));
        }
        v
    }

    /// The plan without the times it was made at, to tell whether what would be written changed.
    fn shown(&self) -> Plan {
        let mut p = self.clone();
        for t in &mut p.pilots {
            t.created_at = 0;
            t.pilot_uid = None;
            if let Some(r) = &mut t.routine {
                r.since = None;
                r.rev = None;
                if let Some(a) = &mut r.at {
                    a.since = None;
                }
            }
        }
        p
    }
}

/// What an import made: the new Pilots' ids and the new channels' thread ids.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Imported {
    pub pilots: Vec<String>,
    pub channels: Vec<i64>,
}

/// Whether this profile has the tool: an agent's own tool always; a connector's (`mcp__<server>__<tool>`) only with
/// that connector, or the harness's own server.
fn has_tool(tool: &str, servers: &BTreeSet<String>) -> bool {
    match tool.strip_prefix("mcp__") {
        None => true,
        Some(rest) => {
            let server = rest.split("__").next().unwrap_or_default();
            server == "seq" || servers.contains(server)
        }
    }
}

impl Store {
    /// The channels: top-level threads of kind `project` that are not archived, by thread id.
    fn team_channels(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut st = self.conn.prepare(
            "SELECT id, title FROM threads WHERE kind='project' AND parent_id IS NULL AND archived=0 ORDER BY id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    /// The team file of this profile, named `name`: every Pilot of its own (not a linked computer's), the channels one of
    /// them is in, and their routines, paused. `home` is this profile's home folder, which no field may hold. Sorted by
    /// name, so the same team writes the same bytes.
    pub fn team_export(&self, name: &str, home: Option<&Path>) -> Result<String, String> {
        let mates: Vec<Teammate> = self
            .teammates()
            .map_err(unreachable)?
            .into_iter()
            .filter(|t| t.device.is_none())
            .collect();
        if mates.is_empty() {
            return Err(say::NOTHING.into());
        }
        let mut sorted: Vec<&Teammate> = mates.iter().collect();
        crate::sort::by_key(&mut sorted, |t| (t.name.clone(), t.id.clone()));
        let mut taken = BTreeSet::new();
        let mut file_name: HashMap<&str, String> = HashMap::new();
        let mut pilots = vec![];
        for t in sorted {
            let mut p = file_pilot(t);
            p.name = free_pilot_name(&p.name, &taken);
            taken.insert(handle_of(&p.name));
            file_name.insert(t.id.as_str(), p.name.clone());
            pilots.push(p);
        }
        let mut channels = vec![];
        for (id, title) in self.team_channels().map_err(unreachable)? {
            let members = self.chat_members(&chat_id_of(id)).map_err(unreachable)?;
            let mut in_it: Vec<String> = members
                .iter()
                .filter_map(|m| member_teammate(&m.id))
                .filter_map(|id| file_name.get(id).cloned())
                .collect();
            in_it.sort();
            in_it.dedup();
            if !in_it.is_empty() {
                channels.push(FileChannel {
                    name: title,
                    pilots: in_it,
                });
            }
        }
        crate::sort::by_key(&mut channels, |c| (c.name.clone(), c.pilots.clone()));
        // Names made unique in the file as import would make them, so the file reads back the same.
        let mut titles = BTreeSet::new();
        for c in &mut channels {
            c.name = free_channel_name(&c.name, &titles);
            titles.insert(c.name.clone());
        }
        crate::sort::by_key(&mut channels, |c| (c.name.clone(), c.pilots.clone()));
        let file = TeamFile {
            nova_team: VERSION,
            name: name.trim().to_string(),
            pilots,
            channels,
        };
        check(&file, home)?;
        let mut text = serde_json::to_string_pretty(&file).map_err(unreachable)?;
        text.push('\n');
        if text.len() > MAX_BYTES {
            return Err(say::TEAM_TOO_BIG.into());
        }
        Ok(text)
    }

    /// What importing `file` would do here, writing nothing: names made free against this profile's Pilots and channels,
    /// each Pilot checked as New Pilot checks one, an agent this computer cannot run swapped for the profile's default
    /// and a model it cannot run for its agent's default, tools and skills it does not have left out, and routines paused. `home` finds the person's skills.
    pub fn team_plan(&self, file: &TeamFile, home: Option<&Path>) -> Result<Plan, String> {
        check(file, None)?;
        let others = self.teammates().map_err(unreachable)?;
        let mut taken: BTreeSet<String> = others
            .iter()
            .flat_map(|t| [t.id.clone(), handle_of(&t.name)])
            .collect();
        taken.extend(crate::teammates::TAKEN.map(String::from));
        let def = self.pilot_defaults().map_err(unreachable)?;
        let servers: BTreeSet<String> = self
            .connectors()
            .map_err(unreachable)?
            .into_iter()
            .map(|c| c.server)
            .collect();
        let skills_here: BTreeSet<String> = crate::skills::list_with_builtins(None, home)
            .into_iter()
            .flat_map(|s| [s.name, s.dir])
            .collect();
        let reg = crate::providers::registry();
        let mut plan = Plan {
            file: file.clone(),
            pilots: vec![],
            channels: vec![],
            defaulted: vec![],
            dropped: vec![],
        };
        let mut new_name: HashMap<&str, String> = HashMap::new();
        let mut placed: Vec<Teammate> = others.clone();
        for p in &file.pilots {
            let name = free_pilot_name(&p.name, &taken);
            let agent_runs = reg.provider(&p.agent).is_some();
            let runs = agent_runs
                && crate::providers::delegate_args_in_registry(
                    reg,
                    &p.agent,
                    p.model.as_deref(),
                    p.effort.as_deref(),
                    true,
                )
                .is_ok();
            let (agent, model, effort) = if runs {
                (p.agent.clone(), p.model.clone(), p.effort.clone())
            } else if agent_runs {
                plan.defaulted.push(name.clone());
                (p.agent.clone(), None, None)
            } else {
                plan.defaulted.push(name.clone());
                let agent = def
                    .agent
                    .clone()
                    .filter(|a| reg.provider(a).is_some())
                    .unwrap_or_else(|| "claude".into());
                let model = def
                    .model
                    .clone()
                    .filter(|_| def.agent.as_deref() == Some(agent.as_str()));
                (agent, model, None)
            };
            let d = Draft {
                name: name.clone(),
                role: p.role.clone(),
                color: p.color.clone(),
                head: p.head,
                agent,
                model,
                effort,
                routing: p.routing.clone(),
                tools: None,
            };
            let mut t = crate::teammates::validate(&d, None, &placed)
                .map_err(|e| say::refused(&p.name, &e))?;
            t.job = p.job.clone();
            if let Some(tools) = &p.tools {
                let kept: Vec<String> = tools
                    .iter()
                    .filter(|x| has_tool(x, &servers))
                    .cloned()
                    .collect();
                plan.dropped.extend(
                    tools
                        .iter()
                        .filter(|x| !has_tool(x, &servers))
                        .map(|x| (name.clone(), x.clone())),
                );
                // An emptied list stays a list: no tool, never "no limit".
                t.tools = Some(if kept.is_empty() {
                    vec![crate::approval::NO_TOOL.to_string()]
                } else {
                    kept
                });
            }
            let skills: Vec<String> = p
                .skills
                .iter()
                .filter(|s| skills_here.contains(*s))
                .cloned()
                .collect();
            plan.dropped.extend(
                p.skills
                    .iter()
                    .filter(|s| !skills_here.contains(*s))
                    .map(|s| (name.clone(), s.clone())),
            );
            t.pilot = crate::pilots::Pilot {
                skills,
                voice: p.voice.clone().map(|v| Voice {
                    reply_words: v.reply_words,
                    cite: v.cite,
                    asks: v.asks,
                    tone: v.tone,
                }),
                instructions: p.instructions.clone(),
                done_when: p.done_when.clone(),
                rules: p.rules.clone(),
                ..Default::default()
            };
            crate::pilots::check(&t.pilot).map_err(|e| say::refused(&p.name, &e.message))?;
            if let Some(r) = &p.routine {
                let routine = Routine {
                    every_minutes: r.every_minutes,
                    on: r.on.map(|w| w.word().to_string()),
                    prompt: r.prompt.clone(),
                    enabled: false,
                    project: None,
                    at: r.at.as_ref().map(|a| At {
                        time: a.time.clone(),
                        weekdays: a.weekdays.clone(),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                t.routine = Some(
                    crate::teammates::check_routine_at(None, &routine, now())
                        .map_err(|e| say::refused(&p.name, &e))?,
                );
            }
            taken.insert(t.id.clone());
            taken.insert(handle_of(&t.name));
            new_name.insert(p.name.as_str(), t.id.clone());
            placed.push(t.clone());
            plan.pilots.push(t);
        }
        let mut titles: BTreeSet<String> = self
            .team_channels()
            .map_err(unreachable)?
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        for c in &file.channels {
            let name = free_channel_name(&c.name, &titles);
            titles.insert(name.clone());
            let ids = c
                .pilots
                .iter()
                .filter_map(|p| new_name.get(p.as_str()).cloned())
                .collect();
            plan.channels.push((name, ids));
        }
        Ok(plan)
    }

    /// Import a plan the person confirmed, in one transaction: all of it or none of it. The plan is made again inside
    /// the transaction; if this profile changed since it was shown, nothing is written. Nothing already here is
    /// replaced. Imported Pilots carry no access of their own, so the profile's choice applies to them.
    pub fn team_import(
        &self,
        plan: &Plan,
        home: Option<&Path>,
        person: &str,
    ) -> Result<Imported, String> {
        self.team_import_with(plan, home, person, &mut |_| Ok(()))
    }

    /// [`Store::team_import`] with `between` called before each write (a test stops the import there).
    pub(crate) fn team_import_with(
        &self,
        plan: &Plan,
        home: Option<&Path>,
        person: &str,
        between: &mut dyn FnMut(usize) -> Result<(), String>,
    ) -> Result<Imported, String> {
        let err = unreachable;
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let now_plan = self.team_plan(&plan.file, home)?;
        if now_plan.shown() != plan.shown() {
            return Err(say::CHANGED.into());
        }
        let mut step = 0;
        let mut out = Imported {
            pilots: vec![],
            channels: vec![],
        };
        for t in &now_plan.pilots {
            between(step)?;
            step += 1;
            self.put_teammate(t).map_err(err)?;
            out.pilots.push(t.id.clone());
        }
        for (title, members) in &now_plan.channels {
            between(step)?;
            step += 1;
            let agent = members
                .first()
                .and_then(|id| now_plan.pilots.iter().find(|t| &t.id == id))
                .map_or("claude", |t| t.agent.as_str());
            let id = self
                .create_thread_as(title, agent, None, "project", None)
                .map_err(err)?;
            let chat = self.ensure_thread_chat(id).map_err(unreachable)?;
            self.add_chat_member(&chat, &crate::group::ChatMember::person("me", person))
                .map_err(err)?;
            for m in members {
                self.add_thread_teammate(id, m, "me").map_err(unreachable)?;
            }
            out.channels.push(id);
        }
        between(step)?;
        tx.commit().map_err(err)?;
        self.changed(crate::changes::Change::Pilots);
        self.changed(crate::changes::Change::Threads);
        Ok(out)
    }
}

#[cfg(test)]
#[path = "teamfile_tests.rs"]
mod tests;
