//! The link against the real engine, with fake agents and no account, token or network.
mod world;

use nova_link::model::{Act, Block, Call, Changes, Event, Kind, Link, Status};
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

/// A chat without what two windows may say a moment apart: when a call was heard, and what its output came to.
fn settled(window: &Window, session: &str) -> Vec<Block> {
    let mut chat = window.chats[session].clone();
    for block in &mut chat {
        if let Block::Work { calls, .. } = block {
            for call in calls {
                call.at_ms = 0;
                call.took_ms = call.took_ms.map(|_| 0);
                call.result.clear();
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
    assert_eq!(ask.options, ["Native", "Python"]);
    assert_eq!(window.sessions[&id].status, Status::Asks);
    window.act(Act::Answer {
        ask: ask.id,
        session: id.clone(),
        text: "Native".into(),
    });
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
    assert_eq!(ask.options.first().map(String::as_str), Some("Allow"));
    window.act(Act::Answer {
        ask: ask.id,
        session: id.clone(),
        text: "Use a branch".into(),
    });
    window.ended(&id, 2).await;
    let says = window.says(&id);
    assert!(says.contains("ask 0 Bash: deny"), "{says}");
    assert!(says.contains("Use a branch"), "{says}");
    assert!(window.failures().is_empty(), "{:?}", window.failures());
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
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asked().await, first, "the same question");

    let mut window = Window::open(&world.options);
    window.watch(&id);
    window.until("the question", |w| !w.asks.is_empty()).await;
    assert!(window.asks[0].text.contains("git push"));
    window
        .until("the row to ask", |w| w.sessions[&id].status == Status::Asks)
        .await;
    window.act(Act::Answer {
        ask: window.asks[0].id.clone(),
        session: id.clone(),
        text: "Allow".into(),
    });
    let second = |w: &Window| w.asks.iter().any(|a| a.text.contains("git tag"));
    window.until("the second question", second).await;
    assert!(window.says(&id).contains("ask 0 Bash: allow"));

    world.call("host.stop", json!({})).await;
    window.until("the loss", |w| w.why_lost().is_some()).await;
    window.until("the next engine", Window::is_ready).await;
    window.ended(&id, 1).await;
    assert!(window.asks.is_empty(), "{:?}", window.asks);
    assert!(!window.says(&id).contains("ask 1 Bash: allow"));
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
async fn a_chat_of_two_thousand_blocks_arrives_whole() {
    let world = World::new();
    let app = world.path("app");
    std::fs::create_dir_all(&app).unwrap();
    // Imported in one go: a row at a time takes most of a minute. The engine shows 2,000 lines of an imported chat.
    let line = |i: usize| Line {
        role: if i.is_multiple_of(2) { "user" } else { "agent" },
        text: format!("Line {i}. {}", "A sentence of the chat. ".repeat(20)),
        at: 1 + i as i64,
    };
    let lines = (0..2000).map(line).collect();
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
        .until("the chat", |w| w.chats.contains_key(&id))
        .await;
    println!("2,000 blocks in {} ms", asked.elapsed().as_millis());
    assert_eq!(window.chats[&id].len(), 2000);
}
