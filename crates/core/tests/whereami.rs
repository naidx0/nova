//! The agent workspace contract's "where you are" block (W1): the card per setting, its byte cap, and the stable part.
use sequence_core::context::{setting_note, Setting};
use sequence_core::whereami::{
    render, tools_block, where_you_are, Card, Context, SessionBlock, CARD_MAX, RULES,
};
use sequence_core::Store;

fn store() -> Store {
    Store::memory_db().expect("store")
}

fn ctx() -> Context<'static> {
    Context {
        me: "Iris",
        mode: Some("Ask, ceiling Ask"),
        runs_on: Some("this Mac"),
    }
}

#[test]
fn each_new_setting_has_its_own_line() {
    let notes: Vec<&str> = [Setting::Session, Setting::ChannelThread, Setting::PilotDm]
        .into_iter()
        .map(setting_note)
        .collect();
    for n in &notes {
        assert!(n.starts_with("Setting: "), "{n}");
    }
    assert_eq!(
        notes.iter().collect::<std::collections::HashSet<_>>().len(),
        3,
        "three different lines"
    );
}

#[test]
fn a_session_a_channel_thread_and_a_chat_each_read_their_place() {
    let s = store();
    let chat = s.create_thread("Plain chat", "claude", None).unwrap();
    let lead = s
        .create_thread_as("site-launch", "claude", None, "project", None)
        .unwrap();
    let side = s
        .create_thread_as("signup-form", "claude", Some(lead), "member", None)
        .unwrap();
    let a = where_you_are(&s, chat, &ctx(), true).unwrap();
    assert!(a.contains("- place: chat \"Plain chat\""), "{a}");
    let l = where_you_are(&s, lead, &ctx(), true).unwrap();
    assert!(l.contains("- place: session \"site-launch\""), "{l}");
    let b = where_you_are(&s, side, &ctx(), true).unwrap();
    assert!(
        b.contains("- place: thread \"signup-form\" in site-launch"),
        "{b}"
    );
    assert!(b.contains("- other sessions here: site-launch"), "{b}");
    assert!(l.contains("- other sessions here: signup-form"), "{l}");
    assert!(
        !a.contains("other sessions"),
        "a chat with no siblings lists none: {a}"
    );
    for block in [&a, &b, &l] {
        assert!(
            block.contains("- you: Iris")
                && block.contains("- mode: Ask, ceiling Ask")
                && block.contains("- runs on: this Mac"),
            "{block}"
        );
        assert!(block.contains("- workspace: Personal"), "{block}");
    }
}

#[test]
fn the_tool_guide_makes_novas_page_and_connector_cards_explicit() {
    let facts = sequence_core::whereami::Facts {
        me: "Lead".into(),
        role: "a Pilot",
        folder: Some("/work/codeforge".into()),
        codes_elsewhere: false,
        read_only_pilot: false,
    };
    let tools = vec!["artifact".to_string(), "show".to_string()];
    let block = tools_block(&facts, &tools);
    assert!(
        block.contains("never a provider artifact or scratch file"),
        "{block}"
    );
    assert!(block.contains("tool.<id>"), "{block}");
    assert!(block.contains("sequence://settings/tools/<id>"), "{block}");
}

#[test]
fn the_card_never_passes_its_byte_cap_however_big_the_thread() {
    let long = |i: usize| format!("a-very-long-session-title-number-{i}-with-many-words");
    let card = Card {
        workspace: "W".repeat(300),
        place: "P".repeat(300),
        here: (0..80)
            .map(|i| format!("person-{i}-with-a-long-name"))
            .collect(),
        me: "M".repeat(300),
        mode: Some("X".repeat(300)),
        runs_on: Some("D".repeat(300)),
        others: (0..80).map(long).collect(),
    };
    let r = render(&card);
    assert!(r.len() <= CARD_MAX, "{} bytes", r.len());
    assert!(
        r.contains("and ") && r.contains(" more"),
        "the lists say how many were left out: {r}"
    );
    // Positive control: a small card is not cut.
    let small = render(&Card {
        workspace: "Personal".into(),
        place: "chat \"a\"".into(),
        me: "Iris".into(),
        ..Card::default()
    });
    assert!(
        small.len() < 200 && small.contains("- you: Iris"),
        "{small}"
    );
}

#[test]
fn the_stable_part_is_the_same_bytes_on_every_turn() {
    let s = store();
    let lead = s.create_thread("site-launch", "claude", None).unwrap();
    let side = s
        .create_thread("signup-form", "claude", Some(lead))
        .unwrap();
    let first = where_you_are(&s, side, &ctx(), true).unwrap();
    s.create_thread("billing", "claude", Some(lead)).unwrap();
    let second = where_you_are(&s, side, &ctx(), true).unwrap();
    assert_ne!(first, second, "a new sibling changes the card");
    assert!(
        first.starts_with(RULES) && second.starts_with(RULES),
        "the rules come first"
    );
    let stable = RULES.len();
    assert_eq!(
        &first[..stable],
        &second[..stable],
        "the cacheable prefix is byte-identical"
    );
    assert_eq!(
        where_you_are(&s, side, &ctx(), true),
        where_you_are(&s, side, &ctx(), true),
        "same state, same bytes"
    );
    assert!(where_you_are(&s, 999_999, &ctx(), true).is_none());
}

/// One session's ledger of the block it was sent (W6): the rules and the card once, a changed card
/// alone, and the whole block again after a reset made it a new session.
#[test]
fn a_session_sends_the_block_once_then_only_a_changed_card() {
    let card_a = "Where you are:\n- workspace: A\n";
    let card_b = "Where you are:\n- workspace: B\n";
    let block_a = format!("{RULES}\n\n{card_a}");
    let block_b = format!("{RULES}\n\n{card_b}");
    let mut sent = SessionBlock::default();
    assert_eq!(
        sent.send(&block_a),
        Some(block_a.as_str()),
        "the whole block first"
    );
    assert_eq!(sent.send(&block_a), None, "the same card is not sent again");
    assert_eq!(sent.send(&block_b), Some(card_b), "a changed card alone");
    assert_eq!(sent.send(&block_b), None);
    sent.reset();
    assert_eq!(
        sent.send(&block_b),
        Some(block_b.as_str()),
        "a new session gets the whole block"
    );
    // A block not built by `where_you_are` (no rules) is its own card.
    let mut sent = SessionBlock::default();
    assert_eq!(sent.send("card only"), Some("card only"));
    assert_eq!(sent.send("card only"), None);
    assert_eq!(sent.send(""), None, "nothing to send is nothing sent");
    assert!(sent.send(&block_a).is_some(), "still first send");
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The environment notice: who the agent is by the thread's kind, where (the project folder, this computer), and only
/// the guide lines of tools the run lists; every other listed tool by name.
#[test]
fn the_environment_notice_says_who_where_and_names_only_the_tools_listed() {
    let s = store();
    let chat = s.create_thread("Plain chat", "codex", None).unwrap();
    let coding = s
        .create_thread_as("Tree", "codex", None, "project", Some("/work/tree"))
        .unwrap();
    let pilot = sequence_core::whereami::facts(&s, chat, "Iris").unwrap();
    assert_eq!((pilot.role, pilot.folder.as_deref()), ("a Pilot", None));
    let code = sequence_core::whereami::facts(&s, coding, "").unwrap();
    assert_eq!(code.me, "codex", "an empty name reads the thread's agent");
    assert_eq!(code.role, "the agent of a coding thread");
    let all = names(&["artifact", "delegate", "memory", "show", "thread_child"]);
    let text = sequence_core::whereami::tools_block(&code, &all);
    assert!(
        text.starts_with(
            "You are codex, the agent of a coding thread in Sequence Nova, a desktop app."
        ),
        "{text}"
    );
    assert!(text.contains("in the project folder /work/tree"), "{text}");
    assert!(text.contains("plain prose"), "{text}");
    for tool in ["artifact", "delegate", "show", "thread_child"] {
        assert!(text.contains(&format!("\n- {tool}: ")), "{tool}: {text}");
    }
    assert!(
        !text.contains("approval_ask"),
        "not listed, not named: {text}"
    );
    assert!(text.ends_with("Also: memory."), "{text}");
    // No guide tool at all (a run that lists none): no list, the rest by name.
    let bare = sequence_core::whereami::tools_block(&pilot, &names(&["memory", "repo"]));
    assert!(!bare.contains("\n- "), "{bare}");
    assert!(bare.contains("a Pilot in Sequence Nova"), "{bare}");
    assert!(bare.ends_with("Also: memory, repo."), "{bare}");
}

/// Every tool the guide names is one the harness serves to a run that has it (a lead in a thread with every host
/// capability), so a renamed or removed tool fails here instead of leaving a stale line in every agent's prompt.
#[test]
fn every_guide_tool_is_served_by_the_harness() {
    use seq_mcp::{served_names, Caps, DEFAULT_MAX_DEPTH};
    let caps = Caps {
        browser: true,
        computer: true,
        teammate: true,
        worktree: true,
        ask_tools: true,
        chats: true,
        brain: true,
        corpus: true,
        ..Caps::default()
    };
    let served = served_names(0, DEFAULT_MAX_DEPTH, caps, Some(false));
    for (tool, text) in sequence_core::whereami::GUIDE {
        assert!(
            served.iter().any(|s| s == tool),
            "{tool} is not served: {served:?}"
        );
        assert!(!text.is_empty());
    }
    // Negative control: a name the harness does not serve is not found by the same check.
    assert!(!served.iter().any(|s| s == "page_open"));
}

/// A Pilot's page must not come out in a serif, cream design of its own. Every page a Pilot makes
/// follows the brand: the notice every run reads says a page wears Nova's look and brings no fonts or colours of its
/// own, and `show` help says the same, a design the person or the project asked for still winning.
#[test]
fn a_pilots_pages_keep_novas_look_unless_another_was_asked_for() {
    let facts = sequence_core::whereami::Facts {
        me: "Lead".into(),
        role: "a Pilot",
        folder: None,
        codes_elsewhere: false,
        read_only_pilot: false,
    };
    let block = tools_block(&facts, &["artifact".to_string()]);
    assert!(
        block.contains("Nova's look")
            && block.contains("no fonts, colours, backgrounds or page widths of its own"),
        "{block}"
    );
    let help = sequence_core::artifacts::artifact_style_help();
    assert!(
        help.contains("set no fonts, colours, backgrounds or page widths of your own"),
        "{help}"
    );
    assert!(
        help.contains("what the person asked for") && help.contains("project"),
        "the asked-for design still wins: {help}"
    );
}

/// Coding tasks route to coding threads wherever they start: a Pilot's own chat is told in one
/// plain line that code changes go to a coding thread through delegate; a coding thread is not.
#[test]
fn a_pilots_own_chat_is_told_code_changes_go_to_a_coding_thread_and_a_coding_thread_is_not() {
    let s = store();
    let own = s
        .create_thread_as("Lead", "claude", None, "chat", Some("/work/site"))
        .unwrap();
    s.set_kv(&sequence_core::teammates::dm_thread_key(own), "lead")
        .unwrap();
    let coding = s
        .create_thread_as("Fix login", "claude", Some(own), "chat", Some("/work/site"))
        .unwrap();
    let tools = vec!["delegate".to_string()];
    let pilot = sequence_core::whereami::facts(&s, own, "mate:lead").unwrap();
    assert!(pilot.codes_elsewhere);
    let block = tools_block(&pilot, &tools);
    assert_eq!(
        block
            .matches(sequence_core::whereami::CODES_ELSEWHERE_LINE)
            .count(),
        1,
        "{block}"
    );
    let work = sequence_core::whereami::facts(&s, coding, "claude").unwrap();
    assert!(!work.codes_elsewhere);
    assert!(!tools_block(&work, &tools).contains("never change it"));
}

/// "Fixed the typo... The work is in a coding thread." does not belong in a channel: the handoff is not narrated
/// there. The card under the answer already says where the work is, so a Pilot that hands code
/// off is told to answer with what changed and never narrate the handoff; a coding thread is told nothing of it.
#[test]
fn a_pilot_that_hands_code_off_answers_without_narrating_the_handoff() {
    let s = store();
    let own = s
        .create_thread_as("Lead", "claude", None, "chat", Some("/work/site"))
        .unwrap();
    s.set_kv(&sequence_core::teammates::dm_thread_key(own), "lead")
        .unwrap();
    let coding = s
        .create_thread_as("Fix login", "claude", Some(own), "chat", Some("/work/site"))
        .unwrap();
    let tools = vec!["delegate".to_string()];
    let said = |block: &str| block.contains("never say where the work is");
    let pilot = tools_block(
        &sequence_core::whereami::facts(&s, own, "mate:lead").unwrap(),
        &tools,
    );
    assert!(said(&pilot), "{pilot}");
    assert!(pilot.contains("answer with what changed"), "{pilot}");
    let work = tools_block(
        &sequence_core::whereami::facts(&s, coding, "claude").unwrap(),
        &tools,
    );
    assert!(
        !said(&work),
        "control: a coding thread does the work and says nothing of a handoff: {work}"
    );
}

/// A read-only Pilot's children are read-only (a Pilot's limits only add down its tree), so telling it to hand each
/// code change to a coding thread with `delegate` sends it into a refusal every time. Its notice says it reads and
/// names what should change instead; a plain non-coding chat keeps the hand-off line, since its coding child may write.
#[test]
fn a_read_only_pilot_is_not_told_to_hand_code_off_but_a_plain_chat_still_is() {
    use sequence_core::pilots::Permission;
    let s = store();
    let tools: Vec<String> = Vec::new();
    let mut notices = Vec::new();
    for (id, permission) in [
        ("scout", Some(Permission::ReadOnly)),
        ("lead", Some(Permission::FullAutonomy)),
    ] {
        let mut mate: sequence_core::teammates::Teammate =
            serde_json::from_value(serde_json::json!({"id": id, "name": id, "agent": "claude"}))
                .unwrap();
        mate.pilot.permission = permission;
        s.put_teammate(&mate).unwrap();
        let chat = s
            .create_thread_as(id, "claude", None, "chat", Some("/work/site"))
            .unwrap();
        s.set_kv(&sequence_core::teammates::dm_thread_key(chat), id)
            .unwrap();
        let facts = sequence_core::whereami::facts(&s, chat, &format!("mate:{id}")).unwrap();
        assert!(facts.codes_elsewhere, "{id} is in its own chat");
        notices.push(tools_block(&facts, &tools));
    }
    let (read_only, plain) = (&notices[0], &notices[1]);
    assert!(
        !read_only.contains("delegate")
            && !read_only.contains("coding thread")
            && !read_only.contains(sequence_core::whereami::CODES_ELSEWHERE_LINE),
        "a read-only Pilot has no hand-off line: {read_only}"
    );
    assert!(
        read_only.contains(sequence_core::whereami::READ_ONLY_PILOT_LINE)
            && sequence_core::whereami::READ_ONLY_PILOT_LINE.contains("say what should change"),
        "{read_only}"
    );
    assert!(
        plain.contains(sequence_core::whereami::CODES_ELSEWHERE_LINE),
        "control: a Pilot whose coding child may write keeps the hand-off: {plain}"
    );
}
