//! Resuming vendor sessions, resume identities and session keys.
use super::*;

#[tokio::test]
async fn rejected_codex_resume_falls_back_once_to_a_fresh_session() {
    let mut spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            ..AccountEnv::default()
        },
    );
    spec.resume = Some("expired-thread-1".into());
    let (mut session, resumed) = open_native_session(spec, None).await.unwrap();
    assert!(!resumed, "a rejected resume must replay packed history");
    session.prompt("fresh after rejected resume").await.unwrap();
    let (text, events) = turn(&mut session).await;
    assert!(text.contains("fresh after rejected resume"));
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Done { .. })));
    session.close().await;
}

#[tokio::test]
async fn codex_mismatched_resume_identity_is_rejected_before_fallback() {
    let mut spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            ..AccountEnv::default()
        },
    );
    spec.resume = Some("mismatch-old-thread".into());
    let (mut session, resumed) = open_native_session(spec, None).await.unwrap();
    assert!(
        !resumed,
        "a different returned thread must never receive history-free input"
    );
    session
        .prompt("fresh after mismatched resume")
        .await
        .unwrap();
    let (text, _) = turn(&mut session).await;
    assert!(text.contains("fresh after mismatched resume"));
    session.close().await;
}

#[tokio::test]
async fn acp_resume_is_never_assumed_from_successful_session_start() {
    let mut spec = SessionSpec::new(
        fake_bin("fake-acp"),
        AccountEnv {
            provider: "gemini".into(),
            ..AccountEnv::default()
        },
    );
    spec.resume = Some("old-acp-session".into());
    let (mut session, resumed) = open_native_session(spec, None).await.unwrap();
    assert!(
        !resumed,
        "ACP starts a new session and does not confirm native resume"
    );
    session.close().await;
}

fn acp_spec(resume: &str, load: bool) -> SessionSpec {
    let mut spec = SessionSpec::new(
        fake_bin("fake-acp"),
        AccountEnv {
            provider: "gemini".into(),
            env: if load {
                vec![("FAKE_ACP_LOAD".into(), "1".into())].into()
            } else {
                vec![].into()
            },
            ..AccountEnv::default()
        },
    );
    spec.resume = Some(resume.into());
    spec
}

/// Settings, Providers, "Launch arguments" on the ACP path: the person's arguments reach the agent's argv, after
/// every argument Sequence passes.
#[tokio::test]
async fn an_acp_agent_starts_with_the_providers_launch_arguments() {
    let dir = scratch("acp-launch-args");
    let capture = dir.join("argv.txt");
    let mut spec = acp_spec("acp-args", false);
    spec.account.env.push((
        "FAKE_ARG_CAPTURE".into(),
        capture.to_string_lossy().into_owned(),
    ));
    spec.args = vec!["--sequence-own".into()];
    spec.launch_args = vec!["--profile".into(), "work".into()];
    let (mut session, _) = open_native_session(spec, None).await.unwrap();
    let argv: Vec<String> = std::fs::read_to_string(&capture)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        argv,
        vec!["--sequence-own", "--profile", "work"],
        "the person's arguments come last"
    );
    session.close().await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A friend's run is on the account's sign-in only: the person's provider variables (tokens, proxies, switches) never
/// reach it, and the account's own home stays.
#[test]
fn a_friends_run_gets_none_of_the_persons_provider_variables() {
    let store = Store::memory_db().unwrap();
    let vault = sequence_core::connectors::MemSecrets::default();
    crate::provider_env::set(
        &store,
        &vault,
        "claude",
        "HTTPS_PROXY",
        Some("http://p"),
        false,
    )
    .unwrap();
    crate::provider_env::set(
        &store,
        &vault,
        "claude",
        "ANTHROPIC_API_KEY",
        Some("planted"),
        true,
    )
    .unwrap();
    let mut own = SessionSpec::new(PathBuf::new(), AccountEnv::default());
    own.account
        .env
        .push(("CLAUDE_CONFIG_DIR".into(), "/h".into()));
    let mut friend = own.clone();
    friend.asks = true;
    provider_env_into(&mut own, &store, &vault, "claude");
    provider_env_into(&mut friend, &store, &vault, "claude");
    assert!(
        own.account.env.has("HTTPS_PROXY"),
        "control: the person's own run gets them"
    );
    assert!(own.account.env.has("ANTHROPIC_API_KEY"));
    assert!(!friend.account.env.has("HTTPS_PROXY"));
    assert!(!friend.account.env.has("ANTHROPIC_API_KEY"));
    assert!(friend.account.env.has("CLAUDE_CONFIG_DIR"));
}

/// Settings, Providers, "Environment variables" on the ACP path: a plain and a secret variable reach the agent's
/// environment, an account's own variable of the same name is never replaced, and the spec's debug text never
/// holds the secret.
#[tokio::test]
async fn an_acp_agent_starts_with_the_providers_environment_variables() {
    let dir = scratch("acp-provider-env");
    let capture = dir.join("env.json");
    let store = Store::memory_db().unwrap();
    let vault = sequence_core::connectors::MemSecrets::default();
    crate::provider_env::set(
        &store,
        &vault,
        "gemini",
        "GEMINI_BASE",
        Some("https://g.example"),
        false,
    )
    .unwrap();
    crate::provider_env::set(
        &store,
        &vault,
        "gemini",
        "GEMINI_API_KEY",
        Some("planted-acp-secret"),
        false,
    )
    .unwrap();
    crate::provider_env::set(&store, &vault, "gemini", "TEAM", Some("mine"), false).unwrap();
    let mut spec = acp_spec("acp-env", false);
    spec.account
        .env
        .push(("TEAM".into(), "the-accounts".into()));
    spec.account.env.push((
        "FAKE_ENV_CAPTURE".into(),
        capture.to_string_lossy().into_owned(),
    ));
    spec.account.env.push((
        "FAKE_ENV_NAMES".into(),
        "GEMINI_BASE,GEMINI_API_KEY,TEAM".into(),
    ));
    provider_env_into(&mut spec, &store, &vault, "gemini");
    assert!(!format!("{spec:?}").contains("planted-acp-secret"));
    let (mut session, _) = open_native_session(spec, None).await.unwrap();
    let seen: Value = crate::json_from_str(&std::fs::read_to_string(&capture).unwrap()).unwrap();
    assert_eq!(seen["GEMINI_BASE"], "https://g.example");
    assert_eq!(seen["GEMINI_API_KEY"], "planted-acp-secret");
    assert_eq!(
        seen["TEAM"], "the-accounts",
        "the account's own variable wins"
    );
    session.close().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn acp_resume_is_confirmed_by_a_successful_session_load_before_any_prompt() {
    let (mut session, resumed) = open_native_session(acp_spec("acp-7", true), None)
        .await
        .unwrap();
    assert!(resumed, "the agent loaded the session it was asked for");
    assert_eq!(session.id().as_deref(), Some("acp-7"));
    session.prompt("after load").await.unwrap();
    let (text, _) = turn(&mut session).await;
    assert!(text.contains("got: after load"), "{text}");
    session.close().await;
}

#[tokio::test]
async fn a_rejected_acp_session_load_falls_back_once_to_a_fresh_session() {
    let (mut session, resumed) = open_native_session(acp_spec("expired-acp", true), None)
        .await
        .unwrap();
    assert!(!resumed, "a rejected load must replay packed history");
    assert_ne!(session.id().as_deref(), Some("expired-acp"));
    session.prompt("fresh after rejected load").await.unwrap();
    let (text, _) = turn(&mut session).await;
    assert!(text.contains("fresh after rejected load"));
    session.close().await;
}

#[tokio::test]
async fn claude_resumes_only_a_session_its_own_transcript_shows_and_keeps_its_id() {
    let home = scratch("claude-resume-home");
    let cwd = scratch("claude-resume-cwd");
    let slug = seq_providers::claude::project_slug(&cwd);
    let dir = home.join("projects").join(&slug);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sess-1.jsonl"), "{}\n").unwrap();
    let (mut session, resumed) = open_native_session(claude_spec(&home, &cwd, "sess-1"), None)
        .await
        .unwrap();
    assert!(resumed, "the CLI's own transcript for that id is present");
    session.prompt("continue").await.unwrap();
    let (_, events) = turn(&mut session).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AgentEvent::Session { session_id, .. } if session_id == "sess-1")),
        "{events:?}"
    );
    session.close().await;
}

#[tokio::test]
async fn claude_without_the_sessions_transcript_starts_fresh_before_any_prompt() {
    let home = scratch("claude-noresume-home");
    let cwd = scratch("claude-noresume-cwd");
    let (mut session, resumed) = open_native_session(claude_spec(&home, &cwd, "gone-1"), None)
        .await
        .unwrap();
    assert!(
        !resumed,
        "no transcript: the prompt must carry packed history"
    );
    session.prompt("fresh").await.unwrap();
    let (_, events) = turn(&mut session).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, AgentEvent::Session { session_id, .. } if session_id == "gone-1")),
        "{events:?}"
    );
    session.close().await;
}

/// A session opened before a harness tools change is never resumed with its stale tool list: the fingerprint is
/// not the pre-contract fingerprint of the same launch shape. The roster rides in it as the note the lead's brief
/// renders ([`sequence_core::teammates::lead_note`]), not the raw rows.
#[test]
fn resume_identity_changes_with_the_harness_contract() {
    let spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            account_id: "acc".into(),
            config_dir: scratch("contract-home"),
            ..AccountEnv::default()
        },
    );
    let launches = vec![];
    let persona = None;
    let roster = vec![];
    let current = resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();
    let program = std::fs::canonicalize(&spec.program).unwrap_or_else(|_| spec.program.clone());
    let home = std::fs::canonicalize(&spec.account.config_dir)
        .unwrap_or_else(|_| spec.account.config_dir.clone());
    let legacy = crate::json_to_vec(&(
        "codex",
        program.to_string_lossy(),
        home.to_string_lossy(),
        &spec.args,
        String::from("full-auto"),
        false,
        Vec::<(&String, &String, Vec<&String>)>::new(),
        &persona,
        sequence_core::teammates::lead_note(&roster),
    ))
    .unwrap();
    let suffix = format!(":harness-v{}", seq_mcp::HARNESS_CONTRACT_VERSION);
    assert_eq!(
        current.strip_suffix(&suffix),
        Some(sequence_core::resume::config_fingerprint(&legacy).as_str()),
        "the contract version is explicit, over the same launch fingerprint"
    );
}

#[test]
fn resume_identity_changes_with_executable_and_account_namespace() {
    let mut spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            account_id: "same-account-id".into(),
            config_dir: scratch("resume-home-a"),
            ..AccountEnv::default()
        },
    );
    let launches = vec![];
    let persona = None;
    let roster = vec![];
    let baseline = resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();

    let mut changed_program = spec.clone();
    changed_program.program = fake_bin("fake-acp");
    let changed_program_id = resume_config_id(
        "codex",
        &changed_program,
        &launches,
        false,
        &persona,
        &roster,
    )
    .unwrap();
    assert_ne!(baseline, changed_program_id);

    spec.account.config_dir = scratch("resume-home-b");
    let changed_home_id =
        resume_config_id("codex", &spec, &launches, false, &persona, &roster).unwrap();
    assert_ne!(baseline, changed_home_id);
}

/// D1: a warm session serves a turn only when nothing that shaped it changed. Its key carries this fingerprint, so a
/// change of effort (the CLI's args, as the model is), mode (Codex fixes its sandbox at thread start), the person's
/// connectors or the persona closes the old process instead of reusing it. The run id a connector wrapper names does
/// not count: every turn has its own.
#[test]
fn the_session_key_changes_with_effort_mode_connectors_and_persona() {
    let mut spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            account_id: "acc".into(),
            config_dir: scratch("key-home"),
            ..AccountEnv::default()
        },
    );
    let codex = sequence_core::providers::registry()
        .provider("codex")
        .unwrap();
    spec.args = codex.args("gpt-6-luna", Some("low"));
    let launch = |run: &str| sequence_core::connectors::Launch {
        name: "linear".into(),
        command: "seqd".into(),
        args: vec!["connector-run".into(), "--run".into(), run.into()],
        env: vec![],
    };
    let mate: sequence_core::teammates::Teammate =
        serde_json::from_value(json!({"id": "juniper", "name": "Juniper", "agent": "codex"}))
            .unwrap();
    let id = |spec: &SessionSpec,
              launches: &[sequence_core::connectors::Launch],
              persona: &Option<sequence_core::teammates::Teammate>| {
        resume_config_id("codex", spec, launches, false, persona, &[]).unwrap()
    };
    let base = id(&spec, &[], &None);
    assert_eq!(
        base,
        id(&spec.clone(), &[], &None),
        "the same shape is the same key"
    );
    let mut effort = spec.clone();
    effort.args = codex.args("gpt-6-luna", Some("high"));
    assert_ne!(base, id(&effort, &[], &None), "effort");
    let mut model = spec.clone();
    model.args = codex.args("gpt-6.1-sol", Some("low"));
    assert_ne!(base, id(&model, &[], &None), "model");
    // A friend's run starts Codex in its asking preset, and a run that only reads in its read-only sandbox.
    let mut friend = spec.clone();
    friend.asks = true;
    assert_ne!(base, id(&friend, &[], &None), "a friend's run");
    let mut reads = spec.clone();
    reads.codes_elsewhere = true;
    assert_ne!(base, id(&reads, &[], &None), "a run that only reads");
    let with_connector = id(&spec, &[launch("t1-codex-a")], &None);
    assert_ne!(base, with_connector, "connectors");
    assert_eq!(
        with_connector,
        id(&spec, &[launch("t1-codex-b")], &None),
        "another turn's run id is the same connector"
    );
    assert_ne!(base, id(&spec, &[], &Some(mate)), "persona");
}

/// Lead turns hash only the roster fields `lead_note` actually renders into the lead prompt:
/// editing visual or schedule fields on a Pilot keeps lead `resume_config_id` identical so warm
/// sessions and native resume stay valid, while changing rendered fields updates the key.
#[test]
fn lead_resume_key_ignores_unrendered_pilot_fields_and_tracks_rendered_ones() {
    let spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            account_id: "acc".into(),
            config_dir: scratch("lead-roster-key"),
            ..AccountEnv::default()
        },
    );
    let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
        "id": "juniper",
        "name": "Juniper",
        "role": "design",
        "color": "#0A84FF",
        "head": "square",
        "agent": "codex"
    }))
    .unwrap();
    let key = |roster: &[sequence_core::teammates::Teammate]| {
        resume_config_id("codex", &spec, &[], false, &None, roster).unwrap()
    };
    let base = key(std::slice::from_ref(&mate));

    // Unrendered fields (colour, head shape, avatar mark, model, routines, instructions) must not
    // invalidate lead warm sessions or native resume.
    let mut unrendered = mate.clone();
    unrendered.color = "#FF3B30".into();
    unrendered.head = sequence_core::teammates::Head::Hexagon;
    unrendered.job = "craft interfaces".into();
    unrendered.model = Some("gpt-6.1-sol".into());
    unrendered.effort = Some("high".into());
    unrendered.created_at += 1_000;
    unrendered.pilot.mark = Some(sequence_core::pilots::Mark {
        family: "star".into(),
        lines: 3,
        angle: 45,
        seed: 7,
        colour: Some(2),
        ascii_preset: None,
        bot: None,
    });
    unrendered.pilot.instructions = Some("be concise".into());
    unrendered.routine = Some(sequence_core::teammates::Routine {
        every_minutes: Some(30),
        prompt: "check inbox".into(),
        enabled: true,
        ..Default::default()
    });
    assert_eq!(
        base,
        key(&[unrendered]),
        "unrendered Pilot edits must keep lead resume_config_id identical"
    );

    // Rendered fields (`name`, `role` when `routing` is unset, `routing`, local vs remote device)
    // change what `lead_note` renders and must change `resume_config_id`.
    let mut renamed = mate.clone();
    renamed.name = "Cedar".into();
    assert_ne!(base, key(&[renamed]), "rendered name change");

    let mut rerole = mate.clone();
    rerole.role = "security".into();
    assert_ne!(base, key(&[rerole]), "rendered role change");

    let mut routed = mate.clone();
    routed.routing = Some("reviews pull requests".into());
    let routed_key = key(std::slice::from_ref(&routed));
    assert_ne!(base, routed_key, "rendered routing change");
    // While routing overrides role in `lead_note`, changing role alone does not alter the rendered line.
    routed.role = "other".into();
    assert_eq!(
        routed_key,
        key(&[routed]),
        "unrendered role edit while routing is set"
    );

    let mut remote = mate.clone();
    remote.device = Some(sequence_core::teammates::Device {
        key: "a".repeat(64),
        name: "workstation".into(),
    });
    assert_ne!(
        base,
        key(std::slice::from_ref(&remote)),
        "remote teammate excluded"
    );
    assert_eq!(
        key(&[]),
        key(&[remote]),
        "remote-only roster renders identically to an empty roster"
    );
}

/// A Pilot DM's warm session must be keyed on the same Pilot its brief is: a DM marks its thread
/// with `dm.thread.<n>`, not the side-thread `teammate` marker, so without it `session_identity`
/// treats the turn as a lead and an edit only the persona renders — the Pilot's instructions —
/// leaves the key identical. The warm session then keeps the stale persona until
/// `PERSONA_RESEND_EVERY` forces a resend, seven turns late.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dm_turns_warm_session_drops_when_its_pilots_persona_changes() {
    let dir = scratch("warm-dm-persona");
    let codex = fake_bin("fake-codex");
    let app = live_app(&dir, vec![("codex", codex.clone())]);
    let live = &app.live;
    let dm = {
        let s = live.store.lock().unwrap();
        let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id": "juniper", "name": "Juniper", "agent": "codex"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        crate::dm::open(&s, &mate, None).unwrap()
    };
    let first = chat_turn(live, dm, "codex", &codex, "ask 1", vec![]).await;
    assert_eq!(first.outcome, fo::Outcome::Finished, "{}", first.text);
    let second = chat_turn(live, dm, "codex", &codex, "ask 2", vec![]).await;
    assert!(second.warm, "control: the DM's second turn stays warm");
    {
        let s = live.store.lock().unwrap();
        let mut mate = s.teammate("juniper").unwrap().unwrap();
        mate.pilot.instructions = Some("answer in one word".into());
        s.put_teammate(&mate).unwrap();
    }
    let third = chat_turn(live, dm, "codex", &codex, "ask 3", vec![]).await;
    assert!(
        !third.warm,
        "the edited persona must not be served by the session holding the old one"
    );
    live.close_sessions();
    let _ = std::fs::remove_dir_all(dir);
}

/// A Pilot named directly in a plain chat has no marker of any kind: `session_identity` keys its
/// turn on the Pilot the turn is for (the `pilot` `open_chat_stoppable` is handed), so an
/// instructions edit changes that turn's key while a lead turn's roster-note key stays put.
#[test]
fn a_named_pilot_turns_resume_key_tracks_its_persona() {
    let dir = scratch("named-pilot-key");
    let app = live_app(&dir, vec![]);
    let live = &app.live;
    let chat = {
        let s = live.store.lock().unwrap();
        let mate: sequence_core::teammates::Teammate = serde_json::from_value(json!({
            "id": "juniper", "name": "Juniper", "role": "design", "agent": "codex"
        }))
        .unwrap();
        s.put_teammate(&mate).unwrap();
        s.create_thread("chat", "codex", None).unwrap()
    };
    let spec = SessionSpec::new(
        fake_bin("fake-codex"),
        AccountEnv {
            provider: "codex".into(),
            account_id: "acc".into(),
            config_dir: dir.join("home"),
            ..AccountEnv::default()
        },
    );
    let key = |pilot: Option<&str>| {
        live.session_identity(chat, "codex", "acc", &spec, &[], false, pilot)
            .unwrap()
            .config_id
    };
    let (pilot_key, lead_key) = (key(Some("juniper")), key(None));
    assert_ne!(pilot_key, lead_key, "a Pilot's turn is not the lead's");
    {
        let s = live.store.lock().unwrap();
        let mut mate = s.teammate("juniper").unwrap().unwrap();
        mate.pilot.instructions = Some("answer in one word".into());
        s.put_teammate(&mate).unwrap();
    }
    assert_ne!(pilot_key, key(Some("juniper")), "the persona's key");
    assert_eq!(lead_key, key(None), "lead_note never rendered instructions");
    let _ = std::fs::remove_dir_all(dir);
}

/// A Claude run's scratch folder is inside bounds for Auto. The app tells the hub which
/// folder that is for every Claude run it starts (a chat turn, a side thread), keyed by the folder the CLI works in; a
/// run of another agent has none (its CLI keeps no scratch folder of Sequence's knowing), so it asks as before.
#[test]
fn a_claude_run_gets_its_scratch_folder_and_other_agents_get_none() {
    let hub = ApprovalHub::new(Mode::Auto).0;
    let dir = scratch("claude-scratch-wiring");
    set_run_scratch_for(&hub, "r-claude", "claude", &dir);
    set_run_scratch_for(&hub, "r-codex", "codex", &dir);
    assert_eq!(
        hub.run_scratch("r-claude"),
        Some(seq_providers::claude::scratch_root(&dir))
    );
    assert_eq!(hub.run_scratch("r-codex"), None);
}

#[test]
fn account_database_is_opened_once_and_reused() {
    let dir = scratch("accounts-cache");
    let db = AccountsDb::new(dir.join("data"), dir.join("home"));
    let first = db.with(|accounts| accounts as *const _).unwrap();
    let second = db.with(|accounts| accounts as *const _).unwrap();
    assert_eq!(
        first, second,
        "account lookups must share the opened handle"
    );
    let _ = std::fs::remove_dir_all(dir);
}
