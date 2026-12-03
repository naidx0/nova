use sequence_core::approval::Mode;
use sequence_core::resume::{
    resume_decision, Resumable, ResumeDecision, ResumeOffer, ResumeOrigin,
};
use sequence_core::store::Store;

fn rec(agent: &str, account: &str, cwd: &str, sid: &str) -> Resumable {
    Resumable {
        agent: agent.into(),
        account_id: account.into(),
        cwd: cwd.into(),
        config_id: "persona-a".into(),
        session_id: sid.into(),
    }
}

#[test]
fn a_session_resumes_only_on_the_agent_account_and_folder_it_was_made_on() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-a").unwrap(),
        None
    );
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-1")
    );
    // A switch of account, agent or folder never resumes the other one's session.
    assert_eq!(
        s.resume_for(t, "claude", "a2", "/p", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.resume_for(t, "codex", "a1", "/p", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/q", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-b").unwrap(),
        None
    );
    // Another thread has its own record.
    assert_eq!(
        s.resume_for(t + 1, "claude", "a1", "/p", "persona-a")
            .unwrap(),
        None
    );
}

#[test]
fn clearing_forgets_the_session_and_an_empty_id_is_not_kept() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    s.clear_resume(t).unwrap();
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-a").unwrap(),
        None
    );
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "")).unwrap();
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-a").unwrap(),
        None
    );
}

#[test]
fn taking_a_resume_consumes_it_even_when_the_identity_does_not_match() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    assert_eq!(
        s.take_resume(t, "claude", "a1", "/p", "persona-b").unwrap(),
        None
    );
    assert_eq!(
        s.take_resume(t, "claude", "a1", "/p", "persona-a").unwrap(),
        None
    );

    s.record_resume(t, &rec("claude", "a1", "/p", "sid-2"))
        .unwrap();
    assert_eq!(
        s.take_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-2")
    );
    assert_eq!(
        s.take_resume(t, "claude", "a1", "/p", "persona-a").unwrap(),
        None
    );
}

#[test]
fn disabling_resume_during_a_fresh_turn_cannot_reuse_an_older_session_after_reenable() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "codex", None).unwrap();
    s.record_resume(t, &rec("codex", "a1", "/p", "sid-before-disable"))
        .unwrap();

    // Starting while disabled invalidates the prior record. The fresh turn is not recorded by
    // the pump, so enabling the setting later must still start from packed history.
    s.clear_resume(t).unwrap();
    assert_eq!(
        s.resume_for(t, "codex", "a1", "/p", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.take_resume(t, "codex", "a1", "/p", "persona-a").unwrap(),
        None
    );
}

#[test]
fn legacy_records_without_a_configuration_fingerprint_are_consumed() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "codex", None).unwrap();
    s.set_kv(&format!("resume.{t}"), "codex\ta1\t/p\tlegacy-session")
        .unwrap();
    assert_eq!(
        s.take_resume(t, "codex", "a1", "/p", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.resume_for(t, "codex", "a1", "/p", "persona-a").unwrap(),
        None
    );
}

#[test]
fn a_peer_asking_to_resume_is_always_a_held_prompt() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        assert_eq!(
            resume_decision(ResumeOrigin::Peer, mode),
            ResumeDecision::HeldPrompt,
            "{mode:?}"
        );
    }
}

#[test]
fn an_owner_in_ask_mode_is_asked() {
    assert_eq!(
        resume_decision(ResumeOrigin::Owner, Mode::Ask),
        ResumeDecision::Ask
    );
}

#[test]
fn an_owner_in_auto_mode_runs() {
    assert_eq!(
        resume_decision(ResumeOrigin::Owner, Mode::Auto),
        ResumeDecision::Run
    );
}

#[test]
fn an_owner_in_skip_mode_runs() {
    assert_eq!(
        resume_decision(ResumeOrigin::Owner, Mode::Skip),
        ResumeDecision::Run
    );
}

#[test]
fn a_running_thread_has_no_resume_offer() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    s.set_status(t, "running").unwrap();
    assert_eq!(s.resume_offer(t).unwrap(), None);
}

#[test]
fn an_offer_does_not_consume_the_record() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-1"))
        .unwrap();
    assert_eq!(
        s.resume_offer(t).unwrap(),
        Some(ResumeOffer {
            thread_id: t,
            agent: "claude".into(),
            cwd: "/p".into(),
        })
    );
    assert_eq!(
        s.resume_for(t, "claude", "a1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-1")
    );
}

/// Context handoff, switching back: a chat turn on another seat (agent and account) sets the first seat's session
/// aside instead of consuming it, so the first agent resumes its own session when the person picks it again.
#[test]
fn a_chat_open_on_another_seat_keeps_the_first_seats_session_for_the_way_back() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-claude"))
        .unwrap();
    assert_eq!(
        s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
            .unwrap(),
        None,
        "gemini has no session of its own yet"
    );
    s.record_resume(t, &rec("gemini", "g1", "/p", "sid-gemini"))
        .unwrap();
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-claude"),
        "back on claude: its own session"
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap(),
        None,
        "taken once"
    );
    assert_eq!(
        s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-gemini"),
        "gemini's was set aside in turn"
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a2", "/p", "persona-a")
            .unwrap(),
        None,
        "another account home is another seat"
    );
}

#[test]
fn a_set_aside_session_resumes_only_on_its_folder_and_configuration_and_is_taken_either_way() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-claude"))
        .unwrap();
    assert_eq!(
        s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
            .unwrap(),
        None
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-b")
            .unwrap(),
        None,
        "another configuration never resumes it"
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap(),
        None,
        "and the mismatch consumed it"
    );
}

#[test]
fn clearing_forgets_the_sessions_set_aside_too() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-claude"))
        .unwrap();
    s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
        .unwrap();
    s.clear_resume(t).unwrap();
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap(),
        None
    );
}

/// A failover's open still consumes whatever record it finds: the agent a limit moved the turn from never resumes a
/// session that missed the rest of that turn.
#[test]
fn a_failover_open_still_consumes_another_seats_session() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-claude"))
        .unwrap();
    assert_eq!(
        s.take_resume(t, "codex", "c1", "/p", "persona-a").unwrap(),
        None
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap(),
        None
    );
}

/// A seat's session that ended without an id (or failed) is forgotten alone: the session another seat set aside still
/// resumes when the person picks that seat again.
#[test]
fn a_seats_lost_session_is_forgotten_alone_and_the_ones_set_aside_stay() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_resume(t, &rec("claude", "a1", "/p", "sid-claude"))
        .unwrap();
    s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
        .unwrap();
    s.record_resume(t, &rec("gemini", "g1", "/p", "sid-gemini"))
        .unwrap();
    s.record_resume(t, &rec("gemini", "g1", "/p", "")).unwrap();
    assert_eq!(
        s.take_seat_resume(t, "gemini", "g1", "/p", "persona-a")
            .unwrap(),
        None,
        "its own session is forgotten"
    );
    assert_eq!(
        s.take_seat_resume(t, "claude", "a1", "/p", "persona-a")
            .unwrap()
            .as_deref(),
        Some("sid-claude"),
        "the first seat's session stays"
    );
}
