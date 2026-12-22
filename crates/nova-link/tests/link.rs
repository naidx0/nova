//! The link against the real engine, with fake agents and no account, token or network.
mod world;

use nova_link::model::{
    Act, Ask, Block, Call, Changes, Event, How, Kind, Link, Pick, Reply, Start, Status, Want,
};
use sequence_core::history_import::{Line, Session};
use serde_json::json;
use std::time::{Duration, Instant};
use world::{Claims, Relay, Window, World};

fn calls(window: &Window, session: &str) -> Vec<Call> {
    let chat = window.chats[session].iter();
    let calls = chat.filter_map(|b| match b {
        Block::Work { calls, .. } => Some(calls.clone()),
        _ => None,
    });
    calls.flatten().collect()
}

/// A chat without what two windows may say a moment apart: when a call was heard, and how long it took by that.
fn settled(window: &Window, session: &str) -> Vec<Block> {
    let mut chat = window.chats[session].clone();
    for block in &mut chat {
        if let Block::Work { calls, .. } = block {
            for call in calls {
                call.at_ms = 0;
                call.took_ms = None;
            }
        }
    }
    chat
}

async fn stored_length(world: &World, session: &str) -> u64 {
    loop {
        let detail = world.call("detail", json!({"thread":session})).await;
        let last = detail["messages"].as_array().and_then(|rows| rows.last());
        let last = last
            .and_then(|row| row["body"].as_str())
            .unwrap_or_default();
        let last = serde_json::from_str::<serde_json::Value>(last).unwrap_or_default();
        if last["type"] == "exit" {
            return last["duration_ms"].as_u64().unwrap();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn failure(event: &Event) -> &str {
    match event {
        Event::Failed { why, .. } => why,
        _ => "",
    }
}

#[tokio::test]
async fn it_starts_an_engine_streams_an_answer_and_a_second_window_joins() {
    let mut world = World::new();
    let answer: String = (0..60).map(|i| format!("word{i} ")).collect();
    std::fs::write(world.path("answer.txt"), &answer).unwrap();
    let file = world.path("answer.txt");
    world.env("FAKE_REPLY_FILE", file);
    world.env("FAKE_REPLY_MS", "25");
    let mut window = world.ready().await;
    let id = window.start("Say it").await;
    window.ended(&id, 1).await;

    let grew = window
        .log
        .iter()
        .filter(|e| matches!(e, Event::Text { .. }));
    assert!(grew.count() > 5, "the answer came word by word");
    let chat = window.chats[&id].clone();
    assert!(matches!(&chat[0], Block::You { text, queued: false } if text == "Say it"));
    assert_eq!(window.says(&id).trim(), answer.trim());
    window
        .until("the row to say it is done", |w| {
            w.sessions[&id].status == Status::Done && w.sessions[&id].now.starts_with("word0")
        })
        .await;
    assert!(window.failures().is_empty(), "{:?}", window.failures());

    let pid = world.host()["pid"].clone();
    let mut second = Window::open(&world.options);
    second.watch(&id);
    second
        .until("the second window", |w| w.turns(&id) == 1)
        .await;
    assert_eq!(second.chats[&id], chat, "both windows read the same");
    assert_eq!(world.host()["pid"], pid, "one engine for both");

    window.act(Act::Send {
        session: id.clone(),
        text: "Again".into(),
    });
    window.ended(&id, 2).await;
    second.ended(&id, 2).await;
    assert_eq!(second.chats[&id], window.chats[&id]);
    window.act(Act::Rename {
        session: id.clone(),
        title: "Words".into(),
    });
    window.act(Act::Settle {
        session: id.clone(),
        on: true,
    });
    window
        .until("the new title", |w| {
            w.sessions[&id].title == "Words" && w.sessions[&id].settled
        })
        .await;
}

#[tokio::test]
async fn a_question_waits_for_its_answer_and_a_no_carries_its_reason() {
    let world = World::new();
    let mut window = world.ready().await;
    let id = window.start("NARRATE ASK please").await;
    window.until("the question", |w| !w.asks.is_empty()).await;
    let ask = window.asks[0].clone();
    assert_eq!(ask.text, "Which runtime should the brief assume?");
    let want = Want::Choice {
        options: ["Native", "Python"].map(String::from).into(),
        many: false,
        own: true,
    };
    assert_eq!((&ask.want, &ask.session), (&want, &id));
    assert_eq!(window.sessions[&id].status, Status::Asks);
    window.answer(&ask, picks(&["Rust"]));
    window
        .until("no such choice", |w| !w.failures().is_empty())
        .await;
    window.answer(&ask, picks(&["Native"]));
    window.ended(&id, 1).await;
    assert!(window.asks.is_empty());
    let chat = &window.chats[&id];
    let titles: Vec<_> = (chat.iter())
        .filter_map(|b| match b {
            Block::Work { title, calls, .. } => Some((title.as_str(), calls.len())),
            _ => None,
        })
        .collect();
    assert!(!titles.is_empty() && titles.iter().all(|(t, _)| !t.is_empty()));
    assert!(window
        .says(&id)
        .ends_with("with a pluggable training step."));
    window
        .until("what the tests said", |w| {
            calls(w, &id)
                .iter()
                .any(|c| c.target == "npm test" && c.result == "42 passed")
        })
        .await;
    let done = calls(&window, &id);
    assert!(done
        .iter()
        .all(|c| c.took_ms.is_some() && !c.failed && c.at_ms > 0));
    let read = done.iter().find(|c| c.kind == Kind::Read);
    assert_eq!(
        read.map(|c| c.target.as_str()),
        Some("NOTES.md"),
        "below the folder"
    );
    let paced = |kind: Kind| -> u32 {
        let paces = window.log.iter().filter_map(|e| match e {
            Event::Pace {
                kind: k, amount, ..
            } if *k == kind => Some(*amount),
            _ => None,
        });
        paces.sum()
    };
    assert!(paced(Kind::Think) > 0 && paced(Kind::Run) > 0);

    let mode = json!({"thread":id,"model":"default","mode":"default","provider":"claude"});
    world.call("mode", mode).await;
    window.act(Act::Send {
        session: id.clone(),
        text: "ASK Bash git push".into(),
    });
    window.until("the approval", |w| !w.asks.is_empty()).await;
    let ask = window.asks[0].clone();
    assert!(ask.text.contains("git push"), "{}", ask.text);
    assert!(matches!(ask.want, Want::Permission { .. }));
    assert_eq!(ask.full, "git push");
    window.answer(&ask, Reply::Refuse("Use a branch".into()));
    window.ended(&id, 2).await;
    let says = window.says(&id);
    assert!(says.contains("ask 0 Bash: deny"), "{says}");
    assert!(says.contains("Use a branch"), "{says}");
    assert_eq!(window.failures().len(), 1, "{:?}", window.failures());
}

fn picks(list: &[&str]) -> Reply {
    Reply::Picks(list.iter().map(|p| p.to_string()).collect())
}

/// Nothing runs while a question waits, however long nobody looks. Only an engine that ends takes the question with it.
#[tokio::test]
async fn a_question_waits_with_no_window_open_and_ends_only_with_its_engine() {
    let world = World::new();
    drop(world.ready().await);
    let send = json!({
        "project":world.path("Studio"),"provider":"claude","model":"default","effort":"",
        "permission_mode":"default","text":"ASK Bash git push\nASK Bash git tag"});
    let id = world.call("send", send).await;
    let id = id.as_str().unwrap().to_owned();
    // Each call here is a window that comes and goes.
    let asked = || async { world.call("home", json!({})).await["pending"].clone() };
    let since = std::time::Instant::now();
    let first = loop {
        let pending = asked().await;
        if !pending[0].is_null() {
            break pending;
        }
        assert!(since.elapsed().as_secs() < 20, "no question waits");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    // wait: nothing tells of a question that was not dropped.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asked().await, first, "the same question");

    let mut window = Window::open(&world.options);
    window.watch(&id);
    window.until("the question", |w| !w.asks.is_empty()).await;
    assert!(window.asks[0].text.contains("git push"));
    window
        .until("the row to ask", |w| w.sessions[&id].status == Status::Asks)
        .await;
    window.answer(&window.asks[0], Reply::Allow);
    let second = |w: &Window| w.asks.iter().any(|a| a.text.contains("git tag"));
    window.until("the second question", second).await;
    let allowed = |w: &Window| w.says(&id).contains("ask 0 Bash: allow");
    window.until("the yes to reach the agent", allowed).await;

    world.call("host.stop", json!({})).await;
    window.until("the loss", |w| w.why_lost().is_some()).await;
    window.until("the next engine", Window::is_ready).await;
    window.ended(&id, 1).await;
    assert!(window.asks.is_empty(), "{:?}", window.asks);
    assert!(!window.says(&id).contains("ask 1 Bash: allow"));
}

/// The engine counts its questions from one again each time it starts: the name alone would let a yes to the old one
/// allow the new one.
#[tokio::test]
async fn a_yes_reaches_only_the_question_it_was_given_to() {
    let world = World::new();
    let mut window = world.ready().await;
    let id = window.start("Hello").await;
    window.ended(&id, 1).await;
    let mode = json!({"thread":id,"model":"default","mode":"default","provider":"claude"});
    world.call("mode", mode).await;
    let ask = |command: &str| Act::Send {
        session: id.clone(),
        text: format!("ASK Bash {command}"),
    };
    window.act(ask("git tag"));
    window.until("a question", |w| !w.asks.is_empty()).await;
    let old = window.asks[0].clone();
    // Words are never permission, whatever they say.
    window.answer(&old, Reply::Words("Allow".into()));
    window.until("it back", |w| w.failures().len() == 1).await;
    assert!(!window.asks[0].sending);

    world.kill();
    window.until("the loss", |w| w.why_lost().is_some()).await;
    window.until("it to go", |w| w.asks.is_empty()).await;
    window.until("the next engine", Window::is_ready).await;
    window.act(ask("git push"));
    window.until("a new question", |w| !w.asks.is_empty()).await;
    let new = window.asks[0].clone();
    let name = |a: &Ask| (a.id.session.clone(), a.id.request.clone());
    assert_eq!(name(&old), name(&new), "the engine's own name is the same");
    assert_ne!(old.id, new.id);
    let before = window.failures().len();
    window.answer(&old, Reply::Allow);
    window
        .until("the old yes back", |w| w.failures().len() > before)
        .await;
    let back = Event::Unanswered {
        ask: old.id,
        reply: Reply::Allow,
        why: "That question is no longer waiting.".into(),
    };
    assert_eq!(window.log.last(), Some(&back));
    assert_eq!(window.asks, std::slice::from_ref(&new), "it still waits");
    window.answer(&new, Reply::Refuse(String::new()));
    let denied = |w: &Window| w.says(&id).contains("ask 0 Bash: deny");
    window.until("the no", denied).await;
    assert!(!window.says(&id).contains("ask 0 Bash: allow"));
}

/// Both are asked in a chat the list does not show, or not as a run's question.
#[tokio::test]
async fn questions_of_side_agents_and_on_cards_reach_the_window() {
    let world = World::new();
    let mut window = world.ready().await;
    let task = json!({"agent":"claude","title":"Notes","prompt":"ASK Bash git push"});
    let card = json!({"question":"Ship it?","options":["Ship","Hold"]});
    let lead = window.start("Hello").await;
    window.ended(&lead, 1).await;
    let mode = json!({"thread":lead,"model":"default","mode":"default","provider":"claude"});
    world.call("mode", mode).await;
    window.act(Act::Send {
        session: lead.clone(),
        text: format!("MCP delegate {task}\nMCP approval_ask {card}"),
    });
    // It may not hand work on without a yes.
    window.until("its first", |w| !w.asks.is_empty()).await;
    window.answer(&window.asks[0], Reply::Allow);
    let from = |w: &Window| w.asks.iter().find(|a| a.from.is_some()).cloned();
    let ship = |w: &Window| w.asks.iter().find(|a| a.text == "Ship it?").cloned();
    window
        .until("both questions", |w| from(w).is_some() && ship(w).is_some())
        .await;
    let (side, ship) = (from(&window).unwrap(), ship(&window).unwrap());
    assert_eq!(
        (&side.session, side.from.as_deref()),
        (&lead, Some("Notes"))
    );
    assert_ne!(side.id.session, lead);
    assert_eq!((&ship.session, ship.refuse), (&lead, false));
    window.answer(&ship, Reply::Words("Ship".into()));
    window
        .until("the words back", |w| !w.failures().is_empty())
        .await;
    window.answer(&ship, picks(&["Ship"]));
    let shipped = |w: &Window| w.says(&lead).contains("\"answer\": \"Ship\"");
    window.until("the pick to reach the agent", shipped).await;
    window.answer(&side, Reply::Allow);
    window
        .until("no more questions", |w| w.asks.is_empty())
        .await;
}

#[tokio::test]
async fn a_start_carries_its_name_to_what_came_of_it() {
    let world = World::new();
    let mut window = world.ready().await;
    let good = [window.new_start("STREAM 200 20"), window.new_start("Hello")];
    let mut bad = window.new_start("Tidy up");
    (bad.how, bad.computer) = (How::Background, Some("nobody".into()));
    for start in good.iter().chain([&bad]) {
        window.act(Act::Start(start.clone()));
    }
    let came = |e: &&Event| matches!(e, Event::Started { .. } | Event::NotStarted { .. });
    let all = |w: &Window| w.log.iter().filter(came).count() == 3;
    window.until("all three", all).await;
    let sessions = good.each_ref().map(|s| window.started(&s.id).unwrap());
    for (start, session) in good.iter().zip(&sessions) {
        window.watch(session);
        window.ended(session, 1).await;
        let first = window.chats[session].first();
        assert!(matches!(first, Some(Block::You { text, .. }) if *text == start.text));
    }
    let not = |w: &Window| {
        w.log.iter().find_map(|e| match e {
            Event::NotStarted { start, maybe, .. } => Some((start.clone(), *maybe)),
            _ => None,
        })
    };
    assert_eq!(not(&window), Some((bad, false)), "with all it was given");
}

/// What a list shows of a session nobody opened, and that a new window reads the same at once.
#[tokio::test]
async fn a_row_says_what_its_session_does_and_what_it_changed() {
    let world = World::new();
    let mut window = world.ready().await;
    // Changed by hand: not this session's work.
    std::fs::write(world.path("Studio/mine.txt"), "x\n").unwrap();
    let go = world.path("go");
    let file = |name: &str| world.path("Studio").join(name);
    let edit = |name: &str, new: &str| json!({"tool":"Edit","result":"ok","input":{"file_path":file(name),"old_string":"a","new_string":new}});
    let calls = [
        edit("src/a.rs", "b\nc"),
        edit("src/a.rs", "d"),
        edit("src/b.rs", "e"),
        json!({"tool":"Bash","input":{"command":"npm test"},"result":"42 passed","until":go}),
    ];
    let text: String = calls.iter().map(|c| format!("CALL {c}\n")).collect();
    let send = json!({"project":world.path("Studio"),"provider":"claude","model":"default","effort":"","text":text});
    let epoch = std::time::UNIX_EPOCH.elapsed().unwrap();
    let before = epoch.as_millis() as i64;
    let id = world.call("send", send).await;
    let id = id.as_str().unwrap().to_owned();
    let row = |w: &Window| w.sessions.get(&id).cloned().unwrap_or_default();
    let runs = |w: &Window| row(w).now == "Running npm test";
    window.until("the command", runs).await;
    let mut second = Window::open(&world.options);
    second.until("the list", |w| !w.sessions.is_empty()).await;
    let changes = Changes {
        files: Some(2),
        added: 4,
        removed: 3,
    };
    for (which, window) in [("live", &mut window), ("read", &mut second)] {
        window
            .until(which, |w| row(w).changes == Some(changes))
            .await;
        let row = row(window);
        assert_eq!(
            (row.now.as_str(), row.kind),
            ("Running npm test", Some(Kind::Run))
        );
        assert_eq!(row.status, Status::Working);
        assert!(row.began_ms.is_some_and(|at| at >= before), "{row:?}");
    }
    std::fs::write(&go, "").unwrap();
    let done = |w: &Window| row(w).status == Status::Done;
    window.until("the end", done).await;
    let after = |w: &Window| (row(w).kind, row(w).began_ms, row(w).changes);
    assert_eq!(after(&window), (None, None, Some(changes)));

    world.call("host.stop", json!({})).await;
    let mut next = Window::open(&world.options);
    next.until("the list again", |w| !w.sessions.is_empty())
        .await;
    assert_eq!(after(&next), (None, None, Some(changes)));
}

/// What came of a call is stored with it: a window that opens later shows it for older turns too, and what was printed or
/// read is in none of it.
#[tokio::test]
async fn an_older_turn_still_says_what_came_of_its_calls() {
    let world = World::new();
    let mut window = world.ready().await;
    let made = [
        json!({"tool":"Bash","input":{"command":"npm test"},"result":"it printed\n42 passed"}),
        json!({"tool":"Read","input":{"file_path":world.path("Studio/a.rs")},"result":"     1\tit held\n     2\t"}),
    ];
    let text: String = made.iter().map(|c| format!("CALL {c}\n")).collect();
    let id = window.start(&text).await;
    window.ended(&id, 1).await;
    window.act(Act::Send {
        session: id.clone(),
        text: "NARRATE".into(),
    });
    window.ended(&id, 2).await;
    let mut later = Window::open(&world.options);
    later.until("the list", |w| !w.sessions.is_empty()).await;
    later.act(Act::Watch {
        session: id.clone(),
        on: true,
    });
    later.ended(&id, 2).await;
    for window in [&window, &later] {
        let first: Vec<_> = calls(window, &id).into_iter().take(2).collect();
        let first: Vec<_> = first.iter().map(|c| c.result.as_str()).collect();
        assert_eq!(first, ["42 passed", "2 lines"]);
    }
    let detail = world.call("detail", json!({"thread":id})).await;
    let rows = detail["messages"].as_array().unwrap().iter();
    let steps: String = rows
        .filter_map(|r| r["body"].as_str())
        .filter(|body| body.contains(r#""type":"step""#))
        .collect();
    assert!(steps.contains("2 lines"), "{steps}");
    assert!(!steps.contains("it printed") && !steps.contains("it held"));
    assert_eq!(detail["detail"]["account"], "cli", "the person's own plan");
}

#[tokio::test]
async fn stop_ends_the_turn_and_says_so() {
    let world = World::new();
    let mut window = world.ready().await;
    let id = window.start("STREAM 3000 20").await;
    window.until("some words", |w| w.says(&id).len() > 40).await;
    window.act(Act::Stop {
        session: id.clone(),
    });
    window.ended(&id, 1).await;
    let last = window.chats[&id].last();
    let stopped = Status::Stopped;
    assert!(
        matches!(last, Some(Block::Ended { status, .. }) if *status == stopped),
        "{last:?}"
    );
    window
        .until("the row to stop", |w| w.sessions[&id].status == stopped)
        .await;
}

/// Cut in the middle of an answer, twice: once the rest is said while nobody listens, once after coming back.
#[tokio::test]
async fn a_dropped_connection_loses_and_repeats_nothing() {
    let world = World::new();
    let first = world.ready().await;
    let relay = Relay::new(&world, Claims::default()).await;
    let mut window = Window::open(&relay.options);
    window
        .until("the relay", |w| w.is_ready() && !w.projects.is_empty())
        .await;
    for (turn, away) in [(1, true), (2, false)] {
        let go = world.path(&format!("go{turn}"));
        let id = window
            .start(&format!("NARRATE UNTIL {}", go.display()))
            .await;
        let half = "Nothing matched, so the brief starts from the notes alone.";
        window
            .until("half the answer", |w| w.says(&id).contains(half))
            .await;
        relay.cut();
        window.until("the loss", |w| w.why_lost().is_some()).await;
        assert!(window.says(&id).contains(half), "what was shown stays");
        window.act(Act::Send {
            session: id.clone(),
            text: "Hello?".into(),
        });
        let unsent =
            |e: &Event| matches!(e, Event::Failed { unsent: Some(t), .. } if t == "Hello?");
        window
            .until("the words back", |w| w.log.iter().any(unsent))
            .await;
        window.log.clear();
        if away {
            std::fs::write(&go, "").unwrap();
            let done = |h: &serde_json::Value| h["workbench"]["threads"][0]["status"] == "Done";
            while !done(&world.call("home", json!({})).await) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        relay.mend();
        window.until("the link again", Window::is_ready).await;
        if !away {
            std::fs::write(&go, "").unwrap();
        }
        window.ended(&id, 1).await;
        let again = |e: &&Event| matches!(e, Event::Chat { session, at: 0, .. } if *session == id);
        assert_eq!(
            window.log.iter().filter(again).count(),
            0,
            "only what changed is sent"
        );
        let mut fresh = Window::open(&world.options);
        fresh.watch(&id);
        fresh.ended(&id, 1).await;
        // The length is worked out until the engine's own is stored, a moment after the turn is over.
        let took = stored_length(&world, &id).await;
        for window in [&mut window, &mut fresh] {
            let last = |w: &Window| w.chats[&id].last().cloned();
            let right = |w: &Window| matches!(last(w), Some(Block::Ended { took_ms, .. }) if took_ms == took);
            window.until("the engine's own length", right).await;
        }
        assert_eq!(settled(&window, &id), settled(&fresh, &id));
        assert_eq!(window.says(&id).matches(half).count(), 1);
    }
    drop(first);
}

#[tokio::test]
async fn an_engine_that_dies_is_started_again() {
    let world = World::new();
    let mut window = world.ready().await;
    let id = window.start("NARRATE").await;
    window.ended(&id, 1).await;
    let chat = settled(&window, &id);
    let pid = world.host()["pid"].clone();
    world.kill();
    window.until("the loss", |w| w.why_lost().is_some()).await;
    window.until("the next engine", Window::is_ready).await;
    assert_ne!(world.host()["pid"], pid);
    window.act(Act::Send {
        session: id.clone(),
        text: "NARRATE".into(),
    });
    window.ended(&id, 2).await;
    assert_eq!(settled(&window, &id)[..chat.len()], chat[..]);
}

#[tokio::test]
async fn a_shell_answers_and_outlives_a_dropped_connection() {
    let world = World::new();
    let mut first = world.ready().await;
    let id = first.start("NARRATE").await;
    let relay = Relay::new(&world, Claims::default()).await;
    let mut window = Window::open(&relay.options);
    window.act(Act::TermOpen {
        id: "one".into(),
        session: id,
        cols: 80,
        rows: 24,
    });
    let write = |window: &Window, text: &str| {
        window.act(Act::TermWrite {
            id: "one".into(),
            bytes: text.into(),
        });
    };
    let shows =
        |text: &'static str| move |w: &Window| w.terms.get("one").is_some_and(|t| t.contains(text));
    if cfg!(windows) {
        // Its console asks where the cursor is, and waits for the answer.
        window.until("the console", shows("\x1b[6n")).await;
        write(&window, "\x1b[1;1R");
    }
    // The brackets around the value never appear in what was typed.
    let (set, get) = match cfg!(windows) {
        true => ("set PROBE=abcd\r", "echo [%PROBE%]\r"),
        false => ("PROBE=abcd\r", "echo [$PROBE]\r"),
    };
    write(&window, set);
    write(&window, get);
    window.until("the shell's answer", shows("[abcd]")).await;
    window.act(Act::TermSize {
        id: "one".into(),
        cols: 100,
        rows: 30,
    });
    relay.cut();
    window.until("the loss", |w| w.why_lost().is_some()).await;
    relay.mend();
    window.until("the link again", Window::is_ready).await;
    window.terms.clear();
    write(&window, get);
    window.until("the same shell", shows("[abcd]")).await;
    write(&window, "exit\r");
    window.until("its end", |w| w.ended == ["one"]).await;
}

/// The person's own program, in the project's folder: no session, no words, and only what the terminal shows.
#[tokio::test]
async fn an_agent_starts_in_a_terminal_as_the_person_would_start_it() {
    let world = World::new();
    let mut window = world.ready().await;
    let start = |id: &str, provider: &str| Start {
        id: id.into(),
        project: world.path("Studio").to_string_lossy().into_owned(),
        text: "Hello there".into(),
        pick: Some(Pick {
            provider: provider.into(),
            ..Pick::default()
        }),
        how: How::Terminal,
        ..Start::default()
    };
    window.act(Act::Start(start("s0", "nobody")));
    let refused = |e: &Event| {
        matches!(e, Event::NotStarted { start, why, maybe: false }
            if start.id == "s0" && why.contains("not installed"))
    };
    window
        .until("the refusal", |w| w.log.iter().any(refused))
        .await;
    window.act(Act::Start(start("s1", "claude")));
    let opened = |e: &Event| matches!(e, Event::StartedIn { start } if start.id == "s1" && start.text == "Hello there");
    window
        .until("the terminal", |w| w.log.iter().any(opened))
        .await;
    let shows =
        |text: &'static str| move |w: &Window| w.terms.get("s1").is_some_and(|t| t.contains(text));
    if cfg!(windows) {
        window.until("the console", shows("\x1b[6n")).await;
        window.act(Act::TermWrite {
            id: "s1".into(),
            bytes: "\x1b[1;1R".into(),
        });
    }
    window
        .until("the program", shows("[Studio, own sign-in]"))
        .await;
    assert!(window.sessions.is_empty());
}

#[tokio::test]
async fn an_engine_it_cannot_use_is_named_and_noise_is_ignored() {
    let world = World::new();
    let first = world.ready().await;
    let refused = [
        (
            Claims {
                version: Some("9.9.9"),
                ..Claims::default()
            },
            "is version 9.9.9",
        ),
        (
            Claims {
                version: Some(""),
                ..Claims::default()
            },
            "older than this window",
        ),
        (
            Claims {
                wrong_key: true,
                ..Claims::default()
            },
            "did not accept",
        ),
    ];
    for (claims, want) in refused {
        let relay = Relay::new(&world, claims).await;
        let mut window = Window::open(&relay.options);
        window.act(Act::Stop {
            session: "1".into(),
        });
        window.until("a reason", |w| w.why_lost().is_some()).await;
        assert!(
            window.why_lost().unwrap().contains(want),
            "{:?}",
            window.link
        );
        window
            .until("the act back", |w| !w.failures().is_empty())
            .await;
        assert!(failure(window.failures()[0]).contains("not connected"));
        let _ = std::fs::remove_dir_all(world.path("relay"));
    }
    let noise = Claims {
        noise: true,
        ..Claims::default()
    };
    let relay = Relay::new(&world, noise).await;
    let mut window = Window::open(&relay.options);
    window
        .until("the link", |w| w.is_ready() && !w.projects.is_empty())
        .await;
    let id = window.start("NARRATE").await;
    window.ended(&id, 1).await;
    assert_eq!(window.link, Some(Link::Ready));
    drop(first);
}

#[tokio::test]
async fn files_and_changes_come_from_the_sessions_folder() {
    let world = World::new();
    let studio = world.path("Studio");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        sequence_core::process::hide_console(&mut git);
        let done = git
            .args(["-c", "user.name=Nova", "-c", "user.email=nova@example.com"])
            .args(args)
            .current_dir(&studio)
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    std::fs::create_dir(studio.join("src")).unwrap();
    std::fs::write(studio.join("src/a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(studio.join("read.md"), "hi\n").unwrap();
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    std::fs::write(studio.join("src/a.txt"), "one\nthree\n").unwrap();
    let mut window = world.ready().await;
    window
        .until("the branch", |w| {
            w.projects[0].branch.as_deref() == Some("main")
        })
        .await;
    let id = window.start("NARRATE").await;
    window.ended(&id, 1).await;
    window.act(Act::Files {
        session: id.clone(),
        folder: String::new(),
    });
    window.act(Act::Diffs {
        session: id.clone(),
    });
    let diffs = |w: &Window| -> Vec<_> {
        let diffs = w.log.iter().filter_map(|e| match e {
            Event::Diffs { files, .. } => Some(files.clone()),
            _ => None,
        });
        diffs.collect()
    };
    window.until("both diffs", |w| diffs(w).len() == 2).await;
    let both = diffs(&window);
    let counts = |i: usize| {
        (
            both[i][0].path.as_str(),
            both[i][0].added,
            both[i][0].removed,
        )
    };
    assert_eq!(counts(0), ("src/a.txt", 1, 1));
    assert!(both[0][0].lines.is_empty(), "names first");
    let lines: Vec<_> = both[1][0].lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(lines, ["one", "two", "three"]);
    let listed = |w: &Window| {
        w.log.iter().find_map(|e| match e {
            Event::Files { entries, .. } => Some(entries.clone()),
            _ => None,
        })
    };
    window.until("the files", |w| listed(w).is_some()).await;
    let entries = listed(&window).unwrap();
    assert_eq!(
        entries,
        [("src".to_owned(), true), ("read.md".to_owned(), false)]
    );
    assert!(window.failures().is_empty(), "{:?}", window.failures());
}

#[tokio::test]
async fn a_long_chat_arrives_from_its_end_and_whole_when_asked() {
    let world = World::new();
    let app = world.path("app");
    std::fs::create_dir_all(&app).unwrap();
    // Imported in one go: a row at a time takes most of a minute.
    let line = |i: usize| Line {
        role: if i.is_multiple_of(2) { "user" } else { "agent" },
        text: format!("Line {i}. {}", "A sentence of the chat. ".repeat(20)),
        at: 1 + i as i64,
    };
    let lines = (0..2500).map(line).collect();
    let session = Session {
        key: "long".into(),
        title: "Long".into(),
        at: 1,
        lines,
        long_lines: 0,
    };
    let store = sequence_core::Store::open(app.join("sequence.db")).unwrap();
    let id = store.import_project_session("claude", &session, "long", "", "", None);
    let id = id.unwrap().unwrap().to_string();
    drop(store);
    let mut window = world.ready().await;
    let asked = Instant::now();
    window.watch(&id);
    window
        .until("the chat", |w| w.earlier.contains_key(&id))
        .await;
    println!("2,000 blocks in {} ms", asked.elapsed().as_millis());
    assert_eq!(window.chats[&id].len(), 2000);
    let starts = |window: &Window, words: &str| match &window.chats[&id][0] {
        Block::You { text, .. } => text.starts_with(words),
        _ => false,
    };
    assert!(starts(&window, "Line 500."));
    assert!(window.earlier[&id]);
    window.act(Act::Earlier {
        session: id.clone(),
    });
    window
        .until("the start of the chat", |w| !w.earlier[&id])
        .await;
    assert_eq!(window.chats[&id].len(), 2500);
    assert!(starts(&window, "Line 0."));
}
