//! Naming a chat after its first turn with a cheap model (wave 6). One short provider session on the agent's own
//! CLI and account (the first account of that provider, never a rotation), in an empty folder so no project rules or files
//! are read, asked the prompt of `sequence_core::naming`; its answer is cleaned into a title or dropped. Nothing here reads a
//! credential: the CLI signs itself in.
use crate::Api;
use seq_providers::{AccountEnv, AgentEvent, SessionSpec};
use std::path::PathBuf;
use std::time::Duration;

/// How long a title may take before the chat keeps its name (the person never waits on it: the UI asks in the background).
pub const TITLE_WAIT: Duration = Duration::from_secs(25);

/// Ask `program` (started with `args`, the cheap model's flags) for a title. `None` when the CLI cannot start, answers
/// nothing usable within `wait`, or fails.
pub async fn ask_title(
    program: PathBuf,
    account: AccountEnv,
    args: Vec<String>,
    prompt: &str,
    wait: Duration,
) -> Option<String> {
    ask_raw(program, account, args, prompt, wait)
        .await
        .and_then(|t| sequence_core::naming::clean_title(&t))
}

/// The model's whole answer to the naming prompt (two lines: the name and the kind), or `None` when the CLI cannot start, fails or
/// says nothing within `wait`.
pub async fn ask_raw(
    program: PathBuf,
    account: AccountEnv,
    args: Vec<String>,
    prompt: &str,
    wait: Duration,
) -> Option<String> {
    ask_on(None, program, account, args, prompt, wait).await
}

pub(crate) async fn ask_on(
    live: Option<&crate::live::Live>,
    program: PathBuf,
    account: AccountEnv,
    args: Vec<String>,
    prompt: &str,
    wait: Duration,
) -> Option<String> {
    let dir = std::env::temp_dir().join("sequence-title");
    std::fs::create_dir_all(&dir).ok()?;
    let mut spec = title_spec(program, account, args, dir);
    if let Some(live) = live {
        // A previous candidate or a busy computer may have kept the request waiting.
        let slot = sequence_core::agent_slots::global()
            .acquire_unthreaded()
            .await;
        live.require_provider(&spec.account.provider).ok()?;
        spec.keepalive.push(std::sync::Arc::new(slot));
    }
    let provider = spec.account.provider.clone();
    let mut s = seq_providers::open(spec).await.ok()?;
    // The CLI handshake can outlast the provider choice.
    if live.is_some_and(|lv| lv.require_provider(&provider).is_err())
        || s.prompt(prompt).await.is_err()
    {
        s.close().await;
        return None;
    }
    let mut text = String::new();
    let read = async {
        while let Some(ev) = s.events().recv().await {
            match ev {
                AgentEvent::Text { delta, .. } => text.push_str(&delta),
                AgentEvent::Done { .. } | AgentEvent::Exit { .. } => return true,
                // Naming a chat never needs a tool: every request is denied at once.
                AgentEvent::Approval { id, .. } => {
                    let _ = s.respond(&id, seq_providers::Decision::Deny).await;
                }
                AgentEvent::Error { .. } => return false,
                _ => {}
            }
        }
        false
    };
    let ok = tokio::time::timeout(wait, read).await.unwrap_or(false);
    s.close().await;
    if !ok {
        return None;
    }
    Some(text).filter(|t| !t.trim().is_empty())
}

/// The session a title is asked in: the cheap model's flags, an empty folder, and only reading (security review of
/// ux-w17, M3): Codex runs in its read-only sandbox and Claude without its shell and edit tools, never on the person's
/// own config.
pub fn title_spec(
    program: PathBuf,
    account: AccountEnv,
    args: Vec<String>,
    dir: PathBuf,
) -> SessionSpec {
    let mut spec = SessionSpec::new(program, account);
    spec.args = args;
    spec.cwd = dir;
    // A title only reads: its CLI refuses writes itself, and Claude has no tool at all.
    spec.codes_elsewhere = true;
    spec.text_only = true;
    spec
}

/// Why a conversation that holds a friend's words is not read by an agent other than Claude.
pub const OTHERS_WORDS_REFUSED: &str =
    "This conversation has a friend's words in it, which only Claude reads here. Connect Claude, then try again.";

/// Whether thread `thread_id`'s text may go through `account`'s agent in a one-shot ([`ask_raw`]): always, unless the
/// thread holds someone else's words (a friend's prompt or line), which reach only Claude, the one agent started with no
/// tool for it ([`title_spec`]). Every other agent runs it in full auto with tools that read, where a friend's words
/// could steer them.
pub fn may_read(store: &sequence_core::Store, thread_id: i64, account: &AccountEnv) -> bool {
    seq_providers::transport_for(&account.provider) == seq_providers::Transport::ClaudeStreamJson
        || store.has_others_words(thread_id).ok() == Some(false)
}

/// The cheap model for the connected agents and the flags it starts with: `(agent, args)`.
pub fn title_run(available: &[String]) -> Option<(&'static str, Vec<String>)> {
    let (agent, model, effort) = sequence_core::naming::title_model(available)?;
    let args = sequence_core::providers::registry()
        .provider(agent)
        .map(|p| p.args(model, effort))
        .unwrap_or_default();
    Some((agent, args))
}

/// The preferred naming agent in Settings. An empty value uses the lightweight model order.
pub const NAMER: &str = "naming.agent";

/// The cheap model a thread is named with and its flags: the person's pick (`picked`) when that agent names, else the
/// thread's own agent (`own`) on its cheapest model, else the first connected agent of `available` that names.
pub fn namer_run(
    own: &str,
    picked: Option<&str>,
    available: &[String],
) -> Option<(&'static str, Vec<String>)> {
    let first = picked
        .filter(|p| sequence_core::naming::title_model_for(p, &[]).is_some())
        .unwrap_or(own);
    let (agent, model, effort) = sequence_core::naming::title_model_for(first, available)?;
    let args = sequence_core::providers::registry()
        .provider(agent)
        .map(|p| p.args(model, effort))
        .unwrap_or_default();
    Some((agent, args))
}

/// What `name_thread` answers: the chat's name (`null` for a greeting or when the model failed) and its kind, always one of
/// `sequence_core::naming::TOPICS` (the model's second line, else the keywords).
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Named {
    pub title: Option<String>,
    pub topic: String,
}

impl Api {
    /// Try the chosen namer first, then lightweight models in preference order, using each provider's
    /// selected account. A missing title leaves the caller to choose a local name.
    pub async fn name_thread(&self, thread_id: i64, prompt: String, reply: String) -> Named {
        match self.live.get().cloned() {
            Some(lv) => name_on(&lv, thread_id, &prompt, &reply).await,
            None => named(None, &prompt, &reply),
        }
    }

    /// The agent the person picked to name threads ([`NAMER`]); `None` names each thread on its own agent.
    pub fn thread_namer(&self) -> Option<String> {
        let s = self.store.lock().ok()?;
        s.kv(NAMER).ok().flatten().filter(|a| !a.trim().is_empty())
    }

    /// Pick the first agent to try. `None` restores the lightweight model order.
    pub fn set_thread_namer(&self, agent: Option<&str>) -> Result<(), String> {
        self.store
            .lock()
            .unwrap()
            .set_kv(NAMER, agent.unwrap_or(""))
            .map_err(|e| e.to_string())
    }

    /// The agents on this computer that can name threads (a cheap model is known for them), in naming's order.
    pub fn thread_namers(&self) -> Vec<String> {
        let found = self.live.get().map(|lv| lv.cli_kinds()).unwrap_or_default();
        sequence_core::naming::TITLE_MODELS
            .iter()
            .map(|(a, _, _)| a.to_string())
            .filter(|a| found.contains(a))
            .collect()
    }

    /// `thread_set_topic`: the person changes a chat's icon; it sticks (nothing changes it afterwards).
    pub fn thread_set_topic(&self, thread_id: i64, topic: String) -> Result<bool, String> {
        self.store
            .lock()
            .unwrap()
            .set_thread_topic(thread_id, &topic)
            .map_err(|e| e.to_string())
    }

    /// `chat_set_topic`: the same for a group chat.
    pub fn chat_set_topic(&self, chat_id: String, topic: String) -> Result<bool, String> {
        self.store
            .lock()
            .unwrap()
            .set_chat_topic(&chat_id, &topic)
            .map_err(|e| e.to_string())
    }
}

/// [`Api::name_thread`] on the run engine alone: a side thread the engine made is named the same way.
pub(crate) async fn name_on(
    lv: &crate::live::Live,
    thread_id: i64,
    prompt: &str,
    reply: &str,
) -> Named {
    let (own, picked) = {
        let s = lv.store.lock().unwrap();
        let own = s.thread(thread_id).ok().flatten().map(|t| t.agent);
        let picked = s.kv(NAMER).ok().flatten().filter(|a| !a.trim().is_empty());
        (own.unwrap_or_default(), picked)
    };
    use sequence_core::naming::{cheap_model, CHEAP_LISTED, TITLE_MODELS};
    let models = Api::models_for(Some(lv));
    let listed = |agent: &str| {
        models
            .provider(agent)
            .map(|p| p.models.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default()
    };
    let mut order = Vec::new();
    for agent in picked
        .as_deref()
        .into_iter()
        .chain(TITLE_MODELS.iter().map(|m| m.0))
        .chain(CHEAP_LISTED.iter().map(|m| m.0))
    {
        if !order.contains(&agent) {
            order.push(agent);
        }
    }
    let ask = sequence_core::naming::title_prompt(prompt, reply);
    let accounts = lv.title_accounts();
    let mut result = named(None, prompt, reply);
    let deadline = tokio::time::Instant::now() + TITLE_WAIT;
    for candidate in lv.service_candidates(&order, "", thread_id) {
        let agent = candidate.agent.as_str();
        let Some((_, model, effort)) = cheap_model(&[agent.to_owned()], &listed) else {
            continue;
        };
        let program = candidate.program;
        let Ok(account) = lv.try_account_for(thread_id, agent) else {
            continue;
        };
        if (agent != own && !accounts.contains(&account.account_id))
            || !lv
                .store
                .lock()
                .is_ok_and(|s| may_read(&s, thread_id, &account))
        {
            continue;
        }
        let Some(provider) = models.provider(agent) else {
            continue;
        };
        let args = provider.args(&model, effort);
        let _active = crate::live::ACTIVE.begin(agent);
        let raw = tokio::time::timeout_at(
            deadline,
            ask_on(Some(lv), program, account, args, &ask, TITLE_WAIT / 2),
        )
        .await
        .ok()
        .flatten();
        result = named(raw.as_deref(), prompt, reply);
        if result.title.is_some()
            || tokio::time::Instant::now() >= deadline
            || !sequence_core::naming::asks_something(prompt)
        {
            break;
        }
    }
    result
}

fn named(raw: Option<&str>, prompt: &str, reply: &str) -> Named {
    let n = sequence_core::naming::parse_named(raw.unwrap_or(""), prompt, reply);
    Named {
        title: n.title,
        topic: n.topic.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_claude() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" })
    }

    /// The first message was "hello, can you fix the login redirect on the settings page": the name is what the work is
    /// about, from the cheap model (the fake Claude answers title requests from the request's words, and records its
    /// flags), never "Hello".
    #[tokio::test]
    async fn a_cheap_model_names_the_chat_after_what_the_work_is_about() {
        let dir = std::env::temp_dir().join(format!("seq-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let capture = dir.join("args.txt");
        let (agent, args) = title_run(&["codex".into(), "claude".into()]).unwrap();
        assert_eq!(
            (agent, args.as_slice()),
            (
                "claude",
                ["--model".to_string(), "haiku".to_string()].as_slice()
            )
        );
        let account = AccountEnv {
            provider: "claude".into(),
            env: vec![(
                "FAKE_ARG_CAPTURE".into(),
                capture.to_string_lossy().into_owned(),
            )]
            .into(),
            ..AccountEnv::default()
        };
        let prompt = sequence_core::naming::title_prompt(
            "hello, can you fix the login redirect on the settings page",
            "Sure. The redirect goes to /home because the guard reads a stale route.",
        );
        let got = ask_title(fake_claude(), account, args, &prompt, TITLE_WAIT).await;
        assert_eq!(got.as_deref(), Some("Fix login redirect settings"));
        let flags = std::fs::read_to_string(&capture).unwrap();
        assert!(flags.lines().any(|l| l == "haiku"), "{flags}");
        // A request that is only a greeting gets no name (the chat stays "New chat" until a later turn says more).
        let account = AccountEnv {
            provider: "claude".into(),
            ..AccountEnv::default()
        };
        let greeting =
            sequence_core::naming::title_prompt("hello", "Hi! What would you like to work on?");
        assert_eq!(
            ask_title(fake_claude(), account, vec![], &greeting, TITLE_WAIT).await,
            None
        );
        // Nothing connected that names chats: no run at all.
        assert!(title_run(&["gemini".into()]).is_none());
    }

    /// Wave 27: the same cheap-model run answers the name and the kind. The fake Claude answers with the name only (a model that leaves the
    /// kind out), so the kind comes from the words: a chat about a bug is code, a greeting is a plain chat, and a failed run still has a kind.
    #[tokio::test]
    async fn the_naming_call_always_yields_a_kind_with_a_fallback_when_the_model_gives_none() {
        let account = || AccountEnv {
            provider: "claude".into(),
            ..AccountEnv::default()
        };
        let req = "hello, can you fix the login redirect bug on the settings page";
        let reply = "Sure. The redirect goes to /home because the guard reads a stale route.";
        let prompt = sequence_core::naming::title_prompt(req, reply);
        let raw = ask_raw(fake_claude(), account(), vec![], &prompt, TITLE_WAIT).await;
        let n = sequence_core::naming::parse_named(raw.as_deref().unwrap_or(""), req, reply);
        assert_eq!(n.title.as_deref(), Some("Fix login redirect bug"));
        assert_eq!(n.topic, "code");
        let greeting =
            sequence_core::naming::title_prompt("hello", "Hi! What would you like to work on?");
        let raw = ask_raw(fake_claude(), account(), vec![], &greeting, TITLE_WAIT).await;
        let n = sequence_core::naming::parse_named(raw.as_deref().unwrap_or(""), "hello", "Hi!");
        assert_eq!((n.title, n.topic), (None, "chat"));
        // The CLI cannot start: no answer, still a kind.
        let raw = ask_raw(
            PathBuf::from("no-such-claude"),
            account(),
            vec![],
            &prompt,
            TITLE_WAIT,
        )
        .await;
        assert!(raw.is_none());
        assert_eq!(
            sequence_core::naming::parse_named("", req, reply).topic,
            "code"
        );
    }

    /// Security review of ux-w17, M3: the title session only reads, and every approval it asks for is denied at once:
    /// naming a chat never runs a tool, and never stalls to the timeout waiting for an answer. Changed contract (Dec 4,
    /// full auto): it reads only by its CLI's own read-only setting (Codex's read-only sandbox, Claude without its shell
    /// and edit tools); was the_title_session_runs_at_ask_and_every_approval_is_denied, with Sequence's Ask mode.
    #[tokio::test]
    async fn the_title_session_only_reads_and_every_approval_is_denied() {
        let spec = title_spec(
            fake_claude(),
            AccountEnv::default(),
            vec![],
            std::env::temp_dir(),
        );
        assert!(
            spec.codes_elsewhere && !spec.asks,
            "a title reads only, by its CLI's own setting"
        );
        // And on Claude it has no tool at all: a summary or facts of a chat with a friend's words go through it.
        assert!(spec.text_only);
        assert_eq!(seq_providers::codex::policy_for(&spec).1, "read-only");
        // The fake Claude asks to run `git fetch` when the request says "approve", then reports what it was told.
        let account = AccountEnv {
            provider: "claude".into(),
            ..AccountEnv::default()
        };
        let prompt = sequence_core::naming::title_prompt(
            "approve the deploy script fix",
            "Run the deploy script now.",
        );
        let started = std::time::Instant::now();
        let got = ask_raw(
            fake_claude(),
            account,
            vec![],
            &prompt,
            Duration::from_secs(8),
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "the approval was left unanswered until the timeout"
        );
        // The fake's word on the denial is a later message of its answer: a paragraph of its own, so the title is the
        // first line alone and no longer carries it.
        let got = got.expect("an answer despite the tool request");
        assert!(got.trim_end().ends_with("tool deny"), "denied: {got}");
        let title = sequence_core::naming::clean_title(&got).expect("a title");
        assert!(!title.contains("tool deny"), "{title}");
    }
}
