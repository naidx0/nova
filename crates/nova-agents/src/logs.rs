//! What a program wrote down of its own sessions: which model said something, when, and how many tokens that took. Only
//! numbers are taken out of there. Where its maker keeps a sign-in is another file, and nobody reads that.

use nova_model::{
    Ms,
    health::{Tokens, Untold},
    of_account,
};
use serde::{Deserialize, Serialize, de::IgnoredAny};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Where the logs of one sign-in lie, and what they are.
pub struct Logs {
    pub folders: Vec<PathBuf>,
    pub are: Are,
    /// After so many days its program deletes them, where the person did not choose another time.
    pub keeps: Option<u32>,
    /// Files in which another program kept the count of what was deleted, for `counts`.
    pub counted: Vec<PathBuf>,
}

/// Where a program keeps its sessions, below the home of the person, when it cannot be asked and others start it with a home
/// of their own. A star is any one folder. Beside such a folder may lie a sign-in, so nothing but the folder itself is looked
/// into.
const PLACES: [(&str, &str); 4] = [
    // Antigravity itself: in a terminal, its window, and its editor.
    ("antigravity", ".gemini/antigravity-cli/conversations"),
    ("antigravity", ".gemini/antigravity/conversations"),
    ("antigravity", ".gemini/antigravity-ide/conversations"),
    // T3 Code, a profile for each of its sign-ins.
    ("antigravity", ".t3/userdata/providers/antigravity/*/antigravity-acp/conversations"),
];

pub(crate) fn places(agent: &str, home: &Path) -> Vec<PathBuf> {
    let mut all = vec![];
    for (_, place) in PLACES.iter().filter(|(of, _)| *of == agent) {
        let Some((before, after)) = place.split_once("/*/") else {
            all.push(home.join(place));
            continue;
        };
        let any = fs::read_dir(home.join(before)).into_iter().flatten().flatten();
        all.extend(any.filter(|it| it.file_type().is_ok_and(|it| it.is_dir())).map(|it| it.path().join(after)));
    }
    all
}

/// The two files of Grok that are read, and no other that lies there.
pub const GROK: [&str; 2] = ["updates.jsonl", "usage.json"];

/// Of one line it says what stands in it, each answer with the talk as it is then.
pub type Reads = fn(&mut Talk, &[u8], &mut dyn FnMut(&Talk, Said));

pub enum Are {
    /// Files of JSON lines, which only grow. With a name: only those that are called so.
    Lines(Option<&'static str>, Reads),
    /// The lines of Grok, and since 2.0.15 a file of counts for each session.
    Grok,
    /// A database for each conversation, read by `Conversation`.
    Conversations,
    /// One database for all sessions, where each word is a row that comes after the others.
    Rows(Rows),
}

#[derive(Clone, Copy)]
pub struct Rows {
    pub file: &'static str,
    /// Asks for the number of the last row, and for the number, the session and the words of each one after a number.
    pub asks: [&'static str; 2],
    pub reads: Reads,
}

pub(crate) const DEVIN: Rows = Rows {
    file: "sessions.db",
    asks: [
        "SELECT max(row_id) FROM message_nodes",
        "SELECT row_id, session_id, chat_message FROM message_nodes WHERE row_id > ? ORDER BY row_id",
    ],
    reads: devin,
};

/// What the lines before say about those that come: of which session a file is, and which model is at work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Talk {
    pub session: String,
    pub model: String,
    /// Nova itself began it.
    pub nova: bool,
    /// It was begun as Nova begins one, and as every other program does that uses this one.
    pub maybe: bool,
    pub memo: Memo,
}

/// What the lines of Codex say about those that come.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memo {
    /// How fast it is asked to answer, which costs more: 1, or 2 for the fastest.
    speed: u8,
    /// Each request of this turn is told by itself, so the counts that follow say nothing new.
    told: bool,
    /// The last count of all.
    total: [u64; 3],
    /// It goes on from another session and still repeats that one, until then without a pause.
    copies: Option<Ms>,
    /// The helpers of Grok that came to their end in this turn, each by its own session. With an answer: it has what they took.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub helpers: Vec<String>,
}

/// One answer of a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// The same answer has the same name wherever it stands: a session that goes on from another one repeats it.
    pub name: String,
    pub at: Ms,
    pub tokens: Tokens,
    pub speed: u8,
    /// What it cost, in millionths of a dollar, where its program says so.
    pub cost: Option<u64>,
}

pub(crate) fn millionths(dollars: Option<f64>) -> Option<u64> {
    dollars.filter(|it| it.is_finite() && *it >= 0.0).map(|it| (it * 1e6).round() as u64)
}

/// As the list of prices calls a model of this agent.
pub fn priced_as<'a>(agent: &str, model: &'a str) -> Cow<'a, str> {
    match of_account(agent).0 {
        "antigravity" => crate::conversation::priced_as(model).into(),
        "devin" => devins(model),
        _ => model.into(),
    }
}

/// It writes "gpt-6-1-sol-low" for GPT-6.1 Sol that is to think little.
fn devins(model: &str) -> Cow<'_, str> {
    const HOW: [&str; 7] = ["-minimal", "-low", "-medium", "-high", "-xhigh", "-max", "-none"];
    let name = HOW.iter().find_map(|it| model.strip_suffix(it)).unwrap_or(model);
    let version = |it: &str| {
        let (first, rest) = it.strip_prefix("gpt-")?.split_once('-')?;
        let small = rest.split('-').next()?;
        let number = |it: &str| !it.is_empty() && it.len() < 3 && it.bytes().all(|it| it.is_ascii_digit());
        (number(first) && number(small)).then(|| format!("gpt-{first}.{rest}"))
    };
    version(name).map_or(name.into(), Cow::Owned)
}

fn at(when: &str) -> Option<Ms> {
    Some(chrono::DateTime::parse_from_rfc3339(when).ok()?.timestamp_millis())
}

fn has(line: &[u8], what: &str) -> bool {
    memchr::memmem::find(line, what.as_bytes()).is_some()
}

/// Only what is named in it is taken out of a line. All else, and the words above all, is passed over.
fn read<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Option<T> {
    serde_json::from_slice(line).ok()
}

pub(crate) const MADE_UP: &str = "<synthetic>";

/// An answer stands there once for each of its parts, and the last one has all of its tokens.
pub(crate) fn claude(talk: &mut Talk, line: &[u8], says: &mut dyn FnMut(&Talk, Said)) {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Line {
        r#type: String,
        session_id: String,
        request_id: Option<String>,
        entrypoint: Option<String>,
        #[serde(rename = "costUSD")]
        cost: Option<f64>,
        timestamp: String,
        message: Message,
    }
    #[derive(Deserialize)]
    struct Message {
        id: String,
        model: Option<String>,
        usage: Usage,
    }
    /// Of an answer, or of one of its steps.
    #[derive(Deserialize)]
    struct Usage {
        r#type: Option<String>,
        model: Option<String>,
        input_tokens: Option<u64>,
        cache_creation_input_tokens: Option<u64>,
        cache_creation: Option<Kept>,
        cache_read_input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        output_tokens_details: Option<Details>,
        speed: Option<String>,
        iterations: Option<Vec<Usage>>,
    }
    #[derive(Deserialize)]
    struct Kept {
        ephemeral_1h_input_tokens: Option<u64>,
    }
    #[derive(Deserialize)]
    struct Details {
        thinking_tokens: Option<u64>,
    }
    impl Usage {
        fn tokens(&self) -> Tokens {
            let (kept, wrote) = (self.cache_creation_input_tokens.unwrap_or(0), self.output_tokens.unwrap_or(0));
            let hour = self.cache_creation.as_ref().and_then(|it| it.ephemeral_1h_input_tokens);
            let thought = self.output_tokens_details.as_ref().and_then(|it| it.thinking_tokens);
            Tokens {
                input: self.input_tokens.unwrap_or(0),
                untold: Untold {
                    kept: self.cache_creation_input_tokens.is_none(),
                    cached: self.cache_read_input_tokens.is_none(),
                    thought: thought.is_none(),
                    wrote: false,
                },
                kept,
                hour: hour.unwrap_or(0).min(kept),
                cached: self.cache_read_input_tokens.unwrap_or(0),
                wrote,
                thought: thought.unwrap_or(0).min(wrote),
            }
        }
    }
    if !has(line, "\"output_tokens\"") {
        return;
    }
    let Some(line) = read::<Line>(line).filter(|it| it.r#type == "assistant") else { return };
    let Some(at) = at(&line.timestamp) else { return };
    talk.session = line.session_id;
    talk.maybe = line.entrypoint.is_some_and(|it| it == "sdk-cli");
    talk.model = line.message.model.unwrap_or_default();
    let name = format!("{} {}", line.message.id, line.request_id.unwrap_or_default());
    // Whom it asked for advice is another model, and not in the sum of the answer.
    let usage = line.message.usage;
    let speed = usage.speed.as_deref().is_some_and(|it| it == "fast").into();
    for (n, it) in
        usage.iterations.iter().flatten().enumerate().filter(|(_, it)| it.r#type.as_deref() == Some("advisor_message"))
    {
        let other = Talk { model: it.model.clone().unwrap_or_default(), ..talk.clone() };
        if other.model != MADE_UP {
            says(&other, Said { name: format!("{name} {n}"), at, tokens: it.tokens(), speed, cost: None });
        }
    }
    // What it says itself, such as that it was stopped, is no answer of a model.
    if talk.model != MADE_UP {
        says(talk, Said { name, at, tokens: usage.tokens(), speed, cost: millionths(line.cost) });
    }
}

/// Newer ones tell each request by itself. Older ones only count over the whole session, and say the same count twice. One that
/// goes on from another session first repeats that one at once, and what stands there has counted there.
pub(crate) fn codex(talk: &mut Talk, line: &[u8], says: &mut dyn FnMut(&Talk, Said)) {
    #[derive(Deserialize)]
    struct Line {
        timestamp: Option<String>,
        r#type: String,
        payload: Payload,
    }
    #[derive(Deserialize)]
    struct Payload {
        r#type: Option<String>,
        id: Option<String>,
        originator: Option<String>,
        forked_from_id: Option<String>,
        source: Option<Source>,
        model: Option<String>,
        info: Option<Info>,
        response_id: Option<String>,
        usage: Option<Counts>,
        thread_settings: Option<Settings>,
    }
    /// Who began it: a word, or more when it was another session.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Source {
        Session { subagent: Helper },
        Other(IgnoredAny),
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Helper {
        Of {
            #[serde(rename = "thread_spawn")]
            _by: Parent,
        },
        Other(IgnoredAny),
    }
    #[derive(Deserialize)]
    struct Parent {
        #[serde(rename = "parent_thread_id")]
        _of: String,
    }
    #[derive(Deserialize)]
    struct Settings {
        service_tier: Option<String>,
    }
    #[derive(Deserialize)]
    struct Info {
        total_token_usage: Option<Counts>,
        last_token_usage: Option<Counts>,
    }
    #[derive(Default, Deserialize)]
    struct Counts {
        #[serde(default)]
        input_tokens: u64,
        #[serde(default)]
        cached_input_tokens: u64,
        cache_write_input_tokens: Option<u64>,
        #[serde(default)]
        output_tokens: u64,
        reasoning_output_tokens: Option<u64>,
    }
    impl Counts {
        fn all(&self) -> [u64; 3] {
            [self.input_tokens.saturating_sub(self.cached_input_tokens), self.cached_input_tokens, self.output_tokens]
        }

        fn said(&self, name: String, at: Ms, speed: u8) -> Said {
            let [new, cached, wrote] = self.all();
            let kept = self.cache_write_input_tokens.unwrap_or(0).min(new);
            let thought = self.reasoning_output_tokens.unwrap_or(0).min(wrote);
            let untold = Untold {
                kept: self.cache_write_input_tokens.is_none(),
                thought: self.reasoning_output_tokens.is_none(),
                ..Untold::default()
            };
            Said {
                name,
                at,
                tokens: Tokens { input: new - kept, kept, hour: 0, cached, wrote, thought, untold },
                speed,
                cost: None,
            }
        }
    }
    // What it is stands at its beginning. A picture behind that can be megabytes.
    let begins = &line[..line.len().min(400)];
    let known = ["session_meta", "turn_context", "token_count", "token_usage_record", "thread_settings_applied"];
    if !known.into_iter().any(|it| has(begins, it)) {
        return;
    }
    let Some(Line { timestamp, r#type, payload: its }) = read(line) else { return };
    let at = timestamp.as_deref().and_then(at);
    let memo = &mut talk.memo;
    match &*r#type {
        "session_meta" => {
            let forked = its.forked_from_id.is_some()
                || matches!(its.source, Some(Source::Session { subagent: Helper::Of { .. } }));
            if talk.session.is_empty() {
                // The first one is its own. Those of the sessions that it goes on from follow.
                talk.session = its.id.unwrap_or_default();
                talk.nova = its.originator.is_some_and(|it| it == "nova");
                memo.copies = at.filter(|_| forked);
            } else if its.id.is_some_and(|it| it != talk.session) {
                memo.copies = memo.copies.or(at);
            }
        }
        "turn_context" => {
            memo.told = false;
            talk.model = its.model.unwrap_or_default();
        }
        "token_usage_record" => {
            let (Some(name), Some(usage), Some(at)) = (its.response_id, its.usage, at) else { return };
            if memo.copy(at) {
                return;
            }
            memo.told = true;
            let said = usage.said(name, at, memo.speed);
            says(&Talk { model: its.model.unwrap_or_else(|| talk.model.clone()), ..talk.clone() }, said);
        }
        "event_msg" if its.r#type.as_deref() == Some("thread_settings_applied") => {
            let tier = its.thread_settings.and_then(|it| it.service_tier);
            memo.speed = match tier.as_deref() {
                Some("priority" | "fast") => 1,
                Some("ultrafast") => 2,
                _ => 0,
            };
        }
        "event_msg" if its.r#type.as_deref() == Some("token_count") => {
            let Some(Info { total_token_usage: all, last_token_usage: Some(last) }) = its.info else { return };
            let Some(at) = at else { return };
            let total = all.as_ref().map(Counts::all);
            let again = total.is_some_and(|it| it == std::mem::replace(&mut memo.total, it));
            if memo.copy(at) || memo.told || again {
                return;
            }
            let name = format!("{:?} {:?} {} {}", total.unwrap_or_default(), last.all(), talk.model, talk.session);
            let said = last.said(name, at, memo.speed);
            says(talk, said);
        }
        _ => {}
    }
}

impl Memo {
    /// Whether this one is a repetition: there is less than a second between any two of those.
    fn copy(&mut self, now: Ms) -> bool {
        self.copies = self.copies.filter(|last| now - last < 1_000).map(|_| now);
        self.copies.is_some()
    }
}

/// What Grok says of a turn, and in it of each model.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cached_read_tokens: Option<u64>,
    cache_creation_tokens: Option<u64>,
    reasoning_tokens: Option<u64>,
    cost_usd_ticks: Option<f64>,
    model_calls: u64,
    num_turns: Option<u64>,
    model_usage: Option<BTreeMap<String, Usage>>,
}

/// Each turn stands there once with all it took, by model. When Grok works in its own program and not behind it, that has
/// what the helpers took that ended before it, and each of those has a log of its own with the same.
pub fn grok(talk: &mut Talk, line: &[u8], says: &mut dyn FnMut(&Talk, Said)) {
    #[derive(Deserialize)]
    struct Line {
        timestamp: Option<f64>,
        params: Params,
    }
    #[derive(Deserialize)]
    struct Params {
        #[serde(rename = "sessionId")]
        session: String,
        update: Update,
        #[serde(rename = "_meta")]
        meta: Option<Meta>,
    }
    #[derive(Deserialize)]
    struct Meta {
        #[serde(rename = "agentTimestampMs")]
        at: Option<f64>,
    }
    #[derive(Deserialize)]
    struct Update {
        #[serde(rename = "sessionUpdate")]
        is: String,
        prompt_id: Option<String>,
        usage: Option<Usage>,
        child_session_id: Option<String>,
    }
    if !has(line, "\"turn_completed\"") && !has(line, "\"subagent_finished\"") {
        return;
    }
    let Some(Line { timestamp, params }) = read(line) else { return };
    let Update { is, prompt_id, usage, child_session_id } = params.update;
    if is == "subagent_finished" {
        return talk.memo.helpers.extend(child_session_id);
    }
    if is != "turn_completed" {
        return;
    }
    // Of the calls all are told, and of the rounds only its own.
    if !usage.as_ref().is_some_and(|it| it.num_turns.is_some_and(|own| it.model_calls > own)) {
        talk.memo.helpers.clear();
    }
    let Some(usage) = usage else { return };
    // Older lines say it in seconds.
    let seconds = timestamp.map(|it| if it > 1e12 { it } else { it * 1e3 });
    let Some(at) = params.meta.and_then(|it| it.at).or(seconds) else { return };
    talk.session = params.session;
    // Its numbers for prompts begin anew with each start.
    let name = format!("{} {} {at}", talk.session, prompt_id.as_deref().unwrap_or_default());
    turn_of_grok(talk, (&name, at as Ms), String::new(), usage, says);
    talk.memo.helpers.clear();
}

/// Since 2.0.15 it keeps the counts of a session in a file of their own, which is written anew after each turn. What came of
/// a helper does not stand there.
pub fn grok_counts(talk: &mut Talk, file: &[u8], says: &mut dyn FnMut(&Talk, Said)) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Counts {
        session_id: String,
        turns: Vec<Turn>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Turn {
        turn_id: String,
        ended_at: String,
        primary_model_id: Option<String>,
        #[serde(flatten)]
        usage: Usage,
    }
    let Some(Counts { session_id, turns }) = read(file) else { return false };
    talk.session = session_id;
    for it in turns {
        let Some(at) = at(&it.ended_at) else { continue };
        let name = format!("{} {}", talk.session, it.turn_id);
        turn_of_grok(talk, (&name, at), it.primary_model_id.unwrap_or_default(), it.usage, says);
    }
    true
}

/// `model`: when it does not say how much was of which.
fn turn_of_grok(
    talk: &mut Talk,
    (name, at): (&str, Ms),
    model: String,
    mut usage: Usage,
    says: &mut dyn FnMut(&Talk, Said),
) {
    let mut models = usage.model_usage.take().unwrap_or_default();
    if models.is_empty() {
        models.insert(model, usage);
    }
    for (model, it) in models {
        let name = format!("{name} {model}");
        talk.model = model;
        let untold = Untold {
            kept: it.cache_creation_tokens.is_none(),
            cached: it.cached_read_tokens.is_none(),
            // It writes this one only when there is some.
            thought: false,
            wrote: false,
        };
        let (kept, cached) = (it.cache_creation_tokens.unwrap_or(0), it.cached_read_tokens.unwrap_or(0));
        let (input, wrote) = (it.input_tokens.saturating_sub(kept + cached), it.output_tokens);
        let thought = it.reasoning_tokens.unwrap_or(0).min(wrote);
        let tokens = Tokens { input, kept, hour: 0, cached, wrote, thought, untold };
        // Ten billion of them are a dollar.
        says(talk, Said { name, at, tokens, speed: 0, cost: millionths(it.cost_usd_ticks.map(|it| it / 1e10)) });
    }
}

/// Answers, and what it asks a model for by itself, such as a name for the talk.
pub(crate) fn omp(talk: &mut Talk, line: &[u8], says: &mut dyn FnMut(&Talk, Said)) {
    #[derive(Deserialize)]
    struct Line {
        r#type: String,
        id: String,
        timestamp: String,
        message: Option<Its>,
        provider: Option<String>,
        model: Option<String>,
        usage: Option<Usage>,
    }
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Its {
        provider: Option<String>,
        model: Option<String>,
        usage: Option<Usage>,
        response_id: Option<String>,
        // What it asked for itself has one of these.
        request_id: Option<IgnoredAny>,
        credential_id: Option<IgnoredAny>,
        duration: Option<IgnoredAny>,
    }
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Usage {
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write: u64,
        reasoning_tokens: Option<u64>,
        cost: Option<Cost>,
        cttl: Option<Kept>,
    }
    #[derive(Deserialize)]
    struct Cost {
        total: Option<f64>,
    }
    #[derive(Deserialize)]
    struct Kept {
        #[serde(rename = "ephemeral1h")]
        hour: Option<u64>,
    }
    if !has(line, "\"usage\"") && !has(&line[..line.len().min(400)], "\"session\"") {
        return;
    }
    let Some(line) = read::<Line>(line) else { return };
    if line.r#type == "session" {
        talk.session = line.id;
        return;
    }
    let own = Its { provider: line.provider, model: line.model, usage: line.usage, ..Its::default() };
    let its = line.message.unwrap_or(own);
    // A session of Claude Code that it went on with. Claude Code counted that itself.
    let own = its.request_id.is_some() || its.credential_id.is_some() || its.duration.is_some();
    if its.response_id.is_some() && !own && its.provider.as_deref() == Some("anthropic") {
        return;
    }
    let Its { provider, model, usage: Some(usage), .. } = its else { return };
    let Some(at) = at(&line.timestamp) else { return };
    // What a tool used says no model.
    talk.model = provider.zip(model).map(|(who, model)| format!("{who}/{model}")).unwrap_or_default();
    let name = format!("{} {} {}", line.id, line.timestamp, talk.model);
    let (kept, wrote) = (usage.cache_write, usage.output);
    let hour = usage.cttl.and_then(|it| it.hour).unwrap_or(0).min(kept);
    let thought = usage.reasoning_tokens.unwrap_or(0).min(wrote);
    let untold = Untold { thought: usage.reasoning_tokens.is_none(), ..Untold::default() };
    let tokens = Tokens { input: usage.input, kept, hour, cached: usage.cache_read, wrote, thought, untold };
    // It says 0 for a model whose price it does not know, too.
    let cost = usage.cost.and_then(|it| it.total).filter(|it| *it > 0.0);
    says(talk, Said { name, at, tokens, speed: 0, cost: millionths(cost) });
}

/// Every answer stands there twice or more, under the same name. It never says how much of it was a thought, and of most
/// models not what it put into the cache.
pub(crate) fn devin(talk: &mut Talk, row: &[u8], says: &mut dyn FnMut(&Talk, Said)) {
    #[derive(Deserialize)]
    struct Row {
        role: String,
        metadata: About,
    }
    #[derive(Deserialize)]
    struct About {
        request_id: String,
        created_at: String,
        generation_model: Option<String>,
        metrics: Counts,
    }
    #[derive(Deserialize)]
    struct Counts {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cache_read_tokens: Option<u64>,
        cache_creation_tokens: Option<u64>,
    }
    // What a tool said can be megabytes, and is not taken apart. In its words each quote has a stroke before it.
    if !has(row, "\"assistant\"") {
        return;
    }
    let Some(Row { role, metadata: its }) = read(row) else { return };
    let Some(at) = at(&its.created_at).filter(|_| role == "assistant") else { return };
    let it = its.metrics;
    talk.model = its.generation_model.unwrap_or_default();
    let tokens = Tokens {
        input: it.input_tokens.unwrap_or(0),
        kept: it.cache_creation_tokens.unwrap_or(0),
        hour: 0,
        cached: it.cache_read_tokens.unwrap_or(0),
        wrote: it.output_tokens.unwrap_or(0),
        thought: 0,
        untold: Untold {
            kept: it.cache_creation_tokens.is_none(),
            cached: it.cache_read_tokens.is_none(),
            thought: true,
            wrote: false,
        },
    };
    says(talk, Said { name: its.request_id, at, tokens, speed: 0, cost: None });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn all(of: Reads, talk: &mut Talk, line: &str) -> Vec<(String, Said)> {
        let mut all = vec![];
        of(talk, line.as_bytes(), &mut |talk, it| all.push((talk.model.clone(), it)));
        all
    }

    fn reads(of: Reads, talk: &mut Talk, line: Value) -> Option<Said> {
        all(of, talk, &line.to_string()).pop().map(|it| it.1)
    }

    #[test]
    fn only_answers_count_and_what_came_from_the_cache_does_not() {
        let when = "2026-12-27T10:00:00.500Z";
        let mut talk = Talk::default();
        let usage = json!({"input_tokens": 3, "cache_creation_input_tokens": 40, "cache_read_input_tokens": 9_000, "output_tokens": 7,
            "cache_creation": {"ephemeral_1h_input_tokens": 30}, "output_tokens_details": {"thinking_tokens": 5}, "speed": "fast"});
        let line = json!({"type": "assistant", "sessionId": "s", "requestId": "r", "timestamp": when,
            "message": {"id": "m", "model": "opus", "usage": usage, "content": []}});
        let said = reads(claude, &mut talk, line.clone()).unwrap();
        assert_eq!(
            said.tokens,
            Tokens { input: 3, kept: 40, hour: 30, cached: 9_000, wrote: 7, thought: 5, ..Tokens::default() }
        );
        assert_eq!(
            (said.tokens.fresh(), said.at, &*said.name),
            (50, 1_798_365_600_500, "m r"),
            "a thought is written once"
        );
        assert_eq!((said.speed, said.cost), (1, None));
        let mut paid = line.clone();
        (paid["costUSD"], paid["message"]["model"]) = (json!(0.25), "<synthetic>".into());
        assert_eq!(reads(claude, &mut talk, paid.clone()), None, "no model said this");
        paid["message"]["model"] = "opus".into();
        assert_eq!(reads(claude, &mut talk, paid).unwrap().cost, Some(250_000));
        assert_eq!((&*talk.session, &*talk.model, talk.maybe), ("s", "opus", false));
        for (began, maybe) in [("sdk-cli", true), ("cli", false)] {
            let mut line = line.clone();
            line["entrypoint"] = began.into();
            reads(claude, &mut talk, line);
            assert_eq!(talk.maybe, maybe, "{began}");
        }
        // A person who quotes such a line said it, and no model.
        assert_eq!(
            reads(claude, &mut talk, json!({"type": "user", "sessionId": "s", "message": {"content": line}})),
            None
        );
        assert_eq!(all(claude, &mut talk, "{\"output_tokens\" broken"), []);
        let mut asked = line.clone();
        let step = |kind: &str| json!({"type": kind, "model": "fable", "input_tokens": 5, "cache_read_input_tokens": 2, "output_tokens": 6});
        asked["message"]["usage"]["iterations"] = json!([step("message"), step("advisor_message")]);
        let both: Vec<_> =
            all(claude, &mut talk, &asked.to_string()).into_iter().map(|(of, it)| (of, it.tokens.fresh())).collect();
        assert_eq!(both, [("fable".into(), 11), ("opus".into(), 50)], "who was asked for advice counts by itself");

        let mut talk = Talk::default();
        let meta = |id: &str, by: &str| json!({"timestamp": when, "type": "session_meta", "payload": {"id": id, "originator": by}});
        assert_eq!(reads(codex, &mut talk, meta("mine", "nova")), None);
        reads(codex, &mut talk, meta("older", "codex_cli_rs"));
        assert_eq!((&*talk.session, talk.nova), ("mine", true));
        reads(codex, &mut talk, json!({"timestamp": when, "type": "turn_context", "payload": {"model": "sol"}}));
        let counts = |input, cached, output| json!({"input_tokens": input, "cached_input_tokens": cached, "cache_write_input_tokens": 10, "output_tokens": output, "reasoning_output_tokens": 2});
        // Beside the words of the older one, in the same moment, a count is one of the older one. This test once took it for
        // its own, which was wrong: its own work comes later.
        let (first, when) = (when, "2026-12-27T10:00:09.500Z");
        let line = |info: Value| json!({"timestamp": when, "type": "event_msg", "payload": {"type": "token_count", "info": info}});
        let it = line(json!({"total_token_usage": counts(900, 500, 60), "last_token_usage": counts(300, 200, 20)}));
        let mut copied = it.clone();
        copied["timestamp"] = first.into();
        assert_eq!(reads(codex, &mut talk.clone(), copied), None, "it has counted there");
        let said = reads(codex, &mut talk, it.clone()).unwrap();
        assert_eq!(
            said.tokens,
            Tokens { input: 90, kept: 10, hour: 0, cached: 200, wrote: 20, thought: 2, ..Tokens::default() }
        );
        assert_eq!((said.speed, &*talk.model), (0, "sol"));
        assert_eq!(reads(codex, &mut talk, it.clone()), None, "said twice it is one");
        let mut other = Talk { session: "other".into(), model: "sol".into(), ..Talk::default() };
        assert_ne!(reads(codex, &mut other, it).unwrap().name, said.name, "another session can take as much");
        assert_eq!(reads(codex, &mut talk, line(Value::Null)), None);
        let asks = |tier: &str| json!({"timestamp": when, "type": "event_msg", "payload": {"type": "thread_settings_applied", "thread_settings": {"service_tier": tier}}});
        for (tier, speed) in [("priority", 1), ("ultrafast", 2), ("default", 0)] {
            reads(codex, &mut talk, asks(tier));
            assert_eq!(talk.memo.speed, speed, "{tier}");
        }

        // Newer ones say each request by itself, also the last one, which no count follows.
        let ask = |id: &str, usage| json!({"timestamp": when, "type": "token_usage_record", "payload": {"response_id": id, "model": "astra", "usage": usage}});
        let alone = all(codex, &mut talk, &ask("a", counts(300, 200, 20)).to_string());
        assert_eq!(
            alone.iter().map(|(of, it)| (&**of, &*it.name, it.tokens.fresh())).collect::<Vec<_>>(),
            [("astra", "a", 120)]
        );
        let count =
            line(json!({"total_token_usage": counts(1_200, 700, 80), "last_token_usage": counts(300, 200, 20)}));
        assert_eq!(reads(codex, &mut talk, count.clone()), None, "it was told");
        reads(codex, &mut talk, json!({"timestamp": when, "type": "turn_context", "payload": {"model": "sol"}}));
        assert_eq!(reads(codex, &mut talk, count), None, "the next turn repeats the last count");

        // What goes on from another session repeats it in one go, and then works by itself.
        let (own, theirs) = (
            json!({"id": "new", "forked_from_id": "mine"}),
            json!({"id": "new", "source": {"subagent": {"thread_spawn": {"parent_thread_id": "mine"}}}}),
        );
        for (first, copied) in [(own, true), (theirs, true), (json!({"id": "new", "source": "cli"}), false)] {
            let mut talk = Talk { model: "sol".into(), ..Talk::default() };
            let mut line =
                line(json!({"total_token_usage": counts(900, 500, 60), "last_token_usage": counts(300, 200, 20)}));
            reads(codex, &mut talk, json!({"timestamp": when, "type": "session_meta", "payload": first}));
            assert_eq!(reads(codex, &mut talk, line.clone()).is_none(), copied, "{first}");
            line["timestamp"] = "2026-12-27T10:00:10.400Z".into();
            line["payload"]["info"]["total_token_usage"] = counts(1_000, 500, 60);
            assert_eq!(reads(codex, &mut talk, line.clone()).is_none(), copied, "{first}");
            line["timestamp"] = "2026-12-27T10:00:11.400Z".into();
            line["payload"]["info"]["total_token_usage"] = counts(1_100, 500, 60);
            assert!(reads(codex, &mut talk, line).is_some(), "{first}");
        }
    }

    #[test]
    fn how_much_a_model_is_to_think_does_not_change_its_price() {
        for (name, is) in [
            ("gemini-3.8-flash-extra-low", "gemini-3.8-flash"),
            ("gemini-3-flash", "gemini-3-flash-preview"),
            ("gemini-3-flash-agent", "gemini-3.5-flash"),
            ("gemini-pro-orchestrator-neon", "gemini-4-neon"),
            ("claude-opus-5-5-thinking", "claude-opus-5-5"),
            ("gemini-4-neon-h", "gemini-4-neon"),
        ] {
            assert_eq!([priced_as("antigravity", name), priced_as("codex", name)], [is, name]);
        }
    }

    #[test]
    fn a_turn_of_grok_counts_for_each_of_its_models() {
        let counts = |input, cached, output| json!({"inputTokens": input, "cachedReadTokens": cached, "outputTokens": output, "cacheCreationTokens": 7, "reasoningTokens": 3, "costUsdTicks": 40_000});
        let line = |is: &str, usage: Value| json!({"timestamp": 1_798_365_600, "params": {"sessionId": "s", "update": {"sessionUpdate": is, "prompt_id": "p", "usage": usage}}});
        let mut usage = counts(900, 600, 50);
        let said = |usage: &Value, is| {
            let mut talk = Talk::default();
            let all = all(grok, &mut talk, &line(is, usage.clone()).to_string());
            all.into_iter().map(|(of, it)| (of, it.tokens.fresh(), it.tokens.cached, it.at)).collect::<Vec<_>>()
        };
        let when = 1_798_365_600_000;
        assert_eq!(said(&usage, "turn_completed"), [(String::new(), 350, 600, when)]);
        usage["modelUsage"] = json!({"fast": counts(100, 0, 10), "big": counts(800, 600, 40)});
        assert_eq!(said(&usage, "turn_completed"), [("big".into(), 240, 600, when), ("fast".into(), 110, 0, when)]);
        assert_eq!(said(&usage, "turn_started"), []);
        let it = all(grok, &mut Talk::default(), &line("turn_completed", counts(900, 600, 50)).to_string()).remove(0).1;
        assert_eq!(
            it.tokens,
            Tokens { input: 293, kept: 7, hour: 0, cached: 600, wrote: 50, thought: 3, ..Tokens::default() }
        );
        assert_eq!(it.cost, Some(4));

        // What its helpers took is in it when more calls were made than it had rounds.
        let finished = json!({"params": {"sessionId": "s", "update": {"sessionUpdate": "subagent_finished", "child_session_id": "h"}}});
        let mut talk = Talk::default();
        for (calls, is) in [(3, vec!["h"]), (2, vec![])] {
            all(grok, &mut talk, &finished.to_string());
            let mut usage = counts(900, 600, 50);
            (usage["modelCalls"], usage["numTurns"]) = (calls.into(), 2.into());
            let mut helpers = vec![];
            let line = line("turn_completed", usage).to_string();
            grok(&mut talk, line.as_bytes(), &mut |talk, _| helpers.clone_from(&talk.memo.helpers));
            assert_eq!((helpers, &talk.memo), (is.into_iter().map(str::to_owned).collect(), &Memo::default()));
        }
    }

    /// Of each of the six: a number that its program leaves out is one that nobody told, and one that it writes is told.
    #[test]
    fn what_a_program_does_not_tell_is_untold_and_not_none() {
        let when = "2026-12-27T10:00:00.500Z";
        let claude_says = |usage: Value| json!({"type": "assistant", "sessionId": "s", "requestId": "r", "timestamp": when, "message": {"id": "m", "model": "opus", "usage": usage}});
        let codex_says = |usage: Value| json!({"timestamp": when, "type": "token_usage_record", "payload": {"response_id": "a", "model": "sol", "usage": usage}});
        let grok_says = |usage: Value| json!({"timestamp": 1_798_365_600, "params": {"sessionId": "s", "update": {"sessionUpdate": "turn_completed", "prompt_id": "p", "usage": usage}}});
        let omp_says = |usage: Value| json!({"type": "message", "id": "a", "timestamp": when, "message": {"provider": "ollama", "model": "big", "usage": usage}});
        // As text, for whose it is stands at the beginning of Devin's rows, and `json!` puts it behind what was said.
        let devin_says = |metrics: Value| {
            let about =
                json!({"request_id": "r", "created_at": when, "generation_model": "swe-2-max", "metrics": metrics});
            format!(r#"{{"message_id": "m", "role": "assistant", "content": "", "metadata": {about}}}"#)
        };
        let devin_reads = |row: &str| all(devin, &mut Talk::default(), row).pop().map(|it| it.1);
        let untold = |of: Reads, line: Value| reads(of, &mut Talk::default(), line).unwrap().tokens.untold;
        let (all, none) = (Untold { kept: true, cached: true, thought: true, wrote: false }, Untold::default());
        let thought = Untold { thought: true, ..none };

        assert_eq!(untold(claude, claude_says(json!({"input_tokens": 1, "output_tokens": 2}))), all);
        let whole = json!({"input_tokens": 1, "output_tokens": 2, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "output_tokens_details": {"thinking_tokens": 0}});
        assert_eq!(untold(claude, claude_says(whole)), none, "a 0 that is written is a 0");
        let old =
            json!({"input_tokens": 1, "cached_input_tokens": 0, "output_tokens": 2, "reasoning_output_tokens": 0});
        assert_eq!(untold(codex, codex_says(old)), Untold { kept: true, ..none });
        let grok_untold = untold(grok, grok_says(json!({"inputTokens": 1, "outputTokens": 2})));
        assert_eq!(grok_untold, Untold { thought: false, ..all }, "it leaves out a thought only when there is none");
        assert_eq!(untold(omp, omp_says(json!({"input": 1, "output": 2, "cacheRead": 0, "cacheWrite": 0}))), thought);
        let metrics =
            json!({"input_tokens": 1, "output_tokens": 2, "cache_read_tokens": 3, "cache_creation_tokens": null});
        let said = devin_reads(&devin_says(metrics)).unwrap();
        assert_eq!(said.tokens.untold, Untold { kept: true, thought: true, ..none });
        let metrics =
            json!({"input_tokens": 1, "output_tokens": 2, "cache_read_tokens": 3, "cache_creation_tokens": 4});
        let said = devin_reads(&devin_says(metrics)).unwrap();
        let tokens = Tokens { input: 1, kept: 4, cached: 3, wrote: 2, untold: thought, ..Tokens::default() };
        assert_eq!((said.tokens, &*said.name, said.at), (tokens, "r", 1_798_365_600_500));
        let printed = json!(devin_says(json!({})));
        let tool = format!(r#"{{"message_id": "m", "role": "tool", "content": {printed}, "metadata": {{}}}}"#);
        assert_eq!(devin_reads(&tool), None, "a tool that prints an answer said none");
        // Antigravity writes no number where there is none, so what it leaves out is a 0: `conversation`.
    }

    #[test]
    fn what_omp_took_over_from_claude_code_counts_only_there() {
        let line = |more: Value| {
            let mut its = json!({"role": "assistant", "provider": "anthropic", "model": "claude-opus-5-6", "responseId": "msg_1", "usage": {"input": 4, "output": 5}});
            its.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({"type": "message", "id": "a", "timestamp": "2026-12-27T10:00:00.500Z", "message": its})
        };
        assert_eq!(reads(omp, &mut Talk::default(), line(json!({}))), None);
        for own in [
            json!({"requestId": "req_1"}),
            json!({"credentialId": 1}),
            json!({"duration": 900}),
            json!({"provider": "ollama"}),
        ] {
            assert!(reads(omp, &mut Talk::default(), line(own.clone())).is_some(), "{own}");
        }
    }

    #[test]
    fn devin_writes_its_own_names_of_models() {
        for (name, is) in [
            ("gpt-6-1-sol-low", "gpt-6.1-sol"),
            ("gpt-6-sol-medium", "gpt-6-sol"),
            ("claude-opus-5-5-medium", "claude-opus-5-5"),
            ("swe-2-max", "swe-2"),
        ] {
            assert_eq!(priced_as("devin", name), is);
        }
    }

    #[test]
    fn omp_says_whose_model_it_was_and_what_it_asked_for_by_itself() {
        let when = "2026-12-27T10:00:00.500Z";
        let mut talk = Talk::default();
        reads(omp, &mut talk, json!({"type": "session", "id": "s", "timestamp": when, "cwd": "/"}));
        assert_eq!(talk.session, "s");
        let its = json!({"provider": "ollama", "model": "big", "usage": {"input": 4, "output": 50, "cacheRead": 900, "cacheWrite": 6, "reasoningTokens": 9, "cttl": {"ephemeral1h": 2}, "cost": {"total": 0.1}}});
        let mut message = its.clone();
        message["role"] = "assistant".into();
        let said = reads(omp, &mut talk, json!({"type": "message", "id": "a", "timestamp": when, "message": message}))
            .unwrap();
        assert_eq!(
            said.tokens,
            Tokens { input: 4, kept: 6, hour: 2, cached: 900, wrote: 50, thought: 9, ..Tokens::default() }
        );
        assert_eq!((said.cost, &*talk.model), (Some(100_000), "ollama/big"));
        let mut own = its;
        (own["type"], own["id"], own["timestamp"]) = ("model_usage".into(), "b".into(), when.into());
        assert_eq!(reads(omp, &mut talk, own).unwrap().tokens.fresh(), 60);
        let user = json!({"type": "message", "id": "c", "timestamp": when, "message": {"role": "user", "content": "\"usage\""}});
        assert_eq!(reads(omp, &mut talk, user), None);
    }
}
