//! Lane C (walk-1255): channel routing and Pilot behaviour (C1, C2, C3), tested on fakes only.
use sequence_core::groupchat::{chat_id_of, chat_turn_with};
use sequence_core::pilots::Permission;
use sequence_core::teammates::Teammate;
use sequence_core::threadtools::Scope;
use sequence_core::{AgentSpec, Store};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn fake_claude() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn lead_mate() -> Teammate {
    serde_json::from_value(json!({
        "id": "lead",
        "name": "Lead",
        "role": "lead",
        "agent": "claude",
        "model": "sonnet"
    }))
    .unwrap()
}

/// C1 (walk-1255): in a channel with one person and one Pilot, plain messages without a mention do not start a run.
/// The Pilot answers when mentioned, when replied to, or in a thread it owns.
#[tokio::test]
async fn plain_channel_messages_with_one_pilot_and_no_mention_start_no_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path().join("sequence.db")).unwrap();
    let lead = lead_mate();
    s.put_teammate(&lead).unwrap();

    let channel = s
        .create_thread_as("hi", "claude", None, "project", None)
        .unwrap();
    let chat = chat_id_of(channel);
    s.add_thread_person(channel, "me", "Max").unwrap();
    s.add_thread_teammate(channel, "lead", "me")
        .unwrap()
        .unwrap();

    let fake = fake_claude();
    let runs = AtomicUsize::new(0);
    let spec = |m: &Teammate, _prompt: &str| {
        runs.fetch_add(1, Ordering::SeqCst);
        AgentSpec::for_cli("claude", fake.clone(), &format!("Reply from {}", m.name))
    };

    let first = chat_turn_with(|f| f(&s), &chat, channel, "me", "hi", &[], spec, |_, _| {})
        .await
        .unwrap();
    let second = chat_turn_with(
        |f| f(&s),
        &chat,
        channel,
        "me",
        "hows it going",
        &[],
        spec,
        |_, _| {},
    )
    .await
    .unwrap();

    assert!(
        first.is_empty(),
        "first plain message must not start a run: {first:?}"
    );
    assert!(
        second.is_empty(),
        "second plain message must not start a run: {second:?}"
    );
    assert_eq!(
        runs.load(Ordering::SeqCst),
        0,
        "no agent process should start for plain channel messages"
    );
    let transcript = s.transcript(channel, 20).unwrap();
    assert_eq!(transcript.len(), 2, "both plain messages are stored");
    assert_eq!(transcript[0].body, "hi");
    assert_eq!(transcript[1].body, "hows it going");

    // 1. Mention: @Lead answers.
    let mentioned = chat_turn_with(
        |f| f(&s),
        &chat,
        channel,
        "me",
        "@Lead check status",
        &[],
        spec,
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(mentioned.len(), 1, "mention calls Lead");
    assert_eq!(mentioned[0].member_id, "mate:lead");
    let lead_msg_id = mentioned[0].message_id;

    // 2. Reply to Lead's message (via note_reply, without @mention): Lead answers.
    s.note_reply(channel, lead_msg_id, "me").unwrap();
    let replied = chat_turn_with(
        |f| f(&s),
        &chat,
        channel,
        "me",
        "tell me more",
        &[],
        spec,
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(replied.len(), 1, "reply to Lead's message calls Lead");
    assert_eq!(replied[0].member_id, "mate:lead");

    // 3. A thread Lead owns (its teammate marker): plain text calls Lead.
    let owned = s
        .create_thread_as("Lead thread", "claude", None, "project", None)
        .unwrap();
    let owned_chat = chat_id_of(owned);
    s.add_thread_person(owned, "me", "Max").unwrap();
    s.add_thread_teammate(owned, "lead", "me").unwrap().unwrap();
    s.add_message(
        owned,
        "agent",
        "teammate",
        &sequence_core::teammates::marker(&lead),
    )
    .unwrap();
    let dm_reply = chat_turn_with(
        |f| f(&s),
        &owned_chat,
        owned,
        "me",
        "plain message in owned thread",
        &[],
        spec,
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(
        dm_reply.len(),
        1,
        "plain message in a thread Lead owns calls Lead"
    );
    assert_eq!(dm_reply[0].member_id, "mate:lead");
}

/// C2 (walk-1255): a Pilot on Full access is told to decide and state what it assumed, asking the person only when
/// their answer is truly needed — never told to ask instead of guessing or on every unclear step.
#[tokio::test]
async fn full_access_pilot_prompt_and_tools_tell_it_to_decide_not_ask() {
    use sequence_core::pilots::profile_block;
    use sequence_core::whereami::{facts, tools_block, RULES};

    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path().join("sequence.db")).unwrap();
    let pilot: Teammate = serde_json::from_value(json!({
        "id": "builder",
        "name": "Builder",
        "role": "coding",
        "agent": "claude",
        "model": "sonnet",
        "permission": "full_autonomy",
        "voice": { "asks": "ask_when_unclear" }
    }))
    .unwrap();
    s.put_teammate(&pilot).unwrap();

    let channel = s.create_thread("work", "claude", None).unwrap();
    let chat = chat_id_of(channel);
    s.add_thread_person(channel, "me", "Max").unwrap();
    s.add_thread_teammate(channel, "builder", "me")
        .unwrap()
        .unwrap();

    let fake = fake_claude();
    let replies = chat_turn_with(
        |f| f(&s),
        &chat,
        channel,
        "me",
        "@Builder draw a tree page",
        &[],
        |_m, _prompt| AgentSpec::for_cli("claude", fake.clone(), "Done. Assumed forest green."),
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(replies.len(), 1);
    let prompt = &replies[0].prompt;
    let block = profile_block(&pilot, &[]);

    assert!(
        !block.contains("ask when something is unclear"),
        "Full access must not tell the Pilot to ask when unclear: {block}"
    );
    assert!(
        !block.contains("Ask before: ."),
        "Full access with no ask_before must not emit an empty Ask before line: {block}"
    );
    assert!(
        prompt.contains("Full access") && prompt.contains("assumed"),
        "Full access prompt must tell the Pilot to decide and state what it assumed: {prompt}"
    );

    assert!(
        !RULES.contains("ask through the ask tool instead of guessing"),
        "whereami RULES must not tell agents to ask instead of guessing: {RULES}"
    );
    assert!(
        RULES.contains("stay inside your mode"),
        "whereami RULES must defer asking to the run's mode, not override it: {RULES}"
    );

    let f = facts(&s, channel, "Builder").unwrap();
    let notice = tools_block(&f, &["approval_ask".to_string()]);
    assert!(
        !notice.contains("before a risky or unclear step"),
        "approval_ask guide must not encourage asking on any unclear step: {notice}"
    );
    assert!(
        notice.contains("answer or approval is required"),
        "approval_ask guide must restrict asks to required answers or approvals: {notice}"
    );

    // Ask first keeps its contract: the prompt says to ask before risky steps, and the run is not marked on its own.
    let ask_first: Teammate = serde_json::from_value(json!({
        "id": "careful",
        "name": "Careful",
        "role": "coding",
        "agent": "claude",
        "permission": "ask_first"
    }))
    .unwrap();
    let ask_block = profile_block(&ask_first, &[]);
    assert!(
        ask_block.contains("Ask first") && ask_block.contains("risky step"),
        "Ask first must still ask before risky steps: {ask_block}"
    );
    assert_eq!(
        Permission::AskFirst.mode(),
        sequence_core::approval::Mode::Ask
    );
    assert_eq!(
        Permission::FullAutonomy.mode(),
        sequence_core::approval::Mode::Skip
    );

    // The enforcement is in the scoped tool, not only in prompt text: without full autonomy the card waits;
    // with it the first option is answered and logged by the same path the harness uses.
    let waiting = Scope {
        thread_id: channel,
        pilot: "mate:builder".into(),
        read_only: false,
        on_its_own: false,
    };
    let asked = s.tool_approval_ask(&waiting, "Publish it?", &[]).unwrap();
    assert!(asked["answer"].is_null(), "Ask first waits for the person");
    let full = Scope {
        on_its_own: true,
        ..waiting.clone()
    };
    let answered = s.tool_approval_ask(&full, "Publish it?", &[]).unwrap();
    assert_eq!(
        answered["answer"], "Approve",
        "Full access answers on its own"
    );
}

/// C3 (walk-1255): Lead's preset and persona prompt do not leak hardcoded demo topics ("pricing, competitors or launch
/// plans") or Pilots that do not exist ("Shipper", "Reviewer").
#[tokio::test]
async fn lead_preset_and_prompt_name_only_pilots_that_exist() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(dir.path().join("sequence.db")).unwrap();
    let presets = s.pilot_defaults().unwrap().presets;
    let lead = presets
        .into_iter()
        .find(|p| p.id == "lead")
        .expect("Lead preset");

    for leaked in [
        "pricing",
        "competitors",
        "launch plans",
        "Shipper",
        "Reviewer",
    ] {
        assert!(
            !lead.job.to_lowercase().contains(&leaked.to_lowercase()),
            "Lead preset job leaked {leaked:?}: {}",
            lead.job
        );
    }

    s.put_teammate(&lead).unwrap();
    let channel = s.create_thread("hi", "claude", None).unwrap();
    let chat = chat_id_of(channel);
    s.add_thread_person(channel, "me", "Max").unwrap();
    s.add_thread_teammate(channel, "lead", "me")
        .unwrap()
        .unwrap();

    let fake = fake_claude();
    let replies = chat_turn_with(
        |f| f(&s),
        &chat,
        channel,
        "me",
        "@Lead hi",
        &[],
        |_m, _prompt| AgentSpec::for_cli("claude", fake.clone(), "Hi."),
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(replies.len(), 1);
    let prompt = &replies[0].prompt;
    for leaked in [
        "pricing",
        "competitors",
        "launch plans",
        "Shipper",
        "Reviewer",
    ] {
        assert!(
            !prompt.to_lowercase().contains(&leaked.to_lowercase()),
            "Lead prompt leaked {leaked:?}: {prompt}"
        );
    }
}

/// C3 migration: a store that already holds Lead's exact legacy demo job is rewritten when opened; an edited job is
/// left alone. Prompt rendering itself no longer rewrites profiles.
#[test]
fn opening_a_store_migrates_only_the_exact_legacy_lead_job() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence.db");
    let legacy = "Research pricing, competitors and launch plans; hand builds to Shipper and checks to Reviewer.";
    {
        let s = Store::open(&path).unwrap();
        let mut lead = lead_mate();
        lead.job = legacy.into();
        s.put_teammate(&lead).unwrap();
        let mut edited = lead_mate();
        edited.id = "lead-copy".into();
        edited.job = "Research pricing for our launch.".into();
        s.put_teammate(&edited).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA user_version=50;").unwrap();
    }
    let migrated = Store::open(&path).unwrap();
    assert_eq!(
        migrated.teammate("lead").unwrap().unwrap().job,
        sequence_core::pilots::LEAD_JOB
    );
    assert_eq!(
        migrated.teammate("lead-copy").unwrap().unwrap().job,
        "Research pricing for our launch.",
        "only the exact legacy preset job is migrated"
    );
}
