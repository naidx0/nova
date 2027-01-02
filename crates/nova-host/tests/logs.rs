//! What the programs of agents wrote down themselves, counted a second time by a script of its own.

use crate::{
    desk::{Window, puppet::*},
    house::{Seat, here},
};
use nova_agents::{Acp, Agent, Claude, Codex, process::Home};
use nova_host::{Limits, Options, Within};
use nova_model::{
    Act, Down, Get, Got, ThingId, Up,
    health::{Logged, Ran},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

fn puts(file: &Path, lines: &[Value]) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut to = OpenOptions::new().create(true).append(true).open(file).unwrap();
    lines.iter().for_each(|it| writeln!(to, "{it}").unwrap());
}

/// Each part of an answer is a line, and only the last one has all of its tokens.
fn claude(session: &str, id: u64, model: &str) -> [Value; 2] {
    [id, 40 * id].map(|output| {
        let usage = json!({"input_tokens": 3, "cache_creation_input_tokens": 100 * id, "cache_read_input_tokens": 77_000, "output_tokens": output});
        json!({"type": "assistant", "sessionId": session, "requestId": format!("r{id}"), "timestamp": "2026-12-20T09:14:59.120Z",
            "message": {"id": format!("m{id}"), "model": model, "usage": usage, "content": [{"type": "text", "text": "\"output_tokens\": 9"}]}})
    })
}

fn codex(n: u64) -> Value {
    let counts = |n: u64| json!({"input_tokens": 900 * n, "cached_input_tokens": 500 * n, "output_tokens": 30 * n, "reasoning_output_tokens": n});
    json!({"timestamp": "2026-12-20T09:20:00Z", "type": "event_msg", "payload": {"type": "token_count",
        "info": {"total_token_usage": counts(n * (n + 1) / 2), "last_token_usage": counts(n)}}})
}

async fn asks(w: &mut Seat, id: u64) -> Logged {
    loop {
        w.up(&Up::Get { id, get: Get::Logged { since: 1 } });
        let got = loop {
            if let Down::Got { id: of, got } = w.hear().await.unwrap()
                && of == id
            {
                break got.unwrap();
            }
        };
        let Got::Logged(it) = got else { panic!("{got:?}") };
        if it.read == 100 {
            return it;
        }
    }
}

fn by_model(all: &Logged, agent: &str) -> BTreeMap<String, u64> {
    let mut sums = BTreeMap::new();
    all.elsewhere
        .iter()
        .filter(|it| it.agent == agent)
        .for_each(|it| *sums.entry(it.model.clone()).or_default() += it.tokens);
    sums
}

fn starts(folder: &Path, agents: Vec<Arc<dyn Agent>>, limits: Limits) -> Within {
    let options = Options {
        folder: folder.into(),
        name: "The computer".into(),
        agents,
        limits,
        tools: None,
        outside: vec![],
        keys: None,
    };
    Within::new(options, None)
}

fn codex_at(home: &Path) -> Arc<dyn Agent> {
    let home = Some(Home { word: "CODEX_HOME", folder: home.into(), not: &[] });
    Arc::new(Codex { program: "/nowhere/codex".into(), home })
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_programs_wrote_down_is_counted_once_and_as_a_script_counts_it() {
    let folder = tempfile::tempdir().unwrap();
    let homes = ["claude", "codex"].map(|it| folder.path().join("made up").join(it));
    let [projects, sessions] = [homes[0].join("projects/shop"), homes[1].join("sessions/2026/12/20")];
    let first: Vec<_> = (1..60).flat_map(|n| claude("one", n, if n % 3 == 0 { "opus" } else { "sonnet" })).collect();
    puts(&projects.join("one.jsonl"), &first);
    // It goes on from the first, repeats all of it and says more. A person quotes one, and one line is broken.
    let again = (1..60).flat_map(|n| claude("two", n, if n % 3 == 0 { "opus" } else { "sonnet" }));
    puts(&projects.join("two.jsonl"), &again.chain(claude("two", 60, "opus")).collect::<Vec<_>>());
    puts(&projects.join("two/subagents/helper.jsonl"), &claude("two", 61, "haiku"));
    puts(
        &projects.join("two.jsonl"),
        &[json!({"type": "user", "message": {"content": first[0]}}), json!("\"output_tokens\"")],
    );
    let when = "2026-12-20T09:19:59.500Z";
    let meta = |id: &str, by: &str| json!({"timestamp": when, "type": "session_meta", "payload": {"id": id, "originator": by}});
    let model = |it: &str| json!({"type": "turn_context", "payload": {"model": it}});
    let talk = [meta("one", "codex_cli_rs"), model("sol"), codex(1), codex(1), codex(2), model("astra"), codex(3)];
    puts(&sessions.join("rollout-one.jsonl"), &talk);
    // It repeats the first at once, and works later.
    let mut own = codex(4);
    own["timestamp"] = "2026-12-20T09:20:09Z".into();
    puts(&sessions.join("rollout-two.jsonl"), &[&[meta("two", "codex_cli_rs")], &talk[..], &[own]].concat());

    let agents: Vec<Arc<dyn Agent>> = vec![
        Claude::new("/nowhere/claude").at(&homes[0]).unwrap(),
        Arc::new(Codex {
            program: "/nowhere/codex".into(),
            home: Some(Home { word: "CODEX_HOME", folder: homes[1].clone(), not: &[] }),
        }),
    ];
    let _host = starts(folder.path(), agents, Limits::default());
    let mut w = here(folder.path()).await;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/count-logs.py");
    let counts = |agent: &str, home: &Path| -> BTreeMap<String, u64> {
        let said = Command::new("python3").arg(&script).arg(agent).arg(home).output().unwrap();
        assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
        serde_json::from_slice(&said.stdout).unwrap()
    };
    let all = asks(&mut w, 1).await;
    // By hand: an answer has 3 + 100 n + 40 n. Of Codex 400 n + 30 n, by what each step said.
    let sum = |all: &mut dyn Iterator<Item = u64>| all.map(|n| 3 + 140 * n).sum::<u64>();
    assert_eq!(by_model(&all, "claude")["opus"], sum(&mut (1..=60).filter(|n| n % 3 == 0)));
    assert_eq!(by_model(&all, "codex"), [("astra".to_owned(), 430 * 7), ("sol".into(), 430 * 3)].into());
    // Every place on earth begins its day with a quarter of an hour.
    assert!(all.elsewhere.iter().all(|it| it.at % nova_model::health::QUARTER == 0));

    // Asked again it reads only what came since, and a line that is still written waits for its end.
    puts(&projects.join("one.jsonl"), &claude("one", 62, "opus"));
    puts(&sessions.join("rollout-three.jsonl"), &[meta("three", "nova"), model("sol"), codex(9)]);
    let half = claude("one", 63, "opus")[1].to_string();
    let one = projects.join("one.jsonl");
    OpenOptions::new().append(true).open(&one).unwrap().write_all(&half.as_bytes()[..200]).unwrap();
    let more = asks(&mut w, 2).await;
    assert_eq!(by_model(&more, "claude")["opus"], by_model(&all, "claude")["opus"] + 3 + 140 * 62);
    assert_eq!(by_model(&more, "codex"), by_model(&all, "codex"), "Nova had that one, and has counted it");
    OpenOptions::new().append(true).open(&one).unwrap().write_all(&half.as_bytes()[200..]).unwrap();
    puts(&one, &[json!("")]);
    fs::remove_file(sessions.join("rollout-three.jsonl")).unwrap();
    let last = asks(&mut w, 3).await;
    for (agent, home) in ["claude", "codex"].into_iter().zip(&homes) {
        assert_eq!(by_model(&last, agent), counts(agent, home), "{agent}");
    }
}

/// It makes its older sessions shorter, and most of them lie there so.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_codex_compressed_counts_and_counts_once() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("codex");
    let day = home.join("sessions/2026/12/20");
    let talk = |id: &str, model: &str, steps: std::ops::Range<u64>| {
        let first = [
            json!({"type": "session_meta", "payload": {"id": id, "originator": "codex_cli_rs"}}),
            json!({"type": "turn_context", "payload": {"model": model}}),
        ];
        first.into_iter().chain(steps.map(codex)).collect::<Vec<_>>()
    };
    let zipped = |file: &Path| {
        let of = fs::File::open(file).unwrap();
        let its = ruzstd::encoding::compress_to_vec(of, ruzstd::encoding::CompressionLevel::Fastest);
        fs::write(file.with_extension("jsonl.zst"), its).unwrap();
        fs::remove_file(file).unwrap();
    };
    puts(&day.join("rollout-one.jsonl"), &talk("one", "sol", 1..40));
    puts(&day.join("rollout-old.jsonl"), &talk("old", "astra", 1..9));
    zipped(&day.join("rollout-old.jsonl"));
    fs::write(day.join("rollout-broken.jsonl.zst"), b"(\xb5/\xfd and no more").unwrap();
    let _host = starts(folder.path(), vec![codex_at(&home)], Limits::default());
    let mut w = here(folder.path()).await;
    let sum = |all: std::ops::Range<u64>| 430 * all.sum::<u64>();
    let is = |all: &Logged| (by_model(all, "codex"), all.elsewhere.iter().map(|it| it.cached).sum::<u64>());
    let first = asks(&mut w, 1).await;
    let cached = 500 * ((1..40).sum::<u64>() + (1..9).sum::<u64>());
    assert_eq!(is(&first), ([("astra".to_owned(), sum(1..9)), ("sol".into(), sum(1..40))].into(), cached));
    zipped(&day.join("rollout-one.jsonl"));
    assert_eq!(is(&asks(&mut w, 2).await), is(&first), "it is the same one");
}

/// Claude Code deletes what is older than a month, whether somebody looked at it in Nova or not.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_used_is_read_while_nobody_looks_and_stays_when_the_program_deletes_it() {
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    fn never(_: f32) -> bool {
        ASKED.fetch_add(1, SeqCst);
        false
    }
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("claude");
    let file = home.join("projects/shop/one.jsonl");
    let mut line = claude("one", 5, "opus")[1].clone();
    line["timestamp"] = json!("2026-12-20T09:14:59Z");
    puts(&file, &[line]);
    let agents = || vec![Claude::new("/nowhere/claude").at(&home).unwrap()];
    let read = || {
        let db = rusqlite::Connection::open(folder.path().join("logs.db")).ok()?;
        db.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, u64>(0)).ok()
    };
    let limits = |calm| Limits { logs: Duration::from_millis(50), calm, ..Limits::default() };
    let host = starts(folder.path(), agents(), limits(never));
    // It asks again only when all is done that it did after the first answer.
    let began = std::time::Instant::now();
    while ASKED.load(SeqCst) < 2 {
        assert!(began.elapsed() < Duration::from_secs(60), "it did not ask");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(read().unwrap_or(0), 0, "the person works hard");
    drop(host);
    let _host = starts(folder.path(), agents(), limits(|_| true));
    let began = std::time::Instant::now();
    while read() != Some(1) {
        assert!(began.elapsed() < Duration::from_secs(60), "nobody read it");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    fs::remove_file(&file).unwrap();
    let mut w = here(folder.path()).await;
    let all = asks(&mut w, 1).await;
    assert_eq!(by_model(&all, "claude"), [("opus".to_owned(), 3 + 140 * 5)].into());
}

/// Devin has one database for all its sessions. In the folder above it lies the sign-in.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_devin_wrote_down_counts_once_and_its_sign_in_is_not_opened() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join(".local/share/devin");
    fs::create_dir_all(home.join("cli")).unwrap();
    // Who opens a pipe that nobody writes to never comes back, so this test would not end.
    for place in [&home, &home.join("cli")] {
        assert!(Command::new("mkfifo").arg(place.join("sign-in.toml")).status().unwrap().success());
    }
    let db = rusqlite::Connection::open(home.join("cli/sessions.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE message_nodes (row_id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, chat_message TEXT)",
    )
    .unwrap();
    let says = |session: &str, name: &str, kept: Value| {
        let metrics =
            json!({"input_tokens": 10, "output_tokens": 5, "cache_read_tokens": 700, "cache_creation_tokens": kept});
        let row = json!({"message_id": name, "role": "assistant", "content": "words", "metadata": {
            "request_id": name, "created_at": "2026-12-20T09:14:59.120Z", "generation_model": "swe-2-max", "metrics": metrics}});
        // It writes each answer twice.
        for _ in 0..2 {
            db.execute(
                "INSERT INTO message_nodes (session_id, chat_message) VALUES (?, ?)",
                [session, &row.to_string()],
            )
            .unwrap();
        }
    };
    let user = json!({"message_id": "u", "role": "user", "content": "\"assistant\"", "metadata": {}}).to_string();
    db.execute("INSERT INTO message_nodes (session_id, chat_message) VALUES ('one', ?)", [user]).unwrap();
    says("one", "a", Value::Null);
    says("two", "b", json!(4));
    let mut devin = Acp::known().remove(0);
    (devin.name, devin.program) = ("devin".into(), "/nowhere/devin".into());
    assert!(devin.logs(folder.path()).is_none(), "nobody has allowed it yet");
    nova_agents::COUNTS_DEVIN.store(true, std::sync::atomic::Ordering::Relaxed);
    let _host = starts(folder.path(), vec![Arc::new(devin)], Limits::default());
    let mut w = here(folder.path()).await;
    let all = tokio::time::timeout(Duration::from_secs(60), asks(&mut w, 1)).await.expect("it opened the sign-in");
    assert_eq!(by_model(&all, "devin"), [("swe-2-max".to_owned(), 34)].into());
    let one = &all.elsewhere[0];
    assert_eq!((one.cached, one.kept, one.price), (1_400, 4, None), "nobody knows what this model costs");
    assert!(one.untold.thought && one.untold.kept && !one.untold.cached);
    assert_eq!(all.sessions.iter().map(|it| it.many).sum::<u64>(), 2);
    says("two", "c", Value::Null);
    assert_eq!(by_model(&asks(&mut w, 2).await, "devin")["swe-2-max"], 49);
    let mut there: Vec<_> = fs::read_dir(home.join("cli")).unwrap().map(|it| it.unwrap().file_name()).collect();
    there.sort();
    assert_eq!(there, ["sessions.db", "sign-in.toml"], "nothing was put beside it");
}

/// On one of its two ways a turn of Grok has what the helpers took that ended before it, on the other it has not. Each
/// helper has a log of its own on both.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_helper_of_grok_took_counts_once() {
    let folder = tempfile::tempdir().unwrap();
    let log = |session: &str| folder.path().join(".grok/sessions/shop").join(session).join("updates.jsonl");
    let turn = |session: &str, at: u64, [calls, own, input, output]: [u64; 4]| {
        let counts = json!({"inputTokens": input, "outputTokens": output, "cachedReadTokens": 0, "cacheCreationTokens": 0, "modelCalls": calls, "costUsdTicks": 0});
        let mut usage = counts.clone();
        (usage["numTurns"], usage["modelUsage"]) = (own.into(), json!({"big": counts}));
        json!({"timestamp": at, "method": "_x.ai/session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "turn_completed", "prompt_id": "p", "usage": usage}}})
    };
    let ended = |session: &str, helper: &str| {
        json!({"timestamp": 1_766_222_050, "method": "_x.ai/session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "subagent_finished", "subagent_id": helper, "child_session_id": helper, "status": "completed"}}})
    };
    // Its own 100 and the 30 of the helper, which works on later for 7 more.
    puts(&log("one"), &[ended("one", "in-it"), turn("one", 1_766_222_100, [3, 2, 120, 10])]);
    puts(&log("in-it"), &[turn("in-it", 1_766_222_040, [1, 1, 25, 5]), turn("in-it", 1_766_222_900, [1, 1, 6, 1])]);
    // The same, told apart.
    puts(&log("two"), &[ended("two", "beside-it"), turn("two", 1_766_222_100, [2, 2, 90, 10])]);
    puts(&log("beside-it"), &[turn("beside-it", 1_766_222_040, [1, 1, 25, 5])]);
    let mut all = Acp::known();
    let mut grok = all.remove(all.iter().position(|it| it.name == "grok").unwrap());
    grok.program = "/nowhere/grok".into();
    let _host = starts(folder.path(), vec![Arc::new(grok)], Limits::default());
    let mut w = here(folder.path()).await;
    assert_eq!(by_model(&asks(&mut w, 1).await, "grok"), [("big".to_owned(), 130 + 7 + 100 + 30)].into());
}

/// Since 2.0.15 it keeps its counts elsewhere, by the turn. A session that it took over from an older version can stand in
/// both, whichever was read first, and what else lies there is not opened.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_of_grok_counts_once_in_whichever_of_its_two_places_it_stands() {
    let folder = tempfile::tempdir().unwrap();
    let old = |session: &str| folder.path().join(".grok/sessions/shop").join(session).join("updates.jsonl");
    let new = |session: &str| folder.path().join(".grok/agent-host/sessions").join(session);
    let counts = |input: u64, output: u64| json!({"inputTokens": input, "outputTokens": output, "cachedReadTokens": 10, "cacheCreationTokens": 0, "reasoningTokens": 0, "modelCalls": 2});
    let line = |session: &str, at: u64, [input, output]: [u64; 2]| {
        let mut usage = counts(input, output);
        (usage["numTurns"], usage["modelUsage"]) = (2.into(), json!({"big": counts(input, output)}));
        json!({"timestamp": at, "method": "_x.ai/session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "turn_completed", "prompt_id": "p", "usage": usage}}})
    };
    let keeps = |session: &str, turns: &[(&str, &str, [u64; 2])]| {
        let turn = |(n, (id, at, [input, output])): (usize, &(&str, &str, [u64; 2]))| {
            let mut it = counts(*input, *output);
            (it["turnNumber"], it["turnId"], it["endedAt"]) = (n.into(), (*id).into(), (*at).into());
            (it["turnCount"], it["primaryModelId"]) = (1.into(), "big".into());
            it["modelUsage"] = json!({"big": counts(*input, *output)});
            it
        };
        let turns: Vec<_> = turns.iter().enumerate().map(turn).collect();
        fs::create_dir_all(new(session)).unwrap();
        let all = json!({"sessionId": session, "updatedAt": "2026-12-20T09:20:00.000Z", "session": counts(9, 9), "turns": turns});
        fs::write(new(session).join("usage.json"), serde_json::to_string_pretty(&all).unwrap()).unwrap();
    };
    // 2025-12-20T09:15:00Z.
    let at = 1_766_222_100;
    puts(&old("only-old"), &[line("only-old", at, [1_010, 1])]);
    keeps("only-new", &[("t1", "2025-12-20T09:15:00.000Z", [20_010, 2])]);
    // The second has the turn before, and one that is new. The two that took as much are an hour apart.
    puts(&old("both"), &[line("both", at, [300_010, 3])]);
    let again = ("t2", "2025-12-20T10:15:00.000Z", [300_010, 3]);
    keeps("both", &[("t1", "2025-12-20T09:15:00.700Z", [300_010, 3]), again]);
    // Who opens a pipe that nobody writes to never comes back.
    for name in ["session.sqlite", "meta.json"] {
        assert!(Command::new("mkfifo").arg(new("both").join(name)).status().unwrap().success());
    }
    let mut all = Acp::known();
    let mut grok = all.remove(all.iter().position(|it| it.name == "grok").unwrap());
    grok.program = "/nowhere/grok".into();
    let _host = starts(folder.path(), vec![Arc::new(grok)], Limits::default());
    let mut w = here(folder.path()).await;
    let sum = 1_001 + 20_002 + 2 * 300_003;
    assert_eq!(by_model(&asks(&mut w, 1).await, "grok"), [("big".to_owned(), sum)].into());
    // It goes on in the new place, and takes the older session over.
    keeps(
        "only-old",
        &[("t1", "2025-12-20T09:14:59.500Z", [1_010, 1]), ("t2", "2025-12-20T11:00:00.000Z", [4_000_010, 4])],
    );
    puts(&old("only-new"), &[line("only-new", at, [20_010, 2])]);
    assert_eq!(by_model(&asks(&mut w, 2).await, "grok"), [("big".to_owned(), sum + 4_000_004)].into());
}

/// Grok 2.0.15 writes the turn of a helper into the file of the session that called it, under the same number as another turn
/// there and a name of its own. The folder of the helper has no counts.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_a_helper_of_grok_took_counts_once_with_the_session_that_called_it() {
    let folder = tempfile::tempdir().unwrap();
    let at = |session: &str| folder.path().join(".grok/agent-host/sessions").join(session);
    let turn = |number: u64, id: &str, ended: &str, input: u64| {
        json!({"turnNumber": number, "turnId": id, "endedAt": ended, "turnCount": 1, "primaryModelId": "big",
            "inputTokens": input, "outputTokens": 1, "cachedReadTokens": 0, "cacheCreationTokens": 0, "reasoningTokens": 0})
    };
    let turns = [
        turn(1, "asks", "2025-12-20T09:15:00.000Z", 1_000),
        turn(2, "helper", "2025-12-20T09:15:40.000Z", 20_000),
        turn(2, "answers", "2025-12-20T09:15:45.000Z", 300_000),
    ];
    fs::create_dir_all(at("parent")).unwrap();
    fs::write(at("parent").join("usage.json"), json!({"sessionId": "parent", "turns": turns}).to_string()).unwrap();
    fs::create_dir_all(at("child")).unwrap();
    fs::write(at("child").join("meta.json"), "{}").unwrap();
    let mut all = Acp::known();
    let mut grok = all.remove(all.iter().position(|it| it.name == "grok").unwrap());
    grok.program = "/nowhere/grok".into();
    let _host = starts(folder.path(), vec![Arc::new(grok)], Limits::default());
    let mut w = here(folder.path()).await;
    assert_eq!(by_model(&asks(&mut w, 1).await, "grok"), [("big".to_owned(), 321_003)].into());
}

/// T3 Code starts Antigravity with a home of its own, in which the sign-in lies too.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn conversations_in_the_profile_of_another_program_count_once_and_nothing_else_there_is_touched() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let own = folder.path().join(".gemini/antigravity-cli/conversations");
    let profile = folder.path().join(".t3/userdata/providers/antigravity/one/antigravity-acp");
    let theirs = profile.join("conversations");
    // A field of bytes, and one of a small number.
    let holds = |n: u8, its: &[u8]| [&[n << 3 | 2, its.len() as u8], its].concat();
    let conversation = |folder: &Path, name: &str, tokens: u8| {
        fs::create_dir_all(folder).unwrap();
        let usage = [&[2 << 3, tokens, 5 << 3, 90][..], &holds(11, name.as_bytes())].concat();
        // Field 19 has a number of two bytes.
        let model = [&[0x9a, 0x01, 11][..], b"gemini-neon"].concat();
        let blob = holds(1, &[holds(4, &usage), model].concat());
        let db = rusqlite::Connection::open(folder.join(name).with_extension("db")).unwrap();
        db.execute_batch("CREATE TABLE gen_metadata (idx INTEGER, data BLOB)").unwrap();
        db.execute("INSERT INTO gen_metadata VALUES (0, ?)", [blob]).unwrap();
    };
    conversation(&own, "both", 10);
    conversation(&theirs, "both", 10);
    conversation(&theirs, "only-there", 7);
    // Who opens a pipe that nobody writes to never comes back, so this test would not end.
    for place in [&profile, &theirs] {
        let made = Command::new("mkfifo").arg(place.join("sign-in.json")).status().unwrap();
        assert!(made.success());
    }
    fs::create_dir(theirs.join("deeper")).unwrap();
    conversation(&theirs.join("deeper"), "not-theirs", 50);
    // One may go through it by a name that one knows, and may not list it.
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o311)).unwrap();
    let there = |folder: &Path| {
        let mut all: Vec<_> = fs::read_dir(folder).unwrap().map(|it| it.unwrap().file_name()).collect();
        all.sort();
        all
    };
    let before = there(&theirs);

    let antigravity = Acp::known().into_iter().find(|it| it.name == "antigravity").unwrap();
    let agent = Arc::new(Acp { program: "/nowhere/agy".into(), ..antigravity });
    let _host = starts(folder.path(), vec![agent], Limits::default());
    let mut w = here(folder.path()).await;
    let all = tokio::time::timeout(Duration::from_secs(60), asks(&mut w, 1)).await;
    let after = there(&theirs);
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o755)).unwrap();
    let all = all.expect("it opened the sign-in, or never ended");
    assert_eq!(by_model(&all, "antigravity"), [("gemini-neon".to_owned(), 17)].into());
    assert_eq!(before, after, "nothing was left there");
}

/// Each once, over all days and models, also the one that goes on from another.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_counts_once_in_the_quarter_in_which_it_was_used_last() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("claude");
    let at = |session: &str, n: u64, model: &str, when: &str| {
        let mut line = claude(session, n, model)[1].clone();
        line["timestamp"] = when.into();
        line
    };
    let [first, last] = ["2026-12-19T09:14:59Z", "2026-12-20T09:20:00Z"];
    puts(
        &home.join("projects/a.jsonl"),
        &[at("a", 1, "opus", first), at("a", 2, "sonnet", last), at("a", 3, "opus", last)],
    );
    puts(&home.join("projects/a/helper.jsonl"), &[at("a", 4, "haiku", first)]);
    puts(&home.join("projects/b.jsonl"), &[at("b", 5, "opus", first)]);
    let _host = starts(folder.path(), vec![Claude::new("/nowhere/claude").at(&home).unwrap()], Limits::default());
    let mut w = here(folder.path()).await;
    let all = asks(&mut w, 1).await.sessions;
    let quarter = |when: &str| chrono::DateTime::parse_from_rfc3339(when).unwrap().timestamp_millis();
    let ran = |when| Ran { agent: "claude".into(), at: quarter(when), many: 1 };
    assert_eq!(all, [ran("2026-12-19T09:00:00Z"), ran("2026-12-20T09:15:00Z")]);
}

/// Nova ships with a list. A newer one is fetched once a day at most, and who asks says nothing about the person.
#[tokio::test(flavor = "multi_thread")]
async fn newer_prices_are_fetched_once_while_somebody_looks_at_what_was_used() {
    use std::io::Read;
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("claude");
    puts(
        &home.join("projects/a.jsonl"),
        &[claude("secret-session", 1, "secret-model")[1].clone(), claude("b", 2, "claude-opus-5-6")[1].clone()],
    );
    let site = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let from: &str = format!("http://{}/list.json", site.local_addr().unwrap()).leak();
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    let heard = asked.clone();
    std::thread::spawn(move || {
        for mut line in site.incoming().flatten() {
            let mut words = [0; 4096];
            let many = line.read(&mut words).unwrap_or(0);
            let words = String::from_utf8_lossy(&words[..many]).to_lowercase();
            // A Nova that runs on this computer asks every new server for the name of its page.
            if !words.starts_with("get /list.json ") {
                continue;
            }
            heard.lock().unwrap().push(words);
            let list = json!({"secret-model": {"litellm_provider": "anthropic", "mode": "chat", "input_cost_per_token": 1.0, "output_cost_per_token": 0.0}});
            let list = list.to_string();
            _ = write!(line, "HTTP/1.1 200 X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{list}", list.len());
        }
    });
    let agents = || vec![Claude::new("/nowhere/claude").at(&home).unwrap()];
    let limits = || Limits { prices: Some(from), ..Limits::default() };
    let host = starts(folder.path(), agents(), limits());
    let mut w = here(folder.path()).await;
    assert!(asked.lock().unwrap().is_empty(), "nobody looked at Usage yet");
    let price = |all: &Logged, model: &str| all.elsewhere.iter().find(|it| it.model == model).unwrap().price;
    let first = asks(&mut w, 1).await;
    assert!(price(&first, "claude-opus-5-6").unwrap() > 0, "it is in the list that ships");
    let mut id = 1;
    let until = tokio::time::Instant::now() + Duration::from_secs(60);
    let known = loop {
        id += 1;
        let all = asks(&mut w, id).await;
        if price(&all, "secret-model").is_some() {
            break all;
        }
        assert!(tokio::time::Instant::now() < until, "no newer price came");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    // 3 were read, 100 were kept, and 77,000 came from the cache, all at the price for reading.
    assert_eq!(price(&known, "secret-model"), Some(77_103_000_000));
    assert_eq!(
        price(&known, "claude-opus-5-6"),
        price(&first, "claude-opus-5-6"),
        "what is not in the newer one stays"
    );
    drop((w, host));
    let _host = starts(folder.path(), agents(), limits());
    let mut w = here(folder.path()).await;
    assert_eq!(price(&asks(&mut w, 1).await, "secret-model"), Some(77_103_000_000), "it is kept");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "once a day is enough");
    assert!(
        asked[0].starts_with("get /list.json http") && !asked[0].contains("secret") && !asked[0].contains("cookie"),
        "{}",
        asked[0]
    );
}

/// Claude Code deletes its logs after a month. T3 Code read them before, and kept what each answer took.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_claude_deleted_is_taken_from_the_counts_of_t3_code_and_nothing_else_there_is_touched() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let theirs = folder.path().join(".t3/userdata");
    fs::create_dir_all(&theirs).unwrap();
    let projects = folder.path().join(".claude/projects");
    puts(&projects.join("shop/one.jsonl"), &claude("one", 5, "opus"));
    // As an answer of `claude` above: what it said last.
    let row = |at: u64, n: u64| json!([at, 0, 0, 3, 77_000, 100 * n, 40 * n, n, format!("m{n}:r{n}"), null, 0]);
    let now = 1_797_758_100_000_u64;
    let day = 86_400_000;
    let counts = |rows: Value| {
        let file = json!({"s": 1, "m": 1, "p": "claude", "r": rows, "t": []});
        json!({"files": {projects.join("shop/gone.jsonl").to_str().unwrap(): file},
            "coveredSince": {format!("claude\0{}", projects.display()): now - 90 * day},
            "version": 23, "models": ["opus"], "sessions": ["one"]})
    };
    let base = theirs.join("usage-scan-cache-v23.json");
    let put = |file: &Path, it: &Value| fs::write(file, it.to_string()).unwrap();
    // One is in the log too, and one it deleted.
    put(&base, &counts(json!([row(now, 5), row(now - 40 * day, 7)])));
    // Who opens a pipe that nobody writes to never comes back, so this test would not end.
    for name in ["settings.json", "secrets", "usage-model-rates.json", "usage-scan-cache-v99.json"] {
        assert!(Command::new("mkfifo").arg(theirs.join(name)).status().unwrap().success());
    }
    let there = || {
        let all = fs::read_dir(&theirs).unwrap().map(|it| it.unwrap());
        let mut all: Vec<_> = all.map(|it| (it.file_name(), it.metadata().unwrap().modified().unwrap())).collect();
        all.sort();
        all
    };
    let before = there();
    // One may go through it by a name that one knows, and may not list it.
    let may = |bits| fs::set_permissions(&theirs, fs::Permissions::from_mode(bits)).unwrap();
    may(0o311);
    let agent = Claude::new("/nowhere/claude").at(&folder.path().join(".claude")).unwrap();
    let _host = starts(folder.path(), vec![agent], Limits::default());
    let mut w = here(folder.path()).await;
    let mut id = 0;
    let mut opus = async || {
        id += 1;
        let all = tokio::time::timeout(Duration::from_secs(60), asks(&mut w, id)).await;
        let all = all.expect("it opened what is not a count, or never ended");
        assert!(all.unsure.is_empty(), "{:?}", all.unsure);
        by_model(&all, "claude")["opus"]
    };
    let sum = |all: &[u64]| all.iter().map(|n| 3 + 140 * n).sum::<u64>();
    assert_eq!(opus().await, sum(&[5, 7]));
    may(0o755);
    assert_eq!(there(), before, "nothing was written there");
    // What came since stands beside it.
    put(&base.with_extension("json.changes"), &counts(json!([row(now - 39 * day, 8)])));
    assert_eq!(opus().await, sum(&[5, 7, 8]));
    // Another way to write it is no reason to forget something, or to guess.
    let mut odd = counts(json!([row(now, 9)]));
    odd["version"] = 24.into();
    put(&base, &odd);
    assert_eq!(opus().await, sum(&[5, 7, 8]));
}

/// Where a program keeps a sign-in is nothing that Nova's code knows.
#[test]
fn no_code_that_reads_logs_names_a_file_with_a_sign_in() {
    // The first word of each is that of the program, the second one of its file.
    let names = [
        ["acp_", "token"],
        ["oauth_", "creds"],
        ["antigravity-", "oauth"],
        ["auth", ".json"],
        [".cred", "entials"],
        ["creden", "tials.toml"],
    ];
    let names = names.map(|it| it.concat());
    let finds = |text: &str| names.iter().find(|name| text.contains(&***name)).cloned();
    assert!(finds(&format!("home.join(\"{}.json\")", names[0])).is_some(), "it would find one");
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let (mut folders, mut read) =
        (["nova-agents/src", "nova-store/src", "nova-host/src/logs"].map(|it| crates.join(it)).to_vec(), vec![]);
    let mut looks = |file: &Path| {
        let text = fs::read_to_string(file).unwrap();
        assert_eq!(finds(&text), None, "{}", file.display());
        read.push(file.file_name().unwrap().to_string_lossy().into_owned());
    };
    looks(&crates.join("nova-host/src/logs.rs"));
    while let Some(folder) = folders.pop() {
        for it in fs::read_dir(folder).unwrap().map(|it| it.unwrap().path()) {
            if it.is_dir() {
                folders.push(it);
            } else if it.extension().is_some_and(|it| it == "rs") {
                looks(&it);
            }
        }
    }
    // Of T3 Code it is these two places, and beside them lie its accounts.
    let all = ["logs.rs", "counted.rs"].map(|it| fs::read_to_string(crates.join("nova-agents/src").join(it)).unwrap());
    let names: Vec<_> =
        all.iter().flat_map(|it| it.split(".t3/").skip(1)).map(|it| it.split('"').next().unwrap()).collect();
    assert_eq!(names, ["userdata/providers/antigravity/*/antigravity-acp/conversations", "userdata"]);
    for file in ["logs.rs", "read.rs", "conversation.rs", "counted.rs", "acp.rs"] {
        assert!(read.iter().any(|it| it == file), "{file} was not looked at");
    }
}

/// A copy of a session repeats all answers of the first one in a log of its own, under their old names. What was used before the
/// fork is the first one's, whoever is deleted, and in whichever order the logs are read.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_used_before_a_fork_is_the_first_ones_whoever_is_deleted() {
    for (deletes_fork, early) in [(true, false), (false, false), (true, true), (false, true)] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("claude");
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let program: Arc<dyn Agent> = Claude::new("/nowhere/claude").at(&home).unwrap();
        *a.logs.lock().unwrap() = Some(program);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "The number is 4711").await;
        programs.next().await.answer("I keep that.").await;
        w.ended(thing, 1).await;
        let fork = ThingId::new();
        w.ok(Act::Fork { id: fork, from: thing }).await;
        *a.copies.lock().unwrap() = Some("copy".into());
        w.look_at(fork).await;
        w.say(fork, "go on").await;
        programs.next().await.answer("On.").await;
        w.ended(fork, 2).await;

        let made = w.thing(fork).made;
        let when = |at: i64| chrono::DateTime::from_timestamp_millis(at).unwrap().to_rfc3339();
        let says = |session: &str, n: u64, at: i64| {
            claude(session, n, "opus").map(|mut it| {
                it["timestamp"] = when(at).into();
                it
            })
        };
        let first = |session: &str| [says(session, 1, made - 60_000), says(session, 2, made - 30_000)].concat();
        let projects = home.join("projects/shop");
        puts(&projects.join("copy.jsonl"), &[&first("copy")[..], &says("copy", 3, made + 500)].concat());
        let mut seat = here(folder.path()).await;
        if early {
            // So was it read while the log of the first one was still to come.
            asks(&mut seat, 1).await;
        }
        puts(&projects.join("a-talk.jsonl"), &first("a-talk"));
        let sum = |all: &[nova_model::health::Spending]| all.iter().map(|it| it.tokens).sum::<u64>();
        let all = asks(&mut seat, 2).await;
        assert_eq!((sum(&all.gone), sum(&all.elsewhere)), (0, 0));
        w.ok(Act::Delete { id: if deletes_fork { fork } else { thing } }).await;
        let all = asks(&mut seat, 3).await;
        let own = if deletes_fork { 3 + 140 * 3 } else { 6 + 140 * 3 };
        assert_eq!((sum(&all.gone), sum(&all.elsewhere)), (own, 0), "{deletes_fork} {early}");
    }
}
