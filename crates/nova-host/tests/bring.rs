#![allow(clippy::unwrap_used)]
use crate::desk::{Engine, Window};
use nova_model::*;
use serde_json::{Value, json};
use std::fs;

async fn list(w: &mut Window) -> Value {
    w.send(Up::Get { id: 42, get: serde_json::from_value(json!("sessions")).unwrap() });
    w.until("session list", |w| !w.got.is_empty() || !w.no.is_empty()).await;
    assert!(w.no.is_empty(), "{:?}", w.no);
    serde_json::to_value(w.got.pop().unwrap()).unwrap()["sessions"].take()
}

#[tokio::test]
async fn brings_once_with_the_t3_title_and_keeps_both_sides() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let project = home.join("checkout");
    fs::create_dir(&project).unwrap();
    let folder = home.join(".claude/projects/one");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("original.jsonl");
    let first = json!({"type":"user","sessionId":"original","cwd":project,"timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":"first words"}});
    let last = json!({"type":"assistant","message":{"role":"assistant","model":"big","content":[{"type":"tool_use","name":"WebFetch"},{"type":"text","text":"done"}]},"timestamp":"2026-01-01T00:00:05Z"});
    let data = format!("{first}\n{last}\n{{\"type\":\"new_kind\"}}\nbroken\n");
    fs::write(&path, &data).unwrap();
    let t3 = home.join(".t3/userdata");
    fs::create_dir_all(&t3).unwrap();
    let db = rusqlite::Connection::open(t3.join("state.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE projection_threads(thread_id,title,project_id);
    CREATE TABLE projection_projects(project_id,workspace_root);
    CREATE TABLE provider_session_runtime(thread_id,provider_name,resume_cursor_json);
    INSERT INTO projection_threads VALUES('t','Checkout','p');
    INSERT INTO provider_session_runtime VALUES('t','claudeAgent','{\"resume\":\"original\"}');",
    )
    .unwrap();
    db.execute("INSERT INTO projection_projects VALUES('p',?)", [project.to_str().unwrap()]).unwrap();
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    let sessions = rows["rows"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    let row = &sessions[0];
    assert_eq!(row["name"], "Checkout");
    // Only bringing the transcript can count records in the middle.
    assert_eq!(row["unknown"], 0);
    assert_eq!(row["model"], "big");
    assert_eq!(row["end"].as_i64().unwrap() - row["start"].as_i64().unwrap(), 5000);
    let id: ThingId = serde_json::from_value(row["id"].clone()).unwrap();
    let act: Act = serde_json::from_value(json!({"bring":{"agent":"claude","session":"original"}})).unwrap();
    w.ok(act.clone()).await;
    w.look_at(id).await;
    assert_eq!(w.words(id), ["done"]);
    assert!(w.all(id).any(|i| matches!(&i.body,Body::Said(s) if s.text=="first words")));
    assert!(w.notes(id).iter().any(|s| s.contains("2 records")));
    assert!(
        w.all(id).any(
            |i| matches!(&i.body,Body::Call(c) if c.tool==Tool::Web && c.state==CallState::Done && c.out.is_empty())
        )
    );
    assert_eq!(w.spaces[&w.thing(id).workspace].folder.as_deref(), project.to_str());
    assert_eq!(fs::read_to_string(path).unwrap(), data);
    engine.kill_and_start();
    let mut w = Window::open(home);
    w.ok(act).await;
    w.look_at(id).await;
    assert_eq!(w.words(id), ["done"]);
}

#[tokio::test]
async fn growing_rollout_updates_and_missing_folder_is_readable() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let folder = home.join(".codex/sessions/2026/01/01");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("rollout-test.jsonl");
    let meta = json!({"type":"session_meta","payload":{"id":"one","cwd":home.join("gone")}});
    fs::write(&path, format!("{meta}\n{{")).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    assert_eq!(list(&mut w).await["rows"][0]["unknown"], 0);
    let answer = json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"hello"}]}});
    fs::write(path, format!("{meta}\n{answer}\n")).unwrap();
    let rows = list(&mut w).await;
    let row = &rows["rows"][0];
    assert_eq!(row["unknown"], 0);
    assert!(row["reason"].as_str().unwrap().contains("folder"));
    let id = serde_json::from_value(row["id"].clone()).unwrap();
    w.ok(serde_json::from_value(json!({"bring":{"agent":"codex","session":"one"}})).unwrap()).await;
    w.look_at(id).await;
    assert_eq!(w.words(id), ["hello"]);
}

#[tokio::test]
async fn private_siblings_and_unrelated_json_are_never_candidates() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    for file in [
        ".t3/userdata/providers/one/sessions/rollout-bad.jsonl",
        ".t3/userdata/secrets/bad.jsonl",
        ".t3/userdata/settings.json",
        ".claude/other.jsonl",
        ".codex/sessions/signin.json",
        ".omp/agent/sessions/one/real.jsonl",
    ] {
        let file = home.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, json!({"type":"session","id":"one","cwd":home}).to_string()).unwrap();
    }
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let result = list(&mut w).await;
    assert_eq!(result["rows"].as_array().unwrap().len(), 1);
    assert_eq!(result["rows"][0]["agent"], "omp");
    assert!(result["rows"][0]["reason"].is_string());
    assert!(result["issues"].as_array().unwrap().iter().any(|v| v.as_str().unwrap().contains("Devin")));
}

#[tokio::test]
async fn bringing_after_a_kill_never_appends_to_a_partial_thread() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let folder = home.join(".claude/projects/test");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("many.jsonl");
    let first = json!({"type":"user","sessionId":"many","cwd":home,"message":{"role":"user","content":"read me"}});
    let answer = json!({"type":"assistant","message":{"role":"assistant","content":"answer"}});
    fs::write(path, format!("{first}\n{}", format!("{answer}\n").repeat(5000))).unwrap();
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    let id = serde_json::from_value(rows["rows"][0]["id"].clone()).unwrap();
    let act: Act = serde_json::from_value(json!({"bring":{"agent":"claude","session":"many"}})).unwrap();
    w.send(Up::Do(Do { id: ActId::new(), act: act.clone() }));
    tokio::time::sleep(std::time::Duration::from_millis(35)).await;
    engine.kill_and_start();
    let mut w = Window::open(home);
    w.ok(act).await;
    w.look_at(id).await;
    assert_eq!(w.all(id).last().unwrap().n, 5001);
}

#[tokio::test]
async fn session_list_cost() {
    use std::{io::Write, time::Instant};
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let folder = home.join(".claude/projects/many");
    fs::create_dir_all(&folder).unwrap();
    for i in 0..2000 {
        let row =
            json!({"type":"user","sessionId":i.to_string(),"cwd":home,"message":{"role":"user","content":"checkout"}});
        let mut file = fs::File::create(folder.join(format!("{i}.jsonl"))).unwrap();
        writeln!(file, "{row}").unwrap();
        if std::env::var_os("NOVA_BRING_BENCH").is_some() {
            use std::io::{Seek, SeekFrom};
            file.seek(SeekFrom::Start(5_000_000)).unwrap();
            writeln!(file,"\n{}",json!({"type":"assistant","timestamp":"2026-12-12T12:00:00Z","message":{"model":"tail","role":"assistant","content":"hello"}})).unwrap();
        }
    }
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    w.until("host ready", |w| w.nova.is_some()).await;
    eprintln!("Catalog host {}", _engine.pid());
    let cold = Instant::now();
    let first = list(&mut w).await;
    eprintln!("Cold 2000 sessions: {:?} at {:?}", cold.elapsed(), std::time::SystemTime::now());
    assert_eq!(first["rows"].as_array().unwrap().len(), 2000);
    if std::env::var_os("NOVA_BRING_BENCH").is_some() {
        assert!(first["rows"].as_array().unwrap().iter().all(|r| r["name"] == "checkout" && r["model"] == "tail"));
    }
    eprintln!("Warm list starts");
    let start = Instant::now();
    assert_eq!(list(&mut w).await["rows"].as_array().unwrap().len(), 2000);
    eprintln!("2000 warm rows including wire and JSON: {:?}", start.elapsed());
    let mut file = fs::OpenOptions::new().append(true).open(folder.join("0.jsonl")).unwrap();
    let mut block = json!({"type":"assistant","message":{"role":"assistant","content":"a".repeat(65_000)}}).to_string();
    block.extend(std::iter::repeat_n(' ', 65535 - block.len()));
    block.push('\n');
    for _ in 0..3200 {
        file.write_all(block.as_bytes()).unwrap();
    }
    writeln!(
        file,
        "{}",
        json!({"type":"assistant","message":{"role":"assistant","model":"last-record","content":"end"}})
    )
    .unwrap();
    eprintln!("Append list starts");
    let start = Instant::now();
    let rows = list(&mut w).await;
    assert!(rows["rows"].as_array().unwrap().iter().any(|r| r["session"] == "0" && r["model"] == "last-record"));
    eprintln!("200 MiB appended, rescan including wire and JSON: {:?}", start.elapsed());
    assert_eq!(rows["rows"].as_array().unwrap().len(), 2000);
    assert!(rows["rows"].as_array().unwrap().iter().all(|r| r["unknown"] == 0));
}

#[tokio::test]
async fn t3_v2_joins_on_native_id_and_never_on_a_t3_id() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let folder = home.join(".codex/sessions");
    fs::create_dir_all(&folder).unwrap();
    let meta = json!({"type":"session_meta","payload":{"id":"original","cwd":home}});
    let first = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}});
    let event = json!({"type":"event_msg","payload":{"type":"user_message","message":"hello"}});
    for name in ["rollout-1.jsonl", "rollout-2.jsonl"] {
        fs::write(folder.join(name), format!("{meta}\n{first}\n{event}\n")).unwrap();
    }
    let t3 = home.join(".t3/userdata");
    fs::create_dir_all(&t3).unwrap();
    let db = rusqlite::Connection::open(t3.join("statev2.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE orchestration_v2_projection_threads(thread_id,title,project_id);
    CREATE TABLE projection_projects(project_id,workspace_root);
    CREATE TABLE orchestration_v2_projection_provider_threads(thread_id,provider,payload_json);
    INSERT INTO orchestration_v2_projection_threads VALUES('t','From T3','p');
    INSERT INTO orchestration_v2_projection_provider_threads VALUES('t','codex','{\"nativeThreadRef\":{\"nativeId\":\"original\"}}');").unwrap();
    db.execute("INSERT INTO projection_projects VALUES('p',?)", [home.to_str().unwrap()]).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    assert_eq!(rows["rows"].as_array().unwrap().len(), 1);
    let row = &rows["rows"][0];
    assert_eq!(row["name"], "From T3");
    let id = serde_json::from_value(row["id"].clone()).unwrap();
    w.ok(serde_json::from_value(json!({"bring":{"agent":"codex","session":"original"}})).unwrap()).await;
    w.look_at(id).await;
    assert_eq!(w.all(id).filter(|i| matches!(i.body, Body::Said(_))).count(), 1);
}

fn log(home: &std::path::Path, relative: &str, lines: Vec<Value>) {
    let path = home.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n").unwrap();
}

#[tokio::test]
async fn only_import_reads_the_middle_and_reports_damage() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let path = home.join(".claude/projects/demo/middle.jsonl");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let first = json!({"type":"user","cwd":home,"sessionId":"middle","message":{"role":"user","content":"Start here"}});
    let pad = json!({"type":"assistant","message":{"role":"assistant","content":"x".repeat(400000)}});
    let middle = json!({"type":"custom-title","customTitle":"Buried"});
    let last = json!({"type":"assistant","timestamp":"2026-12-10T01:02:03Z","message":{"role":"assistant","model":"last","content":"End here"}});
    fs::write(path, format!("{first}\n{pad}\n{middle}\nbroken\n{pad}\n{last}\n")).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    let row = &rows["rows"][0];
    assert_eq!(row["name"], "Start here");
    assert_eq!(row["model"], "last");
    assert_eq!(row["unknown"], 0);
    let id = serde_json::from_value(row["id"].clone()).unwrap();
    w.ok(Act::Bring { agent: "claude".into(), session: "middle".into() }).await;
    w.look_at(id).await;
    // Opening a long thread delivers several parts. The note is in the last one.
    w.until("the whole imported thread", |w| w.all(id).count() >= 5).await;
    assert_eq!(w.words(id).last(), Some(&"End here"));
    assert!(w.notes(id).iter().any(|n| *n == "Nova could not read 1 record."));
}

#[tokio::test]
async fn actual_user_events_win_over_wrapped_input() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let response = |s: &str| json!({"timestamp":"2026-05-01T01:00:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":s}]}});
    log(
        home,
        ".codex/sessions/2026/05/01/rollout-2026-05-01T01-00-00-01900000-1111-7000-8000-111111111111.jsonl",
        vec![
            json!({"timestamp":"2026-05-01T01:00:00.000Z","type":"session_meta","payload":{"id":"01900000-1111-7000-8000-111111111111","timestamp":"2026-05-01T01:00:00.000Z","cwd":home,"originator":"codex_cli_rs","cli_version":"1.0","source":"cli","model_provider":"openai"}}),
            response("# AGENTS.md instructions for demo\n<INSTRUCTIONS>Do things</INSTRUCTIONS>"),
            response("<environment_context>settings</environment_context>"),
            response("expanded wrapper"),
            json!({"timestamp":"2026-05-01T01:00:02.000Z","type":"event_msg","payload":{"type":"user_message","message":"Fix checkout","images":[],"local_images":[],"text_elements":[]}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"internal"}]}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"Fixed","phase":"final_answer"}}),
        ],
    );
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    let row = &rows["rows"][0];
    assert_eq!(row["name"], "Fix checkout");
    let id = serde_json::from_value(row["id"].clone()).unwrap();
    w.ok(Act::Bring { agent: "codex".into(), session: row["session"].as_str().unwrap().into() }).await;
    w.look_at(id).await;
    assert_eq!(w.words(id), ["Fixed"]);
    assert_eq!(
        w.all(id)
            .filter_map(|i| if let Body::Said(s) = &i.body { Some(s.text.as_str()) } else { None })
            .collect::<Vec<_>>(),
        ["Fix checkout"]
    );
}

#[tokio::test]
async fn claude_internal_messages_are_not_the_person() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let user = |s: &str| json!({"type":"user","timestamp":"2026-05-01T01:00:02Z","cwd":home,"sessionId":"session","uuid":uuid::Uuid::new_v4(),"isSidechain":false,"message":{"role":"user","content":s}});
    let mut lines = vec![];
    for flag in ["isMeta", "isSidechain", "isCompactSummary"] {
        let mut v = user("generated");
        v[flag] = true.into();
        lines.push(v);
    }
    for s in [
        "<command-name>/clear</command-name>",
        "<local-command-stdout>echo</local-command-stdout>",
        "<system-reminder>Read</system-reminder>",
        "Help me",
    ] {
        lines.push(user(s))
    }
    log(home, ".claude/projects/test/session.jsonl", lines);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    assert_eq!(rows["rows"][0]["name"], "Help me");
    let id = serde_json::from_value(rows["rows"][0]["id"].clone()).unwrap();
    w.ok(Act::Bring { agent: "claude".into(), session: "session".into() }).await;
    w.look_at(id).await;
    assert_eq!(w.all(id).count(), 1);
}

#[tokio::test]
async fn steps_are_finished_calls_with_targets_without_output() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    log(
        home,
        ".omp/agent/sessions/test/one.jsonl",
        vec![
            json!({"type":"session","version":3,"id":"one","cwd":home,"timestamp":"2026-05-01T01:00:00Z"}),
            json!({"type":"message","id":"step","parentId":null,"timestamp":"2026-05-01T01:00:01Z","message":{"role":"assistant","model":"local","provider":"local","content":[{"type":"toolCall","id":"a","name":"read","arguments":{"path":"page.rs"}}]}}),
        ],
    );
    log(
        home,
        ".codex/sessions/rollout-two.jsonl",
        vec![
            json!({"type":"session_meta","payload":{"id":"two","cwd":home}}),
            json!({"type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"git status\"}","call_id":"call-a"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"call-a","output":"private output"}}),
        ],
    );
    log(
        home,
        ".claude/projects/test/three.jsonl",
        vec![
            json!({"type":"assistant","cwd":home,"sessionId":"three","message":{"role":"assistant","content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"cargo test"}}]}}),
        ],
    );
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    assert_eq!(rows["rows"].as_array().unwrap().len(), 3);
    for row in rows["rows"].as_array().unwrap() {
        let agent = row["agent"].as_str().unwrap();
        let id = serde_json::from_value(row["id"].clone()).unwrap();
        w.ok(Act::Bring { agent: agent.into(), session: row["session"].as_str().unwrap().into() }).await;
        w.look_at(id).await;
        let (tool, target) = match agent {
            "omp" => (Tool::Read, "page.rs"),
            "claude" => (Tool::Run, "cargo test"),
            _ => (Tool::Run, "git status"),
        };
        assert!(w.all(id).any(|i|matches!(&i.body,Body::Call(c) if c.tool==tool && c.target==target && c.state==CallState::Done && c.out.is_empty() && c.result.is_empty())),"{agent}");
    }
}

#[tokio::test]
async fn hides_this_stores_talks_and_helpers_only() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    {
        let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
        store
            .write(nova_store::Keep::Disk, |w| {
                let workspace = WorkspaceId::new();
                w.put_workspace(Workspace::new(workspace, "Example".into(), None, w.now))?;
                let parent = ThingId::new();
                for (id, name) in [(parent, "ours"), (ThingId::new(), "helper")] {
                    let mut thread = Thing::new(id, workspace, Kind::Thread { pick: None }, name.into(), w.now);
                    if id != parent {
                        thread.inside = true;
                        thread.from = Some(parent);
                    }
                    w.put_thing(thread)?;
                    w.set_talk(id, "codex", Some(name), 1)?;
                }
                Ok(())
            })
            .unwrap();
    }
    for id in ["ours", "helper", "outside"] {
        log(
            home,
            &format!(".codex/sessions/rollout-{id}.jsonl"),
            vec![json!({"type":"session_meta","payload":{"id":id,"cwd":home}})],
        );
    }
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = list(&mut w).await;
    assert_eq!(rows["rows"].as_array().unwrap().len(), 1);
    assert_eq!(rows["rows"][0]["session"], "outside");
    assert_eq!(w.no(Act::Bring { agent: "codex".into(), session: "helper".into() }).await, NoCode::Missing);
}
