//! Review repros for next-wave (fb6780d..b0c2838). Each test states the expected behaviour; a
//! failure is the bug.
use sequence_core::context::{pack, pack_handoff};
use sequence_core::failover::is_limit_message;
use sequence_core::group::{AgentOrigin, Attribution, ChatMember};
use sequence_core::Store;

/// The OpenAI API's own wording for a transient TPM/RPM 429, which Codex surfaces as a final
/// `error` notification (willRetry false) once its retries are spent. It is a rate limit, not an
/// exhausted plan, and the module doc says "A transient 429 is not a usage limit".
#[test]
fn a_transient_rate_limit_is_not_a_usage_limit() {
    for no in [
        "Rate limit reached for gpt-5 in organization org-abc on tokens per min (TPM): Limit 30000, Used 29000, Requested 2400. Please try again in 2.8s.",
        "stream error: Rate limit reached for requests",
        "Context limit reached",
    ] {
        assert!(!is_limit_message(no), "classified as plan exhaustion: {no}");
    }
}

/// `run_agent` (app/src-tauri/src/lib.rs:334-335) passes the already *packed* prompt as the
/// handoff's `user` text, then `pack_handoff` packs memory and history around it again. On a long
/// thread with some memory, memory (counted twice) plus the packed prompt exceed the budget, the
/// packed prompt is dropped as one oversized "history" line, and the next agent gets only memory,
/// the partial reply and "continue": never the request itself.
#[test]
fn handoff_built_the_way_run_agent_builds_it_keeps_the_request() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    // Some harness memory (packed twice by the wiring) and more history than the 24k budget.
    for k in 0..20 {
        s.remember("workspace", &format!("fact{k}"), &"m".repeat(400), "claude")
            .unwrap();
    }
    for i in 0..100 {
        let body = format!("message {i} {}", "x".repeat(1200));
        s.add_message(t, if i % 2 == 0 { "user" } else { "agent" }, "text", &body)
            .unwrap();
    }
    let mem = s.recall("", 50).unwrap();
    let hist = s.messages(t, 0, 500).unwrap();
    let request = "refactor the parser";
    // lib.rs: `let prompt = packed.prompt.clone(); lv.failover(mem, hist, prompt.clone())`
    let packed = pack(&mem, &hist, request, 24_000);
    let handoff = pack_handoff(
        &mem,
        &hist,
        &packed.prompt,
        "Claude",
        "Step 1 done.",
        24_000,
    );
    eprintln!(
        "packed {} tokens ({} dropped); handoff {} tokens ({} dropped)",
        packed.tokens, packed.dropped, handoff.tokens, handoff.dropped
    );
    assert!(
        handoff.prompt.contains(request),
        "the interrupted request is missing from the handoff ({} tokens, {} dropped)",
        handoff.tokens,
        handoff.dropped
    );
}

/// Same wiring on a short thread: the history and the request are sent twice.
#[test]
fn handoff_built_the_way_run_agent_builds_it_has_no_duplicate_history() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "earlier question")
        .unwrap();
    s.add_message(t, "agent", "text", "earlier answer").unwrap();
    let mem = s.recall("", 50).unwrap();
    let hist = s.messages(t, 0, 500).unwrap();
    let packed = pack(&mem, &hist, "refactor the parser", 24_000);
    let handoff = pack_handoff(&mem, &hist, &packed.prompt, "Claude", "", 24_000);
    assert_eq!(
        handoff.prompt.matches("earlier question").count(),
        1,
        "{}",
        handoff.prompt
    );
    assert_eq!(handoff.prompt.matches("refactor the parser").count(), 1);
}

/// `thread_messages` (lib.rs:79-90) returns `messages(thread_id, 0, limit)`: the OLDEST `limit`
/// rows. Every Codex text delta is its own row, so a long thread loses its newest messages when the
/// Overview reopens it.
#[test]
fn reopening_a_long_thread_shows_its_newest_message() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "codex", None).unwrap();
    let mut last = 0;
    for i in 0..2100 {
        last = s
            .add_message(
                t,
                "agent",
                "text",
                &format!("{{\"type\":\"text\",\"delta\":\"d{i}\"}}"),
            )
            .unwrap();
    }
    // What the command does with its default limit.
    let shown = s.messages(t, 0, 2000).unwrap();
    assert_eq!(
        shown.last().map(|m| m.id),
        Some(last),
        "newest message missing"
    );
}

/// The UI gives a person the id of the lowercased typed text (`personFromText("Claude")` is id
/// "claude") and the lead agent the id of its provider ("claude"). `add_chat_member` upserts across
/// kinds, so adding that person silently turns the agent into a person, and the agent's usage is
/// then billed to a "person" called claude.
#[test]
fn a_person_with_an_agents_id_does_not_replace_the_agent_or_take_its_bill() {
    let s = Store::memory_db().unwrap();
    s.create_chat("c1", "Team").unwrap();
    s.add_chat_member("c1", &ChatMember::person("me", "Me"))
        .unwrap();
    s.add_chat_member(
        "c1",
        &ChatMember::agent(
            "claude",
            "Claude Code",
            "claude",
            AgentOrigin::AddedBy { by: "me".into() },
        ),
    )
    .unwrap();
    // The viewer types "Claude" into the people field.
    let _ = s.add_chat_member("c1", &ChatMember::person("claude", "Claude"));
    let who = s
        .record_chat_usage("c1", "claude", "d1", 1, 1000, 100, 0)
        .unwrap();
    assert_eq!(
        who,
        Attribution::Person { id: "me".into() },
        "agent usage billed to {who:?}"
    );
}
