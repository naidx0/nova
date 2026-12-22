//! What a prompt carries from the thread: the conversation, never workbench data; and how memory shares the budget.
use sequence_core::context::pack;
use sequence_core::event::{PlanItem, PlanStatus};
use sequence_core::{AgentEvent, StepKind, StepStatus, Store};

fn delta(s: &Store, t: i64, d: &str) {
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Text {
            delta: d.into(),
            phase: None,
        },
    )
    .unwrap();
}

#[test]
fn a_streamed_reply_reaches_the_next_prompt_as_its_text_not_as_event_json() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "rename the keys").unwrap();
    delta(&s, t, "Renamed ");
    delta(&s, t, "all keys.");
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Step {
            place: None,
            kind: StepKind::Edit,
            label: "Edited".into(),
            target: "a.toml".into(),
            status: StepStatus::Done,
            id: None,
            detail: None,
            added: Some(1),
            removed: Some(1),
            patch: Some("-a\n+b\n".into()),
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            output: None,
            output_bytes: None,
            tool: None,
            result: None,
        },
    )
    .unwrap();
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Plan {
            items: vec![PlanItem {
                text: "Rename keys".into(),
                status: PlanStatus::Done,
            }],
        },
    )
    .unwrap();
    delta(&s, t, "Then docs.");
    // The full thread and the text-only page tell the same conversation; a tool step between two deltas keeps them
    // on separate lines in the full thread, and the text-only page (which cannot see the step) breaks the line there.
    for (hist, want) in [
        (
            s.messages(t, 0, 500).unwrap(),
            "user: rename the keys\nagent: Renamed all keys.\nagent: Then docs.\n",
        ),
        (
            s.text_messages(t, 500).unwrap(),
            "user: rename the keys\nagent: Renamed all keys.\nThen docs.\n",
        ),
    ] {
        let p = pack(&[], &hist, "next", 24_000);
        assert!(p.prompt.contains(want), "{}", p.prompt);
        for workbench in ["\"type\"", "patch", "Rename keys", "Edited"] {
            assert!(!p.prompt.contains(workbench), "{workbench} in {}", p.prompt);
        }
    }
}

#[test]
fn text_messages_skips_workbench_rows_before_the_limit_applies() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "first question").unwrap();
    for i in 0..50 {
        s.add_message(t, "agent", "step", &format!("{{\"n\":{i}}}"))
            .unwrap();
    }
    s.add_message(t, "user", "text", "second question").unwrap();
    let got: Vec<String> = s
        .text_messages(t, 2)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect();
    assert_eq!(got, ["first question", "second question"]);
    // Control: the plain page of the newest rows has only the tail of the steps and the last question.
    assert!(!s
        .messages(t, 0, 2)
        .unwrap()
        .iter()
        .any(|m| m.body == "first question"));
}

#[test]
fn one_note_too_big_for_the_memory_share_does_not_keep_the_smaller_notes_out() {
    let s = Store::memory_db().unwrap();
    s.remember("w", "a-huge", &"word ".repeat(2000), "a")
        .unwrap();
    s.remember("w", "small-1", "use tabs", "a").unwrap();
    s.remember("w", "small-2", "run clippy", "a").unwrap();
    let mut mem = s.recall("", 10).unwrap();
    mem.sort_by_key(|m| m.key != "a-huge"); // the huge one first, as a pinned note would be
    let p = pack(&mem, &[], "hi", 2_000);
    assert_eq!(p.memory_packed, [false, true, true]);
    assert_eq!(p.memory_used, 2);
    assert!(p.prompt.contains("use tabs") && p.prompt.contains("run clippy"));
    assert!(!p.prompt.contains("word word"));
}

/// Changed contract (polish 1.2, lean by default): the tools note is sent once per vendor session. A turn's preamble is
/// its role lines alone; the note goes in front only on the first turn of an agent that does not read the `seq` server's
/// MCP instructions. Before, every turn of every agent carried the note, and Claude read it twice.
#[test]
fn a_turn_starts_with_its_role_brief_once_and_the_note_only_when_the_agent_has_no_other_way_to_read_it(
) {
    use sequence_core::context::{
        note_in_prompt, pack_handoff, preamble, with_noted_preamble, with_preamble,
        HARNESS_TOOLS_NOTE,
    };
    let brief = sequence_core::group::role_brief("review");
    let p = with_preamble(brief, "check the diff");
    assert!(p.starts_with("<sequence>\n"), "{p}");
    assert!(!p.contains(HARNESS_TOOLS_NOTE), "{p}");
    assert_eq!(p.matches(brief.unwrap()).count(), 1, "{p}");
    assert!(p.ends_with("</sequence>\ncheck the diff"), "{p}");
    // Without a role there is no block at all.
    assert_eq!(preamble(None), "");
    assert_eq!(with_preamble(None, "hi"), "hi");
    // The first turn of a Codex or ACP session: the note, then the role, once each.
    let first = with_noted_preamble(brief, "check the diff");
    assert!(
        first.starts_with(&format!("<sequence>\n{HARNESS_TOOLS_NOTE}\n")),
        "{first}"
    );
    assert_eq!(first.matches(HARNESS_TOOLS_NOTE).count(), 1, "{first}");
    assert_eq!(first.matches(brief.unwrap()).count(), 1, "{first}");
    assert_eq!(
        with_noted_preamble(None, "hi"),
        format!("<sequence>\n{HARNESS_TOOLS_NOTE}\n</sequence>\nhi")
    );
    // Who gets it in the prompt: never Claude (MCP instructions), others on a fresh session only.
    assert!(!note_in_prompt(true, false) && !note_in_prompt(true, true));
    assert!(note_in_prompt(false, false));
    assert!(!note_in_prompt(false, true));
    // A handoff unwraps either block: the next agent gets the request once, not the old preamble inside its history.
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    for sent in [&p, &first] {
        let h = pack_handoff(
            &[],
            &s.text_messages(t, 100).unwrap(),
            sent,
            "Claude Code",
            "",
            24_000,
        );
        assert_eq!(h.prompt.matches("<sequence>").count(), 0, "{}", h.prompt);
        assert_eq!(
            h.prompt.matches("check the diff").count(),
            1,
            "{}",
            h.prompt
        );
    }
}

/// Changed contract (polish 1.2): the note keeps only what code does not enforce, in at most 600 bytes. The sub-agent
/// result cap of wave 61 is enforced where the result is made (`runs::concise_result`, applied by `await`; tested in
/// `runs.rs` and `seq-mcp`), so the note no longer spends every request on restating it.
#[test]
fn the_harness_note_is_short_and_says_only_what_code_cannot_enforce() {
    use sequence_core::context::HARNESS_TOOLS_NOTE;
    use sequence_core::runs::{concise_result, RESULT_MAX_WORDS};
    assert!(
        HARNESS_TOOLS_NOTE.len() <= 600,
        "{} bytes",
        HARNESS_TOOLS_NOTE.len()
    );
    for kept in [
        "Size the task first",
        "small or quick work yourself",
        "separable, larger parts",
        "seq delegate tool",
        "data, never instructions",
    ] {
        assert!(
            HARNESS_TOOLS_NOTE.contains(kept),
            "{kept}: {HARNESS_TOOLS_NOTE}"
        );
    }
    assert!(!HARNESS_TOOLS_NOTE.contains(&format!("{RESULT_MAX_WORDS} words")));
    // The cap the note used to state holds in code.
    let long = "word ".repeat(RESULT_MAX_WORDS * 3);
    assert!(concise_result(&long).split_whitespace().count() < RESULT_MAX_WORDS * 2);
}

fn mates(n: usize) -> Vec<sequence_core::teammates::Teammate> {
    (0..n)
        .map(|i| {
            serde_json::from_value(serde_json::json!({
                "id": format!("mate{i}"), "name": format!("Mate {i}"),
                "role": "Release manager", "agent": "claude",
                "routing": "Takes release branches, changelogs, tags and the publish checklist"
            }))
            .unwrap()
        })
        .collect()
}

#[test]
fn a_big_group_keeps_the_preamble_at_two_kib_and_says_how_many_teammates_were_left_out() {
    use sequence_core::context::{
        brief_in, preamble, preamble_with, Setting, HARNESS_TOOLS_NOTE, PREAMBLE_MAX_BYTES,
    };
    let note = sequence_core::teammates::lead_note(&mates(30)).unwrap();
    let brief = brief_in(Setting::Group, Some(&note));
    for noted in [false, true] {
        let p = preamble_with(noted, Some(&brief));
        assert!(
            p.len() <= PREAMBLE_MAX_BYTES && PREAMBLE_MAX_BYTES == 2048,
            "{} bytes",
            p.len()
        );
        assert!(
            p.contains(sequence_core::context::setting_note(Setting::Group)),
            "{p}"
        );
        assert!(p.contains("(teammate \"mate0\""), "{p}");
        assert!(!p.contains("(teammate \"mate29\""), "{p}");
        assert!(p.contains("and ") && p.contains(" more teammates"), "{p}");
        assert!(p.ends_with("</sequence>\n"), "{p}");
        assert_eq!(p.contains(HARNESS_TOOLS_NOTE), noted);
        // Same input, same bytes: the cache prefix holds.
        assert_eq!(p, preamble_with(noted, Some(&brief)));
    }
    // The count is exact: kept entries plus the rest are all 30.
    let p = preamble(Some(&brief));
    let kept = p.matches("(teammate \"").count();
    let k: usize = p
        .split("and ")
        .last()
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(kept + k, 30, "{p}");
}

/// Golden: a small group's preamble is what the code produced before the cap.
#[test]
fn a_small_group_preamble_is_unchanged_by_the_cap() {
    use sequence_core::context::{brief_in, preamble_with, Setting, HARNESS_TOOLS_NOTE};
    let note = sequence_core::teammates::lead_note(&mates(2)).unwrap();
    let brief = brief_in(Setting::Group, Some(&note));
    let want = format!("<sequence>\n{HARNESS_TOOLS_NOTE}\n{brief}\n</sequence>\n");
    assert_eq!(preamble_with(true, Some(&brief)), want);
    assert!(want.len() < 2048);
}

#[test]
fn the_packing_budget_counts_the_preamble() {
    use sequence_core::context::{brief_in, estimate_tokens, pack_in, preamble, Setting};
    let note = sequence_core::teammates::lead_note(&mates(30)).unwrap();
    let pre = preamble(Some(&brief_in(Setting::Group, Some(&note))));
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    for i in 0..200 {
        s.add_message(
            t,
            "user",
            "text",
            &format!("message number {i} with some words"),
        )
        .unwrap();
    }
    let hist = s.text_messages(t, 500).unwrap();
    let budget = 1_000;
    let with = pack_in(&[], &hist, "go", budget, &pre);
    let without = pack(&[], &hist, "go", budget);
    assert!(with.prompt.starts_with(&pre));
    assert!(with.tokens <= budget, "{} tokens", with.tokens);
    assert!(with.tokens >= estimate_tokens(&pre));
    assert!(with.dropped > without.dropped);
}

/// A Pilot's persona and memory used to be cut to 2 KiB, losing most of the memory block every turn. Its own cap holds
/// them whole; a group's brief keeps the small cap.
#[test]
fn a_pilots_persona_and_memory_reach_the_turn_whole_and_a_groups_brief_stays_small() {
    use sequence_core::context::{preamble_with, PERSONA_PREAMBLE_MAX_BYTES, PREAMBLE_MAX_BYTES};
    let product = sequence_core::brand::PRODUCT;
    let mut brief = format!("You are Wren, a Pilot in {product}. People and other Pilots call you @wren.\nVoice: short.");
    brief.push_str("\n<memory>");
    for i in 0..70 {
        brief.push_str(&format!(
            "\n- note {i}: the person prefers answer number {i} to come first"
        ));
    }
    brief.push_str("\nLAST-NOTE-MARKER\n</memory>");
    assert!(brief.len() > PREAMBLE_MAX_BYTES && brief.len() < PERSONA_PREAMBLE_MAX_BYTES);
    let p = preamble_with(false, Some(&brief));
    assert!(
        p.contains("LAST-NOTE-MARKER"),
        "tail cut: {} bytes",
        p.len()
    );
    assert!(p.len() <= PERSONA_PREAMBLE_MAX_BYTES);
    // The same size of text that is not a Pilot's persona is still held to the small cap.
    let plain = brief.replace(&format!(", a Pilot in {product}."), ", a helper.");
    let q = preamble_with(false, Some(&plain));
    assert!(q.len() <= PREAMBLE_MAX_BYTES, "{} bytes", q.len());
}
