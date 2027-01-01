//! Sessions that other programs began: which ones there are, what comes over, and that nothing ever goes into the original.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::{rooms::*, *};
use nova_store::{Keep, Store};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::Instant;

const ORIGINAL: &str = "0198aaaa-original";

/// A thread of the first agent that is to go on with a copy of that session.
async fn is_to_copy(folder: &Path, a: &std::sync::Arc<Puppet>) -> ThingId {
    let host = Here::start(folder, &[a]);
    let thing = Window::open(folder).thread_with(pick_of("a")).await;
    drop(host);
    let resume = nova_agents::copy_of(ORIGINAL);
    Store::open(&folder.join("nova.db"))
        .unwrap()
        .write(Keep::Disk, |w| w.set_talk(thing, "a", Some(&resume), 0))
        .unwrap();
    thing
}

fn open_card(w: &Window) -> Option<Decision> {
    w.decisions.iter().find(|it| it.state == Decided::Open).cloned()
}

/// Whatever its program says and whenever: without a name of its own there is no copy, its turn is over, and the next start
/// makes a copy again and never goes on in the original.
#[tokio::test]
async fn what_the_original_is_called_is_never_taken_for_a_copy() {
    for (case, at_start, later) in [
        ("at once", Some(ORIGINAL), None),
        ("without a name at once", Some(""), None),
        ("with its turn", None, Some(ORIGINAL)),
        ("without a name with its turn", None, Some("")),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let thing = is_to_copy(folder.path(), &a).await;
        *a.copies.lock().unwrap() = at_start.map(Into::into);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("fork:0198aaaa-original"), "{case}");
        if let Some(later) = later {
            p.begin().await;
            p.tell(Event::Ready { resume: Some(later.into()), model: None }).await;
        }
        // It was told nothing, or is ended in the middle.
        p.gone().await;
        w.until("the end", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
        assert!(
            matches!(&w.ends(thing)[..], [Why::Failed(why)] if why.contains("made no copy")),
            "{case}: {:?}",
            w.ends(thing)
        );
        w.until("the card", |w| open_card(w).is_some()).await;
        let card = open_card(&w).unwrap();
        let ways: Vec<_> = card.choices.iter().map(|it| &*it.label).collect();
        assert_eq!(ways, ["Try again", "Tell it all again", "Leave it"], "{case}");
        assert!(programs.none(), "{case}: nobody is told it all without a word of the person");
        drop(host);
        *a.copies.lock().unwrap() = None;
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "and now").await;
        let p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("fork:0198aaaa-original"), "{case}: the next message");
    }
}

#[tokio::test]
async fn once_there_is_a_copy_it_goes_on_in_that() {
    for at_start in [Some("copy-1"), None] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let thing = is_to_copy(folder.path(), &a).await;
        *a.copies.lock().unwrap() = at_start.map(Into::into);
        let host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "go on").await;
        let mut p = programs.next().await;
        let key = p.begin().await;
        p.tell(Event::Ready { resume: Some("copy-1".into()), model: None }).await;
        p.words(&key, "Done.").await;
        p.end(key, Why::Done).await;
        w.until("the end", |w| w.ends(thing) == [Why::Done] && !w.busy(thing)).await;
        drop(host);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "and now").await;
        assert_eq!(programs.next().await.resume.as_deref(), Some("copy-1"));
    }
}

/// Its program could not open the original, whyever. That is no reason to begin a talk that knows nothing.
#[tokio::test]
async fn a_copy_that_does_not_begin_is_said_and_stays_to_be_made() {
    // It cannot start at all, or it does not find the original and would gladly begin a new talk.
    for lost in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", Duration::ZERO);
        let thing = is_to_copy(folder.path(), &a).await;
        let breaks = |so| if lost { &a.lost } else { &a.broken }.store(so, std::sync::atomic::Ordering::SeqCst);
        breaks(true);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        w.look_at(thing).await;
        w.say(thing, "go on").await;
        w.until("the end", |w| !w.ends(thing).is_empty() && !w.busy(thing)).await;
        assert!(programs.none(), "lost: {lost}");
        breaks(false);
        w.say(thing, "once more").await;
        assert_eq!(programs.next().await.resume.as_deref(), Some("fork:0198aaaa-original"), "lost: {lost}");
    }
}

/// A log of another program, a line for each of these.
fn log(home: &Path, at: &str, lines: &[Value]) -> PathBuf {
    let path = home.join(at);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, lines.iter().map(|it| format!("{it}\n")).collect::<String>()).unwrap();
    path
}

fn claude(home: &Path, session: &str, said: &str) -> Value {
    json!({"type": "user", "sessionId": session, "cwd": home, "timestamp": "2026-05-01T01:00:00Z",
        "message": {"role": "user", "content": said}})
}

fn answers(said: &str) -> Value {
    json!({"type": "assistant", "timestamp": "2026-05-01T01:00:05Z",
        "message": {"role": "assistant", "model": "big", "content": [{"type": "text", "text": said}]}})
}

/// Every byte of the other programs, by file.
fn theirs(home: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut todo: Vec<_> = [".claude", ".codex", ".omp", ".grok", ".t3"].map(|it| home.join(it)).into();
    while let Some(folder) = todo.pop() {
        for it in fs::read_dir(folder).into_iter().flatten().flatten() {
            if it.path().is_dir() {
                todo.push(it.path());
            } else {
                all.insert(it.path(), fs::read(it.path()).unwrap());
            }
        }
    }
    all
}

async fn looks(w: &mut Window) -> Sessions {
    w.got.clear();
    w.send(Up::Get { id: 42, get: Get::Sessions });
    w.until("the list", |w| w.got.iter().any(|it| matches!(it, Got::Sessions(_)))).await;
    let Some(Got::Sessions(all)) = w.got.pop() else { panic!("something else came") };
    all
}

fn brings(it: &SessionRow) -> Act {
    let (agent, session, folder) = (it.agent.clone(), it.session.clone(), it.folder.clone());
    Act::Bring { id: it.id, agent, session, folder, size: it.size, ask: None }
}

fn said(w: &Window, thing: ThingId) -> Vec<String> {
    let said = |it: &Item| if let Body::Said(it) = &it.body { Some(it.text.clone()) } else { None };
    w.all(thing).filter_map(said).collect()
}

/// The list of T3 Code, as its engine writes it. As long as this is held, what came last stands beside it.
fn t3(home: &Path, second: bool, agent: &str, session: &str, title: &str, project: &Path) -> rusqlite::Connection {
    let folder = home.join(".t3/userdata");
    fs::create_dir_all(&folder).unwrap();
    let db = rusqlite::Connection::open(folder.join(if second { "statev2.sqlite" } else { "state.sqlite" })).unwrap();
    db.pragma_update(None, "journal_mode", "wal").unwrap();
    let (threads, runs, how) = if second {
        (
            "orchestration_v2_projection_threads",
            "orchestration_v2_projection_provider_threads(thread_id, provider, payload_json)",
            json!({"nativeThreadRef": {"nativeId": session}}),
        )
    } else {
        (
            "projection_threads",
            "provider_session_runtime(thread_id, provider_name, resume_cursor_json)",
            json!({"resume": session}),
        )
    };
    let table = runs.split('(').next().unwrap();
    db.execute_batch(&format!(
        "CREATE TABLE {threads}(thread_id, title, project_id); CREATE TABLE projection_projects(project_id, workspace_root);
         CREATE TABLE {runs};"
    ))
    .unwrap();
    db.execute(&format!("INSERT INTO {threads} VALUES ('t', ?, 'p')"), [title]).unwrap();
    db.execute("INSERT INTO projection_projects VALUES ('p', ?)", [project.to_str().unwrap()]).unwrap();
    db.execute(&format!("INSERT INTO {table} VALUES ('t', ?, ?)"), [agent, &how.to_string()]).unwrap();
    db
}

/// The list of the window offers them as long as there are some and none ever came. That goes by the names of the files: no log is
/// read, and what a program wrote down for Nova itself is none of them.
#[tokio::test]
async fn whether_old_sessions_are_there_is_said_until_one_came() {
    async fn there(w: &mut Window) -> bool {
        w.got.clear();
        w.send(Up::Get { id: 43, get: Get::SessionsThere });
        w.until("the answer", |w| w.got.iter().any(|it| matches!(it, Got::SessionsThere(_)))).await;
        matches!(w.got.pop(), Some(Got::SessionsThere(true)))
    }
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let _host = Here::start(home, &[]);
    let mut w = Window::open(home);
    assert!(!there(&mut w).await, "nothing is there");
    log(home, ".claude/projects/shop/agent-1.jsonl", &[claude(home, "helper", "Look")]);
    fs::write(home.join(".claude/projects/shop/notes.txt"), "no log").unwrap();
    assert!(!there(&mut w).await, "a helper and a note are no session");
    // Nobody can read this one, and for that nobody has to.
    fs::write(home.join(".claude/projects/shop/one.jsonl"), [0xff; 32]).unwrap();
    assert!(there(&mut w).await);
    log(home, ".claude/projects/shop/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let row = looks(&mut w).await.rows.remove(0);
    w.act(brings(&row)).await;
    log(home, ".claude/projects/shop/two.jsonl", &[claude(home, "two", "Paint the door"), answers("Done.")]);
    assert!(!there(&mut w).await, "one came");
}

/// What a person does: they look, choose one, and it is there with both sides, under the name that it had. Once, also when they
/// bring it again and Nova was killed in between.
#[tokio::test]
async fn a_session_of_t3_code_comes_over_once_with_its_name_and_both_sides() {
    for t3_runs in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        let shop = home.join("shop");
        fs::create_dir(&shop).unwrap();
        let web = json!({"type": "assistant", "timestamp": "2026-05-01T01:00:03Z", "message": {"role": "assistant",
            "content": [{"type": "tool_use", "name": "WebFetch", "input": {"url": "https://example.com/?key=k1"}}]}});
        let lines = [claude(&shop, "one", "Fix the till"), web, json!({"type": "of next year"}), answers("Fixed.")];
        let path = log(home, ".claude/projects/shop/one.jsonl", &lines);
        fs::write(&path, fs::read_to_string(&path).unwrap() + "{broken\n").unwrap();
        let db = t3(home, false, "claudeAgent", "one", "Till", &home.join("elsewhere"));
        let db = Some(db).filter(|_| t3_runs);
        let before = theirs(home);
        let mut engine = Engine::start(home);
        let mut w = Window::open(home);
        let all = looks(&mut w).await;
        let [row] = &all.rows[..] else { panic!("{all:?}") };
        assert_eq!((&*row.name, row.t3, row.here, &*row.model), ("Till", true, false, "big"), "{:?}", all.issues);
        assert_eq!((row.end - row.start, &row.reason), (5000, &None));
        // Where it ran counts, and not where the project of T3 Code is.
        assert_eq!(row.folder, shop.to_str().unwrap());
        assert!(!w.things.contains_key(&row.id), "to look brings nothing");
        w.ok(brings(row)).await;
        w.look_at(row.id).await;
        assert_eq!((said(&w, row.id), w.words(row.id)), (vec!["Fix the till".to_owned()], vec!["Fixed."]));
        let step =
            |it: &Item| if let Body::Call(it) = &it.body { Some((it.tool.clone(), it.target.clone())) } else { None };
        assert_eq!(w.all(row.id).filter_map(step).collect::<Vec<_>>(), [(Tool::Web, "example.com".into())]);
        assert_eq!(w.notes(row.id), ["Nova skipped 2 lines it couldn't read."]);
        assert_eq!(w.spaces[&w.thing(row.id).workspace].folder.as_deref(), shop.to_str());
        engine.kill_and_start();
        let mut w = Window::open(home);
        let again = looks(&mut w).await;
        assert!(again.rows.iter().all(|it| it.here && it.id == row.id), "{again:?}");
        w.ok(brings(row)).await;
        w.look_at(row.id).await;
        assert_eq!(w.words(row.id), ["Fixed."]);
        assert_eq!(theirs(home), before);
        drop(db);
    }
}

#[tokio::test]
async fn the_project_of_t3_code_counts_where_the_folder_is_gone() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let meta = json!({"type": "session_meta", "payload": {"id": "one", "cwd": home.join("copy-that-is-gone")}});
    let first = json!({"type": "response_item", "payload": {"type": "message", "role": "user",
        "content": [{"type": "input_text", "text": "hello"}]}});
    let event = json!({"type": "event_msg", "payload": {"type": "user_message", "message": "hello"}});
    for name in ["rollout-1.jsonl", "rollout-2.jsonl"] {
        log(home, &format!(".codex/sessions/2026/05/01/{name}"), &[meta.clone(), first.clone(), event.clone()]);
    }
    let gone = json!({"type": "session_meta", "payload": {"id": "two", "cwd": home.join("gone-too")}});
    log(home, ".codex/sessions/rollout-3.jsonl", &[gone, event]);
    let _db = t3(home, true, "codex", "one", "From T3", home);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await.rows;
    assert_eq!(all.len(), 2, "{all:?}");
    let one = all.iter().find(|it| it.session == "one").unwrap();
    assert_eq!((&*one.name, &*one.folder, &one.reason), ("From T3", home.to_str().unwrap(), &None));
    let two = all.iter().find(|it| it.session == "two").unwrap();
    assert_eq!(two.reason.as_deref(), Some("Folder not found"));
    for it in &all {
        w.ok(brings(it)).await;
        w.look_at(it.id).await;
        assert_eq!(said(&w, it.id), ["hello"], "{}: once, and not from both kinds of lines", it.session);
    }
}

/// Between the look and the press somebody worked in it, or another session has its name now. What the person chose is not
/// there any more, so it is said, and the others still come.
#[tokio::test]
async fn a_log_that_is_not_the_one_of_the_list_does_not_come() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let paths = ["grown", "same-size", "other-folder", "gone", "stays"].map(|name| {
        let path = log(home, &format!(".claude/projects/a/{name}.jsonl"), &[claude(home, name, "Paint it blue")]);
        (name, path)
    });
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await.rows;
    assert_eq!(all.len(), 5);
    for (name, path) in &paths {
        let was = fs::read_to_string(path).unwrap();
        match *name {
            "grown" => fs::write(path, format!("{was}{}\n", answers("Done"))).unwrap(),
            "same-size" => fs::write(path, was.replace("blue", "pink")).unwrap(),
            "gone" => fs::remove_file(path).unwrap(),
            _ => {}
        }
    }
    for row in &all {
        let mut act = brings(row);
        if let (Act::Bring { folder, .. }, "other-folder") = (&mut act, &*row.session) {
            folder.push_str("-2");
        }
        w.send(Up::Do(Do { id: ActId::new(), act }));
    }
    w.until("an answer to each", |w| w.done.len() == 5).await;
    assert_eq!(w.done.iter().filter(|it| it.1 == Outcome::Ok).count(), 1, "{:?}", w.done);
    let words = |it: &Outcome| if let Outcome::No(no) = it { Some(no.words.clone()) } else { None };
    let mut words: Vec<_> = w.done.iter().filter_map(|it| words(&it.1)).collect();
    words.sort();
    let changed = "This changed since the list was made. Refresh it.";
    assert_eq!(words, [changed, changed, changed, "This no longer exists."]);
    let id = |name: &str| all.iter().find(|it| it.session == name).unwrap().id;
    w.until("the one that stayed", |w| w.things.contains_key(&id("stays"))).await;
    assert!(["grown", "same-size", "other-folder", "gone"].iter().all(|it| !w.things.contains_key(&id(it))));
    // Who looks again gets it as it is now.
    let now = looks(&mut w).await.rows;
    let grown = now.iter().find(|it| it.session == "grown").unwrap();
    w.ok(brings(grown)).await;
    w.look_at(grown.id).await;
    assert_eq!(w.words(grown.id), ["Done"]);
}

/// What was deleted here stays deleted. The original is still there, so it can come once more, and as something new.
#[tokio::test]
async fn one_that_was_deleted_here_can_be_brought_again() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let mut had = vec![];
    for _ in 0..3 {
        let [row] = &looks(&mut w).await.rows[..] else { panic!("one session") };
        assert!(!row.here && !had.contains(&row.id));
        w.ok(brings(row)).await;
        w.look_at(row.id).await;
        assert_eq!(w.words(row.id), ["Fixed."]);
        w.ok(Act::Delete { id: row.id }).await;
        had.push(row.id);
        // The list of before names one that is gone.
        assert_eq!(w.no(brings(row)).await, NoCode::Late);
    }
}

/// Nova dies at some moment. Then there is all of it or nothing, and the originals are as they were, to the last byte.
#[tokio::test]
async fn a_kill_in_the_middle_leaves_the_whole_of_it_or_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let mut lines = vec![claude(home, "many", "Read me")];
    lines.extend(std::iter::repeat_n(answers("an answer"), 4000));
    log(home, ".claude/projects/a/many.jsonl", &lines);
    let before = theirs(home);
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    for ms in [0, 5, 15, 40, 80, 150] {
        w.send(Up::Do(Do { id: ActId::new(), act: brings(&row) }));
        w.wait(ms).await;
        engine.kill();
        let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
        let its = "SELECT count(*) FROM items JOIN rows ON rows.key = items.key >> 32 WHERE rows.id = ?";
        let count: i64 = db.query_row(its, [row.id.0], |r| r.get(0)).unwrap();
        let there: i64 = db.query_row("SELECT count(*) FROM rows WHERE id = ?", [row.id.0], |r| r.get(0)).unwrap();
        assert!([(0, 0), (4001, 1)].contains(&(count, there)), "after {ms} ms: {count} of 4001, {there}");
        drop(db);
        assert_eq!(theirs(home), before, "after {ms} ms");
        engine.kill_and_start();
        w = Window::open(home);
    }
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    assert_eq!(w.all(row.id).map(|it| it.n).max(), Some(4001));
    assert_eq!(theirs(home), before);
    // What the kills left half done goes from the file by itself.
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    let end = Instant::now() + LONG_ENOUGH;
    loop {
        let count: i64 = db.query_row("SELECT count(*) FROM items", [], |r| r.get(0)).unwrap();
        if count == 4001 {
            break;
        }
        assert!(Instant::now() < end, "{count} of 4001 are in the file");
        w.wait(50).await;
    }
}

#[tokio::test]
async fn only_logs_of_sessions_are_looked_at() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let line = json!({"type": "session", "id": "one", "cwd": home});
    for at in [
        ".t3/userdata/providers/one/sessions/rollout-bad.jsonl",
        ".t3/userdata/secrets/bad.jsonl",
        ".claude/other.jsonl",
        ".claude/projects/a/agent-helper.jsonl",
        ".codex/sessions/auth.json",
        ".codex/sessions/history.jsonl",
        ".omp/agent/sessions/a/one.jsonl",
    ] {
        log(home, at, std::slice::from_ref(&line));
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(home.join(".t3/userdata/secrets"), home.join(".omp/agent/sessions/link")).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await;
    let [row] = &all.rows[..] else { panic!("{all:?}") };
    assert_eq!((&*row.agent, row.reason.as_deref()), ("omp", Some("Read-only")));
    assert_eq!(all.issues, ["Importing from Antigravity, Devin and OpenCode isn't available yet."]);
    w.ok(brings(row)).await;
    // It would go on in the original, so nothing is said there.
    let say = Act::Say {
        thing: row.id,
        item: ItemId::new(),
        text: "go on".into(),
        files: vec![],
        pick: None,
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    assert_eq!(w.no(say).await, NoCode::Late);
}

/// The list reads the begin and the end of a log, and only who brings it pays for the middle.
#[tokio::test]
async fn the_list_reads_little_and_what_comes_is_whole() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let long = answers(&"x".repeat(400_000));
    let title = json!({"type": "custom-title", "customTitle": "Buried"});
    let lines = [claude(home, "one", "Start here"), long.clone(), title, json!("no line"), long, answers("End here")];
    log(home, ".claude/projects/a/one.jsonl", &lines);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    assert_eq!((&*row.name, &*row.model), ("Start here", "big"));
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    // A long thread comes in parts.
    w.until("all of it", |w| w.all(row.id).count() == 5).await;
    assert_eq!(w.words(row.id).last(), Some(&"End here"));
    assert_eq!(w.notes(row.id), ["Nova skipped 1 line it couldn't read."]);
}

/// What its program put into the talk by itself is not what the person said, and what stood on the screen counts.
#[tokio::test]
async fn only_what_a_person_and_their_agent_said_comes_over() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let mut lines = vec![];
    for flag in ["isMeta", "isSidechain", "isCompactSummary"] {
        let mut line = claude(home, "one", "made by the program");
        line[flag] = true.into();
        lines.push(line);
    }
    let own = [
        "<command-name>/clear</command-name>",
        "<local-command-stdout>x</local-command-stdout>",
        "<system-reminder>x</system-reminder>",
    ];
    lines.extend(own.iter().chain(&["Help me"]).map(|it| claude(home, "one", it)));
    log(home, ".claude/projects/a/one.jsonl", &lines);
    let message = |role: &str, text: &str| {
        json!({"type": "response_item", "timestamp": "2026-05-01T01:00:01Z",
        "payload": {"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}})
    };
    let event = |is: &str, text: &str| json!({"type": "event_msg", "payload": {"type": is, "message": text}});
    let lines = [
        json!({"type": "session_meta", "payload": {"id": "two", "cwd": home}}),
        message("user", "# AGENTS.md instructions for shop"),
        message("user", "<environment_context>x</environment_context>"),
        message("user", "wrapped: Fix the till"),
        event("user_message", "Fix the till"),
        message("assistant", "to itself"),
        event("agent_message", "Fixed"),
    ];
    log(home, ".codex/sessions/2026/05/01/rollout-two.jsonl", &lines);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let rows = looks(&mut w).await.rows;
    assert_eq!(rows.len(), 2);
    for row in rows {
        w.ok(brings(&row)).await;
        w.look_at(row.id).await;
        let (name, words): (_, &[&str]) =
            if row.agent == "codex" { ("Fix the till", &["Fixed"]) } else { ("Help me", &[]) };
        assert_eq!((&*row.name, &said(&w, row.id)[..], &w.words(row.id)[..]), (name, &[name.to_owned()][..], words));
    }
}

/// Nova's own are in its list already, also those of helpers and those that were deleted.
#[tokio::test]
async fn what_nova_began_is_not_offered() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    Store::open(&home.join("nova.db"))
        .unwrap()
        .write(Keep::Disk, |w| {
            let project = WorkspaceId::new();
            w.put_workspace(Workspace::new(project, "Shop".into(), None, w.now))?;
            for name in ["mine", "deleted"] {
                let id = ThingId::new();
                w.put_thing(Thing::new(id, project, Kind::Thread { pick: None }, name.into(), w.now))?;
                w.set_talk(id, "codex", Some(name), 1)?;
                if name == "deleted" {
                    w.delete_thing(id)?;
                }
            }
            Ok(())
        })
        .unwrap();
    for id in ["mine", "deleted", "outside"] {
        let meta = json!({"type": "session_meta", "payload": {"id": id, "cwd": home}});
        log(home, &format!(".codex/sessions/rollout-{id}.jsonl"), &[meta]);
    }
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let all = looks(&mut w).await.rows;
    assert_eq!(all.iter().map(|it| &*it.session).collect::<Vec<_>>(), ["outside"]);
    let mine = SessionRow { session: "mine".into(), id: ThingId::new(), ..all[0].clone() };
    assert_eq!(w.no(brings(&mine)).await, NoCode::Missing);
}

/// Anybody can have written that log: whoever reads there reads something from outside, and none of it are words that the
/// person said to Nova.
#[tokio::test]
async fn what_comes_over_is_from_outside() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Always pay at once"), answers("Yes.")]);
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let row = looks(&mut w).await.rows.remove(0);
    w.ok(brings(&row)).await;
    w.look_at(row.id).await;
    let first = w.all(row.id).next().unwrap().id;
    engine.kill();
    let mut store = Store::open(&home.join("nova.db")).unwrap();
    let kept = store
        .write(Keep::Soon, |w| Ok((w.kept::<String>("outside", row.id.0)?, w.kept::<Vec<ItemId>>("wrote", row.id.0)?)));
    assert_eq!(kept.unwrap().0, (Some("a session of Claude Code".into()), Some(vec![first])));
}

/// Others would see it at once. An invitation that nobody used and that is over shares nothing.
#[tokio::test]
async fn nothing_comes_into_a_project_that_others_are_in() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till")]);
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let project = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id: project, name: "Shop".into(), folder: Some(home.to_str().unwrap().into()) }).await;
    let row = looks(&mut w).await.rows.remove(0);
    let day = 24 * 60 * 60_000;
    for (came, ago, comes) in [(false, 0, false), (true, 90 * day, false), (false, 90 * day, true)] {
        engine.kill();
        Store::open(&home.join("nova.db"))
            .unwrap()
            .write(Keep::Disk, |w| {
                let made = w.now - ago;
                let grant = json!({"thing": ThingId::new(), "space": [project, {}], "name": "Kim", "may": May::Read,
                    "see": See::All, "after": 0, "made": made, "came": came.then_some(made)});
                w.keep("guest", uuid::Uuid::from_u128(7), Some(&grant))
            })
            .unwrap();
        engine.kill_and_start();
        w = Window::open(home);
        if comes {
            w.ok(brings(&row)).await;
        } else {
            assert_eq!(w.no(brings(&row)).await, NoCode::Forbidden, "came: {came}");
        }
        assert_eq!(w.things.contains_key(&row.id), comes);
    }
}

/// From the look to the second message, with a restart in between: it goes on in a copy, and no byte of the original changes.
#[tokio::test]
async fn one_that_came_over_goes_on_in_a_copy() {
    for agent in ["claude", "codex"] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        if agent == "claude" {
            log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", "Fix the till"), answers("Fixed.")]);
        } else {
            let said = json!({"type": "event_msg", "payload": {"type": "user_message", "message": "Fix the till"}});
            let meta = json!({"type": "session_meta", "payload": {"id": "one", "cwd": home}});
            log(home, ".codex/sessions/rollout-one.jsonl", &[meta, said]);
        }
        let before = theirs(home);
        let (a, mut programs) = Puppet::new(agent, Duration::ZERO);
        let host = Here::start(home, &[&a]);
        let mut w = Window::open(home);
        let row = looks(&mut w).await.rows.remove(0);
        w.ok(brings(&row)).await;
        w.look_at(row.id).await;
        w.say(row.id, "And the drawer?").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some("fork:one"), "{agent}");
        assert!(!p.about.contains("Fix the till"), "{agent}: it knows that");
        let key = p.hear().await;
        let nova_agents::Tell::Say { key, text, .. } = key else { panic!("{key:?}") };
        assert_eq!(text, "And the drawer?", "{agent}: it is told nothing twice");
        p.tell(Event::Began(Some(key.clone()))).await;
        p.tell(Event::Ready { resume: Some("copy".into()), model: None }).await;
        p.end(key, Why::Done).await;
        w.until("the end", |w| w.ends(row.id) == [Why::Done] && !w.busy(row.id)).await;
        drop(host);
        let _host = Here::start(home, &[&a]);
        let mut w = Window::open(home);
        w.look_at(row.id).await;
        w.say(row.id, "And now?").await;
        assert_eq!(programs.next().await.resume.as_deref(), Some("copy"), "{agent}");
        assert_eq!(theirs(home), before, "{agent}");
    }
}

/// What came while one line elsewhere waited, at most. Not how long that was: each line waits until it is on the disk, and with a
/// busy disk one such wait alone took 413 ms of 3.5 s here.
#[derive(Debug, Default)]
struct Meanwhile {
    lines: usize,
    sessions: usize,
    entries: i64,
}

/// Brings all that the list has while somebody does something elsewhere, again and again.
async fn brings_meanwhile(home: &Path, many: usize, does: impl AsyncFn(&mut Window, usize)) -> Meanwhile {
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let mut other = Window::open(home);
    other.until("its name", |w| w.nova.is_some()).await;
    let rows = looks(&mut w).await.rows;
    assert_eq!(rows.len(), many);
    // How far it is written down, also where nobody sees it yet.
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    let written = || db.query_row("SELECT ifnull(max(key), 0) FROM items", [], |r| r.get::<_, i64>(0)).unwrap();
    let came = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let all = tokio::spawn({
        let came = came.clone();
        async move {
            for row in &rows {
                w.ok(brings(row)).await;
                came.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    });
    let so_far = || (came.load(std::sync::atomic::Ordering::SeqCst), written());
    let mut most = Meanwhile::default();
    while !all.is_finished() {
        let before = so_far();
        does(&mut other, most.lines).await;
        let after = so_far();
        most.lines += 1;
        most.sessions = most.sessions.max(after.0 - before.0);
        // One that begins lies far behind the one before it.
        let more = after.1 - before.1;
        most.entries = most.entries.max(if more < 1 << 32 { more } else { after.1 & 0xffff_ffff });
    }
    all.await.unwrap();
    eprintln!("{many} came. At most, while one line waited: {most:?}");
    most
}

/// Three hundred sessions come, and somebody types elsewhere. Each of their lines has its turn after a few of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_elsewhere_does_not_wait_while_many_come() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    // Much to read, and little to keep.
    for n in 0..300 {
        much_to_read(home, &format!("s{n}"), 20, 20);
    }
    let project = WorkspaceId::new();
    let most = brings_meanwhile(home, 300, async |other, n| {
        if n == 0 {
            other.ok(Act::MakeWorkspace { id: project, name: "Elsewhere".into(), folder: None }).await;
        }
        other.ok(Act::RenameWorkspace { id: project, name: format!("Elsewhere {n}") }).await;
        other.wait(2).await;
    })
    .await;
    assert!(most.lines > 50 && most.sessions <= 10, "{most:?}");
}

/// A log is read before the store is held. What they ask for meanwhile needs the store and not the disk, and they ask without a
/// pause: the shortest one on Windows is 16 ms.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn while_a_log_is_read_everybody_else_has_their_turn() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    much_to_read(home, "one", 3_000, 1);
    let most = brings_meanwhile(home, 1, async |other, _| {
        other.no(Act::RenameWorkspace { id: WorkspaceId::new(), name: "Nowhere".into() }).await;
    })
    .await;
    assert!(most.lines > 10, "{most:?}");
}

/// So many results of tools, which do not come over, and so many answers, which do.
fn much_to_read(home: &Path, session: &str, results: usize, keeps: usize) {
    let result = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "x".repeat(20_000)}]}});
    let mut lines = vec![claude(home, session, &format!("Task {session}"))];
    lines.extend(std::iter::repeat_n(result, results));
    lines.extend(std::iter::repeat_n(answers("Done."), keeps));
    log(home, &format!(".claude/projects/a/{session}.jsonl"), &lines);
}

/// And one that has gone on for months: it is written down in parts, and others have their turn between them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_elsewhere_does_not_wait_while_a_very_long_one_comes() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let mut lines = vec![claude(home, "long", "Read me")];
    lines.extend(std::iter::repeat_n(answers("an answer with some words in it"), 40_000));
    log(home, ".claude/projects/a/long.jsonl", &lines);
    let most = brings_meanwhile(home, 1, async |other, _| {
        other.no(Act::RenameWorkspace { id: WorkspaceId::new(), name: "Nowhere".into() }).await;
        other.wait(2).await;
    })
    .await;
    assert!(most.entries > 0 && most.entries <= 4_000, "{most:?}");
}

/// A session whose agent is at work, in a project of this folder.
async fn session(w: &mut Window, home: &Path) -> ThingId {
    let (project, thing) = (WorkspaceId::new(), ThingId::new());
    let folder = home.join("shop");
    fs::create_dir_all(&folder).unwrap();
    w.ok(Act::MakeWorkspace { id: project, name: "Shop".into(), folder: Some(folder.to_str().unwrap().into()) }).await;
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    w.ok(Act::Make { id: thing, workspace: project, kind, name: Some("Orders".into()) }).await;
    w.look_at(thing).await;
    thing
}

const ASKS: &str = r#"tool use_tool {"tool": "bring", "arguments": {"find": "checkout"}}"#;

/// The person has not said yes yet. So nobody has looked whether there is anything, and the agent gets to hear nothing of it:
/// the question is the same where a session fits, where none does and where there are none at all.
#[tokio::test]
async fn an_agent_that_asks_for_old_sessions_has_nothing_read() {
    let mut questions = vec![];
    for title in [Some("Mend the checkout"), Some("Paint the door"), None] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        let long_ago = fs::FileTimes::new()
            .set_accessed(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000));
        let file = title.map(|title| {
            let file = log(home, ".claude/projects/a/one.jsonl", &[claude(home, "one", title), answers("Done.")]);
            fs::File::options().write(true).open(&file).unwrap().set_times(long_ago).unwrap();
            file
        });
        let _engine = Engine::quick(home);
        let mut w = Window::open(home);
        let thing = session(&mut w, home).await;
        w.say(thing, ASKS).await;
        w.until("the end of the turn", |w| w.ends(thing).len() == 1).await;
        assert!(w.words(thing)[0].contains("has not answered yet"), "{title:?}: {:?}", w.words(thing));
        let ask = serde_json::to_value(w.asks(thing)[0]).unwrap();
        assert_eq!(ask["wants"], "sessions", "{ask}");
        questions.push((ask["kind"].clone(), ask["text"].clone(), ask["why"].clone()));
        // Not every disk says when a file was read. One that does says it here after the first look of the person.
        if let Some(file) = file {
            let read = || fs::metadata(&file).unwrap().accessed().unwrap();
            let before = read();
            looks(&mut w).await;
            let told = read() != before;
            let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            assert!(!told || before == long_ago, "{title:?}: somebody has read it");
        }
    }
    let kind = &questions[0].0["choice"];
    assert_eq!(
        (&kind["options"][0]["label"], &kind["options"][1]["label"]),
        (&json!("Choose sessions"), &json!("Not now"))
    );
    assert_eq!(questions[0].2, "checkout", "with these words the list opens");
    assert_eq!([&questions[1], &questions[2]], [&questions[0]; 2]);
}

/// While its call waits, and also when it has ended its turn long ago: it hears the ones that came, by names that are words from
/// outside, and can read them. It never hears that something came that did not.
#[tokio::test]
async fn the_agent_hears_which_ones_came() {
    for soon in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        for (session, title) in
            [("one", "Mend the checkout"), ("two", "The checkout again"), ("three", "Checkout, last")]
        {
            log(
                home,
                &format!(".claude/projects/a/{session}.jsonl"),
                &[claude(home, session, title), answers("Paid.")],
            );
        }
        let mut engine = if soon { Engine::start(home) } else { Engine::quick(home) };
        let mut w = Window::open(home);
        let thing = session(&mut w, home).await;
        w.say(thing, ASKS).await;
        w.until("the question", |w| w.asks(thing).len() == 1).await;
        if !soon {
            w.until("the end of the turn", |w| w.ends(thing).len() == 1).await;
        }
        let ask = w.asks(thing)[0].id;
        let rows = looks(&mut w).await.rows;
        let row = |name: &str| rows.iter().find(|it| it.session == name).unwrap().clone();
        let for_it = |it: &SessionRow| match brings(it) {
            Act::Bring { id, agent, session, folder, size, .. } => {
                Act::Bring { id, agent, session, folder, size, ask: Some(ask) }
            }
            _ => unreachable!(),
        };
        // Nothing came yet, so there is nothing that a yes could say.
        let yes = Act::Answer { ask, answer: Answer::Picked(vec![0]) };
        assert_eq!(w.no(yes.clone()).await, NoCode::Invalid);
        w.ok(for_it(&row("one"))).await;
        w.ok(for_it(&row("one"))).await;
        w.ok(for_it(&row("two"))).await;
        log(home, ".claude/projects/a/three.jsonl", &[claude(home, "three", "Checkout, last"), answers("Changed.")]);
        assert_eq!(w.no(for_it(&row("three"))).await, NoCode::Late);
        w.ok(yes).await;
        w.ended(thing, if soon { 1 } else { 2 }).await;
        let said = if soon { w.words(thing)[0].to_owned() } else { said(&w, thing).pop().unwrap() };
        let ids = [row("one").id, row("two").id].map(|it| tools::short(it.0));
        assert!(said.contains("brought 2 sessions") && ids.iter().all(|it| said.contains(it)), "{soon}: {said}");
        assert!(said.contains("Mend the checkout") && !said.contains("Checkout, last"), "{soon}: {said}");
        let (before, rest) = said.split_once("<data ").expect("their names are marked");
        assert!(!before.contains("checkout") && rest.contains("Mend the checkout"), "{soon}: {said}");
        assert!(!said.contains("The person answers") && !said.contains("My answer"), "{soon}: {said}");
        let ends = w.ends(thing).len();
        w.say(thing, &format!(r#"tool read {{"what": "{}"}}"#, ids[0])).await;
        w.ended(thing, ends + 1).await;
        assert!(w.words(thing).last().unwrap().contains("Paid."), "{:?}", w.words(thing).last());
        engine.kill();
        let outside = Store::open(&home.join("nova.db"))
            .unwrap()
            .write(Keep::Soon, |w| w.kept::<String>("outside", thing.0))
            .unwrap();
        assert_eq!(outside.0.as_deref(), Some("a session of Claude Code"), "{soon}: it has read of outside");
    }
}

#[tokio::test]
async fn a_no_brings_nothing_and_is_said() {
    for answer in [Answer::Picked(vec![1]), Answer::Deny] {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path();
        let _engine = Engine::start(home);
        let mut w = Window::open(home);
        let thing = session(&mut w, home).await;
        w.say(thing, ASKS).await;
        w.until("the question", |w| w.asks(thing).len() == 1).await;
        w.ok(Act::Answer { ask: w.asks(thing)[0].id, answer }).await;
        w.ended(thing, 1).await;
        assert_eq!(w.words(thing), ["The person brings no old sessions over now. Go on without them."]);
    }
}

/// Who sits nowhere cannot choose, and an agent that only reads begins nothing of this.
#[tokio::test]
async fn an_agent_that_only_reads_does_not_ask_for_old_sessions() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path();
    let _engine = Engine::quick(home);
    let mut w = Window::open(home);
    let thing = session(&mut w, home).await;
    w.ok(Act::RightsHere { thing, rights: Some(Rights::Reads) }).await;
    w.say(thing, ASKS).await;
    w.ended(thing, 1).await;
    assert!(w.asks(thing).is_empty() && w.words(thing)[0].contains("only read"), "{:?}", w.words(thing));
}

/// The second look of the same, at what was mended.
mod again;
/// What somebody found who read this piece and did not build it.
mod read;
