//! Backend round 2: D2 project members and shared AI teammates, group chats with AI teammates, the per-session location
//! flag, and the rail width setting. Fakes only (tests/fixtures/fake-agent, the loopback member transport).
use sequence_core::groupchat::{chat_id_of, group_turn};
use sequence_core::location::Location;
use sequence_core::members::{Loopback, MemberError, Role};
use sequence_core::router::{self, AgentSettings, RAIL_DEFAULT, RAIL_MAX, RAIL_MIN};
use sequence_core::teammates::Teammate;
use sequence_core::{AgentSpec, Store};
use serde_json::json;
use std::path::PathBuf;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

fn tmp(tag: &str) -> PathBuf {
    let d = tempfile::Builder::new()
        .prefix(&format!("seq-r2-{tag}-"))
        .tempdir()
        .unwrap();
    let p = d.path().to_path_buf();
    TMP_DIRS.lock().unwrap().push(d);
    p
}

static TMP_DIRS: std::sync::Mutex<Vec<tempfile::TempDir>> = std::sync::Mutex::new(Vec::new());

fn store(tag: &str) -> Store {
    Store::open(tmp(tag).join("sequence.db")).unwrap()
}

fn mate(id: &str, name: &str, role: &str) -> Teammate {
    serde_json::from_value(json!({"id": id, "name": name, "role": role, "agent": "claude"}))
        .unwrap()
}

#[test]
fn members_invite_accept_share_remove() {
    let s = store("members");
    let net = Loopback::default();
    s.ensure_owner("proj", "max", "Max").unwrap();
    assert_eq!(s.members("proj").unwrap()[0].role, Role::Owner);

    let inv = s
        .invite(&net, "proj", "max", "kim@example.com", Role::Member)
        .unwrap();
    assert_eq!(inv.state, "pending");
    assert!(inv.code.starts_with("inv_"));
    assert_eq!(s.invites("proj").unwrap().len(), 1);

    let ada = mate("ada", "Ada", "Reviewer");
    let (m, shared) = s
        .accept_invite(&net, &inv.code, "kim", "Kim", std::slice::from_ref(&ada))
        .unwrap();
    assert_eq!(m.role, Role::Member);
    assert_eq!(m.invited_by.as_deref(), Some("max"));
    assert_eq!(shared.len(), 1);
    assert_eq!(s.members("proj").unwrap().len(), 2);
    let agents = s.shared_agents("proj").unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].owner, "kim");
    assert_eq!(agents[0].teammate.name, "Ada");
    assert_eq!(s.shared_teammate("ada").unwrap().name, "Ada");

    // A code works once.
    assert!(matches!(
        s.accept_invite(&net, &inv.code, "lee", "Lee", &[]),
        Err(MemberError::InviteClosed(_))
    ));
    // A member cannot invite; a viewer does not share agents.
    assert!(matches!(
        s.invite(&net, "proj", "kim", "x", Role::Member),
        Err(MemberError::NotAllowed(_))
    ));
    let v = s.invite(&net, "proj", "max", "vic", Role::Viewer).unwrap();
    let (_, none) = s
        .accept_invite(&net, &v.code, "vic", "Vic", &[mate("zed", "Zed", "")])
        .unwrap();
    assert!(none.is_empty());

    // The last owner stays; removing a member takes their shared agents with them.
    assert!(matches!(
        s.remove_member("proj", "max", "max"),
        Err(MemberError::LastOwner)
    ));
    assert!(matches!(
        s.remove_member("proj", "vic", "kim"),
        Err(MemberError::NotAllowed(_))
    ));
    s.remove_member("proj", "max", "kim").unwrap();
    assert!(s.shared_agents("proj").unwrap().is_empty());
    assert!(s.member("proj", "kim").unwrap().is_none());
    s.remove_member("proj", "vic", "vic").unwrap();
    assert_eq!(s.members("proj").unwrap().len(), 1);
}

#[test]
fn invites_expire_and_revoke() {
    let s = store("expire");
    let net = Loopback::default();
    s.ensure_owner("p", "max", "Max").unwrap();
    let a = s.invite(&net, "p", "max", "a", Role::Admin).unwrap();
    let b = s.invite(&net, "p", "max", "b", Role::Member).unwrap();
    s.revoke_invite(&b.code, "max").unwrap();
    assert_eq!(s.expire_invites(a.expires_at + 1).unwrap(), 1);
    assert!(matches!(
        s.accept_invite(&net, &a.code, "a", "A", &[]),
        Err(MemberError::InviteClosed(_))
    ));
    assert!(matches!(
        s.accept_invite(&net, "inv_nope", "a", "A", &[]),
        Err(MemberError::NoSuchInvite)
    ));
    assert!(Role::parse("king").is_err());
}

#[tokio::test]
async fn two_teammates_and_a_person_reply_in_one_thread() {
    let s = store("group");
    s.put_teammate(&mate("ada", "Ada", "Reviewer")).unwrap();
    // Bo is a teammate a project member shared, not one of this person's own.
    let net = Loopback::default();
    s.ensure_owner("proj", "max", "Max").unwrap();
    let inv = s.invite(&net, "proj", "max", "kim", Role::Member).unwrap();
    s.accept_invite(
        &net,
        &inv.code,
        "kim",
        "Kim",
        &[mate("bo", "Bo", "Designer")],
    )
    .unwrap();

    let t = s.create_thread("Launch plan", "claude", None).unwrap();
    // Kim's Bo is shared through Kim's membership of proj, so only a proj thread can add it (people::).
    s.set_thread_project(t, Some("proj")).unwrap();
    s.add_message(t, "user", "text", "earlier note").unwrap();
    let child = s.create_thread("sub: research", "claude", Some(t)).unwrap();

    s.add_thread_person(t, "max", "Max").unwrap();
    s.add_thread_teammate(t, "ada", "max").unwrap().unwrap();
    s.add_thread_teammate(t, "bo", "max").unwrap().unwrap();
    assert!(s.add_thread_teammate(t, "ghost", "max").unwrap().is_none());
    assert_eq!(s.chat_members(&chat_id_of(t)).unwrap().len(), 3);

    let spec = |_: &Teammate, p: &str| {
        AgentSpec::new(fake())
            .arg("-p")
            .arg(p)
            .env("FAKE_AGENT_DELAY", "0")
    };
    // Models answer only when called on (owner, Nov 5 2026): each message names both teammates.
    let r1 = group_turn(&s, t, "max", "@Ada @Bo plan the launch", spec)
        .await
        .unwrap();
    assert_eq!(r1.len(), 2);
    assert_eq!((r1[0].name.as_str(), r1[1].name.as_str()), ("Ada", "Bo"));
    assert!(r1[0].prompt.contains("Max: @Ada @Bo plan the launch"));
    assert!(r1[0].prompt.contains("Reply once, as Ada."));
    // Bo sees Ada's reply.
    assert!(r1[1].prompt.contains(&format!("Ada: {}", r1[0].body)));

    let r2 = group_turn(&s, t, "max", "@ada @bo and the date?", spec)
        .await
        .unwrap();
    assert!(
        r2[0].prompt.contains("Max: @Ada @Bo plan the launch"),
        "history kept"
    );
    assert!(r2[0].prompt.contains("Bo: "));
    assert!(group_turn(&s, t, "mate:ada", "x", spec).await.is_err());

    // One thread holds it all, with each author; the earlier message and the sub-agent thread are intact.
    let all = s.transcript(t, 100).unwrap();
    let authors: Vec<Option<&str>> = all.iter().map(|m| m.author.as_deref()).collect();
    assert_eq!(
        authors,
        vec![
            None,
            Some("max"),
            Some("mate:ada"),
            Some("mate:bo"),
            Some("max"),
            Some("mate:ada"),
            Some("mate:bo")
        ]
    );
    assert_eq!(all[0].body, "earlier note");
    assert!(all.iter().all(|m| !m.body.is_empty()));
    assert_eq!(s.thread(child).unwrap().unwrap().parent_id, Some(t));
    assert_eq!(chat_id_of(t), format!("n{t}"));
}

/// A group the app made keeps its own chat id and runs in a member thread; its Pilots are `tm:<id>` members. Each
/// answers in turn under the role the chat gave it, a plain agent member does not, and every reply streams as it comes.
#[tokio::test]
async fn a_group_the_app_made_runs_its_pilots_in_turn_and_streams_each_reply() {
    use sequence_core::group::{AgentOrigin, ChatMember};
    use sequence_core::AgentEvent;
    let s = store("chat-turn");
    s.put_teammate(&mate("ada", "Ada", "")).unwrap();
    s.put_teammate(&mate("bo", "Bo", "")).unwrap();
    let t = s.create_thread("Launch", "claude", None).unwrap();
    s.create_chat("g1", "Launch").unwrap();
    let by = || AgentOrigin::AddedBy { by: "me".into() };
    s.add_chat_member("g1", &ChatMember::person("me", "Max"))
        .unwrap();
    s.add_chat_member(
        "g1",
        &ChatMember::agent("claude", "Claude Code", "claude", by()),
    )
    .unwrap();
    s.add_chat_member("g1", &ChatMember::agent("tm:ada", "Ada", "tm:ada", by()))
        .unwrap();
    s.add_chat_member("g1", &ChatMember::agent("tm:bo", "Bo", "tm:bo", by()))
        .unwrap();
    assert!(s.set_chat_role("g1", "tm:bo", Some("review")).unwrap());
    let heard = std::sync::Mutex::new(Vec::<(String, String)>::new());
    let spec = |_: &Teammate, p: &str| {
        AgentSpec::new(fake())
            .arg("-p")
            .arg(p)
            .env("FAKE_AGENT_DELAY", "0")
    };
    let r = sequence_core::groupchat::chat_turn_with(
        |f| f(&s),
        "g1",
        t,
        "me",
        // Models answer only when called on (owner, Nov 5 2026): the message names both Pilots.
        "@Ada and @Bo, plan the launch",
        &[],
        spec,
        |m, e| {
            if let AgentEvent::Text { delta } = e {
                heard.lock().unwrap().push((m.id.clone(), delta.clone()));
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(
        r.iter().map(|x| x.member_id.as_str()).collect::<Vec<_>>(),
        ["tm:ada", "tm:bo"],
        "the plain agent does not answer"
    );
    let heard = heard.into_inner().unwrap();
    for reply in &r {
        let streamed: String = heard
            .iter()
            .filter(|(m, _)| *m == reply.member_id)
            .map(|(_, d)| d.as_str())
            .collect();
        assert_eq!(
            streamed, reply.body,
            "{}'s reply streamed as it came",
            reply.name
        );
    }
    assert!(
        heard.iter().position(|(m, _)| m == "tm:bo")
            > heard.iter().position(|(m, _)| m == "tm:ada")
    );
    let review = sequence_core::group::role_brief("review").unwrap();
    assert!(
        r[1].prompt.contains(review) && !r[0].prompt.contains(review),
        "Bo answers under its role in this chat"
    );
    assert!(r[1].prompt.contains(&format!("Ada: {}", r[0].body)));
    let said = s.transcript(t, 10).unwrap();
    assert_eq!(
        said.iter().map(|m| m.author.as_deref()).collect::<Vec<_>>(),
        [Some("me"), Some("tm:ada"), Some("tm:bo")]
    );
    assert!(sequence_core::groupchat::chat_turn_with(
        |f| f(&s),
        "g1",
        t,
        "nobody",
        "x",
        &[],
        spec,
        |_, _| {}
    )
    .await
    .is_err());
}

/// The Slack model (owner, Nov 5 2026): a message in a chat is posted for everyone to read, and an agent answers only
/// when it is called on: an @mention, a pick (a reply to its message, Work on this), or a direct chat with it alone.
#[tokio::test]
async fn a_chat_message_runs_only_the_agents_it_calls_on() {
    use sequence_core::group::{AgentOrigin, ChatMember};
    let s = store("chat-callees");
    s.put_teammate(&mate("ada", "Ada Lovelace", "")).unwrap();
    s.put_teammate(&mate("bo", "Bo", "")).unwrap();
    let t = s.create_thread("Launch", "claude", None).unwrap();
    s.create_chat("g2", "Launch").unwrap();
    let by = || AgentOrigin::AddedBy { by: "me".into() };
    s.add_chat_member("g2", &ChatMember::person("me", "Max"))
        .unwrap();
    s.add_chat_member("g2", &ChatMember::person("kim", "Kim"))
        .unwrap();
    s.add_chat_member(
        "g2",
        &ChatMember::agent("tm:ada", "Ada Lovelace", "tm:ada", by()),
    )
    .unwrap();
    s.add_chat_member("g2", &ChatMember::agent("tm:bo", "Bo", "tm:bo", by()))
        .unwrap();
    s.add_chat_member("g2", &ChatMember::agent("codex", "Codex", "codex", by()))
        .unwrap();
    let spec = |_: &Teammate, p: &str| {
        AgentSpec::new(fake())
            .arg("-p")
            .arg(p)
            .env("FAKE_AGENT_DELAY", "0")
    };
    let turn = |text: &'static str, to: Vec<String>| {
        let s = &s;
        async move {
            sequence_core::groupchat::chat_turn_with(
                |f| f(s),
                "g2",
                t,
                "me",
                text,
                &to,
                spec,
                |_, _| {},
            )
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.member_id)
            .collect::<Vec<_>>()
        }
    };
    let none: Vec<String> = vec![];
    assert_eq!(
        turn("morning all, pricing draft is up", vec![]).await,
        none,
        "talk among people runs nobody"
    );
    assert_eq!(
        turn("@ada can you check it", vec![]).await,
        ["tm:ada"],
        "a first-name mention calls Ada alone"
    );
    assert_eq!(
        turn("@Codex build it, @Bo watch", vec![]).await,
        ["tm:bo", "codex"],
        "a plain agent answers when named"
    );
    assert_eq!(
        turn("email@bob.com is the contact", vec![]).await,
        none,
        "an address is not a mention"
    );
    assert_eq!(
        turn("thoughts?", vec!["tm:bo".into()]).await,
        ["tm:bo"],
        "a reply to Bo's message calls Bo"
    );
    let said = s.transcript(t, 20).unwrap();
    assert_eq!(
        said.iter().filter(|m| m.role == "user").count(),
        5,
        "every line is posted"
    );
    assert_eq!(said.iter().filter(|m| m.role != "user").count(), 4);
    // Just the person and the Pilot (owner, Nov 7 2026): every line is for them, no mention needed.
    let d = s.create_thread("Ada", "claude", None).unwrap();
    s.create_chat("d1", "Ada").unwrap();
    s.add_chat_member("d1", &ChatMember::person("me", "Max"))
        .unwrap();
    s.add_chat_member(
        "d1",
        &ChatMember::agent("tm:ada", "Ada Lovelace", "tm:ada", by()),
    )
    .unwrap();
    let r = sequence_core::groupchat::chat_turn_with(
        |f| f(&s),
        "d1",
        d,
        "me",
        "plan the week",
        &[],
        spec,
        |_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(
        r.iter().map(|r| r.member_id.as_str()).collect::<Vec<_>>(),
        ["tm:ada"]
    );
}

/// Models see and remember (owner, Nov 5 2026): every line said in a chat its agents are in is the chat's note, so a
/// Pilot called on later recalls it ("From your brain", the turn's recall recorded) whether or not it answered then;
/// past the recent lines it reads the thread's rolling summary; and what it was asked becomes the thread's goal, one
/// step for each agent called on, done when it replied.
#[tokio::test]
async fn a_called_on_pilot_recalls_the_chat_and_confirms_the_ask_as_a_goal() {
    use sequence_core::goals::{GoalState, StepState};
    use sequence_core::group::{AgentOrigin, ChatMember};
    let s = store("chat-brain");
    s.put_teammate(&mate("ada", "Ada", "")).unwrap();
    let t = s.create_thread("Pricing", "claude", None).unwrap();
    s.create_chat("g3", "Pricing").unwrap();
    let by = || AgentOrigin::AddedBy { by: "me".into() };
    s.add_chat_member("g3", &ChatMember::person("me", "Max"))
        .unwrap();
    // A second person keeps the room rules: talk is read, not answered (alone, every line is Ada's —
    // owner, Nov 7 2026 — and then there is nothing unread for her to recall).
    s.add_chat_member("g3", &ChatMember::person("kim", "Kim"))
        .unwrap();
    s.add_chat_member("g3", &ChatMember::agent("tm:ada", "Ada", "tm:ada", by()))
        .unwrap();
    let spec = |_: &Teammate, p: &str| {
        AgentSpec::new(fake())
            .arg("-p")
            .arg(p)
            .env("FAKE_AGENT_DELAY", "0")
    };
    let post = |text: String| {
        let s = &s;
        async move {
            sequence_core::groupchat::chat_turn_with(
                |f| f(s),
                "g3",
                t,
                "me",
                &text,
                &[],
                spec,
                |_, _| {},
            )
            .await
            .unwrap()
        }
    };
    assert!(post("Decision: the zebra tier stays at three seats".into())
        .await
        .is_empty());
    assert!(s.goal_get(t).unwrap().is_none(), "talk sets no goal");
    for i in 0..45 {
        assert!(post(format!("filler line {i}")).await.is_empty());
    }
    let r = post("@Ada draft the zebra tier page".into()).await;
    assert_eq!(r.len(), 1);
    let p = &r[0].prompt;
    assert!(
        p.contains("<memory>") && p.contains("Max: Decision: the zebra tier stays at three seats"),
        "Ada recalls a line she never answered: {p}"
    );
    assert!(
        !p.contains("Conversation so far:\nMax: Decision"),
        "it is past the recent lines"
    );
    assert!(
        s.last_recall(t)
            .unwrap()
            .iter()
            .any(|m| m.item.body.contains("zebra tier stays")),
        "the turn's recall is recorded for the brain card"
    );
    // Contract change (T59, owner Nov 6: "it shouldn't auto always make a plan"): a plain mention runs once and sets no
    // goal; asking for a plan makes it, one step for each agent called on.
    assert!(
        s.goal_get(t).unwrap().is_none(),
        "a plain mention makes no plan"
    );
    assert_eq!(post("@Ada plan the zebra tier page".into()).await.len(), 1);
    let g = s
        .goal_get(t)
        .unwrap()
        .expect("the asked plan became the goal");
    assert_eq!(g.title, "Plan the zebra tier page");
    assert_eq!(g.steps.len(), 1);
    assert_eq!(
        g.steps[0].owner.as_ref().unwrap().pilot.as_deref(),
        Some("Ada")
    );
    assert_eq!(g.steps[0].state, StepState::Done);
    assert_eq!(g.state, GoalState::Done, "every step done");
    assert_eq!(
        sequence_core::groupchat::ask_line("@Ada @Bo, check the copy\nthanks"),
        "Check the copy"
    );
}

fn fake_claude() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
}

/// The owner's golden fixture, its three-line stub copied verbatim
/// (factory-status/grokbot/03-channel-to-work/01-nova-pricing-style-example.md).
const STUB: &str = "Max: Fix the group-add bug and ship a Windows exe. UX King reports. X Assistant merges to main.
Pilot A (reporter): Owns chat/group fix + Max updates. Asks Pilot B for merge status.
Pilot B (worker): Merges, runs tests, posts paths/results to Pilot A only.";

/// A channel and its two Pilots, UX King (the reporter) and X Assistant (the worker), with the person "max".
fn collabs(tag: &str) -> (Store, i64, String) {
    let s = store(tag);
    s.put_teammate(&mate("ux", "UX King", "")).unwrap();
    s.put_teammate(&mate("xa", "X Assistant", "")).unwrap();
    let t = s.create_thread("sequence-nova", "claude", None).unwrap();
    s.add_thread_person(t, "max", "Max").unwrap();
    s.add_thread_teammate(t, "ux", "max").unwrap().unwrap();
    s.add_thread_teammate(t, "xa", "max").unwrap().unwrap();
    (s, t, chat_id_of(t))
}

/// The golden stub: the person's line is posted and both Pilots only read it; called on, the reporter answers and
/// hands the merge to the worker in the same channel (one quiet handoff row naming the exchange's thread), the worker answers
/// the reporter once, then the reporter posts its one report to the people (the fixture's reporter rule), and nothing is
/// sent twice. A Pilot called on with nobody to hand to posts no report.
#[tokio::test]
async fn the_golden_stub_runs_a_reporter_and_a_worker_in_the_same_channel() {
    let lines: Vec<&str> = STUB.lines().collect();
    let (s, t, chat) = collabs("golden");
    // A second person keeps the room rules — alone with the Pilots every line is theirs (owner,
    // Nov 7 2026) — so this line is still read, not answered.
    s.add_thread_person(t, "kim", "Kim").unwrap();
    let threads = s.threads().unwrap().len();
    let spec = |m: &Teammate, prompt: &str| {
        let said = match m.id.as_str() {
            "ux" if prompt.contains("You report:") => {
                "Report for Max: merged to main, tests green, exe in dist/.".to_string()
            }
            "ux" => format!("{} @X Assistant", lines[1]),
            _ => lines[2].to_string(),
        };
        AgentSpec::for_cli("claude", fake_claude(), &said)
    };
    let turn = |text: String| {
        let (s, chat) = (&s, chat.clone());
        async move {
            sequence_core::groupchat::chat_turn_with(
                |f| f(s),
                &chat,
                t,
                "max",
                &text,
                &[],
                spec,
                |_, _| {},
            )
            .await
            .unwrap()
        }
    };
    let said = lines[0].trim_start_matches("Max: ").to_string();
    assert!(
        turn(said.clone()).await.is_empty(),
        "talk is read, not answered"
    );
    let r = turn("@UX King go".into()).await;
    let who: Vec<(&str, Option<&str>)> = r
        .iter()
        .map(|x| (x.member_id.as_str(), x.asked_by.as_deref()))
        .collect();
    assert_eq!(
        who,
        [
            ("mate:ux", None),
            ("mate:xa", Some("mate:ux")),
            ("mate:ux", None)
        ]
    );
    assert_eq!(
        r.iter().map(|x| x.report).collect::<Vec<_>>(),
        [false, false, true],
        "the reporter's last post is its report"
    );
    assert!(
        r[2].prompt.contains(lines[2]),
        "the report is written after reading the worker's answer"
    );
    assert!(r[2].body.contains("Report for Max"));
    assert!(
        r[0].prompt.contains(&format!("Max: {said}")),
        "the reporter read the channel first"
    );
    assert!(r[0].body.contains(lines[1]) && r[1].body.contains(lines[2]));
    assert!(
        r[1].prompt.contains("UX King asked you"),
        "the worker answers the reporter"
    );
    // Contract change (owner, Nov 5 2026, the 104r review: the handoff's thread opens beside the channel, the person can
    // post into it): the work still stays in the channel (the rows below are unchanged), and the models' exchange is also
    // kept as one `handoff` child of the channel, never in place of it.
    let all = s.threads().unwrap();
    assert_eq!(all.len(), threads + 1, "one thread for the one handoff");
    let child = all
        .iter()
        .find(|x| x.kind == "handoff")
        .expect("the handoff's thread");
    assert_eq!(child.parent_id, Some(t), "a child of the channel");
    let kinds: Vec<(String, Option<String>)> = s
        .messages(t, 0, 50)
        .unwrap()
        .into_iter()
        .map(|m| {
            (
                m.kind,
                s.message_authors(t)
                    .unwrap()
                    .into_iter()
                    .find(|a| a.0 == m.id)
                    .map(|a| a.1),
            )
        })
        .collect();
    let at = |k: &str, a: &str| (k.to_string(), Some(a.to_string()));
    assert_eq!(
        kinds,
        [
            at("text", "max"),
            at("text", "max"),
            at("text", "mate:ux"),
            at("handoff", "mate:ux"),
            at("text", "mate:xa"),
            at("text", "mate:ux")
        ],
        "one handoff row, each Pilot's post once, then the reporter's one report"
    );
    let row = s
        .messages(t, 0, 50)
        .unwrap()
        .into_iter()
        .find(|m| m.kind == "handoff")
        .unwrap();
    let row: serde_json::Value = serde_json::from_str(&row.body).unwrap();
    assert_eq!(
        (row["from"].as_str(), row["to"].as_str()),
        (Some("mate:ux"), Some("mate:xa"))
    );
    assert_eq!(
        row["thread"].as_i64(),
        Some(child.id),
        "the row names the handoff's thread"
    );
    // Called on alone, the worker hands nothing on: one reply, no report.
    let r = turn("@X Assistant status?".into()).await;
    assert_eq!(
        r.iter()
            .map(|x| (x.member_id.as_str(), x.report))
            .collect::<Vec<_>>(),
        [("mate:xa", false)]
    );
}

/// A Pilot added mid-thread to a channel seeded with the owner's real transcript
/// (factory-status/grokbot/01-transcripts/01-collabs-both-bots-handoff.md, Max's line as he wrote it) reads it all when
/// called on, and adding it wipes nothing: the earlier lines and the thread's side thread stay.
#[tokio::test]
async fn a_pilot_added_mid_thread_reads_the_seeded_transcript() {
    const MAX: &str = "so you guys both just did analysis on features for sequecne, ux king i need all of your tips and information on ux and so on for sequence, and x assistant your gen ui work needs impkeenting as well, im going to give this all to an agent i need detailed hand off docs and the neccsaray infroamtion around with it, email it to myself work together go";
    let s = store("collabs-seed");
    s.put_teammate(&mate("ux", "UX King", "")).unwrap();
    let t = s.create_thread("Sequence Collabs", "claude", None).unwrap();
    let side = s.create_thread("sub: gen ui", "claude", Some(t)).unwrap();
    s.add_thread_person(t, "max", "Max").unwrap();
    let chat = chat_id_of(t);
    let spec = |_: &Teammate, _: &str| {
        AgentSpec::for_cli(
            "claude",
            fake_claude(),
            "On it. My half goes in /workspace/handoff/ux/.",
        )
    };
    let turn = |text: &'static str| {
        let (s, chat) = (&s, chat.clone());
        async move {
            sequence_core::groupchat::chat_turn_with(
                |f| f(s),
                &chat,
                t,
                "max",
                text,
                &[],
                spec,
                |_, _| {},
            )
            .await
            .unwrap()
        }
    };
    assert!(turn(MAX).await.is_empty(), "no Pilot in the channel yet");
    s.add_thread_teammate(t, "ux", "max").unwrap().unwrap();
    let r = turn("@ux king your lane first").await;
    assert_eq!(r.len(), 1);
    assert!(
        r[0].prompt.contains(&format!("Max: {MAX}")),
        "it read the history it joined: {}",
        r[0].prompt
    );
    assert!(
        r[0].body.contains("/workspace/handoff/ux/"),
        "its status with the path is posted back"
    );
    let said = s.transcript(t, 10).unwrap();
    assert_eq!(
        said.len(),
        3,
        "nothing wiped, the reply in the same channel"
    );
    assert_eq!(said[0].body, MAX);
    assert_eq!(
        s.thread(side).unwrap().unwrap().parent_id,
        Some(t),
        "the side thread stays"
    );
}

#[test]
fn session_location_defaults_local_and_cloud_is_coming_soon() {
    let s = store("loc");
    let t = s.create_thread("x", "claude", None).unwrap();
    assert_eq!(s.session_location(t).unwrap(), Some(Location::Local));
    let e = s.set_session_location(t, "cloud").unwrap_err();
    assert_eq!(
        serde_json::to_value(&e).unwrap()["code"],
        json!("coming_soon")
    );
    assert_eq!(
        serde_json::to_value(&e).unwrap()["feature"],
        json!("cloud_sessions")
    );
    assert_eq!(
        s.session_location(t).unwrap(),
        Some(Location::Local),
        "nothing written"
    );
    assert_eq!(s.set_session_location(t, "LOCAL").unwrap(), Location::Local);
    assert_eq!(
        s.set_session_location(t, "mars").unwrap_err().code,
        "invalid_location"
    );
    assert_eq!(
        s.set_session_location(9999, "local").unwrap_err().code,
        "no_such_session"
    );
    assert_eq!(s.session_location(9999).unwrap(), None);
}

#[test]
fn rail_width_is_clamped_kept_and_lenient() {
    let d = tmp("rail");
    let path = d.join("agent-settings.json");
    assert_eq!(router::load(&path).rail_width(), RAIL_DEFAULT);
    let set = |v: serde_json::Value| -> AgentSettings {
        serde_json::from_value(json!({"ui": {"rail_width": v}})).unwrap()
    };
    assert_eq!(set(json!(300)).rail_width(), 300);
    assert_eq!(set(json!(10)).rail_width(), RAIL_MIN);
    assert_eq!(set(json!(9000)).rail_width(), RAIL_MAX);
    assert_eq!(set(json!(301.6)).rail_width(), 302);
    assert_eq!(set(json!("bad")).rail_width(), RAIL_DEFAULT);
    assert_eq!(set(json!(null)).rail_width(), RAIL_DEFAULT);

    router::save(&path, &set(json!(333))).unwrap();
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["ui"]["rail_width"], json!(333));
    assert_eq!(router::load(&path).rail_width(), 333);
    // A set without `ui` keeps the saved width.
    let other: AgentSettings = serde_json::from_value(json!({"permission": "skip"})).unwrap();
    assert_eq!(other.keep_ui(&router::load(&path)).rail_width(), 333);
    // A bad width in the file does not reset the rest.
    std::fs::write(
        &path,
        r#"{"archive_idle_minutes":5,"ui":{"rail_width":[1]}}"#,
    )
    .unwrap();
    let l = router::load(&path);
    assert_eq!((l.archive_idle_minutes, l.rail_width()), (5, RAIL_DEFAULT));
}

#[test]
fn schema_10_migrates_a_version_9_db() {
    let d = tmp("mig");
    let db = d.join("sequence.db");
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE threads(id INTEGER PRIMARY KEY, title TEXT, agent TEXT, status TEXT, parent_id INTEGER, updated_at INTEGER);
             CREATE TABLE messages(id INTEGER PRIMARY KEY, thread_id INTEGER, role TEXT, kind TEXT, body TEXT, created_at INTEGER);
             INSERT INTO threads(id,title,agent,status,updated_at) VALUES(1,'old','claude','idle',0);
             INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(1,'user','text','hi',0);
             PRAGMA user_version=9;",
        )
        .unwrap();
    }
    let s = Store::open(&db).unwrap();
    assert_eq!(s.session_location(1).unwrap(), Some(Location::Local));
    let tr = s.transcript(1, 10).unwrap();
    assert_eq!((tr[0].body.as_str(), tr[0].author.clone()), ("hi", None));
    assert!(s.members("p").unwrap().is_empty());
}

/// Still-open S7: two Pilots called on one ask split it (the first names the parts and takes its own, the second takes
/// its part from that line) or pair on it (the first works, the second reviews what it posted); a plain call to both
/// briefs neither.
#[tokio::test]
async fn two_called_pilots_split_or_pair_on_one_ask() {
    use sequence_core::groupchat::{share_of, Share};
    assert_eq!(
        share_of("@Ada @Bo split the launch page", 2),
        Some(Share::Split)
    );
    assert_eq!(share_of("@Ada @Bo pair on the fix", 2), Some(Share::Pair));
    assert_eq!(share_of("@Ada @Bo, one reviews", 2), Some(Share::Pair));
    assert_eq!(
        share_of("@Ada split it", 1),
        None,
        "one Pilot has no one to share with"
    );
    assert_eq!(
        share_of("@Ada @Bo splitting hairs", 2),
        None,
        "a word, not part of one"
    );

    let s = store("share");
    s.put_teammate(&mate("ada", "Ada", "Builder")).unwrap();
    s.put_teammate(&mate("bo", "Bo", "Reviewer")).unwrap();
    let t = s.create_thread("Launch", "claude", None).unwrap();
    s.add_thread_person(t, "max", "Max").unwrap();
    s.add_thread_teammate(t, "ada", "max").unwrap().unwrap();
    s.add_thread_teammate(t, "bo", "max").unwrap().unwrap();
    let spec = |_: &Teammate, p: &str| {
        AgentSpec::new(fake())
            .arg("-p")
            .arg(p)
            .env("FAKE_AGENT_DELAY", "0")
    };

    let r = group_turn(&s, t, "max", "@Ada @Bo split the launch page", spec)
        .await
        .unwrap();
    assert_eq!((r[0].name.as_str(), r[1].name.as_str()), ("Ada", "Bo"));
    assert!(
        r[0].prompt
            .contains("You lead a split with Bo: name one part of the ask for each of Ada, Bo"),
        "{}",
        r[0].prompt
    );
    assert!(
        r[1].prompt
            .contains("Ada named the parts above: do the one for Bo and only that."),
        "{}",
        r[1].prompt
    );
    assert!(
        r[1].prompt.contains(&format!("Ada: {}", r[0].body)),
        "Bo reads Ada's parts"
    );

    let r = group_turn(&s, t, "max", "@Ada @Bo pair on the fix", spec)
        .await
        .unwrap();
    assert!(r[0]
        .prompt
        .contains("You do the work; Bo reviews it after you."));
    assert!(r[1].prompt.contains("Ada did the work above: review it."));

    let r = group_turn(&s, t, "max", "@Ada @Bo what do you think?", spec)
        .await
        .unwrap();
    assert!(
        r.iter()
            .all(|x| !x.prompt.contains("You lead a split") && !x.prompt.contains("review it")),
        "a plain call briefs neither"
    );
}
