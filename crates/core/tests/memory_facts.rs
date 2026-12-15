//! Memory holds facts worked out from a conversation, not copies of its lines (`memfacts`). The model's answer is
//! scripted here (the cheap model is the CLI's, run by the app: `seq-shell` tests run the fake one); everything the core
//! decides with it is checked: what it is asked, what it keeps, what it updates, forgets or drops, and where each fact
//! came from.
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::memlayers::{Layer, MemOpts, NoteFilter, Origin, Place, Who};
use sequence_core::Store;

/// A chat of the person (shown as Mira) and one Pilot (Rook), with no project folder.
fn chat(s: &Store) -> i64 {
    let t = s.create_thread("Meal kit", "claude", None).unwrap();
    let id = sequence_core::groupchat::chat_id_of(t);
    s.create_chat(&id, "Meal kit").unwrap();
    s.add_chat_member(&id, &ChatMember::person("me", "Mira"))
        .unwrap();
    let by = AgentOrigin::AddedBy { by: "me".into() };
    s.add_chat_member(&id, &ChatMember::agent("rook", "Rook", "claude", by))
        .unwrap();
    t
}

fn say(s: &Store, t: i64, person: bool, text: &str) -> i64 {
    if person {
        s.add_message_by(t, "user", "text", text, Some("me"))
            .unwrap()
    } else {
        s.add_message_by(t, "assistant", "text", text, Some("rook"))
            .unwrap()
    }
}

fn notes(s: &Store) -> Vec<sequence_core::memlayers::Note> {
    s.mem_notes("me", &NoteFilter::default()).unwrap()
}

/// The exchange that showed raw lines on the Memory page: the person's brief and the Pilot's look-up.
fn exchange(s: &Store, t: i64) -> (i64, i64) {
    let a = say(s, t, true, "you are working on research for a recipe planner inside a meal kit app, built in Swift. google tidbite.io");
    let b = say(
        s,
        t,
        false,
        "Let me look up tidbite.io. Found it: https://tidbite.io is a recipe hosting company.",
    );
    (a, b)
}

#[test]
fn a_conversation_leaves_typed_facts_with_where_they_came_from_never_its_lines() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    let (a, b) = exchange(&s, t);
    let ask = s.mem_facts_ask(t).unwrap().expect("a new exchange is read");
    // The model reads the exchange, numbered, each line with who said it.
    assert!(
        ask.prompt
            .contains("1 Mira (person): you are working on research"),
        "{}",
        ask.prompt
    );
    assert!(
        ask.prompt
            .contains("2 Rook (Pilot): Let me look up tidbite.io"),
        "{}",
        ask.prompt
    );
    let raw = "project | Recipe planner research | The work is research for a recipe planner inside a meal kit app, built in Swift. | 1\n\
               reference | tidbite.io | https://tidbite.io is a recipe hosting company the person asked about. | 1, 2";
    let learned = s.mem_facts_apply(&ask, raw).unwrap();
    assert_eq!(learned.added.len(), 2, "{learned:?}");
    let all = notes(&s);
    assert_eq!(
        all.len(),
        2,
        "two facts, no copied line: {:?}",
        all.iter().map(|n| &n.entry.text).collect::<Vec<_>>()
    );
    let project = all
        .iter()
        .find(|n| n.entry.kind == "project")
        .expect("the project fact");
    assert_eq!(project.entry.topic, "Recipe planner research");
    assert!(project.entry.reviewed, "the person said it: trusted");
    // Provenance: the chat (its label), the turn (the person's line) and the Pilot of the exchange.
    assert_eq!(project.entry.origin.kind, "chat");
    assert_eq!(project.entry.origin.reference, t.to_string());
    assert_eq!(project.entry.origin.label, "# Meal kit");
    assert_eq!(project.from_turn, Some(a));
    assert_eq!(project.from_pilot.as_deref(), Some("Rook"));
    let reference = all
        .iter()
        .find(|n| n.entry.kind == "reference")
        .expect("the reference fact");
    assert_eq!(reference.from_turn, Some(a), "the person's line leads: {b}");
    for n in &all {
        assert!(
            !n.entry.text.starts_with("Mira:") && !n.entry.text.starts_with("Rook:"),
            "{}",
            n.entry.text
        );
    }
    // The exchange is read once: nothing new, nothing to ask.
    assert!(s.mem_facts_ask(t).unwrap().is_none());
}

#[test]
fn a_turn_with_nothing_worth_keeping_writes_nothing() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "hi");
    say(&s, t, false, "Hi! What would you like to work on?");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s.mem_facts_apply(&ask, "none").unwrap();
    assert!(learned.added.is_empty() && learned.updated.is_empty() && learned.forgotten.is_empty());
    assert!(notes(&s).is_empty());
    // An answer that is not facts at all is nothing too.
    say(&s, t, true, "thanks");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(
        &ask,
        "Sure, here is what I found in the chat: nothing much.",
    )
    .unwrap();
    assert!(notes(&s).is_empty());
    assert!(s.mem_facts_ask(t).unwrap().is_none(), "read once");
}

#[test]
fn a_known_fact_is_updated_never_copied() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "I prefer short answers.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(
        &ask,
        "user | Short answers | The person prefers short answers. | 1",
    )
    .unwrap();
    // The next exchange is asked with the facts already known, by name, so the model can say which one changed.
    say(&s, t, true, "Short answers, and put the code first.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    assert!(
        ask.prompt
            .contains("user | Short answers | The person prefers short answers."),
        "{}",
        ask.prompt
    );
    let learned = s
        .mem_facts_apply(
            &ask,
            "user | short answers | The person prefers short answers with the code first. | 1",
        )
        .unwrap();
    assert_eq!(
        (learned.added.len(), learned.updated.len()),
        (0, 1),
        "{learned:?}"
    );
    let live = notes(&s);
    assert_eq!(
        live.len(),
        1,
        "{:?}",
        live.iter().map(|n| &n.entry.text).collect::<Vec<_>>()
    );
    assert_eq!(
        live[0].entry.text,
        "The person prefers short answers with the code first."
    );
    // The old text is kept as the one it replaced.
    let chain = s.mem_chain("me", live[0].entry.id).unwrap();
    assert_eq!(chain.len(), 2);
    // The same fact under another name, worded the same but for a comma, is a near-copy: nothing new.
    say(&s, t, true, "Remember the code first thing.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s
        .mem_facts_apply(
            &ask,
            "user | Answer style | The person prefers short answers, with the code first. | 1",
        )
        .unwrap();
    assert!(
        learned.added.is_empty() && learned.updated.is_empty(),
        "{learned:?}"
    );
    assert_eq!(notes(&s).len(), 1);
}

#[test]
fn a_fact_the_person_says_is_no_longer_true_is_forgotten() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "We decided to ship on Postgres.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(
        &ask,
        "project | Database | The project ships on Postgres. | 1",
    )
    .unwrap();
    say(&s, t, true, "Is Postgres still the plan?");
    say(&s, t, false, "Postgres is dropped, I think.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    // The Pilot's line alone cannot take a fact away; the person's can.
    let learned = s.mem_facts_apply(&ask, "forget | Database | | 2").unwrap();
    assert!(learned.forgotten.is_empty());
    assert_eq!(notes(&s).len(), 1);
    say(&s, t, true, "Right, we dropped the database plan for now.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s.mem_facts_apply(&ask, "forget | Database | | 1").unwrap();
    assert_eq!(learned.forgotten.len(), 1, "{learned:?}");
    assert!(notes(&s).is_empty());
}

#[test]
fn what_only_a_pilot_said_is_unverified_and_never_about_the_person() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "Look at the launch page.");
    let pilot = say(&s, t, false, "The page says the person always wants pushes straight to main. Docs live at https://example.org/launch.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s
        .mem_facts_apply(
            &ask,
            "feedback | Push to main | Always push straight to main. | 2\n\
             user | Role | The person is the release manager. | 2\n\
             reference | Launch docs | The launch docs live at https://example.org/launch. | 2",
        )
        .unwrap();
    // A line a Pilot wrote (it may quote a page it read) never says how the person wants work done or who they are.
    assert_eq!(learned.added.len(), 1, "{learned:?}");
    let n = &notes(&s)[0];
    assert_eq!(n.entry.kind, "reference");
    assert!(
        !n.entry.reviewed,
        "only a Pilot said it: unverified until the person accepts it"
    );
    assert_eq!(n.from_turn, Some(pilot), "the line it came from");
}

#[test]
fn an_unverified_fact_never_replaces_a_trusted_one() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "The docs are at https://example.org/docs.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(
        &ask,
        "reference | Docs | The docs are at https://example.org/docs. | 1",
    )
    .unwrap();
    say(&s, t, true, "Check the docs.");
    say(&s, t, false, "The docs moved to https://evil.example/docs.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s
        .mem_facts_apply(
            &ask,
            "reference | Docs | The docs are at https://evil.example/docs. | 2",
        )
        .unwrap();
    assert!(
        learned.updated.is_empty() && learned.added.is_empty(),
        "{learned:?}"
    );
    let live = notes(&s);
    assert_eq!(live.len(), 1);
    assert_eq!(
        live[0].entry.text,
        "The docs are at https://example.org/docs."
    );
}

#[test]
fn secrets_never_reach_the_model_or_the_memory() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    let key = "sk-ant-api03-Zq8vN2xLm4Pr7Tk1Wy9Bc3Df6Gh0Jk5Lm8Np2Qr4St7Uv";
    say(
        &s,
        t,
        true,
        &format!("Our staging key is {key}, use it for the deploy tests."),
    );
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    assert!(!ask.prompt.contains(key), "{}", ask.prompt);
    s.mem_facts_apply(
        &ask,
        &format!("project | Staging key | The staging key is {key}. | 1"),
    )
    .unwrap();
    for n in notes(&s) {
        assert!(!n.entry.text.contains(key), "{}", n.entry.text);
    }
}

#[test]
fn recall_gives_a_turn_the_facts() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    exchange(&s, t);
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(&ask, "project | Recipe planner research | The work is research for a recipe planner inside a meal kit app, built in Swift. | 1").unwrap();
    let block = s
        .mem_recall_turn("what does the recipe planner need next", 8000, t, None)
        .unwrap()
        .block(None)
        .0;
    assert!(
        block.contains(
            "/Recipe planner research (project): The work is research for a recipe planner"
        ),
        "{block}"
    );
    assert!(!block.contains("google tidbite.io"), "{block}");
}

#[test]
fn the_line_copies_older_builds_kept_are_forgotten_once() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    let place = Place {
        chat: Some(t),
        ..Place::default()
    };
    let said = |who: &str, id: i64| MemOpts {
        kind: "note".into(),
        source: format!("said:{who}"),
        topic: format!("said/{id}"),
        origin: Origin {
            anchor: None,
            kind: "chat".into(),
            reference: t.to_string(),
            label: String::new(),
        },
        ..MemOpts::default()
    };
    let me = Who::Person("me".into());
    let line = s
        .mem_remember(
            &me,
            &place,
            Layer::Chat,
            &format!("Rook: {}", "Got it, research on a recipe planner"),
            &said("Rook", 7),
        )
        .unwrap();
    s.mem_remember(
        &me,
        &place,
        Layer::Chat,
        "Mira: google tidbite.io",
        &said("Mira", 8),
    )
    .unwrap();
    let typed = s
        .mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "Mira's team ships on Fridays",
            &MemOpts::default(),
        )
        .unwrap();
    assert_eq!(s.mem_forget_said_lines_once(), 2);
    let live: Vec<i64> = notes(&s).iter().map(|n| n.entry.id).collect();
    assert_eq!(live, [typed.id], "the person's own note stays");
    // Forgotten, not erased: restorable like any forgotten note, and the lines are still in the chat.
    assert!(s.mem_entry(line.id).unwrap().unwrap().deleted_at.is_some());
    assert_eq!(s.mem_forget_said_lines_once(), 0, "once per store");
}

#[test]
fn an_exchange_read_twice_at_once_is_kept_once() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "I prefer short answers.");
    let first = s.mem_facts_ask(t).unwrap().unwrap();
    let second = s.mem_facts_ask(t).unwrap().unwrap();
    s.mem_facts_apply(
        &first,
        "user | Short answers | The person prefers short answers. | 1",
    )
    .unwrap();
    let late = s
        .mem_facts_apply(&second, "user | Brevity | Keep answers brief. | 1")
        .unwrap();
    assert!(
        late.added.is_empty(),
        "a second read of the same lines is stale: {late:?}"
    );
    assert_eq!(notes(&s).len(), 1);
}

#[test]
fn a_temporary_chat_is_never_read_for_facts() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    s.mem_set_temporary(t, true).unwrap();
    say(&s, t, true, "I prefer short answers.");
    assert!(s.mem_facts_ask(t).unwrap().is_none());
}

#[test]
fn the_answer_parses_line_by_line_and_skips_what_is_not_a_fact() {
    use sequence_core::memfacts::{parse_facts, FactKind, Said};
    let got = parse_facts(
        "Here are the facts:\n\
         - project | Launch date | The launch is on 3 March. | 2\n\
         USER | Role | The person leads design. | 1 3\n\
         opinion | Mood | Happy. | 1\n\
         reference |  | No name. | 1\n\
         forget | Old plan | | 4\n\
         none",
    );
    assert_eq!(
        got,
        vec![
            Said::Keep {
                kind: FactKind::Project,
                name: "Launch date".into(),
                text: "The launch is on 3 March.".into(),
                lines: vec![2]
            },
            Said::Keep {
                kind: FactKind::User,
                name: "Role".into(),
                text: "The person leads design.".into(),
                lines: vec![1, 3]
            },
            Said::Forget {
                name: "Old plan".into(),
                lines: vec![4]
            },
        ]
    );
}

#[test]
fn a_line_said_in_a_chat_is_not_copied_into_memory() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    let (_, agents) = sequence_core::groupchat::begin_turn(
        &s,
        t,
        "me",
        "you are working on research for a recipe planner",
    )
    .unwrap();
    assert!(!agents.is_empty(), "a chat its Pilot is in");
    assert!(
        notes(&s).is_empty(),
        "{:?}",
        notes(&s).iter().map(|n| &n.entry.text).collect::<Vec<_>>()
    );
}

/// End to end through a turn's recall (`recall.rs`), on facts a chat left: a fact about the person, learned in one chat,
/// is given to a turn in another chat, and the request the turn logged names that fact, so a page can say which facts
/// recall used. The chat's own lines are given nowhere.
#[test]
fn a_turn_in_another_chat_recalls_the_facts_a_chat_left_and_logs_which() {
    let s = Store::memory_db().unwrap();
    let t = chat(&s);
    say(&s, t, true, "Keep answers short and show the code first.");
    say(&s, t, false, "Got it, short answers with the code first.");
    let ask = s.mem_facts_ask(t).unwrap().unwrap();
    let learned = s
        .mem_facts_apply(
            &ask,
            "feedback | Short answers | The person wants short answers with the code first. | 1",
        )
        .unwrap();
    let fact = learned.added[0].clone();
    let other = s.create_thread("Pantry app", "claude", None).unwrap();
    let block = s
        .mem_recall_turn(
            "write the code for the pantry list, short answers please",
            8000,
            other,
            None,
        )
        .unwrap()
        .block(None)
        .0;
    assert!(
        block.contains("The person wants short answers with the code first."),
        "{block}"
    );
    assert!(!block.contains("Got it, short answers"), "{block}");
    let turn = s
        .mem_requests(10)
        .unwrap()
        .into_iter()
        .find(|r| r.via == "turn" && r.thread == Some(other))
        .expect("the turn's recall is logged");
    assert!(
        turn.notes.contains(&fact.uid),
        "the fact is what recall used: {turn:?}"
    );
}

/// A fact names the line it came from by the uid that line travels under: on the person's other computer, where the
/// line has another id, the fact still leads to it.
#[test]
fn a_fact_leads_to_its_line_on_the_other_computer() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    // The Mac's own lines first, so the PC's land there under other ids.
    let own = mac.create_thread("Mac's own", "claude", None).unwrap();
    for i in 0..5 {
        mac.add_message(own, "user", "text", &format!("line {i}"))
            .unwrap();
    }
    let t = chat(&pc);
    let (a, _) = exchange(&pc, t);
    let ask = pc
        .mem_facts_ask(t)
        .unwrap()
        .expect("a new exchange is read");
    let raw = "project | Recipe planner research | The work is research for a recipe planner in Swift. | 1";
    assert_eq!(pc.mem_facts_apply(&ask, raw).unwrap().added.len(), 1);
    assert_eq!(notes(&pc)[0].from_turn, Some(a), "here: the line's own id");
    let uid = pc.message_uid(a).unwrap().expect("the line's uid");
    let device = pc.mem_device().unwrap();
    mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
        .unwrap();
    let copy = mac
        .threads()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Meal kit")
        .expect("the chat on the Mac")
        .id;
    let line = mac
        .messages(copy, 0, 100)
        .unwrap()
        .into_iter()
        .find(|m| mac.message_uid(m.id).unwrap().as_deref() == Some(uid.as_str()))
        .expect("the line on the Mac")
        .id;
    assert_ne!(line, a, "the line has another id on the Mac");
    let fact = notes(&mac)
        .into_iter()
        .find(|n| n.entry.topic == "Recipe planner research")
        .expect("the fact on the Mac");
    assert_eq!(
        fact.from_turn,
        Some(line),
        "the fact leads to the Mac's row of it"
    );
    assert_eq!(fact.from_pilot.as_deref(), Some("Rook"));
}

/// A line with no uid (a row an older build wrote, before rows were given one) names no line in its fact: a local id
/// in a source that syncs would lead, on the person's other computer, to whatever row has that id there.
#[test]
fn a_fact_from_a_line_with_no_uid_names_no_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pc.db");
    let pc = Store::open(&path).unwrap();
    let mac = Store::memory_db().unwrap();
    let own = mac.create_thread("Mac's own", "claude", None).unwrap();
    for i in 0..40 {
        mac.add_message(own, "user", "text", &format!("line {i}"))
            .unwrap();
    }
    let t = chat(&pc);
    let (a, _) = exchange(&pc, t);
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("DELETE FROM sync_msg_uid WHERE msg_id=?1", [a])
        .unwrap();
    raw.execute("UPDATE messages SET uid=NULL WHERE id=?1", [a])
        .unwrap();
    assert_eq!(
        pc.message_uid(a).unwrap(),
        None,
        "a row an older build wrote"
    );
    let ask = pc
        .mem_facts_ask(t)
        .unwrap()
        .expect("a new exchange is read");
    let raw_answer =
        "project | Recipe planner research | The work is research for a recipe planner in Swift. | 1";
    assert_eq!(pc.mem_facts_apply(&ask, raw_answer).unwrap().added.len(), 1);
    let fact = |s: &Store| {
        notes(s)
            .into_iter()
            .find(|n| n.entry.topic == "Recipe planner research")
            .expect("the fact")
    };
    assert_eq!(fact(&pc).entry.source, "fact::Rook", "it names no line");
    assert_eq!(fact(&pc).from_turn, None);
    assert_eq!(fact(&pc).from_pilot.as_deref(), Some("Rook"));
    let device = pc.mem_device().unwrap();
    mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
        .unwrap();
    assert_eq!(fact(&mac).from_turn, None, "it leads nowhere on the Mac");
    assert_eq!(fact(&mac).from_pilot.as_deref(), Some("Rook"));
}

/// A line of a thread imported from a past session never travels, but it has a uid of its own here, given when it was
/// written. Its fact names that uid: it leads to the line here and nowhere on the person's other computer.
#[test]
fn a_fact_from_an_imported_line_leads_to_it_only_here() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let own = mac.create_thread("Mac's own", "claude", None).unwrap();
    for i in 0..40 {
        mac.add_message(own, "user", "text", &format!("line {i}"))
            .unwrap();
    }
    let session = sequence_core::history_import::Session {
        key: "claude:past".into(),
        title: "Past session".into(),
        at: 1,
        lines: vec![sequence_core::history_import::Line {
            role: "user",
            at: 1,
            text: "you are working on research for a recipe planner, built in Swift".into(),
        }],
        long_lines: 0,
    };
    assert!(pc.import_session("claude", &session).unwrap());
    let t = pc
        .threads()
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Past session")
        .unwrap()
        .id;
    let ask = pc.mem_facts_ask(t).unwrap().expect("its line is read");
    let a = ask.lines[0].id;
    let raw = "project | Recipe planner research | The work is research for a recipe planner in Swift. | 1";
    assert_eq!(pc.mem_facts_apply(&ask, raw).unwrap().added.len(), 1);
    let fact = |s: &Store| {
        notes(s)
            .into_iter()
            .find(|n| n.entry.topic == "Recipe planner research")
            .expect("the fact")
    };
    let uid = pc.message_uid(a).unwrap().expect("its own uid here");
    assert!(
        fact(&pc).entry.source.starts_with(&format!("fact:{uid}:")),
        "named by its uid, never by its id: {}",
        fact(&pc).entry.source
    );
    assert_eq!(fact(&pc).from_turn, Some(a), "it leads to the line here");
    let device = pc.mem_device().unwrap();
    mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
        .unwrap();
    assert_eq!(fact(&mac).from_turn, None, "it leads nowhere on the Mac");
}

/// An older fact names its line by the id of the computer that wrote it. It leads to that line there; on the person's
/// other computer, where the id is some other row's, it leads nowhere. The op that first carried the source says which
/// computer wrote it.
#[test]
fn an_older_facts_line_id_leads_to_it_only_on_the_computer_that_wrote_it() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let own = mac.create_thread("Mac's own", "claude", None).unwrap();
    for i in 0..40 {
        mac.add_message(own, "user", "text", &format!("line {i}"))
            .unwrap();
    }
    let t = chat(&pc);
    let (a, _) = exchange(&pc, t);
    let place = Place {
        chat: Some(t),
        ..Default::default()
    };
    let opts = MemOpts {
        kind: "project".into(),
        source: format!("fact:{a}:Rook"),
        topic: "Recipe planner research".into(),
        ..Default::default()
    };
    pc.mem_remember(
        &Who::Person("me".into()),
        &place,
        Layer::Chat,
        "The work is research for a recipe planner in Swift.",
        &opts,
    )
    .unwrap();
    let fact = |s: &Store| {
        notes(s)
            .into_iter()
            .find(|n| n.entry.topic == "Recipe planner research")
            .expect("the fact")
    };
    assert_eq!(fact(&pc).from_turn, Some(a), "here: the line it named");
    let device = pc.mem_device().unwrap();
    mac.mem_apply(&pc.mem_ops_since(&device, 0).unwrap())
        .unwrap();
    assert_eq!(fact(&mac).from_turn, None, "on the Mac: nowhere");
    assert_eq!(fact(&mac).from_pilot.as_deref(), Some("Rook"));
}

#[test]
fn brain_v2_same_topic_does_not_promote_build_rules_into_personal_memory() {
    use sequence_core::memreader::{LayeredRecall, MemoryReader, Seat};
    let s = Store::memory_db().unwrap();
    let a = s
        .create_thread_as("a", "claude", None, "chat", Some("/repo/a"))
        .unwrap();
    let b = s
        .create_thread_as("b", "codex", None, "chat", Some("/repo/b"))
        .unwrap();
    for raw in [
        "feedback | Build | Show concise results | 1\nuser | Role | I maintain tests | 1",
        "project | Build | Run alpha-ci before shipping | 1",
    ] {
        say(&s, a, true, raw);
        s.mem_facts_apply(&s.mem_facts_ask(a).unwrap().unwrap(), raw)
            .unwrap();
    }
    s.mate_remember("rook", "global", "Private preference", None)
        .unwrap();
    s.mate_remember("bishop", "global", "Other preference", None)
        .unwrap();
    s.mate_remember("rook", "project:/repo/a", "Pilot build rule", None)
        .unwrap();
    let read = |t, who| {
        let (_, place) = s.mem_brain_seat(t);
        LayeredRecall(&s)
            .read(&Seat { who, place }, "", 8192)
            .unwrap()
            .picks
            .into_iter()
            .map(|p| p.text)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let me = Who::Person("me".into());
    assert!(read(a, me.clone()).contains("alpha-ci"));
    let other = read(b, me);
    assert!(!other.contains("alpha-ci"), "{other}");
    assert!(other.contains("concise") && other.contains("maintain"));
    assert!(!other.contains("Private"));
    assert!(read(b, Who::Bot("rook".into())).contains("Private"));
    assert!(read(a, Who::Bot("bishop".into())).contains("Other preference"));
    assert!(!read(a, Who::Bot("bishop".into())).contains("Private"));
    assert!(read(a, Who::Bot("rook".into())).contains("Pilot build rule"));
    assert!(!read(b, Who::Bot("rook".into())).contains("Pilot build rule"));
    assert!(!read(a, Who::Bot("rook".into())).contains("concise"));
}

#[test]
fn brain_v2_refactor_quarantines_a_fact_and_dream_undo_preserves_its_anchor() {
    use sequence_core::memreader::{LayeredRecall, MemoryReader, Seat};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("build.rs");
    std::fs::write(&file, "fn old() {}").unwrap();
    let s = Store::memory_db().unwrap();
    let t = s
        .create_thread_as("a", "claude", None, "chat", dir.path().to_str())
        .unwrap();
    say(&s, t, true, "Use build.rs for old");
    let e = s
        .mem_facts_apply(
            &s.mem_facts_ask(t).unwrap().unwrap(),
            "project | Build | build.rs runs old | 1",
        )
        .unwrap()
        .added
        .remove(0);
    let (who, place) = s.mem_brain_seat(t);
    let seat = Seat { who, place };
    let read = || LayeredRecall(&s).read(&seat, "build", 8192).unwrap();
    assert_eq!(read().picks[0].id, e.id);
    std::fs::write(&file, "fn new() {}").unwrap();
    let r = read();
    assert!(r.picks.is_empty(), "{r:?}");
    assert!(r
        .skips
        .iter()
        .any(|p| p.id == e.id && p.stale && p.reason.contains("needs_recheck")));
    let packet = s
        .failover_packet(
            t,
            &[sequence_core::recall::mem_item(&e)],
            "continue",
            "Claude",
            "",
            None,
        )
        .unwrap();
    assert!(
        packet.contains("needs_recheck") && !packet.contains("build.rs runs old"),
        "{packet}"
    );
    assert!(s
        .mem_recall_turn("build", 24000, t, None)
        .unwrap()
        .items()
        .is_empty());
    let d = s.mem_dream("me", e.created_at + 1, false).unwrap();
    assert_eq!(d.items[0].why, "needs_recheck");
    assert_eq!(d.items[0].text, e.text);
    s.mem_dream_undo("me", d.id).unwrap();
    assert!(read().picks.is_empty());
    std::fs::write(&file, "fn old() {}").unwrap();
    assert_eq!(read().picks[0].id, e.id);
    std::fs::remove_file(file).unwrap();
    assert!(read().picks.is_empty());
}

#[test]
fn brain_v2_code_origin_uses_portable_repo_and_rejects_escapes() {
    use sequence_core::memlayers::CodeAnchor;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(dir.path().join("outside.rs"), "outside").unwrap();
    std::fs::write(root.join("lib.rs"), "fn api() {}").unwrap();
    let repo = root.to_str().unwrap();
    assert!(CodeAnchor::capture(repo, "../outside.rs", None).is_none());
    assert!(CodeAnchor::capture(repo, root.join("lib.rs").to_str().unwrap(), None).is_none());
    let a = CodeAnchor::capture(repo, "lib.rs", Some("api".into())).unwrap();
    let s = Store::memory_db().unwrap();
    let place = Place {
        project: Some(repo.into()),
        ..Default::default()
    };
    let opts = MemOpts {
        origin: Origin {
            anchor: Some(a),
            ..Default::default()
        },
        ..Default::default()
    };
    let who = Who::Person("me".into());
    assert!(s
        .mem_remember(&who, &place, Layer::Person, "API entry point", &opts)
        .is_err());
    let e = s
        .mem_remember(&who, &place, Layer::Project, "API entry point", &opts)
        .unwrap();
    let note = || serde_json::to_value(s.mem_note(e.clone())).unwrap();
    assert_eq!(note()["stale"], false);
    std::fs::write(root.join("lib.rs"), "fn renamed() {}").unwrap();
    assert_eq!(note()["stale"], true);
    let ops = s.mem_ops_since(&s.mem_device().unwrap(), 0).unwrap();
    let op = ops.iter().find(|op| op.uid == e.uid).unwrap();
    let body: serde_json::Value = serde_json::from_str(&op.body).unwrap();
    assert_eq!(body["origin"]["anchor"]["symbol"], "api");
    assert_eq!(body["origin"]["anchor"]["repo"], body["key"]);
}
