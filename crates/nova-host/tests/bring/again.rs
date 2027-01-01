//! The second look, at what was mended. A red one here is a finding, not a mistake in the test.

use super::*;

const KEY: &str = "sk-live-42424242424242";

/// Everything that a window has of it, as it came over the line.
fn all_of(w: &Window, thing: ThingId) -> String {
    let mut all = serde_json::to_string(w.thing(thing)).unwrap();
    w.all(thing).for_each(|it| all += &serde_json::to_string(&it.body).unwrap());
    all
}

/// What these programs write of a command of the person, each in its own way, and the words of the person beside it, which
/// have to come.
#[tokio::test]
async fn a_command_of_the_person_comes_in_no_form_and_their_words_do() {
    let part = |text: &str| json!({"type": "text", "text": text});
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let says = |content: Value| {
        json!({"type": "user", "sessionId": "one", "cwd": home, "timestamp": "2026-05-01T01:00:00Z",
            "message": {"role": "user", "content": content}})
    };
    log(
        home,
        ".claude/projects/a/one.jsonl",
        &[
            says(json!([part(&format!("<bash-input>{KEY}</bash-input>")), part(&format!("<bash-stdout>{KEY}"))])),
            says(json!([part("<ide_opened_file>It opened till.rs</ide_opened_file>"), part("Fix the till")])),
            says(json!(format!("<command-name>/login</command-name>\n<command-args>{KEY}</command-args>"))),
            json!({"type": "queue-operation", "operation": "enqueue", "content": format!("! echo {KEY}")}),
            json!({"type": "attachment", "attachment": {"type": "queued_command", "prompt": KEY}}),
            json!({"type": "last-prompt", "lastPrompt": format!("! echo {KEY}")}),
            answers("Fixed."),
        ],
    );
    let omp = |message: Value| json!({"type": "message", "message": message});
    log(
        home,
        ".omp/agent/sessions/a/two.jsonl",
        &[
            json!({"type": "session", "id": "two", "cwd": home}),
            omp(json!({"role": "bashExecution", "command": KEY, "output": KEY, "exitCode": 0})),
            omp(json!({"role": "pythonExecution", "code": KEY, "output": KEY})),
            omp(json!({"role": "user", "content": "Fix the till"})),
        ],
    );
    let piece = |text: &str| {
        json!({"method": "session/update", "params": {"sessionId": "three", "cwd": home, "update": {
            "sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}}}})
    };
    let over = json!({"method": "session/update", "params": {"sessionId": "three", "update": {"sessionUpdate": "turn_completed"}}});
    log(
        home,
        ".grok/sessions/a/b/updates.jsonl",
        &[piece("<bash-in"), piece(&format!("put>{KEY}</bash-")), piece("input>"), over, piece("Fix the till")],
    );
    let event = |text: &str| json!({"type": "event_msg", "payload": {"type": "user_message", "message": text}});
    log(
        home,
        ".codex/sessions/rollout-four.jsonl",
        &[
            json!({"type": "session_meta", "payload": {"id": "four", "cwd": home}}),
            json!({"type": "event_msg", "payload": {"type": "exec_command_begin", "source": "user_shell", "command": [KEY]}}),
            json!({"type": "event_msg", "payload": {"type": "exec_command_end", "aggregated_output": KEY}}),
            json!({"type": "response_item", "payload": {"type": "message", "role": "user", "content": [
                {"type": "input_text", "text": format!("<user_shell_command>{KEY}</user_shell_command>")}]}}),
            event("Fix the till"),
        ],
    );
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = looks(&mut w).await.rows;
    assert_eq!(rows.len(), 4, "{rows:?}");
    for row in rows {
        assert_eq!(row.name, "Fix the till", "{}", row.agent);
        w.ok(brings(&row)).await;
        w.look_at(row.id).await;
        assert_eq!(said(&w, row.id), ["Fix the till"], "{}", row.agent);
        assert!(!all_of(&w, row.id).contains(KEY), "{}", row.agent);
    }
}

/// Each message is as long as it may be, and there are many of them. The window gets them all, in as many parts as it takes.
#[tokio::test]
async fn many_messages_that_are_as_long_as_they_may_be_can_be_opened() {
    for (case, letter) in [("plain", "a"), ("each takes six", "\u{1}")] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        let piece = |is: &str, text: &str| {
            json!({"method": "session/update", "params": {"sessionId": "one", "cwd": home, "update": {
                "sessionUpdate": is, "content": {"type": "text", "text": text}}}})
        };
        let long = letter.repeat(600_000);
        let mut lines = vec![];
        for _ in 0..6 {
            lines.push(piece("user_message_chunk", "More"));
            lines.extend(std::iter::repeat_n(piece("agent_message_chunk", &long), 5));
        }
        log(home, ".grok/sessions/a/b/updates.jsonl", &lines);
        // Four MB is the most that one line of a log may have.
        let mut lines = vec![claude(home, "two", "More")];
        lines.extend(std::iter::repeat_n(answers(&"\"\n".repeat(950_000)), 6));
        log(home, ".claude/projects/a/two.jsonl", &lines);
        let _engine = Engine::start(home);
        let mut w = Window::open(home);
        let elsewhere = w.make(Kind::Thread { pick: None }).await;
        // Before that the engine may not have been there yet.
        w.byes = 0;
        for row in looks(&mut w).await.rows {
            w.ok(brings(&row)).await;
            w.send(Up::Open { thing: row.id, since: None, last: 100 });
            let whole = |w: &Window| w.words(row.id).len() == 6;
            for _ in 0..200 {
                w.wait(50).await;
                if whole(&w) {
                    break;
                }
            }
            assert!(whole(&w) && w.byes == 0, "{case}, {}: {} came, {} ends", row.agent, w.words(row.id).len(), w.byes);
        }
        assert!(w.things.contains_key(&elsewhere));
    }
}

/// What the largest log that comes costs, when it is nothing but short answers.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "a measure"]
async fn the_largest_that_comes() {
    for (case, text) in [("short", "Done.".to_owned()), ("long", "Done. ".repeat(2_000))] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        let line = format!("{}\n", answers(&text));
        let path = log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till")]);
        let all = line.repeat(199_000_000 / line.len());
        std::io::Write::write_all(&mut fs::File::options().append(true).open(path).unwrap(), all.as_bytes()).unwrap();
        drop(all);
        let engine = Engine::start(home);
        let mut w = Window::open(home);
        let row = looks(&mut w).await.rows.remove(0);
        let at = Instant::now();
        w.send(Up::Do(Do { id: ActId::new(), act: brings(&row) }));
        for second in 0..90 {
            w.wait(1_000).await;
            let holds = fs::read_to_string(format!("/proc/{}/status", engine.pid())).unwrap();
            let most = holds.lines().find(|it| it.starts_with("VmHWM")).unwrap();
            if !w.done.is_empty() || second % 10 == 9 {
                eprintln!("{case}, {} lines: {most} after {:?}, {:?}", 199_000_000 / line.len(), at.elapsed(), w.done);
            }
            if !w.done.is_empty() {
                break;
            }
        }
    }
}

/// A zipped file can have several parts one after the other, and one that is no log before them. All of it comes, or it is said.
#[tokio::test]
async fn a_zipped_log_in_two_parts_comes_whole_or_is_said() {
    let zips = |lines: &[Value]| {
        let all: String = lines.iter().map(|it| format!("{it}\n")).collect();
        ruzstd::encoding::compress_to_vec(all.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest)
    };
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let event = |is: &str, text: &str| json!({"type": "event_msg", "payload": {"type": is, "message": text}});
    let mut all = zips(&[
        json!({"type": "session_meta", "payload": {"id": "one", "cwd": home}}),
        event("user_message", "Fix the till"),
    ]);
    all.extend(zips(&[event("agent_message", "Fixed.")]));
    let at = home.join(".codex/sessions/rollout-one.jsonl.zst");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, all).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    let Some(row) = all.rows.first() else {
        assert!(!all.issues.is_empty());
        return;
    };
    w.ok(brings(row)).await;
    w.look_at(row.id).await;
    assert!(w.words(row.id) == ["Fixed."] || !w.notes(row.id).is_empty(), "{:?}", w.words(row.id));
}
