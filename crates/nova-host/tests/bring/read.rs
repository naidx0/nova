//! Found by somebody who read this piece and did not build it. A red one here is a finding, not a mistake in the test.

use super::*;
use nova_host::Limits;
use std::{io::Write as _, sync::atomic::Ordering::Relaxed};

const KEY: &str = "sk-live-42424242424242";

/// Everything that a window has of it, as it came over the line.
fn all_of(w: &Window, thing: ThingId) -> String {
    let mut all = serde_json::to_string(w.thing(thing)).unwrap();
    w.all(thing).for_each(|it| all += &serde_json::to_string(&it.body).unwrap());
    all
}

async fn brought(w: &mut Window) -> ThingId {
    let all = looks(w).await;
    let [row] = &all.rows[..] else { panic!("one session: {all:?}") };
    w.ok(brings(row)).await;
    w.look_at(row.id).await;
    row.id
}

/// Whoever types "!" before a command in Claude Code runs it themselves. The log has the command and all that it gave back as
/// words of the person.
#[tokio::test]
async fn of_a_command_that_the_person_ran_in_claude_nothing_it_gave_back_comes_along() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let lines = [
        claude(home, "one", "Fix the till"),
        claude(home, "one", &format!("<bash-input>STRIPE_KEY={KEY} printenv</bash-input>")),
        claude(home, "one", &format!("<bash-stdout>STRIPE_KEY={KEY}</bash-stdout><bash-stderr></bash-stderr>")),
        answers("Fixed."),
    ];
    log(home, ".claude/projects/a/one.jsonl", &lines);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thing = brought(&mut w).await;
    assert_eq!(said(&w, thing).len(), 1, "the person said one thing: {:?}", said(&w, thing));
    assert!(!all_of(&w, thing).contains(KEY), "{:?}", said(&w, thing));
}

/// The same in Codex, in a log that has no events for what the person said.
#[tokio::test]
async fn of_a_command_that_the_person_ran_in_codex_nothing_it_gave_back_comes_along() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let message = |text: &str| {
        json!({"type": "response_item", "timestamp": "2026-05-01T01:00:01Z", "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": text}]}})
    };
    let ran = format!(
        "<user_shell_command>\n<command>\nprintenv\n</command>\n<result>\nExit code: 0\nOutput:\nSTRIPE_KEY={KEY}\n</result>\n</user_shell_command>"
    );
    let meta = json!({"type": "session_meta", "payload": {"id": "one", "cwd": home}});
    log(home, ".codex/sessions/rollout-one.jsonl", &[meta, message("Fix the till"), message(&ran)]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thing = brought(&mut w).await;
    assert!(!all_of(&w, thing).contains(KEY), "{:?}", said(&w, thing));
}

/// It began with something large, a picture or a long paste, and that line is longer than what the list reads of the begin.
#[tokio::test]
async fn one_that_begins_with_something_large_comes_too() {
    let mut wrong = vec![];
    for (case, last, elsewhere) in [
        ("a short end", "Fixed.".to_owned(), false),
        ("a long end", "It is mended now. ".repeat(2_000), false),
        ("its agent went into a folder below", "Fixed.".to_owned(), true),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        fs::create_dir(home.join("till")).unwrap();
        let mut end = answers(&last);
        end["cwd"] = if elsewhere { json!(home.join("till")) } else { json!(home) };
        let id = "0198aaaa-0000-7000-8000-000000000001";
        log(home, &format!(".claude/projects/a/{id}.jsonl"), &[claude(home, id, &"What is this? ".repeat(8_000)), end]);
        let _engine = Engine::start(home);
        let mut w = Window::open(home);
        // Nobody touched it since the list, and to look again changes nothing.
        for _ in 0..2 {
            let all = looks(&mut w).await;
            let [row] = &all.rows[..] else { panic!("{case}: {all:?}") };
            let came = w.act(brings(row)).await;
            if came != Outcome::Ok || row.reason.is_some() {
                wrong.push(format!("{case}: {:?}, {:?}, {came:?}", row.name, row.reason));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Codex writes its instructions into the first line, and that one alone says which session it is.
#[tokio::test]
async fn one_of_codex_with_long_instructions_is_in_the_list() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let meta = json!({"type": "session_meta", "payload": {"id": "one", "cwd": home,
        "base_instructions": {"text": "Be careful. ".repeat(6_000)}}});
    let event = json!({"type": "event_msg", "payload": {"type": "user_message", "message": "hello"}});
    log(home, ".codex/sessions/rollout-one.jsonl", &[meta, event]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    assert_eq!(all.rows.len(), 1, "{:?}", all.issues);
}

/// The person chose that what nobody used for a day goes away. What they bring over now they want to have now.
#[tokio::test]
async fn an_old_one_that_came_just_now_is_not_put_away_as_unused() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let _host = Here::with(home, &[], Limits { tick: Duration::from_millis(5), ..Limits::default() });
    let mut w = Window::open(home);
    let uses = |w: &Window, things| w.send(Up::Uses(Uses { window: uuid::Uuid::nil(), things, only_here: vec![] }));
    uses(&w, vec![]);
    w.until("its name", |w| w.nova.is_some()).await;
    let id = w.nova.unwrap();
    w.ok(Act::Tidy { id, tidy: Tidy { hours: 24, tabs: None, at: 1 } }).await;
    let (used, unused) = (w.make(Kind::Thread { pick: None }).await, w.make(Kind::Thread { pick: None }).await);
    let there = async |w: &mut Window| {
        nova_store::AHEAD.fetch_add(60_000, Relaxed);
        uses(w, vec![(used, 0)]);
        w.wait(60).await;
    };
    for _ in 0..12 {
        there(&mut w).await;
    }
    // Nova has been here for a week.
    nova_store::AHEAD.fetch_add(7 * 24 * 3_600_000, Relaxed);
    let row = looks(&mut w).await.rows.remove(0);
    w.ok(brings(&row)).await;
    w.until("it", |w| w.things.contains_key(&row.id)).await;
    for minute in 0..200 {
        there(&mut w).await;
        assert!(!w.thing(row.id).settled, "it was put away {minute} minutes after it came");
        if w.thing(unused).settled {
            return;
        }
    }
    panic!("one that nobody used goes, or this test cannot tell");
}

/// Grok Build writes an answer in pieces. All of them together are more than one line to a window may hold.
#[tokio::test]
async fn an_answer_in_pieces_that_is_very_long_can_be_opened() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let piece = |is: &str, text: &str| {
        json!({"method": "session/update", "params": {"sessionId": "one", "cwd": home, "update": {"sessionUpdate": is,
            "content": {"type": "text", "text": text}}}})
    };
    let mut lines = vec![piece("user_message_chunk", "Show me the log")];
    lines.extend(std::iter::repeat_n(piece("agent_message_chunk", &"a line of it\n".repeat(240_000)), 7));
    lines.push(piece("user_message_chunk", "Thank you"));
    log(home, ".grok/sessions/a/b/updates.jsonl", &lines);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    w.ok(brings(&row)).await;
    let elsewhere = w.make(Kind::Thread { pick: None }).await;
    w.send(Up::Open { thing: row.id, since: None, last: 100 });
    for n in 0..100 {
        w.wait(50).await;
        if said(&w, row.id).len() == 2 {
            return;
        }
        assert!(
            n < 99,
            "it does not open. The line ended {} times, another session is there: {}",
            w.byes,
            w.things.contains_key(&elsewhere)
        );
    }
}

/// A name out of a log can turn the writing round, so that it reads as something else.
#[tokio::test]
async fn no_name_of_a_session_or_its_project_turns_the_writing_round() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let odd = home.join("shop\u{202e}gpj");
    fs::create_dir(&odd).unwrap();
    log(home, ".claude/projects/a/one.jsonl", &[claude(&odd, "one", "Mend \u{202e}llit eht\u{2066} now")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    let turns = |it: &str| it.contains(['\u{202e}', '\u{2066}']);
    assert!(!turns(&row.name), "in the list: {:?}", row.name);
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    let project = &w.spaces[&w.thing(row.id).workspace].name;
    assert!(!turns(&w.thing(row.id).name) && !turns(project), "{:?} in {project:?}", w.thing(row.id).name);
}

/// Every file of the other programs with its bytes, its time and its size, and every folder with its time.
fn stand(home: &Path) -> BTreeMap<PathBuf, (std::time::SystemTime, u64, Vec<u8>)> {
    let (mut all, mut todo) = (BTreeMap::new(), vec![home.join(".claude"), home.join(".codex"), home.join(".t3")]);
    while let Some(folder) = todo.pop() {
        let Ok(is) = fs::metadata(&folder) else { continue };
        all.insert(folder.clone(), (is.modified().unwrap(), 0, vec![]));
        for it in fs::read_dir(folder).unwrap().flatten() {
            if it.path().is_dir() {
                todo.push(it.path());
            } else {
                let is = it.metadata().unwrap();
                all.insert(it.path(), (is.modified().unwrap(), is.len(), fs::read(it.path()).unwrap()));
            }
        }
    }
    all
}

/// T3 Code at work, one that was shut, one that was cut off and left its log without its index, and one with the older way of
/// writing. In each nothing is made, moved or changed, and T3 Code writes on while Nova looks.
#[tokio::test]
async fn the_list_of_t3_code_is_left_as_it_is_however_t3_code_ended() {
    for how in ["at work", "shut", "cut off", "the older way"] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till")]);
        let db = t3(home, false, "claudeAgent", "one", "Till", home);
        let at = home.join(".t3/userdata");
        let mut held = None;
        match how {
            "at work" => held = Some(db),
            "shut" => drop(db),
            "cut off" => {
                let all = ["state.sqlite", "state.sqlite-wal", "state.sqlite-shm"].map(|it| at.join(it));
                let were = all.each_ref().map(|it| fs::read(it).unwrap());
                drop(db);
                all.iter().zip(were).for_each(|(it, was)| fs::write(it, was).unwrap());
            }
            _ => {
                db.pragma_update(None, "journal_mode", "delete").unwrap();
                drop(db);
            }
        }
        let before = stand(home);
        let _engine = Engine::start(home);
        let mut w = Window::open(home);
        for _ in 0..3 {
            let all = looks(&mut w).await;
            assert_eq!((&*all.rows[0].name, all.rows[0].t3), ("Till", true), "{how}: {:?}", all.issues);
        }
        assert_eq!(stand(home), before, "{how}");
        if let Some(db) = held {
            db.execute("UPDATE projection_threads SET title = 'Till, again'", []).unwrap();
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0)).unwrap();
            assert_eq!(looks(&mut w).await.rows[0].name, "Till, again");
        }
    }
}

/// Two windows bring the same one at the same moment.
#[tokio::test]
async fn brought_by_two_windows_at_once_it_is_there_once() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let mut lines = vec![claude(home, "one", "Read me")];
    lines.extend(std::iter::repeat_n(answers("an answer"), 3_000));
    log(home, ".claude/projects/a/one.jsonl", &lines);
    let mut engine = Engine::start(home);
    let (mut a, mut b) = (Window::open(home), Window::open(home));
    let row = looks(&mut a).await.rows.remove(0);
    let ids = [ActId::new(), ActId::new()];
    a.send(Up::Do(Do { id: ids[0], act: brings(&row) }));
    b.send(Up::Do(Do { id: ids[1], act: brings(&row) }));
    a.until("an answer", |w| w.done.iter().any(|it| it.0 == ids[0] && it.1 == Outcome::Ok)).await;
    b.until("an answer", |w| w.done.iter().any(|it| it.0 == ids[1] && it.1 == Outcome::Ok)).await;
    a.wait(2_000).await;
    engine.kill();
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let its =
        "SELECT count(*) FROM items JOIN rows ON rows.key = items.key >> 32 WHERE rows.json LIKE '{\"thing\"%Read me%'";
    assert_eq!((count(its), count("SELECT count(*) FROM clearing WHERE key > 0")), (3_001, 0));
}

/// What was laid down when the disk got full is cleared away once there is room, and not only when Nova begins anew.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn what_a_full_disk_cut_off_is_cleared_away_once_there_is_room() {
    let folder = crate::disk::small();
    let home = folder.path();
    let elsewhere = tempfile::tempdir().unwrap();
    // The logs lie on another disk, or they could not be there at all.
    let logs = elsewhere.path().join("projects/a");
    fs::create_dir_all(&logs).unwrap();
    let mut file = fs::File::create(logs.join("one.jsonl")).unwrap();
    writeln!(file, "{}", claude(home, "one", "Read me")).unwrap();
    for n in 0..9_000 {
        writeln!(file, "{}", answers(&format!("answer {n} {}", "with some words in it ".repeat(20)))).unwrap();
    }
    drop(file);
    std::os::unix::fs::symlink(elsewhere.path(), home.join(".claude")).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    let other = home.join("something-large");
    fs::write(&other, vec![1; 2 << 20]).unwrap();
    let no = w.act(brings(&row)).await;
    assert!(matches!(&no, Outcome::No(no) if no.words.contains("The disk is full")), "{no:?}");
    assert!(!w.things.contains_key(&row.id));
    fs::remove_file(&other).unwrap();
    // Nova writes again.
    w.make(Kind::Thread { pick: None }).await;
    w.wait(3_000).await;
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    let left: i64 = db.query_row("SELECT count(*) FROM items", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0, "of what nobody will ever see");
}

/// How long until the list stands with three thousand old sessions, and what the engine holds then.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "a measure"]
async fn three_thousand_old_sessions() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let result = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "x".repeat(20_000)}]}});
    for n in 0..3_000 {
        let mut lines = vec![claude(home, &format!("s{n}"), &format!("Task {n}"))];
        for _ in 0..20 {
            lines.extend([result.clone(), answers("Done.")]);
        }
        log(home, &format!(".claude/projects/p{}/s{n}.jsonl", n % 40), &lines);
    }
    let engine = Engine::start(home);
    let mut w = Window::open(home);
    let holds = || {
        let all = fs::read_to_string(format!("/proc/{}/status", engine.pid())).unwrap();
        let of = |name: &str| all.lines().find(|it| it.starts_with(name)).unwrap().to_owned();
        (of("VmRSS"), of("VmHWM"))
    };
    w.until("its name", |w| w.nova.is_some()).await;
    eprintln!("before {:?}", holds());
    for _ in 0..3 {
        let at = Instant::now();
        assert_eq!(looks(&mut w).await.rows.len(), 3_000);
        eprintln!("the list after {:?}, {:?}", at.elapsed(), holds());
    }
}

/// A small zipped log that is very large when it is opened. Nova says so and never holds it.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "a measure"]
async fn a_zipped_log_that_is_very_large_inside() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let mut all = format!("{}\n", json!({"type": "session_meta", "payload": {"id": "one", "cwd": home}}));
    let event = json!({"type": "event_msg", "payload": {"type": "agent_message", "message": "a".repeat(1 << 20)}});
    for _ in 0..1_000 {
        all += &format!("{event}\n");
    }
    let its = ruzstd::encoding::compress_to_vec(all.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest);
    let at = home.join(".codex/sessions/rollout-one.jsonl.zst");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, &its).unwrap();
    eprintln!("{} bytes on the disk, {} inside", its.len(), all.len());
    drop(all);
    let engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    assert!(all.rows.is_empty() && all.issues.iter().any(|it| it.contains("larger than 200 MB")), "{all:?}");
    let holds = fs::read_to_string(format!("/proc/{}/status", engine.pid())).unwrap();
    let most = holds.lines().find_map(|it| it.strip_prefix("VmHWM:")).unwrap();
    let most: u64 = most.trim().trim_end_matches(" kB").parse().unwrap();
    assert!(most < 150_000, "{most} kB");
}

struct Doors(tokio::sync::mpsc::Receiver<nova_link::Accepted>);

impl nova_link::Door for Doors {
    fn next(&mut self) -> nova_link::Later<'_, std::io::Result<Box<dyn nova_link::Stream>>> {
        Box::pin(std::future::pending())
    }

    fn admit(&mut self) -> nova_link::Later<'_, std::io::Result<nova_link::Accepted>> {
        Box::pin(async { self.0.recv().await.ok_or(std::io::ErrorKind::NotConnected.into()) })
    }
}

struct Far(tokio::sync::mpsc::Sender<nova_link::Accepted>);

impl nova_link::Road for Far {
    fn dial(&self) -> nova_link::Later<'_, std::io::Result<Box<dyn nova_link::Stream>>> {
        Box::pin(async {
            let (near, far) = tokio::io::duplex(1 << 16);
            let one = nova_link::Accepted {
                stream: Box::new(far),
                thread: None,
                who: Some("phone".into()),
                active: Box::new(|| true),
            };
            self.0.send(one).await.map_err(|_| std::io::ErrorKind::NotConnected)?;
            Ok(Box::new(near) as Box<dyn nova_link::Stream>)
        })
    }
}

/// The person's own phone, or another computer of theirs: it sees what came, and can neither list nor bring.
#[tokio::test]
async fn from_another_device_of_the_person_nothing_is_listed_or_brought() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let (put, take) = tokio::sync::mpsc::channel(1);
    let options = nova_host::Options {
        folder: home.into(),
        name: "Here".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = nova_host::Within::new(options, Some(Box::new(Doors(take))));
    let mut here = Window::open(home);
    let row = looks(&mut here).await.rows.remove(0);
    let mut phone = Window::by(Far(put));
    phone.until("its name", |w| w.nova.is_some()).await;
    phone.send(Up::Get { id: 42, get: Get::Sessions });
    phone.until("an answer", |w| !w.no.is_empty() || !w.got.is_empty()).await;
    assert!(phone.got.is_empty() && phone.no.len() == 1, "{:?}", phone.no);
    assert_eq!(phone.no(brings(&row)).await, NoCode::Forbidden);
    here.wait(300).await;
    assert!(!here.things.contains_key(&row.id) && !phone.things.contains_key(&row.id));
}

/// 0.0.11 opens the file, with one that can be gone on with, one that can only be read, a question that is open and one that
/// was cut off in the middle. `NOVA_OLD`: its engine.
#[tokio::test]
#[ignore = "needs the engine of 0.0.11"]
async fn an_older_nova_opens_what_came_and_loses_nothing() {
    let old = std::env::var_os("NOVA_OLD").expect("the engine of 0.0.11");
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let omp = [
        json!({"type": "session", "id": "two", "cwd": home}),
        json!({"type": "message", "message": {"role": "user", "content": "Paint the door"}}),
    ];
    log(home, ".omp/agent/sessions/a/two.jsonl", &omp);
    let mut lines = vec![claude(home, "long", "Read me")];
    lines.extend(std::iter::repeat_n(answers("an answer"), 6_000));
    log(home, ".claude/projects/a/long.jsonl", &lines);
    let mut engine = Engine::quick(home);
    let mut w = Window::open(home);
    let asker = session(&mut w, home).await;
    w.say(asker, ASKS).await;
    w.until("the question", |w| w.asks(asker).len() == 1).await;
    w.until("the end of the turn", |w| w.ends(asker).len() == 1).await;
    let rows = looks(&mut w).await.rows;
    let row = |name: &str| rows.iter().find(|it| it.session == name).unwrap().clone();
    for name in ["one", "two"] {
        w.ok(brings(&row(name))).await;
    }
    w.send(Up::Do(Do { id: ActId::new(), act: brings(&row("long")) }));
    w.wait(120).await;
    engine.kill();
    let count = |sql: &str| {
        let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
        db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap()
    };
    eprintln!(
        "cut off: {} places, {} items",
        count("SELECT count(*) FROM clearing"),
        count("SELECT count(*) FROM items")
    );
    drop(w);
    for (which, program) in [("0.0.11", Some(&old)), ("this one again", None)] {
        let mut engine = match program {
            Some(it) => Engine::launch(std::process::Command::new(it), home, &["--pretend"]),
            None => Engine::quick(home),
        };
        let mut w = Window::open(home);
        w.until("its name", |w| w.nova.is_some()).await;
        let (one, two) = (row("one").id, row("two").id);
        w.look_at(one).await;
        w.look_at(two).await;
        w.look_at(asker).await;
        assert_eq!((said(&w, one), w.words(one)), (vec!["Fix the till".to_owned()], vec!["Fixed."]), "{which}");
        assert_eq!(said(&w, two), ["Paint the door"], "{which}");
        assert_eq!(w.asks(asker).len(), 1, "{which}");
        assert!(!w.things.contains_key(&row("long").id), "{which}");
        w.wait(1_500).await;
        eprintln!("{which}: {:?}", w.asks(asker)[0]);
        engine.kill();
        let (left, items) = (count("SELECT count(*) FROM clearing"), count("SELECT count(*) FROM items"));
        eprintln!("{which}: {left} places to clear, {items} items");
        assert!(items < 100, "{which}: what was cut off goes");
    }
}

/// A line of 180 MB, lines that are cut and lines that are nested without end: what is around them comes, and Nova holds none
/// of it.
#[tokio::test]
async fn a_line_without_an_end_costs_no_memory() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let path = log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till")]);
    let mut file = fs::File::options().append(true).open(&path).unwrap();
    file.write_all(b"{\"type\":\"assistant\",\"message\":{\"content\":\"").unwrap();
    let part = vec![b'x'; 1 << 20];
    (0..180).for_each(|_| file.write_all(&part).unwrap());
    let deep = "[".repeat(100_000);
    write!(file, "\"}}}}\n{deep}\n{{\"type\":\n\u{0}\n{}\n", answers("Fixed.")).unwrap();
    drop(file);
    let engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    assert_eq!((said(&w, row.id).len(), w.words(row.id)), (1, vec!["Fixed."]), "{:?}", w.notes(row.id));
    #[cfg(target_os = "linux")]
    {
        let holds = fs::read_to_string(format!("/proc/{}/status", engine.pid())).unwrap();
        let most = holds.lines().find_map(|it| it.strip_prefix("VmHWM:")).unwrap();
        let most: u64 = most.trim().trim_end_matches(" kB").parse().unwrap();
        assert!(most < 150_000, "{most} kB");
    }
    _ = engine;
}

/// Its program writes on while Nova looks and brings. It comes as it was at one moment, or it is said that it changed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_is_being_written_comes_as_it_was_or_not_at_all() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let path = log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Count"), answers("0")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let ends = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writes = std::thread::spawn({
        let ends = ends.clone();
        move || {
            let mut file = fs::File::options().append(true).open(path).unwrap();
            for n in 1.. {
                // In two pieces, as a program that is cut off in a line.
                let line = answers(&n.to_string()).to_string();
                let (a, b) = line.split_at(line.len() / 2);
                file.write_all(a.as_bytes()).unwrap();
                file.write_all(b.as_bytes()).unwrap();
                file.write_all(b"\n").unwrap();
                std::thread::sleep(Duration::from_millis(4));
                if ends.load(Relaxed) {
                    return;
                }
            }
        }
    });
    let mut came = None;
    for _ in 0..300 {
        let row = looks(&mut w).await.rows.remove(0);
        match w.act(brings(&row)).await {
            Outcome::Ok => {
                came = Some(row.id);
                break;
            }
            Outcome::No(no) => assert_eq!(no.code, NoCode::Late, "{no:?}"),
        }
    }
    ends.store(true, Relaxed);
    writes.join().unwrap();
    if let Some(id) = came {
        w.look_at(id).await;
        let all: Vec<usize> = w.words(id).iter().map(|it| it.parse().unwrap()).collect();
        assert!(all.windows(2).all(|it| it[0] + 1 == it[1]), "none is missing in the middle: {all:?}");
    }
}

/// The folder where it ran is gone. The list says so, it comes, and nobody makes that folder again.
#[tokio::test]
async fn where_the_folder_is_gone_it_can_be_read() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let gone = home.join("gone");
    log(home, ".claude/projects/a/one.jsonl", &[claude(&gone, "one", "Fix the till"), answers("Fixed.")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    assert_eq!(row.reason.as_deref(), Some("Its folder is gone"));
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    assert_eq!(w.words(row.id), ["Fixed."]);
    assert!(!gone.exists());
}

/// Codex keeps a log for each helper too. The person never talked with it, and what stands there as theirs is of the agent that
/// started it.
#[tokio::test]
async fn a_helper_of_codex_is_not_offered_as_a_session_of_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let event = json!({"type": "event_msg", "payload": {"type": "user_message", "message": "hello"}});
    let meta =
        |id: &str, source: Value| json!({"type": "session_meta", "payload": {"id": id, "cwd": home, "source": source}});
    let helps = json!({"subagent": {"thread_spawn": {"parent_thread_id": "one", "depth": 1}}});
    log(home, ".codex/sessions/rollout-one.jsonl", &[meta("one", json!("cli")), event.clone()]);
    log(home, ".codex/sessions/rollout-two.jsonl", &[meta("two", helps), event]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await.rows;
    assert_eq!(all.iter().map(|it| &*it.session).collect::<Vec<_>>(), ["one"]);
}

/// The list shows the first words of the person as the name. A command with a key is none of them.
#[tokio::test]
async fn a_command_that_the_person_ran_first_is_no_name_in_the_list() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let ran = claude(home, "one", &format!("<bash-input>TOKEN={KEY} deploy</bash-input>"));
    log(home, ".claude/projects/a/one.jsonl", &[ran, claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    assert_eq!(looks(&mut w).await.rows[0].name, "Fix the till");
}

/// A small file can hold a very large log. It is not read as a whole, the list says it, and the others come.
#[tokio::test]
async fn a_log_that_is_too_large_does_not_come_and_the_list_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let meta = format!("{}\n", json!({"type": "session_meta", "payload": {"id": "zipped", "cwd": home}}));
    // One part as it is, and then the same letter 128 KB long, again and again.
    let zipped = |parts: usize| {
        let mut all = vec![0x28, 0xb5, 0x2f, 0xfd, 0, 56];
        all.extend(&((meta.len() as u32) << 3).to_le_bytes()[..3]);
        all.extend(meta.as_bytes());
        for n in 1..=parts {
            all.extend(&((128u32 << 10) << 3 | 1 << 1 | u32::from(n == parts)).to_le_bytes()[..3]);
            all.push(b'\n');
        }
        all
    };
    let at = home.join(".codex/sessions/rollout-one.jsonl.zst");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, zipped(1_700)).unwrap();
    let plain = log(home, ".claude/projects/a/plain.jsonl", &[claude(home, "plain", "Read all")]);
    fs::File::options().write(true).open(plain).unwrap().set_len(201_000_000).unwrap();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    assert_eq!(all.rows.iter().map(|it| &*it.session).collect::<Vec<_>>(), ["one"]);
    assert!(
        all.issues.iter().any(|it| it == "2 of them are larger than 200 MB and do not come over."),
        "{:?}",
        all.issues
    );
    w.ok(brings(&all.rows[0])).await;
    // All of its parts count together.
    fs::write(&at, [zipped(900), zipped(900)].concat()).unwrap();
    let all = looks(&mut w).await;
    assert!(all.issues.iter().any(|it| it.starts_with("2 of them are larger")), "{:?}", all.issues);
    // One below that is there as ever.
    fs::write(&at, zipped(100)).unwrap();
    let all = looks(&mut w).await;
    assert!(all.rows.iter().any(|it| it.session == "zipped"), "{all:?}");
}

/// A folder that cannot be opened is not left out in silence.
#[tokio::test]
async fn a_place_that_cannot_be_opened_is_said() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(home.join(".claude/projects"), "").unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    assert!(all.issues.iter().any(|it| it == "1 of them could not be read."), "{:?}", all.issues);
}
